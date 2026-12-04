//! Live agent runs on the provider sessions (seq-providers) with the harness MCP server
//! (seq-mcp) on the app's IPC endpoint. Claude runs carry `SessionSpec.settings` (statusline ->
//! `seqd statusline`) and `limit_sink` (stream-json `rate_limit_event` -> seq-usage), so limits are
//! live in the same usage.db that `seqd usage` reads. `delegate` from any agent opens a side thread:
//! its events stream to the UI as `thread://event`, and when it finishes it reports back to the
//! parent (`thread://report`) and to the waiting `await` call.
use async_trait::async_trait;
use seq_mcp::{
    ArtifactArgs, ArtifactRef, BotCreateArgs, BrowserArgs, BrowserOut, Caller, ComputerOut,
    Decision, DelegateArgs, Harness, HarnessError, MemoryEntry, RunCall, RunCancellation,
    TaskResult, TaskStatus, TeamThread, TeamTranscript, TokenScope, WorktreeArgs,
};
use seq_peer::stream::{PeerOutcome, PeerOutcomeKind};
use seq_providers::failover::{self as fo, Failover};
use seq_providers::{AccountEnv, AgentEvent, LimitSink, McpServerSpec, Session, SessionSpec};
use sequence_core::approval::{ApprovalHub, Mode};
use sequence_core::detect::DetectedCli;
use sequence_core::failover::{note_why, pick_start, Candidate, Why, PREEMPT_AT};
use sequence_core::store::{MemoryItem, Message, ThreadStatus};
use sequence_core::worktree;
use sequence_core::Store;
use serde_json::{json, Value};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{SystemTime, UNIX_EPOCH};
use tokio::sync::{broadcast, mpsc, oneshot, watch, Notify};

struct RunFence {
    state: Mutex<(bool, usize)>, // active, in-flight calls
    drained: Notify,
    cancellation: RunCancellation,
}

impl Default for RunFence {
    fn default() -> Self {
        Self {
            state: Mutex::new((true, 0)),
            drained: Notify::new(),
            cancellation: RunCancellation::default(),
        }
    }
}

impl RunFence {
    fn enter(self: &Arc<Self>) -> Option<RunLease> {
        let mut state = self.state.lock().unwrap();
        if !state.0 {
            return None;
        }
        state.1 += 1;
        Some(RunLease(self.clone()))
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

struct RunLease(Arc<RunFence>);

impl Drop for RunLease {
    fn drop(&mut self) {
        let mut state = self.0.state.lock().unwrap();
        state.1 -= 1;
        if state.1 == 0 {
            self.0.drained.notify_waiters();
        }
    }
}

/// Owned by the task that opened a provider session. Drop revokes synchronously on cancellation;
/// normal completion also awaits every accepted socket call before settlement.
pub struct RunGuard {
    live: Arc<Live>,
    run_id: String,
    armed: bool,
}

impl RunGuard {
    fn disarm(mut self) {
        self.armed = false;
    }

    pub async fn finish(mut self) {
        let fence = self.live.close_run(&self.run_id);
        if let Some(fence) = fence {
            fence.wait_drained().await;
        }
        self.live.clear_run_context(&self.run_id);
        self.armed = false;
    }
}

impl Drop for RunGuard {
    fn drop(&mut self) {
        if self.armed {
            self.live.revoke_run(&self.run_id);
        }
    }
}

/// Sentinel for a turn stopped while it waited for the machine-wide agent cap. `turn` maps it to a stopped run,
/// never to an open failure.
pub(crate) const OPEN_STOPPED: &str = "sequence: stopped while queued for an agent slot";

/// What a session is opened for: one run, a chat turn (kept warm and resumed per thread), or a group chat member's
/// reply, by its Pilot (neither kept nor resumed: the thread is shared).
#[derive(Clone, Copy)]
enum Opening<'a> {
    Run,
    Chat,
    Member(&'a str),
}

#[derive(Clone)]
pub struct ResumeContext {
    agent: String,
    account_id: String,
    cwd: String,
    config_id: String,
}

pub struct PumpRun {
    pub run_id: String,
    pub thread_id: i64,
    pub agent: String,
    /// The kind of run this is, recorded with its usage (ticket 32). A research-topic thread refines a chat turn or a
    /// side thread to research ([`seq_usage::RunClass::with_topic`]).
    pub class: seq_usage::RunClass,
}

pub struct OpenedSession {
    pub session: Box<dyn Session>,
    /// True only when the provider accepted the native resume during session startup.
    pub resumed: bool,
    pub resume: Option<ResumeContext>,
    /// The thread's warm session from its last turn ([`crate::sessions`]): the CLI already holds the conversation, so
    /// the prompt carries no packed history, as for a resumed one.
    pub warm: bool,
    /// How a chat turn's session goes back to the warm sessions when it finishes ([`Live::drive_chat`]).
    pub keep: Option<KeepTicket>,
}

/// A chat turn's claim on keeping its session warm: what shaped it, its harness identity, and the events a warm session
/// repeats at the start of the turn (the vendor session id and model, and usage it reported after its last turn ended).
pub struct KeepTicket {
    key: crate::sessions::Key,
    identity: String,
    session_event: Option<AgentEvent>,
    carry: Vec<AgentEvent>,
}

/// A finished chat turn's session, not yet back among the warm sessions: [`Live::park`] keeps it once the turn's
/// records are stored, or closes it. Dropped unparked, its process dies with it and its harness identity is released.
pub struct Parked {
    warm: Option<crate::sessions::Warm>,
    live: std::sync::Weak<Live>,
}

impl Drop for Parked {
    fn drop(&mut self) {
        if let (Some(w), Some(live)) = (self.warm.take(), self.live.upgrade()) {
            live.release_identity(&w.identity);
        }
    }
}

pub struct Live {
    pub store: Arc<Mutex<Store>>,
    pub hub: Arc<ApprovalHub>,
    pub socket: PathBuf,
    pub seqd: PathBuf,
    /// seqd's data dir (accounts.db, usage.db): `SEQUENCE_DATA` or ~/.sequence.
    pub data: PathBuf,
    pub home: PathBuf,
    run_ids: Arc<sequence_core::runs::RunRegistry>,
    accounts: AccountsDb,
    pub events: Arc<dyn crate::Events>,
    /// This computer's peer chats (set at startup when they run): a teammate on a linked computer is asked through them.
    pub peers: std::sync::OnceLock<crate::peers::commands::Peers>,
    /// The Api this run engine belongs to, set by the shell once it holds it: background work reaches the commands'
    /// state here, as it reached the app's managed state before.
    pub api: std::sync::OnceLock<std::sync::Weak<crate::Api>>,
    pub usage: Mutex<Option<Arc<Mutex<seq_usage::Usage>>>>,
    tasks: Mutex<HashMap<String, watch::Receiver<TaskResult>>>,
    /// Task ids in the order they were opened: the oldest settled ones leave `tasks` past [`TASKS_KEPT`].
    task_order: Mutex<std::collections::VecDeque<String>>,
    /// The secret each run's `seqd mcp` sends on the harness socket: the unique per-turn run id alone is not a credential.
    secrets: Mutex<HashMap<String, String>>,
    connector_tokens: Mutex<HashMap<String, TokenScope>>,
    connector_runs: Mutex<HashMap<String, Vec<Vec<String>>>>,
    /// Where providers' secret environment variables are read (Settings, Providers): the OS credential store; tests
    /// put one in memory ([`Live::set_provider_vault`]).
    provider_vault: Mutex<Arc<dyn sequence_core::connectors::Secrets + Send + Sync>>,
    /// Active MCP identities and their in-flight request fences.
    fences: Mutex<HashMap<String, Arc<RunFence>>>,
    /// run id -> thread id, so `delegate` knows the parent thread.
    pub runs: Mutex<HashMap<String, i64>>,
    /// The unique run currently using each side thread, for approval-aware `await` status.
    child_runs: Mutex<HashMap<i64, String>>,
    /// Stop handles of delegated threads, so stopping a lead thread stops what it started.
    pub children: sequence_core::runs::ChildStops,
    /// How many sub-threads each turn started, against its cap.
    pub turn_spawns: sequence_core::team::TurnSpawns,
    /// Account ids whose usage window crossed 100 % (`usage://threshold`); running turns that have
    /// failover enabled listen here.
    limits: broadcast::Sender<String>,
    /// How many side threads of one lead run at once (`sequence_core::team::TEAM_LIMIT`); the rest wait as queued.
    slots: sequence_core::team::TeamSlots,
    /// The `browser` harness tool: Edge or Chrome over DevTools, behind the approval policy (`crate::browser`).
    pub browser: crate::browser::BrowserHub,
    /// Computer use (src/computer): the app's boot sets it on Windows and macOS (`nova_data::start_computer`);
    /// without it the `computer` tool refuses.
    pub computer: std::sync::OnceLock<Arc<crate::computer::Computer>>,
    /// Side threads whose turn runs on another of the person's computers (17d), by task id.
    remote: Mutex<HashMap<String, RemoteSide>>,
    /// The agent CLIs on this computer (`seq_clis::detect`); a test names the fake ones here, so no real
    /// CLI is ever started or asked for its status.
    detect: Box<dyn Fn() -> Vec<DetectedCli> + Send + Sync>,
    /// How long an unattended chat run (a bot's approved chat, an automation) waits for the owner to answer a question
    /// before it is denied, in milliseconds. [`crate::UNATTENDED_HOLD_MS`]; a test shortens it for its own `Live` only.
    unattended_hold_ms: AtomicU64,
    /// What each run's session was opened with, by run id, so the agent that takes a turn over at a limit starts
    /// the same way ([`Live::take_over`]) and a `delegate` naming no agent runs as its caller does. Cleared with the
    /// run's context.
    starts: Mutex<HashMap<String, TurnStart>>,
    /// Chat sessions kept open between a thread's turns (decision D1).
    pub sessions: crate::sessions::Sessions,
    /// A warm session's harness identity (the run id its `seqd mcp` was started with) -> the turn running on it now.
    aliases: Mutex<HashMap<String, String>>,
    /// Who watches a thread's live run here: each gets its events stamped with their messages' uids.
    pub taps: Arc<Taps>,
}

/// A run's live event with the uid of the stored message it is, or joins (a streamed reply's): the uid the message
/// travels under in the op log, so a computer that watched it live knows it when it arrives there. `None` for an event
/// stored as no message (a session, usage) and for an imported thread's.
#[derive(Debug, Clone, PartialEq, serde::Serialize)]
pub struct Stamped {
    #[serde(flatten)]
    pub ev: AgentEvent,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub uid: Option<String>,
    /// The run that wrote it (`None`: a writer with no run id); local, like the thread.
    #[serde(skip)]
    pub run: Option<String>,
    /// The thread it is in.
    #[serde(skip)]
    pub thread: i64,
}

/// One watcher of a thread's live run ([`Taps::watch`]).
pub type Tap = Arc<dyn Fn(&Stamped) + Send + Sync>;

/// The watchers of each thread's live run on this computer, and of every thread's ([`Taps::watch_all`]).
#[derive(Default)]
pub struct Taps {
    by_thread: Mutex<HashMap<i64, Vec<(u64, Tap)>>>,
    next: AtomicU64,
    /// Uids looked up for watchers: a run nobody watches looks up none.
    pub lookups: AtomicU64,
}

/// One watcher's hold on a thread ([`Taps::watch`]): dropping it stops the watching.
#[must_use = "the watching stops when this is dropped"]
pub struct Watch {
    taps: std::sync::Weak<Taps>,
    thread: i64,
    id: u64,
}

impl Drop for Watch {
    fn drop(&mut self) {
        if let Some(taps) = self.taps.upgrade() {
            taps.unwatch(self.thread, self.id);
        }
    }
}

impl Taps {
    /// `tap` gets every event of thread `thread`'s runs from now on, stamped, until the [`Watch`] returned is dropped.
    pub fn watch(self: &Arc<Self>, thread: i64, tap: Tap) -> Watch {
        let id = self.next.fetch_add(1, Ordering::Relaxed);
        self.by_thread
            .lock()
            .unwrap()
            .entry(thread)
            .or_default()
            .push((id, tap));
        Watch {
            taps: Arc::downgrade(self),
            thread,
            id,
        }
    }

    /// `tap` gets every event of every thread's runs from now on, until the [`Watch`] returned is dropped.
    pub fn watch_all(self: &Arc<Self>, tap: Tap) -> Watch {
        self.watch(EVERY_THREAD, tap)
    }

    /// Hand `ev`, an event of a run of thread `thread` stamped with `uid`, to that thread's watchers: what a run's pump
    /// does with each event it stores.
    pub fn tell(&self, thread: i64, ev: &AgentEvent, uid: Option<String>, run: Option<&str>) {
        tap_out(&self.of(thread), thread, ev, uid, run);
    }

    /// The uid of an event just stored (`f`, in the lock its write held), looked up only when it has watchers.
    fn stamp(&self, watchers: &[Tap], f: impl FnOnce() -> Option<String>) -> Option<String> {
        if watchers.is_empty() {
            return None;
        }
        self.lookups.fetch_add(1, Ordering::Relaxed);
        f()
    }

    fn unwatch(&self, thread: i64, id: u64) {
        let mut by = self.by_thread.lock().unwrap();
        if let Some(taps) = by.get_mut(&thread) {
            taps.retain(|(i, _)| *i != id);
            if taps.is_empty() {
                by.remove(&thread);
            }
        }
    }

    fn of(&self, thread: i64) -> Vec<Tap> {
        let by = self.by_thread.lock().unwrap();
        (by.get(&thread).into_iter())
            .chain(by.get(&EVERY_THREAD).filter(|_| thread != EVERY_THREAD))
            .flat_map(|t| t.iter().map(|(_, f)| f.clone()))
            .collect()
    }
}

/// The key a watcher of every thread is kept under (no thread has it).
const EVERY_THREAD: i64 = i64::MIN;

/// The uid an event stored as row `row` travels under, read in the lock its write held, so no other writer comes
/// between: a piece of text its reply's, any other event its own row's.
fn stamp_of(s: &Store, ev: &AgentEvent, row: Option<i64>) -> Option<String> {
    let row = row?;
    match ev {
        AgentEvent::Text { .. } => s.reply_uid_of(row),
        _ => s.message_uid(row),
    }
    .ok()
    .flatten()
}

/// Hand `ev`, of run `run` in thread `thread`, to `watchers` stamped with `uid`; called with no store lock held.
fn tap_out(watchers: &[Tap], thread: i64, ev: &AgentEvent, uid: Option<String>, run: Option<&str>) {
    if watchers.is_empty() {
        return;
    }
    let stamped = Stamped {
        ev: ev.clone(),
        uid,
        run: run.map(str::to_string),
        thread,
    };
    for tap in watchers {
        tap(&stamped);
    }
}

/// What a turn's session was opened with: its agent, project folder, the model and effort it asked for, its depth.
#[derive(Clone, Default, Debug, PartialEq)]
struct TurnStart {
    agent: String,
    project: Option<PathBuf>,
    model: Option<String>,
    effort: Option<String>,
    depth: u32,
}

/// One lazily opened accounts database per live app. Account lookups happen during turn setup
/// and failover; reopening SQLite also reruns schema checks on every lookup.
struct AccountsDb {
    data: PathBuf,
    home: PathBuf,
    db: Mutex<Option<seq_accounts::Accounts>>,
}

impl AccountsDb {
    fn new(data: PathBuf, home: PathBuf) -> Self {
        Self {
            data,
            home,
            db: Mutex::default(),
        }
    }

    fn with<T>(&self, f: impl FnOnce(&seq_accounts::Accounts) -> T) -> Option<T> {
        let mut db = self.db.lock().unwrap();
        if db.is_none() {
            *db = seq_accounts::Accounts::open(&self.data, &self.home).ok();
        }
        db.as_ref().map(f)
    }
}

/// A side thread here whose turn runs on a linked computer: its events and answer come from the peer glue.
#[derive(Clone)]
struct RemoteSide {
    tid: i64,
    parent: i64,
    agent: String,
    title: String,
    tx: watch::Sender<TaskResult>,
    peer_key: Option<String>,
    chat_id: Option<String>,
    run_id: Option<String>,
    message_id: Option<String>,
    binding_durable: bool,
}

fn remote_binding_matches(
    saved: &sequence_core::store::RemoteTask,
    peer_key: &str,
    chat_id: &str,
    run_id: &str,
    message_id: &str,
) -> bool {
    saved.peer_key.as_deref() == Some(peer_key)
        && saved.chat_id.as_deref() == Some(chat_id)
        && saved.run_id.as_deref() == Some(run_id)
        && saved.message_id.as_deref() == Some(message_id)
}

fn remote_state_matches_outcome(
    state: &str,
    stored: Option<&str>,
    outcome: sequence_core::store::RemoteTaskOutcome,
) -> bool {
    sequence_core::store::RemoteTaskState::parse(state, stored)
        .is_ok_and(|state| state.matches_outcome(outcome))
}

fn remote_state_is_terminal(state: &str) -> bool {
    matches!(state, "completed" | "failed" | "stopped")
}

fn fail_remote_waiter(r: &RemoteSide, task_id: &str, message: &str) {
    let mut result = TaskResult::new(task_id, TaskStatus::Failed, message);
    result.thread_id = Some(r.tid);
    result.agent = Some(r.agent.clone());
    let _ = r.tx.send(result);
}

async fn settle_child(
    live: &Live,
    thread_id: i64,
    run_id: &str,
    project: Option<String>,
    outcome: &seq_providers::failover::Outcome,
) -> Option<String> {
    let notice =
        crate::settlement::settle(live.store.clone(), thread_id, run_id, project, outcome).await;
    let error = notice.persistence_error.clone();
    let _ = live.events.send("thread://settlement", &notice);
    error
}

/// How long a turn waits for its checkpoint before it starts anyway.
pub const CHECKPOINT_WAIT: std::time::Duration = std::time::Duration::from_secs(5);

/// Lowers a run to its setup's approval mode (a teammate's `approval`); never raises it. An unattended or held run is
/// lowered too and stays unattended. Off with `SETUP_APPROVAL`.
pub fn clamp_to_setup(hub: &ApprovalHub, run_id: &str, setup: Option<Mode>) {
    let Some(ceiling) = setup else { return };
    if !SETUP_APPROVAL {
        return;
    }
    hub.set_run_ceiling(run_id, ceiling);
}

/// Holds a run to its teammate's setup: the approval ceiling and the tool list. Called after every step that sets the run's
/// policy from its lead or the chat (`inherit_run`, `set_run_mode`), which would otherwise replace the setup's limits.
/// While Home's "Pilots decide" is on ([`pilots_decide`]) every Pilot's run but a Read only one approves on its own,
/// logged: no card, and its ask-before words and the guardrails do not apply. A Read only Pilot, and one whose
/// permission this build does not know (read as Read only), keep their permission.
pub fn apply_setup(
    hub: &ApprovalHub,
    store: &sequence_core::store::Store,
    run_id: &str,
    t: &sequence_core::teammates::Teammate,
) {
    clamp_to_setup(hub, run_id, t.approval);
    hub.set_run_setup_tools(run_id, &t.name, t.tools.clone());
    sequence_core::pilots::apply(hub, run_id, t);
    let read_only = t.pilot.permission == Some(sequence_core::pilots::Permission::ReadOnly);
    if pilots_decide(store) && !read_only {
        hub.set_run_on_its_own(run_id);
    }
}

/// Home's "Pilots decide" switch: on while every Pilot's default permission is Full access (`pilot_defaults`, the one
/// value the switch writes). Fail closed: defaults that cannot be read keep every Pilot asking.
pub fn pilots_decide(store: &sequence_core::store::Store) -> bool {
    store
        .pilot_defaults()
        .is_ok_and(|d| d.permission == Some(sequence_core::pilots::Permission::FullAutonomy))
}

/// Every run asks before what the person's guardrails name (Control, "Always ask before"), outside full autonomy, which
/// has no guardrails. Fail closed: guardrails that cannot be read hold every word.
pub fn apply_guardrails(hub: &ApprovalHub, store: &sequence_core::store::Store, run_id: &str) {
    let words = store
        .guardrails()
        .map(|g| g.ask_before)
        .unwrap_or_else(|_| {
            sequence_core::pilots::GUARDRAIL_WORDS
                .map(String::from)
                .to_vec()
        });
    hub.set_run_pilot(run_id, false, &words);
}

/// The workspace admin policy a run of `thread_id` is capped by (lane p7): the stored record of the thread's
/// workspace (`threads.workspace`), `None` when its admins set none, the narrowest policy when it cannot be read
/// ([`sequence_core::workspace_rules::thread_policy`]). A start asks `workspace_rules::agent_barred` first and pins
/// with `workspace_rules::pin_workspace`.
pub fn workspace_policy_of(
    store: &sequence_core::store::Store,
    thread_id: i64,
) -> Option<sequence_core::workspace_policy::WorkspacePolicy> {
    sequence_core::workspace_rules::thread_policy(store, thread_id)
}

/// Pin the folder's own policy to `run_id` ([`sequence_core::project_policy`]): its `highest_mode`
/// caps the run under whatever mode it was set to like a setup's ceiling, and each `ask_before`
/// word holds its calls outside full autonomy, added to the person's guardrails and the Pilot's own. A run
/// with no folder, or a folder with no record, keeps nothing of it; the workspace's admin policy
/// still caps above it.
pub fn apply_project_policy(
    hub: &ApprovalHub,
    store: &sequence_core::store::Store,
    run_id: &str,
    folder: Option<&str>,
) {
    let Some(f) = folder.filter(|f| !f.is_empty()) else {
        return;
    };
    let Ok(Some(p)) = store.project_policy(f) else {
        return;
    };
    hub.set_run_ceiling(run_id, p.highest_mode);
    hub.set_run_pilot(run_id, false, &p.ask_before);
}

/// [`apply_setup`] for the teammate whose side thread `thread_id` is, if any.
pub fn apply_thread_setup(
    hub: &ApprovalHub,
    store: &sequence_core::store::Store,
    run_id: &str,
    thread_id: i64,
) {
    match crate::teammates::of_thread(store, thread_id) {
        Some(m) => apply_setup(hub, store, run_id, &m),
        // Fail closed: a teammate thread whose teammate is gone or unreadable never runs in the chat's mode.
        None if store.thread_has_teammate_marker(thread_id) => apply_unloadable_setup(hub, run_id),
        None => {}
    }
}

/// Holds a run whose teammate cannot be loaded to Ask with no tool.
pub fn apply_unloadable_setup(hub: &ApprovalHub, run_id: &str) {
    hub.set_run_ceiling(run_id, Mode::Ask);
    hub.set_run_setup_tools(
        run_id,
        "teammate unavailable",
        Some(vec![sequence_core::approval::NO_TOOL.to_string()]),
    );
}

/// The mode a run on another computer is sent with: the lead's, lowered to the setup's.
pub fn setup_mode(mode: Mode, setup: Option<Mode>) -> Mode {
    if SETUP_APPROVAL {
        sequence_core::profiles::effective_mode(mode, setup)
    } else {
        mode
    }
}

/// Where the store keeps the app URL a thread's turn last announced (`app_kv`).
pub fn app_url_key(thread_id: i64) -> String {
    format!("thread.app_url.{thread_id}")
}

/// The app URL a thread's turn last announced (its reply's `App:` line), after a restart too.
pub fn thread_app_url(store: &sequence_core::store::Store, thread_id: i64) -> Option<String> {
    store.kv(&app_url_key(thread_id)).ok().flatten()
}

/// The `setup_approval` flag: a teammate's own approval mode counts. Rollback: false.
const SETUP_APPROVAL: bool = true;

#[cfg(test)]
mod remote_binding_tests {
    use super::{
        fail_remote_waiter, remote_binding_matches, remote_state_matches_outcome, RemoteSide,
        TaskResult, TaskStatus,
    };
    use sequence_core::store::{RemoteTask, RemoteTaskOutcome};
    use tokio::sync::watch;

    #[test]
    fn remote_receipts_require_the_exact_peer_chat_run_and_prompt_binding() {
        let saved = RemoteTask {
            task_id: "remote-41".into(),
            thread_id: 41,
            parent_id: 1,
            agent: "codex".into(),
            title: "review".into(),
            state: "unknown".into(),
            terminal_outcome: None,
            peer_key: Some("peer-a".into()),
            chat_id: Some("chat-a".into()),
            run_id: Some("run-a".into()),
            message_id: Some("message-a".into()),
        };
        assert!(remote_binding_matches(
            &saved,
            "peer-a",
            "chat-a",
            "run-a",
            "message-a"
        ));
        assert!(!remote_binding_matches(
            &saved,
            "peer-b",
            "chat-a",
            "run-a",
            "message-a"
        ));
        assert!(!remote_binding_matches(
            &saved,
            "peer-a",
            "chat-b",
            "run-a",
            "message-a"
        ));
        assert!(!remote_binding_matches(
            &saved,
            "peer-a",
            "chat-a",
            "run-b",
            "message-a"
        ));
        assert!(!remote_binding_matches(
            &saved,
            "peer-a",
            "chat-a",
            "run-a",
            "message-b"
        ));
        let mut missing = saved;
        missing.message_id = None;
        assert!(!remote_binding_matches(
            &missing,
            "peer-a",
            "chat-a",
            "run-a",
            "message-a"
        ));
    }

    #[test]
    fn remote_receipt_pairs_match_only_consistent_outcomes() {
        use RemoteTaskOutcome::{Completed, Failed, Stopped};
        for (state, stored, expected) in [
            ("completed", Some("completed"), Some(Completed)),
            ("failed", Some("failed"), Some(Failed)),
            ("failed", Some("stopped"), Some(Stopped)),
            ("completed", None, Some(Completed)),
            ("failed", None, Some(Failed)),
            ("completed", Some("failed"), None),
            ("completed", Some("stopped"), None),
            ("failed", Some("completed"), None),
            ("pending", Some("completed"), None),
            ("unknown", None, None),
        ] {
            for outcome in [Completed, Failed, Stopped] {
                assert_eq!(
                    remote_state_matches_outcome(state, stored, outcome),
                    expected == Some(outcome)
                );
            }
        }
    }

    #[test]
    fn persisted_remote_stops_are_idempotent_only_with_matching_receipts() {
        assert!(remote_state_matches_outcome(
            "failed",
            Some("stopped"),
            RemoteTaskOutcome::Stopped
        ));
        assert!(!remote_state_matches_outcome(
            "failed",
            Some("stopped"),
            RemoteTaskOutcome::Failed
        ));
        assert!(!remote_state_matches_outcome(
            "failed",
            Some("failed"),
            RemoteTaskOutcome::Stopped
        ));
    }

    #[test]
    fn failed_setup_persistence_still_resolves_the_local_waiter() {
        let (tx, rx) = watch::channel(TaskResult::new("remote-41", TaskStatus::Running, ""));
        let remote = RemoteSide {
            tid: 41,
            parent: 1,
            agent: "codex".into(),
            title: "review".into(),
            tx,
            peer_key: None,
            chat_id: None,
            run_id: None,
            message_id: None,
            binding_durable: false,
        };
        fail_remote_waiter(
            &remote,
            "remote-41",
            "Could not save setup failure; unresolved after restart.",
        );
        let result = rx.borrow().clone();
        assert_eq!(result.status, TaskStatus::Failed);
        assert_eq!(result.thread_id, Some(41));
        assert!(result.result.contains("unresolved after restart"));
    }
}

/// Runs in flight per agent: chat turns (both paths of `run_agent`) and delegated threads. `clis_update` and
/// `clis_resolve` replace or remove a CLI's files, and seqd's own wait cannot see the app's runs, so they refuse while
/// one of the tool's runs is here.
#[derive(Default)]
pub struct ActiveRuns(Mutex<HashMap<String, usize>>);

/// One run counted in [`ActiveRuns`] until it is dropped.
pub struct ActiveRun {
    agent: String,
    of: &'static ActiveRuns,
}

impl ActiveRuns {
    pub fn begin(&'static self, agent: &str) -> ActiveRun {
        *self.0.lock().unwrap().entry(agent.into()).or_default() += 1;
        ActiveRun {
            agent: agent.into(),
            of: self,
        }
    }
    pub fn count(&self, agent: &str) -> usize {
        self.0.lock().unwrap().get(agent).copied().unwrap_or(0)
    }
    /// Whether any run is in flight.
    pub fn any(&self) -> bool {
        self.0.lock().unwrap().values().any(|n| *n > 0)
    }
}

impl Drop for ActiveRun {
    fn drop(&mut self) {
        let mut g = self.of.0.lock().unwrap();
        if let Some(n) = g.get_mut(&self.agent) {
            *n = n.saturating_sub(1);
            if *n == 0 {
                g.remove(&self.agent);
            }
        }
    }
}

impl seq_clis::TurnGate for ActiveRuns {
    fn busy(&self, tool: &str) -> bool {
        self.count(tool) > 0
    }
    fn running(&self, tool: &str) -> u32 {
        self.count(tool) as u32
    }
}

/// The app's runs in flight.
/// How long the commit and pull request writer may take before Ship goes on without it (a diff reads longer than a
/// chat's first line).
const WRITE_WAIT: std::time::Duration = std::time::Duration::from_secs(60);

pub static ACTIVE: std::sync::LazyLock<ActiveRuns> = std::sync::LazyLock::new(ActiveRuns::default);

pub fn user_home() -> PathBuf {
    sequence_core::fakeguard::user_home().unwrap_or_else(|e| {
        eprintln!("{e}");
        std::process::exit(2);
    })
}
pub fn data_dir() -> PathBuf {
    sequence_core::fakeguard::data_dir(None).unwrap_or_else(|e| {
        eprintln!("{e}");
        std::process::exit(2);
    })
}

/// How many delegated tasks `Live` remembers once they are no longer running.
const TASKS_KEPT: usize = 256;

impl Live {
    /// Reads providers' secret environment variables from `vault` instead of the OS credential store (tests).
    pub fn set_provider_vault(
        &self,
        vault: Arc<dyn sequence_core::connectors::Secrets + Send + Sync>,
    ) {
        *self.provider_vault.lock().unwrap() = vault;
    }

    fn activate_run(&self, run_id: &str, thread_id: i64) -> bool {
        self.runs.lock().unwrap().insert(run_id.into(), thread_id);
        let mut fences = self.fences.lock().unwrap();
        if fences.contains_key(run_id) {
            return false;
        }
        fences.insert(run_id.into(), Arc::new(RunFence::default()));
        drop(fences);
        let kept = self.store.lock().unwrap().kv(&read_outside_key(thread_id));
        let places = kept
            .ok()
            .flatten()
            .and_then(|v| crate::json_from_str(&v).ok());
        self.hub
            .set_read_outside(run_id, places.unwrap_or_default());
        true
    }

    /// The hub drops the run. Where it read outside content from goes to its chat first: the chat's next turn starts
    /// held for it (`ApprovalHub::set_read_outside`).
    fn detach_run(&self, run_id: &str) {
        let thread = self.runs.lock().unwrap().get(run_id).copied();
        if let (Some(thread), Some(places)) = (thread, self.hub.read_outside(run_id)) {
            let text = crate::json_to_string(&places).unwrap_or_default();
            let store = self.store.lock().unwrap();
            let _ = store.set_kv(&read_outside_key(thread), &text);
        }
        self.hub.detach(run_id);
    }

    pub fn run_guard(self: &Arc<Self>, run_id: &str) -> RunGuard {
        RunGuard {
            live: self.clone(),
            run_id: run_id.into(),
            armed: true,
        }
    }

    fn revoke_run(&self, run_id: &str) -> Option<Arc<RunFence>> {
        let fence = self.close_run(run_id);
        self.clear_run_context(run_id);
        fence
    }

    fn close_run(&self, run_id: &str) -> Option<Arc<RunFence>> {
        let fence = self.fences.lock().unwrap().remove(run_id);
        if let Some(fence) = &fence {
            fence.revoke();
        }
        // A question this run never settled detaches for the owner at once, still pending.
        if self
            .store
            .lock()
            .unwrap()
            .detach_held_for_run(run_id)
            .unwrap_or(0)
            > 0
        {
            crate::routines::emit_routine_approval_list_changed(self);
        }
        self.detach_run(run_id);
        fence
    }

    fn clear_run_context(&self, run_id: &str) {
        self.runs.lock().unwrap().remove(run_id);
        self.secrets.lock().unwrap().remove(run_id);
        self.connector_runs.lock().unwrap().remove(run_id);
        self.connector_tokens.lock().unwrap().retain(
            |_, scope| !matches!(scope, TokenScope::Connector { run_id: r, .. } if r == run_id),
        );
        self.starts.lock().unwrap().remove(run_id);
        crate::connectors::forget_denied(Some(run_id), None);
        crate::connectors::forget_sign_in(Some(run_id), None);
    }

    /// The run a harness call is for: a warm session's `seqd mcp` keeps the identity it was started with, so its calls
    /// belong to the turn running on that session now. Any other id is its own run.
    pub fn current_run(&self, run_id: &str) -> String {
        self.aliases
            .lock()
            .unwrap()
            .get(run_id)
            .cloned()
            .unwrap_or_else(|| run_id.to_string())
    }

    /// A chat session's harness identity serves `run_id` from now until [`Live::close_identity`]: its calls are accepted
    /// (with its secret) and are that turn's calls.
    fn open_identity(&self, identity: &str, run_id: &str) {
        self.fences
            .lock()
            .unwrap()
            .insert(identity.into(), Arc::new(RunFence::default()));
        self.aliases
            .lock()
            .unwrap()
            .insert(identity.into(), run_id.into());
    }

    /// The turn on a chat session ended: refuse new harness calls from it and wait for the accepted ones, as a run's own
    /// fence does before settlement. Its secret stays while the session is warm.
    async fn close_identity(&self, identity: &str) {
        let fence = self.fences.lock().unwrap().remove(identity);
        if let Some(fence) = fence {
            fence.revoke();
            fence.wait_drained().await;
        }
        self.aliases.lock().unwrap().remove(identity);
    }

    /// The chat session is gone: forget its harness identity and secret.
    fn release_identity(&self, identity: &str) {
        if let Some(fence) = self.fences.lock().unwrap().remove(identity) {
            fence.revoke();
        }
        self.aliases.lock().unwrap().remove(identity);
        self.secrets.lock().unwrap().remove(identity);
        self.connector_runs.lock().unwrap().remove(identity);
        self.connector_tokens.lock().unwrap().retain(
            |_, scope| !matches!(scope, TokenScope::Connector { run_id: r, .. } if r == identity),
        );
    }

    fn run_call(&self, run_id: &str, token: &str) -> Result<RunCall, HarnessError> {
        let fence = self
            .fences
            .lock()
            .unwrap()
            .get(run_id)
            .cloned()
            .ok_or_else(|| HarnessError::Failed("unknown run".into()))?;
        let want = self
            .secrets
            .lock()
            .unwrap()
            .get(run_id)
            .cloned()
            .ok_or_else(|| HarnessError::Failed("unknown run".into()))?;
        let same = |want: &str| {
            want.len() == token.len()
                && want
                    .bytes()
                    .zip(token.bytes())
                    .fold(0u8, |a, (x, y)| a | (x ^ y))
                    == 0
        };
        let scoped = self.connector_tokens.lock().unwrap().get(token).cloned();
        let scope = match scoped {
            Some(scope) if matches!(&scope, TokenScope::Connector { run_id: r, .. } if r == run_id) => {
                scope
            }
            _ if same(&want) => TokenScope::Run,
            _ => return Err(HarnessError::Failed("unknown run".into())),
        };
        let lease = fence
            .enter()
            .ok_or_else(|| HarnessError::Failed("unknown run".into()))?;
        Ok(RunCall::managed_scoped(
            Box::new(lease),
            fence.cancellation.clone(),
            scope,
        ))
    }

    pub fn new(
        store: Arc<Mutex<Store>>,
        hub: Arc<ApprovalHub>,
        run_ids: Arc<sequence_core::runs::RunRegistry>,
        socket: PathBuf,
        seqd: PathBuf,
        events: Arc<dyn crate::Events>,
    ) -> Arc<Self> {
        Self::new_in(
            store,
            hub,
            run_ids,
            socket,
            seqd,
            events,
            data_dir(),
            user_home(),
            Box::new(seq_clis::detect),
        )
    }

    /// The Api this engine belongs to, once the shell has set it (none before, as the app's state was not managed yet).
    pub fn api(&self) -> Option<Arc<crate::Api>> {
        self.api.get().and_then(std::sync::Weak::upgrade)
    }

    /// [`Live::new`] on a given data and home folder, with the CLIs it may start named by `detect` (tests: fakes).
    #[allow(clippy::too_many_arguments)]
    pub fn new_in(
        store: Arc<Mutex<Store>>,
        hub: Arc<ApprovalHub>,
        run_ids: Arc<sequence_core::runs::RunRegistry>,
        socket: PathBuf,
        seqd: PathBuf,
        events: Arc<dyn crate::Events>,
        data: PathBuf,
        home: PathBuf,
        detect: Box<dyn Fn() -> Vec<DetectedCli> + Send + Sync>,
    ) -> Arc<Self> {
        // A handoff claimed by a process that died before it recorded the delivery goes back to waiting.
        let _ = sequence_core::inbox::recover(&store.lock().unwrap());
        // A linked-computer child has no local process to resume. Record its result as unknown and close the local
        // thread before the generic orphan pass; never infer success from an absent remote receipt.
        if let Err(e) = store.lock().unwrap().recover_remote_tasks(
            "The app closed before the linked computer's result was confirmed.",
        ) {
            eprintln!("could not recover linked-computer tasks: {e}");
        }
        // A local run the last close left working (its CLI tree was killed) ends failed, with the reason in the thread.
        if let Err(e) = store
            .lock()
            .unwrap()
            .settle_orphans("This run ended when the app closed.")
        {
            eprintln!("could not settle interrupted runs: {e}");
        }
        let live = Arc::new(Live {
            browser: crate::browser::BrowserHub::new(data.clone(), hub.clone()),
            store,
            hub,
            socket,
            seqd,
            accounts: AccountsDb::new(data.clone(), home.clone()),
            data,
            home,
            run_ids,
            events,
            peers: Default::default(),
            api: Default::default(),
            usage: Mutex::new(None),
            tasks: Mutex::default(),
            task_order: Mutex::default(),
            secrets: Mutex::default(),
            connector_tokens: Mutex::default(),
            connector_runs: Mutex::default(),
            provider_vault: Mutex::new(Arc::new(crate::connectors::Vault)),
            fences: Mutex::default(),
            runs: Mutex::default(),
            child_runs: Mutex::default(),
            children: Default::default(),
            turn_spawns: Default::default(),
            limits: broadcast::channel(16).0,
            slots: Default::default(),
            computer: Default::default(),
            remote: Mutex::default(),
            detect,
            unattended_hold_ms: AtomicU64::new(crate::UNATTENDED_HOLD_MS),
            taps: Default::default(),
            starts: Mutex::default(),
            sessions: Default::default(),
            aliases: Mutex::default(),
        });
        // Any turn that waits for an agent slot (a chat, a team turn, a leaf `open`) first closes this app's least
        // recently used warm session, and the wait gives its CLI time to exit before it closes another.
        let weak = Arc::downgrade(&live);
        sequence_core::agent_slots::global().on_wait(Box::new(move || {
            let live = weak.upgrade()?;
            // An empty pool is not "owner gone": answer Some(false) so the hook stays for the next wait.
            let Some(warm) = live.sessions.pop_lru() else {
                return Some(false);
            };
            crate::rt::spawn(async move { live.close_warm(vec![warm]).await });
            Some(true)
        }));
        live
    }

    /// The agent CLIs on this computer (the detected list; fakes in tests).
    pub fn detected(&self) -> Vec<DetectedCli> {
        (self.detect)()
    }

    /// How long an unattended run waits for the owner's answer before a question is denied (milliseconds).
    pub fn unattended_hold_ms(&self) -> u64 {
        self.unattended_hold_ms.load(Ordering::Relaxed)
    }

    /// A test's shorter hold, for this `Live` only.
    pub fn set_unattended_hold_ms(&self, ms: u64) {
        self.unattended_hold_ms.store(ms, Ordering::Relaxed);
    }

    /// The agent CLIs installed on this computer (the detected list, fakes in tests).
    pub(crate) fn installed(&self) -> Vec<String> {
        (self.detect)().into_iter().map(|d| d.kind).collect()
    }

    /// The program of an agent CLI on this computer (the detected list, fakes in tests), if it is installed.
    /// The agent CLIs found on this computer, by kind ("claude", "codex").
    pub(crate) fn cli_kinds(&self) -> Vec<String> {
        (self.detect)().into_iter().map(|d| d.kind).collect()
    }

    pub(crate) fn program_for(&self, agent: &str) -> Option<PathBuf> {
        (self.detect)()
            .into_iter()
            .find(|d| d.kind == agent)
            .map(|d| d.path)
    }

    /// The `await` channel of a side thread's turn, with who runs it (agent and model label) filled in.
    /// This run's socket secret: made from the OS random source the first time it is asked for, then the same.
    fn secret_for(&self, run_id: &str) -> String {
        self.secrets
            .lock()
            .unwrap()
            .entry(run_id.to_string())
            .or_insert_with(|| {
                let mut b = [0u8; 16];
                getrandom::fill(&mut b).expect("the OS random source");
                b.iter().map(|x| format!("{x:02x}")).collect()
            })
            .clone()
    }

    fn mint_secret() -> String {
        let mut b = [0u8; 32];
        getrandom::fill(&mut b).expect("the OS random source");
        b.iter().map(|x| format!("{x:02x}")).collect()
    }

    fn connector_secret_for(&self, run_id: &str, connector_id: &str) -> String {
        let mut tokens = self.connector_tokens.lock().unwrap();
        if let Some((token, _)) = tokens.iter().find(|(_, scope)| {
            matches!(scope, TokenScope::Connector { run_id: r, connector_id: c } if r == run_id && c == connector_id)
        }) {
            return token.clone();
        }
        loop {
            let token = Self::mint_secret();
            if tokens.contains_key(&token)
                || self.secrets.lock().unwrap().values().any(|s| s == &token)
            {
                continue;
            }
            tokens.insert(
                token.clone(),
                TokenScope::Connector {
                    run_id: run_id.into(),
                    connector_id: connector_id.into(),
                },
            );
            return token;
        }
    }

    fn register_connector_launches(
        &self,
        run_id: &str,
        launches: &[sequence_core::connectors::Launch],
    ) {
        let registered = launches
            .iter()
            .filter(|l| l.args.first().is_some_and(|a| a == "connector-run"))
            .map(|l| l.args[1..].to_vec())
            .collect();
        self.connector_runs
            .lock()
            .unwrap()
            .insert(run_id.into(), registered);
    }

    /// A tool count is a live, registered probe run too: its wrapper token is connector-scoped and dies with the probe.
    pub(crate) fn register_connector_probe(
        &self,
        launch: &sequence_core::connectors::Launch,
    ) -> (String, String) {
        let run_id = format!("connector-probe-{}", Self::mint_secret());
        self.fences
            .lock()
            .unwrap()
            .insert(run_id.clone(), Arc::new(RunFence::default()));
        let _ = self.secret_for(&run_id);
        self.register_connector_launches(&run_id, std::slice::from_ref(launch));
        let connector = launch
            .args
            .iter()
            .position(|a| a == "--id")
            .and_then(|i| launch.args.get(i + 1))
            .cloned()
            .unwrap_or_default();
        let token = self.connector_secret_for(&run_id, &connector);
        (run_id, token)
    }

    pub(crate) fn register_connector_probe_args(&self, run_id: &str, args: &[String]) {
        self.connector_runs
            .lock()
            .unwrap()
            .insert(run_id.into(), vec![args.to_vec()]);
    }

    pub(crate) fn release_connector_probe(&self, run_id: &str) {
        if let Some(fence) = self.fences.lock().unwrap().remove(run_id) {
            fence.revoke();
        }
        self.secrets.lock().unwrap().remove(run_id);
        self.connector_runs.lock().unwrap().remove(run_id);
        self.connector_tokens.lock().unwrap().retain(
            |_, scope| !matches!(scope, TokenScope::Connector { run_id: r, .. } if r == run_id),
        );
    }

    fn register_task(
        &self,
        task_id: &str,
        thread: i64,
        agent: &str,
        label: Option<&str>,
    ) -> watch::Sender<TaskResult> {
        let (tx, rx) = watch::channel(TaskResult {
            thread_id: Some(thread),
            agent: Some(agent.into()),
            model: label.map(String::from),
            ..TaskResult::new(task_id, TaskStatus::Running, "")
        });
        // A thread's next turn (`thread_message`) keeps its id: its receiver replaces the last turn's.
        if self
            .tasks
            .lock()
            .unwrap()
            .insert(task_id.into(), rx)
            .is_none()
        {
            self.task_order.lock().unwrap().push_back(task_id.into());
        }
        self.evict_settled_tasks();
        tx
    }

    /// One turn of a side thread: wait for a slot of its lead's batch, open its CLI, stream it, store and report its
    /// result to the lead, and answer `await`. A CLI that cannot start ends the turn as failed, said in the thread and to the
    /// lead, never a thread that looks like it is still working.
    fn run_child(self: Arc<Self>, c: ChildTurn) {
        crate::rt::spawn(async move {
            let live = self;
            let ChildTurn {
                tid,
                parent,
                task_id,
                agent,
                title,
                label,
                args,
                program,
                folder,
                run_id,
                depth,
                prompt,
                resume_prompt,
                permit,
                tx,
                isolate,
            } = c;
            // The lead's folder as recorded: a writing child's worktree is made from it below.
            let lead_folder = folder.clone();
            // Resolve once, before the child process starts, and use that exact root for both
            // execution and settle checks. If resolution fails, `open_in` fails closed below.
            let resolved_folder = folder
                .as_ref()
                .and_then(|path| std::fs::canonicalize(path).ok());
            let mut settle_project = resolved_folder
                .as_ref()
                .map(|path| path.to_string_lossy().into_owned());
            // Keep an unresolved `Some(path)` so open_in returns an error instead of falling
            // back to the application's working directory.
            let mut folder = resolved_folder.or(folder);
            let permit = match permit {
                Some(p) => p,
                None => live.slots.acquire(parent).await,
            };
            // Registered before its CLI opens, so a Stop from now on reaches it. A Stop that came while it was queued
            // (its own, or its lead's) holds: it does not start (security review of ux-w17, H2). The sender lives in
            // `children` until the thread ends (dropping it would fire `stop` at once).
            let (stop_tx, stop_rx) = oneshot::channel::<()>();
            if !live.children.register(tid, parent, stop_tx) {
                drop(permit);
                let mut text = "Stopped before it started.".to_string();
                let ev = AgentEvent::Exit {
                    code: Some(0),
                    duration_ms: 0,
                    stderr_tail: String::new(),
                    termination: None,
                };
                let proof_error = live
                    .store
                    .lock()
                    .unwrap()
                    .record_run_event_id(&run_id, tid, &agent, "d0", &ev);
                let (status, outcome) = match proof_error {
                    Ok(_) => (TaskStatus::Done, seq_providers::failover::Outcome::Stopped),
                    Err(error) => {
                        text = format!("{text} Could not persist the run exit: {error}");
                        (
                            TaskStatus::Failed,
                            seq_providers::failover::Outcome::Failed(text.clone()),
                        )
                    }
                };
                let _ = live
                    .events
                    .send("thread://event", json!({ "thread_id": tid, "event": ev }));
                live.children.finish(tid);
                let settle_error = settle_child(&live, tid, &run_id, None, &outcome).await;
                let wt = live.worktree_wrap_up(tid).await;
                live.finish_child(
                    tid,
                    parent,
                    &agent,
                    &title,
                    &text,
                    label.as_deref(),
                    status,
                    settle_error.as_deref(),
                    &task_id,
                    &tx,
                    wt,
                );
                live.clear_child_run(tid, &run_id);
                return;
            }
            let _ = live.store.lock().unwrap().set_status(tid, "running");
            // Counted from before its CLI starts until the thread ends, so the CLI is not updated under it.
            let active = ACTIVE.begin(&agent);
            let h = live.events.clone();
            // Polish 3.1 (D2): a writing side thread works in its own git worktree, made now that it has a slot (or found
            // again on a later turn), and its edits are judged against that folder. Outside a git repository it shares
            // its lead's folder, as before.
            let mut worktree_error = None;
            if isolate {
                let lv = live.clone();
                let from = lead_folder.clone();
                let made = crate::rt::spawn_blocking(move || lv.work_folder(tid, from.as_deref()))
                    .await
                    .map_err(|e| e.to_string())
                    .and_then(|r| r);
                match made {
                    Ok(Some(dir)) => {
                        if let Some(view) = live.worktree_note(tid).await {
                            live.emit_worktree(tid, "made", &view, json!({}));
                        }
                        let dir = std::fs::canonicalize(&dir).unwrap_or(dir);
                        live.hub.set_run_root(&run_id, dir.clone());
                        set_run_scratch_for(&live.hub, &run_id, &agent, &dir);
                        settle_project = Some(dir.to_string_lossy().into_owned());
                        folder = Some(dir);
                    }
                    Ok(None) => {}
                    Err(e) => worktree_error = Some(format!("its worktree could not be made: {e}")),
                }
            }
            let opened = match match worktree_error {
                Some(e) => Err(e),
                None => {
                    live.open_in_with_resume(&agent, program, tid, &run_id, depth, args, folder)
                        .await
                }
            } {
                Ok(s) => s,
                Err(message) => {
                    drop(active);
                    drop(permit);
                    live.children.finish(tid);
                    let mut text = crate::turn::start_failure(&agent, &message);
                    let mut proof_error = None;
                    for ev in [
                        AgentEvent::Error {
                            message: text.clone(),
                        },
                        AgentEvent::Exit {
                            code: Some(1),
                            duration_ms: 0,
                            stderr_tail: String::new(),
                            termination: None,
                        },
                    ] {
                        if let Err(error) = live
                            .store
                            .lock()
                            .unwrap()
                            .record_run_event_id(&run_id, tid, &agent, "d0", &ev)
                        {
                            proof_error.get_or_insert(error.to_string());
                        }
                        let _ = h.send("thread://event", json!({ "thread_id": tid, "event": ev }));
                    }
                    if let Some(error) = proof_error {
                        text = format!("{text}; run failure evidence could not be saved: {error}");
                    }
                    let settle_error = settle_child(
                        &live,
                        tid,
                        &run_id,
                        settle_project.clone(),
                        &seq_providers::failover::Outcome::Failed(text.clone()),
                    )
                    .await;
                    let wt = live.worktree_wrap_up(tid).await;
                    live.finish_child(
                        tid,
                        parent,
                        &agent,
                        &title,
                        &text,
                        label.as_deref(),
                        TaskStatus::Failed,
                        settle_error.as_deref(),
                        &task_id,
                        &tx,
                        wt,
                    );
                    live.clear_child_run(tid, &run_id);
                    return;
                }
            };
            let run_guard = live.run_guard(&run_id);
            let resume_context = opened.resume.clone();
            let prompt = if opened.resumed {
                resume_prompt.unwrap_or(prompt)
            } else {
                prompt
            };
            let session = opened.session;
            let (etx, erx) = mpsc::channel(256);
            let h2 = h.clone();
            let stop_live = live.clone();
            let pulse = Mutex::new(sequence_core::threadstatus::ChildPulse::default());
            let pumped = live.pump_with_resume(
                PumpRun {
                    run_id: run_id.clone(),
                    thread_id: tid,
                    agent: agent.clone(),
                    class: seq_usage::RunClass::Child,
                },
                erx,
                move |ev| {
                    // The lead's thread shows what this side thread is doing (`thread://child`).
                    if let Some(pulse) = pulse.lock().unwrap().after(parent, tid, &ev) {
                        let _ = h2.send("thread://child", pulse);
                    }
                    h2.send("thread://event", json!({ "thread_id": tid, "event": ev }))
                        .is_ok()
                },
                move |_| {
                    stop_live.children.stop_thread(tid);
                },
                resume_context,
            );
            let settle_run_id = run_id.clone();
            let (text, outcome) = live
                .drive_outcome(
                    session,
                    &agent,
                    tid,
                    run_id.clone(),
                    prompt,
                    None,
                    etx,
                    stop_rx,
                )
                .await;
            // The pump may still hold events the run sent last: they are stored before the lead is told it ended.
            let pump_result = pumped.await.unwrap_or_else(|e| Err(e.to_string()));
            if pump_result.is_err() {
                live.children.stop_thread(tid);
            }
            let (status, text, settlement_outcome) = match pump_result {
                Ok(()) => {
                    let (status, text) = task_result(&agent, &outcome, text);
                    (status, text, outcome)
                }
                Err(err) => (
                    TaskStatus::Failed,
                    err.clone(),
                    seq_providers::failover::Outcome::Failed(err),
                ),
            };
            run_guard.finish().await;
            drop(active);
            drop(permit);
            live.children.finish(tid);
            let settle_error = settle_child(
                &live,
                tid,
                &settle_run_id,
                settle_project,
                &settlement_outcome,
            )
            .await;
            let wt = live.worktree_wrap_up(tid).await;
            live.finish_child(
                tid,
                parent,
                &agent,
                &title,
                &text,
                label.as_deref(),
                status,
                settle_error.as_deref(),
                &task_id,
                &tx,
                wt,
            );
            live.clear_child_run(tid, &run_id);
        });
    }

    /// A task's receiver outlived its run for the app's whole life (one per delegated task, each holding its result
    /// text). Past [`TASKS_KEPT`], the oldest tasks that are no longer running are dropped; a running one never is.
    fn evict_settled_tasks(&self) {
        let mut tasks = self.tasks.lock().unwrap();
        let mut order = self.task_order.lock().unwrap();
        let mut keep = std::collections::VecDeque::new();
        while let Some(id) = order.pop_front() {
            let settled = tasks
                .get(&id)
                .is_none_or(|rx| rx.borrow().status != TaskStatus::Running);
            if tasks.len() > TASKS_KEPT && settled {
                tasks.remove(&id);
            } else if tasks.contains_key(&id) {
                keep.push_back(id);
            }
        }
        *order = keep;
    }

    fn clear_child_run(&self, thread_id: i64, run_id: &str) {
        let mut runs = self.child_runs.lock().unwrap();
        if runs
            .get(&thread_id)
            .is_some_and(|current| current == run_id)
        {
            runs.remove(&thread_id);
        }
    }

    /// A side thread's turn ended: its status, its result in the lead's thread (the pages and documents it made, which
    /// the lead's Library and chat list after a restart as well), the UI, and the lead's `await`, naming who made it and,
    /// for a writer in its own worktree, its branch and diff stat (`worktree`).
    #[allow(clippy::too_many_arguments)]
    fn finish_child(
        &self,
        tid: i64,
        parent: i64,
        agent: &str,
        title: &str,
        text: &str,
        label: Option<&str>,
        status: TaskStatus,
        settlement_error: Option<&str>,
        task_id: &str,
        tx: &watch::Sender<TaskResult>,
        worktree: Option<WorktreeView>,
    ) {
        let report = {
            let s = self.store.lock().unwrap();
            let _ = s.set_status(
                tid,
                if status == TaskStatus::Done {
                    "done"
                } else {
                    "failed"
                },
            );
            // A routine's run record ends with its thread (a no-op for every other thread).
            let ended = s
                .end_routine_run_of_thread(
                    tid,
                    if status == TaskStatus::Done {
                        "done"
                    } else {
                        "failed"
                    },
                    text,
                )
                .unwrap_or(false);
            if !ended && !s.is_routine_thread(tid) {
                crate::routines::event("thread_done");
            }
            sequence_core::runs::report_to_parent_with_settlement_error(
                &s,
                tid,
                parent,
                agent,
                title,
                text,
                label,
                settlement_error,
            )
            .ok()
        };
        let artifacts = report
            .as_ref()
            .map(|r| {
                r.artifacts
                    .iter()
                    .map(|a| a.title.clone())
                    .chain(
                        r.pages
                            .iter()
                            .filter_map(|p| p["title"].as_str().map(String::from)),
                    )
                    .collect()
            })
            .unwrap_or_default();
        let mut event = json!({ "parent": parent, "thread_id": tid, "task_id": task_id, "summary": text, "report": report });
        if let Some(view) = &worktree {
            event["worktree"] = json!(view);
        }
        let _ = self.events.send("thread://report", event);
        let (branch, diff) = worktree.map(|v| (v.branch, v.stat)).unzip();
        let receipt = report.as_ref().and_then(|r| r.receipt.clone());
        let _ = tx.send(TaskResult {
            level: receipt.as_ref().map(|r| r.level_words()),
            meta: receipt.as_ref().and_then(|r| r.meta()),
            thread_id: Some(tid),
            agent: Some(agent.into()),
            model: label.map(String::from),
            artifacts,
            branch,
            diff,
            ..TaskResult::new(task_id, status, text)
        });
    }

    /// A side thread of `parent`, started now or queued behind its batch: a lead's `delegate`, a person's message to an AI
    /// teammate (`teammate_ask`) or a teammate's routine. The thread is made in the parent's project folder, `thread://spawned`
    /// tells the UI, and its result reports to the parent. Returns the thread and the `await` task id.
    pub fn spawn_side(self: &Arc<Self>, sp: SideSpawn) -> Result<(i64, String), String> {
        self.spawn_side_in(sp, false)
    }

    /// [`Live::spawn_side`]; with `isolate` (a lead's writing `delegate`, polish 3.1) the thread works in its own git
    /// worktree when its lead's folder is in a git repository. It starts from the lead's working folder: its project, or
    /// the lead's own worktree when the lead is a writing side thread itself.
    pub fn spawn_side_in(
        self: &Arc<Self>,
        sp: SideSpawn,
        isolate: bool,
    ) -> Result<(i64, String), String> {
        self.spawn_side_at(sp, isolate, None)
    }

    /// [`Self::spawn_side_in`] in project folder `at` when it is given (a coding task handed off from a run that is not
    /// a coding thread), else in its lead's.
    pub fn spawn_side_at(
        self: &Arc<Self>,
        sp: SideSpawn,
        isolate: bool,
        at: Option<String>,
    ) -> Result<(i64, String), String> {
        let SideSpawn {
            parent,
            agent,
            run,
            prompt,
            title: asked_title,
            depth,
            judge,
            teammate,
            capped,
        } = sp;
        if !seq_providers::chat_runnable(&agent) {
            return Err(format!(
                "{} cannot run {agent} as a side agent yet",
                sequence_core::brand::PRODUCT
            ));
        }
        let live = self.clone();
        let program = live
            .program_for(&agent)
            .ok_or_else(|| format!("{agent} CLI not found on PATH"))?;
        let title = asked_title
            .as_deref()
            .map(str::trim)
            .filter(|t| !t.is_empty())
            .map(str::to_string)
            .unwrap_or_else(|| delegation_title(&prompt));
        let title = distinct_title(
            &live.store.lock().unwrap(),
            title,
            teammate.as_ref().map(|t| t.name.as_str()),
        );
        // Titled from its task's first words, it is named once made, as a new thread is.
        let from_task = asked_title
            .as_deref()
            .map(str::trim)
            .is_none_or(str::is_empty);
        let (task_words, made) = (prompt.clone(), title.clone());
        // #1042: a side thread for a Pilot at or over its spend limit is never made; the lead's call gets why.
        if let Some(t) = &teammate {
            crate::home::pilot_cap(&live.store.lock().unwrap(), Some(&live.data), &t.id)?;
        }
        // A free slot starts at once; a full batch makes the thread now (visible, `queued`, re-promptable) and starts it
        // when a slot frees. Ten threads asked for are ten threads on screen.
        let permit = live.slots.try_acquire(parent);
        // The side thread works in its lead's project folder (it ran in the app's own folder before).
        let (tid, folder, roster, run_id, project) = {
            let s = live.store.lock().unwrap();
            // The lead's workspace limits bind what is started beside it: a session, a teammate's ask, a routine and
            // a delegate alike (rules map, Nov 20 2026). An agent its admins bar never gets a thread.
            if let Some(why) = sequence_core::workspace_rules::agent_barred(&s, parent, &agent) {
                return Err(why);
            }
            // Checked under the same lock that makes the thread, so parallel delegates cannot both pass the cap.
            if capped {
                if let Some(cap) =
                    sequence_core::team::extra_child_cap(&s, parent, live.slots.limit())
                        .map_err(|e| e.to_string())?
                {
                    return Err(seq_mcp::HarnessError::ChildCap(cap).to_string());
                }
            }
            let named = at.is_some();
            let project = at.or_else(|| {
                s.thread(parent)
                    .ok()
                    .flatten()
                    .and_then(|t| t.project)
                    .filter(|p| !p.trim().is_empty())
            });
            let tid = s
                .create_thread_as(&title, &agent, Some(parent), "chat", project.as_deref())
                .map_err(|e| e.to_string())?;
            // Its own folder's workspace bars it too: the thread just made for it goes again.
            if let Some(why) = sequence_core::workspace_rules::agent_barred(&s, tid, &agent) {
                let _ = s.discard_thread(tid);
                return Err(why);
            }
            let run_id = live.run_ids.run_id(tid, &agent);
            s.add_run_message(&run_id, tid, "user", "text", &prompt)
                .map_err(|e| e.to_string())?;
            if let Some(t) = &teammate {
                let _ = s.add_message(tid, "agent", "teammate", &crate::teammates::marker(t));
            }
            if let Some(mark) = model_marker(&run) {
                let _ = s.add_message(tid, "agent", "model", &mark);
            }
            let _ = s.set_status(
                tid,
                if permit.is_some() {
                    "running"
                } else {
                    "queued"
                },
            );
            let roster = s.teammates().unwrap_or_default();
            // A lead that works in its own worktree hands its children that folder (its work so far is there).
            let lead_dir = s
                .thread_worktree(parent)
                .ok()
                .flatten()
                .map(|(dir, _)| PathBuf::from(dir))
                .filter(|dir| dir.is_dir() && !named);
            // The project is kept beside the working folder: a lead's worktree stands in for the folder, and the
            // folder's own policy is keyed by the project.
            let folder = lead_dir.or(project.clone().map(PathBuf::from));
            (tid, folder, roster, run_id, project)
        };
        live.child_runs.lock().unwrap().insert(tid, run_id.clone());
        match judge {
            // A side thread is judged like the run that started it (an unattended lead stays unattended).
            Judge::Inherit(from) => live.hub.inherit_run(&from, &run_id),
            // The person who asked it, in their mode for this chat.
            Judge::Mode(m) => live.hub.set_run_mode(&run_id, m),
            // A routine: nobody is there now, so it is judged unattended in its pilot's mode, and what that
            // mode still asks waits for the owner.
            Judge::Held {
                hold_ms,
                grant,
                mode,
            } => {
                live.hub.set_run_held_with_mode(&run_id, hold_ms, mode);
                if let Some(k) = grant {
                    live.hub.grant_once(&run_id, k);
                }
            }
        }
        // After the mode is set, so the ceilings bind under it whoever judged the run: the lead's workspace and its own
        // thread's (each's policy and own access; a delegate into another workspace's folder is held by both), then the
        // folder's own, as a turn pins them.
        let store = live.store.lock().unwrap_or_else(|e| e.into_inner());
        sequence_core::workspace_rules::pin_workspace(&live.hub, &store, parent, &run_id);
        sequence_core::workspace_rules::pin_workspace(&live.hub, &store, tid, &run_id);
        drop(store);
        apply_project_policy(
            &live.hub,
            &live.store.lock().unwrap(),
            &run_id,
            project.as_deref(),
        );
        apply_guardrails(&live.hub, &live.store.lock().unwrap(), &run_id);
        if let Some(t) = &teammate {
            apply_setup(&live.hub, &live.store.lock().unwrap(), &run_id, t);
        }
        // The folder the child's edits are judged against (polish 0.5): its lead's project folder.
        if let Some(root) = folder
            .as_deref()
            .and_then(|f| std::fs::canonicalize(f).ok())
        {
            set_run_scratch_for(&live.hub, &run_id, &agent, &root);
            live.hub.set_run_root(&run_id, root);
        }
        let task_id = sequence_core::team::task_id(tid);
        let mate = teammate.as_ref().map(crate::teammates::view);
        let mut spawned = json!({ "parent": parent, "thread_id": tid, "agent": agent, "title": title, "prompt": prompt, "task_id": task_id, "model": run.model, "effort": run.effort, "model_label": run.label, "queued": permit.is_none(), "teammate": mate });
        // A writer in a git project gets its own worktree on this branch as it starts (polish 3.1).
        if isolate && folder.as_deref().is_some_and(worktree::is_repo) {
            let prefix = {
                let s = live.store.lock().unwrap();
                let ws = s.thread_workspace(tid).ok().flatten();
                sequence_core::settings::branch_prefix(&s, ws.as_deref())
            };
            spawned["worktree"] = json!({ "branch": format!("{prefix}{tid}") });
        }
        let _ = live.events.send("thread://spawned", spawned);
        let tx = live.register_task(&task_id, tid, &agent, run.label.as_deref());
        // Queued under its lead now, so a Stop before its slot frees holds (when the lead is already stopped it is
        // stopped too, and `run_child` ends it before it starts).
        live.children.queue(tid, parent);
        // Its persona, the other teammates and its own memory for this workspace (wave 43).
        let brief = teammate.as_ref().map(|t| {
            let s = live.store.lock().unwrap();
            let project = folder.as_ref().map(|f| f.to_string_lossy().into_owned());
            crate::teammates::brief_with_memory(&s, t, &roster, project.as_deref(), false)
        });
        // A new side thread's first turn starts its vendor session, knowing how the chat that asked for it ended; its
        // thread shows the task as asked.
        let prompt =
            sequence_core::team::with_lead_context(&live.store.lock().unwrap(), parent, &prompt);
        let prompt = turn_prompt(&agent, false, brief.as_deref(), &prompt);
        live.clone().run_child(ChildTurn {
            tid,
            parent,
            task_id: task_id.clone(),
            agent,
            title,
            label: run.label.clone(),
            args: run.args,
            program,
            folder,
            run_id,
            depth,
            prompt,
            resume_prompt: None,
            permit,
            tx,
            isolate,
        });
        if from_task {
            live.name_side(tid, task_words, made);
        }
        Ok((tid, task_id))
    }

    /// Names side thread `tid`, made as `made` from its task's first words, from `task` as a new thread is named
    /// ([`crate::naming::name_on`]), in the background: the name lands only while the title is still `made`.
    fn name_side(self: &Arc<Self>, tid: i64, task: String, made: String) {
        let live = self.clone();
        crate::rt::spawn(async move {
            let Some(title) = crate::naming::name_on(&live, tid, &task, "").await.title else {
                return;
            };
            let renamed = {
                let s = live.store.lock().unwrap();
                s.thread(tid)
                    .ok()
                    .flatten()
                    .is_some_and(|t| t.title == made)
                    && s.rename_thread(tid, &title).unwrap_or(false)
            };
            if renamed {
                let _ = live.events.send(
                    "thread://renamed",
                    json!({ "thread_id": tid, "title": title }),
                );
            }
        });
    }

    /// A side thread of `parent` for a teammate on another of the person's computers (docs/PEER-CHATS-PLAN.md 17d): made
    /// here like any side thread (so it shows and `await` waits on it), but nothing runs here; the peer glue sends the
    /// prompt into the link's chat and brings its events and answer back ([`Live::remote_event`], [`Live::end_remote`]).
    pub fn open_remote(
        self: &Arc<Self>,
        parent: i64,
        t: &sequence_core::teammates::Teammate,
        prompt: &str,
    ) -> Result<(i64, String), String> {
        let title = delegation_title(prompt);
        let (tid, task_id) = {
            let s = self.store.lock().unwrap();
            let project = s
                .thread(parent)
                .ok()
                .flatten()
                .and_then(|t| t.project)
                .filter(|p| !p.trim().is_empty());
            s.create_remote_task(
                &title,
                &t.agent,
                parent,
                project.as_deref(),
                prompt,
                &crate::teammates::marker(t),
            )
            .map_err(|e| e.to_string())?
        };
        let mate = crate::teammates::view(t);
        let device = t.device.as_ref().map(|d| d.name.clone());
        let _ = self.events.send("thread://spawned", json!({ "parent": parent, "thread_id": tid, "agent": t.agent, "title": title, "prompt": prompt, "task_id": task_id, "model": t.model, "queued": false, "teammate": mate, "device": device }));
        let tx = self.register_task(&task_id, tid, &t.agent, t.model.as_deref());
        self.remote.lock().unwrap().insert(
            task_id.clone(),
            RemoteSide {
                tid,
                parent,
                agent: t.agent.clone(),
                title,
                tx,
                peer_key: None,
                chat_id: None,
                run_id: None,
                message_id: None,
                binding_durable: false,
            },
        );
        Ok((tid, task_id))
    }

    /// One event of a remote side thread's run, shown in its thread like a local one's.
    pub fn remote_event(&self, thread: i64, ev: &Value) {
        let _ = self.events.send(
            "thread://event",
            json!({ "thread_id": thread, "event": ev }),
        );
    }

    /// Persist the exact peer binding after the outbox entry has been committed. The in-memory binding is set first so
    /// a fast peer response remains verifiable if the Store write itself fails; after a restart, only the durable one is used.
    pub fn bind_remote_task(
        &self,
        task_id: &str,
        peer_key: &str,
        chat_id: &str,
        run_id: &str,
        message_id: &str,
    ) -> Result<(), String> {
        {
            let mut remote = self.remote.lock().unwrap();
            let r = remote
                .get_mut(task_id)
                .ok_or("remote task disappeared before binding")?;
            if r.peer_key.as_deref().is_some_and(|x| x != peer_key)
                || r.chat_id.as_deref().is_some_and(|x| x != chat_id)
                || r.run_id.as_deref().is_some_and(|x| x != run_id)
                || r.message_id.as_deref().is_some_and(|x| x != message_id)
            {
                return Err("remote task binding changed".into());
            }
            r.peer_key = Some(peer_key.into());
            r.chat_id = Some(chat_id.into());
            r.run_id = Some(run_id.into());
            r.message_id = Some(message_id.into());
        }
        let mut r = self
            .remote
            .lock()
            .unwrap()
            .get(task_id)
            .cloned()
            .ok_or("remote task disappeared before binding")?;
        self.ensure_remote_binding_durable(task_id, &mut r)
    }

    fn ensure_remote_binding_durable(
        &self,
        task_id: &str,
        r: &mut RemoteSide,
    ) -> Result<(), String> {
        let (Some(peer), Some(chat), Some(run), Some(message)) = (
            r.peer_key.as_deref(),
            r.chat_id.as_deref(),
            r.run_id.as_deref(),
            r.message_id.as_deref(),
        ) else {
            return Err("remote task has no complete peer binding".into());
        };
        let bound = self
            .store
            .lock()
            .unwrap()
            .bind_remote_task(task_id, peer, chat, run, message)
            .map_err(|e| e.to_string())?;
        if !bound {
            let saved = self
                .store
                .lock()
                .unwrap()
                .remote_task(task_id)
                .map_err(|e| e.to_string())?;
            if !saved.is_some_and(|s| remote_binding_matches(&s, peer, chat, run, message)) {
                return Err("remote task binding could not be persisted".into());
            }
        }
        r.binding_durable = true;
        if let Some(current) = self.remote.lock().unwrap().get_mut(task_id) {
            current.binding_durable = true;
        }
        Ok(())
    }

    /// A local ask setup failure is terminal for the child, but it has no peer receipt binding.
    pub fn fail_remote(&self, task_id: &str, text: &str) -> bool {
        let Some(r) = self.remote.lock().unwrap().get(task_id).cloned() else {
            return false;
        };
        let committed = match self.store.lock().unwrap().finish_remote_task(
            task_id,
            sequence_core::store::RemoteTaskOutcome::Failed,
            text,
        ) {
            Ok(committed) => committed,
            Err(e) => {
                let message = format!(
                    "Could not save linked-computer setup failure: {e}. This task is unresolved and will be marked unknown after restart."
                );
                self.remote_event(
                    r.tid,
                    &json!(AgentEvent::Error {
                        message: message.clone()
                    }),
                );
                // There is no peer binding or terminal retry source for a setup failure. Resolve the current waiter
                // explicitly, and remove the unbound in-memory association so it cannot wait forever or accept a
                // later unrelated peer event. The durable pending row is conservatively recovered as unknown.
                fail_remote_waiter(&r, task_id, &message);
                self.remote.lock().unwrap().remove(task_id);
                return false;
            }
        };
        if !committed {
            let message = "The linked-computer setup failed, but its child failure could not be committed; this task is unresolved and will be marked unknown after restart.";
            self.remote_event(
                r.tid,
                &json!(AgentEvent::Error {
                    message: message.into()
                }),
            );
            fail_remote_waiter(&r, task_id, message);
            self.remote.lock().unwrap().remove(task_id);
            return false;
        }
        self.remote.lock().unwrap().remove(task_id);
        self.finish_child(
            r.tid,
            r.parent,
            &r.agent,
            &r.title,
            text,
            None,
            TaskStatus::Failed,
            None,
            task_id,
            &r.tx,
            None,
        );
        true
    }

    /// The linked run ended. Only a matching peer/chat/run/message binding may settle the local child. A task the app's
    /// restart left unknown is settled by a late result only when it was bound before the restart and the result names
    /// that same binding ([`Store::finish_late_remote_task`]); any other late result leaves it unknown.
    #[allow(clippy::too_many_arguments)]
    pub fn end_remote(
        &self,
        task_id: &str,
        peer_key: &str,
        chat_id: &str,
        run_id: &str,
        message_id: &str,
        thread_hint: Option<i64>,
        outcome: &PeerOutcome,
        text: &str,
    ) -> Result<bool, String> {
        let authoritative = outcome.kind != PeerOutcomeKind::Unknown;
        let terminal_outcome = match outcome.kind {
            PeerOutcomeKind::Finished => sequence_core::store::RemoteTaskOutcome::Completed,
            PeerOutcomeKind::Stopped => sequence_core::store::RemoteTaskOutcome::Stopped,
            PeerOutcomeKind::Failed | PeerOutcomeKind::Limited => {
                sequence_core::store::RemoteTaskOutcome::Failed
            }
            PeerOutcomeKind::Unknown => return Ok(false),
        };
        let ok = terminal_outcome == sequence_core::store::RemoteTaskOutcome::Completed;
        if !authoritative {
            return Ok(false);
        }
        let mut late = false;
        let mut r = if let Some(r) = self.remote.lock().unwrap().get(task_id).cloned() {
            let matches = r.peer_key.as_deref() == Some(peer_key)
                && r.chat_id.as_deref() == Some(chat_id)
                && r.run_id.as_deref() == Some(run_id)
                && r.message_id.as_deref() == Some(message_id);
            if !matches {
                self.remote_event(r.tid, &json!(AgentEvent::Error { message: "A linked-computer result did not match its saved peer, chat, run and prompt.".into() }));
                return Ok(false);
            }
            r
        } else {
            let saved = match self.store.lock().unwrap().remote_task(task_id) {
                Ok(saved) => saved,
                Err(e) => {
                    if let Some(tid) = thread_hint {
                        self.remote_event(
                            tid,
                            &json!(AgentEvent::Error {
                                message: format!("Could not load linked-computer task: {e}")
                            }),
                        );
                    }
                    return Err(e.to_string());
                }
            };
            let Some(saved) = saved else {
                if let Some(tid) = thread_hint {
                    self.remote_event(
                        tid,
                        &json!(AgentEvent::Error {
                            message: "The linked-computer result has no durable task association."
                                .into()
                        }),
                    );
                }
                return Ok(false);
            };
            if remote_state_is_terminal(&saved.state)
                && remote_binding_matches(&saved, peer_key, chat_id, run_id, message_id)
            {
                return Ok(remote_state_matches_outcome(
                    &saved.state,
                    saved.terminal_outcome.as_deref(),
                    terminal_outcome,
                ));
            }
            if saved.state != "unknown"
                || !remote_binding_matches(&saved, peer_key, chat_id, run_id, message_id)
            {
                self.remote_event(saved.thread_id, &json!(AgentEvent::Error {
                    message: "The linked-computer result arrived after restart; this task remains unknown.".into(),
                }));
                return Ok(false);
            }
            // The linked computer finished after this app closed and started again: its result is the child's. Nobody in
            // this process waits on it; the lead's `await` reads it from the store.
            late = true;
            RemoteSide {
                tid: saved.thread_id,
                parent: saved.parent_id,
                agent: saved.agent,
                title: saved.title,
                tx: watch::channel(TaskResult::new(task_id, TaskStatus::Running, "")).0,
                peer_key: saved.peer_key,
                chat_id: saved.chat_id,
                run_id: saved.run_id,
                message_id: saved.message_id,
                binding_durable: true,
            }
        };
        if !r.binding_durable {
            if let Err(e) = self.ensure_remote_binding_durable(task_id, &mut r) {
                self.remote_event(
                    r.tid,
                    &json!(AgentEvent::Error {
                        message: format!("Could not save linked-computer task binding: {e}")
                    }),
                );
                return Err(e);
            }
        }
        match self.store.lock().unwrap().remote_task(task_id) {
            Ok(Some(saved)) if remote_state_is_terminal(&saved.state) => {
                let same =
                    remote_state_matches_outcome(
                        &saved.state,
                        saved.terminal_outcome.as_deref(),
                        terminal_outcome,
                    ) && remote_binding_matches(&saved, peer_key, chat_id, run_id, message_id);
                if same {
                    return Ok(true);
                }
                return Ok(false);
            }
            Ok(Some(_)) => (),
            Ok(None) => {
                self.remote_event(
                    r.tid,
                    &json!(AgentEvent::Error {
                        message: "The linked-computer result has no durable task association."
                            .into(),
                    }),
                );
                return Ok(false);
            }
            Err(e) => {
                self.remote_event(
                    r.tid,
                    &json!(AgentEvent::Error {
                        message: format!("Could not load linked-computer task: {e}")
                    }),
                );
                return Err(e.to_string());
            }
        }
        let saved = {
            let s = self.store.lock().unwrap();
            if late {
                s.finish_late_remote_task(
                    task_id,
                    [peer_key, chat_id, run_id, message_id],
                    terminal_outcome,
                    text,
                )
            } else {
                s.finish_remote_task(task_id, terminal_outcome, text)
            }
        };
        let committed = match saved {
            Ok(committed) => committed,
            Err(e) => {
                self.remote_event(
                    r.tid,
                    &json!(AgentEvent::Error {
                        message: format!("Could not save linked-computer result: {e}")
                    }),
                );
                return Err(e.to_string());
            }
        };
        if !committed {
            // Unknown, mismatched, missing, duplicate or conflicting receipts never synthesize a terminal result.
            return Ok(false);
        }
        self.remote.lock().unwrap().remove(task_id);
        // The stream Exit is withheld until the same transaction has stored the child result and final status.
        self.remote_event(
            r.tid,
            &json!(AgentEvent::Exit {
                code: Some(if ok || matches!(&outcome.kind, PeerOutcomeKind::Stopped) {
                    0
                } else {
                    1
                }),
                duration_ms: 0,
                stderr_tail: String::new(),
                termination: matches!(&outcome.kind, PeerOutcomeKind::Stopped)
                    .then_some(seq_providers::ExitTermination::Stopped),
            }),
        );
        let status = if ok {
            TaskStatus::Done
        } else {
            TaskStatus::Failed
        };
        // Remote projects are not local execution roots. Persist an explicit unverified summary,
        // but never run the receiving machine's settle checks against an unknown project.
        let run_status = match &outcome.kind {
            PeerOutcomeKind::Finished => sequence_core::settle::RunStatus::Finished,
            PeerOutcomeKind::Stopped => sequence_core::settle::RunStatus::Stopped,
            PeerOutcomeKind::Failed | PeerOutcomeKind::Limited => {
                sequence_core::settle::RunStatus::Failed
            }
            PeerOutcomeKind::Unknown => sequence_core::settle::RunStatus::Open,
        };
        let settlement =
            crate::settlement::settle_without_project(&self.store, r.tid, run_id, run_status);
        let _ = self.events.send("thread://settlement", &settlement);
        self.finish_child(
            r.tid,
            r.parent,
            &r.agent,
            &r.title,
            text,
            None,
            status,
            settlement.persistence_error.as_deref(),
            task_id,
            &r.tx,
            None,
        );
        Ok(true)
    }

    fn usage_db(&self) -> Option<Arc<Mutex<seq_usage::Usage>>> {
        let mut g = self.usage.lock().unwrap();
        if g.is_none() {
            let _ = std::fs::create_dir_all(&self.data);
            *g = seq_usage::Usage::open(self.data.join("usage.db"), jiff::tz::TimeZone::system())
                .ok()
                .map(|u| Arc::new(Mutex::new(u)));
        }
        g.clone()
    }

    /// The account metadata peer streams must never carry: every config home this machine knows, the fallback
    /// home for `provider`, and the account ids themselves. Paths and ids stay local; only their scrubbed shape leaves.
    pub(crate) fn account_protection(&self, provider: &str) -> (Vec<PathBuf>, Vec<String>) {
        let accounts = self
            .accounts
            .with(|a| a.list().unwrap_or_default())
            .unwrap_or_default();
        let mut paths: Vec<PathBuf> = accounts.iter().map(|a| a.home.clone()).collect();
        paths.push(seq_accounts::default_home(provider, &self.home));
        let canonical: Vec<PathBuf> = paths
            .iter()
            .filter_map(|p| std::fs::canonicalize(p).ok())
            .collect();
        paths.extend(canonical);
        paths.sort();
        paths.dedup();
        let mut ids: Vec<String> = accounts.into_iter().map(|a| a.id).collect();
        ids.push(format!("default-{provider}"));
        ids.sort();
        ids.dedup();
        (paths, ids)
    }

    /// The account a thread runs on: its pin (manual switch), else its lead's pin (a side thread works on the account
    /// of the thread that started it), else the person's default for the nearest scope (project, workspace, global),
    /// else the provider's first account, else the CLI's default home. Never reads credentials: only the config dir
    /// is passed.
    pub fn account_for(&self, thread_id: i64, provider: &str) -> AccountEnv {
        let lineage = self.lineage(thread_id);
        let scopes = self.default_scopes(&lineage);
        if let Some(env) = self
            .accounts
            .with(|accounts| lineage_account(accounts, &lineage, &scopes, provider))
            .flatten()
        {
            return env;
        }
        // The CLI still uses its own default home. Naming HOME explicitly keeps a test boot's thrown-away home from
        // leaking the real user's sign-in into a probe; in the app this is the same path the child would inherit.
        let home_key = if cfg!(windows) { "USERPROFILE" } else { "HOME" };
        AccountEnv {
            account_id: format!("default-{provider}"),
            provider: provider.into(),
            config_dir: seq_accounts::default_home(provider, &self.home),
            env: vec![(home_key.to_string(), self.home.display().to_string())].into(),
        }
    }

    /// The scopes a default account is looked up in for a thread's `lineage`, nearest first: the registered project of
    /// each thread along it (by folder), the workspaces those projects are linked into (by id), then `global`. The app
    /// links a project into a workspace by its folder (App.tsx `wsLink`), so a link names either the id or the folder.
    fn default_scopes(&self, lineage: &[i64]) -> Vec<String> {
        let s = self.store.lock().unwrap();
        let projects = s.projects().unwrap_or_default();
        let mut found: Vec<&sequence_core::store::ProjectRow> = vec![];
        for t in lineage {
            let Some(folder) = s.thread(*t).ok().flatten().and_then(|t| t.project) else {
                continue;
            };
            if let Some(p) = projects.iter().find(|p| same_folder(&p.path, &folder)) {
                if !found.iter().any(|f| f.id == p.id) {
                    found.push(p);
                }
            }
        }
        let mut out: Vec<String> = found.iter().map(|p| format!("project:{}", p.id)).collect();
        let workspaces = if found.is_empty() {
            vec![]
        } else {
            s.workspaces(None).unwrap_or_default()
        };
        for p in &found {
            let mut ws: Vec<&str> = workspaces
                .iter()
                .filter(|w| {
                    w.projects
                        .iter()
                        .any(|x| *x == p.id || same_folder(x, &p.path))
                })
                .map(|w| w.id.as_str())
                .collect();
            ws.sort_unstable();
            for id in ws {
                let k = format!("workspace:{id}");
                if !out.contains(&k) {
                    out.push(k);
                }
            }
        }
        out.push("global".into());
        out
    }

    /// A thread, then the thread that started it, and so on up to the lead: the pins that apply to it, nearest first.
    /// A thread the store does not know (0: the app's own calls) is itself alone.
    fn lineage(&self, thread_id: i64) -> Vec<i64> {
        let mut out = vec![thread_id];
        let s = self.store.lock().unwrap();
        let mut at = thread_id;
        while let Some(parent) = s.thread(at).ok().flatten().and_then(|t| t.parent_id) {
            // A cycle or a tree deeper than any lead makes: stop rather than loop.
            if out.contains(&parent) || out.len() >= 16 {
                break;
            }
            out.push(parent);
            at = parent;
        }
        out
    }

    /// A usage window of `account_id` reached 100 %: wake the turns that may fail over because of it.
    pub fn limit_reached(&self, account_id: &str) {
        let _ = self.limits.send(account_id.into());
    }

    /// Other agents this thread could continue on (see [`failover_candidates`]).
    fn failover_candidates(&self, current: &str, thread_id: i64) -> Vec<Candidate> {
        let lineage = self.lineage(thread_id);
        let usage = self.usage_db();
        let now = seq_accounts::now_ms();
        // The usage database is shared with log ingest: take its lock only for the limits read
        // of one account, never across the CLI status commands that make a candidate "signed in".
        let spent = |account_id: &str| {
            usage
                .as_ref()
                .and_then(|u| u.lock().ok())
                .and_then(|u| u.limits(Some(account_id), now).ok())
                .is_some_and(|l| l.iter().any(|s| s.used_pct >= 100.0))
        };
        let scopes = self.default_scopes(&lineage);
        // The project's order wins; else the chain set for this agent on Settings > Agents (T70).
        let order = {
            let s = self.store.lock().unwrap();
            s.thread(thread_id)
                .ok()
                .flatten()
                .and_then(|t| t.project)
                .and_then(|p| s.failover_order(&p).ok().flatten())
                .or_else(|| agent_order(&s, current))
        };
        // A turn never carries on with an agent the thread's workspace bars (rules map, Nov 20 2026).
        let ws_policy = workspace_policy_of(&self.store.lock().unwrap(), thread_id);
        // The cached accounts handle (audit 2026-11-18 item 3): no second open of accounts.db per failover.
        let mut found = self
            .accounts
            .with(|accounts| {
                failover_candidates_scoped(
                    accounts,
                    &spent,
                    &(self.detect)(),
                    current,
                    &lineage,
                    &scopes,
                    order.as_deref(),
                )
            })
            .unwrap_or_default();
        if let Some(p) = &ws_policy {
            found.retain(|c| p.agent_denial(&c.agent).is_none());
        }
        found
    }

    /// The agents of `have` (a service's agents, in the person's order for it) a turn on `current` can move to: found
    /// on this computer and not barred by the thread's workspace, as a failover candidate is.
    fn service_candidates(&self, have: &[&str], current: &str, thread_id: i64) -> Vec<Candidate> {
        let found = (self.detect)();
        let ws_policy = workspace_policy_of(&self.store.lock().unwrap(), thread_id);
        have.iter()
            .filter(|a| **a != current)
            .filter(|a| {
                ws_policy
                    .as_ref()
                    .is_none_or(|p| p.agent_denial(a).is_none())
            })
            .filter_map(|a| found.iter().find(|d| d.kind == *a))
            .map(|d| Candidate {
                agent: d.kind.clone(),
                program: d.path.clone(),
            })
            .collect()
    }

    /// The person's newest message on the thread: what a turn was asked to do.
    fn latest_ask(&self, thread_id: i64) -> Option<String> {
        let store = self.store.lock().unwrap();
        let msgs = store.text_messages(thread_id, 8).ok()?;
        msgs.into_iter().rfind(|m| m.role == "user").map(|m| m.body)
    }

    /// `agent`'s worst fresh plan window in percent on the account this thread runs it on:
    /// `pick_start`'s `used`. `None` when the usage store has nothing fresh, so a stale or
    /// missing reading never moves a turn.
    fn plan_used(&self, thread_id: i64, agent: &str, now: i64) -> Option<f64> {
        let account_id = self.account_for(thread_id, agent).account_id;
        let snapshots = self
            .usage_db()?
            .lock()
            .ok()?
            .limits(Some(&account_id), now)
            .ok()?;
        seq_usage::worst_used(&snapshots, agent, now)
    }

    /// The plan-aware start ([`pick_start`], gated by the same `failover` opt-in the limit path
    /// gets): a fresh reading that puts the chosen agent's worst plan window at or over
    /// [`PREEMPT_AT`] begins the turn on the candidate with the most room — the same take-over,
    /// packed handoff, runlog line and thread note a mid-turn limit uses. Anything not known for
    /// sure keeps the chosen agent: a stale or missing reading, no candidate, a take-over that
    /// cannot open (a fresh session of the chosen agent then). Returns the session, agent and
    /// prompt the turn runs with, and whether it moved (a moved session is not kept warm under the
    /// first agent's key); the turn's outcome when Stop or a failed reopen ends it here.
    #[allow(clippy::too_many_arguments)]
    async fn preempt_start(
        self: &Arc<Self>,
        host: &LiveHost,
        mut session: Box<dyn Session>,
        agent: &str,
        prompt: String,
        failover: &Failover,
        out: &mpsc::Sender<AgentEvent>,
        stop: &mut oneshot::Receiver<()>,
    ) -> Result<(Box<dyn Session>, String, String, bool), fo::Outcome> {
        let now = seq_accounts::now_ms();
        let used = |a: &str| self.plan_used(host.thread_id, a, now);
        if used(agent).is_none_or(|u| u < PREEMPT_AT) {
            return Ok((session, agent.into(), prompt, false));
        }
        let candidates = tokio::select! {
            _ = &mut *stop => return Ok((session, agent.into(), prompt, false)),
            c = fo::Host::candidates(host, agent) => c,
        };
        let Some(c) = pick_start(agent, &candidates, used, PREEMPT_AT) else {
            return Ok((session, agent.into(), prompt, false));
        };
        let to = c.agent.clone();
        // The chosen agent's slot goes first, as at a limit: held while the candidate waits for one, two turns
        // moving at once on a full pool wait on each other for good.
        session.close().await;
        drop(session);
        let opened = tokio::select! {
            _ = &mut *stop => return Err(fo::Outcome::Stopped),
            s = fo::Host::open(host, &c.agent, &c.program) => s,
        };
        let next = match opened {
            Ok(s) => s,
            Err(e) => {
                eprintln!("[live] plan-aware start on {to} could not open a session: {e}");
                let program = (self.detect)().into_iter().find(|d| d.kind == agent);
                let Some(d) = program else {
                    return Err(fo::Outcome::Failed(e));
                };
                return fo::Host::open(host, agent, &d.path)
                    .await
                    .map(|s| (s, agent.into(), prompt, false))
                    .map_err(fo::Outcome::Failed);
            }
        };
        let note = note_why(agent, &to, Why::Preempt);
        if let Some(hook) = &failover.on_switch {
            hook(agent, &to, &note);
        }
        let _ = out
            .send(AgentEvent::Failover {
                from: agent.into(),
                to: to.clone(),
                note,
            })
            .await;
        let _ = out
            .send(AgentEvent::ProviderSwitch {
                from: agent.into(),
                to: to.clone(),
                reason: "preempt".into(),
            })
            .await;
        Ok((next, to, (failover.handoff)(agent, ""), true))
    }

    /// Failover for one turn: the packed context is rebuilt from the snapshot taken when the turn
    /// started, plus whatever the agent had replied when it ran out.
    pub fn failover(
        &self,
        thread_id: i64,
        memory: Vec<MemoryItem>,
        history: Vec<Message>,
        user: String,
    ) -> Failover {
        let log = self
            .data
            .join("runlogs")
            .join(format!("{thread_id}.jsonl"))
            .to_string_lossy()
            .replace('\\', "/");
        let root = self.data.join("runlogs");
        // SEQ_CONTINUE_FROM=0 falls back to the plain handoff: the switch and its error stay out of the log.
        let log_switch = std::env::var("SEQ_CONTINUE_FROM").map_or(true, |v| v != "0");
        Failover {
            limits: self.limits.subscribe(),
            on_switch: log_switch.then(|| -> seq_providers::failover::SwitchHook {
                Box::new(move |from, to, message| {
                    sequence_core::runlog::sink_switch(&root, thread_id, from, to, message)
                })
            }),
            // The agent taking over starts a fresh session of whichever vendor is next, so it gets the tools note (its
            // role brief belonged to the first agent). Only a Claude taking over reads it twice, there and in MCP. A
            // request for a new app keeps the app rule as the prompt's last paragraph ([`chat_turn_prompt`]).
            // The continue header names this thread's run log so the next provider retrieves instead of asking.
            handoff: Box::new(move |from, partial| {
                let prompt = sequence_core::context::with_noted_preamble(
                    None,
                    &sequence_core::context::pack_handoff_at(
                        &memory,
                        &history,
                        &user,
                        &sequence_core::failover::agent_label(from),
                        partial,
                        24_000,
                        Some(&log),
                    )
                    .prompt,
                );
                seq_providers::brief::with_app_rule(prompt, &user)
            }),
        }
    }

    /// The end of a chat turn: its settlement ([`crate::settlement::settle`]) sent to the page as `thread://settlement`, with
    /// `app_url` set to the local URL of the reply's `App:` line ([`seq_providers::brief::app_url`]) when it has one, for
    /// the preview pane (docs/repo-to-app-plan.md slice 3).
    pub async fn settle_turn(
        &self,
        thread_id: i64,
        run_id: &str,
        project: Option<String>,
        outcome: &fo::Outcome,
        reply: &str,
    ) -> crate::settlement::SettlementNotice {
        let mut notice =
            crate::settlement::settle(self.store.clone(), thread_id, run_id, project, outcome)
                .await;
        notice.app_url = seq_providers::brief::app_url(reply);
        // Kept, so the preview opens it again after a restart; a later turn without one leaves it.
        if let Some(url) = &notice.app_url {
            let _ = self
                .store
                .lock()
                .unwrap()
                .set_kv(&app_url_key(thread_id), url);
        }
        let _ = self.events.send("thread://settlement", &notice);
        // A team check that failed goes back to the agent as its next turn (check_fix.rs).
        self.check_fix(thread_id, &notice.summary);
        notice
    }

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
        let how = Opening::Chat;
        self.open_with(
            agent, program, thread_id, run_id, 0, extra, project, how, None,
        )
        .await
    }

    /// [`Live::open_chat`], with the run's stop receiver racing the machine-wide slot wait.
    #[allow(clippy::too_many_arguments)]
    pub async fn open_chat_stoppable(
        self: &Arc<Self>,
        agent: &str,
        program: PathBuf,
        thread_id: i64,
        run_id: &str,
        extra: Vec<String>,
        project: Option<PathBuf>,
        stop: &mut oneshot::Receiver<()>,
    ) -> Result<OpenedSession, String> {
        let how = Opening::Chat;
        self.open_with(
            agent,
            program,
            thread_id,
            run_id,
            0,
            extra,
            project,
            how,
            Some(stop),
        )
        .await
    }

    #[allow(clippy::too_many_arguments)]
    async fn open_with(
        self: &Arc<Self>,
        agent: &str,
        program: PathBuf,
        thread_id: i64,
        run_id: &str,
        depth: u32,
        extra: Vec<String>,
        project: Option<PathBuf>,
        how: Opening<'_>,
        stop: Option<&mut oneshot::Receiver<()>>,
    ) -> Result<OpenedSession, String> {
        let (chat, mate) = match how {
            Opening::Chat => (true, None),
            Opening::Member(mate) => (false, Some(mate)),
            Opening::Run => (false, None),
        };
        // Establish cleanup ownership before any fallible project, resume, connector or private
        // config work. If setup fails, a fresh run is synchronously revoked by Drop; failover
        // opens reuse the existing fence and stay owned by their parent turn.
        let fresh_run = self.activate_run(run_id, thread_id);
        let open_guard = fresh_run.then(|| self.run_guard(run_id));
        let account = self.account_for(thread_id, agent);
        let account_id = account.account_id.clone();
        let mut spec = SessionSpec::new(program, account);
        if agent == "claude" {
            let settings = sequence_core::router::load(&self.data.join("agent-settings.json"));
            spec.account
                .env
                .extend(crate::agents::entrypoint_env(agent, &settings));
        }
        // Kept for the agent that may take this turn over at a limit (`take_over`): the same folder, model and effort.
        let (model, effort) = asked_in_args(agent, &extra);
        self.starts.lock().unwrap().insert(
            run_id.to_string(),
            TurnStart {
                agent: agent.to_string(),
                project: project.clone(),
                model,
                effort,
                depth,
            },
        );
        spec.args = agent_args(agent, extra);
        // A Codex account that is the person's own proxy names its provider in `-c` overrides (Nova never writes the
        // CLI's config files); every other account adds nothing.
        spec.args.extend(
            self.accounts
                .with(|a| a.cli_args(&account_id).unwrap_or_default())
                .unwrap_or_default(),
        );
        // The person's own launch arguments for this provider (Settings, Providers), after every one of Sequence's.
        spec.launch_args = crate::commands::launch_args_of(&self.store.lock().unwrap(), agent);
        let vault = self.provider_vault.lock().unwrap().clone();
        provider_env_into(
            &mut spec,
            &self.store.lock().unwrap(),
            vault.as_ref(),
            agent,
        );
        // A project folder that is gone is an error: the agent must never start in the app's own folder instead.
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
        } else if let Ok(cwd) = std::env::current_dir() {
            spec.cwd = cwd;
        }
        let (launches, strict) = self.connector_launches(agent, thread_id, run_id, depth, mate);
        // Codex stores these settings on the provider thread. A mode or Nova connector change
        // therefore invalidates the saved session instead of silently restoring old capabilities.
        spec.permission = Some(self.hub.run_mode(run_id));
        // Ask asks before an edit on Codex too: its read-only sandbox sends each write to the hub.
        spec.codex_ask_readonly = codex_ask_readonly(std::env::var("SEQ_CODEX_ASK_READONLY").ok());
        spec.setup_tools = self.hub.run_setup_tools(run_id);
        // Coding goes to coding threads: a run that is not one reads, and hands every code change to one through
        // `delegate`; a coding thread keeps every tool.
        {
            let s = self.store.lock().unwrap();
            let pilot = mate.is_some() || s.thread_teammate(thread_id).is_some();
            if sequence_core::groupchat::routes_code(&s, thread_id, pilot) {
                self.hub.set_run_codes_elsewhere(run_id);
                spec.codes_elsewhere = true;
            }
        }
        // A read only Pilot's Codex runs in its read-only sandbox, so every write reaches the hub, which refuses it.
        if self.hub.run_read_only(run_id) {
            spec.permission = Some(Mode::Ask);
            spec.codex_ask_readonly = true;
        }
        // The level the person chose for this agent reaches its CLI as the CLI's own setting while it is the run's mode.
        spec.access = crate::agents::saved_level(&self.store.lock().unwrap(), agent).map(|l| l.id);
        let shaped = self.session_identity(thread_id, agent, &account_id, &spec, &launches, strict);
        let resume = shaped
            .clone()
            .filter(|_| mate.is_none() && self.native_resume_on());
        let key = shaped.filter(|_| chat).map(|s| crate::sessions::Key {
            thread_id,
            agent: s.agent,
            account_id: s.account_id,
            cwd: s.cwd,
            config_id: s.config_id,
        });
        if let Some(key) = &key {
            // A placed run takes the thread's warm agent only in a folder this computer still shares, as it is now
            // (`peers::commands::vet_placed_open`); refused, that agent closes.
            if let Err(error) =
                crate::peers::commands::vet_placed_open(&self.store, thread_id, &spec.cwd)
            {
                let taken = self.sessions.take(key, std::time::Instant::now());
                self.close_warm(taken.close.into_iter().chain(taken.hit).collect())
                    .await;
                if let Some(guard) = open_guard {
                    guard.finish().await;
                }
                return Err(error);
            }
            if let Some(warm) = self.take_warm(key, run_id, resume.clone()).await {
                if let Some(guard) = open_guard {
                    guard.disarm();
                }
                return Ok(warm);
            }
        }
        // A chat session's `seqd mcp` and connector wrappers get an identity of their own, which later turns on the same
        // process serve ([`Live::current_run`]); any other session's is its run id.
        let identity = match &key {
            Some(_) => self.run_ids.run_id(thread_id, agent),
            None => run_id.to_string(),
        };
        let (launches, strict) = if identity == run_id {
            (launches, strict)
        } else {
            self.connector_launches(agent, thread_id, &identity, depth, mate)
        };
        let mut unclaimed =
            Unclaimed((identity != run_id).then(|| (self.as_ref(), identity.clone())));
        if let Some(identity) = &resume {
            // A chat turn sets another agent's saved session aside for the way back (context handoff); any other
            // open (failover's) consumes what it finds.
            let s = self.store.lock().unwrap();
            let (cwd, config) = (&identity.cwd, &identity.config_id);
            spec.resume = if chat {
                s.take_seat_resume(thread_id, agent, &account_id, cwd, config)
            } else {
                s.take_resume(thread_id, agent, &account_id, cwd, config)
            }
            .map_err(|e| e.to_string())?;
        } else if mate.is_none() {
            // A group member's run leaves the shared thread's saved session alone.
            // Disabling native resume (or being unable to verify this turn's identity) must not
            // leave an older ID eligible if the setting is re-enabled after a fresh turn.
            self.store
                .lock()
                .unwrap()
                .clear_resume(thread_id)
                .map_err(|e| e.to_string())?;
        }
        if agent == "claude" {
            let seqd = self.seqd.to_string_lossy().into_owned();
            spec.args.push("--mcp-config".into());
            spec.args.push(seq_mcp::claude_mcp_config(
                &seqd,
                &self.socket.to_string_lossy(),
                &identity,
                depth,
            ));
            spec.settings = Some(seq_usage::statusline_settings(
                &self.seqd,
                &account_id,
                Some(&self.data),
            ));
            if let Some(u) = self.usage_db() {
                spec.limit_sink = Some(LimitSink(seq_usage::live_sink(u, &account_id)));
            }
        }
        // The session's own server list (Claude's init `mcp_servers`, an ACP agent's step titles) becomes the
        // account's `brought` record (#568): names and states only, replaced on every report.
        // An agent with no Nova account (Devin) keeps its record by its name.
        // Weak: a session kept warm lives inside this app, and a strong handle here would keep both for good.
        let (live, account, who) = (Arc::downgrade(self), account_id.clone(), agent.to_string());
        spec.brought_sink = Some(seq_providers::BroughtSink(Arc::new(move |servers| {
            let Some(live) = live.upgrade() else { return };
            if seq_accounts::PROVIDERS.contains(&who.as_str()) {
                live.accounts.with(|a| {
                    if let Err(error) = a.set_brought(&account, &servers) {
                        eprintln!("could not record the account's session servers: {error}");
                    }
                });
            } else if let Err(error) =
                crate::connectors::save_agent_brought(&live.data, &who, &servers)
            {
                eprintln!("could not record {who}'s session servers: {error}");
            }
        })));
        configure_harness_mcp(&mut spec, agent, &self.seqd, &self.socket, &identity, depth);
        let secret = self.secret_for(&identity);
        if let Some(m) = spec.mcp_servers.iter_mut().find(|m| m.name == "seq") {
            m.env
                .retain(|(key, _)| !key.eq_ignore_ascii_case("SEQ_RUN_TOKEN"));
            m.env.push(("SEQ_RUN_TOKEN".into(), secret));
        }
        // One MCP server per agent (ticket 1053): the thread's tools are served by `seq`, which gets the thread's scope
        // in its env instead of a second `seqd mcp thread` server.
        let mut launches = launches;
        let mut thread_scope = None;
        if let Some(i) = launches
            .iter()
            .position(|l| l.name == sequence_core::threadtools::SERVER)
        {
            let thread = launches.remove(i);
            thread_scope = sequence_core::threadtools::Scope::from_env(|k| {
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
        }
        scope_connector_launches(&mut launches, &self.seqd, |id| {
            self.connector_secret_for(&identity, id)
        });
        self.register_connector_launches(&identity, &launches);
        configure_connectors(&mut spec, agent, &launches, strict);
        if agent == "claude" {
            let secret = self.secret_for(&identity);
            let config_arg = spec
                .args
                .iter_mut()
                .position(|a| a == "--mcp-config")
                .and_then(|i| spec.args.get_mut(i + 1))
                .ok_or_else(|| "Claude MCP config was not configured".to_string())?;
            let config = Arc::new(
                seq_mcp::create_claude_mcp_config_file(config_arg, &secret)
                    .map_err(|e| format!("cannot create private MCP config: {e}"))?,
            );
            *config_arg = config.path().to_string_lossy().into_owned();
            spec.keepalive.push(config);
        }
        // Claude reads the environment notice from the `seq` server's instructions. Codex gets the same whole text in
        // `developerInstructions`; an ACP session gets its stable part first and the rules/card through W6.
        let transport = seq_providers::transport_for(agent);
        if transport != seq_providers::Transport::ClaudeStreamJson {
            spec.instructions = Some(
                self.environment_notice(
                    thread_scope.as_ref(),
                    run_id,
                    depth,
                    transport != seq_providers::Transport::Acp,
                )
                .await,
            );
        }
        if transport == seq_providers::Transport::Acp {
            spec.where_block = thread_scope.clone().map(|scope| {
                let store = self.store.clone();
                std::sync::Arc::new(move || {
                    store
                        .lock()
                        .ok()
                        .and_then(|store| seq_mcp::thread::scope_block(&store, &scope))
                }) as seq_providers::WhereBlock
            });
        }
        // The session's own identity serves this turn from its first harness call (`seqd mcp` lists its tools at start).
        if identity != run_id {
            self.open_identity(&identity, run_id);
        }
        // Codex maps the run's mode onto its approval policy and sandbox (Ask and Auto: workspace-write in the project
        // folder; Skip, which the person chose: no sandbox). An unattended run is judged as Ask.
        // The machine-wide agent slot (ticket 1054): idle warm CLIs give theirs up first, then the turn waits.
        let slot = match self.agent_slot(thread_id, depth, stop).await {
            Ok(slot) => slot,
            Err(error) => {
                drop(unclaimed);
                if let Some(guard) = open_guard {
                    guard.finish().await;
                }
                return Err(error);
            }
        };
        spec.keepalive.push(Arc::new(slot));
        // A run another of the person's computers placed in a folder here starts only in a folder this computer still
        // shares, checked now that the slot is held (`peers::commands::vet_placed_open`).
        if let Err(error) =
            crate::peers::commands::vet_placed_open(&self.store, thread_id, &spec.cwd)
        {
            drop(unclaimed);
            if let Some(guard) = open_guard {
                guard.finish().await;
            }
            return Err(error);
        }
        let (session, resumed) = match open_native_session(spec).await {
            Ok(opened) => opened,
            Err(error) => {
                drop(unclaimed);
                if let Some(guard) = open_guard {
                    guard.finish().await;
                }
                return Err(error);
            }
        };
        unclaimed.0 = None;
        if let Some(guard) = open_guard {
            guard.disarm();
        }
        Ok(OpenedSession {
            session,
            resumed,
            resume,
            warm: false,
            keep: key.map(|key| KeepTicket {
                key,
                identity,
                session_event: None,
                carry: Vec::new(),
            }),
        })
    }

    /// What a Codex or ACP run is told about Nova: the run's tools as the host lists them now; `with_card` decides whether the rules and card ride in the same text.
    async fn environment_notice(
        self: &Arc<Self>,
        scope: Option<&sequence_core::threadtools::Scope>,
        run_id: &str,
        depth: u32,
        with_card: bool,
    ) -> String {
        let Some(scope) = scope else {
            return seq_mcp::instructions_at(depth, seq_mcp::DEFAULT_MAX_DEPTH);
        };
        let caller = Caller {
            run_id: run_id.to_string(),
            depth,
        };
        let caps = seq_mcp::Harness::caps(&AppHarness(self.clone()), &caller).await;
        let store = self.store.lock().unwrap();
        let thread_tools = Some(scope.read_only);
        if with_card {
            seq_mcp::environment_text(&store, scope, caps, depth, thread_tools)
        } else {
            seq_mcp::environment_notice(&store, scope, caps, depth, thread_tools)
        }
    }

    /// The thread's warm session for `key`, serving `run_id` from now on; `None` when there is none to reuse. A warm
    /// session of the thread with another key, one idle too long, and one whose process ended are closed on the way.
    async fn take_warm(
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
    async fn agent_slot(
        &self,
        thread_id: i64,
        depth: u32,
        stop: Option<&mut oneshot::Receiver<()>>,
    ) -> Result<sequence_core::agent_slots::Slot, String> {
        let slots = sequence_core::agent_slots::global();
        if let Some(slot) = slots.try_acquire(depth) {
            return Ok(slot);
        }
        let prior = self
            .store
            .lock()
            .unwrap()
            .thread(thread_id)
            .ok()
            .flatten()
            .map(|t| t.status);
        let restore = |live: &Live| {
            if let Some(status) = prior.as_deref() {
                let _ = live.store.lock().unwrap().set_status(thread_id, status);
            }
        };
        let _ = self.store.lock().unwrap().set_status(thread_id, "queued");
        let _ = self.events.send(
            "thread://agent_slot",
            json!({"thread_id": thread_id, "running": slots.running(), "cap": slots.cap()}),
        );
        let _waiting = slots.waiting(thread_id);
        let acquire = slots.acquire(thread_id, depth);
        tokio::pin!(acquire);
        let result = if let Some(stop) = stop {
            tokio::select! {
                biased;
                _ = stop => Err(OPEN_STOPPED.to_string()),
                slot = &mut acquire => Ok(slot),
            }
        } else {
            Ok(acquire.await)
        };
        restore(self);
        result
    }

    async fn close_warm(&self, warm: Vec<crate::sessions::Warm>) {
        for mut w in warm {
            w.session.close().await;
            self.release_identity(&w.identity);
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

    /// `thread_fork`: branch the thread's conversation. The thread's own session — warm, else its stored vendor
    /// session reopened the way a turn resumes it — forks at the vendor; the branch it continues on becomes a new
    /// stored thread, kept warm and resumable by the fork's session id. The original keeps its old session id, so
    /// it still resumes. A thread with no vendor session yet, or one a turn still runs on, cannot fork.
    pub async fn fork_thread(self: &Arc<Self>, thread_id: i64) -> Result<i64, String> {
        let thread = {
            let s = self.store.lock().unwrap();
            s.thread(thread_id)
                .map_err(|e| e.to_string())?
                .ok_or_else(|| "There is no such thread".to_string())?
        };
        // A turn still owns the thread's session: there is nothing idle here to fork.
        if self.runs.lock().unwrap().values().any(|t| *t == thread_id) {
            return Err("A turn is still running in this thread".into());
        }
        // The stored vendor session id, read without consuming it: a cold open consumes it atomically, so a fork
        // that cannot happen puts it back for the original thread.
        let record = self
            .store
            .lock()
            .unwrap()
            .resume_record(thread_id)
            .map_err(|e| e.to_string())?;
        // The pinned session: warm from the thread's last turn, it forks in place (no new process).
        if let Some(warm) = self.sessions.remove_thread(thread_id) {
            return self.fork_session(thread, warm, None).await;
        }
        let Some(record) = record else {
            return Err("The thread has no session to fork yet".into());
        };
        // Cold: reopen the stored vendor session exactly as a turn would (native resume), then fork it there.
        let agent = thread.agent.clone();
        let program = self
            .detected()
            .into_iter()
            .find(|d| d.kind == agent)
            .map(|d| d.path)
            .ok_or_else(|| {
                crate::turn::not_connected(&agent)
                    .unwrap_or_else(|| format!("{agent} is not connected"))
            })?;
        let run_id = self.run_ids.run_id(thread_id, &agent);
        // A fork is a run of the same thread: the workspace policy bars its agent and caps it like a turn's (lane p7).
        let barred = sequence_core::workspace_rules::agent_barred(
            &self.store.lock().unwrap(),
            thread_id,
            &agent,
        );
        if let Some(why) = barred {
            return Err(why);
        }
        self.hub.set_run_mode(&run_id, self.hub.mode());
        sequence_core::workspace_rules::pin_workspace(
            &self.hub,
            &self.store.lock().unwrap_or_else(|e| e.into_inner()),
            thread_id,
            &run_id,
        );
        // A fork is a run of the same thread: the folder's own policy caps and holds it like a turn's.
        apply_project_policy(
            &self.hub,
            &self.store.lock().unwrap(),
            &run_id,
            thread.project.as_deref(),
        );
        let folder = thread
            .project
            .as_deref()
            .filter(|p| !p.is_empty())
            .map(PathBuf::from);
        let mut opened = match self
            .open_chat(&agent, program, thread_id, &run_id, vec![], folder)
            .await
        {
            Ok(o) => o,
            Err(error) => {
                self.restore_resume(thread_id, &record);
                return Err(error);
            }
        };
        let guard = self.run_guard(&run_id);
        let out = match opened.keep {
            Some(keep) if opened.warm || opened.resumed => {
                let warm = crate::sessions::Warm {
                    key: keep.key,
                    session: opened.session,
                    identity: keep.identity,
                    session_event: keep.session_event,
                    last_used: std::time::Instant::now(),
                };
                self.fork_session(thread, warm, Some(&record)).await
            }
            Some(keep) => {
                // A fresh session holds none of the thread's conversation: nothing to fork.
                opened.session.close().await;
                self.release_identity(&keep.identity);
                self.restore_resume(thread_id, &record);
                Err("The thread's session could not be reopened to fork it".into())
            }
            None => {
                opened.session.close().await;
                self.restore_resume(thread_id, &record);
                Err("The thread's session could not be kept".into())
            }
        };
        guard.finish().await;
        out
    }

    /// [`fork_thread`]'s second half: `warm.session.fork` at the vendor, then the branch it continues on as a new
    /// thread's warm session and resume record. `old`, the record a cold open consumed, is put back for the
    /// original thread whatever happens. A fork that errs keeps the session for the original thread (a driver can
    /// refuse before touching it); a store error after the fork closes it rather than park the new branch for the
    /// old thread.
    async fn fork_session(
        self: &Arc<Self>,
        thread: sequence_core::store::Thread,
        mut warm: crate::sessions::Warm,
        old: Option<&sequence_core::resume::Resumable>,
    ) -> Result<i64, String> {
        let mut session = warm.session;
        let new_sid = match session.fork().await {
            Ok(sid) => sid,
            Err(error) => {
                warm.session = session;
                self.close_identity(&warm.identity).await;
                self.park(
                    Some(Parked {
                        warm: Some(warm),
                        live: Arc::downgrade(self),
                    }),
                    true,
                )
                .await;
                if let Some(r) = old {
                    self.restore_resume(thread.id, r);
                }
                return Err(error.to_string());
            }
        };
        // The branch the session now holds: a new thread, resumable by the fork's vendor id.
        let made = {
            let s = self.store.lock().unwrap();
            s.create_thread_as(
                &format!("{} (fork)", thread.title),
                &thread.agent,
                thread.parent_id,
                &thread.kind,
                thread.project.as_deref().filter(|p| !p.is_empty()),
            )
            .map_err(|e| e.to_string())
            .and_then(|new_id| {
                s.record_resume(
                    new_id,
                    &sequence_core::resume::Resumable {
                        agent: warm.key.agent.clone(),
                        account_id: warm.key.account_id.clone(),
                        cwd: warm.key.cwd.clone(),
                        config_id: warm.key.config_id.clone(),
                        session_id: new_sid.clone(),
                    },
                )
                .map_err(|e| e.to_string())?;
                Ok(new_id)
            })
        };
        let Ok(new_id) = made else {
            session.close().await;
            self.release_identity(&warm.identity);
            if let Some(r) = old {
                self.restore_resume(thread.id, r);
            }
            return made;
        };
        // The next turn on the fork announces the fork's session id, not the one the session was opened with:
        // the old conversation's stale Session and Usage events are dropped, the newest model is kept.
        let mut model = match &warm.session_event {
            Some(AgentEvent::Session { model, .. }) => model.clone(),
            _ => String::new(),
        };
        loop {
            match session.events().try_recv() {
                Ok(AgentEvent::Session { model: m, .. }) => model = m,
                Ok(_) => {}
                Err(_) => break,
            }
        }
        self.close_identity(&warm.identity).await;
        if let Some(r) = old {
            self.restore_resume(thread.id, r);
        }
        self.park(
            Some(Parked {
                warm: Some(crate::sessions::Warm {
                    key: crate::sessions::Key {
                        thread_id: new_id,
                        ..warm.key
                    },
                    session,
                    identity: warm.identity,
                    session_event: Some(AgentEvent::Session {
                        session_id: new_sid,
                        model,
                    }),
                    last_used: std::time::Instant::now(),
                }),
                live: Arc::downgrade(self),
            }),
            true,
        )
        .await;
        Ok(new_id)
    }

    /// Put back a resume record a session open consumed (`take_resume`, or `clear_resume` when native resume is
    /// off): a fork that could not happen keeps the original thread resumable.
    fn restore_resume(&self, thread_id: i64, record: &sequence_core::resume::Resumable) {
        if let Err(error) = self.store.lock().unwrap().record_resume(thread_id, record) {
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
    async fn take_over(
        self: &Arc<Self>,
        agent: &str,
        program: PathBuf,
        thread_id: i64,
        run_id: &str,
    ) -> Result<Box<dyn Session>, String> {
        let start = self
            .starts
            .lock()
            .unwrap()
            .get(run_id)
            .cloned()
            .unwrap_or_default();
        if let Some(dir) = &start.project {
            if !dir.is_dir() {
                return Err(format!(
                    "{agent} cannot take over: the project folder {} no longer exists",
                    dir.display()
                ));
            }
        }
        let extra = failover_args(agent, start.model.as_deref(), start.effort.as_deref());
        self.open_in(
            agent,
            program,
            thread_id,
            run_id,
            start.depth,
            extra,
            start.project,
        )
        .await
    }

    /// Whether a thread continues in the vendor's own session when no warm one is kept (the `native_resume` setting in
    /// this data folder's agent-settings.json, `crate::agents::settings_path` for the app). Every driver settles a resume
    /// before the first prompt: Codex by `thread/resume`, ACP agents by `session/load`, Claude by the presence of the
    /// CLI's own transcript of that session.
    fn native_resume_on(&self) -> bool {
        sequence_core::router::load(&self.data.join("agent-settings.json")).native_resume_on()
    }

    /// What shaped a session (agent, account, canonical folder and the configuration fingerprint): the identity a native
    /// resume and a warm session must both match. `None` when it cannot be verified.
    fn session_identity(
        &self,
        thread_id: i64,
        agent: &str,
        account_id: &str,
        spec: &SessionSpec,
        launches: &[sequence_core::connectors::Launch],
        strict: bool,
    ) -> Option<ResumeContext> {
        let s = self.store.lock().unwrap();
        let persona = s.thread_teammate(thread_id);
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

    /// The person's connectors this run gets (Settings > Connectors): for this agent, its teammate's own switches when the
    /// thread is a teammate's, none for a delegated run unless the connector allows sub-agents; and whether only Nova's
    /// list loads. Each is a `seqd connector-run` line that names secrets, never holds them.
    fn connector_launches(
        &self,
        agent: &str,
        thread_id: i64,
        run_id: &str,
        depth: u32,
        mate: Option<&str>,
    ) -> (Vec<sequence_core::connectors::Launch>, bool) {
        let s = self.store.lock().unwrap();
        let all = s.connectors().unwrap_or_default();
        // A group member's run is its Pilot's; any other run is its thread's teammate's, if any.
        let teammate = mate
            .map(str::to_string)
            .or_else(|| s.thread_teammate(thread_id).map(|t| t.id));
        let strict = s
            .kv(sequence_core::connectors::STRICT_KEY)
            .ok()
            .flatten()
            .is_some_and(|v| v == "1");
        let seqd = self.seqd.to_string_lossy();
        let socket = self.socket.to_string_lossy();
        let workspace = s.thread_workspace(thread_id).ok().flatten();
        let tools_enabled = s.app_settings_tools_enabled(workspace.as_deref());
        let mut launches: Vec<_> =
            sequence_core::connectors::for_run(&all, agent, teammate.as_deref(), depth)
                .into_iter()
                .filter(|c| tools_enabled.get(&c.id).and_then(Value::as_bool) != Some(false))
                .filter(|c| !crate::connectors::through_agent_row(c))
                .map(|c| sequence_core::connectors::launch(c, &seqd, &socket, Some(run_id)))
                .map(|mut l| {
                    if !sequence_core::toolsearch::searches_itself(agent) {
                        let over = sequence_core::toolsearch::DEFER_OVER_BYTES.to_string();
                        l.args.splice(1..1, ["--search-over".into(), over]);
                    }
                    l
                })
                .collect();
        // Sequence's own tools for this thread (Nova MCP slice 1): a group member's run acts in its channel.
        let target = match s.thread(thread_id).ok().flatten() {
            Some(t) if t.kind == "member" => t.parent_id.unwrap_or(thread_id),
            _ => thread_id,
        };
        let pilot = teammate
            .as_deref()
            .map(sequence_core::groupchat::mate_member_id)
            .unwrap_or_else(|| agent.to_string());
        let mut tools = sequence_core::connectors::thread_launch(
            &seqd,
            target,
            &pilot,
            s.db_path().as_deref(),
            self.hub.run_read_only(run_id),
            self.hub.run_on_its_own(run_id),
            Some((&socket, run_id)),
        );
        // Its steps show in this thread already: the tools add no second row for the same call.
        if target == thread_id {
            tools.env.push((
                sequence_core::threadtools::ENV_STEPS_HERE.into(),
                "1".into(),
            ));
        }
        launches.push(tools);
        (launches, strict)
    }

    /// One turn: prompt, forward events to `out`, route approvals through the hub (mode and
    /// always-allow rules apply; the UI answers with `respond_approval`). With `failover`, an agent
    /// that runs out of usage hands the turn to another one (`AgentEvent::Failover`). Returns the
    /// reply text.
    #[allow(clippy::too_many_arguments)]
    pub async fn drive(
        self: &Arc<Self>,
        s: Box<dyn Session>,
        agent: &str,
        thread_id: i64,
        run_id: String,
        prompt: String,
        failover: Option<Failover>,
        out: mpsc::Sender<AgentEvent>,
        stop: oneshot::Receiver<()>,
    ) -> String {
        self.drive_outcome(s, agent, thread_id, run_id, prompt, failover, out, stop)
            .await
            .0
    }

    /// [`Live::drive`] that also says how the turn ended (finished, failed, hit a limit, stopped).
    #[allow(clippy::too_many_arguments)]
    pub async fn drive_outcome(
        self: &Arc<Self>,
        s: Box<dyn Session>,
        agent: &str,
        thread_id: i64,
        run_id: String,
        prompt: String,
        failover: Option<Failover>,
        out: mpsc::Sender<AgentEvent>,
        stop: oneshot::Receiver<()>,
    ) -> (String, fo::Outcome) {
        let (text, outcome, _) = self
            .drive_with(
                s, agent, thread_id, run_id, prompt, failover, out, stop, false,
            )
            .await;
        (text, outcome)
    }

    /// What a group chat member's turn leaves on its thread, as a one-to-one turn's pump does: each Usage event it
    /// reported in the store (what Metrics windows on) and in usage.db (Settings > Usage), under the session and model
    /// its Session event named.
    pub fn note_member_usage(
        self: &Arc<Self>,
        run_id: &str,
        thread_id: i64,
        agent: &str,
        session_id: &str,
        model: &str,
        ev: &AgentEvent,
    ) {
        if !matches!(ev, AgentEvent::Usage { .. }) {
            return;
        }
        let day = format!(
            "d{}",
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .map(|d| d.as_secs() / 86_400)
                .unwrap_or(0)
        );
        let kept = self
            .store
            .lock()
            .unwrap()
            .record_run_event_id(run_id, thread_id, agent, &day, ev);
        if let Err(err) = kept {
            eprintln!("[live] failed to store a member's usage: {err}");
        }
        if let Some(usage) = self.usage_db() {
            let account_id = self.account_for(thread_id, agent).account_id;
            let class = seq_usage::RunClass::ChatTurn;
            store_run_usage(
                &self.store,
                &usage,
                Some(run_id),
                thread_id,
                agent,
                &account_id,
                session_id,
                model,
                class,
                ev,
            );
        }
    }

    /// A group member's event of its run `run`, which answers in thread `thread` under member `by`: kept there (its
    /// failure or limit is the turn's own card row, `groupchat::end_row`, stored once elsewhere), and told to the
    /// thread's watchers stamped with the uid its row travels under, read in the lock its write held, as a turn's pump
    /// does (a step as it may leave the proof store, `proof::shared_step`).
    pub fn keep_member_event(
        &self,
        thread: i64,
        run: &str,
        by: &str,
        ev: &AgentEvent,
    ) -> Result<(), String> {
        // As a turn's pump keeps and tells it: a step that is not a command leaves without its output's hash.
        let ev = &sequence_core::proof::shared_step(ev.clone());
        let watchers = self.taps.of(thread);
        let uid = match ev {
            AgentEvent::Error { .. } | AgentEvent::Paused { .. } => None,
            _ => {
                let s = self.store.lock().map_err(|e| e.to_string())?;
                let row = s
                    .keep_event_by(thread, ev, Some(by))
                    .map_err(|e| e.to_string())?;
                self.taps.stamp(&watchers, || stamp_of(&s, ev, row))
            }
        };
        tap_out(&watchers, thread, ev, uid, Some(run));
        Ok(())
    }

    /// A group member's run `run` in thread `thread` is over, however it ended: its watchers hear its end, as they hear
    /// a turn's process exit.
    pub fn member_run_ended(&self, thread: i64, run: &str) {
        let exit = AgentEvent::Exit {
            code: None,
            duration_ms: 0,
            stderr_tail: String::new(),
            termination: None,
        };
        self.taps.tell(thread, &exit, None, Some(run));
    }

    /// The end of a group chat member's turn on its thread: done when it finished (or was stopped, as a stopped run's
    /// exit reads), failed when it failed or hit its limit. Finished on the Usage page counts done threads.
    pub fn note_member_end(&self, thread_id: i64, outcome: &fo::Outcome) {
        let status = match outcome {
            fo::Outcome::Finished | fo::Outcome::Stopped => ThreadStatus::Done,
            fo::Outcome::Failed(_) | fo::Outcome::Limit(_) => ThreadStatus::Failed,
        };
        let at = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_millis() as i64)
            .unwrap_or_default();
        let set = self
            .store
            .lock()
            .unwrap()
            .set_thread_status(thread_id, status, at);
        if let Err(err) = set {
            eprintln!("[live] failed to settle a member's thread: {err}");
        }
    }

    /// [`Live::drive_outcome`] for a chat turn opened by [`Live::open_chat`]. A warm session first repeats its vendor
    /// session id and model (and usage it reported after its last turn) for the run's records. A turn that finished on the
    /// agent it started on hands its session back as [`Parked`], for [`Live::park`] once the turn's records are stored.
    /// Either way the session's harness calls have drained when this returns, as a run's own do before settlement.
    #[allow(clippy::too_many_arguments)]
    pub async fn drive_chat(
        self: &Arc<Self>,
        s: Box<dyn Session>,
        keep: Option<KeepTicket>,
        agent: &str,
        thread_id: i64,
        run_id: String,
        prompt: String,
        failover: Option<Failover>,
        out: mpsc::Sender<AgentEvent>,
        stop: oneshot::Receiver<()>,
    ) -> (String, fo::Outcome, Option<Parked>) {
        let Some(ticket) = keep else {
            let (text, outcome) = self
                .drive_outcome(s, agent, thread_id, run_id, prompt, failover, out, stop)
                .await;
            return (text, outcome, None);
        };
        for ev in ticket.session_event.iter().chain(&ticket.carry) {
            let _ = out.send(ev.clone()).await;
        }
        let (text, outcome, kept) = self
            .drive_with(
                s, agent, thread_id, run_id, prompt, failover, out, stop, true,
            )
            .await;
        self.close_identity(&ticket.identity).await;
        let parked = match kept {
            Some(kept) => Some(Parked {
                warm: Some(crate::sessions::Warm {
                    key: ticket.key,
                    session: kept.session,
                    identity: ticket.identity,
                    session_event: kept.session_event.or(ticket.session_event),
                    last_used: std::time::Instant::now(),
                }),
                live: Arc::downgrade(self),
            }),
            None => {
                self.release_identity(&ticket.identity);
                None
            }
        };
        (text, outcome, parked)
    }

    #[allow(clippy::too_many_arguments)]
    async fn drive_with(
        self: &Arc<Self>,
        s: Box<dyn Session>,
        agent: &str,
        thread_id: i64,
        run_id: String,
        prompt: String,
        failover: Option<Failover>,
        out: mpsc::Sender<AgentEvent>,
        mut stop: oneshot::Receiver<()>,
        keep: bool,
    ) -> (String, fo::Outcome, Option<fo::Kept>) {
        self.hub.attach(&run_id, out.clone());
        // Handoffs other agents of this chat left for this thread start its turn, recorded as delivered (marker and
        // record in one transaction) before the prompt goes out: once, in order, also across a crash.
        let prompt =
            match sequence_core::inbox::deliver_turn(&self.store.lock().unwrap(), thread_id) {
                Ok(Some(d)) => {
                    let _ = self.events.send(
                        "thread://handoff-delivered",
                        json!({ "thread_id": thread_id }),
                    );
                    format!("{}{prompt}", d.preamble)
                }
                _ => prompt,
            };
        let host = LiveHost {
            live: self.clone(),
            thread_id,
            run_id: run_id.clone(),
        };
        // A full plan moves the start itself before the first prompt (`pick_start`); the limit
        // path below still catches a limit the reading did not see coming.
        let (s, agent, prompt, keep) = match &failover {
            Some(f) => match self
                .preempt_start(&host, s, agent, prompt, f, &out, &mut stop)
                .await
            {
                Ok((s, agent, prompt, moved)) => (s, agent, prompt, keep && !moved),
                Err(outcome) => {
                    self.detach_run(&run_id);
                    return (String::new(), outcome, None);
                }
            },
            None => (s, agent.to_string(), prompt, keep),
        };
        let done = if keep {
            fo::drive_keep(&host, s, &agent, &prompt, failover, &out, &mut stop).await
        } else {
            let (text, outcome) =
                fo::drive_outcome(&host, s, &agent, &prompt, failover, &out, &mut stop).await;
            (text, outcome, None)
        };
        self.detach_run(&run_id);
        done
    }

    /// Store every event for the thread (history, usage, memory) and hand it to `emit`.
    pub fn pump(
        self: &Arc<Self>,
        thread_id: i64,
        agent: String,
        rx: mpsc::Receiver<AgentEvent>,
        emit: impl Fn(AgentEvent) -> bool + Send + 'static,
        failed: impl Fn(String) + Send + 'static,
    ) -> tokio::task::JoinHandle<Result<(), String>> {
        let run_id = self.run_ids.run_id(thread_id, &agent);
        self.pump_with_resume(
            PumpRun {
                run_id,
                thread_id,
                agent,
                class: seq_usage::RunClass::ChatTurn,
            },
            rx,
            emit,
            failed,
            None,
        )
    }

    pub fn pump_with_resume(
        self: &Arc<Self>,
        run: PumpRun,
        rx: mpsc::Receiver<AgentEvent>,
        emit: impl Fn(AgentEvent) -> bool + Send + 'static,
        failed: impl Fn(String) + Send + 'static,
        resume: Option<ResumeContext>,
    ) -> tokio::task::JoinHandle<Result<(), String>> {
        let PumpRun {
            run_id,
            thread_id,
            agent,
            class,
        } = run;
        let class = {
            let topic = self
                .store
                .lock()
                .unwrap()
                .thread(thread_id)
                .ok()
                .flatten()
                .map(|t| t.topic)
                .unwrap_or_default();
            class.with_topic(&topic)
        };
        let store = self.store.clone();
        let usage = self.usage_db();
        let account_id = self.account_for(thread_id, &agent).account_id;
        let hide = self.proof_scrubber(thread_id);
        let live = self.clone();
        let taps = self.taps.clone();
        crate::rt::spawn(async move {
            let result = pump_events_hiding_for_run(
                run_id,
                class,
                store,
                usage,
                thread_id,
                agent,
                account_id,
                move |agent| live.account_for(thread_id, agent).account_id,
                rx,
                emit,
                hide,
                Some(taps),
                resume,
            )
            .await;
            if let Err(error) = &result {
                failed(error.clone());
            }
            result
        })
    }

    /// How the proof store hides this computer's folders in a step's kept output: the same scrubber peer chats use, with
    /// the thread's project folder (or that of the thread that started it) shown by its name and the home folder as `~`.
    fn proof_scrubber(&self, thread_id: i64) -> crate::peers::sanitize::Hide {
        crate::peers::sanitize::Hide::for_thread(&self.store.lock().unwrap(), thread_id, &self.home)
    }
}

fn resume_config_id(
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
    // A level beyond the mode's own (Claude Code's Plan, Codex's Read only) starts the CLI otherwise.
    let own = [
        seq_providers::FULL_ACCESS,
        seq_providers::AUTO,
        seq_providers::ACCEPT_EDITS,
    ];
    let mut permission = match spec
        .permission
        .and_then(|m| seq_providers::run_access(agent, m, spec.access))
    {
        Some(l) if !own.contains(l) => format!("{:?}:{}", spec.permission, l.id),
        _ => format!("{:?}", spec.permission),
    };
    // A run that hands code off starts the CLI otherwise too.
    if spec.codes_elsewhere {
        permission.push_str(":codes-elsewhere");
    }
    let identity = crate::json_to_vec(&(
        agent,
        program.to_string_lossy(),
        config_home.to_string_lossy(),
        &spec.args,
        permission,
        strict,
        connectors,
        persona,
        roster,
    ))
    .ok()?;
    let fingerprint = sequence_core::resume::config_fingerprint(&identity);
    Some(format!(
        "{fingerprint}:harness-v{}",
        seq_mcp::HARNESS_CONTRACT_VERSION
    ))
}

/// A chat session's harness identity while its session is being opened: released if the open does not finish.
struct Unclaimed<'a>(Option<(&'a Live, String)>);

impl Drop for Unclaimed<'_> {
    fn drop(&mut self) {
        if let Some((live, identity)) = self.0.take() {
            live.release_identity(&identity);
        }
    }
}

/// Provider `agent`'s environment variables (Settings, Providers) into `spec`, after the account's own, which they
/// never replace. Values ride the environment only; `EnvVars` prints names alone.
fn provider_env_into(
    spec: &mut SessionSpec,
    store: &Store,
    vault: &dyn sequence_core::connectors::Secrets,
    agent: &str,
) {
    for (name, value) in crate::provider_env::env_for(store, vault, agent) {
        if !spec.account.env.has(&name) {
            spec.account.env.push((name, value));
        }
    }
}

async fn open_native_session(mut spec: SessionSpec) -> Result<(Box<dyn Session>, bool), String> {
    // Each driver settles a resume before any prompt (Codex `thread/resume`, ACP `session/load`, Claude's own
    // transcript of the session) and fails its start when it cannot confirm it.
    let requested_resume = spec.resume.is_some();
    match seq_providers::open(spec.clone()).await {
        Ok(session) => Ok((session, requested_resume)),
        Err(error) if requested_resume => {
            // A rejected resume has not started a turn, so retrying once as a new session is safe.
            // The consumed token cannot be replayed, and callers must send packed history.
            spec.resume = None;
            seq_providers::open(spec)
                .await
                .map(|session| (session, false))
                .map_err(|fresh_error| {
                    format!("resume failed ({error}); fresh session failed ({fresh_error})")
                })
        }
        Err(error) => Err(error.to_string()),
    }
}

/// The "Switch now" presses of paused threads, by thread id.
static SWITCH_NOW: std::sync::LazyLock<Mutex<HashMap<i64, Arc<Notify>>>> =
    std::sync::LazyLock::new(Mutex::default);

fn switch_now_signal(thread_id: i64) -> Arc<Notify> {
    SWITCH_NOW
        .lock()
        .unwrap()
        .entry(thread_id)
        .or_default()
        .clone()
}

/// The person pressed "Switch now" on a paused thread. Only a thread already waiting hears it (no stored press).
pub fn request_switch_now(thread_id: i64) {
    switch_now_signal(thread_id).notify_waiters();
}

/// What the failover driver needs from the app: sessions, approvals and accounts of one thread.
struct LiveHost {
    live: Arc<Live>,
    thread_id: i64,
    run_id: String,
}

#[async_trait]
impl fo::Host for LiveHost {
    async fn open(
        &self,
        agent: &str,
        program: &std::path::Path,
    ) -> Result<Box<dyn Session>, String> {
        self.live
            .take_over(agent, program.to_path_buf(), self.thread_id, &self.run_id)
            .await
    }

    async fn approve(&self, tool: &str, input: Value) -> Decision {
        self.live.hub.request(&self.run_id, tool, input).await
    }

    /// A held run's question that waited out its hold (an automation, a routine) is denied with how to carry on.
    /// A question declined by typing (#1243) is denied with the person's text: it only ever rides a Deny.
    async fn approve_why(&self, tool: &str, input: Value) -> (Decision, Option<String>) {
        crate::commands::ask_as_driver(&self.live.hub, &self.run_id, tool, input).await
    }

    fn account_id(&self, agent: &str) -> String {
        self.live.account_for(self.thread_id, agent).account_id
    }

    /// T-198: every agent out of usage pauses the thread until the reset (rollback: `SEQ_NO_PAUSE` set, today's error).
    fn pauses(&self) -> bool {
        std::env::var_os("SEQ_NO_PAUSE").is_none()
    }

    /// The completion gate's record: kept for this run's settle summary, which `thread://settlement` carries and the
    /// store keeps (goals and reports read it; the chat draws no row for it).
    fn completed(&self, record: &sequence_core::proof::Completion) {
        crate::settlement::completed(&self.run_id, record);
    }

    /// "Switch now" on this thread's status row.
    async fn switch_now(&self) {
        switch_now_signal(self.thread_id).notified().await
    }

    async fn candidates(&self, current: &str) -> Vec<Candidate> {
        let live = self.live.clone();
        let (current, thread_id) = (current.to_string(), self.thread_id);
        crate::rt::spawn_blocking(move || live.failover_candidates(&current, thread_id))
            .await
            .unwrap_or_default()
    }

    /// A step that used Gmail, Google Drive or Google Calendar ([`crate::through_agents::service_of_step`]).
    fn service_of(&self, label: &str) -> Option<String> {
        crate::through_agents::service_of_step(label).map(str::to_string)
    }

    /// One connector may fail, so people can set up several for a service, to be ready and robust.
    /// The other agents `service` comes through, in the person's order for it (Settings > Tools).
    async fn service_agents(&self, service: &str, current: &str) -> Vec<Candidate> {
        let Some(id) = crate::through_agents::service_id(service) else {
            return Vec::new();
        };
        let through = crate::through_agents::through(&self.live).await;
        let have: Vec<&str> = through.iter().filter(|t| t.0 == id).map(|t| t.1).collect();
        self.live.service_candidates(&have, current, self.thread_id)
    }

    /// A turn whose agent lacks a service the person's message names (by its whole name) starts on the first agent
    /// that has it, in their order for it. Nothing named, the agent has it, or nobody else has it: it starts as chosen.
    async fn service_start(&self, agent: &str) -> Option<(String, Vec<Candidate>)> {
        let named = crate::through_agents::named_in(&self.live.latest_ask(self.thread_id)?);
        if named.is_empty() {
            return None;
        }
        let through = crate::through_agents::through(&self.live).await;
        named.into_iter().find_map(|(id, name)| {
            let have: Vec<&str> = through.iter().filter(|t| t.0 == id).map(|t| t.1).collect();
            if have.contains(&agent) {
                return None;
            }
            let moved = self.live.service_candidates(&have, agent, self.thread_id);
            (!moved.is_empty()).then(|| {
                (
                    format!(
                        "{} does not have {name}.",
                        sequence_core::failover::agent_label(agent)
                    ),
                    moved,
                )
            })
        })
    }

    /// The app never holds a lead's turn for the tasks it delegated (a steer waited out a sibling
    /// thread, and the Pilot read as one open turn). Its reply ends and the lead is idle; the tasks still running are
    /// watched, and once they have all settled their results are the lead's next turn, from [`LEAD_WAKE_WHO`]: at once
    /// when it is idle, else behind what the person queued, in the mode this turn ran in. Always `None`, so the driver
    /// ends the turn.
    async fn settle_open_tasks(&self) -> Option<Vec<sequence_core::runs::Settled>> {
        let open: Vec<(String, watch::Receiver<TaskResult>)> = {
            let mut watched = WAKE_WATCHED.lock().unwrap();
            self.open_tasks()
                .into_iter()
                .filter(|(id, _)| watched.insert(id.clone()))
                .collect()
        };
        if open.is_empty() {
            return None;
        }
        // The wake runs as this turn did: a Full access lead is never asked again there.
        let (live, lead, mode) = (
            self.live.clone(),
            self.thread_id,
            self.live.hub.run_mode(&self.run_id),
        );
        crate::rt::spawn(async move {
            let ids: Vec<String> = open.iter().map(|(id, _)| id.clone()).collect();
            let done = settled(&live, open).await;
            {
                let mut watched = WAKE_WATCHED.lock().unwrap();
                for id in &ids {
                    watched.remove(id);
                }
            }
            let text = sequence_core::runs::continuation(&done);
            if !text.is_empty() {
                live.send_turn_as(lead, text, LEAD_WAKE_WHO, Some(mode));
            }
        });
        None
    }
}

/// Who a lead's wake turn is from: the results of the threads it started, once they settled ([`LiveHost`]).
pub const LEAD_WAKE_WHO: &str = "Sub-threads";

/// The tasks a waiter already watches for its lead, so a second turn end does not wake the lead twice for them.
static WAKE_WATCHED: std::sync::LazyLock<Mutex<std::collections::HashSet<String>>> =
    std::sync::LazyLock::new(Default::default);

/// Each task once it has settled, with its result and its child's receipt.
async fn settled(
    live: &Arc<Live>,
    open: Vec<(String, watch::Receiver<TaskResult>)>,
) -> Vec<sequence_core::runs::Settled> {
    let mut done = Vec::with_capacity(open.len());
    for (task_id, mut rx) in open {
        // A closed channel (its task ended without a last word) reads as whatever it last held.
        let _ = rx.wait_for(|r| r.status != TaskStatus::Running).await;
        let r = rx.borrow().clone();
        let receipt = r.thread_id.and_then(|child| {
            sequence_core::runs::child_receipt(&live.store.lock().unwrap(), child)
        });
        done.push(sequence_core::runs::Settled {
            task_id,
            status: r.status,
            result: r.result,
            receipt,
        });
    }
    done
}

impl LiveHost {
    /// The tasks this thread delegated that are still running.
    fn open_tasks(&self) -> Vec<(String, watch::Receiver<TaskResult>)> {
        let tasks = self.live.tasks.lock().unwrap();
        let store = self.live.store.lock().unwrap();
        tasks
            .iter()
            .filter(|(_, rx)| {
                let r = rx.borrow();
                r.status == TaskStatus::Running
                    && r.thread_id.is_some_and(|child| {
                        store
                            .thread(child)
                            .ok()
                            .flatten()
                            .is_some_and(|t| t.parent_id == Some(self.thread_id))
                    })
            })
            .map(|(id, rx)| (id.clone(), rx.clone()))
            .collect()
    }
}

/// A thread's account for `provider`: the first pin of that provider along its `lineage` (the thread, then its
/// lead, then the lead's lead), else the person's default in the nearest of `scopes`, else the provider's first
/// account. A side thread so runs on its lead's account; no model chooses one (the delegate tool takes no account),
/// and a default is the person's choice, never read from usage. One account per provider, never a rotation.
fn lineage_account(
    accounts: &seq_accounts::Accounts,
    lineage: &[i64],
    scopes: &[String],
    provider: &str,
) -> Option<AccountEnv> {
    for thread_id in lineage {
        if let Ok(Some(env)) = accounts.env_for_thread(*thread_id) {
            if env.provider == provider {
                return Some(env.into_account());
            }
        }
    }
    if let Some(env) = accounts
        .default_for(scopes, provider)
        .ok()
        .flatten()
        .and_then(|id| accounts.run_env(&id).ok())
    {
        return Some(env.into_account());
    }
    let first = accounts
        .list()
        .ok()?
        .into_iter()
        .find(|x| x.provider == provider)?;
    let env = accounts.run_env(&first.id).ok()?;
    Some(env.into_account())
}

/// Whether two project folders are the same, as the store and a thread spell them (slashes and a trailing one, and
/// case on Windows, may differ).
fn same_folder(a: &str, b: &str) -> bool {
    let n = |p: &str| {
        let p = p.replace('\\', "/");
        let p = p.trim_end_matches('/').to_string();
        if cfg!(windows) {
            p.to_lowercase()
        } else {
            p
        }
    };
    n(a) == n(b)
}

/// Agents a thread could fail over to, in detection order: a *different* provider than `current`
/// that Sequence can open in a chat (`seq_providers::chat_runnable`: Claude, Codex and the ACP
/// agents), signed in, and not out of usage itself. Signed in is the CLI's own status command for
/// the account the thread would run on there (the pin if it is of that provider, else the first
/// account); with no account registered it is the existence of the CLI's login marker. Credentials
/// are never read, and no second account of a provider is tried: if that account is signed out the
/// provider is not a candidate.
pub fn failover_candidates(
    accounts: &seq_accounts::Accounts,
    usage: Option<&seq_usage::Usage>,
    found: &[DetectedCli],
    current: &str,
    thread_id: i64,
    now: i64,
) -> Vec<Candidate> {
    let spent = |account_id: &str| {
        usage
            .and_then(|u| u.limits(Some(account_id), now).ok())
            .is_some_and(|l| l.iter().any(|s| s.used_pct >= 100.0))
    };
    failover_candidates_with(accounts, &spent, found, current, &[thread_id])
}

/// [`failover_candidates`] with the "is this account out of usage" check as a function, so a caller
/// that shares the usage database can lock it per check instead of across the status commands, and
/// the thread's `lineage` (itself, then its lead...) whose pins name the account it would run on.
pub fn failover_candidates_with(
    accounts: &seq_accounts::Accounts,
    spent: &dyn Fn(&str) -> bool,
    found: &[DetectedCli],
    current: &str,
    lineage: &[i64],
) -> Vec<Candidate> {
    failover_candidates_scoped(
        accounts,
        spent,
        found,
        current,
        lineage,
        &["global".to_string()],
        None,
    )
}

/// [`failover_candidates_with`] with the thread's default scopes: the account a candidate would run on is the one
/// `Live::account_for` picks (a pin, else the nearest default, else the first account). `order` is the user's fallback
/// order for the project: listed agents come first in that order, the rest in detection order. An account on the
/// person's own endpoint (a paid key) is a candidate only when `order` names its agent: never a silent fallback.
/// The failover chain chosen for `agent` on Settings > Agents, as a candidate order; `None` when none is chosen.
pub fn agent_order(store: &sequence_core::Store, agent: &str) -> Option<Vec<String>> {
    let chain = crate::agents::failover_chain(store, agent);
    (!chain.is_empty()).then_some(chain)
}

pub fn failover_candidates_scoped(
    accounts: &seq_accounts::Accounts,
    spent: &dyn Fn(&str) -> bool,
    found: &[DetectedCli],
    current: &str,
    lineage: &[i64],
    scopes: &[String],
    order: Option<&[String]>,
) -> Vec<Candidate> {
    let listed = |kind: &str| order.is_some_and(|o| o.iter().any(|k| k == kind));
    let mut out: Vec<Candidate> = found
        .iter()
        .filter(|d| d.kind != current && seq_providers::chat_runnable(&d.kind))
        .filter(|d| {
            let Some(env) = lineage_account(accounts, lineage, scopes, &d.kind) else {
                // Only an added provider may run. A saved CLI login Nova has no account for stays off.
                return false;
            };
            let paid = accounts.get(&env.account_id).is_ok_and(|a| a.is_paid());
            if paid && !listed(&d.kind) {
                return false;
            }
            let signed_in = accounts
                .status(&env.account_id, Some(&d.path))
                .is_ok_and(|st| st.state == seq_accounts::SignInState::SignedIn);
            signed_in && !spent(&env.account_id)
        })
        .map(|d| Candidate {
            agent: d.kind.clone(),
            program: d.path.clone(),
        })
        .collect();
    if let Some(order) = order {
        // Stable: kinds not listed keep detection order, after the listed ones.
        out.sort_by_key(|c| {
            order
                .iter()
                .position(|k| *k == c.agent)
                .unwrap_or(usize::MAX)
        });
    }
    out
}

/// Tell the approval hub where a Claude run's CLI keeps its own scratch files (`<temp>/claude/<project slug>`), so Auto
/// treats that folder as inside bounds like the run's folder (`ApprovalHub::set_run_scratch`). `dir` is the folder the CLI
/// works in; the verbatim prefix of a canonical Windows path is dropped, since the CLI names its scratch folder after the
/// plain path. Another agent's run gets none.
pub fn set_run_scratch_for(hub: &ApprovalHub, run_id: &str, agent: &str, dir: &Path) {
    if agent != "claude" {
        return;
    }
    let s = dir.to_string_lossy();
    let plain = s.strip_prefix(r"\\?\").unwrap_or(&s);
    hub.set_run_scratch(
        run_id,
        seq_providers::claude::scratch_root(Path::new(plain)),
    );
}

/// The arguments an agent's session starts with ([`seq_providers::start_args`]).
fn agent_args(agent: &str, extra: Vec<String>) -> Vec<String> {
    seq_providers::start_args(agent, extra)
}

/// The model and effort a session's extra arguments asked for, read back through the agent's own flag templates
/// (`--model X --effort Y` for Claude, `-c model=X -c model_reasoning_effort=Y` for Codex): what a failover carries on.
fn asked_in_args(agent: &str, args: &[String]) -> (Option<String>, Option<String>) {
    let Some(p) = sequence_core::providers::registry().provider(agent) else {
        return (None, None);
    };
    (
        flag_value(&p.model_args, "{model}", args),
        flag_value(&p.effort_args, "{effort}", args),
    )
}

/// The value `key` stands for in the first window of `args` that `template` matches.
fn flag_value(template: &[String], key: &str, args: &[String]) -> Option<String> {
    if template.is_empty() || args.len() < template.len() {
        return None;
    }
    args.windows(template.len()).find_map(|window| {
        let mut value = None;
        for (t, a) in template.iter().zip(window) {
            match t.split_once(key) {
                Some((before, after)) => {
                    let v = a.strip_prefix(before)?.strip_suffix(after)?;
                    if v.is_empty() {
                        return None;
                    }
                    value = Some(v.to_string());
                }
                None if t == a => {}
                None => return None,
            }
        }
        value
    })
}

/// The model and effort flags the agent taking a turn over starts with: the turn's model when `next` lists it, else
/// that CLI's own model (a Claude model means nothing to Codex, and a name passed through would fail its start),
/// at the effort the turn asked for when the model (or the CLI, for its own model) takes it.
fn failover_args(next: &str, model: Option<&str>, effort: Option<&str>) -> Vec<String> {
    let registry = sequence_core::providers::registry();
    let Some(p) = registry.provider(next) else {
        return vec![];
    };
    let listed = model
        .and_then(|m| p.resolve_model(m))
        .filter(|id| p.model(id).is_some());
    match listed {
        Some(id) => p.args(&id, effort),
        None => effort
            .filter(|e| !p.effort_args.is_empty() && registry.effort_labels.contains_key(*e))
            .map(|e| {
                p.effort_args
                    .iter()
                    .map(|x| x.replace("{effort}", e))
                    .collect()
            })
            .unwrap_or_default(),
    }
}

/// The harness MCP server (`seqd mcp` for this run) for agents that take MCP servers at session start: ACP agents
/// (`session/new` `mcpServers`) and Codex (`thread/start` `config`). Claude gets the same server through
/// `--mcp-config`.
fn configure_harness_mcp(
    spec: &mut SessionSpec,
    agent: &str,
    seqd: &std::path::Path,
    socket: &std::path::Path,
    run_id: &str,
    depth: u32,
) {
    if seq_providers::transport_for(agent) == seq_providers::Transport::ClaudeStreamJson {
        return;
    }
    spec.mcp_servers.push(McpServerSpec {
        name: "seq".into(),
        command: seqd.to_path_buf(),
        args: vec![
            "mcp".into(),
            "--socket".into(),
            socket.to_string_lossy().into_owned(),
            "--run".into(),
            run_id.into(),
            "--depth".into(),
            depth.to_string(),
        ],
        env: vec![],
    });
}

/// Give every real connector wrapper launch its own scoped token. A lookalike command gets none.
fn scope_connector_launches(
    launches: &mut [sequence_core::connectors::Launch],
    seqd: &std::path::Path,
    mut token_for: impl FnMut(&str) -> String,
) {
    for l in launches.iter_mut().filter(|l| {
        std::path::Path::new(&l.command) == seqd
            && l.args.first().is_some_and(|a| a == "connector-run")
    }) {
        if let Some(id) = l
            .args
            .iter()
            .position(|a| a == "--id")
            .and_then(|i| l.args.get(i + 1))
            .cloned()
        {
            let token = token_for(&id);
            l.env
                .retain(|(key, _)| !key.eq_ignore_ascii_case("SEQ_RUN_TOKEN"));
            l.env.push(("SEQ_RUN_TOKEN".into(), token));
        }
    }
}

/// The person's connectors next to `seq`, by each agent's own mechanism: Claude's `--mcp-config` JSON gains them (and
/// `--strict-mcp-config` with only Nova's list); Codex and ACP agents get them in `mcp_servers` (Codex then replaces its
/// whole table; ACP agents have no switch, so their own servers still load).
fn configure_connectors(
    spec: &mut SessionSpec,
    agent: &str,
    launches: &[sequence_core::connectors::Launch],
    strict: bool,
) {
    if seq_providers::transport_for(agent) == seq_providers::Transport::ClaudeStreamJson {
        if let Some(i) = spec.args.iter().position(|a| a == "--mcp-config") {
            if let Some(cfg) = spec.args.get_mut(i + 1) {
                *cfg = sequence_core::connectors::claude_config(cfg, launches);
            }
        }
        if strict {
            spec.args.push("--strict-mcp-config".into());
        }
        return;
    }
    spec.mcp_strict = strict;
    for l in launches {
        spec.mcp_servers.push(McpServerSpec {
            name: l.name.clone(),
            command: l.command.clone().into(),
            args: l.args.clone(),
            env: l.env.clone(),
        });
    }
}

#[allow(clippy::too_many_arguments)]
#[cfg(test)]
async fn pump_events(
    store: Arc<Mutex<Store>>,
    usage: Option<Arc<Mutex<seq_usage::Usage>>>,
    thread_id: i64,
    agent: String,
    account_id: String,
    account_of: impl Fn(&str) -> String + Send + 'static,
    rx: mpsc::Receiver<AgentEvent>,
    emit: impl Fn(AgentEvent) -> bool + Send + 'static,
) {
    let hide = crate::peers::sanitize::Hide::default();
    pump_events_hiding(
        store, usage, thread_id, agent, account_id, account_of, rx, emit, hide, None,
    )
    .await
    .unwrap()
}

/// Store every event of a run (history, usage, memory, and a proof row per finished step whose kept output `hide` scrubs),
/// then hand it to `emit`.
#[allow(clippy::too_many_arguments)]
#[cfg(test)]
async fn pump_events_hiding(
    store: Arc<Mutex<Store>>,
    usage: Option<Arc<Mutex<seq_usage::Usage>>>,
    thread_id: i64,
    agent: String,
    account_id: String,
    account_of: impl Fn(&str) -> String + Send + 'static,
    rx: mpsc::Receiver<AgentEvent>,
    emit: impl Fn(AgentEvent) -> bool + Send + 'static,
    hide: crate::peers::sanitize::Hide,
    resume: Option<ResumeContext>,
) -> Result<(), String> {
    pump_events_hiding_inner(
        None,
        seq_usage::RunClass::ChatTurn,
        store,
        usage,
        thread_id,
        agent,
        account_id,
        account_of,
        rx,
        emit,
        hide,
        None,
        resume,
    )
    .await
}

#[allow(clippy::too_many_arguments)]
async fn pump_events_hiding_for_run(
    run_id: String,
    class: seq_usage::RunClass,
    store: Arc<Mutex<Store>>,
    usage: Option<Arc<Mutex<seq_usage::Usage>>>,
    thread_id: i64,
    agent: String,
    account_id: String,
    account_of: impl Fn(&str) -> String + Send + 'static,
    rx: mpsc::Receiver<AgentEvent>,
    emit: impl Fn(AgentEvent) -> bool + Send + 'static,
    hide: crate::peers::sanitize::Hide,
    taps: Option<Arc<Taps>>,
    resume: Option<ResumeContext>,
) -> Result<(), String> {
    pump_events_hiding_inner(
        Some(run_id),
        class,
        store,
        usage,
        thread_id,
        agent,
        account_id,
        account_of,
        rx,
        emit,
        hide,
        taps,
        resume,
    )
    .await
}

#[allow(clippy::too_many_arguments)]
async fn pump_events_hiding_inner(
    run_id: Option<String>,
    class: seq_usage::RunClass,
    store: Arc<Mutex<Store>>,
    usage: Option<Arc<Mutex<seq_usage::Usage>>>,
    thread_id: i64,
    mut agent: String,
    mut account_id: String,
    account_of: impl Fn(&str) -> String + Send + 'static,
    mut rx: mpsc::Receiver<AgentEvent>,
    emit: impl Fn(AgentEvent) -> bool + Send + 'static,
    hide: crate::peers::sanitize::Hide,
    taps: Option<Arc<Taps>>,
    resume: Option<ResumeContext>,
) -> Result<(), String> {
    const TEXT_BATCH: usize = 32;
    let day = format!(
        "d{}",
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_secs() / 86_400)
            .unwrap_or(0)
    );
    let mut session_id = String::new();
    let mut model = String::new();
    let mut finished = false;
    let mut successful_exit = false;
    let mut terminal_failed = false;
    // The viewer (the window) may go away mid-run; the run does not, so its events keep being stored (plan slice 2).
    let mut viewer = true;
    let mut pending = None;
    loop {
        let ev = match pending.take() {
            Some(ev) => ev,
            None => match rx.recv().await {
                Some(ev) => ev,
                None => break,
            },
        };
        match &ev {
            AgentEvent::Done { .. } => finished = true,
            AgentEvent::Error { .. } | AgentEvent::Failover { .. } => terminal_failed = true,
            AgentEvent::Exit {
                code: Some(0),
                termination: None,
                ..
            } => successful_exit = true,
            AgentEvent::Exit { .. } => terminal_failed = true,
            _ => {}
        }
        if matches!(&ev, AgentEvent::Text { .. }) {
            let mut text_events = vec![ev];
            while text_events.len() < TEXT_BATCH {
                match rx.try_recv() {
                    Ok(next) if matches!(&next, AgentEvent::Text { .. }) => text_events.push(next),
                    Ok(next) => {
                        pending = Some(next);
                        break;
                    }
                    Err(_) => break,
                }
            }
            if text_events.len() > 1 {
                let deltas: Vec<String> = text_events
                    .iter()
                    .filter_map(|ev| match ev {
                        AgentEvent::Text { delta } => Some(delta.clone()),
                        _ => None,
                    })
                    .collect();
                let watchers = taps.as_ref().map(|t| t.of(thread_id)).unwrap_or_default();
                // The batch's uid is decided with its write, in the same lock, once.
                let write = {
                    let s = store.lock().unwrap();
                    match run_id.as_deref() {
                        Some(run_id) => s
                            .add_run_text_events_as(run_id, thread_id, &agent, &deltas)
                            .map(|ids| ids.first().copied()),
                        None => s
                            .add_text_events_as(thread_id, &agent, &deltas)
                            .map(|_| None),
                    }
                    .map(|first| {
                        let t = taps.as_ref()?;
                        t.stamp(&watchers, || match first {
                            Some(row) => s.reply_uid_of(row).ok().flatten(),
                            None => s.reply_uid(thread_id).ok().flatten(),
                        })
                    })
                };
                let uid = match write {
                    Ok(uid) => uid,
                    Err(err) => {
                        let error = format!(
                            "This run stopped because its output could not be saved: {err}"
                        );
                        let _ = emit(AgentEvent::Error {
                            message: error.clone(),
                        });
                        let _ = emit(AgentEvent::Exit {
                            code: Some(1),
                            duration_ms: 0,
                            stderr_tail: String::new(),
                            termination: None,
                        });
                        return Err(error);
                    }
                };
                for ev in text_events {
                    let ev = sequence_core::proof::shared_step(ev);
                    tap_out(&watchers, thread_id, &ev, uid.clone(), run_id.as_deref());
                    if viewer && !emit(ev) {
                        viewer = false;
                    }
                }
                continue;
            }
            let ev = text_events.pop().unwrap();
            process_live_event(
                ev,
                run_id.as_deref(),
                class,
                &store,
                &usage,
                thread_id,
                &mut agent,
                &mut account_id,
                &account_of,
                &day,
                &mut session_id,
                &mut model,
                &hide,
                taps.as_deref(),
                &mut viewer,
                &emit,
            )
            .map_err(|err| {
                let error =
                    format!("This run stopped because its output could not be saved: {err}");
                let _ = emit(AgentEvent::Error {
                    message: error.clone(),
                });
                let _ = emit(AgentEvent::Exit {
                    code: Some(1),
                    duration_ms: 0,
                    stderr_tail: String::new(),
                    termination: None,
                });
                error
            })?;
            continue;
        }
        process_live_event(
            ev,
            run_id.as_deref(),
            class,
            &store,
            &usage,
            thread_id,
            &mut agent,
            &mut account_id,
            &account_of,
            &day,
            &mut session_id,
            &mut model,
            &hide,
            taps.as_deref(),
            &mut viewer,
            &emit,
        )
        .map_err(|err| {
            let error = format!("This run stopped because its output could not be saved: {err}");
            let _ = emit(AgentEvent::Error {
                message: error.clone(),
            });
            let _ = emit(AgentEvent::Exit {
                code: Some(1),
                duration_ms: 0,
                stderr_tail: String::new(),
                termination: None,
            });
            error
        })?;
    }
    if finished && successful_exit && !terminal_failed && !session_id.is_empty() {
        if let Some(identity) = resume.filter(|r| r.agent == agent && r.account_id == account_id) {
            let record = sequence_core::resume::Resumable {
                agent: identity.agent.clone(),
                account_id: identity.account_id.clone(),
                cwd: identity.cwd.clone(),
                config_id: identity.config_id.clone(),
                session_id,
            };
            if let Err(error) = store.lock().unwrap().record_resume(thread_id, &record) {
                let message =
                    format!("This run stopped because its session could not be saved: {error}");
                let _ = emit(AgentEvent::Error {
                    message: message.clone(),
                });
                let _ = emit(AgentEvent::Exit {
                    code: Some(1),
                    duration_ms: 0,
                    stderr_tail: String::new(),
                    termination: None,
                });
                return Err(message);
            }
        }
    }
    Ok(())
}

#[allow(clippy::too_many_arguments)]
fn process_live_event(
    mut ev: AgentEvent,
    run_id: Option<&str>,
    class: seq_usage::RunClass,
    store: &Arc<Mutex<Store>>,
    usage: &Option<Arc<Mutex<seq_usage::Usage>>>,
    thread_id: i64,
    agent: &mut String,
    account_id: &mut String,
    account_of: &impl Fn(&str) -> String,
    day: &str,
    session_id: &mut String,
    model: &mut String,
    hide: &crate::peers::sanitize::Hide,
    taps: Option<&Taps>,
    viewer: &mut bool,
    emit: &impl Fn(AgentEvent) -> bool,
) -> Result<(), String> {
    let watchers = taps.map(|t| t.of(thread_id)).unwrap_or_default();
    if let AgentEvent::Session {
        session_id: id,
        model: name,
    } = &ev
    {
        session_id.clone_from(id);
        model.clone_from(name);
    }
    // The thread moved to another agent: its events and usage belong to that agent now.
    if let AgentEvent::Failover { to, .. } = &ev {
        agent.clone_from(to);
        *account_id = account_of(to);
        session_id.clear();
        model.clear();
    }
    // A lost sign-in mid-turn reads like the same failure at start: the plain line, the provider's text under it.
    if let AgentEvent::Error { message } = &mut ev {
        if let Some(worded) = crate::turn::auth_error(agent, message) {
            *message = worded;
        }
    }
    // A side thread's own report is kept on the thread, so its card can say what it used.
    if let (
        seq_usage::RunClass::Child,
        AgentEvent::Usage {
            input_tokens,
            output_tokens,
            cache_read_tokens,
            cache_creation_tokens,
            cost_micro_usd,
            ..
        },
    ) = (class, &ev)
    {
        store
            .lock()
            .unwrap()
            .add_thread_spend(
                thread_id,
                input_tokens + cache_read_tokens + cache_creation_tokens,
                *output_tokens,
                *cost_micro_usd,
            )
            .map_err(|e| e.to_string())?;
    }
    if let Some(usage) = usage {
        store_run_usage(
            store, usage, run_id, thread_id, agent, account_id, session_id, model, class, &ev,
        );
    }
    let uid = {
        // A finished step also leaves its proof row (docs/TRACE.md): the output's hash and a copy of it with this
        // computer's folders hidden and secrets redacted (the copy never leaves this machine).
        let s = store.lock().unwrap();
        // The history gets the step as it may leave the proof store (a file read's hash stays in the record).
        let kept = if let AgentEvent::Artifact {
            artifact_id,
            version,
            key,
            title,
            path,
            kind,
            language,
            content,
        } = &mut ev
        {
            let normalized_key = if key.is_empty() {
                if path.is_empty() {
                    title.as_str()
                } else {
                    path.as_str()
                }
            } else {
                key.as_str()
            };
            let row = if let Some(run_id) = run_id {
                let published = match *artifact_id {
                    Some(id) => s.artifact(id).map_err(|e| e.to_string())?.filter(|a| {
                        a.thread_id == thread_id
                            && a.key == normalized_key
                            && a.content == *content
                            && a.size == content.len() as i64
                            && a.sha256 == sequence_core::proof::sha256_hex(content.as_bytes())
                    }),
                    None => None,
                };
                match published {
                    Some(row) => {
                        s.associate_run_artifact(run_id, thread_id, row.id)
                            .map_err(|e| e.to_string())?;
                        row
                    }
                    None => s
                        .add_run_artifact(
                            run_id,
                            thread_id,
                            normalized_key,
                            title,
                            path,
                            kind,
                            language,
                            content,
                        )
                        .map_err(|e| e.to_string())?,
                }
            } else {
                let existing = match *artifact_id {
                    Some(id) => s.artifact(id).map_err(|e| e.to_string())?.filter(|a| {
                        a.thread_id == thread_id && a.key == normalized_key && a.content == *content
                    }),
                    None => None,
                };
                match existing {
                    Some(row) => row,
                    None => s
                        .add_artifact(
                            thread_id,
                            normalized_key,
                            title,
                            path,
                            kind,
                            language,
                            content,
                        )
                        .map_err(|e| e.to_string())?,
                }
            };
            *key = row.key;
            *artifact_id = Some(row.id);
            *version = Some(row.version);
            Ok(None)
        } else {
            let stored = sequence_core::proof::shared_step(ev.clone());
            match run_id {
                Some(run_id) => s.record_run_event_id(run_id, thread_id, agent, day, &stored),
                None => s.record_event_id(thread_id, agent, day, &stored),
            }
        };
        if let Err(err) = &kept {
            return Err(err.to_string());
        }
        if let Ok(Some(msg)) = kept {
            if let Some(r) =
                sequence_core::proofdb::StepRecord::of(thread_id, msg, agent, model, &ev, |o| {
                    hide.scrub(o)
                })
            {
                s.add_step_proof(&r).map_err(|e| e.to_string())?;
            }
        }
        // Stamped in the lock its write held.
        taps.and_then(|t| t.stamp(&watchers, || stamp_of(&s, &ev, kept.ok().flatten())))
    };
    // Native continuation: a finished turn keeps its vendor session; a failed one drops it, so a session that
    // cannot be resumed is never tried twice. The sessions other seats set aside are theirs and stay.
    if matches!(&ev, AgentEvent::Error { .. }) {
        let _ = store.lock().unwrap().drop_resume(thread_id);
    }
    let ev = sequence_core::proof::shared_step(ev);
    tap_out(&watchers, thread_id, &ev, uid, run_id);
    if *viewer && !emit(ev) {
        *viewer = false;
    }
    Ok(())
}

/// A Usage event's row in usage.db, which Settings > Usage reads (Spend, Sessions, Tokens): stamped with the run's Pilot
/// and its thread's project. Every other event is not usage and is left alone.
/// The time a run's Usage event is stored at, in ms. A run's event with no request id is told apart by this time
/// (`RunUsage::into_event`), so two events of one session in the same millisecond must not share it: the second would
/// read as a repeat and be dropped. Strictly later than the last one this process gave.
fn run_usage_ts() -> i64 {
    static LAST: std::sync::atomic::AtomicI64 = std::sync::atomic::AtomicI64::new(0);
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or_default();
    let mut last = LAST.load(std::sync::atomic::Ordering::Relaxed);
    loop {
        let next = now.max(last + 1);
        match LAST.compare_exchange_weak(
            last,
            next,
            std::sync::atomic::Ordering::Relaxed,
            std::sync::atomic::Ordering::Relaxed,
        ) {
            Ok(_) => return next,
            Err(seen) => last = seen,
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn store_run_usage(
    store: &Arc<Mutex<Store>>,
    usage: &Arc<Mutex<seq_usage::Usage>>,
    run_id: Option<&str>,
    thread_id: i64,
    agent: &str,
    account_id: &str,
    session_id: &str,
    model: &str,
    class: seq_usage::RunClass,
    ev: &AgentEvent,
) {
    let AgentEvent::Usage {
        input_tokens,
        output_tokens,
        cache_read_tokens,
        cache_creation_tokens,
        reasoning_tokens,
        ..
    } = ev
    else {
        return;
    };
    let ts = run_usage_ts();
    // #1042: the session counts toward its Pilot's own monthly limit (store lock released before usage's): the
    // run's own Pilot (`Turn.teammate`, bound by run id), else the DM's, else the side thread's marker.
    let bound = run_id
        .and_then(crate::teammates::run_mate)
        .map(|m| m.teammate);
    let pilot = bound.or_else(|| {
        let s = store.lock().unwrap();
        crate::dm::teammate_of(&s, thread_id).or_else(|| s.session_pilot(thread_id))
    });
    if let (Some(c), false) = (pilot, session_id.is_empty()) {
        if let Err(err) = usage.lock().unwrap().set_session_pilot(session_id, &c) {
            eprintln!("[live] failed to stamp the run's pilot: {err}");
        }
    }
    let project = store
        .lock()
        .unwrap()
        .thread(thread_id)
        .ok()
        .flatten()
        .and_then(|t| t.project)
        .unwrap_or_default();
    crate::usage_people::stamp_speaker(store, usage, thread_id, session_id);
    record_run_usage(
        usage,
        seq_usage::RunUsage {
            provider: agent.into(),
            account_id: account_id.into(),
            session_id: session_id.into(),
            project,
            model: model.into(),
            ts,
            input: *input_tokens,
            output: *output_tokens,
            cache_write: *cache_creation_tokens,
            cache_read: *cache_read_tokens,
            reasoning: *reasoning_tokens,
            request_id: None,
            task_class: class,
        },
    );
}

fn record_run_usage(usage: &Arc<Mutex<seq_usage::Usage>>, run: seq_usage::RunUsage) {
    let result = usage.lock().unwrap().insert_run(run);
    if let Err(err) = result {
        eprintln!("[live] failed to store run usage: {err}");
    }
}

/// What a side thread's end means to the lead that is waiting on it: a failed, limited or stopped child must not read as a
/// finished one with an empty result. Its text says why when the child said nothing.
fn task_result(agent: &str, outcome: &fo::Outcome, text: String) -> (TaskStatus, String) {
    let why = match outcome {
        fo::Outcome::Finished => return (TaskStatus::Done, text),
        // A lost sign-in is said as the person reads it; the lead repeats what it is handed, so the provider's own
        // error (a URL, a request id) stays in the log.
        fo::Outcome::Failed(m) => match crate::turn::auth_error(agent, m) {
            Some(plain) => {
                eprintln!("[live] side thread on {agent} failed: {m}");
                format!("It failed: {}", plain.lines().next().unwrap_or_default())
            }
            None => format!("It failed: {m}"),
        },
        fo::Outcome::Limit(m) => format!("It hit its usage limit and stopped: {m}"),
        fo::Outcome::Stopped => "It was stopped before it finished.".to_string(),
    };
    let text = if text.trim().is_empty() {
        why
    } else {
        format!("{text}\n\n{why}")
    };
    (TaskStatus::Failed, text)
}

/// A live turn's prompt: its role lines in front. The tools note and the environment notice are not in it: each driver
/// is told once per session in its own channel (Claude the `seq` server's MCP instructions, Codex `developerInstructions`,
/// an ACP agent the first prompt of the session: `SessionSpec::instructions` plus the W6 block).
pub fn turn_prompt(_agent: &str, _resumed: bool, role_brief: Option<&str>, body: &str) -> String {
    sequence_core::context::with_preamble(role_brief, body)
}

/// A chat turn's prompt: [`turn_prompt`], then the app rule as its last paragraph, exactly as a brief's, when the person's
/// message (`request`, as they wrote it, without the history or memory packed around it) asks for a new app
/// ([`seq_providers::brief::asks_for_app`], docs/repo-to-app-plan.md slice 2). Every other turn's prompt is
/// [`turn_prompt`]'s, byte for byte.
pub fn chat_turn_prompt(
    agent: &str,
    resumed: bool,
    role_brief: Option<&str>,
    body: &str,
    request: &str,
) -> String {
    seq_providers::brief::with_app_rule(turn_prompt(agent, resumed, role_brief, body), request)
}

pub fn program_for(agent: &str) -> Option<PathBuf> {
    seq_clis::detect()
        .into_iter()
        .find(|d| d.kind == agent)
        .map(|d| d.path)
}

/// One turn of a side thread, queued or running (see [`Live::run_child`]).
struct ChildTurn {
    tid: i64,
    parent: i64,
    task_id: String,
    agent: String,
    title: String,
    label: Option<String>,
    args: Vec<String>,
    program: PathBuf,
    folder: Option<PathBuf>,
    run_id: String,
    depth: u32,
    prompt: String,
    resume_prompt: Option<String>,
    permit: Option<tokio::sync::OwnedSemaphorePermit>,
    tx: watch::Sender<TaskResult>,
    /// Works in its own git worktree (polish 3.1), made from `folder` when that is a git repository.
    isolate: bool,
}

/// What [`Live::spawn_side`] starts.
pub struct SideSpawn {
    pub parent: i64,
    pub agent: String,
    pub run: sequence_core::providers::DelegateRun,
    /// The task, as the thread shows it and the agent reads it.
    pub prompt: String,
    /// The thread's title; the task's first sentence when none is asked for.
    pub title: Option<String>,
    pub depth: u32,
    pub judge: Judge,
    pub teammate: Option<sequence_core::teammates::Teammate>,
    /// Refuse past the lead's child-agent budget, checked as the thread is made.
    pub capped: bool,
}

/// How a side thread's tool calls are judged.
pub enum Judge {
    /// Like the run that started it.
    Inherit(String),
    /// In the mode of the person who asked.
    Mode(Mode),
    /// A routine (wave 35): unattended in `mode` (the pilot's own; ticket 311), but a question that mode still
    /// raises waits up to `hold_ms` for the owner ("Waiting on you") instead of failing the run, then is denied.
    /// `grant` is the one call the owner already allowed (a re-run after a restart).
    Held {
        hold_ms: u64,
        grant: Option<String>,
        mode: Mode,
    },
}

/// How much of a worktree's patch the `worktree` tool's diff returns to a lead.
pub const WORKTREE_PATCH_MAX: usize = 16 * 1024;

/// A writing side thread's worktree as the UI shows it (`thread://spawned`, `thread://report`, `thread://worktree`):
/// its branch, and while it is there its folder and the lines it adds and removes against the merge base.
#[derive(Debug, Clone, PartialEq, serde::Serialize)]
pub struct WorktreeView {
    pub branch: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub path: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub added: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub removed: Option<u64>,
    /// The diff stat, for the lead's `await`.
    #[serde(skip)]
    pub stat: String,
    /// Why a finished writer's worktree was not removed: what is uncommitted, or the commits not merged yet.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub left: Option<String>,
}

/// Writing side threads' git worktrees (polish 3.1, decision D2; `sequence_core::worktree`).
impl Live {
    /// The folder a thread works in: its own worktree when it has one that is still there, else its project folder.
    pub fn lead_folder(&self, thread: i64) -> Option<PathBuf> {
        let s = self.store.lock().unwrap();
        if let Some((dir, _)) = s.thread_worktree(thread).ok().flatten() {
            let dir = PathBuf::from(dir);
            if dir.is_dir() {
                return Some(dir);
            }
        }
        s.thread(thread)
            .ok()
            .flatten()
            .and_then(|t| t.project)
            .filter(|p| !p.trim().is_empty())
            .map(PathBuf::from)
    }

    /// The folder a writing side thread works in: its worktree, made from `from` (its lead's folder) the first time and
    /// from the same place again after a merge removed it, on the base branch the thread picked (else the current one), and recorded on the thread (the folder inside the worktree
    /// that matches `from`, and `from`). `None` when that folder is not in a git repository with a commit: the thread
    /// shares it, as before. Blocking (git).
    pub fn work_folder(&self, tid: i64, from: Option<&Path>) -> Result<Option<PathBuf>, String> {
        let recorded = self
            .store
            .lock()
            .unwrap()
            .thread_worktree(tid)
            .map_err(|e| e.to_string())?;
        let from = match (recorded, from) {
            (Some((_, repo)), _) => PathBuf::from(repo),
            (None, Some(f)) => f.to_path_buf(),
            (None, None) => return Ok(None),
        };
        if !worktree::is_repo(&from) {
            return Ok(None);
        }
        let base = self
            .store
            .lock()
            .unwrap()
            .kv(&worktree_base_key(tid))
            .ok()
            .flatten()
            .filter(|b| !b.is_empty());
        let (from_origin, prefix) = {
            let s = self.store.lock().unwrap();
            let ws = s.thread_workspace(tid).ok().flatten();
            (
                sequence_core::settings::worktrees_from_origin(&s, ws.as_deref()),
                sequence_core::settings::branch_prefix(&s, ws.as_deref()),
            )
        };
        let wt = worktree::create_from(
            &self.data,
            &from,
            &self.worktree_key(tid),
            base.as_deref(),
            from_origin,
            &prefix,
        )?;
        let dir = wt.path.join(worktree::subdir(&from).unwrap_or_default());
        std::fs::create_dir_all(&dir)
            .map_err(|e| format!("Could not make {}: {e}", dir.display()))?;
        self.store
            .lock()
            .unwrap()
            .set_thread_worktree(tid, Some((&dir.to_string_lossy(), &from.to_string_lossy())))
            .map_err(|e| e.to_string())?;
        Ok(Some(dir))
    }

    /// The folder a turn in `thread` runs in when the thread has a worktree recorded (made again when a merge removed
    /// it), so the person's own message in a writer's thread edits its worktree, never the project. `None`: it has none.
    pub async fn turn_worktree(self: &Arc<Self>, thread: i64) -> Result<Option<PathBuf>, String> {
        let recorded = self
            .store
            .lock()
            .unwrap()
            .thread_worktree(thread)
            .map_err(|e| e.to_string())?;
        // An empty folder: the thread was started "New worktree" or its last one was merged or discarded away.
        let fresh = matches!(&recorded, Some((dir, _)) if dir.is_empty());
        if recorded.is_none() {
            return Ok(None);
        }
        let live = self.clone();
        let dir = crate::rt::spawn_blocking(move || live.work_folder(thread, None))
            .await
            .map_err(|e| e.to_string())??;
        if fresh && dir.is_some() {
            let live = self.clone();
            let view = crate::rt::spawn_blocking(move || live.worktree_view(thread))
                .await
                .ok()
                .flatten();
            if let Some(view) = view {
                self.emit_worktree(thread, "made", &view, json!({}));
            }
        }
        Ok(dir)
    }

    /// Side thread `tid`'s worktree as recorded, while it is still there.
    fn worktree_of(&self, tid: i64) -> Result<worktree::Worktree, String> {
        let (dir, from) = self
            .store
            .lock()
            .unwrap()
            .thread_worktree(tid)
            .map_err(|e| e.to_string())?
            .ok_or_else(|| {
                format!("thread {tid} has no worktree: it worked in its lead's folder")
            })?;
        if dir.is_empty() {
            return Err(format!(
                "thread {tid}'s worktree was merged or discarded; its next turn gets a fresh one"
            ));
        }
        worktree::open(&self.data, Path::new(&from), &self.worktree_key(tid))
    }

    /// What thread `tid`'s worktree and branch are called: `bot-<bot>-<proposal>` for an approved bot chat, else the thread id.
    pub fn worktree_key(&self, tid: i64) -> String {
        self.store
            .lock()
            .unwrap()
            .bot_worktree_key(tid)
            .unwrap_or_else(|| tid.to_string())
    }

    /// Side thread `tid`'s worktree as the UI and its lead see it now; `None` for a thread without one. Blocking (git).
    fn worktree_view(&self, tid: i64) -> Option<WorktreeView> {
        let wt = self.worktree_of(tid).ok()?;
        let folder = self
            .store
            .lock()
            .unwrap()
            .thread_worktree(tid)
            .ok()
            .flatten()
            .map(|(dir, _)| dir)
            .filter(|dir| !dir.is_empty())
            .unwrap_or_else(|| wt.path.to_string_lossy().into_owned());
        let mut view = WorktreeView {
            branch: wt.branch.clone(),
            path: Some(folder),
            added: None,
            removed: None,
            stat: String::new(),
            left: None,
        };
        match worktree::diff(&wt, 0) {
            Ok(d) => {
                view.added = Some(d.files.iter().filter_map(|f| f.added).sum());
                view.removed = Some(d.files.iter().filter_map(|f| f.removed).sum());
                view.stat = d.stat;
            }
            Err(e) => view.stat = format!("its diff could not be read: {e}"),
        }
        Some(view)
    }

    /// [`Live::worktree_view`] off the async runtime: a writer's branch and diff for its lead's `await` and the UI.
    async fn worktree_note(self: &Arc<Self>, tid: i64) -> Option<WorktreeView> {
        let live = self.clone();
        crate::rt::spawn_blocking(move || live.worktree_view(tid))
            .await
            .ok()
            .flatten()
    }

    /// A finished writer's worktree, wrapped up: removed with its branch when it is clean and
    /// its branch is merged (a writer that wrote nothing has nothing to merge), `None` then, with `thread://worktree`
    /// `finish` sent. Otherwise left as it is, never forced, and the view says why in `left`. Blocking (git).
    pub fn wrap_up_worktree(&self, tid: i64) -> Option<WorktreeView> {
        let wt = self.worktree_of(tid).ok()?;
        let done = worktree::finish(&wt);
        if done.removed {
            let _ = self.store.lock().unwrap().end_thread_worktree(tid);
            let gone = WorktreeView {
                branch: wt.branch,
                path: None,
                added: None,
                removed: None,
                stat: String::new(),
                left: None,
            };
            self.emit_worktree(tid, "finish", &gone, json!({}));
            return None;
        }
        let mut view = self.worktree_view(tid)?;
        view.left = done.left;
        Some(view)
    }

    /// [`Live::wrap_up_worktree`] off the async runtime: what a finished writer's lead and the UI are told.
    async fn worktree_wrap_up(self: &Arc<Self>, tid: i64) -> Option<WorktreeView> {
        let live = self.clone();
        crate::rt::spawn_blocking(move || live.wrap_up_worktree(tid))
            .await
            .ok()
            .flatten()
    }

    /// `thread://tools` `{thread_id, after, upto}`: Sequence's own thread server (`seqd mcp thread`) wrote the rows
    /// `(after, upto]` of the thread into the store; the open thread draws them without a reload (Nova MCP slice 2).
    pub fn thread_tools_changed(&self, thread_id: i64, after: i64, upto: i64) {
        let _ = self.events.send(
            "thread://tools",
            json!({"thread_id": thread_id, "after": after, "upto": upto}),
        );
    }

    /// `settings://changed`, as the store's own hook says it, for a write another process made (an agent's
    /// `settings_change` through `seqd mcp thread`).
    pub fn settings_changed_elsewhere(&self, workspace: Option<&str>) {
        let c = sequence_core::changes::Change::Settings {
            workspace: workspace.map(String::from),
        };
        let _ = self.events.send(c.event(), c);
    }

    /// `thread://worktree` `{thread_id, action, branch, path?, added?, removed?, ...}`: the worktree was made, or the
    /// thread committed, merged, finished (removed because it was clean and merged) or discarded. No `path` once it is gone.
    fn emit_worktree(&self, tid: i64, action: &str, view: &WorktreeView, extra: Value) {
        let mut v = serde_json::to_value(view).unwrap_or_else(|_| json!({}));
        v["thread_id"] = json!(tid);
        v["action"] = json!(action);
        if let (Value::Object(m), Value::Object(more)) = (&mut v, extra) {
            m.extend(more);
        }
        let _ = self.events.send("thread://worktree", v);
    }

    /// Whether runs here are listed `browser` and `computer`, Main's: the browser by its one switch
    /// ([`crate::browser::enabled`], on by default), computer use by `tools.json` (off with no file).
    pub fn tool_switches(&self) -> seq_mcp::ToolSwitches {
        let mut s = seq_mcp::ToolSwitches::load(&self.data.join(seq_mcp::TOOL_SWITCHES_FILE));
        s.browser = self
            .store
            .lock()
            .map(|st| crate::browser::enabled(&st, &self.data, None))
            .unwrap_or(true);
        s
    }

    /// Set one or both switches, keeping the other as saved: the browser's in Main's settings
    /// ([`crate::browser::set_enabled`]), computer use's in `tools.json`, written whole. `AppHarness::caps` reads both at
    /// every listing, so every open run sees the change on its next `tools/list`, with no restart.
    pub fn set_tool_switches(
        &self,
        browser: Option<bool>,
        computer: Option<bool>,
    ) -> std::io::Result<seq_mcp::ToolSwitches> {
        if let Some(b) = browser {
            let st = self
                .store
                .lock()
                .map_err(|e| std::io::Error::other(e.to_string()))?;
            crate::browser::set_enabled(&st, None, b).map_err(std::io::Error::other)?;
        }
        if let Some(c) = computer {
            let path = self.data.join(seq_mcp::TOOL_SWITCHES_FILE);
            let mut s = seq_mcp::ToolSwitches::load(&path);
            s.computer = c;
            s.save(&path)?;
        }
        Ok(self.tool_switches())
    }

    /// The approval run Ship asks under for thread `tid`: a `t<tid>-<agent>-<n>` id, so the question maps to the thread
    /// (`thread_id_from_run_id`) and its chat draws the card.
    pub(crate) fn ship_run_id(tid: i64) -> String {
        format!("t{tid}-ship-1")
    }

    /// Ship thread `tid` (#1237): ask once through the approval card (a `git push` of its own branch, judged in the
    /// person's saved mode), then commit what is uncommitted with `message` (else the thread's title), push the branch
    /// to `origin` and open a pull request with `gh` when it is on `path` and signed in. A Deny changes nothing.
    pub async fn worktree_ship(
        &self,
        tid: i64,
        message: Option<String>,
        path: std::ffi::OsString,
    ) -> Result<Value, String> {
        let (title, project) = {
            let s = self.store.lock().unwrap();
            let t = s
                .thread(tid)
                .map_err(|e| e.to_string())?
                .ok_or_else(|| format!("There is no thread {tid}"))?;
            if matches!(
                ThreadStatus::parse(&t.status),
                Some(ThreadStatus::Running | ThreadStatus::Queued)
            ) {
                return Err(format!(
                    "thread {tid} is still working. await it, then ship its worktree."
                ));
            }
            (t.title, t.project)
        };
        let wt = self.worktree_of(tid)?;
        let run = Self::ship_run_id(tid);
        struct Detach<'a>(&'a ApprovalHub, &'a str);
        impl Drop for Detach<'_> {
            fn drop(&mut self) {
                self.0.detach(self.1);
            }
        }
        let _detach = Detach(&self.hub, &run);
        let mode = self
            .store
            .lock()
            .unwrap()
            .app_settings_explicit_permission()
            .unwrap_or_else(|| {
                sequence_core::router::load(&self.data.join("agent-settings.json")).permission
            });
        self.hub.set_run_mode(&run, mode);
        {
            let s = self.store.lock().unwrap();
            // The thread's workspace narrows Main's mode, wherever that came from, and holds its rules.
            sequence_core::workspace_rules::pin_workspace(&self.hub, &s, tid, &run);
            apply_project_policy(&self.hub, &s, &run, project.as_deref());
            apply_guardrails(&self.hub, &s, &run);
        }
        // The card's text is the command: what runs, then what Ship does in words.
        let b = &wt.branch;
        let input = json!({ "command": format!(
            "git push --no-follow-tags -u origin {b} # Ship: commit what is left, push branch {b}, and open a pull request on GitHub if gh is signed in"
        ) });
        if !self.hub.request(&run, "Bash", input).await.allowed() {
            return Err(format!(
                "Not shipped: pushing {} was not allowed.",
                wt.branch
            ));
        }
        // A turn that started while the card waited owns the worktree now.
        let status = self
            .store
            .lock()
            .unwrap()
            .thread(tid)
            .map_err(|e| e.to_string())?
            .map(|t| t.status);
        if matches!(status.as_deref(), Some("running" | "queued")) {
            return Err(format!("Not shipped: thread {tid} started working while Ship waited. Ship it once it is done."));
        }
        let message = message.filter(|m| !m.trim().is_empty()).unwrap_or(title);
        let off = self.gh_off();
        let written = self.write_ship_text(tid, &wt, &message).await;
        let shipped = crate::rt::spawn_blocking(move || {
            worktree::ship(&wt, &message, &path, &off, written.as_ref())
        })
        .await
        .map_err(|e| e.to_string())??;
        if let Some(url) = &shipped.pr {
            // The PR the run opened is the session's until it is replaced or cleared: store it, and the fresh state
            // (`open`), so the session row and the PR pane draw before the next read.
            {
                let s = self.store.lock().unwrap();
                let _ = s.set_session_pr(tid, url);
                let _ = s.set_session_pr_state(tid, Some("open"));
            }
            if let Some(view) = self.worktree_view(tid) {
                self.emit_worktree(tid, "ship", &view, json!({ "pr": url }));
            }
        }
        serde_json::to_value(shipped).map_err(|e| e.to_string())
    }

    /// One thread's pull request read back through `gh pr view` (lane 3): the stored URL when the session left one,
    /// else the PR the worktree's branch is for. `{state:"none"}` when there is no thread, no repo, or gh reports no
    /// request; `{state:"unknown", why}` when gh cannot answer — a pane draws what it has, it never dies on gh. A
    /// good read lands in `threads.pr_state` (and back-fills `pr` when gh names a URL we had not stored) so the
    /// session row stays truthful between reads.
    pub async fn thread_pr_status(&self, tid: i64, path: std::ffi::OsString) -> Value {
        let (dir, url) = {
            let s = self.store.lock().unwrap();
            let Some(t) = s.thread(tid).ok().flatten() else {
                return json!({ "state": "none" });
            };
            let dir = s
                .thread_worktree(tid)
                .ok()
                .flatten()
                .map(|(w, _)| w)
                .filter(|w| std::path::Path::new(w).is_dir())
                .or(t.project);
            let Some(dir) = dir else {
                return json!({ "state": "none" });
            };
            (
                std::path::PathBuf::from(dir),
                s.session_pr(tid).ok().flatten(),
            )
        };
        let off = self.gh_off();
        let read = crate::rt::spawn_blocking(move || {
            worktree::pr_status(&dir, url.as_deref(), &path, &off)
        })
        .await;
        match read {
            Ok(Ok(st)) => {
                // A state that changed since the last read is worktree news: emit once, so the pane and the session
                // row draw it. The same read answering the same state emits nothing — no read/emit/read loop.
                let changed = {
                    let s = self.store.lock().unwrap();
                    let was = s.session_pr_state(tid).ok().flatten();
                    let _ = s.set_session_pr_state(tid, Some(&st.state));
                    if !st.url.is_empty() {
                        let _ = s.set_session_pr(tid, &st.url);
                    }
                    was.as_deref() != Some(st.state.as_str())
                };
                if changed {
                    if let Some(view) = self.worktree_view(tid) {
                        self.emit_worktree(tid, "ship", &view, json!({ "pr_state": st.state }));
                    }
                }
                self.pr_watch_step(tid, &st);
                if matches!(st.state.as_str(), "merged" | "closed") {
                    self.pr_settle(tid, &st.state);
                }
                serde_json::to_value(&st).unwrap_or_else(|_| json!({ "state": "unknown" }))
            }
            Ok(Err(e)) if e == "no pull request" => json!({ "state": "none" }),
            Ok(Err(e)) => json!({ "state": "unknown", "why": e }),
            Err(e) => json!({ "state": "unknown", "why": e.to_string() }),
        }
    }

    /// Mark thread `tid`'s draft pull request ready for review (`gh pr ready`), then read it back: the fresh
    /// `thread_pr_status` answer. An error when the thread has no stored request or gh refuses.
    pub async fn pr_mark_ready(&self, tid: i64, path: std::ffi::OsString) -> crate::R<Value> {
        let (dir, url) = {
            let s = self.store.lock().unwrap();
            let t = s
                .thread(tid)
                .map_err(crate::e)?
                .ok_or_else(|| "no such thread".to_string())?;
            let dir = s
                .thread_worktree(tid)
                .ok()
                .flatten()
                .map(|(w, _)| w)
                .filter(|w| std::path::Path::new(w).is_dir())
                .or(t.project)
                .ok_or_else(|| "this thread has no folder".to_string())?;
            let url = s
                .session_pr(tid)
                .ok()
                .flatten()
                .ok_or_else(|| "this thread has no pull request".to_string())?;
            (std::path::PathBuf::from(dir), url)
        };
        let p = path.clone();
        let off = self.gh_off();
        crate::rt::spawn_blocking(move || worktree::pr_ready(&dir, &url, &p, &off))
            .await
            .map_err(crate::e)??;
        Ok(self.thread_pr_status(tid, path).await)
    }

    /// The log of one check of thread `tid`'s pull request, by the check's page: `{log}` (`worktree::pr_check_log`).
    pub async fn pr_check_log(
        &self,
        tid: i64,
        url: String,
        path: std::ffi::OsString,
    ) -> crate::R<Value> {
        let dir = self.thread_folder(tid)?;
        let off = self.gh_off();
        let log =
            crate::rt::spawn_blocking(move || worktree::pr_check_log(&dir, &url, &path, &off))
                .await
                .map_err(crate::e)??;
        Ok(json!({ "log": log }))
    }

    /// The commit message and pull request text a model writes for Ship when Settings, Source control has "Write commit
    /// messages and pull requests with a model" on for this thread's workspace: the same cheap one-shot model that names
    /// chats, asked `writing::prompt` over the change (`worktree::writing_context`). `None` when it is off, no agent is
    /// connected, or the model fails or answers with no subject, and Ship does what it always did.
    async fn write_ship_text(
        &self,
        tid: i64,
        wt: &worktree::Worktree,
        title: &str,
    ) -> Option<sequence_core::writing::Written> {
        let instructions = {
            let s = self.store.lock().unwrap();
            let ws = s.thread_workspace(tid).ok().flatten();
            sequence_core::settings::writing(&s, ws.as_deref())?
        };
        let available: Vec<String> = (self.detect)().into_iter().map(|c| c.kind).collect();
        let (agent, args) = crate::naming::title_run(&available)?;
        let program = self.program_for(agent)?;
        let w = wt.clone();
        let change = crate::rt::spawn_blocking(move || worktree::writing_context(&w))
            .await
            .ok()?
            .ok()?;
        let prompt = sequence_core::writing::prompt(&instructions, title, &change);
        let account = self.account_for(tid, agent);
        let _active = ACTIVE.begin(agent);
        let raw = crate::naming::ask_raw(program, account, args, &prompt, WRITE_WAIT).await?;
        sequence_core::writing::clean(&raw)
    }

    /// The hosts switched off in Settings, Source control (Main's `source_control_hosts` entries set to false): Nova
    /// runs no gh for a repo whose `origin` is on one of them.
    fn gh_off(&self) -> Vec<String> {
        let s = self.store.lock().unwrap();
        sequence_core::settings::hosts_off(&s)
    }

    /// The tokens at which thread `thread_id`'s CLI compacts by itself in a `window` it reported
    /// ([`crate::compact::at`]): read from the CLI's own settings in its account's home and the thread's folder, the
    /// provider's variables set in Settings, then Nova's own environment, which every session inherits.
    pub fn compact_at(&self, thread_id: i64, provider: &str, window: u64) -> Option<u64> {
        let home = self.account_for(thread_id, provider).config_dir;
        let folder = self.thread_folder(thread_id).ok();
        let vars = crate::provider_env::list(&self.store.lock().unwrap(), provider);
        crate::compact::at(provider, window, &home, folder.as_deref(), &|key| {
            vars.iter()
                .find(|v| v.name == key)
                .and_then(|v| v.value.clone())
                .or_else(|| std::env::var(key).ok())
        })
    }

    /// The folder thread `tid`'s turns run in: its worktree while that is there, else its project.
    fn thread_folder(&self, tid: i64) -> crate::R<std::path::PathBuf> {
        let s = self.store.lock().unwrap();
        let t = s
            .thread(tid)
            .map_err(crate::e)?
            .ok_or_else(|| "no such thread".to_string())?;
        s.thread_worktree(tid)
            .ok()
            .flatten()
            .map(|(w, _)| w)
            .filter(|w| std::path::Path::new(w).is_dir())
            .or(t.project)
            .filter(|p| !p.is_empty())
            .map(std::path::PathBuf::from)
            .ok_or_else(|| "this thread has no folder".to_string())
    }

    /// Thread `tid`'s checkpoints, newest first: `[{id, at, label}]` (`sequence_core::checkpoint`). Empty for a
    /// thread with no folder, or one outside git.
    pub async fn thread_checkpoints(&self, tid: i64) -> crate::R<Value> {
        let Ok(dir) = self.thread_folder(tid) else {
            return Ok(json!([]));
        };
        let all = crate::rt::spawn_blocking(move || {
            sequence_core::checkpoint::list(&dir, &tid.to_string())
        })
        .await
        .map_err(crate::e)??;
        Ok(serde_json::to_value(all).unwrap_or_else(|_| json!([])))
    }

    /// Put thread `tid`'s files back as checkpoint `id` held them: `{undo: {id, at, label}, files}`. Refused while
    /// the thread works, since its agent is writing the same files. Ends the thread's session (warm or resumable) and
    /// tells the pane the folder changed.
    pub async fn thread_restore(&self, tid: i64, id: String) -> crate::R<Value> {
        let dir = self.thread_folder(tid)?;
        let status = self
            .store
            .lock()
            .unwrap()
            .thread(tid)
            .map_err(crate::e)?
            .map(|t| t.status);
        if matches!(status.as_deref(), Some("running" | "queued")) {
            return Err("Stop the turn first: the agent is still writing these files.".into());
        }
        let done = crate::rt::spawn_blocking(move || {
            sequence_core::checkpoint::restore(&dir, &tid.to_string(), &id)
        })
        .await
        .map_err(crate::e)??;
        // The session that wrote what was undone would carry on as if it were still there: it ends (warm or resumable),
        // and the next turn starts fresh from the chat.
        if let Some(w) = self.sessions.remove_thread(tid) {
            self.close_warm(vec![w]).await;
        }
        let _ = self.store.lock().unwrap().clear_resume(tid);
        let _ = self.events.send(
            "thread://worktree",
            json!({ "thread_id": tid, "action": "restore", "files": done.files }),
        );
        Ok(serde_json::to_value(done).unwrap_or_else(|_| json!({})))
    }

    /// Seed a chat that works on thread `tid`'s pull request (the pane's "Work on this"): a new listed
    /// thread in the request's worktree folder or its project, the request's URL and last read state
    /// carried over (`threads.pr`, `pr_state`), its first message naming the request — number, title,
    /// url and branches as `gh pr view` reads them now, else just the stored URL — so the agent it is
    /// sent to sees the request. `{thread_id, title, pr}`; an error when the thread has no request
    /// `gh` or the store knows of.
    pub async fn work_on_pr(&self, tid: i64, path: std::ffi::OsString) -> crate::R<Value> {
        let st = self.thread_pr_status(tid, path).await;
        let (agent, folder, stored_url, stored_state) = {
            let s = self.store.lock().unwrap();
            let t = s
                .thread(tid)
                .map_err(crate::e)?
                .ok_or_else(|| format!("There is no thread {tid}"))?;
            let folder = s
                .thread_worktree(tid)
                .ok()
                .flatten()
                .map(|(w, _)| w)
                .filter(|w| std::path::Path::new(w).is_dir())
                .or(t.project);
            (
                t.agent,
                folder,
                s.session_pr(tid).ok().flatten(),
                s.session_pr_state(tid).ok().flatten(),
            )
        };
        let read_state = st["state"]
            .as_str()
            .filter(|x| matches!(*x, "open" | "draft" | "merged" | "closed"));
        let url = match st["url"].as_str().filter(|u| !u.is_empty()) {
            Some(u) => u.to_string(),
            None => stored_url.ok_or_else(|| format!("Thread {tid} has no pull request."))?,
        };
        let state = read_state.map(String::from).or(stored_state);
        let (title, seed) = match read_state {
            Some(_) => {
                let n = st["number"].as_u64().unwrap_or(0);
                let pr_title = st["title"].as_str().unwrap_or_default();
                let branches = match (st["head"].as_str(), st["base"].as_str()) {
                    (Some(h), Some(b)) if !h.is_empty() && !b.is_empty() => {
                        format!(" (branch {h} into {b})")
                    }
                    _ => String::new(),
                };
                (
                    format!("Work on PR #{n}"),
                    format!("Work on pull request #{n} \"{pr_title}\": {url}{branches}."),
                )
            }
            None => (
                "Work on a pull request".to_string(),
                format!("Work on pull request: {url}."),
            ),
        };
        let new = {
            let s = self.store.lock().unwrap();
            let new = s
                .create_thread_as(&title, &agent, None, "chat", folder.as_deref())
                .map_err(crate::e)?;
            let _ = s.set_session_pr(new, &url);
            let _ = s.set_session_pr_state(new, state.as_deref());
            s.add_message(new, "user", "text", &seed)
                .map_err(crate::e)?;
            new
        };
        Ok(json!({ "thread_id": new, "title": title, "pr": url }))
    }

    /// The pull request landed: the session settles — `done`, once, never while a run on it is still
    /// live and never twice on the same read (`thread://done` tells the surfaces, `pr_state` says
    /// which way it landed). It never settles the thread in the sidebar (T3 auto settles on merged PRs; here a merged
    /// PR does not settle its thread yet, and people choose it).
    fn pr_settle(&self, tid: i64, state: &str) {
        let settled = {
            let s = self.store.lock().unwrap();
            let status = s
                .thread(tid)
                .ok()
                .flatten()
                .map(|t| t.status)
                .unwrap_or_default();
            let still = ThreadStatus::parse(&status)
                .is_some_and(|st| st.is_working() || st == ThreadStatus::Done);
            !status.is_empty() && !still && s.set_status(tid, "done").is_ok()
        };
        if settled {
            let _ = self.events.send(
                "thread://done",
                json!({ "thread_id": tid, "pr_state": state }),
            );
        }
    }

    /// One pass of the pull-request poll: every thread whose stored request is still in play is read
    /// again through `gh` — the same read [`Live::thread_pr_status`] makes, so its check rows, the
    /// stored state and the merge settle all ride it. Nova is local-first with no public endpoint a
    /// GitHub webhook could reach, so relayed `gh` polling on the app's clock is the webhook tier;
    /// `gh` handles its own sign-in.
    pub async fn pr_poll_pass(&self, path: std::ffi::OsString) {
        let tids = self
            .store
            .lock()
            .unwrap()
            .pr_threads_open()
            .unwrap_or_default();
        for tid in tids {
            let _ = self.thread_pr_status(tid, path.clone()).await;
        }
    }

    /// The app's pull-request poll, once per process (started by `services::start`): a minute's
    /// cadence is fresh enough for a pane row and cheap enough to leave on — nothing runs while no
    /// stored request is in play.
    pub fn start_pr_poll(self: &Arc<Self>) {
        static ONCE: std::sync::OnceLock<()> = std::sync::OnceLock::new();
        ONCE.get_or_init(|| {
            let live = self.clone();
            let path = std::env::var_os("PATH").unwrap_or_default();
            crate::rt::spawn(async move {
                let mut every = tokio::time::interval(std::time::Duration::from_secs(60));
                loop {
                    every.tick().await;
                    live.pr_poll_pass(path.clone()).await;
                }
            });
        });
    }

    /// One pass of the events-plugin feed poll: every `events` corpus source (what a `kind:
    /// "events"` plugin installs) has its declared read tool pulled through
    /// [`ConnectorSource`](sequence_core::corpus::adapters::connector::ConnectorSource) — read-only
    /// and fail closed, exactly the corpus sync's path. Each document the source has not seen is
    /// posted once to the plugin's feed thread, so the Activity feed lists it like any reply; the
    /// corpus row holds the cursor, the dedupe and the last error (`seqd corpus list` shows the
    /// feed's health). A feed is one way and append-only: nothing posts back, and what it once
    /// posted stays. The pass is cheap with no feeds — a missing corpus db means none exist.
    pub async fn events_poll_pass(self: &Arc<Self>) {
        if !sequence_core::corpus::db_path(&self.data).is_file() {
            return;
        }
        let live = self.clone();
        let _ = crate::rt::spawn_blocking(move || live.feed_pass()).await;
    }

    /// The blocking part of [`Live::events_poll_pass`]: the pulls, the dedupe writes, the posts.
    fn feed_pass(&self) {
        use sequence_core::corpus::adapters::connector::ConnectorSource;
        use sequence_core::corpus::store::Put;
        use sequence_core::corpus::{self, Adapter, CorpusStore, Document};
        let Ok(mut corpus) = CorpusStore::open(corpus::db_path(&self.data)) else {
            return;
        };
        let feeds: Vec<corpus::store::SourceRow> = corpus
            .sources()
            .unwrap_or_default()
            .into_iter()
            .filter(|s| s.kind == "events")
            .collect();
        if feeds.is_empty() {
            return;
        }
        let connectors =
            seq_mcp::plugins::runnable(self.store.lock().unwrap().connectors().unwrap_or_default());
        let now = seq_accounts::now_ms();
        for src in feeds {
            let pull =
                ConnectorSource::for_config(&src.config, &connectors, &crate::connectors::Vault)
                    .and_then(|a| a.pull(&src.cursor));
            let pull = match pull {
                Ok(p) => p,
                Err(e) => {
                    let _ = corpus.finish_sync(src.id, now, &e);
                    continue;
                }
            };
            let mut error = String::new();
            for doc in &pull.docs {
                let doc = Document {
                    ext_id: doc.ext_id.clone(),
                    title: sequence_core::proof::redact_secrets(&doc.title),
                    author: doc.author.clone(),
                    ts: doc.ts,
                    url: doc.url.clone(),
                    acl: doc.acl.clone(),
                    text: sequence_core::proof::redact_secrets(&doc.text),
                };
                match corpus.put_doc(&src, &doc) {
                    Ok(Put::New) => self.feed_post(&src, &connectors, &doc),
                    Ok(_) => {}
                    Err(e) => {
                        error = e.to_string();
                        break;
                    }
                }
            }
            let _ = corpus.set_cursor(src.id, &pull.cursor);
            let _ = corpus.finish_sync(src.id, now, &error);
        }
    }

    /// One new event into the plugin's feed thread (made on its first event, kept in `app_kv`
    /// `plugin_feed.<plugin id>`): a `text` message under the plugin's name, then `thread://tools`
    /// so an open thread draws the rows without a reload.
    fn feed_post(
        &self,
        src: &sequence_core::corpus::store::SourceRow,
        connectors: &[sequence_core::connectors::Connector],
        doc: &sequence_core::corpus::Document,
    ) {
        let key = format!("plugin_feed.{}", src.name);
        let (tid, first, last) = {
            let s = self.store.lock().unwrap();
            let mut tid = s
                .kv(&key)
                .ok()
                .flatten()
                .and_then(|v| v.parse::<i64>().ok())
                .filter(|id| s.thread(*id).ok().flatten().is_some());
            if tid.is_none() {
                let wanted = crate::json_from_str::<Value>(&src.config).unwrap_or_default()
                    ["connector"]
                    .as_str()
                    .unwrap_or_default()
                    .to_string();
                let title = connectors
                    .iter()
                    .find(|c| c.id == wanted)
                    .map(|c| c.name.clone())
                    .unwrap_or_else(|| src.name.clone());
                if let Ok(new) = s.create_thread_as(&title, &src.name, None, "chat", None) {
                    let _ = s.set_kv(&key, &new.to_string());
                    tid = Some(new);
                }
            }
            let Some(tid) = tid else { return };
            let mut body = String::new();
            if !doc.title.is_empty() && !doc.text.starts_with(&doc.title) {
                body.push_str(&doc.title);
                body.push('\n');
            }
            body.push_str(&doc.text);
            if !doc.url.is_empty() {
                body.push('\n');
                body.push_str(&doc.url);
            }
            let author = format!("plugin:{}", src.name);
            match s.add_message_by(tid, "user", "text", &body, Some(&author)) {
                Ok(id) => (tid, id, id),
                Err(_) => return,
            }
        };
        self.thread_tools_changed(tid, first - 1, last);
    }

    /// The app's events-plugin feed poll, once per process (started by `services::start`): the
    /// same minute's cadence as the pull-request poll — a feed of inbound events, not a webhook.
    pub fn start_events_poll(self: &Arc<Self>) {
        static ONCE: std::sync::OnceLock<()> = std::sync::OnceLock::new();
        ONCE.get_or_init(|| {
            let live = self.clone();
            crate::rt::spawn(async move {
                let mut every = tokio::time::interval(std::time::Duration::from_secs(60));
                loop {
                    every.tick().await;
                    live.events_poll_pass().await;
                }
            });
        });
    }

    /// One action on side thread `tid`'s worktree, for its lead's `worktree` tool and the app's commands: `diff` (the
    /// patch cut at `patch_max`), `commit` (`message`), `merge` (the project's push and merge gates on the result, each
    /// run kept in the gate history; merged, the worktree and its branch are removed) or `discard` (over uncommitted
    /// changes only with `force`, the person's). Refused while the thread is still working, except a diff. Blocking.
    pub fn worktree_action(
        &self,
        tid: i64,
        action: &str,
        message: Option<&str>,
        force: bool,
        patch_max: usize,
    ) -> Result<Value, String> {
        let project = {
            let s = self.store.lock().unwrap();
            let t = s
                .thread(tid)
                .map_err(|e| e.to_string())?
                .ok_or_else(|| format!("There is no thread {tid}"))?;
            if action != "diff"
                && matches!(
                    ThreadStatus::parse(&t.status),
                    Some(ThreadStatus::Running | ThreadStatus::Queued)
                )
            {
                return Err(format!(
                    "thread {tid} is still working. await it, then {action} its worktree."
                ));
            }
            t.project
        };
        let wt = self.worktree_of(tid)?;
        let gone = WorktreeView {
            branch: wt.branch.clone(),
            path: None,
            added: None,
            removed: None,
            stat: String::new(),
            left: None,
        };
        let out = match action {
            "diff" => serde_json::to_value(worktree::diff(&wt, patch_max)?),
            "commit" => {
                let sha = worktree::commit(&wt, message.unwrap_or_default())?;
                if let Some(view) = self.worktree_view(tid) {
                    self.emit_worktree(tid, "commit", &view, json!({ "sha": sha }));
                }
                Ok(json!({ "branch": wt.branch, "sha": sha }))
            }
            "merge" => {
                let key = crate::project_key(project);
                let gates = self.store.lock().unwrap().gates(&key)?;
                let report = worktree::merge(&wt, None, &gates)?;
                {
                    let s = self.store.lock().unwrap();
                    for run in &report.runs {
                        let _ = s.gate_record_run(&key, run);
                    }
                }
                let mut v = serde_json::to_value(&report).map_err(|e| e.to_string())?;
                let mut ended = false;
                if report.merged() {
                    let done = worktree::finish(&wt);
                    v["removed"] = json!(done.removed);
                    if let Some(left) = done.left {
                        v["left"] = json!(left);
                    }
                    ended = done.removed;
                }
                if ended {
                    let _ = self.store.lock().unwrap().end_thread_worktree(tid);
                }
                let shown = if ended {
                    gone.clone()
                } else {
                    self.worktree_view(tid).unwrap_or_else(|| gone.clone())
                };
                self.emit_worktree(tid, "merge", &shown, json!({ "outcome": report.outcome }));
                Ok(v)
            }
            "discard" => {
                worktree::discard(&wt, force)?;
                let _ = self.store.lock().unwrap().end_thread_worktree(tid);
                self.emit_worktree(tid, "discard", &gone, json!({}));
                Ok(json!({ "branch": wt.branch, "discarded": true }))
            }
            other => {
                return Err(format!(
                    "worktree has no action {other:?}: use diff, commit, merge or discard"
                ))
            }
        }
        .map_err(|e| e.to_string())?;
        Ok(out)
    }
}

impl Live {
    /// Nova MCP slice 2 (`agent_spawn`): start `pilot` (a teammate id, `mate:<id>` too; `None`: the thread's own agent)
    /// on `task` in a sub-thread of `parent`, as a side thread whose turn `await` waits on. Refused in one line past the
    /// sub-thread depth cap. Returns `{handle, thread_id, pilot, name, agent}`.
    pub fn spawn_member(
        self: &Arc<Self>,
        parent: i64,
        task: &str,
        pilot: Option<&str>,
        judge: Judge,
        depth: u32,
    ) -> Result<Value, String> {
        use sequence_core::threadtools::MAX_DEPTH;
        let (agent, mate) = {
            let s = self.store.lock().unwrap();
            let at = s.thread_depth(parent).map_err(|e| e.to_string())? + 1;
            if at > MAX_DEPTH {
                return Err(format!(
                    "Sub-threads nest at most {MAX_DEPTH} deep; this one would be depth {at}."
                ));
            }
            match pilot {
                Some(c) => {
                    let id = sequence_core::groupchat::member_teammate(c)
                        .unwrap_or(c)
                        .to_lowercase();
                    let t = s
                        .teammate(&id)
                        .ok()
                        .flatten()
                        .ok_or_else(|| format!("No Pilot is called {c}."))?;
                    (t.agent.clone(), Some(t))
                }
                None => {
                    let t = s
                        .thread(parent)
                        .map_err(|e| e.to_string())?
                        .ok_or_else(|| format!("Thread {parent} does not exist."))?;
                    (t.agent, None)
                }
            }
        };
        let run = match &mate {
            Some(t) => sequence_core::providers::delegate_args(
                &t.agent,
                t.model.as_deref(),
                t.effort.as_deref(),
            )?,
            None => Default::default(),
        };
        let name = mate.as_ref().map(|t| t.name.clone()).unwrap_or_else(|| {
            sequence_core::providers::registry()
                .provider(&agent)
                .map_or(agent.clone(), |p| p.name.clone())
        });
        let member = mate
            .as_ref()
            .map(|t| sequence_core::groupchat::mate_member_id(&t.id))
            .unwrap_or_else(|| agent.clone());
        let (tid, handle) = self.spawn_side_in(
            SideSpawn {
                parent,
                agent: agent.clone(),
                run,
                prompt: task.to_string(),
                title: None,
                depth,
                judge,
                teammate: mate,
                capped: true,
            },
            false,
        )?;
        Ok(
            json!({"handle": handle, "thread_id": tid, "pilot": member, "captain": member, "name": name, "agent": agent}),
        )
    }
}

/// The app's harness for `seqd mcp`: approvals, side threads (delegate/await, and the lead's threads, thread_read and
/// thread_message over its earlier ones), shared memory and its writers' worktrees.
pub struct AppHarness(pub Arc<Live>);

/// The store key of where a chat's turns read outside content from (`detach_run`).
fn read_outside_key(thread_id: i64) -> String {
    format!("thread.read_outside.{thread_id}")
}

fn mapped_run_thread(
    runs: &Mutex<HashMap<String, i64>>,
    run_id: &str,
) -> Result<i64, HarnessError> {
    runs.lock()
        .unwrap()
        .get(run_id)
        .copied()
        .ok_or_else(|| HarnessError::Failed(format!("unknown run {run_id}")))
}

/// The longest result of an outside action that is kept for a later turn (`sequence_core::steps`); a longer one is
/// kept as begun, so a repeat asks the person.
const STEP_RESULT_MAX: usize = 256 * 1024;

impl AppHarness {
    /// The step a connector call is (`sequence_core::steps`): its thread and key. `None` for a read, which may be
    /// done again freely, and for a run this app does not know.
    fn step(
        &self,
        caller: &Caller,
        c: &sequence_core::connectors::Connector,
        tool: &str,
        arguments: &Value,
    ) -> Option<(i64, String)> {
        use sequence_core::connectors as cx;
        let thread = mapped_run_thread(&self.0.runs, &caller.run_id).ok()?;
        let outside = cx::scope_of(c, tool, cx::hint(c, tool)) != cx::Scope::Read;
        let key = [c.id.as_str(), tool, &arguments.to_string()];
        outside.then(|| (thread, sequence_core::steps::key(&key)))
    }

    /// The thread of the lead that is calling: its side threads are the ones in the store with it as their parent, so
    /// they are reachable after a restart too (the lead's run id is new, its thread is not).
    fn lead_of(&self, caller: &Caller) -> Result<i64, HarnessError> {
        mapped_run_thread(&self.0.runs, &caller.run_id)
    }

    /// `await` for a task this process did not start: the app closed and started again since (Dec 2: a Pilot told
    /// "unknown task" started the same work over). The thread its id names answers from the store, when it is one of
    /// the caller's side threads: the report its lead got when it ended, or why it ended without one.
    fn stored_task(&self, caller: &Caller, task_id: &str) -> Result<TaskResult, HarnessError> {
        let unknown = || HarnessError::UnknownTask(task_id.into());
        let child = sequence_core::team::task_thread(task_id).ok_or_else(unknown)?;
        let lead = self.lead_of(&self.at(caller))?;
        let s = self.0.store.lock().unwrap();
        let t = sequence_core::team::owned(&s, lead, child).map_err(|_| unknown())?;
        // As a turn of this process reports it: a stop is done, a failure failed, anything else still working.
        let status = match sequence_core::sessions::state(&s, child).as_deref() {
            Some("done" | "stopped") => TaskStatus::Done,
            Some("failed") => TaskStatus::Failed,
            _ => TaskStatus::Running,
        };
        let mut result = TaskResult {
            thread_id: Some(child),
            agent: Some(t.agent),
            model: sequence_core::team::model_of(&s, child),
            ..TaskResult::new(task_id, status, "")
        };
        if status == TaskStatus::Running {
            return Ok(result);
        }
        match sequence_core::runs::stored_report(&s, lead, child) {
            Some(r) => {
                result.result = r.text;
                result.agent = Some(r.agent);
                result.model = r.model.or(result.model);
                result.artifacts = r
                    .artifacts
                    .into_iter()
                    .map(|a| a.title)
                    .chain(
                        r.pages
                            .iter()
                            .filter_map(|p| p["title"].as_str().map(String::from)),
                    )
                    .collect();
                result.level = r.receipt.as_ref().map(|r| r.level_words());
                result.meta = r.receipt.as_ref().and_then(|r| r.meta());
            }
            // Its turn ended with no report: the app closed under it, or a linked computer's result never came.
            None => {
                let why = sequence_core::runs::last_error(&s, child);
                let said = s
                    .last_answer(child)
                    .ok()
                    .flatten()
                    .map(|w| format!("It last said: {w}"));
                // A thread of this computer goes on where it stopped; a linked computer's cannot be messaged.
                let local = s
                    .remote_task(&format!("remote-{child}"))
                    .ok()
                    .flatten()
                    .is_none();
                let next = (status == TaskStatus::Failed && local).then(|| {
                    format!("Send it thread_message (thread {child}) to go on rather than starting the work again.")
                });
                result.result = [why, said, next]
                    .into_iter()
                    .flatten()
                    .collect::<Vec<_>>()
                    .join(" ");
            }
        }
        Ok(result)
    }

    /// A run someone else's prompt started (a friend's or guest's in a shared channel, a paired computer's: the seat
    /// its turn was given, [`ApprovalHub::is_peer`]) waits for the owner's yes before it writes to the channel's coding
    /// threads; `ask` names the action and the thread (`approval::THREAD_TOOL`). The owner's own run goes on at once.
    async fn owner_allows(
        &self,
        caller: &Caller,
        ask: impl FnOnce() -> Result<Value, HarnessError>,
    ) -> Result<(), HarnessError> {
        if !self.0.hub.is_peer(&caller.run_id) {
            return Ok(());
        }
        let tool = sequence_core::approval::THREAD_TOOL;
        match self.0.hub.request_why(&caller.run_id, tool, ask()?).await {
            (d, _) if d.allowed() => Ok(()),
            (_, why) => Err(HarnessError::Failed(
                why.unwrap_or_else(|| "the owner did not allow it".into()),
            )),
        }
    }

    /// The card's words for `action` on `lead`'s side thread `thread_id`, or why it is not the lead's.
    fn side_ask(&self, lead: i64, thread_id: i64, action: &str) -> Result<Value, HarnessError> {
        let t = sequence_core::team::owned(&self.0.store.lock().unwrap(), lead, thread_id)
            .map_err(HarnessError::NoTeam)?;
        Ok(json!({ "action": action, "thread_id": thread_id, "title": t.title }))
    }

    /// The caller's run works in `thread_id`: its own thread, or the channel its member thread sits in (Nova MCP: a
    /// group member's run acts in its channel).
    fn works_in(&self, caller: &Caller, thread_id: i64) -> Result<(), HarnessError> {
        let own = self.lead_of(caller)?;
        let parent = self
            .0
            .store
            .lock()
            .unwrap()
            .thread(own)
            .ok()
            .flatten()
            .and_then(|t| t.parent_id);
        if own == thread_id || parent == Some(thread_id) {
            Ok(())
        } else {
            Err(HarnessError::Failed(format!(
                "this run does not work in thread {thread_id}"
            )))
        }
    }

    /// The caller as the turn it is serving: a warm chat session's `seqd mcp` reports the identity it was started with
    /// ([`Live::current_run`]); every tool acts for the turn running on that session now.
    /// The store thread of the calling run, when it is an agent's turn in a shared chat (`Machine::chat_agent_of`).
    /// Only a peer seat is one, so no other run waits for the peer machine here.
    fn team_thread(
        &self,
        caller: &Caller,
    ) -> Result<(&crate::peers::commands::Peers, i64), HarnessError> {
        let no = || HarnessError::Failed(seq_mcp::TEAM_REFUSED.into());
        let thread = mapped_run_thread(&self.0.runs, &caller.run_id)?;
        let peers = self
            .0
            .peers
            .get()
            .filter(|_| self.0.hub.is_peer(&caller.run_id))
            .ok_or_else(no)?;
        let known = peers.with_quiet(|m| Ok(m.chat_agent_of(thread).is_some()));
        known
            .is_ok_and(|k| k)
            .then_some((peers, thread))
            .ok_or_else(no)
    }

    fn at(&self, caller: &Caller) -> Caller {
        Caller {
            run_id: self.0.current_run(&caller.run_id),
            depth: caller.depth,
        }
    }

    /// `memory_read` restricted to one scope when `scope` is set: the filter is in the store's query, so the answer
    /// is bm25-ranked within the scope and the limit applies after filtering (fetching the unscoped top-N and
    /// filtering lost a scope's matches ranked past that cutoff).
    async fn memory_read_in(
        &self,
        caller: &Caller,
        query: &str,
        scope: Option<&str>,
        limit: u32,
    ) -> Result<Vec<MemoryEntry>, HarnessError> {
        let caller = &self.at(caller);
        memory_gate(&self.0.hub, &self.0.store, &self.0.runs, &caller.run_id)?;
        let thread = self.0.runs.lock().unwrap().get(&caller.run_id).copied();
        // The reader sees what its seat's turns are given (`mem_recall`): its person layer, its own
        // project's and chat's layers, its grants — never another project's or chat's.
        let layers = sequence_core::memlayers::scope_layers(scope);
        if layers.is_empty() {
            return Ok(vec![]);
        }
        let repeat = crate::mem_repeats::key(&caller.run_id, scope, query, limit);
        let kept = lock_reads().get(&repeat, std::time::Instant::now());
        let v = if let Some(kept) = kept {
            Ok(kept)
        } else {
            let s = self.0.store.lock().unwrap();
            let (who, place) = s.mem_brain_seat(thread.unwrap_or(-1));
            let pilot = s.mem_pilot_of_thread(thread.unwrap_or(-1));
            s.mem_search_as(
                &sequence_core::memlayers::Asker::of(&who, pilot.as_deref()),
                thread,
                &who,
                &place,
                query,
                |e| layers.contains(&e.layer),
                limit as usize,
            )
            .map(|r| {
                r.into_iter()
                    .map(|(e, unverified)| {
                        let scope = match e.layer {
                            sequence_core::memlayers::Layer::Person => "personal",
                            sequence_core::memlayers::Layer::Workspace => "workspace",
                            sequence_core::memlayers::Layer::Bot => "bot",
                            _ => "agent",
                        }
                        .to_string();
                        let project = (e.layer == sequence_core::memlayers::Layer::Project)
                            .then(|| e.key.clone())
                            .and_then(|k| {
                                sequence_core::matememory::scope_folder(&k).map(str::to_string)
                            });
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
                    .collect::<Vec<_>>()
            })
            .map_err(HarnessError::Failed)
        };
        if let Ok(found) = &v {
            lock_reads().put(repeat, std::time::Instant::now(), found.clone());
        }
        let hub = &self.0.hub;
        let detail = match scope {
            Some(sc) => format!("search {query:?} (scope {sc}: this chat, its project, global)"),
            None => format!("search {query:?} (this chat, its project, global)"),
        };
        audit_read(
            hub,
            &caller.run_id,
            "Read memory",
            detail,
            v.is_ok(),
            !hub.has_policy(&caller.run_id)
                || hub.is_unattended(&caller.run_id)
                || hub.is_peer(&caller.run_id),
        )
        .await;
        v
    }
}

/// Memory searches answered in this process, for a run's repeat of one (`mem_repeats`).
static READS: std::sync::LazyLock<Mutex<crate::mem_repeats::Repeats<Vec<MemoryEntry>>>> =
    std::sync::LazyLock::new(Default::default);

fn lock_reads() -> std::sync::MutexGuard<'static, crate::mem_repeats::Repeats<Vec<MemoryEntry>>> {
    READS.lock().unwrap_or_else(|p| p.into_inner())
}

/// Which of `browser` and `computer` a run lists, and whether it may ask for the rest (`request_tools`): a tool is listed
/// once Settings switched it on (`switches`) or the person allowed it for this run (`run`), and only where this computer
/// has it (`has_browser`, `has_screen`). A run may ask while something it has is still off. Returns
/// `(browser, computer, may ask)`.
fn tool_caps(
    switches: seq_mcp::ToolSwitches,
    run: (bool, bool),
    has_browser: bool,
    has_screen: bool,
) -> (bool, bool, bool) {
    let browser = (switches.browser || run.0) && has_browser;
    let computer = (switches.computer || run.1) && has_screen;
    (
        browser,
        computer,
        (has_browser && !browser) || (has_screen && !computer),
    )
}

/// The `app_kv` key of thread `tid`'s New worktree base branch (`Api::thread_set_worktree_base`).
pub(crate) fn worktree_base_key(tid: i64) -> String {
    format!("worktree_base.{tid}")
}

/// What a run in workspace `ws` is listed, before what this computer has: the browser by its one switch
/// ([`crate::browser::enabled`], on by default), computer use by `tools.json`, and a `tools_enabled` setting for either
/// over both.
pub(crate) fn listed_switches(
    store: &sequence_core::Store,
    data: &Path,
    ws: Option<&str>,
) -> seq_mcp::ToolSwitches {
    let mut s = seq_mcp::ToolSwitches::load(&data.join(seq_mcp::TOOL_SWITCHES_FILE));
    s.browser = crate::browser::enabled(store, data, ws);
    if let Some(c) = store
        .app_settings_tools_enabled(ws)
        .get("computer")
        .and_then(Value::as_bool)
    {
        s.computer = c;
    }
    s
}

/// `request_tools` for `run_id`: refused at once when this computer lacks the tool (`here`). Otherwise the person is asked
/// ([`ApprovalHub::request_tools`]) and a yes turns it on for that run only; nothing is remembered. The browser is listed
/// on every run, so only one the person switched off is ever asked for.
async fn request_tool_in(
    hub: &ApprovalHub,
    run_id: &str,
    tool: &str,
    here: bool,
) -> Result<(), HarnessError> {
    if !here {
        return Err(HarnessError::Failed(format!(
            "{tool} is not available on this computer"
        )));
    }
    let d = hub.request_tools(run_id, tool).await;
    if !d.allowed() {
        return Err(HarnessError::Failed(format!(
            "The person did not allow {tool}"
        )));
    }
    Ok(())
}

#[async_trait]
impl Harness for AppHarness {
    /// What a run here can use, so its `seqd mcp` lists only those tools (polish 1.3). The browser by its one switch
    /// (on by default) and the person's screen once switched on ([`listed_switches`], read here at every listing so a
    /// change needs no restart), and then only where the app has them (a browser installed; computer use set up here).
    /// A teammate's own memory on a teammate's run (a direct turn is bound by its run id, a teammate's side thread by its
    /// marker), and `worktree` for a lead in a git project (polish 3.1).
    async fn caps(&self, caller: &Caller) -> seq_mcp::Caps {
        let caller = &self.at(caller);
        // The browser's one switch and computer use's, the run's workspace over Main, so a change through Settings, the
        // chat's setting card or `settings_change` reaches the next tools/list at once.
        let switches = match self.0.store.lock() {
            Ok(s) => {
                let ws = mapped_run_thread(&self.0.runs, &caller.run_id)
                    .ok()
                    .and_then(|t| s.thread_workspace(t).ok().flatten());
                listed_switches(&s, &self.0.data, ws.as_deref())
            }
            Err(_) => seq_mcp::ToolSwitches::default(),
        };
        let teammate = mapped_run_thread(&self.0.runs, &caller.run_id)
            .ok()
            .is_some_and(|t| {
                let s = self.0.store.lock().unwrap();
                crate::teammates::mate_of_run(&s, &caller.run_id, t).is_some()
            })
            && !self.0.hub.is_peer(&caller.run_id);
        // A lead (it can delegate) whose working folder is a git repository merges its writers' worktrees.
        let worktree = caller.depth < seq_mcp::DEFAULT_MAX_DEPTH && {
            let live = self.0.clone();
            let lead = mapped_run_thread(&self.0.runs, &caller.run_id).ok();
            crate::rt::spawn_blocking(move || {
                lead.and_then(|t| live.lead_folder(t))
                    .is_some_and(|dir| sequence_core::worktree::is_repo(&dir))
            })
            .await
            .unwrap_or(false)
        };
        // A tool the person has not switched on can still be asked for, and a yes turns it on
        // for this run (`request_tools`), so the list stays lean until an agent needs one.
        let (browser, computer, ask_tools) = tool_caps(
            switches,
            (
                self.0.hub.run_tool_on(&caller.run_id, "browser"),
                self.0.hub.run_tool_on(&caller.run_id, "computer"),
            ),
            crate::browser::chrome::ChromeDriver::available(),
            self.0.computer.get().is_some(),
        );
        // A teammate's direct message reads the workspace and nothing else (UI wave 2 slice 10).
        let dm = mapped_run_thread(&self.0.runs, &caller.run_id)
            .ok()
            .is_some_and(|t| crate::dm::teammate_of(&self.0.store.lock().unwrap(), t).is_some());
        // The person's own chats, read-only, for the person's own seat and a bot's run (scoped); never a routine's, a brief's,
        // a peer's or a teammate's direct message's (`chat_access`).
        let chats = mapped_run_thread(&self.0.runs, &caller.run_id).is_ok()
            && reads_chats(&self.0.hub, &caller.run_id, dm);
        // Ticket 85: the person's imported history, for the person's own seat only, once it has been imported here.
        // The team corpus is gated the same way: the seat reads it as the person would (every tag).
        let own = own_seat(&self.0.hub, &caller.run_id, dm);
        let brain = chats && own && sequence_core::brain::db_path(&self.0.data).is_file();
        let corpus = chats && own && sequence_core::corpus::db_path(&self.0.data).is_file();
        // An agent's turn in a chat it shares with other people.
        let team = self.team_thread(caller).is_ok();
        seq_mcp::Caps {
            ask_tools,
            browser,
            computer,
            teammate,
            worktree,
            dm,
            chats,
            team,
            brain,
            corpus,
        }
    }

    /// `seqd mcp thread` wrote rows into a thread the caller works in: the open thread draws them now.
    async fn thread_changed(
        &self,
        caller: &Caller,
        thread_id: i64,
        after: i64,
        upto: i64,
    ) -> Result<(), HarnessError> {
        let caller = &self.at(caller);
        self.works_in(caller, thread_id)?;
        self.0.thread_tools_changed(thread_id, after, upto);
        Ok(())
    }

    /// An agent's `settings_change` wrote the person's settings from its own process: the Settings pages reread, and
    /// computer use's switch in `tools_enabled` syncs into `tools.json` (the browser's switch is that setting itself).
    async fn settings_changed(
        &self,
        caller: &Caller,
        workspace: Option<&str>,
    ) -> Result<(), HarnessError> {
        self.lead_of(&self.at(caller))?;
        if workspace.is_none() {
            let computer = self.0.store.lock().ok().and_then(|s| {
                s.app_settings_tools_enabled(None)
                    .get("computer")
                    .and_then(Value::as_bool)
            });
            if computer.is_some() {
                let _ = self.0.set_tool_switches(None, computer);
            }
        }
        self.0.settings_changed_elsewhere(workspace);
        Ok(())
    }

    async fn agent_spawn(
        &self,
        caller: &Caller,
        thread_id: i64,
        task: &str,
        pilot: Option<&str>,
    ) -> Result<Value, HarnessError> {
        let caller = &self.at(caller);
        self.works_in(caller, thread_id)?;
        if !self.0.hub.has_policy(&caller.run_id) {
            return Err(HarnessError::Failed(NO_POLICY_REFUSED.into()));
        }
        self.0
            .spawn_member(
                thread_id,
                task,
                pilot,
                Judge::Inherit(caller.run_id.clone()),
                caller.depth + 1,
            )
            .map_err(HarnessError::Failed)
    }

    async fn request_tool(&self, caller: &Caller, tool: &str) -> Result<(), HarnessError> {
        let caller = &self.at(caller);
        let here = match tool {
            "browser" => crate::browser::chrome::ChromeDriver::available(),
            "computer" => self.0.computer.get().is_some(),
            _ => false,
        };
        request_tool_in(&self.0.hub, &caller.run_id, tool, here).await
    }

    fn run_secret(&self, run_id: &str) -> Option<String> {
        let active = self.0.fences.lock().unwrap().get(run_id).cloned()?;
        if !active.state.lock().unwrap().0 {
            return None;
        }
        self.0.secrets.lock().unwrap().get(run_id).cloned()
    }

    fn begin_run_call(&self, run_id: &str, token: &str) -> Result<RunCall, HarnessError> {
        self.0.run_call(run_id, token)
    }
    async fn approve(&self, caller: &Caller, tool: &str, input: &Value) -> Decision {
        self.approve_why(caller, tool, input).await.0
    }
    /// [`approve`](Self::approve), also saying what the agent is told a denied call was (W3).
    async fn approve_why(
        &self,
        caller: &Caller,
        tool: &str,
        input: &Value,
    ) -> (Decision, Option<String>) {
        let caller = &self.at(caller);
        // The harness's own computer tool asks inside the call, about the window it found (`computer`): asking here too
        // would put the question twice, about the app the agent claimed. Any other server's `computer` asks here.
        if asks_inside(tool) {
            return (Decision::Allow, None);
        }
        // #1051 slices 5 and 5b: a connector call (the stdio wrapper over the socket, the HTTP bridge here) is judged by
        // its stored row's scope for the tool and "Never ask for sends", never by what the asker sent.
        let mut step = None;
        let input = match tool == sequence_core::connectors::APPROVAL_TOOL {
            true => {
                use sequence_core::connectors as cx;
                let id = input["connector"].as_str().unwrap_or_default();
                let t = input["tool"].as_str().unwrap_or_default();
                let row = self.0.store.lock().unwrap().connector(id).ok().flatten();
                // A Gmail import's own run is judged by the three read tools it calls, not the stored grant.
                let row = row.map(|c| crate::gmail_import::as_import_run(&caller.run_id, c));
                // The stdio wrapper checks the grant it was launched with, so a scope turned off
                // mid-run is refused here from the stored row's grant, with the card the wrapper would post. No row
                // (deleted mid-run, or unreadable) is no grant: refused.
                match row {
                    Some(c) if cx::allowed(&c, t, cx::hint(&c, t)) => {
                        let mut v = cx::stamp_scope(input, Some(&c));
                        // Slice 7: a call a cut turn began, with no end stored, is held for the person.
                        step = self.step(caller, &c, t, &input["arguments"]);
                        if let Some((thread, key)) = &step {
                            let s = self.0.store.lock().unwrap();
                            if !matches!(s.step_left(*thread, key, &caller.run_id), Ok(None)) {
                                v["repeat"] = Value::Bool(true);
                            }
                        }
                        v
                    }
                    Some(c) => {
                        crate::connectors::post_denied(&self.0.hub, &caller.run_id, &c, t).await;
                        let told =
                            sequence_core::refusal::Refusal::connector_tool(&c.name, t).message();
                        return (Decision::Deny, Some(told));
                    }
                    None => {
                        let told = sequence_core::refusal::Refusal::connector_tool(id, t).message();
                        return (Decision::Deny, Some(told));
                    }
                }
            }
            false => input.clone(),
        };
        let (d, why) = (self.0.hub)
            .harness_request_why(&caller.run_id, tool, input)
            .await;
        if let (true, Some((thread, key))) = (d.allowed(), step) {
            let s = self.0.store.lock().unwrap();
            if s.step_begin(thread, &key, &caller.run_id).is_err() {
                let told = "This step could not be written down before it ran, so it did not run. Try it again.";
                return (Decision::Deny, Some(told.into()));
            }
        }
        (d, why)
    }

    async fn connector_approve(
        &self,
        caller: &Caller,
        _connector: &str,
        input: &Value,
    ) -> (Decision, Option<String>) {
        self.approve_why(caller, sequence_core::connectors::APPROVAL_TOOL, input)
            .await
    }

    async fn connector_run_authorize(
        &self,
        caller: &Caller,
        connector: &str,
        args: &[String],
    ) -> Result<bool, HarnessError> {
        let registered = self
            .0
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

    async fn connector_http(
        &self,
        caller: &Caller,
        connector: &str,
        session: &str,
        message: Value,
    ) -> Result<Vec<Value>, HarnessError> {
        let caller = &self.at(caller);
        let c = self
            .0
            .store
            .lock()
            .unwrap()
            .connector(connector)
            .map_err(|e| HarnessError::Failed(e.to_string()))?
            .ok_or_else(|| HarnessError::Failed(format!("no connector {connector}")))?;
        // A wrapper without a run (or a run this app does not know) gets every tool call refused, as for stdio.
        let known = !caller.run_id.is_empty();
        let (store, c2) = (self.0.store.clone(), c.clone());
        let headers = || crate::connectors::bridge_headers(&self.0.store, &c);
        let renew = |ch| crate::connectors::renew(store, c2, ch);
        let approve = |input| async move {
            known
                && self
                    .approve(caller, sequence_core::connectors::APPROVAL_TOOL, &input)
                    .await
                    .allowed()
        };
        // #1051 slice 2b: a call out of the grant is one Denied card on the run.
        let (hub, row) = (&self.0.hub, &c);
        let deny = |tool: String| async move {
            if known {
                crate::connectors::post_denied(hub, &caller.run_id, row, &tool).await;
            }
        };
        let id = message.get("id").cloned().unwrap_or(Value::Null);
        // Slice 7: a call an earlier, cut turn finished is answered from its stored result, never sent again.
        let step = match sequence_core::connectors::client_msg(&message) {
            sequence_core::connectors::ClientMsg::Call {
                tool, arguments, ..
            } if sequence_core::connectors::refusal(&c, &id, &tool).is_none() => {
                self.step(caller, &c, &tool, &arguments)
            }
            _ => None,
        };
        if let Some((thread, key)) = &step {
            let (s, run) = (self.0.store.lock().unwrap(), &caller.run_id);
            let left = s.step_left(*thread, key, run).ok().flatten().flatten();
            let kept = left.as_deref().map(crate::json_from_str::<Vec<Value>>);
            if let (Some(left), Some(Ok(mut kept))) = (left.as_deref(), kept) {
                let _ = s.step_begin(*thread, key, run);
                let _ = s.step_done(*thread, key, run, left);
                let ids = kept.iter_mut().filter_map(|m| m.get_mut("id"));
                ids.for_each(|i| *i = id.clone());
                return Ok(kept);
            }
        }
        let stored = |got: &Vec<Value>| {
            let (Some((thread, key)), Ok(got)) = (&step, crate::json_to_string(got)) else {
                return;
            };
            if got.len() <= STEP_RESULT_MAX {
                let s = self.0.store.lock().unwrap();
                let _ = s.step_done(*thread, key, &caller.run_id, &got);
            }
        };
        // This computer's record of the call, written as it is sent: what the run's receipt counts.
        let lost = std::sync::Mutex::new(None::<String>);
        let sent = |tool: &str| {
            if let Ok(thread) = mapped_run_thread(&self.0.runs, &caller.run_id) {
                if crate::connectors::keep_dispatch(&self.0.store, thread, &c, tool).is_err() {
                    *lost.lock().expect("only this call holds it") = Some(tool.to_string());
                }
            }
        };
        let call = crate::connectors::http_call_sent(
            &c, session, message, approve, deny, headers, renew, sent,
        );
        let got = call.await.inspect(stored);
        let not_kept = lost.lock().expect("only this call holds it").take();
        if let (true, Some(tool)) = (known, not_kept) {
            crate::connectors::post_not_kept(&self.0.hub, &caller.run_id, &c, &tool).await;
        }
        match got {
            Err(_) if known && crate::connectors::kept_401(&c).is_some() => {
                // The server wants a sign-in: one Connect card on the run, and the call gets a refusal the agent can
                // answer ("try again once it is connected") instead of an exception that ends its turn.
                crate::connectors::post_sign_in(&self.0.hub, &caller.run_id, &c).await;
                crate::json_from_str::<Value>(&sequence_core::connectors::sign_in_refusal(&c, &id))
                    .map(|v| vec![v])
                    .map_err(|e| HarnessError::Failed(e.to_string()))
            }
            got => got.map_err(HarnessError::Failed),
        }
    }

    /// #1051 slice 2b: the stdio wrapper refused a call out of the grant; the card is built from this app's own row.
    async fn connector_denied(
        &self,
        caller: &Caller,
        connector: &str,
        tool: &str,
    ) -> Result<(), HarnessError> {
        let caller = &self.at(caller);
        let c = self
            .0
            .store
            .lock()
            .unwrap()
            .connector(connector)
            .map_err(|e| HarnessError::Failed(e.to_string()))?
            .ok_or_else(|| HarnessError::Failed(format!("no connector {connector}")))?;
        crate::connectors::post_denied(&self.0.hub, &caller.run_id, &c, tool).await;
        Ok(())
    }

    /// #1205: the stdio wrapper's grant, from this app's stored row (never its command line). No row is an error, and
    /// the wrapper then has no scopes.
    async fn connector_grant(
        &self,
        caller: &Caller,
        connector: &str,
    ) -> Result<seq_mcp::ConnectorGrant, HarnessError> {
        let c = self
            .0
            .store
            .lock()
            .unwrap()
            .connector(connector)
            .map_err(|e| HarnessError::Failed(e.to_string()))?
            .ok_or_else(|| HarnessError::Failed(format!("no connector {connector}")))?;
        // A Gmail import's own run may call its three read tools and nothing else, whatever the stored grant.
        let c = crate::gmail_import::as_import_run(&caller.run_id, c);
        Ok(seq_mcp::ConnectorGrant {
            grants: c.grants,
            read_hints: c.read_hints,
            tool_scopes: c.tool_scopes,
        })
    }

    async fn computer(&self, caller: &Caller, args: &Value) -> Result<ComputerOut, HarnessError> {
        let caller = &self.at(caller);
        let c = self.0.computer.get().cloned().ok_or_else(|| {
            HarnessError::Failed("Computer use is not available on this platform yet".into())
        })?;
        run_computer(&c, &self.0.hub, &caller.run_id, args, |paused| {
            let mut v = crate::computer::state_json(Some(&c));
            v["run"] = json!(caller.run_id);
            v["paused"] = json!(paused);
            let _ = self.0.events.send("computer://state", v);
        })
        .await
    }

    async fn delegate(&self, caller: &Caller, task: &DelegateArgs) -> Result<String, HarnessError> {
        if task.profile.is_some() {
            return Err(HarnessError::Failed(
                "delegate profile is unsupported".into(),
            ));
        }
        let caller = &self.at(caller);
        if !self.0.hub.has_policy(&caller.run_id) {
            return Err(HarnessError::Failed(NO_POLICY_REFUSED.into()));
        }
        if caller.depth >= seq_mcp::DEFAULT_MAX_DEPTH {
            return Err(HarnessError::DepthCap(seq_mcp::DEFAULT_MAX_DEPTH));
        }
        let live = self.0.clone();
        let parent = self.lead_of(caller)?;
        if let Some(cap) = {
            let s = live.store.lock().unwrap();
            sequence_core::team::extra_child_cap(&s, parent, live.slots.limit())
                .map_err(|e| HarnessError::Failed(e.to_string()))?
        } {
            return Err(HarnessError::ChildCap(cap));
        }
        self.owner_allows(caller, || {
            let title = task
                .title
                .as_deref()
                .map(str::trim)
                .filter(|t| !t.is_empty());
            let title = title.map_or_else(|| delegation_title(&task.prompt), str::to_string);
            let prompt = Some(task.prompt.trim()).filter(|p| *p != title);
            Ok(json!({ "action": "delegate", "title": title, "prompt": prompt }))
        })
        .await?;
        let now = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_or(0, |d| d.as_millis() as i64);
        live.turn_spawns
            .admit(&caller.run_id, now)
            .map_err(HarnessError::Failed)?;
        // An AI teammate (wave 28): its own agent, model and role, its name and role at the top of its prompt.
        let mate = match task
            .teammate
            .as_deref()
            .map(str::trim)
            .filter(|t| !t.is_empty())
        {
            Some(id) => Some(
                live.store
                    .lock()
                    .unwrap()
                    .teammate(&id.to_lowercase())
                    .ok()
                    .flatten()
                    .ok_or_else(|| {
                        HarnessError::Failed(format!("no AI teammate is called {id}"))
                    })?,
            ),
            None => None,
        };
        // Where a Pilot runs is one fact (541, 650): allowed by its sandbox first, then placed on a linked computer
        // (itself one, or a sandbox naming one) it runs there through that computer's Pilot, judged as the lead's
        // run is here; a place that resolves to nothing refuses, never running here instead.
        let placed = match &mate {
            Some(t) => {
                let s = live.store.lock().unwrap();
                let no = |e: sequence_core::chatapi::ApiError| HarnessError::Failed(e.message);
                s.sandbox_allows(&t.id).map_err(no)?;
                let p = s.pilot_place(t).map_err(no)?;
                p.strip_prefix("device:")
                    .map(|k| {
                        crate::peers::devices::device_pilot(&s, k).ok_or_else(|| {
                            HarnessError::Failed("That computer is unlinked.".into())
                        })
                    })
                    .transpose()?
            }
            None => None,
        };
        if let Some(t) = placed.as_ref() {
            let mode = if live.hub.is_unattended(&caller.run_id) {
                sequence_core::approval::Mode::Ask
            } else {
                live.hub.run_mode(&caller.run_id)
            };
            let mode = setup_mode(mode, t.approval);
            return crate::peers::commands::ask_device(&live, parent, t, &task.prompt, mode)
                .map(|(_, task_id)| task_id)
                .map_err(HarnessError::Failed);
        }
        let asked_agent = !task.agent.trim().is_empty();
        // No agent named (a Pilot on Codex got Claude Code): the caller's own agent, model and effort as
        // its turn was opened; a model named alone picks its own CLI.
        let own;
        let task = match live.starts.lock().unwrap().get(&caller.run_id) {
            Some(s) if mate.is_none() && task.agent.trim().is_empty() => {
                let named = task.model.as_deref().is_some_and(|m| !m.trim().is_empty());
                let (model, effort) = match named {
                    true => (task.model.clone(), task.effort.clone()),
                    false => (
                        s.model.clone(),
                        task.effort.clone().or_else(|| s.effort.clone()),
                    ),
                };
                own = DelegateArgs {
                    agent: sequence_core::providers::agent_for(&s.agent, model.as_deref()),
                    model,
                    effort,
                    ..task.clone()
                };
                &own
            }
            _ => task,
        };
        // Coding goes to coding threads: a handoff from a run that is not one works in the folder it names, the lead's,
        // or the newest coding thread's, else the person picks; and on the model it names, the person's default for
        // that agent, else the person picks. Each pick is one question card, asked once.
        let routed = live.hub.run_codes_elsewhere(&caller.run_id);
        // A Pilot answering in a room keeps its work in its own chat: the coding thread goes under it there, and the
        // person is asked in the room, where they are.
        let (parent, ask_in, by) = {
            let s = live.store.lock().unwrap();
            let bound = crate::teammates::run_mate(&caller.run_id).map(|m| m.teammate);
            let room = s
                .thread(parent)
                .ok()
                .flatten()
                .is_some_and(|t| sequence_core::groupchat::is_room(&t.kind));
            let own = bound
                .as_deref()
                .filter(|_| routed && room)
                .and_then(|m| crate::dm::dm_thread(&s, m));
            let by = bound
                .or_else(|| crate::teammates::of_thread(&s, parent).map(|t| t.id))
                .map(|m| sequence_core::groupchat::mate_member_id(&m));
            (own.unwrap_or(parent), parent, by)
        };
        // `Some(None)`: nothing to pick, so no folder (it runs where it would have).
        let folder = match routed || task.folder.is_some() {
            true => {
                pick(|| {
                    let s = live.store.lock().unwrap();
                    Ok(
                        match sequence_core::team::handoff_folder(
                            &s,
                            ask_in,
                            task.folder.as_deref(),
                            &live.home,
                            by.as_deref(),
                        )? {
                            sequence_core::team::Folder::At(p) => Some(Some(p)),
                            sequence_core::team::Folder::Here => Some(None),
                            sequence_core::team::Folder::Asked(_) => None,
                        },
                    )
                })
                .await?
            }
            false => None,
        };
        // A handoff to the caller's own provider runs as the caller's would; only another provider with no default the
        // person picked asks which model.
        let own_provider = live
            .starts
            .lock()
            .unwrap()
            .get(&caller.run_id)
            .is_some_and(|s| s.agent == task.agent.trim());
        let picked;
        let task = match routed
            && mate.is_none()
            && asked_agent
            && !own_provider
            && task.model.as_deref().is_none_or(|m| m.trim().is_empty())
        {
            true => {
                let agent = task.agent.trim().to_string();
                let settings = sequence_core::router::load(&live.data.join("agent-settings.json"));
                let app = {
                    let s = live.store.lock().unwrap();
                    s.app_settings(None).map(|a| a.values).unwrap_or_default()
                };
                let m = match sequence_core::groupchat::pick_model(None, &app, &settings, &agent) {
                    Some(m) => m,
                    None => {
                        let names: Vec<String> = sequence_core::providers::registry()
                            .provider(&agent)
                            .map(|p| p.models.iter().map(|m| m.name.clone()).collect())
                            .unwrap_or_default();
                        let question = format!("Which model should {agent} run on?");
                        let model = pick(|| {
                            let s = live.store.lock().unwrap();
                            match sequence_core::team::ask_once(
                                &s,
                                ask_in,
                                sequence_core::team::MODEL_TOPIC,
                                &question,
                                &names,
                                by.as_deref(),
                            )? {
                                sequence_core::team::Asked::Picked(m) => Ok(Some(m)),
                                sequence_core::team::Asked::Waiting(_) => Ok(None),
                                sequence_core::team::Asked::None => {
                                    Err(format!("{agent} has no model to pick."))
                                }
                            }
                        })
                        .await?;
                        sequence_core::groupchat::MemberModel {
                            model,
                            effort: None,
                        }
                    }
                };
                picked = DelegateArgs {
                    model: Some(m.model),
                    effort: task.effort.clone().or(m.effort),
                    ..task.clone()
                };
                &picked
            }
            false => task,
        };
        let (agent, run) = match &mate {
            Some(t) => (
                t.agent.clone(),
                sequence_core::providers::delegate_args(
                    &t.agent,
                    t.model.as_deref(),
                    t.effort.as_deref(),
                )
                .map_err(HarnessError::Failed)?,
            ),
            // The model and effort the lead asked for, or the reason they cannot be honoured (before anything is made).
            // The connected check is a direct message's: its pilot cannot otherwise see what it may delegate to, so the
            // refusal names what is connected. Every other lead delegates as it always did; a provider without a
            // signed-in account row in Nova never blocked a spawn here.
            None => {
                let dm = mapped_run_thread(&live.runs, &caller.run_id)
                    .ok()
                    .is_some_and(|t| {
                        crate::dm::teammate_of(&live.store.lock().unwrap(), t).is_some()
                    });
                if dm {
                    ensure_delegate_connected(&live, &task.agent).map_err(HarnessError::Failed)?;
                }
                (
                    task.agent.clone(),
                    delegation_run_in_data(task, &live.data).map_err(HarnessError::Failed)?,
                )
            }
        };
        // Polish 3.1 (D2): a writing child works in its own worktree; a reader shares the lead's folder.
        live.spawn_side_at(
            SideSpawn {
                parent,
                agent,
                run,
                prompt: task.prompt.clone(),
                title: task.title.clone(),
                depth: caller.depth + 1,
                judge: Judge::Inherit(caller.run_id.clone()),
                teammate: mate,
                capped: true,
            },
            !task.readonly,
            folder,
        )
        .map(|(_, task_id)| task_id)
        .map_err(HarnessError::Failed)
    }

    /// Hand work to another agent of the caller's chat: stored in its inbox, delivered with its next turn. The caller is
    /// the thread its run belongs to, as for `thread_message` (the run id is self-asserted, L5; a handoff only reaches
    /// the threads of that run's own tree).
    async fn handoff(
        &self,
        caller: &Caller,
        to: i64,
        stage: &str,
        body: &str,
    ) -> Result<i64, HarnessError> {
        let caller = &self.at(caller);
        if caller.depth >= seq_mcp::DEFAULT_MAX_DEPTH {
            return Err(HarnessError::DepthCap(seq_mcp::DEFAULT_MAX_DEPTH));
        }
        let from = self.lead_of(caller)?;
        let target = self.0.store.lock().unwrap().thread(to).ok().flatten();
        if let Some(t) = target {
            let ask =
                json!({ "action": "handoff", "thread_id": to, "title": t.title, "prompt": body });
            self.owner_allows(caller, || Ok(ask)).await?;
        }
        let id = sequence_core::inbox::send_in(
            &self.0.store.lock().unwrap(),
            Some(&caller.run_id),
            from,
            to,
            stage,
            body,
            caller.depth,
        )
        .map_err(HarnessError::NoTeam)?;
        let _ = self.0.events.send(
            "thread://handoff",
            json!({ "id": id, "from": from, "to": to, "stage": stage }),
        );
        Ok(id)
    }

    async fn inbox(&self, caller: &Caller) -> Result<seq_mcp::InboxView, HarnessError> {
        let caller = &self.at(caller);
        let me = self.lead_of(caller)?;
        sequence_core::inbox::view(&self.0.store.lock().unwrap(), me).map_err(HarnessError::Failed)
    }

    async fn threads(&self, caller: &Caller) -> Result<Vec<TeamThread>, HarnessError> {
        let caller = &self.at(caller);
        let lead = self.lead_of(caller)?;
        sequence_core::team::list(&self.0.store.lock().unwrap(), lead)
            .map_err(|e| HarnessError::Failed(e.to_string()))
    }

    async fn thread_read(
        &self,
        caller: &Caller,
        thread_id: i64,
        limit: u32,
    ) -> Result<TeamTranscript, HarnessError> {
        let caller = &self.at(caller);
        let lead = self.lead_of(caller)?;
        sequence_core::team::read(
            &self.0.store.lock().unwrap(),
            lead,
            thread_id,
            limit as usize,
        )
        .map_err(HarnessError::NoTeam)
    }

    async fn thread_archive(
        &self,
        caller: &Caller,
        thread_id: i64,
        archived: bool,
    ) -> Result<TeamThread, HarnessError> {
        let caller = &self.at(caller);
        let lead = self.lead_of(caller)?;
        self.owner_allows(caller, || {
            let mut ask = self.side_ask(lead, thread_id, "archive")?;
            ask["archived"] = json!(archived);
            Ok(ask)
        })
        .await?;
        let t = sequence_core::team::set_archived(
            &self.0.store.lock().unwrap(),
            lead,
            thread_id,
            archived,
        )
        .map_err(HarnessError::NoTeam)?;
        let _ = self.0.events.send(
            "thread://archived",
            crate::archived_event(
                thread_id,
                archived,
                sequence_core::store::ArchiveSource::Tool,
            ),
        );
        Ok(t)
    }

    /// A lead asks for a new Pilot: Ask and Auto put it on a card and only a yes makes it; Skip runs it (the owner's
    /// rule). It is made from the Pilot defaults where the request leaves a field out, with the request's instructions.
    async fn bot_create(&self, caller: &Caller, a: &BotCreateArgs) -> Result<Value, HarnessError> {
        let caller = &self.at(caller);
        if !self.0.hub.has_policy(&caller.run_id) {
            return Err(HarnessError::Failed(NO_POLICY_REFUSED.into()));
        }
        let ask = json!({"name": a.name, "provider": a.provider, "model": a.model, "instructions": a.instructions});
        if !self
            .0
            .hub
            .request(&caller.run_id, "bot_create", ask)
            .await
            .allowed()
        {
            return Err(HarnessError::Failed(
                "the person did not create this Pilot".into(),
            ));
        }
        let draft = sequence_core::teammates::Draft {
            name: a.name.clone(),
            agent: a.provider.clone().unwrap_or_default(),
            model: a.model.clone(),
            ..Default::default()
        };
        let s = self.0.store.lock().unwrap();
        let t = s
            .pilot_create(&draft)
            .map_err(|e| HarnessError::Failed(e.message))?;
        let t = s
            .pilot_set(&t.id, &json!({"instructions": a.instructions}))
            .map_err(|e| HarnessError::Failed(e.message))?;
        Ok(json!({"id": t.id, "name": t.name, "agent": t.agent}))
    }

    /// The lead ends one of its own side threads while it works, as the person's Stop does: its runs, what it delegated
    /// however deep, and its warm CLI session.
    async fn thread_stop(
        &self,
        caller: &Caller,
        thread_id: i64,
    ) -> Result<TeamThread, HarnessError> {
        let caller = &self.at(caller);
        let lead = self.lead_of(caller)?;
        sequence_core::team::owned(&self.0.store.lock().unwrap(), lead, thread_id)
            .map_err(HarnessError::NoTeam)?;
        self.owner_allows(caller, || self.side_ask(lead, thread_id, "stop"))
            .await?;
        self.0.children.stop_thread(thread_id);
        self.0.close_thread_session(thread_id).await;
        let s = self.0.store.lock().unwrap();
        sequence_core::team::owned_view(&s, lead, thread_id).map_err(HarnessError::NoTeam)
    }

    /// A new turn in an earlier side thread: its history and memory are packed around the prompt as for a turn the person
    /// types in it, it runs on the model it was started on, and its reply reports to the lead again.
    async fn thread_message(
        &self,
        caller: &Caller,
        thread_id: i64,
        prompt: &str,
    ) -> Result<String, HarnessError> {
        let caller = &self.at(caller);
        if !self.0.hub.has_policy(&caller.run_id) {
            return Err(HarnessError::Failed(NO_POLICY_REFUSED.into()));
        }
        if caller.depth >= seq_mcp::DEFAULT_MAX_DEPTH {
            return Err(HarnessError::DepthCap(seq_mcp::DEFAULT_MAX_DEPTH));
        }
        let live = self.0.clone();
        let parent = self.lead_of(caller)?;
        self.owner_allows(caller, || {
            let mut ask = self.side_ask(parent, thread_id, "message")?;
            ask["prompt"] = json!(prompt);
            Ok(ask)
        })
        .await?;
        let (t, packed, resume_prompt, run, folder) = {
            let s = live.store.lock().unwrap();
            let t =
                sequence_core::team::owned(&s, parent, thread_id).map_err(HarnessError::NoTeam)?;
            if matches!(
                ThreadStatus::parse(&t.status),
                Some(ThreadStatus::Running | ThreadStatus::Queued)
            ) {
                return Err(HarnessError::NoTeam(format!(
                    "thread {thread_id} is still working. await it, then message it."
                )));
            }
            // The lead's workspace and the thread's own, as they are now, may bar its agent or be unreadable: then
            // nothing is written and no turn starts, as a new side thread would be refused.
            for th in [parent, thread_id] {
                if let Some(why) = sequence_core::workspace_rules::agent_barred(&s, th, &t.agent) {
                    return Err(HarnessError::Failed(why));
                }
            }
            // #1042: a Pilot's side thread at or over its spend limit takes no new turn; the lead's call gets why.
            if let Some(m) = crate::teammates::of_thread(&s, thread_id) {
                crate::home::pilot_cap(&s, Some(&live.data), &m.id)
                    .map_err(HarnessError::Failed)?;
            }
            let (model, effort) = sequence_core::team::asked_of(&s, thread_id);
            let run = sequence_core::providers::delegate_args(
                &t.agent,
                model.as_deref(),
                effort.as_deref(),
            )
            .map_err(HarnessError::Failed)?;
            let mem: Vec<_> = s
                .mem_recall_turn(prompt, 24_000, thread_id, t.project.as_deref())
                .map(|r| r.items())
                .unwrap_or_default();
            let hist = s.text_messages(thread_id, 4000).unwrap_or_default();
            let packed = sequence_core::context::pack(&mem, &hist, prompt, 24_000).prompt;
            let continued = sequence_core::context::pack(&mem, &[], prompt, 24_000).prompt;
            // An AI teammate's thread keeps who it is on every turn.
            let brief = crate::teammates::of_thread(&s, thread_id).map(|m| {
                crate::teammates::brief_with_memory(
                    &s,
                    &m,
                    &s.teammates().unwrap_or_default(),
                    t.project.as_deref(),
                    false,
                )
            });
            // `packed` starts a fresh vendor session, `continued` goes into a resumed one.
            let packed = turn_prompt(&t.agent, false, brief.as_deref(), &packed);
            let continued = turn_prompt(&t.agent, true, brief.as_deref(), &continued);
            let folder = t
                .project
                .clone()
                .filter(|p| !p.trim().is_empty())
                .map(PathBuf::from);
            (t, packed, continued, run, folder)
        };
        if !seq_providers::chat_runnable(&t.agent) {
            return Err(HarnessError::Failed(format!(
                "{} cannot run {} as a side agent yet",
                sequence_core::brand::PRODUCT,
                t.agent
            )));
        }
        let program = live
            .program_for(&t.agent)
            .ok_or_else(|| HarnessError::Failed(format!("{} CLI not found on PATH", t.agent)))?;
        let run_id = live.run_ids.run_id(thread_id, &t.agent);
        // The check above is repeated with the claim, in one call under the store lock: of two calls that race, one
        // runs the turn and the other is told the thread is working (security review of ux-w17, M1).
        let noted = {
            let s = live.store.lock().unwrap();
            sequence_core::team::claim_turn_for_run(&s, parent, thread_id, prompt, &run_id)
                .map_err(HarnessError::NoTeam)?;
            // The lead's chat shows which Pilot it messaged (`messaged`), as it shows one it started.
            let by = s
                .dm_teammate(parent)
                .ok()
                .flatten()
                .or_else(|| s.thread_teammate(parent).map(|t| t.id))
                .map(|id| sequence_core::groupchat::mate_member_id(&id));
            s.note_messaged(parent, by.as_deref(), thread_id)
                .ok()
                .flatten()
        };
        if let Some(id) = noted {
            live.thread_tools_changed(parent, id - 1, id);
        }
        live.child_runs
            .lock()
            .unwrap()
            .insert(thread_id, run_id.clone());
        // The message brought an archived thread back (`claim_turn` cleared the flag); the rail shows it again.
        if t.archived {
            let _ = live.events.send(
                "thread://archived",
                json!({ "thread_id": thread_id, "archived": false }),
            );
        }
        let permit = live.slots.try_acquire(parent);
        if permit.is_some() {
            let _ = live.store.lock().unwrap().set_status(thread_id, "running");
        }
        live.hub.inherit_run(&caller.run_id, &run_id);
        // The lead's pins are from when its turn began. Its workspace and the thread's own (a delegate into another
        // workspace's folder), read now, hold this run too: a pin only narrows, so it runs no wider than either.
        {
            let store = live.store.lock().unwrap_or_else(|e| e.into_inner());
            sequence_core::workspace_rules::pin_workspace(&live.hub, &store, parent, &run_id);
            sequence_core::workspace_rules::pin_workspace(&live.hub, &store, thread_id, &run_id);
        }
        // `inherit_run` copied the lead's limits over the thread's own; its teammate's setup holds again.
        apply_thread_setup(&live.hub, &live.store.lock().unwrap(), &run_id, thread_id);
        let task_id = sequence_core::team::task_id(thread_id);
        let _ = live.events.send("thread://resumed", json!({ "parent": parent, "thread_id": thread_id, "task_id": task_id, "prompt": prompt, "queued": permit.is_none() }));
        let tx = live.register_task(&task_id, thread_id, &t.agent, run.label.as_deref());
        // A new turn asked for: it lifts the thread's own earlier stop, and a Stop from now on holds while it queues.
        live.children.queue(thread_id, parent);
        // A writer keeps working in its own worktree (made again when a merge removed it).
        let isolate = live
            .store
            .lock()
            .unwrap()
            .thread_worktree(thread_id)
            .ok()
            .flatten()
            .is_some();
        live.clone().run_child(ChildTurn {
            tid: thread_id,
            parent,
            task_id: task_id.clone(),
            agent: t.agent,
            title: t.title,
            label: run.label,
            args: run.args,
            program,
            folder,
            run_id,
            depth: caller.depth + 1,
            prompt: packed,
            resume_prompt: Some(resume_prompt),
            permit,
            tx,
            isolate,
        });
        Ok(task_id)
    }

    async fn await_task(
        &self,
        caller: &Caller,
        task_id: &str,
        timeout_ms: u64,
    ) -> Result<TaskResult, HarnessError> {
        let rx = {
            let tasks = self.0.tasks.lock().unwrap();
            // A linked computer's child is opened as `remote-<thread>`; its thread's id names it as well.
            tasks.get(task_id).cloned().or_else(|| {
                let thread = sequence_core::team::task_thread(task_id)?;
                tasks
                    .values()
                    .find(|rx| rx.borrow().thread_id == Some(thread))
                    .cloned()
            })
        };
        let Some(rx) = rx else {
            return self.stored_task(caller, task_id);
        };
        let thread = rx.borrow().thread_id;
        let live = self.0.clone();
        // Time the side thread waits on the person (its question shows in the lead's chat) or queued for a slot does
        // not count against the timeout (the Oct 26 stall).
        let waiting = move || {
            let t = thread?;
            let run_id = live.child_runs.lock().unwrap().get(&t).cloned();
            if let Some(q) = run_id.as_deref().and_then(|id| live.hub.waiting_for(id)) {
                return Some(format!("approval: {q}"));
            }
            let queued = live
                .store
                .lock()
                .unwrap()
                .thread(t)
                .ok()
                .flatten()
                .is_some_and(|th| ThreadStatus::Queued.is(&th.status));
            queued.then(|| "a free slot in its batch".to_string())
        };
        Ok(seq_mcp::await_with(rx, timeout_ms, seq_mcp::AWAIT_HARD_MS, waiting).await)
    }

    async fn memory_read_scoped(
        &self,
        caller: &Caller,
        query: &str,
        scope: Option<&str>,
        limit: u32,
    ) -> Result<Vec<MemoryEntry>, HarnessError> {
        memory_gate(
            &self.0.hub,
            &self.0.store,
            &self.0.runs,
            &self.at(caller).run_id,
        )?;
        if !matches!(scope, Some("bot") | Some("workspace") | Some("team")) {
            return match scope.filter(|s| !s.is_empty()) {
                None => self.memory_read(caller, query, limit).await,
                Some(sc) => self.memory_read_in(caller, query, Some(sc), limit).await,
            };
        }
        let caller = &self.at(caller);
        let thread = self.0.runs.lock().unwrap().get(&caller.run_id).copied();
        let v = (|| {
            let s = self.0.store.lock().unwrap();
            if matches!(scope, Some("workspace") | Some("team")) {
                // The workspace layer is the team's shared brain: every run in a project of it reads
                // these notes; a run whose project links no workspace has no shared brain.
                let (who, place) = s.mem_brain_seat(thread.unwrap_or(-1));
                if place.workspace.is_none() {
                    return Err(HarnessError::Failed(
                        "this run's project sits in no workspace".into(),
                    ));
                }
                let r = s
                    .mem_search_in(thread.unwrap_or(-1), &who, &place, query)
                    .map_err(HarnessError::Failed)?;
                return Ok(r
                    .into_iter()
                    .filter(|(e, _)| e.layer == sequence_core::memlayers::Layer::Workspace)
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
            let bot = s
                .bot_of_thread(thread.unwrap_or(-1))
                .map(|(b, _)| b)
                .ok_or_else(|| HarnessError::Failed(seq_mcp::NOT_A_BOT_CHAT.into()))?;
            let bot_who = sequence_core::memlayers::Who::Bot(bot.clone());
            let r = s
                .mem_search_as(
                    &sequence_core::memlayers::Asker::of(&bot_who, None),
                    thread,
                    &bot_who,
                    &sequence_core::memlayers::Place::default(),
                    query,
                    |_| true,
                    usize::MAX,
                )
                .map_err(HarnessError::Failed)?;
            Ok::<_, HarnessError>(
                r.into_iter()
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
                    .collect::<Vec<_>>(),
            )
        })();
        let hub = &self.0.hub;
        audit_read(
            hub,
            &caller.run_id,
            "Read memory",
            format!(
                "search {query:?} ({})",
                if matches!(scope, Some("workspace") | Some("team")) {
                    "the workspace's notes"
                } else {
                    "this bot's notes"
                }
            ),
            v.is_ok(),
            !hub.has_policy(&caller.run_id)
                || hub.is_unattended(&caller.run_id)
                || hub.is_peer(&caller.run_id),
        )
        .await;
        v
    }

    async fn memory_read(
        &self,
        caller: &Caller,
        query: &str,
        limit: u32,
    ) -> Result<Vec<MemoryEntry>, HarnessError> {
        self.memory_read_in(caller, query, None, limit).await
    }

    async fn run_search(
        &self,
        caller: &Caller,
        query: &str,
        thread_id: Option<i64>,
        kinds: &[sequence_core::runlog::Kind],
        limit: u32,
    ) -> Result<Vec<sequence_core::runlog::Hit>, HarnessError> {
        let caller = &self.at(caller);
        let own = mapped_run_thread(&self.0.runs, &caller.run_id).ok();
        let thread = seq_mcp::own_runlog_thread(own, thread_id)?;
        let root = self.0.data.join("runlogs");
        sequence_core::runlog::RunLog::at(root)
            .search(query, Some(thread), kinds, limit as usize)
            .map_err(|e| HarnessError::Failed(e.to_string()))
    }

    async fn run_read(
        &self,
        caller: &Caller,
        thread_id: i64,
        from: u64,
        to: Option<u64>,
    ) -> Result<sequence_core::runlog::Page, HarnessError> {
        let caller = &self.at(caller);
        let own = mapped_run_thread(&self.0.runs, &caller.run_id).ok();
        let thread = seq_mcp::own_runlog_thread(own, Some(thread_id))?;
        let root = self.0.data.join("runlogs");
        let log = sequence_core::runlog::RunLog::at(&root);
        log.read_page(thread, from, to)
            .map_err(|e| HarnessError::Failed(e.to_string()))
    }

    async fn memory_write(&self, caller: &Caller, e: MemoryEntry) -> Result<(), HarnessError> {
        let caller = &self.at(caller);
        // A search after a write reads the store again (`mem_repeats`).
        lock_reads().clear();
        let agent = caller.run_id.clone();
        // D4: a note an agent writes is tagged with the calling thread's project, its chat and the thread itself. An agent
        // writes only there (ticket 6.3: a project it named won, so a run could write into another project's memory, which
        // its reads never see). A project it names must be its own; a global note is the person's (`memory_remember`).
        let thread = mapped_run_thread(&self.0.runs, &caller.run_id)?;
        let s = self.0.store.lock().unwrap();
        if e.scope == "bot" {
            let bot = s
                .bot_of_thread(thread)
                .map(|(b, _)| b)
                .ok_or_else(|| HarnessError::Failed(seq_mcp::NOT_A_BOT_CHAT.into()))?;
            let text = if e.key.trim().is_empty() {
                e.body.clone()
            } else {
                format!("{}: {}", e.key.trim(), e.body)
            };
            let opts = sequence_core::memlayers::MemOpts {
                kind: "note".into(),
                source: format!("run:{}", caller.run_id),
                ..Default::default()
            };
            let before = s.mem_last_id();
            let kept = s
                .mem_remember(
                    &sequence_core::memlayers::Who::Bot(bot),
                    &sequence_core::memlayers::Place::default(),
                    sequence_core::memlayers::Layer::Bot,
                    &text,
                    &opts,
                )
                .map_err(HarnessError::Failed)?;
            s.mem_log_write(thread, &kept, before);
            return Ok(());
        }
        if matches!(e.scope.as_str(), "workspace" | "team") {
            // The workspace layer of `mem_entries` is the team's shared brain: the note reaches every
            // run in a project of it; a run whose project links no workspace is refused plainly.
            let (who, place) = s.mem_brain_seat(thread);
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
            let opts = sequence_core::memlayers::MemOpts {
                kind: "note".into(),
                source: format!("run:{}", caller.run_id),
                topic: e.key.trim().to_string(),
                aliases: e.aliases.clone().unwrap_or_default(),
                ..Default::default()
            };
            let before = s.mem_last_id();
            let kept = s
                .mem_remember(
                    &who,
                    &place,
                    sequence_core::memlayers::Layer::Workspace,
                    &text,
                    &opts,
                )
                .map_err(HarnessError::Failed)?;
            s.mem_log_write(thread, &kept, before);
            return Ok(());
        }
        let tags = s
            .memory_tags_for_thread(thread)
            .map_err(|e| HarnessError::Failed(e.to_string()))?;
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
                    "memory_write files a note in this thread's own project only ({}); leave project out",
                    tags.project.as_deref().unwrap_or("this chat has no project folder")
                )));
            }
        }
        if !["personal", "agent"].contains(&e.scope.as_str()) {
            return Err(HarnessError::Failed(seq_mcp::unknown_memory_scope(
                &e.scope,
            )));
        }
        s.mem_remember_scoped(
            thread,
            &e.scope,
            &e.key,
            &e.body,
            e.aliases.as_deref(),
            &agent,
        )
        .map(|_| ())
        .map_err(HarnessError::Failed)
    }

    /// The calling run's own teammate memory: a direct teammate turn in a chat is bound by its run id
    /// (`teammates::bind_run`); a teammate's side thread (asked, delegated or a routine) by its thread's marker. Any other
    /// run has none.
    async fn teammate_memory(
        &self,
        caller: &Caller,
        a: &seq_mcp::TeammateMemoryArgs,
    ) -> Result<Value, HarnessError> {
        let caller = &self.at(caller);
        // A Pilot another person's computer called keeps its owner's notes to itself: the reply streams back to them.
        if self.0.hub.is_peer(&caller.run_id) {
            return Err(HarnessError::Failed(seq_mcp::MEMORY_REFUSED.into()));
        }
        let thread = mapped_run_thread(&self.0.runs, &caller.run_id)?;
        let s = self.0.store.lock().unwrap();
        let mate = crate::teammates::mate_of_run(&s, &caller.run_id, thread);
        let Some(m) = mate else {
            return Err(HarnessError::Failed(
                "only an AI teammate's run has its own memory; use memory_write for the shared one"
                    .into(),
            ));
        };
        let out = crate::teammates::memory_call(&s, &m, a).map_err(HarnessError::Failed)?;
        drop(s);
        if a.action.trim() != "list" {
            let _ = self
                .0
                .events
                .send("teammates://memory", json!({ "id": m.teammate }));
        }
        Ok(out)
    }

    async fn team(&self, caller: &Caller, a: &seq_mcp::TeamArgs) -> Result<Value, HarnessError> {
        let (peers, thread) = self.team_thread(&self.at(caller))?;
        let now = crate::peers::commands::now_ms();
        let (out, wait) = peers
            .with(|m| m.team_call(thread, a, now))
            .map_err(HarnessError::Failed)?;
        let Some(wait) = wait else { return Ok(out) };
        // The chat's host orders the change, so its answer is the result.
        match tokio::time::timeout(std::time::Duration::from_secs(10), wait).await {
            Ok(Ok(Ok(()))) => Ok(out),
            Ok(Ok(Err(why))) => Err(HarnessError::Failed(why)),
            _ => Ok(
                json!({ "sent": true, "note": "the chat's host has not answered yet: read the board to see the result" }),
            ),
        }
    }

    async fn artifact(
        &self,
        caller: &Caller,
        a: ArtifactArgs,
    ) -> Result<ArtifactRef, HarnessError> {
        let caller = &self.at(caller);
        let thread = self.0.runs.lock().unwrap().get(&caller.run_id).copied();
        let open = a.open || a.id.as_deref().is_some_and(is_page_path);
        let r = publish_artifact(&self.0.store, &self.0.hub, thread, &caller.run_id, a).await?;
        if let (true, Some(thread)) = (open, thread) {
            let _ = self
                .0
                .events
                .send("thread://open", open_payload(thread, &r));
        }
        Ok(r)
    }

    async fn show(&self, caller: &Caller, kind: &str, data: &Value) -> Result<(), HarnessError> {
        let caller = &self.at(caller);
        // A page is a document, not a card: kept as a `page` artifact (versions, the chip, Docs, the pane).
        if kind == "page" {
            let thread = self.0.runs.lock().unwrap().get(&caller.run_id).copied();
            let p = sequence_core::artifacts::page_from_show(data).map_err(HarnessError::Failed)?;
            let a = ArtifactArgs {
                id: Some(p.key),
                title: Some(p.title),
                kind: "page".into(),
                content: p.content,
                open: false,
            };
            return publish_artifact(&self.0.store, &self.0.hub, thread, &caller.run_id, a)
                .await
                .map(|_| ());
        }
        let thread = self.0.runs.lock().unwrap().get(&caller.run_id).copied();
        if kind == "setting" {
            // A connector setting is the person's way in, not only a sentence: the same Connect card a refused
            // connector call posts. Its click resolves the catalogue id and starts that connector's own sign-in.
            let keys: Vec<String> = data["items"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(|it| it["key"].as_str())
                .filter_map(|k| k.strip_prefix("tool.").map(str::to_string))
                .collect();
            if !keys.is_empty() {
                let github_app = crate::github_app::here::signed_in();
                let found = {
                    let s = self.0.store.lock().unwrap();
                    keys.into_iter()
                        .filter_map(|id| {
                            crate::connectors::connector_for_setting(
                                &s,
                                &crate::connectors::Vault,
                                &id,
                                github_app,
                            )
                            .map(|found| (id, found))
                        })
                        .filter(|(_, (_, needs))| *needs)
                        .map(|(id, (c, _))| (id, c))
                        .collect::<Vec<_>>()
                };
                for (id, mut c) in found {
                    c.id = id;
                    crate::connectors::post_sign_in(&self.0.hub, &caller.run_id, &c).await;
                }
            }
        }
        show_card(&self.0.hub, thread, &caller.run_id, kind, data).await
    }

    /// The `browser` tool: the policy asks through the approval hub (a new domain as a network call, a form submit as
    /// destructive in every mode), and each result goes into the run's chat as a `browser` card, which the workbench
    /// Browser tab reads too.
    /// A teammate's direct message reads the workspace (UI wave 2 slice 10): only a DM's run, only reads
    /// (`crate::dm::workspace_call`), off the async threads because a search walks the DM's folder.
    async fn workspace(
        &self,
        caller: &Caller,
        args: &seq_mcp::WorkspaceArgs,
    ) -> Result<Value, HarnessError> {
        let caller = &self.at(caller);
        let thread = mapped_run_thread(&self.0.runs, &caller.run_id)?;
        workspace_gate(&self.0.hub, &caller.run_id, &args.action)?;
        if workspace_reads_chats(&args.action) {
            audit_read(
                &self.0.hub,
                &caller.run_id,
                "Read chats",
                format!("workspace {}", args.action),
                true,
                false,
            )
            .await;
        }
        let live = self.0.clone();
        let a = args.clone();
        crate::rt::spawn_blocking(move || {
            let ctx = {
                let s = live.store.lock().unwrap();
                let teammate = crate::dm::teammate_of(&s, thread)
                    .ok_or("workspace is only for an AI teammate's direct message")?;
                let folder = s
                    .thread(thread)
                    .ok()
                    .flatten()
                    .and_then(|t| t.project)
                    .map(PathBuf::from);
                crate::dm::DmCtx { teammate, folder }
            };
            let usage = live.usage_db();
            let now = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_millis() as i64)
                .unwrap_or(0);
            crate::dm::workspace_call(&live.store, usage.as_deref(), &ctx, &a, now)
        })
        .await
        .map_err(|e| HarnessError::Failed(e.to_string()))?
        .map_err(HarnessError::Failed)
    }

    /// The person's own chats (ticket 80, `sequence_core::mychats`), read-only, for the lead of a run the person here asked
    /// in their own chat ([`own_seat`]), asked again at the call: a warm session's next turn may be a peer's. The calling
    /// chat is left out of list and search.
    async fn chats(
        &self,
        caller: &Caller,
        args: &seq_mcp::ChatsArgs,
    ) -> Result<Value, HarnessError> {
        let caller = &self.at(caller);
        let thread = mapped_run_thread(&self.0.runs, &caller.run_id)?;
        let dm = crate::dm::teammate_of(&self.0.store.lock().unwrap(), thread).is_some();
        if caller.depth > 0 || !reads_chats(&self.0.hub, &caller.run_id, dm) {
            return Err(HarnessError::Failed(seq_mcp::CHATS_REFUSED.into()));
        }
        // A bot's run reads only inside its scope: the project or chat its starter named, else the chat it was started in
        // (and that chat's side threads). The person's own seat reads all.
        let scope = match chat_access(&self.0.hub, &caller.run_id, dm) {
            ChatAccess::All => None,
            ChatAccess::Scoped => Some(
                self.0
                    .hub
                    .chat_read_scope(&caller.run_id)
                    .unwrap_or(sequence_core::mychats::ChatScope::Thread(thread)),
            ),
            ChatAccess::Blocked => return Err(HarnessError::Failed(seq_mcp::CHATS_REFUSED.into())),
        };
        let live = self.0.clone();
        let ask = sequence_core::mychats::Ask {
            action: args.action.clone(),
            query: args.query.clone(),
            chat_id: args.chat_id,
            limit: args.limit,
            scope: scope.clone(),
        };
        let out = crate::rt::spawn_blocking(move || {
            sequence_core::mychats::call(&live.store.lock().unwrap(), Some(thread), &ask)
        })
        .await
        .map_err(|e| HarnessError::Failed(e.to_string()))?
        .map_err(HarnessError::Failed);
        // Every chat read is logged; a run nobody watches also shows it on its card as a step.
        let target = match args.chat_id {
            Some(id) => format!("{} chat {id} ({scope:?})", args.action),
            None => format!("{} ({scope:?})", args.action),
        };
        audit_read(
            &self.0.hub,
            &caller.run_id,
            "Read chats",
            target,
            out.is_ok(),
            scope.is_some(),
        )
        .await;
        out
    }

    /// The person's past words on a choice, for the run the person here asked in their own chat (ticket 85), from
    /// `brain.db` in the data folder, for the thread's project. Any other caller gets `not_known` with no quote.
    async fn query_user_brain(
        &self,
        caller: &Caller,
        args: &seq_mcp::BrainArgs,
    ) -> Result<Value, HarnessError> {
        let caller = &self.at(caller);
        let thread = mapped_run_thread(&self.0.runs, &caller.run_id)?;
        let dm = crate::dm::teammate_of(&self.0.store.lock().unwrap(), thread).is_some();
        let db = sequence_core::brain::db_path(&self.0.data);
        if caller.depth > 0 || !own_seat(&self.0.hub, &caller.run_id, dm) || !db.is_file() {
            return Ok(sequence_core::brain::BrainReply::not_known().to_value());
        }
        let project = self
            .0
            .store
            .lock()
            .unwrap()
            .thread(thread)
            .ok()
            .flatten()
            .and_then(|t| t.project);
        let here = sequence_core::brain::Here {
            project,
            now_ms: seq_accounts::now_ms(),
        };
        let ask = args.ask();
        crate::rt::spawn_blocking(move || {
            let b =
                sequence_core::brain::BrainStore::open_read_only(&db).map_err(|e| e.to_string())?;
            b.ask(&ask, &here).map(|a| a.reply.to_value())
        })
        .await
        .map_err(|e| HarnessError::Failed(e.to_string()))?
        .map_err(HarnessError::Failed)
    }

    /// The team's corpus, for the run the person here asked in their own chat: searched and read as the person
    /// would (every tag), from `corpus.db` in the data folder. Any other caller gets `unavailable`.
    async fn corpus(
        &self,
        caller: &Caller,
        args: &seq_mcp::CorpusArgs,
    ) -> Result<Value, HarnessError> {
        let caller = &self.at(caller);
        let thread = mapped_run_thread(&self.0.runs, &caller.run_id)?;
        let dm = crate::dm::teammate_of(&self.0.store.lock().unwrap(), thread).is_some();
        let db = sequence_core::corpus::db_path(&self.0.data);
        if caller.depth > 0 || !own_seat(&self.0.hub, &caller.run_id, dm) || !db.is_file() {
            return Ok(seq_mcp::corpus_unavailable());
        }
        let a = args.clone();
        crate::rt::spawn_blocking(move || {
            use sequence_core::corpus::{CorpusStore, Reader};
            use sequence_core::memembed::Embedder;
            let s = CorpusStore::open(&db).map_err(|e| e.to_string())?;
            let reader = Reader::new(s.all_tags().map_err(|e| e.to_string())?);
            if a.action == "read" {
                return match s
                    .read_doc(a.doc_id.unwrap_or_default(), &reader)
                    .map_err(|e| e.to_string())?
                {
                    Some(d) => Ok(seq_mcp::corpus_doc_json(
                        &d,
                        a.offset.unwrap_or_default() as usize,
                    )),
                    None => Ok(serde_json::json!({"status": "not_found"})),
                };
            }
            let embedder = seq_providers::embed_ollama::OllamaEmbedder::detect();
            let budget = a
                .budget
                .unwrap_or(seq_mcp::CORPUS_BUDGET)
                .clamp(seq_mcp::CORPUS_BUDGET_MIN, seq_mcp::CORPUS_BUDGET_MAX)
                as usize;
            let f = s
                .search(
                    a.query.as_deref().unwrap_or_default(),
                    &reader,
                    embedder.as_ref().map(|e| e as &dyn Embedder),
                    budget,
                )
                .map_err(|e| e.to_string())?;
            Ok(seq_mcp::corpus_found_json(&f))
        })
        .await
        .map_err(|e| HarnessError::Failed(e.to_string()))?
        .map_err(HarnessError::Failed)
    }

    /// The lead's `worktree` tool on one of its own side threads (polish 3.1). The model never forces a discard.
    async fn worktree(&self, caller: &Caller, args: &WorktreeArgs) -> Result<Value, HarnessError> {
        let caller = &self.at(caller);
        if caller.depth >= seq_mcp::DEFAULT_MAX_DEPTH {
            return Err(HarnessError::DepthCap(seq_mcp::DEFAULT_MAX_DEPTH));
        }
        let lead = self.lead_of(caller)?;
        sequence_core::team::owned(&self.0.store.lock().unwrap(), lead, args.thread_id)
            .map_err(HarnessError::NoTeam)?;
        if args.action != "diff" {
            self.owner_allows(caller, || {
                let mut ask = self.side_ask(lead, args.thread_id, &args.action)?;
                ask["prompt"] = json!(args.message);
                Ok(ask)
            })
            .await?;
        }
        let live = self.0.clone();
        let a = args.clone();
        crate::rt::spawn_blocking(move || {
            live.worktree_action(
                a.thread_id,
                &a.action,
                a.message.as_deref(),
                false,
                WORKTREE_PATCH_MAX,
            )
        })
        .await
        .map_err(|e| HarnessError::Failed(e.to_string()))?
        .map_err(HarnessError::Failed)
    }

    async fn browser(&self, caller: &Caller, a: &BrowserArgs) -> Result<BrowserOut, HarnessError> {
        let caller = &self.at(caller);
        let out = self.0.browser.tool.call(caller, a).await?;
        self.0
            .hub
            .post(
                &caller.run_id,
                AgentEvent::Widget {
                    kind: "browser".into(),
                    data: crate::browser::frame(&out, &caller.run_id),
                },
            )
            .await;
        Ok(out)
    }
}

/// The connected providers a lead may delegate to: signed in, installed and runnable in a chat.
fn connected_delegate_agents(live: &Live) -> Vec<String> {
    let installed: Vec<String> = live.detected().into_iter().map(|d| d.kind).collect();
    let mut out: Vec<String> = live
        .accounts
        .with(|accounts| accounts.by_provider().unwrap_or_default())
        .unwrap_or_default()
        .into_iter()
        .filter(|p| {
            p.accounts
                .iter()
                .any(|a| a.sign_in == sequence_core::accounts::SignIn::SignedIn)
        })
        .map(|p| p.provider)
        .filter(|p| installed.iter().any(|i| i == p) && seq_providers::chat_runnable(p))
        .collect();
    out.sort();
    out.dedup();
    out
}

/// `agent` may run a side thread, or the plain list of what can.
fn ensure_delegate_connected(live: &Live, agent: &str) -> Result<(), String> {
    let connected = connected_delegate_agents(live);
    if connected.iter().any(|p| p == agent) {
        return Ok(());
    }
    if connected.is_empty() {
        return Err(format!(
            "{agent} is not connected. No connected agent can run a side thread; connect one in Settings > Providers."
        ));
    }
    Err(format!(
        "{agent} is not connected. Connected agents you can delegate to: {}",
        connected.join(", ")
    ))
}

/// The flags, model and effort a delegated thread starts with (`providers::delegate_args`): what the lead asked for, or
/// why it cannot be honoured.
pub fn delegation_run(
    task: &DelegateArgs,
) -> Result<sequence_core::providers::DelegateRun, String> {
    sequence_core::providers::delegate_args_for(
        &task.agent,
        task.model.as_deref(),
        task.effort.as_deref(),
        task.readonly,
    )
}

/// [`delegation_run`] in the registry this data folder's model cache shows: a model the owner can pick is one a lead
/// may delegate to.
/// How long a handoff waits for the person's pick on its question card.
const PICK_WAIT: std::time::Duration = std::time::Duration::from_secs(600);

/// Polls `read` until it has the person's pick: `Ok(None)` while the question card waits.
async fn pick<T>(read: impl Fn() -> Result<Option<T>, String>) -> Result<T, HarnessError> {
    let until = tokio::time::Instant::now() + PICK_WAIT;
    loop {
        if let Some(v) = read().map_err(HarnessError::Failed)? {
            return Ok(v);
        }
        if tokio::time::Instant::now() >= until {
            return Err(HarnessError::Failed(
                "The person has not picked yet; ask again later.".into(),
            ));
        }
        // wait: the pick lands in the store from the app's card, with no event this run can await.
        tokio::time::sleep(std::time::Duration::from_millis(250)).await;
    }
}

fn delegation_run_in_data(
    task: &DelegateArgs,
    data: &Path,
) -> Result<sequence_core::providers::DelegateRun, String> {
    let cache = seq_providers::models::Cache::load(&seq_providers::models::cache_path(data));
    let reg = seq_providers::models::merged(
        sequence_core::providers::registry(),
        &cache,
        &Default::default(),
    );
    sequence_core::providers::delegate_args_for_in_registry(
        &reg,
        &task.agent,
        task.model.as_deref(),
        task.effort.as_deref(),
        task.readonly,
    )
}

/// A side thread's title: the task's first sentence or line, at most 48 characters.
pub fn delegation_title(prompt: &str) -> String {
    sequence_core::team::title_of(prompt)
}

/// A Pilot's side thread is named by that Pilot's task: when an open thread already has its
/// `title` (two Pilots asked for "Open items"), the Pilot's name leads it, so the two read apart in Threads.
pub fn distinct_title(s: &Store, title: String, pilot: Option<&str>) -> String {
    let Some(pilot) = pilot.map(str::trim).filter(|p| !p.is_empty()) else {
        return title;
    };
    let taken = s
        .threads()
        .is_ok_and(|ts| ts.iter().any(|t| !t.archived && t.title == title));
    if taken {
        format!("{pilot}: {title}")
    } else {
        title
    }
}

#[cfg(test)]
mod distinct_title_tests {
    use super::*;

    /// Two Pilots asked for "Open items" open two side threads that read apart; the first keeps the
    /// task's own words, a settled (archived) one frees the name, and a side thread no Pilot opened keeps its title.
    #[test]
    fn two_pilots_asked_for_the_same_thing_get_distinct_side_threads() {
        let s = Store::memory_db().unwrap();
        let first = distinct_title(&s, "Open items".into(), Some("Shipper"));
        assert_eq!(first, "Open items");
        let id = s.create_thread(&first, "claude", None).unwrap();
        assert_eq!(
            distinct_title(&s, "Open items".into(), Some("Scout")),
            "Scout: Open items"
        );
        assert_eq!(distinct_title(&s, "Open items".into(), None), "Open items");
        s.set_archived(id, true, sequence_core::store::ArchiveSource::Menu)
            .unwrap();
        assert_eq!(
            distinct_title(&s, "Open items".into(), Some("Scout")),
            "Open items"
        );
    }
}

#[cfg(test)]
mod run_fence_tests {
    use super::*;

    #[tokio::test]
    async fn revocation_rejects_new_calls_cancels_waiters_and_drains_accepted_calls() {
        let fence = Arc::new(RunFence::default());
        let lease = fence.enter().expect("active fence accepts a call");
        let wait_fence = fence.clone();
        let draining = tokio::spawn(async move { wait_fence.wait_drained().await });
        tokio::task::yield_now().await;
        assert!(
            !draining.is_finished(),
            "teardown waits for an accepted call"
        );

        fence.revoke();
        assert!(fence.enter().is_none(), "closed fence rejects new calls");
        tokio::time::timeout(
            std::time::Duration::from_millis(100),
            fence.cancellation.cancelled(),
        )
        .await
        .expect("long calls receive cancellation");
        assert!(
            !draining.is_finished(),
            "existing calls still hold the drain"
        );
        drop(lease);
        tokio::time::timeout(std::time::Duration::from_millis(100), draining)
            .await
            .expect("drain completes when the accepted call exits")
            .unwrap();
    }

    #[test]
    fn a_revoked_run_without_thread_context_cannot_become_a_global_memory_writer() {
        let runs = Mutex::new(HashMap::from([("run-a".to_string(), 42)]));
        assert_eq!(mapped_run_thread(&runs, "run-a").unwrap(), 42);
        runs.lock().unwrap().remove("run-a");
        assert!(matches!(
            mapped_run_thread(&runs, "run-a"),
            Err(HarnessError::Failed(message)) if message.contains("unknown run")
        ));
    }
}

/// The `model` marker stored first in a side thread that was asked for a model or effort (`thread_messages` kind
/// `"model"`): a reopened thread's header shows the model it ran ("Haiku 5.5"). Not text: no prompt carries it.
pub fn model_marker(run: &sequence_core::providers::DelegateRun) -> Option<String> {
    sequence_core::team::model_marker(run)
}

/// The harness `artifact` tool in the app: the version is stored in the thread the run belongs to (so the pane lists
/// it after a restart too), then the same event goes into that run's chat, which shows its chip and opens the pane. The
/// pump records that event again; the store keeps one version for the same content. A run the app does not know, or
/// a page that does not pass `artifacts::publish`, is refused with the reason.
/// `thread://open`: the pane of `thread` opens on what the Pilot just published (`artifact {open: true}`): a page in
/// the Preview tab, anything else in the Files tab's outputs.
pub fn open_payload(thread: i64, r: &ArtifactRef) -> Value {
    let surface = if matches!(r.kind.as_str(), "html" | "page") {
        "preview"
    } else {
        "outputs"
    };
    json!({"thread_id": thread, "surface": surface, "key": r.id, "version": r.version})
}

pub async fn publish_artifact(
    store: &Mutex<Store>,
    hub: &ApprovalHub,
    thread: Option<i64>,
    run_id: &str,
    a: ArtifactArgs,
) -> Result<ArtifactRef, HarnessError> {
    if let Some(path) =
        a.id.as_deref()
            .filter(|p| std::path::Path::new(p.trim()).is_absolute())
    {
        return show_file(store, hub, thread, run_id, path).await;
    }
    let p =
        sequence_core::artifacts::publish(a.id.as_deref(), a.title.as_deref(), &a.kind, &a.content)
            .map_err(HarnessError::Failed)?;
    let thread = thread.ok_or_else(|| HarnessError::Failed(format!("unknown run {run_id}")))?;
    let row = hub
        .with_attached_run(run_id, || {
            store.lock().unwrap().add_run_artifact(
                run_id,
                thread,
                &p.key,
                &p.title,
                "",
                &p.kind,
                &p.language,
                &p.content,
            )
        })
        .ok_or_else(|| HarnessError::Failed(format!("run {run_id} has no chat open")))?
        .map_err(|e| HarnessError::Failed(e.to_string()))?;
    let mut event = p.event();
    if let AgentEvent::Artifact {
        artifact_id,
        version,
        ..
    } = &mut event
    {
        *artifact_id = Some(row.id);
        *version = Some(row.version);
    }
    hub.post(run_id, event).await;
    Ok(ArtifactRef {
        id: row.key,
        version: row.version,
        title: row.title,
        kind: p.language,
    })
}

/// An `artifact` id that names a page on disk: an absolute `.html` path.
fn is_page_path(id: &str) -> bool {
    let p = std::path::Path::new(id.trim());
    p.is_absolute()
        && p.extension()
            .is_some_and(|e| e.eq_ignore_ascii_case("html") || e.eq_ignore_ascii_case("htm"))
}

/// `artifact {id: <absolute path>}`: a page the run wrote on disk, kept under its path (the key its own write has) and shown in the
/// chat; the caller opens the pane on it.
async fn show_file(
    store: &Mutex<Store>,
    hub: &ApprovalHub,
    thread: Option<i64>,
    run_id: &str,
    path: &str,
) -> Result<ArtifactRef, HarnessError> {
    let p = std::path::Path::new(path.trim());
    if !is_page_path(path) {
        return Err(HarnessError::Failed(
            "path must be the absolute path of a .html file".into(),
        ));
    }
    let thread = thread.ok_or_else(|| HarnessError::Failed(format!("unknown run {run_id}")))?;
    let real = std::fs::canonicalize(p)
        .map_err(|e| HarnessError::Failed(format!("cannot read {}: {e}", p.display())))?;
    if !is_page_path(&real.to_string_lossy()) || !real.is_file() {
        return Err(HarnessError::Failed(format!(
            "{} must resolve to a .html file",
            p.display()
        )));
    }
    let content = match sequence_core::fsx::read_capped(&real, sequence_core::artifacts::MAX_BYTES)
    {
        sequence_core::fsx::Capped::Bytes(bytes) => String::from_utf8(bytes)
            .map_err(|_| HarnessError::Failed(format!("{} is not text", p.display())))?,
        sequence_core::fsx::Capped::TooLarge => {
            return Err(HarnessError::Failed(format!(
                "the page must be a regular file of at most {} bytes",
                sequence_core::artifacts::MAX_BYTES
            )))
        }
        sequence_core::fsx::Capped::Missing => {
            return Err(HarnessError::Failed(format!("cannot read {}", p.display())))
        }
    };
    if content.trim().is_empty() {
        return Err(HarnessError::Failed("the page must have content".into()));
    }
    let path = real.to_string_lossy().into_owned();
    let mut event = sequence_core::artifacts::artifact_event(&path, &content);
    let AgentEvent::Artifact {
        title,
        kind,
        language,
        ..
    } = &event
    else {
        unreachable!()
    };
    let row = hub
        .with_attached_run(run_id, || {
            store.lock().unwrap().add_run_artifact(
                run_id, thread, &path, title, &path, kind, language, &content,
            )
        })
        .ok_or_else(|| HarnessError::Failed(format!("run {run_id} has no chat open")))?
        .map_err(|e| HarnessError::Failed(e.to_string()))?;
    if let AgentEvent::Artifact {
        artifact_id,
        version,
        ..
    } = &mut event
    {
        *artifact_id = Some(row.id);
        *version = Some(row.version);
    }
    hub.post(run_id, event).await;
    Ok(ArtifactRef {
        id: row.key,
        version: row.version,
        title: row.title,
        kind: row.kind,
    })
}

/// What a delegate or resume from a run the hub has no policy for is told: it would be judged by no one's rules.
const NO_POLICY_REFUSED: &str =
    "this run has no permission policy, so it cannot start or resume another run";

/// The `workspace` actions that read the person's chats (`dm::workspace_call`): only the person's own seat may call them.
pub fn workspace_reads_chats(action: &str) -> bool {
    matches!(action, "chats" | "search" | "read" | "file")
}

/// The refusal `workspace` gives a chat-reading action outside the person's own seat.
fn workspace_gate(hub: &ApprovalHub, run_id: &str, action: &str) -> Result<(), HarnessError> {
    if workspace_reads_chats(action) && !own_seat(hub, run_id, false) {
        return Err(HarnessError::Failed(seq_mcp::CHATS_REFUSED.into()));
    }
    Ok(())
}

/// Whether `run_id` is the person's own seat in their own chat (ticket 80): the person here sent its prompt (not a peer, nor
/// a side thread a peer's run started) and someone is there (not a routine or an approved proposal's held run), and it is
/// not a teammate's direct message (which reads through `workspace`). Only such a run reads the person's chats.
pub fn own_seat(hub: &ApprovalHub, run_id: &str, dm: bool) -> bool {
    hub.has_policy(run_id) && !dm && !hub.is_peer(run_id) && !hub.is_unattended(run_id)
}

/// The audit trail of a read of the person's chats or memory: a log line for every read, and when `show` (a run nobody
/// watches) a step in the run's chat, so the result card names what was read.
async fn audit_read(
    hub: &ApprovalHub,
    run_id: &str,
    label: &str,
    target: String,
    ok: bool,
    show: bool,
) {
    eprintln!("[live] run {run_id} {label}: {target}");
    if !show {
        return;
    }
    hub.post(
        run_id,
        AgentEvent::Step {
            place: None,
            kind: sequence_core::StepKind::Read,
            label: label.into(),
            target,
            status: if ok {
                sequence_core::StepStatus::Done
            } else {
                sequence_core::StepStatus::Failed
            },
            id: None,
            detail: None,
            added: None,
            removed: None,
            patch: None,
            exit_code: None,
            output_hash: None,
            duration_ms: None,
            output: None,
            output_bytes: None,
            tool: None,
        },
    )
    .await;
}

/// How far `run_id` may read the person's chats: the person's own seat reads them all; a
/// bot's approved chat (a declining run, which the person set up) reads only inside its scope, every read logged; a run with
/// no one present (a routine, a walk-away brief, any other held run), a peer's run and a teammate's direct message read none.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ChatAccess {
    All,
    Scoped,
    Blocked,
}

/// The [`ChatAccess`] of `run_id` (`dm`: it answers a teammate's direct message, which reads through `workspace`).
pub fn chat_access(hub: &ApprovalHub, run_id: &str, dm: bool) -> ChatAccess {
    if dm || hub.is_peer(run_id) {
        ChatAccess::Blocked
    } else if own_seat(hub, run_id, dm) {
        ChatAccess::All
    } else if hub.is_declining(run_id) {
        ChatAccess::Scoped
    } else {
        ChatAccess::Blocked
    }
}

/// Whether `run_id` may read the person's chats at all (read-only): see [`chat_access`].
pub fn reads_chats(hub: &ApprovalHub, run_id: &str, dm: bool) -> bool {
    chat_access(hub, run_id, dm) != ChatAccess::Blocked
}

/// Whether `run_id` may read the person's memory (security review of ticket 134, item 2; the ticket 80 decision,
/// "unattended runs are blocked"): the run classes that read chats, a teammate's direct message included (it is the
/// person's own). The person's own seat and a bot's run read, every read logged; a routine, a walk-away brief or any
/// other held run, a peer's run and a run with no permission policy read none.
pub fn reads_memory(hub: &ApprovalHub, run_id: &str) -> bool {
    chat_access(hub, run_id, false) != ChatAccess::Blocked
}

/// Friend memory: a friend never reads the person's memory, but the person's own Pilot answering a
/// friend may look in the person's brain when it decides to. The read is a tool call the Pilot makes, logged and shown
/// in the run, and the friend gets only what the Pilot answers. Nothing is put in the friend's turn unasked
/// ([`reads_memory`] stays closed to a peer), a bot or a friend's run with no Pilot of the person's reads none, a paired
/// computer's run neither, and memory writes stay refused to every peer run.
pub fn pilot_answers_friend(hub: &ApprovalHub, store: &Store, run_id: &str, thread: i64) -> bool {
    hub.is_peer(run_id)
        && !hub.is_device(run_id)
        && crate::teammates::mate_of_run(store, run_id, thread)
            .is_some_and(|m| store.find_teammate(&m.teammate).is_some())
}

/// The refusal a memory read gets outside [`reads_memory`] and [`pilot_answers_friend`].
fn memory_gate(
    hub: &ApprovalHub,
    store: &Mutex<Store>,
    runs: &Mutex<HashMap<String, i64>>,
    run_id: &str,
) -> Result<(), HarnessError> {
    let thread = || runs.lock().unwrap().get(run_id).copied();
    if reads_memory(hub, run_id)
        || thread().is_some_and(|t| pilot_answers_friend(hub, &store.lock().unwrap(), run_id, t))
    {
        Ok(())
    } else {
        Err(HarnessError::Failed(seq_mcp::MEMORY_REFUSED.into()))
    }
}

/// What Claude calls the harness computer tool.
pub const COMPUTER_MCP: &str = "mcp__seq__computer";

/// The permission prompt passes this tool through: the call itself asks (`run_computer`). Only the harness's own tool.
pub fn asks_inside(tool: &str) -> bool {
    tool == COMPUTER_MCP
}

/// The harness `computer` tool in the app: check and resolve the call, ask the person about the window that was found
/// (computer use asks in every mode until the app is granted for the run; a harmless wait or pointer read does not ask),
/// run it off the async runtime, then put the screenshot card and the action mark into the run's chat. `state` is told
/// whether the person has the screen, for the Walk tab.
pub async fn run_computer(
    c: &Arc<crate::computer::Computer>,
    hub: &ApprovalHub,
    run_id: &str,
    args: &Value,
    state: impl Fn(bool),
) -> Result<ComputerOut, HarnessError> {
    use crate::computer::TAKEN_OVER;
    if let Some(told) = hub.setup_tool_denial(run_id, sequence_core::approval::COMPUTER_TOOL) {
        return Err(HarnessError::Failed(told));
    }
    let p = c.prepare(run_id, args).map_err(HarnessError::Failed)?;
    if !p.action.harmless() {
        let d = hub
            .request(
                run_id,
                sequence_core::approval::COMPUTER_TOOL,
                p.approval.clone(),
            )
            .await;
        if !d.allowed() {
            return Err(HarnessError::Failed(if c.paused() {
                TAKEN_OVER.into()
            } else if hub.is_device(run_id) {
                "The paired computer said no, or did not answer in time".into()
            } else if hub.is_peer(run_id) {
                "A peer's run cannot use this computer".into()
            } else if hub.is_unattended(run_id) {
                "Computer use runs only in the person's own chat while they are there".into()
            } else {
                "The person said no to that".into()
            }));
        }
    }
    let c2 = c.clone();
    let done = tokio::task::spawn_blocking(move || c2.execute(&p))
        .await
        .map_err(|e| HarnessError::Failed(e.to_string()))?
        .map_err(HarnessError::Failed)?;
    if let Some(card) = done.card {
        hub.post(
            run_id,
            AgentEvent::Widget {
                kind: "screen".into(),
                data: card,
            },
        )
        .await;
    }
    if let Some(mark) = done.mark {
        hub.post(
            run_id,
            AgentEvent::Widget {
                kind: "screen_act".into(),
                data: mark,
            },
        )
        .await;
    }
    state(c.paused());
    Ok(done.out)
}

/// The harness `show` tool in the app: a checked card into the run's chat. Refused when the card cannot be drawn or the
/// run has no chat to show it in. `thread` is the run's chat: its card's links may name a ticket, a Page or a file.
pub async fn show_card(
    hub: &ApprovalHub,
    thread: Option<i64>,
    run_id: &str,
    kind: &str,
    data: &Value,
) -> Result<(), HarnessError> {
    sequence_core::artifacts::check_widget_in(kind, data, thread).map_err(HarnessError::Failed)?;
    let ev = AgentEvent::Widget {
        kind: kind.into(),
        data: data.clone(),
    };
    if hub.post(run_id, ev).await {
        Ok(())
    } else {
        Err(HarnessError::Failed(format!(
            "run {run_id} has no chat open to show the card in"
        )))
    }
}

/// Whether Ask on Codex runs in Codex's read-only sandbox, so every edit reaches the hub and asks
/// (`SEQ_CODEX_ASK_READONLY`; on unless it is `0`). Off, Codex's own sandbox runs in-folder edits
/// without asking, which breaks what Ask promises.
fn codex_ask_readonly(env: Option<String>) -> bool {
    env.as_deref() != Some("0")
}

#[cfg(test)]
mod tests {
    use super::*;
    use seq_providers::test_support::isolated;
    use seq_providers::{AccountEnv, SessionSpec};
    use sequence_core::approval::Mode;

    /// A watched run's events carry the uid their message travels under in the op log: each piece of a streamed reply
    /// the reply's one uid from its first piece on, a step its own. A computer that watched the run then knows each
    /// message when the log brings it.
    #[tokio::test]
    async fn a_watched_runs_events_carry_the_uids_their_messages_travel_under() {
        let dir = scratch("tap-uids");
        let TestApp { live, .. } = live_app(&dir, vec![]);
        let thread = live
            .store
            .lock()
            .unwrap()
            .create_thread("t", "claude", None)
            .unwrap();
        let seen: Arc<Mutex<Vec<Stamped>>> = Default::default();
        let into = seen.clone();
        let tap = live.taps.watch(
            thread,
            Arc::new(move |s: &Stamped| into.lock().unwrap().push(s.clone())),
        );
        let text = |d: &str| AgentEvent::Text { delta: d.into() };
        let step: AgentEvent = serde_json::from_value(json!({"type": "step", "kind": "read",
            "label": "Read", "target": "src/form.tsx", "status": "done", "id": "toolu_1"}))
        .unwrap();
        let (tx, rx) = mpsc::channel(16);
        // Two pieces queued together are stored as one batch; the piece after the step on its own.
        for ev in [
            text("Reading "),
            text("it."),
            step,
            text("Done."),
            AgentEvent::Done {
                summary: String::new(),
            },
        ] {
            tx.send(ev).await.unwrap();
        }
        drop(tx);
        live.pump(thread, "claude".into(), rx, |_| true, |_| {})
            .await
            .unwrap()
            .unwrap();
        drop(tap);
        let seen = seen.lock().unwrap().clone();
        assert_eq!(seen.len(), 5, "{seen:?}");
        let s = live.store.lock().unwrap();
        let device = s.mem_device().unwrap();
        let travelled: Vec<String> = s
            .mem_ops_since(&device, 0)
            .unwrap()
            .into_iter()
            .filter(|o| o.kind == "msg")
            .map(|o| o.uid)
            .collect();
        let mut stamped: Vec<String> = seen.iter().filter_map(|e| e.uid.clone()).collect();
        stamped.dedup();
        assert_eq!(stamped, travelled, "{seen:?}");
        assert_eq!(
            travelled.len(),
            4,
            "the first reply, the step, the second reply, the end"
        );
        assert_eq!(seen[0].uid, seen[1].uid, "one reply, one uid");
        assert_eq!(
            serde_json::to_value(&seen[0]).unwrap(),
            json!({"type": "text", "delta": "Reading ", "uid": travelled[0]}),
            "the uid sits beside the event's own fields"
        );
        drop(s);
        drop(live);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// A watcher dropped without unwatching stops watching: its tap leaves the thread, and the thread's entry goes with
    /// its last tap, so nothing piles up.
    #[test]
    fn a_dropped_watch_stops_watching() {
        let taps = Arc::new(Taps::default());
        let gone = taps.watch(7, Arc::new(|_: &Stamped| {}));
        let kept = taps.watch(7, Arc::new(|_: &Stamped| {}));
        assert_eq!(taps.of(7).len(), 2);
        drop(gone);
        assert_eq!(taps.of(7).len(), 1, "the dropped watcher is gone");
        drop(kept);
        assert!(
            taps.by_thread.lock().unwrap().is_empty(),
            "and the thread with its last watcher"
        );
    }

    /// A watcher of every thread hears each thread's runs, with the thread and run each event is of, until it drops.
    #[test]
    fn a_watcher_of_every_thread_hears_each_threads_runs() {
        let taps = Arc::new(Taps::default());
        let heard = Arc::new(Mutex::new(vec![]));
        let h = heard.clone();
        let all = taps.watch_all(Arc::new(move |s: &Stamped| {
            h.lock()
                .unwrap()
                .push((s.thread, s.run.clone(), s.uid.clone()));
        }));
        let one = taps.watch(7, Arc::new(|_: &Stamped| {}));
        let done = AgentEvent::Done {
            summary: String::new(),
        };
        taps.tell(7, &done, Some("u7".into()), Some("run-a"));
        taps.tell(9, &done, None, None);
        assert_eq!(
            *heard.lock().unwrap(),
            [
                (7, Some("run-a".into()), Some("u7".into())),
                (9, None, None)
            ]
        );
        assert_eq!(
            taps.of(7).len(),
            2,
            "the thread's own watcher and the one of every thread"
        );
        drop(all);
        taps.tell(9, &done, None, None);
        assert_eq!(heard.lock().unwrap().len(), 2, "dropped, it hears no more");
        drop(one);
        assert!(taps.by_thread.lock().unwrap().is_empty());
    }

    /// Two runs can stream into one thread at once: nothing holds a thread to one run (a turn sent while a Pilot
    /// answers in it, two senders that both found it idle), so their pieces interleave in the thread. Every piece a
    /// watcher gets carries the uid of the message it travels in, and the log carries the words under those uids.
    #[tokio::test]
    async fn two_runs_streaming_into_one_thread_stamp_the_messages_the_log_carries() {
        let dir = scratch("tap-two-runs");
        let TestApp { live, .. } = live_app(&dir, vec![]);
        let thread = live
            .store
            .lock()
            .unwrap()
            .create_thread("t", "claude", None)
            .unwrap();
        let seen: Arc<Mutex<Vec<Stamped>>> = Default::default();
        let into = seen.clone();
        let tap = live.taps.watch(
            thread,
            Arc::new(move |s: &Stamped| into.lock().unwrap().push(s.clone())),
        );
        let start = |run: &str| {
            let (tx, rx) = mpsc::channel(16);
            let run = PumpRun {
                run_id: run.into(),
                thread_id: thread,
                agent: "claude".into(),
                class: seq_usage::RunClass::ChatTurn,
            };
            (tx, live.pump_with_resume(run, rx, |_| true, |_| {}, None))
        };
        let (a, run_a) = start("run-a");
        let (b, run_b) = start("run-b");
        let text = |d: &str| AgentEvent::Text { delta: d.into() };
        let done = || AgentEvent::Done {
            summary: String::new(),
        };
        // One event at a time, each stored before the next is sent, so the runs' pieces interleave in the thread.
        for (tx, ev) in [
            (&a, text("Alpha ")),
            (&b, text("Beta ")),
            (&a, text("one.")),
            (&b, text("two.")),
            (&a, done()),
            (&b, done()),
        ] {
            let had = seen.lock().unwrap().len();
            tx.send(ev).await.unwrap();
            let mut waited = 0;
            while seen.lock().unwrap().len() == had {
                assert!(waited < 1000, "the event never reached the watcher");
                tokio::time::sleep(std::time::Duration::from_millis(5)).await;
                waited += 1;
            }
        }
        drop((a, b));
        run_a.await.unwrap().unwrap();
        run_b.await.unwrap().unwrap();
        drop(tap);
        let seen = seen.lock().unwrap().clone();
        let s = live.store.lock().unwrap();
        let device = s.mem_device().unwrap();
        // The log's text messages, by uid: what each says.
        let logged: Vec<(String, String)> = s
            .mem_ops_since(&device, 0)
            .unwrap()
            .into_iter()
            .filter(|o| o.kind == "msg")
            .filter_map(|o| {
                let m: Value = serde_json::from_str(&o.body).unwrap();
                match serde_json::from_str(m["body"].as_str()?).ok()? {
                    AgentEvent::Text { delta } => Some((o.uid, delta)),
                    _ => None,
                }
            })
            .collect();
        // What the watcher was told, by uid: the words of the pieces stamped with it.
        let mut told: Vec<(String, String)> = vec![];
        for e in &seen {
            let AgentEvent::Text { delta } = &e.ev else {
                continue;
            };
            let uid = e.uid.clone().expect("every piece carries a uid");
            match told.iter_mut().find(|(u, _)| *u == uid) {
                Some((_, words)) => words.push_str(delta),
                None => told.push((uid, delta.clone())),
            }
        }
        let sorted = |mut v: Vec<(String, String)>| {
            v.sort();
            v
        };
        assert_eq!(sorted(told), sorted(logged), "{seen:?}");
        drop(s);
        drop(live);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// A person's message written while a reply streams (a steer) ends the reply there. The pieces before it travel as
    /// one message under the uid their live events carried and the pieces after it as another, so a watcher matches
    /// every message the log brings.
    #[tokio::test]
    async fn a_message_written_mid_reply_leaves_every_stamp_matching_the_log() {
        let dir = scratch("tap-steer");
        let TestApp { live, .. } = live_app(&dir, vec![]);
        let thread = live
            .store
            .lock()
            .unwrap()
            .create_thread("t", "claude", None)
            .unwrap();
        let seen: Arc<Mutex<Vec<Stamped>>> = Default::default();
        let into = seen.clone();
        let tap = live.taps.watch(
            thread,
            Arc::new(move |s: &Stamped| into.lock().unwrap().push(s.clone())),
        );
        let text = |d: &str| AgentEvent::Text { delta: d.into() };
        let (tx, rx) = mpsc::channel(16);
        let run = live.pump(thread, "claude".into(), rx, |_| true, |_| {});
        for ev in [text("Reading "), text("it.")] {
            tx.send(ev).await.unwrap();
        }
        let mut waited = 0;
        while seen.lock().unwrap().len() < 2 {
            assert!(waited < 1000, "the pieces never reached the watcher");
            tokio::time::sleep(std::time::Duration::from_millis(5)).await;
            waited += 1;
        }
        live.store
            .lock()
            .unwrap()
            .add_message(thread, "user", "text", "use the v2 API instead")
            .unwrap();
        for ev in [
            text("Using "),
            text("v2."),
            AgentEvent::Done {
                summary: String::new(),
            },
        ] {
            tx.send(ev).await.unwrap();
        }
        drop(tx);
        run.await.unwrap().unwrap();
        drop(tap);
        let seen = seen.lock().unwrap().clone();
        let s = live.store.lock().unwrap();
        let device = s.mem_device().unwrap();
        let travelled: Vec<String> = s
            .mem_ops_since(&device, 0)
            .unwrap()
            .into_iter()
            .filter(|o| o.kind == "msg" && !o.body.contains("\"role\":\"user\""))
            .map(|o| o.uid)
            .collect();
        let mut stamped: Vec<String> = seen.iter().filter_map(|e| e.uid.clone()).collect();
        stamped.dedup();
        assert_eq!(stamped, travelled, "{seen:?}");
        assert_eq!(
            travelled.len(),
            3,
            "the reply before the message, the reply after it, the end"
        );
        drop(s);
        drop(live);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// The uid a batch of pieces carries is decided with its write, not read again per piece: a person's message that
    /// lands while the first piece is handed out (here, by the watcher itself) logs the reply, and the next piece still
    /// carries the uid the reply travels under.
    #[tokio::test]
    async fn a_batch_carries_the_uid_decided_with_its_write() {
        let dir = scratch("tap-batch");
        let TestApp { live, .. } = live_app(&dir, vec![]);
        let thread = live
            .store
            .lock()
            .unwrap()
            .create_thread("t", "claude", None)
            .unwrap();
        let seen: Arc<Mutex<Vec<Stamped>>> = Default::default();
        let into = seen.clone();
        let store = live.store.clone();
        let tap = live.taps.watch(
            thread,
            Arc::new(move |s: &Stamped| {
                let first = {
                    let mut seen = into.lock().unwrap();
                    seen.push(s.clone());
                    seen.len() == 1
                };
                if first {
                    store
                        .lock()
                        .unwrap()
                        .add_message(thread, "user", "text", "use the v2 API instead")
                        .unwrap();
                }
            }),
        );
        let text = |d: &str| AgentEvent::Text { delta: d.into() };
        let (tx, rx) = mpsc::channel(16);
        // Queued before the run reads them, so they are stored as one batch.
        for ev in [
            text("Reading "),
            text("it."),
            AgentEvent::Done {
                summary: String::new(),
            },
        ] {
            tx.send(ev).await.unwrap();
        }
        drop(tx);
        live.pump(thread, "claude".into(), rx, |_| true, |_| {})
            .await
            .unwrap()
            .unwrap();
        drop(tap);
        let seen = seen.lock().unwrap().clone();
        let s = live.store.lock().unwrap();
        let device = s.mem_device().unwrap();
        let reply: Vec<String> = s
            .mem_ops_since(&device, 0)
            .unwrap()
            .into_iter()
            .filter(|o| o.kind == "msg" && o.body.contains("\"role\":\"agent\",\"kind\":\"text\""))
            .map(|o| o.uid)
            .collect();
        assert_eq!(reply.len(), 1, "{reply:?}");
        assert_eq!(seen[0].uid.as_ref(), Some(&reply[0]), "{seen:?}");
        assert_eq!(seen[1].uid.as_ref(), Some(&reply[0]), "{seen:?}");
        drop(s);
        drop(live);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// A signed-in provider account in this test app's own accounts db (no credential is written).
    fn connect_provider(dir: &std::path::Path, provider: &str) {
        let accounts = seq_accounts::Accounts::open(dir.join("data"), dir.join("home")).unwrap();
        let account = accounts.add(provider, "Test", None, false).unwrap();
        accounts.set_signed_in(&account.id).unwrap();
    }

    /// A lead may name a model only on a provider that is connected now. An unconnected or unknown one is
    /// refused before a thread exists, with the connected choices named.
    #[tokio::test]
    async fn delegate_refuses_an_unconnected_provider_and_lists_the_connected_ones() {
        let dir = scratch("delegate-connected");
        connect_provider(&dir, "claude");
        let app = live_app(
            &dir,
            vec![
                ("claude", fake_bin("fake-claude")),
                ("codex", fake_bin("fake-codex")),
            ],
        );
        let live = &app.live;
        let dm = {
            let s = live.store.lock().unwrap();
            let mate: sequence_core::teammates::Teammate = serde_json::from_value(
                serde_json::json!({ "id": "lead", "name": "Lead", "agent": "claude" }),
            )
            .unwrap();
            s.put_teammate(&mate).unwrap();
            crate::dm::open(&s, &mate, None).unwrap()
        };
        live.runs.lock().unwrap().insert("dm-run".into(), dm);
        live.hub.set_run_mode("dm-run", Mode::Auto);
        let dm_caller = Caller {
            run_id: "dm-run".into(),
            depth: 0,
        };
        let h = AppHarness(live.clone());
        for agent in ["codex", "not-a-provider"] {
            let err = h
                .delegate(&dm_caller, &DelegateArgs::new(agent, "draw a tree"))
                .await
                .unwrap_err()
                .to_string();
            assert!(
                err.contains("is not connected") && err.contains("claude"),
                "{agent}: {err}"
            );
        }
        // The refusals made no thread: the DM is the only one.
        assert_eq!(live.store.lock().unwrap().threads().unwrap().len(), 1);
        // A coding thread's lead delegates as it always did: no signed-in account row ever refused it.
        let lead = live
            .store
            .lock()
            .unwrap()
            .create_thread("lead", "claude", None)
            .unwrap();
        live.runs.lock().unwrap().insert("lead-run".into(), lead);
        live.hub.set_run_mode("lead-run", Mode::Auto);
        let lead_caller = Caller {
            run_id: "lead-run".into(),
            depth: 0,
        };
        assert!(
            h.delegate(&lead_caller, &DelegateArgs::new("codex", "draw a tree"))
                .await
                .is_ok(),
            "a lead's delegate starts without an account row, as on main"
        );
        let id = h
            .delegate(
                &dm_caller,
                &DelegateArgs {
                    title: Some("tree drawing".into()),
                    model: Some("Sonnet 5.5".into()),
                    ..DelegateArgs::new("claude", "draw a tree")
                },
            )
            .await
            .unwrap();
        let done = h.await_task(&dm_caller, &id, 30_000).await.unwrap();
        assert_eq!(done.status, TaskStatus::Done, "{done:?}");
        let child = done.thread_id.unwrap();
        let child_row = live.store.lock().unwrap().thread(child).unwrap().unwrap();
        assert_eq!(child_row.title, "tree drawing");
        assert_eq!(done.model.as_deref(), Some("Sonnet 5.5"));
        let _ = std::fs::remove_dir_all(dir);
    }

    /// Nova closed while a Pilot waited on its sub-thread (Dec 2). Back up, its `await` said "unknown task": the id
    /// lived only in the closed process, so the Pilot started the same work again in a new thread. After a restart an id
    /// still answers from the store: a child that finished gives its own result, a linked computer's says its result
    /// was never confirmed. The new process's ids never repeat an old one, and another lead's thread does not answer.
    #[tokio::test]
    async fn a_task_id_answers_after_the_app_restarts() {
        let dir = scratch("await-restart");
        let app = live_app(&dir, vec![("claude", fake_bin("fake-claude"))]);
        let live = app.live.clone();
        let (lead, other) = {
            let s = live.store.lock().unwrap();
            let lead = s.create_thread("lead", "claude", None).unwrap();
            (lead, s.create_thread("other", "claude", None).unwrap())
        };
        let lead_run = |live: &Arc<Live>, run: &str, thread: i64| {
            live.runs.lock().unwrap().insert(run.into(), thread);
            live.hub.set_run_mode(run, Mode::Auto);
            Caller {
                run_id: run.into(),
                depth: 0,
            }
        };
        let caller = lead_run(&live, "lead-run", lead);
        let h = AppHarness(live.clone());
        let finished = h
            .delegate(
                &caller,
                &DelegateArgs {
                    title: Some("viewer page".into()),
                    ..DelegateArgs::new("claude", "make the viewer page")
                },
            )
            .await
            .unwrap();
        let before = h.await_task(&caller, &finished, 30_000).await.unwrap();
        assert_eq!(before.status, TaskStatus::Done, "{before:?}");
        // Two children still working when the app closed: one here, one on a linked computer.
        let (cut, remote) = {
            let s = live.store.lock().unwrap();
            let cut = s
                .create_thread_as("cut short", "claude", Some(lead), "chat", None)
                .unwrap();
            let said = json!({"type": "text", "delta": "Half the page is written."}).to_string();
            s.add_message(cut, "agent", "text", &said).unwrap();
            s.set_status(cut, "running").unwrap();
            let (_, remote) = s
                .create_remote_task(
                    "on the laptop",
                    "claude",
                    lead,
                    None,
                    "make it there",
                    "mate",
                )
                .unwrap();
            (cut, remote)
        };
        drop(h);

        // The app starts again on the same store; the person's Retry is a new run of the lead.
        let again = live_app_on(
            &dir,
            live.store.clone(),
            vec![("claude", fake_bin("fake-claude"))],
        )
        .live;
        let caller = lead_run(&again, "lead-run-2", lead);
        let h = AppHarness(again.clone());
        let after = h.await_task(&caller, &finished, 1_000).await;
        let after = after.unwrap_or_else(|e| panic!("{finished} after the restart: {e}"));
        assert_eq!(
            (after.status, &after.result, after.thread_id),
            (TaskStatus::Done, &before.result, before.thread_id),
            "the finished child's own result: {after:?}"
        );
        let unconfirmed = h.await_task(&caller, &remote, 1_000).await;
        let unconfirmed = unconfirmed.unwrap_or_else(|e| panic!("{remote} after the restart: {e}"));
        assert_eq!(unconfirmed.status, TaskStatus::Failed, "{unconfirmed:?}");
        assert!(
            unconfirmed.result.contains("result was confirmed")
                && !unconfirmed.result.contains("thread_message"),
            "it says why, and a linked computer's thread is not messaged: {unconfirmed:?}"
        );
        let cut_id = sequence_core::team::task_id(cut);
        let stopped = h.await_task(&caller, &cut_id, 1_000).await.unwrap();
        assert_eq!(stopped.status, TaskStatus::Failed, "{stopped:?}");
        for said in [
            "This run ended when the app closed.",
            "Half the page is written.",
            "thread_message",
        ] {
            assert!(
                stopped.result.contains(said),
                "why, its last words and how to go on: {stopped:?}"
            );
        }
        let stranger = lead_run(&again, "other-run", other);
        assert!(
            h.await_task(&stranger, &finished, 1_000).await.is_err(),
            "another lead's thread does not answer"
        );
        let fresh = h
            .delegate(&caller, &DelegateArgs::new("claude", "another page"))
            .await
            .unwrap();
        assert_ne!(
            fresh, finished,
            "a new process never hands out an id it handed out before"
        );
        let _ = std::fs::remove_dir_all(dir);
    }

    /// The linked computer finished the work the Pilot handed it (it made the page) while Nova closed and started again,
    /// so its result reached a task the restart had marked unknown and was dropped: the Pilot never saw the page. A late
    /// result naming the peer, chat, run and prompt the task was bound to settles it, and the lead's `await` reads it; one
    /// naming anything else still does not.
    #[tokio::test]
    async fn a_linked_computers_result_after_a_restart_settles_its_task() {
        let dir = scratch("remote-late");
        let app = live_app(&dir, vec![("claude", fake_bin("fake-claude"))]);
        let (lead, remote) = {
            let s = app.live.store.lock().unwrap();
            let lead = s.create_thread("lead", "claude", None).unwrap();
            let (_, remote) = s
                .create_remote_task("viewer page", "claude", lead, None, "make the page", "mate")
                .unwrap();
            assert!(s
                .bind_remote_task(&remote, "peer-a", "chat-a", "run-a", "message-a")
                .unwrap());
            (lead, remote)
        };
        let again = live_app_on(
            &dir,
            app.live.store.clone(),
            vec![("claude", fake_bin("fake-claude"))],
        )
        .live;
        let finished = PeerOutcome {
            kind: PeerOutcomeKind::Finished,
            reason: None,
        };
        let said = "Made the model-factory page.";
        let end = |peer: &str, message: &str| {
            again.end_remote(
                &remote, peer, "chat-a", "run-a", message, None, &finished, said,
            )
        };
        assert_eq!(
            end("peer-b", "message-a"),
            Ok(false),
            "another peer's result"
        );
        assert_eq!(
            end("peer-a", "message-b"),
            Ok(false),
            "another prompt's result"
        );
        assert_eq!(
            end("peer-a", "message-a"),
            Ok(true),
            "the bound run's own result"
        );
        assert_eq!(
            end("peer-a", "message-a"),
            Ok(true),
            "the same receipt again"
        );
        again.runs.lock().unwrap().insert("lead-run".into(), lead);
        let caller = Caller {
            run_id: "lead-run".into(),
            depth: 0,
        };
        let got = AppHarness(again.clone())
            .await_task(&caller, &remote, 1_000)
            .await
            .unwrap();
        assert_eq!(got.status, TaskStatus::Done, "{got:?}");
        assert!(got.result.contains(said), "{got:?}");
        let _ = std::fs::remove_dir_all(dir);
    }

    /// A Pilot on Codex started a coding thread naming no agent, and the thread ran Claude Code.
    /// Named no agent, the thread runs on the caller's own agent, model and effort, as its turn was opened.
    #[tokio::test]
    async fn a_delegate_naming_no_agent_runs_on_the_pilots_own_agent_and_model() {
        let dir = scratch("delegate-own-agent");
        connect_provider(&dir, "claude");
        connect_provider(&dir, "codex");
        let codex = fake_bin("fake-codex");
        let app = live_app(
            &dir,
            vec![
                ("claude", fake_bin("fake-claude")),
                ("codex", codex.clone()),
            ],
        );
        let live = &app.live;
        let dm = {
            let s = live.store.lock().unwrap();
            let mate: sequence_core::teammates::Teammate = serde_json::from_value(json!({
                "id": "nova", "name": "Nova", "agent": "codex", "model": "gpt-6-luna", "effort": "high"
            }))
            .unwrap();
            s.put_teammate(&mate).unwrap();
            crate::dm::open(&s, &mate, None).unwrap()
        };
        // The Pilot's turn opens as `start_turn` opens it: on its own agent, model and effort.
        let (pilot, run) =
            crate::teammates::direct_turn_in(&live.store.lock().unwrap(), "nova", Some(dm))
                .unwrap();
        live.hub.set_run_mode("dm-run", Mode::Auto);
        let mut opened = live
            .open_chat(&pilot.agent, codex, dm, "dm-run", run.args, None)
            .await
            .unwrap();
        let caller = Caller {
            run_id: "dm-run".into(),
            depth: 0,
        };
        let h = AppHarness(live.clone());
        let task = DelegateArgs::new("", "Start a coding thread for work on this computer");
        let id = h.delegate(&caller, &task).await.unwrap();
        let done = h.await_task(&caller, &id, 30_000).await.unwrap();
        assert_eq!(done.status, TaskStatus::Done, "{done:?}");
        let child = done.thread_id.unwrap();
        {
            let s = live.store.lock().unwrap();
            assert_eq!(s.thread(child).unwrap().unwrap().agent, "codex");
            assert_eq!(
                sequence_core::team::asked_of(&s, child),
                (Some("gpt-6-luna".into()), Some("high".into()))
            );
        }
        assert_eq!(done.model.as_deref(), Some("GPT-6 Luna"));
        // A model named alone runs on that model's own CLI.
        let task = DelegateArgs {
            model: Some("Haiku 5.5".into()),
            ..DelegateArgs::new("", "Summarize the diff")
        };
        let id = h.delegate(&caller, &task).await.unwrap();
        let done = h.await_task(&caller, &id, 30_000).await.unwrap();
        assert_eq!(done.status, TaskStatus::Done, "{done:?}");
        assert_eq!(
            (done.agent.as_deref(), done.model.as_deref()),
            (Some("claude"), Some("Haiku 5.5"))
        );
        opened.session.close().await;
        let _ = std::fs::remove_dir_all(dir);
    }

    /// PR 1259 review: revoking a scope mid-run (src/live/tests/rev1259.rs).
    mod rev1259;

    /// A guest's run and the channel's coding threads (src/live/tests/guest_threads.rs).
    mod guest_threads;

    /// A routine or brief on a teammate's DM thread, a peer's run and an unregistered run get no chat text from `workspace`.
    #[test]
    fn workspace_chats_and_search_need_the_persons_seat() {
        assert!(workspace_reads_chats("chats") && workspace_reads_chats("search"));
        assert!(workspace_reads_chats("read") && workspace_reads_chats("file"));
        assert!(!workspace_reads_chats("usage") && !workspace_reads_chats("control"));
        let (hub, _asks) = ApprovalHub::new(Mode::Ask);
        hub.set_run_mode("mine", Mode::Ask);
        hub.set_run_unattended("night");
        hub.set_run_peer("peer", Mode::Ask);
        assert!(own_seat(&hub, "mine", false));
        for r in ["night", "peer", "unregistered"] {
            assert!(!own_seat(&hub, r, false), "{r}");
        }
    }

    #[cfg(any(windows, target_os = "linux"))]
    #[tokio::test]
    async fn delegate_profile_is_refused_before_app_dispatch() {
        let dir = scratch("profile-refusal");
        let app = live_app(&dir, vec![]);
        let h = AppHarness(app.live.clone());
        let caller = Caller {
            run_id: "nobody".into(),
            depth: 0,
        };
        let task: DelegateArgs =
            serde_json::from_value(json!({"agent":"codex", "prompt":"hi", "profile":"reviewer"}))
                .unwrap();
        let error = h.delegate(&caller, &task).await.unwrap_err().to_string();
        assert!(
            error.contains("profile") && error.contains("unsupported"),
            "{error}"
        );
        let error = h
            .delegate(&caller, &DelegateArgs::new("codex", "hi"))
            .await
            .unwrap_err()
            .to_string();
        assert!(error.contains("no permission policy"), "{error}");
        let _ = std::fs::remove_dir_all(dir);
    }

    /// A delegated task's receiver used to live as long as the app. Past `TASKS_KEPT` the oldest settled ones leave; a
    /// running one, and the newest, stay.
    #[test]
    fn settled_tasks_are_evicted_past_the_cap_and_running_ones_stay() {
        let dir = scratch("tasks-evict");
        let app = live_app(&dir, vec![]);
        let live = &app.live;
        let running = live.register_task("t-running", 1, "codex", None);
        let mut senders = vec![];
        for i in 0..(TASKS_KEPT + 40) {
            let tx = live.register_task(&format!("t-{i}"), 1, "codex", None);
            tx.send_modify(|r| r.status = TaskStatus::Done);
            senders.push(tx);
        }
        // One more registration runs the eviction over the now-settled ones.
        live.register_task("t-last", 1, "codex", None);
        let tasks = live.tasks.lock().unwrap();
        assert!(tasks.len() <= TASKS_KEPT + 1, "{} kept", tasks.len());
        assert!(
            tasks.contains_key("t-running"),
            "a running task was evicted"
        );
        assert!(tasks.contains_key("t-last"), "the newest task was evicted");
        assert!(!tasks.contains_key("t-0"), "the oldest settled task stayed");
        drop(tasks);
        assert_eq!(
            live.task_order.lock().unwrap().len(),
            live.tasks.lock().unwrap().len()
        );
        drop(running);
        let _ = std::fs::remove_dir_all(dir);
    }

    /// `workspace` chats and search refuse an unregistered, unattended or peer run through the harness, and a delegate or
    /// resume from an unregistered run is refused, so its child cannot be the person's seat.
    #[cfg(any(windows, target_os = "linux"))]
    #[tokio::test]
    async fn the_workspace_tool_and_delegation_refuse_a_run_without_a_seat() {
        let dir = scratch("run-workspace-gate");
        let app = live_app(&dir, vec![]);
        let live = &app.live;
        let thread = live
            .store
            .lock()
            .unwrap()
            .create_thread("t", "codex", None)
            .unwrap();
        let h = AppHarness(live.clone());
        live.hub.set_run_unattended("night");
        for run in ["night", "nobody"] {
            live.runs.lock().unwrap().insert(run.into(), thread);
            let caller = Caller {
                run_id: run.into(),
                depth: 0,
            };
            for action in ["chats", "search", "read", "file"] {
                let args = seq_mcp::WorkspaceArgs {
                    action: action.into(),
                    query: Some("x".into()),
                    ..Default::default()
                };
                let e = h.workspace(&caller, &args).await.unwrap_err().to_string();
                assert!(
                    e.contains("chats reads the person's chats"),
                    "{run} {action}: {e}"
                );
            }
        }
        let nobody = Caller {
            run_id: "nobody".into(),
            depth: 0,
        };
        let task = DelegateArgs {
            agent: "codex".into(),
            prompt: "p".into(),
            ..Default::default()
        };
        let e = h.delegate(&nobody, &task).await.unwrap_err().to_string();
        assert!(e.contains("no permission policy"), "{e}");
    }

    /// A run's harness thread tools act in the run's own thread, whose steps already show each call, so
    /// the scope says so and the tools leave no second row; a group member's run acts in its channel, where its steps
    /// do not show, so the row stays there.
    #[tokio::test]
    async fn a_runs_thread_tools_know_when_its_steps_show_in_their_thread() {
        let dir = scratch("steps-here");
        let app = live_app(&dir, vec![]);
        let live = &app.live;
        let (dm, member) = {
            let s = live.store.lock().unwrap();
            let dm = s.create_thread("t", "claude", None).unwrap();
            let channel = s.create_thread("c", "claude", None).unwrap();
            let member = s
                .create_thread_as("m", "claude", Some(channel), "member", None)
                .unwrap();
            (dm, member)
        };
        let here = |thread: i64| {
            let (launches, _) = live.connector_launches("claude", thread, "run-t", 0, None);
            let l = launches
                .iter()
                .find(|l| l.name == sequence_core::threadtools::SERVER)
                .expect("the thread's own tools");
            l.env
                .iter()
                .any(|(k, v)| k == "SEQUENCE_THREAD_STEPS_HERE" && v == "1")
        };
        assert!(here(dm), "a DM run's steps show in the DM");
        assert!(!here(member), "a member run acts in its channel");
    }

    /// Gmail and Drive reach Pilots through the agent's own connectors. A row an older build installed for one of them
    /// runs a server that exits at once (it wants credential files Nova never writes), so no run starts it; any other
    /// row still starts, one that only shares the name too.
    #[tokio::test]
    async fn a_run_starts_no_server_for_a_service_that_comes_through_the_agent() {
        let dir = scratch("through-agent-no-launch");
        let app = live_app(&dir, vec![]);
        let live = &app.live;
        let row = |id: &str, catalog: Option<&str>| {
            let mut v = json!({"id": format!("c-{id}"), "name": id, "server": format!("seqc_{id}"),
                "kind": "stdio", "command": "npx", "args": ["-y", id], "providers": {"claude": true},
                "created_at": 0});
            if let Some(k) = catalog {
                v["catalog"] = json!(k);
            }
            serde_json::from_value::<sequence_core::connectors::Connector>(v).unwrap()
        };
        let thread = {
            let s = live.store.lock().unwrap();
            for c in [
                row("gmail", Some("gmail")),
                row("drive", Some("drive")),
                row("notion", Some("notion")),
                row("mymail", None),
            ] {
                s.put_connector(&c).unwrap();
            }
            s.create_thread("t", "claude", None).unwrap()
        };
        let (got, _) = live.connector_launches("claude", thread, "run-t", 0, None);
        let names: Vec<&str> = got
            .iter()
            .map(|l| l.name.as_str())
            .filter(|n| n.starts_with("seqc_"))
            .collect();
        assert_eq!(names, ["seqc_mymail", "seqc_notion"]);
    }

    /// `tools_enabled` in `app_settings` filters connectors for a run and syncs built-in `browser`/`computer` switches
    /// into `tools.json` when `settings_changed` fires.
    #[tokio::test]
    async fn app_settings_tools_enabled_filters_connectors_and_syncs_builtin_switches() {
        let dir = scratch("settings-tools-enabled");
        let app = live_app(&dir, vec![]);
        let live = &app.live;
        let row = json!({
            "id": "c-gh",
            "name": "GitHub",
            "server": "seqc_gh",
            "kind": "stdio",
            "command": "npx",
            "args": ["gh"],
            "providers": {"claude": true},
            "created_at": 0
        });
        let c: sequence_core::connectors::Connector = serde_json::from_value(row).unwrap();
        let thread = {
            let s = live.store.lock().unwrap();
            s.put_connector(&c).unwrap();
            s.create_thread("t", "claude", None).unwrap()
        };
        let (before, _) = live.connector_launches("claude", thread, "run-t", 0, None);
        assert!(before.iter().any(|l| l.name == "seqc_gh"));
        live.store
            .lock()
            .unwrap()
            .app_settings_set(
                None,
                &json!({"tools_enabled": {"c-gh": false, "browser": true}}),
            )
            .unwrap();
        let (after, _) = live.connector_launches("claude", thread, "run-t", 0, None);
        assert!(!after.iter().any(|l| l.name == "seqc_gh"));

        live.runs.lock().unwrap().insert("run-t".into(), thread);
        live.hub.set_run_mode("run-t", Mode::Auto);
        let h = AppHarness(live.clone());
        h.settings_changed(
            &Caller {
                run_id: "run-t".into(),
                depth: 0,
            },
            None,
        )
        .await
        .unwrap();
        assert!(live.tool_switches().browser);
    }

    /// An agent's `settings_change` writes the settings from `seqd mcp thread`'s own store, so the app hears of it from
    /// the harness and the Settings pages reread (`settings://changed`, as the store's hook says it). A run the app does
    /// not know is refused and tells nothing.
    #[tokio::test]
    async fn an_agents_settings_change_reaches_the_settings_pages() {
        let dir = scratch("settings-told");
        let app = live_app(&dir, vec![]);
        let heard: Arc<Mutex<Vec<Value>>> = Arc::default();
        let seen = heard.clone();
        app.heard
            .listen_any("settings://changed", move |v| seen.lock().unwrap().push(v));
        let thread = app
            .live
            .store
            .lock()
            .unwrap()
            .create_thread("t", "claude", None)
            .unwrap();
        app.live.runs.lock().unwrap().insert("run-s".into(), thread);
        let h = AppHarness(app.live.clone());
        let caller = |r: &str| Caller {
            run_id: r.into(),
            depth: 0,
        };
        h.settings_changed(&caller("run-s"), None).await.unwrap();
        h.settings_changed(&caller("run-s"), Some("ws-1"))
            .await
            .unwrap();
        assert!(h.settings_changed(&caller("nobody"), None).await.is_err());
        assert_eq!(
            *heard.lock().unwrap(),
            [
                json!({"kind": "settings", "workspace": null}),
                json!({"kind": "settings", "workspace": "ws-1"})
            ]
        );
        let _ = std::fs::remove_dir_all(dir);
    }

    /// A loopback MCP server that answers every POST 401 with a challenge.
    async fn always_401() -> String {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        let l = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("http://{}/mcp", l.local_addr().unwrap());
        tokio::spawn(async move {
            loop {
                let (mut s, _) = l.accept().await.unwrap();
                tokio::spawn(async move {
                    let mut buf = vec![0u8; 8192];
                    let _ = s.read(&mut buf).await;
                    let h =
                        r#"Bearer resource_metadata="https://mcp.example.test/m", scope="read""#;
                    let out = format!("HTTP/1.1 401 Unauthorized\r\nWWW-Authenticate: {h}\r\nContent-Length: 0\r\nConnection: close\r\n\r\n");
                    let _ = s.write_all(out.as_bytes()).await;
                });
            }
        });
        url
    }

    /// Deferred auth: a connector call whose server answers 401 leaves the agent an isError result in the app's own
    /// words (try again once it is connected), never an exception, and the run gets one Connect card — its `data` names
    /// the registry row and carries no link. A retry while it is still unsigned is refused the same way, posting no
    /// second card; a run the app does not know gets the plain error and no card.
    #[tokio::test]
    async fn a_connector_401_posts_one_connect_card_and_refuses_the_call() {
        let dir = scratch("conn-401-card");
        std::env::set_var(seq_vault::DEBUG_PROFILE_VAR, dir.join("profile"));
        let app = live_app(&dir, vec![]);
        let mut c: sequence_core::connectors::Connector = serde_json::from_value(json!({
            "id":"slack","name":"Slack","server":"seqc_slack","kind":"http","url":always_401().await,"created_at":0,
            "grants":["read","draft","write","send"]
        }))
        .unwrap();
        c.never_ask_sends = true;
        app.live.store.lock().unwrap().put_connector(&c).unwrap();
        app.live.hub.set_run_mode("r401", Mode::Ask);
        let (tx, mut rx) = tokio::sync::mpsc::channel(16);
        app.live.hub.attach("r401", tx);
        let h = AppHarness(app.live.clone());
        let caller = Caller {
            run_id: "r401".into(),
            depth: 0,
        };
        let call = json!({"jsonrpc":"2.0","id":5,"method":"tools/call","params":{"name":"send_email","arguments":{"to":"a@b.c"}}});

        let got = tokio::time::timeout(
            std::time::Duration::from_secs(10),
            h.connector_http(&caller, "slack", "sess", call.clone()),
        )
        .await
        .expect("the call answered, asking nothing")
        .unwrap();
        assert_eq!(got[0]["result"]["isError"], true, "{got:?}");
        let text = got[0]["result"]["content"][0]["text"].as_str().unwrap();
        assert!(text.contains("Slack") && text.contains("sign-in"), "{text}");
        match rx.try_recv() {
            Ok(sequence_core::event::AgentEvent::Widget { kind, data }) => {
                assert_eq!(kind, sequence_core::connectors::CONNECT_KIND);
                assert_eq!(
                    (data["connector"].as_str(), data["name"].as_str()),
                    (Some("slack"), Some("Slack"))
                );
                assert!(data.get("url").is_none(), "the card carries no link");
            }
            other => panic!("the run's one card: {other:?}"),
        }

        let got = tokio::time::timeout(
            std::time::Duration::from_secs(10),
            h.connector_http(&caller, "slack", "sess", call),
        )
        .await
        .expect("the retry answered, asking nothing")
        .unwrap();
        assert_eq!(got[0]["result"]["isError"], true);
        assert!(
            rx.try_recv().is_err(),
            "no second card while still unsigned"
        );

        let nobody = Caller {
            run_id: "".into(),
            depth: 0,
        };
        assert!(
            tokio::time::timeout(
                std::time::Duration::from_secs(10),
                h.connector_http(
                    &nobody,
                    "slack",
                    "sess",
                    json!({"jsonrpc":"2.0","id":6,"method":"tools/list"})
                )
            )
            .await
            .expect("the unknown run’s call answered")
            .is_err(),
            "a wrapper without a run: the plain error"
        );
        let _ = std::fs::remove_dir_all(dir);
    }

    /// A loopback MCP server that counts the tool calls it gets and answers each "made N". The first call titled
    /// "hang" is counted and never answered.
    async fn counting_mcp() -> (String, Arc<std::sync::atomic::AtomicUsize>) {
        use std::sync::atomic::Ordering::SeqCst;
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        let l = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("http://{}/mcp", l.local_addr().unwrap());
        let calls = Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let (count, hung) = (
            calls.clone(),
            Arc::new(std::sync::atomic::AtomicBool::new(false)),
        );
        tokio::spawn(async move {
            loop {
                let (mut s, _) = l.accept().await.unwrap();
                let (count, hung) = (count.clone(), hung.clone());
                tokio::spawn(async move {
                    let mut buf = vec![];
                    let body: Value = loop {
                        let mut part = [0u8; 4096];
                        let n = s.read(&mut part).await.unwrap_or(0);
                        buf.extend_from_slice(&part[..n]);
                        let text = String::from_utf8_lossy(&buf);
                        let json = text.split_once("\r\n\r\n").map(|(_, b)| b);
                        match json.and_then(|b| crate::json_from_str(b).ok()) {
                            Some(v) => break v,
                            None if n == 0 => return,
                            None => {}
                        }
                    };
                    let made = count.fetch_add(1, SeqCst) + 1;
                    if body["params"]["arguments"]["title"] == "hang" && !hung.swap(true, SeqCst) {
                        return std::future::pending().await;
                    }
                    let out = json!({"jsonrpc": "2.0", "id": body["id"], "result": {"content": [{"type": "text", "text": format!("made {made}")}]}}).to_string();
                    let head =
                        "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nConnection: close";
                    let out = format!("{head}\r\nContent-Length: {}\r\n\r\n{out}", out.len());
                    let _ = s.write_all(out.as_bytes()).await;
                });
            }
        });
        (url, calls)
    }

    /// System design slice 8: the agent still has a page in front of it in the chat's next turn, so what a turn read
    /// from outside holds the first call that acts outside in a later turn of that chat, until the person says yes to
    /// one. Another chat is not held, and a run dropped twice keeps what it read.
    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn what_a_turn_read_from_outside_holds_the_chats_next_turn() {
        use sequence_core::approval::{rule_key, Decision};
        let dir = scratch("read-outside");
        let app = live_app(&dir, vec![]);
        let (live, hub) = (app.live.clone(), app.live.hub.clone());
        let page = || ("WebFetch", json!({"url": "https://example.com/planted"}));
        let deploy = || ("Bash", json!({"command": "make deploy"}));
        for (tool, input) in [page(), deploy()] {
            hub.add_always(rule_key(tool, &input));
        }
        let (tx, rx) = tokio::sync::mpsc::channel(64);
        let rx = Arc::new(tokio::sync::Mutex::new(rx));
        let thread = |title: &str| {
            let s = live.store.lock().unwrap();
            s.create_thread(title, "claude", None).unwrap()
        };
        let (chat, other) = (thread("chat"), thread("other"));
        // One call of a new turn of `thread`, then the turn ends: the label of the question it raised, if any.
        let turn = |run: &'static str,
                    thread: i64,
                    call: (&'static str, Value),
                    answer: Decision| {
            assert!(live.activate_run(run, thread));
            hub.set_run_mode(run, Mode::Auto);
            hub.attach(run, tx.clone());
            let (h, live, rx) = (hub.clone(), live.clone(), rx.clone());
            async move {
                let mut rx = rx.lock().await;
                while rx.try_recv().is_ok() {}
                let mut made = tokio::spawn(async move { h.request(run, call.0, call.1).await });
                let label = loop {
                    tokio::select! {
                        d = &mut made => {
                            assert_eq!(d.unwrap(), Decision::Allow);
                            break None;
                        }
                        ev = rx.recv() => if let Some(AgentEvent::Approval { id, label, .. }) = ev {
                            assert!(live.hub.respond(&id, answer));
                            made.await.unwrap();
                            break Some(label);
                        },
                    }
                };
                live.close_run(run);
                live.close_run(run);
                label
            }
        };
        assert_eq!(
            turn("c0", chat, deploy(), Decision::Deny).await,
            None,
            "control"
        );
        assert_eq!(turn("c1", chat, page(), Decision::Deny).await, None);
        assert_eq!(turn("o1", other, deploy(), Decision::Deny).await, None);
        let held = turn("c2", chat, deploy(), Decision::Deny)
            .await
            .expect("held");
        assert!(held.ends_with("so a yes covers this call only"), "{held}");
        assert!(turn("c3", chat, deploy(), Decision::Allow).await.is_some());
        assert_eq!(turn("c4", chat, deploy(), Decision::Deny).await, None);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// System design slice 7. A turn made an issue and was cut before it ended: the next turn's same call gets the
    /// stored answer and the server is not called, once (asked for again on purpose, it is done). A turn cut while
    /// the call was out left no answer: the next turn's same call is held for the person, in a run whose rule would
    /// let it through, and it is sent again only on their yes.
    #[tokio::test]
    async fn an_outside_action_a_cut_turn_took_is_not_done_again_unasked() {
        use sequence_core::approval::Decision;
        use std::sync::atomic::Ordering::SeqCst;
        let dir = scratch("steps");
        std::env::set_var(seq_vault::DEBUG_PROFILE_VAR, dir.join("profile"));
        let app = live_app(&dir, vec![]);
        let (url, calls) = counting_mcp().await;
        let c: sequence_core::connectors::Connector = serde_json::from_value(json!({
            "id":"linear","name":"Linear","server":"seqc_linear","kind":"http","url":url,"created_at":0,
            "grants":["read","draft","write","send"],"tool_scopes":{"list_issues":"read"}
        }))
        .unwrap();
        app.live.store.lock().unwrap().put_connector(&c).unwrap();
        for scope in ["read", "write"] {
            let rule = format!("connector:linear:{scope}");
            app.live.hub.add_always(rule);
        }
        let h = AppHarness(app.live.clone());
        let (tx, mut rx) = tokio::sync::mpsc::channel(64);
        let turn = |run: &str, thread: i64| {
            app.live.runs.lock().unwrap().insert(run.into(), thread);
            app.live.hub.set_run_mode(run, Mode::Auto);
            app.live.hub.attach(run, tx.clone());
            Caller {
                run_id: run.into(),
                depth: 0,
            }
        };
        let thread = |title: &str| {
            let s = app.live.store.lock().unwrap();
            s.create_thread(title, "claude", None).unwrap()
        };
        let call = |id: u32, tool: &str, title: &str| json!({"jsonrpc":"2.0","id":id,"method":"tools/call","params":{"name":tool,"arguments":{"title":title}}});
        let within = std::time::Duration::from_secs(10);

        let done = thread("done");
        let (one, two) = (turn("d-1", done), turn("d-2", done));
        let sent = |caller: &Caller, id: u32, tool: &str, title: &str| {
            let (h, caller, msg) = (&h, caller.clone(), call(id, tool, title));
            async move {
                let asked = h.connector_http(&caller, "linear", "s", msg);
                let got = tokio::time::timeout(within, asked).await;
                let got = got.expect("answered, asking nothing").unwrap();
                let said = got[0]["result"]["content"][0]["text"].as_str();
                (said.unwrap().to_string(), got[0]["id"].clone())
            }
        };
        let made = |n: usize, id: u32| (format!("made {n}"), json!(id));
        assert_eq!(sent(&one, 1, "create_issue", "x").await, made(1, 1));
        assert_eq!(sent(&one, 2, "list_issues", "x").await, made(2, 2));
        // Other arguments are another action; the same ones get the stored answer and the server is not called.
        assert_eq!(sent(&two, 9, "create_issue", "y").await, made(3, 9));
        assert_eq!(sent(&two, 10, "create_issue", "x").await, made(1, 10));
        assert_eq!(calls.load(SeqCst), 3, "the server was not called again");
        // A read is done again, and so is the same action asked for a second time in this turn.
        assert_eq!(sent(&two, 11, "list_issues", "x").await, made(4, 11));
        assert_eq!(sent(&two, 12, "create_issue", "x").await, made(5, 12));

        let cut = thread("cut");
        let first = turn("c-1", cut);
        let asked = h.connector_http(&first, "linear", "s", call(1, "create_issue", "hang"));
        let brief = std::time::Duration::from_millis(500);
        assert!(tokio::time::timeout(brief, asked).await.is_err());
        assert_eq!(calls.load(SeqCst), 6, "the call went out, the turn was cut");
        for (run, answer, sent) in [("c-2", Decision::Deny, 6), ("c-3", Decision::Allow, 7)] {
            let caller = turn(run, cut);
            while rx.try_recv().is_ok() {}
            let asked = h.connector_http(&caller, "linear", "s", call(2, "create_issue", "hang"));
            tokio::pin!(asked);
            let label = loop {
                tokio::select! {
                    got = &mut asked => panic!("{run}: sent again unasked: {got:?}"),
                    ev = rx.recv() => if let Some(AgentEvent::Approval { id, label, .. }) = ev {
                        assert!(app.live.hub.respond(&id, answer));
                        break label;
                    },
                }
            };
            assert!(label.contains("it may already have happened"), "{label}");
            let got = tokio::time::timeout(within, asked).await.unwrap().unwrap();
            assert_eq!(calls.load(SeqCst), sent, "{run}: {got:?}");
        }
        // A stdio connector's wrapper asks here and calls its server itself, so no answer is stored: a repeat is held.
        use sequence_core::connectors as cx;
        let wrapped = thread("stdio");
        let input = cx::approval_input("linear", "Linear", "create_issue", &json!({"title": "w"}));
        let (first, next) = (turn("s-1", wrapped), turn("s-2", wrapped));
        let asked = h.approve_why(&first, cx::APPROVAL_TOOL, &input);
        let (d, _) = tokio::time::timeout(within, asked).await.unwrap();
        assert_eq!(d, Decision::Allow);
        while rx.try_recv().is_ok() {}
        let asked = h.approve_why(&next, cx::APPROVAL_TOOL, &input);
        tokio::pin!(asked);
        loop {
            tokio::select! {
                got = &mut asked => panic!("allowed again unasked: {got:?}"),
                ev = rx.recv() => if matches!(ev, Some(AgentEvent::Approval { .. })) { break },
            }
        }
        let _ = std::fs::remove_dir_all(dir);
    }

    /// System design slice 7: the app's handoff is a step of the caller's turn, so the next turn's same handoff after a
    /// cut is the one already sent.
    #[tokio::test]
    async fn the_next_turns_same_handoff_is_not_sent_again() {
        let dir = scratch("handoff-step");
        let app = live_app(&dir, vec![]);
        let (lead, side) = {
            let s = app.live.store.lock().unwrap();
            let lead = s.create_thread("Lead", "claude", None).unwrap();
            let side = s.create_thread_as("Builder", "codex", Some(lead), "chat", None);
            (lead, side.unwrap())
        };
        let h = AppHarness(app.live.clone());
        let mut ids = vec![];
        for run in ["h-1", "h-2"] {
            app.live.runs.lock().unwrap().insert(run.into(), lead);
            let caller = Caller {
                run_id: run.into(),
                depth: 0,
            };
            ids.push(h.handoff(&caller, side, "", "build it").await.unwrap());
        }
        assert_eq!(ids[0], ids[1]);
        let _ = std::fs::remove_dir_all(dir);
    }

    /// A child of a run the hub has no policy for gets none either: it is nobody's seat.
    #[test]
    fn a_child_of_an_unregistered_run_is_nobodys_seat() {
        let (hub, _asks) = ApprovalHub::new(Mode::Ask);
        hub.inherit_run("no-such-run", "kid");
        assert!(!hub.has_policy("kid"));
        assert!(!own_seat(&hub, "kid", false));
        assert_eq!(chat_access(&hub, "kid", false), ChatAccess::Blocked);
    }

    /// A run the hub has no policy for is nobody's seat: it reads no chats (fail closed), and its memory reads are shown.
    #[test]
    fn a_run_without_a_policy_reads_no_chats() {
        let (hub, _asks) = ApprovalHub::new(Mode::Ask);
        assert_eq!(
            chat_access(&hub, "unregistered", false),
            ChatAccess::Blocked
        );
        assert!(!own_seat(&hub, "unregistered", false));
        assert!(!reads_chats(&hub, "unregistered", false));
        assert!(!hub.has_policy("unregistered"));
        hub.set_run_mode("mine", Mode::Ask);
        assert_eq!(chat_access(&hub, "mine", false), ChatAccess::All);
    }

    /// Ticket 80: `chats` is the person's own, in their own chat. A run the person here started is that seat; a peer's
    /// prompt, a side thread a peer's run started, a run nobody here asked (a routine, an approved proposal, held) and a
    /// teammate's direct message (it has `workspace`) are not.
    #[test]
    fn only_the_persons_own_seat_reads_their_chats() {
        let (hub, _asks) = ApprovalHub::new(Mode::Ask);
        hub.set_run_mode("mine", Mode::Auto);
        assert!(own_seat(&hub, "mine", false));
        assert!(!own_seat(&hub, "mine", true), "a DM");
        hub.set_run_peer("peer", Mode::Auto);
        assert!(!own_seat(&hub, "peer", false));
        hub.inherit_run("peer", "peer-child");
        assert!(!own_seat(&hub, "peer-child", false));
        hub.set_run_unattended("night");
        assert!(!own_seat(&hub, "night", false));
        hub.set_run_held("approved", 1_000);
        assert!(!own_seat(&hub, "approved", false));
        hub.inherit_run("mine", "mine-child");
        assert!(own_seat(&hub, "mine-child", false));
    }

    /// Ticket 80's decision, per run class: the person's own seat reads every chat; a bot they set up reads by default
    /// but scoped; a routine, a walk-away brief and any other held run (no one present) read none, and asking for a scope
    /// does not change that; a peer's run (and its children) and a teammate's direct message read none either.
    #[test]
    fn chat_reads_follow_the_run_class() {
        let (hub, _asks) = ApprovalHub::new(Mode::Ask);
        hub.set_run_mode("mine", Mode::Ask);
        hub.set_run_declining("bot", Mode::Auto);
        hub.set_run_held_with_mode("brief", 1_000, Mode::Auto);
        hub.set_run_held("held", 1_000);
        hub.set_run_unattended("night");
        hub.set_run_peer("peer", Mode::Auto);
        hub.inherit_run("peer", "peer-child");
        hub.inherit_run("bot", "bot-child");
        let access = |run, dm| chat_access(&hub, run, dm);
        assert_eq!(access("mine", false), ChatAccess::All);
        assert_eq!(access("bot", false), ChatAccess::Scoped, "a bot by default");
        assert_eq!(access("bot-child", false), ChatAccess::Scoped);
        for run in ["brief", "held", "night", "peer", "peer-child"] {
            assert_eq!(access(run, false), ChatAccess::Blocked, "{run}");
            assert!(!reads_chats(&hub, run, false), "{run}");
        }
        assert_eq!(access("mine", true), ChatAccess::Blocked, "a DM");
        assert_eq!(access("bot", true), ChatAccess::Blocked, "a DM");
        // A scope given to a run that may not read does not let it.
        let scope = sequence_core::mychats::ChatScope::Thread(1);
        for run in ["brief", "held", "night", "peer"] {
            hub.allow_chat_reads(run, scope.clone());
            assert_eq!(
                access(run, false),
                ChatAccess::Blocked,
                "{run} with a scope"
            );
        }
    }

    /// Every read of the person's chats or memory is logged; a run nobody watches also gets a step in its chat, the person's
    /// own seat does not (it would only add noise to their own chat). The step says whether the read worked.
    #[tokio::test]
    async fn an_audited_read_is_a_step_for_a_run_nobody_watches_only() {
        let (hub, _asks) = ApprovalHub::new(Mode::Ask);
        let (tx, mut rx) = mpsc::channel(8);
        hub.attach("bot", tx);
        audit_read(
            &hub,
            "bot",
            "Read chats",
            "list (Thread(1))".into(),
            true,
            true,
        )
        .await;
        audit_read(&hub, "bot", "Read chats", "read chat 9".into(), false, true).await;
        audit_read(&hub, "bot", "Read memory", "search".into(), true, false).await;
        let mut steps = vec![];
        while let Ok(ev) = rx.try_recv() {
            match ev {
                AgentEvent::Step {
                    label,
                    target,
                    status,
                    ..
                } => steps.push((label, target, status)),
                other => panic!("{other:?}"),
            }
        }
        assert_eq!(steps.len(), 2, "{steps:?}");
        assert_eq!(steps[0].0, "Read chats");
        assert!(steps[0].1.contains("Thread(1)"));
        assert_eq!(steps[0].2, sequence_core::StepStatus::Done);
        assert_eq!(steps[1].2, sequence_core::StepStatus::Failed);
    }

    /// The harness lists `chats` to a bot's chat, a brief and a normal chat alike (the bot's answer was "no memory tool").
    #[cfg(any(windows, target_os = "linux"))]
    #[tokio::test]
    async fn the_harness_lists_chats_to_a_bot_chat_a_brief_and_a_normal_chat() {
        let dir = scratch("run-caps-chats");
        let app = live_app(&dir, vec![]);
        let live = &app.live;
        let thread = live
            .store
            .lock()
            .unwrap()
            .create_thread("t", "codex", None)
            .unwrap();
        let h = AppHarness(live.clone());
        live.hub.set_run_declining("caps-bot", Mode::Auto);
        live.hub
            .set_run_held_with_mode("caps-brief", 1_000, Mode::Auto);
        live.hub.set_run_unattended("caps-routine");
        live.hub.set_run_mode("caps-chat", Mode::Ask);
        live.hub.set_run_peer("caps-peer", Mode::Ask);
        for run in [
            "caps-bot",
            "caps-brief",
            "caps-routine",
            "caps-chat",
            "caps-peer",
        ] {
            live.runs.lock().unwrap().insert(run.into(), thread);
        }
        let at = |run: &str| Caller {
            run_id: run.into(),
            depth: 0,
        };
        let list = || seq_mcp::ChatsArgs {
            action: "list".into(),
            ..Default::default()
        };
        // Ticket 80: a routine's or a brief's run reads nothing, whatever the caps say; a bot's and the person's own do.
        for run in ["caps-brief", "caps-routine"] {
            assert!(!h.caps(&at(run)).await.chats, "{run}");
            assert!(h.chats(&at(run), &list()).await.is_err(), "{run} refused");
        }
        for run in ["caps-bot", "caps-chat"] {
            assert!(h.caps(&at(run)).await.chats, "{run}");
            assert!(h.chats(&at(run), &list()).await.is_ok(), "{run}");
        }
        assert!(!h.caps(&at("caps-peer")).await.chats);
        assert!(h.chats(&at("caps-peer"), &list()).await.is_err());
        // A bot is scoped to the chat it was started in (security review of ticket 134): another chat is refused, the
        // person's own seat reads it, and each of the bot's reads is logged as a step on its run.
        let other = live
            .store
            .lock()
            .unwrap()
            .create_thread("elsewhere", "claude", None)
            .unwrap();
        let read = |id| seq_mcp::ChatsArgs {
            action: "read".into(),
            chat_id: Some(id),
            ..Default::default()
        };
        let (events, mut seen) = mpsc::channel(16);
        live.hub.attach("caps-bot", events);
        assert!(h.chats(&at("caps-bot"), &read(other)).await.is_err());
        assert!(h.chats(&at("caps-bot"), &read(thread)).await.is_ok());
        assert!(h.chats(&at("caps-chat"), &read(other)).await.is_ok());
        let mut steps = vec![];
        while let Ok(ev) = seen.try_recv() {
            if let AgentEvent::Step { label, status, .. } = ev {
                steps.push((label, status));
            }
        }
        assert_eq!(
            steps.len(),
            2,
            "the bot's two reads, none for the person: {steps:?}"
        );
        assert!(steps.iter().all(|(l, _)| l == "Read chats"));
        assert_eq!(steps[0].1, sequence_core::StepStatus::Failed);
        assert_eq!(steps[1].1, sequence_core::StepStatus::Done);
        let _ = std::fs::remove_dir_all(dir);
    }

    /// T-189: a Skip chat with an Ask reviewer and a builder that sets nothing: the reviewer's run asks, the builder's stays Skip,
    /// and a setup that is looser than the chat (or a held run) changes nothing.
    #[test]
    fn a_teammates_approval_lowers_a_skip_chat_and_never_raises_it() {
        let (hub, _asks) = ApprovalHub::new(Mode::Ask);
        for r in ["reviewer", "builder", "loose", "held"] {
            hub.set_run_mode(r, Mode::Skip);
        }
        hub.set_run_mode("ask-chat", Mode::Ask);
        hub.set_run_held("held", 1_000);
        super::clamp_to_setup(&hub, "reviewer", Some(Mode::Ask));
        super::clamp_to_setup(&hub, "builder", None);
        super::clamp_to_setup(&hub, "loose", Some(Mode::Skip));
        super::clamp_to_setup(&hub, "ask-chat", Some(Mode::Skip));
        super::clamp_to_setup(&hub, "held", Some(Mode::Auto));
        assert_eq!(hub.run_mode("reviewer"), Mode::Ask);
        assert_eq!(hub.run_mode("builder"), Mode::Skip);
        assert_eq!(hub.run_mode("loose"), Mode::Skip);
        assert_eq!(hub.run_mode("ask-chat"), Mode::Ask);
        assert!(hub.is_unattended("held"));
    }

    /// A setup's list leaving out `computer` stops even a harmless action.
    #[tokio::test]
    async fn the_computer_tool_honours_the_setup_list_for_harmless_actions() {
        use crate::computer::fake::{win, FakeScreen};
        use crate::computer::Computer;
        let screen = FakeScreen::with(vec![win(7, "notepad.exe", 0, 0, 800, 600)]);
        let dir = std::env::temp_dir().join(format!("seq-live-cu-list-{}", std::process::id()));
        let c = Computer::new(screen, Vec::new, dir);
        let (hub, _asks) = ApprovalHub::new(Mode::Skip);
        let args = json!({"action": "wait", "duration": 0});
        run_computer(&c, &hub, "r", &args, |_| {}).await.unwrap();
        hub.set_run_setup_tools("r", "Reviewer", Some(vec!["Read".into()]));
        let err = run_computer(&c, &hub, "r", &args, |_| {})
            .await
            .unwrap_err();
        assert!(err.to_string().contains("does not allow"), "{err}");
        // A second list on the same run only narrows (see `set_run_setup_tools`), so the allowing list is a run of its own.
        hub.set_run_setup_tools(
            "r2",
            "Reviewer",
            Some(vec!["Read".into(), "computer".into()]),
        );
        run_computer(&c, &hub, "r2", &args, |_| {}).await.unwrap();
    }

    /// A resumed side thread is judged as its lead is, then held to its own setup again: a Skip lead does not lift an Ask
    /// reviewer, and the tool list comes back.
    #[test]
    fn a_resumed_teammate_thread_keeps_its_setup_under_a_skip_lead() {
        let (hub, _asks) = ApprovalHub::new(Mode::Skip);
        hub.set_run_mode("lead", Mode::Skip);
        let mut mate: sequence_core::teammates::Teammate = serde_json::from_value(
            json!({"id": "reviewer", "name": "Reviewer", "agent": "claude"}),
        )
        .unwrap();
        mate.approval = Some(Mode::Ask);
        mate.tools = Some(vec!["Read".into()]);
        hub.inherit_run("lead", "kid");
        assert_eq!(hub.run_mode("kid"), Mode::Skip);
        apply_setup(&hub, &Store::memory_db().unwrap(), "kid", &mate);
        assert_eq!(hub.run_mode("kid"), Mode::Ask);
        assert!(hub.setup_tool_denial("kid", "Bash").is_some());
        assert_eq!(setup_mode(Mode::Skip, Some(Mode::Ask)), Mode::Ask);
        assert_eq!(setup_mode(Mode::Ask, Some(Mode::Skip)), Mode::Ask);
        assert_eq!(setup_mode(Mode::Auto, None), Mode::Auto);
    }

    /// Home's "Pilots decide" (so a Pilot's work actually gets done): on, an Ask first Pilot's
    /// run approves on its own; off, its own permission asks again.
    #[test]
    fn pilots_decide_puts_an_ask_first_pilots_run_on_its_own_until_it_is_off() {
        use sequence_core::pilots::Permission;
        let store = Store::memory_db().unwrap();
        let ada: sequence_core::teammates::Teammate = serde_json::from_value(
            json!({"id": "ada", "name": "Ada", "agent": "claude", "permission": "ask_first"}),
        )
        .unwrap();
        for on in [true, false, true] {
            let mut d = store.pilot_defaults().unwrap();
            d.permission = Some(if on {
                Permission::FullAutonomy
            } else {
                Permission::AskFirst
            });
            store.set_pilot_defaults(&d).unwrap();
            assert_eq!(pilots_decide(&store), on);
            let (hub, _asks) = ApprovalHub::new(Mode::Ask);
            hub.set_run_mode("ada-run", Mode::Ask);
            apply_setup(&hub, &store, "ada-run", &ada);
            assert_eq!(hub.run_on_its_own("ada-run"), on, "Pilots decide on = {on}");
        }
    }

    /// Changed contract (full autonomy never asks): the switch used to hold spending and installs back on its own, words
    /// the person never chose. While it is on, an install runs like any step, a saved "Ask before installing" included:
    /// guardrails do not apply under full autonomy.
    #[tokio::test]
    async fn while_pilots_decide_an_install_runs_even_with_a_saved_guardrail() {
        let store = Store::memory_db().unwrap();
        assert!(pilots_decide(&store), "a fresh profile's switch is on");
        assert!(
            store.guardrails().unwrap().ask_before.is_empty(),
            "and holds no guardrail"
        );
        let ada: sequence_core::teammates::Teammate = serde_json::from_value(
            json!({"id": "ada", "name": "Ada", "agent": "claude", "permission": "ask_first"}),
        )
        .unwrap();
        let asks = |cmd: &'static str| {
            let (hub, mut asks) = ApprovalHub::new(Mode::Ask);
            hub.set_run_mode("ada-run", Mode::Ask);
            apply_setup(&hub, &store, "ada-run", &ada);
            apply_guardrails(&hub, &store, "ada-run");
            async move {
                let h = hub.clone();
                let mut call = tokio::spawn(async move {
                    h.request("ada-run", "Bash", json!({ "command": cmd }))
                        .await
                });
                tokio::select! {
                    d = &mut call => {
                        assert!(d.unwrap().allowed(), "{cmd}: answered on its own");
                        false
                    }
                    q = asks.recv() => {
                        hub.respond(&q.expect("a question").id, sequence_core::approval::Decision::Deny);
                        let _ = call.await;
                        true
                    }
                }
            }
        };
        assert!(
            !asks("npm install left-pad").await,
            "an install is answered on its own"
        );
        assert!(
            !asks("touch notes.md").await,
            "a plain step is answered on its own"
        );
        store.set_guardrails(vec!["install".into()]).unwrap();
        assert!(
            !asks("npm install left-pad").await,
            "a saved guardrail does not apply while Pilots decide"
        );
    }

    /// Full autonomy is full autonomy: a Pilot on Full access with a saved ask-before word ("merge") and a saved guardrail
    /// ("install") runs both without a card, in a chat that asks and with Home's switch off. Both stay saved: the same
    /// Pilot set to Ask first is asked before each again.
    #[tokio::test]
    async fn a_full_autonomy_pilot_runs_past_its_saved_words_and_guardrails_and_ask_first_asks() {
        let store = Store::memory_db().unwrap();
        let mut d = store.pilot_defaults().unwrap();
        d.permission = Some(sequence_core::pilots::Permission::AskFirst);
        store.set_pilot_defaults(&d).unwrap();
        assert!(!pilots_decide(&store), "control: Home's switch is off");
        store.set_guardrails(vec!["install".into()]).unwrap();
        let bo = |permission: &str| -> sequence_core::teammates::Teammate {
            serde_json::from_value(json!({"id": "bo", "name": "Bo", "agent": "claude",
                "permission": permission, "ask_before": ["merge"]}))
            .unwrap()
        };
        let asks = |permission: &'static str, cmd: &'static str| {
            let (hub, mut asks) = ApprovalHub::new(Mode::Ask);
            hub.set_run_mode("bo-run", Mode::Ask);
            apply_setup(&hub, &store, "bo-run", &bo(permission));
            apply_guardrails(&hub, &store, "bo-run");
            async move {
                let h = hub.clone();
                let mut call = tokio::spawn(async move {
                    h.request("bo-run", "Bash", json!({ "command": cmd })).await
                });
                tokio::select! {
                    d = &mut call => {
                        assert!(d.unwrap().allowed(), "{permission} {cmd}: answered on its own");
                        false
                    }
                    q = asks.recv() => {
                        hub.respond(&q.expect("a question").id, sequence_core::approval::Decision::Deny);
                        let _ = call.await;
                        true
                    }
                }
            }
        };
        for cmd in ["git merge feature", "npm install left-pad"] {
            assert!(
                !asks("full_autonomy", cmd).await,
                "Full access asks nothing: {cmd}"
            );
            assert!(asks("ask_first", cmd).await, "Ask first asks: {cmd}");
        }
        assert_eq!(
            store.guardrails().unwrap().ask_before,
            ["install"],
            "the guardrail stays saved"
        );
    }

    /// Whether `tool` with `input` in run `r` ran without a card; a card is answered no.
    async fn ran_unasked(
        hub: &std::sync::Arc<ApprovalHub>,
        asks: &mut tokio::sync::mpsc::UnboundedReceiver<sequence_core::approval::ApprovalRequest>,
        tool: &'static str,
        input: Value,
    ) -> bool {
        let h = hub.clone();
        let mut call = tokio::spawn(async move { h.request("r", tool, input).await });
        tokio::select! {
            d = &mut call => d.unwrap().allowed(),
            q = asks.recv() => {
                hub.respond(&q.expect("a question").id, sequence_core::approval::Decision::Deny);
                assert!(!call.await.unwrap().allowed(), "{tool}: a no is a no");
                false
            }
        }
    }

    /// Every class the approvals audit lists, one call each: an edit, a push, an install, a network command, a
    /// connector send and computer use.
    fn every_class() -> Vec<(&'static str, Value)> {
        let mut send =
            sequence_core::connectors::approval_input("c-gmail", "Gmail", "send_email", &json!({}));
        send["scope"] = json!("send");
        vec![
            (
                "Write",
                json!({"file_path": "/repo/notes.md", "content": "x"}),
            ),
            ("Bash", json!({"command": "git push origin main"})),
            ("Bash", json!({"command": "npm install left-pad"})),
            ("Bash", json!({"command": "curl https://example.com"})),
            (sequence_core::connectors::APPROVAL_TOOL, send),
            (
                "computer",
                json!({"action": "click", "target": {"app": "Notepad"}}),
            ),
        ]
    }

    /// A team workspace's admin policy wins over full autonomy: in a workspace capped to Ask, a Full access Pilot's run
    /// and an Ask first Pilot's run while Pilots decide is on both ask before every class, whichever order the shell
    /// pins the policy and the setup in. Control: the same Full access Pilot outside the workspace runs them all.
    #[tokio::test]
    async fn a_workspace_capped_to_ask_holds_full_autonomy_to_asking_for_every_class() {
        use sequence_core::workspace_policy::WorkspacePolicy;
        use sequence_core::workspaces::LinkKind;
        let s = Store::memory_db().unwrap();
        let ws = s.create_workspace("Team", "ana").unwrap().id;
        s.workspace_link(&ws, "ana", LinkKind::Project, "/repo")
            .unwrap();
        let t = s
            .create_thread_as("t", "claude", None, "chat", Some("/repo"))
            .unwrap();
        let capped = WorkspacePolicy {
            highest_mode: Mode::Ask,
            ..Default::default()
        };
        s.set_workspace_policy(&ws, "ana", &capped).unwrap();
        assert!(pilots_decide(&s), "control: Home's switch is on");
        let pilot = |permission: &str| -> sequence_core::teammates::Teammate {
            serde_json::from_value(
                json!({"id": "bo", "name": "Bo", "agent": "claude", "permission": permission}),
            )
            .unwrap()
        };
        for permission in ["full_autonomy", "ask_first"] {
            for policy_first in [true, false] {
                for (tool, input) in every_class() {
                    let (hub, mut asks) = ApprovalHub::new(Mode::Skip);
                    hub.set_run_mode("r", Mode::Skip);
                    let policy = workspace_policy_of(&s, t).expect("the workspace's policy");
                    if policy_first {
                        hub.set_run_workspace_policy("r", &policy);
                        apply_setup(&hub, &s, "r", &pilot(permission));
                    } else {
                        apply_setup(&hub, &s, "r", &pilot(permission));
                        hub.set_run_workspace_policy("r", &policy);
                    }
                    assert!(
                        !ran_unasked(&hub, &mut asks, tool, input.clone()).await,
                        "{permission} (policy first: {policy_first}) ran {tool} {input} past the workspace's Ask"
                    );
                }
            }
        }
        for (tool, input) in every_class() {
            let (hub, mut asks) = ApprovalHub::new(Mode::Skip);
            hub.set_run_mode("r", Mode::Skip);
            apply_setup(&hub, &s, "r", &pilot("full_autonomy"));
            assert!(
                ran_unasked(&hub, &mut asks, tool, input.clone()).await,
                "control: outside the workspace Full access runs {tool} {input}"
            );
        }
    }

    /// On its own never widens a permission: while Pilots decide is on, a Read only Pilot, and one whose permission this
    /// build does not know (read as Read only), still do not run a connector send, a shell command that writes or
    /// computer use. Control: an Ask first Pilot under the same switch runs them on its own.
    #[tokio::test]
    async fn pilots_decide_never_widens_a_read_only_pilot() {
        let s = Store::memory_db().unwrap();
        assert!(pilots_decide(&s), "control: Home's switch is on");
        let mut send =
            sequence_core::connectors::approval_input("c-gmail", "Gmail", "send_email", &json!({}));
        send["scope"] = json!("send");
        let calls = [
            (sequence_core::connectors::APPROVAL_TOOL, send),
            ("Bash", json!({"command": "touch notes.md"})),
            (
                "computer",
                json!({"action": "click", "target": {"app": "Notepad"}}),
            ),
        ];
        for (permission, want) in [
            ("read_only", false),
            ("ask_twice", false),
            ("ask_first", true),
        ] {
            let p: sequence_core::teammates::Teammate = serde_json::from_value(
                json!({"id": "cy", "name": "Cy", "agent": "claude", "permission": permission}),
            )
            .unwrap();
            for (tool, input) in &calls {
                let (hub, mut asks) = ApprovalHub::new(Mode::Ask);
                hub.set_run_mode("r", Mode::Ask);
                apply_setup(&hub, &s, "r", &p);
                assert_eq!(
                    ran_unasked(&hub, &mut asks, tool, input.clone()).await,
                    want,
                    "{permission}: {tool} {input}"
                );
            }
        }
    }

    /// A reply typed in a teammate's side thread runs under that teammate's setup, found from the thread.
    #[test]
    fn a_thread_reply_is_held_to_the_threads_teammate() {
        let store = Store::memory_db().unwrap();
        let mut mate: sequence_core::teammates::Teammate = serde_json::from_value(
            json!({"id": "reviewer", "name": "Reviewer", "agent": "claude"}),
        )
        .unwrap();
        mate.approval = Some(Mode::Ask);
        mate.tools = Some(vec!["Read".into()]);
        store.put_teammate(&mate).unwrap();
        let tid = store.create_thread("side", "claude", None).unwrap();
        let plain = store.create_thread("plain", "claude", None).unwrap();
        store
            .add_message(tid, "agent", "teammate", &crate::teammates::marker(&mate))
            .unwrap();
        let (hub, _asks) = ApprovalHub::new(Mode::Skip);
        hub.set_run_mode("side", Mode::Skip);
        hub.set_run_mode("plain", Mode::Skip);
        apply_thread_setup(&hub, &store, "side", tid);
        apply_thread_setup(&hub, &store, "plain", plain);
        assert_eq!(hub.run_mode("side"), Mode::Ask);
        assert!(hub.setup_tool_denial("side", "Bash").is_some());
        assert_eq!(hub.run_mode("plain"), Mode::Skip);
        assert!(hub.setup_tool_denial("plain", "Bash").is_none());
    }

    /// A teammate thread whose teammate was deleted or no longer parses is held to Ask with no tool, not the chat's mode.
    #[test]
    fn a_thread_with_an_unloadable_teammate_fails_closed() {
        let store = Store::memory_db().unwrap();
        let mut mate: sequence_core::teammates::Teammate =
            serde_json::from_value(json!({"id": "ghost", "name": "Ghost", "agent": "claude"}))
                .unwrap();
        mate.approval = Some(Mode::Auto);
        store.put_teammate(&mate).unwrap();
        let gone = store.create_thread("gone", "claude", None).unwrap();
        let plain = store.create_thread("plain", "claude", None).unwrap();
        let marker = crate::teammates::marker(&mate);
        store
            .add_message(gone, "agent", "teammate", &marker)
            .unwrap();
        store.remove_teammate("ghost").unwrap();
        let (hub, _asks) = ApprovalHub::new(Mode::Skip);
        for r in ["gone", "plain"] {
            hub.set_run_mode(r, Mode::Skip);
        }
        apply_thread_setup(&hub, &store, "gone", gone);
        apply_thread_setup(&hub, &store, "plain", plain);
        assert_eq!(hub.run_mode("gone"), Mode::Ask);
        assert!(hub.setup_tool_denial("gone", "Read").is_some());
        assert_eq!(hub.run_mode("plain"), Mode::Skip);
        assert!(hub.setup_tool_denial("plain", "Read").is_none());
    }

    /// A held or unattended run is lowered to its setup's mode too, and stays unattended.
    #[test]
    fn a_setup_ceiling_lowers_a_held_run_and_keeps_it_unattended() {
        let (hub, _asks) = ApprovalHub::new(Mode::Ask);
        hub.set_run_held_with_mode("held", 1_000, Mode::Auto);
        hub.set_run_unattended("away");
        super::clamp_to_setup(&hub, "held", Some(Mode::Ask));
        super::clamp_to_setup(&hub, "away", Some(Mode::Ask));
        assert_eq!(hub.run_mode("held"), Mode::Ask);
        assert!(hub.is_unattended("held"));
        assert!(hub.is_unattended("away"));
        hub.set_mode(Mode::Skip);
        assert_eq!(hub.run_mode("held"), Mode::Ask);
    }

    fn fake_bin(name: &str) -> PathBuf {
        PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../../tests/fixtures/fake-bins")
            .join(name)
            .with_extension(if cfg!(windows) { "cmd" } else { "" })
    }

    #[tokio::test]
    async fn rejected_codex_resume_falls_back_once_to_a_fresh_session() {
        let mut spec = SessionSpec::new(
            fake_bin("fake-codex"),
            AccountEnv {
                provider: "codex".into(),
                ..AccountEnv::default()
            },
        );
        spec.resume = Some("expired-thread-1".into());
        let (mut session, resumed) = open_native_session(spec).await.unwrap();
        assert!(!resumed, "a rejected resume must replay packed history");
        session.prompt("fresh after rejected resume").await.unwrap();
        let (text, events) = turn(&mut session).await;
        assert!(text.contains("fresh after rejected resume"));
        assert!(events.iter().any(|e| matches!(e, AgentEvent::Done { .. })));
        session.close().await;
    }

    #[tokio::test]
    async fn codex_mismatched_resume_identity_is_rejected_before_fallback() {
        let mut spec = SessionSpec::new(
            fake_bin("fake-codex"),
            AccountEnv {
                provider: "codex".into(),
                ..AccountEnv::default()
            },
        );
        spec.resume = Some("mismatch-old-thread".into());
        let (mut session, resumed) = open_native_session(spec).await.unwrap();
        assert!(
            !resumed,
            "a different returned thread must never receive history-free input"
        );
        session
            .prompt("fresh after mismatched resume")
            .await
            .unwrap();
        let (text, _) = turn(&mut session).await;
        assert!(text.contains("fresh after mismatched resume"));
        session.close().await;
    }

    #[tokio::test]
    async fn acp_resume_is_never_assumed_from_successful_session_start() {
        let mut spec = SessionSpec::new(
            fake_bin("fake-acp"),
            AccountEnv {
                provider: "gemini".into(),
                ..AccountEnv::default()
            },
        );
        spec.resume = Some("old-acp-session".into());
        let (mut session, resumed) = open_native_session(spec).await.unwrap();
        assert!(
            !resumed,
            "ACP starts a new session and does not confirm native resume"
        );
        session.close().await;
    }

    fn acp_spec(resume: &str, load: bool) -> SessionSpec {
        let mut spec = SessionSpec::new(
            fake_bin("fake-acp"),
            AccountEnv {
                provider: "gemini".into(),
                env: if load {
                    vec![("FAKE_ACP_LOAD".into(), "1".into())].into()
                } else {
                    vec![].into()
                },
                ..AccountEnv::default()
            },
        );
        spec.resume = Some(resume.into());
        spec
    }

    /// Settings, Providers, "Launch arguments" on the ACP path: the person's arguments reach the agent's argv, after
    /// every argument Sequence passes.
    #[tokio::test]
    async fn an_acp_agent_starts_with_the_providers_launch_arguments() {
        let dir = scratch("acp-launch-args");
        let capture = dir.join("argv.txt");
        let mut spec = acp_spec("acp-args", false);
        spec.account.env.push((
            "FAKE_ARG_CAPTURE".into(),
            capture.to_string_lossy().into_owned(),
        ));
        spec.args = vec!["--sequence-own".into()];
        spec.launch_args = vec!["--profile".into(), "work".into()];
        let (mut session, _) = open_native_session(spec).await.unwrap();
        let argv: Vec<String> = std::fs::read_to_string(&capture)
            .unwrap()
            .lines()
            .map(str::to_string)
            .collect();
        assert_eq!(
            argv,
            vec!["--sequence-own", "--profile", "work"],
            "the person's arguments come last"
        );
        session.close().await;
        let _ = std::fs::remove_dir_all(dir);
    }

    /// Settings, Providers, "Environment variables" on the ACP path: a plain and a secret variable reach the agent's
    /// environment, an account's own variable of the same name is never replaced, and the spec's debug text never
    /// holds the secret.
    #[tokio::test]
    async fn an_acp_agent_starts_with_the_providers_environment_variables() {
        let dir = scratch("acp-provider-env");
        let capture = dir.join("env.json");
        let store = Store::memory_db().unwrap();
        let vault = sequence_core::connectors::MemSecrets::default();
        crate::provider_env::set(
            &store,
            &vault,
            "gemini",
            "GEMINI_BASE",
            Some("https://g.example"),
            false,
        )
        .unwrap();
        crate::provider_env::set(
            &store,
            &vault,
            "gemini",
            "GEMINI_API_KEY",
            Some("planted-acp-secret"),
            false,
        )
        .unwrap();
        crate::provider_env::set(&store, &vault, "gemini", "TEAM", Some("mine"), false).unwrap();
        let mut spec = acp_spec("acp-env", false);
        spec.account
            .env
            .push(("TEAM".into(), "the-accounts".into()));
        spec.account.env.push((
            "FAKE_ENV_CAPTURE".into(),
            capture.to_string_lossy().into_owned(),
        ));
        spec.account.env.push((
            "FAKE_ENV_NAMES".into(),
            "GEMINI_BASE,GEMINI_API_KEY,TEAM".into(),
        ));
        provider_env_into(&mut spec, &store, &vault, "gemini");
        assert!(!format!("{spec:?}").contains("planted-acp-secret"));
        let (mut session, _) = open_native_session(spec).await.unwrap();
        let seen: Value =
            crate::json_from_str(&std::fs::read_to_string(&capture).unwrap()).unwrap();
        assert_eq!(seen["GEMINI_BASE"], "https://g.example");
        assert_eq!(seen["GEMINI_API_KEY"], "planted-acp-secret");
        assert_eq!(
            seen["TEAM"], "the-accounts",
            "the account's own variable wins"
        );
        session.close().await;
        let _ = std::fs::remove_dir_all(dir);
    }

    #[tokio::test]
    async fn acp_resume_is_confirmed_by_a_successful_session_load_before_any_prompt() {
        let (mut session, resumed) = open_native_session(acp_spec("acp-7", true)).await.unwrap();
        assert!(resumed, "the agent loaded the session it was asked for");
        assert_eq!(session.id().as_deref(), Some("acp-7"));
        session.prompt("after load").await.unwrap();
        let (text, _) = turn(&mut session).await;
        assert!(text.contains("got: after load"), "{text}");
        session.close().await;
    }

    #[tokio::test]
    async fn a_rejected_acp_session_load_falls_back_once_to_a_fresh_session() {
        let (mut session, resumed) = open_native_session(acp_spec("expired-acp", true))
            .await
            .unwrap();
        assert!(!resumed, "a rejected load must replay packed history");
        assert_ne!(session.id().as_deref(), Some("expired-acp"));
        session.prompt("fresh after rejected load").await.unwrap();
        let (text, _) = turn(&mut session).await;
        assert!(text.contains("fresh after rejected load"));
        session.close().await;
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

    #[tokio::test]
    async fn claude_resumes_only_a_session_its_own_transcript_shows_and_keeps_its_id() {
        let home = scratch("claude-resume-home");
        let cwd = scratch("claude-resume-cwd");
        let slug = seq_providers::claude::project_slug(&cwd);
        let dir = home.join("projects").join(&slug);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("sess-1.jsonl"), "{}\n").unwrap();
        let (mut session, resumed) = open_native_session(claude_spec(&home, &cwd, "sess-1"))
            .await
            .unwrap();
        assert!(resumed, "the CLI's own transcript for that id is present");
        session.prompt("continue").await.unwrap();
        let (_, events) = turn(&mut session).await;
        assert!(
            events.iter().any(
                |e| matches!(e, AgentEvent::Session { session_id, .. } if session_id == "sess-1")
            ),
            "{events:?}"
        );
        session.close().await;
    }

    #[tokio::test]
    async fn claude_without_the_sessions_transcript_starts_fresh_before_any_prompt() {
        let home = scratch("claude-noresume-home");
        let cwd = scratch("claude-noresume-cwd");
        let (mut session, resumed) = open_native_session(claude_spec(&home, &cwd, "gone-1"))
            .await
            .unwrap();
        assert!(
            !resumed,
            "no transcript: the prompt must carry packed history"
        );
        session.prompt("fresh").await.unwrap();
        let (_, events) = turn(&mut session).await;
        assert!(
            !events.iter().any(
                |e| matches!(e, AgentEvent::Session { session_id, .. } if session_id == "gone-1")
            ),
            "{events:?}"
        );
        session.close().await;
    }

    /// A session opened before a harness tools change is never resumed with its stale tool list: the fingerprint is
    /// not the pre-contract fingerprint of the same launch shape.
    #[test]
    fn resume_identity_changes_with_the_harness_contract() {
        let spec = SessionSpec::new(
            fake_bin("fake-codex"),
            AccountEnv {
                provider: "codex".into(),
                account_id: "acc".into(),
                config_dir: scratch("contract-home"),
                ..AccountEnv::default()
            },
        );
        let launches = vec![];
        let persona = None;
        let roster = vec![];
        let current =
            resume_config_id("codex", &spec, &launches, false, &persona, &roster).unwrap();
        let program = std::fs::canonicalize(&spec.program).unwrap_or_else(|_| spec.program.clone());
        let home = std::fs::canonicalize(&spec.account.config_dir)
            .unwrap_or_else(|_| spec.account.config_dir.clone());
        let legacy = crate::json_to_vec(&(
            "codex",
            program.to_string_lossy(),
            home.to_string_lossy(),
            &spec.args,
            format!("{:?}", spec.permission),
            false,
            Vec::<(&String, &String, Vec<&String>)>::new(),
            &persona,
            &roster,
        ))
        .unwrap();
        let suffix = format!(":harness-v{}", seq_mcp::HARNESS_CONTRACT_VERSION);
        assert_eq!(
            current.strip_suffix(&suffix),
            Some(sequence_core::resume::config_fingerprint(&legacy).as_str()),
            "the contract version is explicit, over the same launch fingerprint"
        );
    }

    #[test]
    fn resume_identity_changes_with_executable_and_account_namespace() {
        let mut spec = SessionSpec::new(
            fake_bin("fake-codex"),
            AccountEnv {
                provider: "codex".into(),
                account_id: "same-account-id".into(),
                config_dir: scratch("resume-home-a"),
                ..AccountEnv::default()
            },
        );
        let launches = vec![];
        let persona = None;
        let roster = vec![];
        let baseline =
            resume_config_id("codex", &spec, &launches, false, &persona, &roster).unwrap();

        let mut changed_program = spec.clone();
        changed_program.program = fake_bin("fake-acp");
        let changed_program_id = resume_config_id(
            "codex",
            &changed_program,
            &launches,
            false,
            &persona,
            &roster,
        )
        .unwrap();
        assert_ne!(baseline, changed_program_id);

        spec.account.config_dir = scratch("resume-home-b");
        let changed_home_id =
            resume_config_id("codex", &spec, &launches, false, &persona, &roster).unwrap();
        assert_ne!(baseline, changed_home_id);
    }

    /// D1: a warm session serves a turn only when nothing that shaped it changed. Its key carries this fingerprint, so a
    /// change of effort (the CLI's args, as the model is), mode (Codex fixes its sandbox at thread start), the person's
    /// connectors or the persona closes the old process instead of reusing it. The run id a connector wrapper names does
    /// not count: every turn has its own.
    #[test]
    fn the_session_key_changes_with_effort_mode_connectors_and_persona() {
        let mut spec = SessionSpec::new(
            fake_bin("fake-codex"),
            AccountEnv {
                provider: "codex".into(),
                account_id: "acc".into(),
                config_dir: scratch("key-home"),
                ..AccountEnv::default()
            },
        );
        let codex = sequence_core::providers::registry()
            .provider("codex")
            .unwrap();
        spec.args = codex.args("gpt-6-luna", Some("low"));
        spec.permission = Some(Mode::Auto);
        let launch = |run: &str| sequence_core::connectors::Launch {
            name: "linear".into(),
            command: "seqd".into(),
            args: vec!["connector-run".into(), "--run".into(), run.into()],
            env: vec![],
        };
        let mate: sequence_core::teammates::Teammate =
            serde_json::from_value(json!({"id": "juniper", "name": "Juniper", "agent": "codex"}))
                .unwrap();
        let id = |spec: &SessionSpec,
                  launches: &[sequence_core::connectors::Launch],
                  persona: &Option<sequence_core::teammates::Teammate>| {
            resume_config_id("codex", spec, launches, false, persona, &[]).unwrap()
        };
        let base = id(&spec, &[], &None);
        assert_eq!(
            base,
            id(&spec.clone(), &[], &None),
            "the same shape is the same key"
        );
        let mut effort = spec.clone();
        effort.args = codex.args("gpt-6-luna", Some("high"));
        assert_ne!(base, id(&effort, &[], &None), "effort");
        let mut model = spec.clone();
        model.args = codex.args("gpt-6.1-sol", Some("low"));
        assert_ne!(base, id(&model, &[], &None), "model");
        let mut skip = spec.clone();
        skip.permission = Some(Mode::Skip);
        assert_ne!(base, id(&skip, &[], &None), "mode");
        // A kept level beyond the mode's own starts the CLI otherwise (Codex's Read only), so it is another session;
        // the mode's own level, kept or not, is the same one.
        let mut ask = spec.clone();
        (ask.permission, ask.codex_ask_readonly) = (Some(Mode::Ask), false);
        let mut read_only = ask.clone();
        read_only.access = Some("read-only");
        assert_ne!(
            id(&ask, &[], &None),
            id(&read_only, &[], &None),
            "a level of the CLI's own"
        );
        let mut kept = spec.clone();
        kept.access = Some("auto");
        assert_eq!(base, id(&kept, &[], &None), "the mode's own level");
        let with_connector = id(&spec, &[launch("t1-codex-a")], &None);
        assert_ne!(base, with_connector, "connectors");
        assert_eq!(
            with_connector,
            id(&spec, &[launch("t1-codex-b")], &None),
            "another turn's run id is the same connector"
        );
        assert_ne!(base, id(&spec, &[], &Some(mate)), "persona");
    }

    /// A Claude run's scratch folder is inside bounds for Auto. The app tells the hub which
    /// folder that is for every Claude run it starts (a chat turn, a side thread), keyed by the folder the CLI works in; a
    /// run of another agent has none (its CLI keeps no scratch folder of Sequence's knowing), so it asks as before.
    #[test]
    fn a_claude_run_gets_its_scratch_folder_and_other_agents_get_none() {
        let hub = ApprovalHub::new(Mode::Auto).0;
        let dir = scratch("claude-scratch-wiring");
        set_run_scratch_for(&hub, "r-claude", "claude", &dir);
        set_run_scratch_for(&hub, "r-codex", "codex", &dir);
        assert_eq!(
            hub.run_scratch("r-claude"),
            Some(seq_providers::claude::scratch_root(&dir))
        );
        assert_eq!(hub.run_scratch("r-codex"), None);
    }

    fn scratch(tag: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("seq-live-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn account_database_is_opened_once_and_reused() {
        let dir = scratch("accounts-cache");
        let db = AccountsDb::new(dir.join("data"), dir.join("home"));
        let first = db.with(|accounts| accounts as *const _).unwrap();
        let second = db.with(|accounts| accounts as *const _).unwrap();
        assert_eq!(
            first, second,
            "account lookups must share the opened handle"
        );
        let _ = std::fs::remove_dir_all(dir);
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn production_pump_associates_batched_text_and_artifact_with_the_run() {
        let store = Arc::new(Mutex::new(Store::memory_db().unwrap()));
        let thread = store
            .lock()
            .unwrap()
            .create_thread("run pump", "claude", None)
            .unwrap();
        let input = store
            .lock()
            .unwrap()
            .add_run_message("run-a", thread, "user", "text", "current prompt")
            .unwrap();
        let (tx, rx) = mpsc::channel(8);
        for delta in ["one", "two"] {
            tx.send(AgentEvent::Text {
                delta: delta.into(),
            })
            .await
            .unwrap();
        }
        tx.send(AgentEvent::Artifact {
            artifact_id: None,
            version: None,
            key: "page".into(),
            title: "Page".into(),
            path: String::new(),
            kind: "html".into(),
            language: "html".into(),
            content: "<p>run output</p>".into(),
        })
        .await
        .unwrap();
        drop(tx);
        pump_events_hiding_for_run(
            "run-a".into(),
            seq_usage::RunClass::ChatTurn,
            store.clone(),
            None,
            thread,
            "claude".into(),
            "account".into(),
            |_| "account".into(),
            rx,
            |_| true,
            crate::peers::sanitize::Hide::default(),
            None,
            None,
        )
        .await
        .unwrap();
        let snapshot = store
            .lock()
            .unwrap()
            .run_proof_snapshot("run-a", thread)
            .unwrap();
        assert_eq!(
            snapshot.messages.iter().map(|m| m.id).collect::<Vec<_>>(),
            vec![input, input + 1, input + 2]
        );
        assert_eq!(snapshot.artifacts.len(), 1);
        assert_eq!(snapshot.artifacts[0].content, "<p>run output</p>");
        let _ = store
            .lock()
            .unwrap()
            .add_message(thread, "agent", "text", "legacy")
            .unwrap();
        // Changed with the one-reply rule: the row with no run ends run-a's reply, so its two pieces are folded into
        // one row as its own end would have folded them. The run keeps its prompt and that row, never the other.
        assert_eq!(
            store
                .lock()
                .unwrap()
                .run_proof_snapshot("run-a", thread)
                .unwrap()
                .messages
                .len(),
            2
        );
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn a_ten_thousand_event_stream_does_not_block_concurrent_chat_reads() {
        let dir = scratch("10k-event-stream");
        let store = Arc::new(Mutex::new(Store::open(dir.join("sequence.db")).unwrap()));
        let thread = store
            .lock()
            .unwrap()
            .create_thread("stream", "claude", None)
            .unwrap();
        let (tx, rx) = mpsc::channel(10_001);
        for _ in 0..10_000 {
            tx.send(AgentEvent::Text { delta: "x".into() })
                .await
                .unwrap();
        }
        drop(tx);

        let gate = Arc::new(tokio::sync::Barrier::new(2));
        let pumping = {
            let store = store.clone();
            let gate = gate.clone();
            tokio::spawn(async move {
                gate.wait().await;
                pump_events_hiding(
                    store,
                    None,
                    thread,
                    "claude".into(),
                    "account".into(),
                    |_| "account".into(),
                    rx,
                    |_| true,
                    crate::peers::sanitize::Hide::default(),
                    None,
                )
                .await
                .unwrap();
            })
        };
        let reading = {
            let store = store.clone();
            let gate = gate.clone();
            tokio::spawn(async move {
                gate.wait().await;
                // Read the chat until the stream is fully stored. A pump that held the store for the whole stream
                // would only ever let a read see none or all of it; a read that lands mid-stream proves it was not
                // blocked by the writer. Counted in events, not milliseconds, so a busy machine cannot fail it
                // (#818, ticket 857).
                // wait: until the stream is stored; 60 s only bounds a store that comes up short, which then fails.
                // The reader pauses a millisecond between reads instead of re-locking at once: barging on the same
                // mutex back to back can starve the pump's own lock past the whole stream on a loaded machine,
                // which is the hang this test had (it was still running when the gate killed it).
                let by = std::time::Instant::now() + std::time::Duration::from_secs(60);
                let (mut reads, mut mid_stream) = (0, 0);
                loop {
                    assert!(
                        std::time::Instant::now() < by,
                        "the 10,000-event stream was not fully stored in 60 s ({reads} reads)"
                    );
                    let stored = store
                        .lock()
                        .unwrap()
                        .messages(thread, 0, 10_001)
                        .unwrap()
                        .len();
                    reads += 1;
                    if stored == 10_000 {
                        break;
                    }
                    if stored > 0 {
                        mid_stream += 1;
                    }
                    tokio::time::sleep(std::time::Duration::from_millis(1)).await;
                }
                (reads, mid_stream)
            })
        };
        pumping.await.unwrap();
        let (reads, mid_stream) = reading.await.unwrap();
        eprintln!("10,000-event stream: {mid_stream} of {reads} chat reads landed mid-stream");
        assert!(
            mid_stream > 0,
            "no chat read completed while 10,000 events were being stored ({reads} reads)"
        );
        assert_eq!(
            store
                .lock()
                .unwrap()
                .messages(thread, 0, 10_001)
                .unwrap()
                .len(),
            10_000
        );
        drop(store);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[tokio::test]
    async fn the_event_pump_stops_and_surfaces_a_store_write_failure() {
        let dir = scratch("pump-store-failure");
        let db = dir.join("sequence.db");
        let store = Arc::new(Mutex::new(Store::open(&db).unwrap()));
        let thread = store
            .lock()
            .unwrap()
            .create_thread("t", "codex", None)
            .unwrap();
        let raw = rusqlite::Connection::open(&db).unwrap();
        raw.execute_batch("CREATE TRIGGER no_messages BEFORE INSERT ON messages BEGIN SELECT RAISE(ABORT, 'disk is full'); END;").unwrap();
        let (tx, rx) = mpsc::channel(2);
        tx.send(AgentEvent::Text {
            delta: "unsaved".into(),
        })
        .await
        .unwrap();
        drop(tx);
        let seen = Arc::new(Mutex::new(Vec::new()));
        let output = seen.clone();
        let result = pump_events_hiding(
            store,
            None,
            thread,
            "claude".into(),
            "a".into(),
            |_| "a".into(),
            rx,
            move |ev| {
                output.lock().unwrap().push(ev);
                true
            },
            crate::peers::sanitize::Hide::default(),
            None,
        )
        .await;
        assert!(result.as_ref().is_err_and(|e| e.contains("disk is full")));
        assert!(seen.lock().unwrap().iter().any(|ev| matches!(ev, AgentEvent::Error { message } if message.contains("could not be saved"))));
        assert!(seen
            .lock()
            .unwrap()
            .iter()
            .any(|ev| matches!(ev, AgentEvent::Exit { code: Some(1), .. })));
        drop(raw);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[tokio::test]
    async fn the_event_pump_fails_on_non_text_event_store_errors_too() {
        let dir = scratch("pump-nontext-store-failure");
        let db = dir.join("sequence.db");
        let store = Arc::new(Mutex::new(Store::open(&db).unwrap()));
        let thread = store
            .lock()
            .unwrap()
            .create_thread("t", "claude", None)
            .unwrap();
        let raw = rusqlite::Connection::open(&db).unwrap();
        raw.execute_batch("CREATE TRIGGER no_messages BEFORE INSERT ON messages BEGIN SELECT RAISE(ABORT, 'disk is full'); END;").unwrap();
        let (tx, rx) = mpsc::channel(2);
        tx.send(AgentEvent::Done {
            summary: String::new(),
        })
        .await
        .unwrap();
        drop(tx);
        let seen = Arc::new(Mutex::new(Vec::new()));
        let output = seen.clone();
        let result = pump_events_hiding(
            store,
            None,
            thread,
            "claude".into(),
            "a".into(),
            |_| "a".into(),
            rx,
            move |ev| {
                output.lock().unwrap().push(ev);
                true
            },
            crate::peers::sanitize::Hide::default(),
            None,
        )
        .await;
        assert!(result.as_ref().is_err_and(|e| e.contains("disk is full")));
        assert!(seen
            .lock()
            .unwrap()
            .iter()
            .any(|ev| matches!(ev, AgentEvent::Error { .. })));
        assert!(seen
            .lock()
            .unwrap()
            .iter()
            .any(|ev| matches!(ev, AgentEvent::Exit { code: Some(1), .. })));
        drop(raw);
        let _ = std::fs::remove_dir_all(dir);
    }

    /// Read a session's events to the end of its turn; the reply text and every event.
    async fn turn(s: &mut Box<dyn Session>) -> (String, Vec<AgentEvent>) {
        let (mut text, mut all) = (String::new(), vec![]);
        loop {
            let ev = tokio::time::timeout(std::time::Duration::from_secs(10), s.events().recv())
                .await
                .unwrap()
                .unwrap();
            if let AgentEvent::Text { delta } = &ev {
                text.push_str(delta);
            }
            let end = matches!(ev, AgentEvent::Done { .. } | AgentEvent::Error { .. });
            all.push(ev);
            if end {
                return (text, all);
            }
        }
    }

    /// `spec` with a slot from its own uncapped limiter (ticket 1146): these fake sessions never wait on, or hold, the
    /// machine-wide cap that the other tests in this binary share.
    /// Ask on Codex asks before an edit by default (its read-only sandbox); only `=0` opts back
    /// into Codex judging in-folder edits itself.
    #[test]
    fn codex_ask_runs_read_only_unless_turned_off() {
        assert!(super::codex_ask_readonly(None));
        assert!(super::codex_ask_readonly(Some("1".into())));
        assert!(!super::codex_ask_readonly(Some("0".into())));
    }

    /// A Codex spec as `Live::open_in` builds it for a run in `mode`, in the project folder `dir`.
    fn codex_spec(dir: &std::path::Path, mode: Mode, run: &str) -> SessionSpec {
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
        spec.permission = Some(mode);
        spec
    }

    /// Polish 1.2, changed contract: the tools note no longer rides in a Codex or ACP agent's first prompt; it
    /// reaches every agent once per session in the agent's own channel, with the environment notice
    /// (`the_environment_notice_reaches_codex_and_acp...`). No turn prompt carries it; Claude reads it in the MCP instructions.
    #[tokio::test]
    async fn the_tools_note_is_in_no_turn_prompt_and_claude_reads_it_in_its_mcp_instructions() {
        use sequence_core::context::{brief_in, Setting, HARNESS_TOOLS_NOTE};
        let role = brief_in(Setting::Chat, None);
        let home = scratch("note-claude-home");
        // A fresh session: nothing to resume.
        let mut spec = claude_spec(&home, &home, "");
        spec.resume = None;
        let mut claude = seq_providers::open(isolated(spec)).await.unwrap();
        claude
            .prompt(&turn_prompt("claude", false, Some(&role), "first ask"))
            .await
            .unwrap();
        let (said, _) = turn(&mut claude).await;
        claude.close().await;
        assert!(
            said.contains(&format!(
                "got: <sequence>
{role}
</sequence>
first ask"
            )),
            "{said}"
        );
        assert!(!said.contains(HARNESS_TOOLS_NOTE), "{said}");
        assert_eq!(
            seq_mcp::instructions().matches(HARNESS_TOOLS_NOTE).count(),
            1,
            "Claude reads the note in the MCP instructions"
        );
        let dir = scratch("note-codex");
        let mut codex = seq_providers::open(isolated(codex_spec(&dir, Mode::Ask, "t1-codex-note")))
            .await
            .unwrap();
        codex
            .prompt(&turn_prompt("codex", false, Some(&role), "first ask"))
            .await
            .unwrap();
        let (first, _) = turn(&mut codex).await;
        codex.close().await;
        assert!(first.contains("first ask"), "{first}");
        assert!(!first.contains(HARNESS_TOOLS_NOTE), "{first}");
        for agent in ["claude", "codex", "gemini"] {
            assert_eq!(
                turn_prompt(agent, false, None, "x"),
                "x",
                "{agent}: a turn prompt with no role brief is the message"
            );
        }
    }

    /// The tool names an environment notice gives: its guide lines ("- artifact: ...") and its "Also:" list, read from
    /// the tools block alone (the card after it has "- place:" lines of its own).
    fn notice_names(notice: &str) -> Vec<String> {
        let from = notice.find("You are ").unwrap();
        let to = notice
            .find(sequence_core::whereami::RULES)
            .expect("the rules follow the notice");
        let mut names: Vec<String> = vec![];
        for line in notice[from..to].lines() {
            if let Some(rest) = line.strip_prefix("- ") {
                names.push(rest.split(':').next().unwrap().to_string());
            } else if let Some(rest) = line.strip_prefix("Also: ") {
                names.extend(rest.trim_end_matches('.').split(", ").map(String::from));
            }
        }
        names.sort();
        names
    }

    /// A Pilot did not know where it was or how to show a page, so it wrote a file with a shell and said
    /// the chat has no control to open it. Every driver is now told once per session, in its own channel, who it is, where,
    /// and the harness tools by when to use them, built from the tools the run lists (Claude reads the same text in the
    /// `seq` server's instructions: `crates/seq-mcp/tests/harness.rs`).
    #[tokio::test]
    async fn the_environment_notice_reaches_codex_and_acp_in_their_own_channel_and_names_what_the_harness_serves(
    ) {
        use sequence_core::context::{brief_in, Setting, HARNESS_TOOLS_NOTE};
        let dir = scratch("notice-env");
        let store = Store::memory_db().unwrap();
        let thread = store
            .create_thread_as(
                "Tree drawing",
                "codex",
                None,
                "project",
                Some(&dir.to_string_lossy()),
            )
            .unwrap();
        let scope = sequence_core::threadtools::Scope {
            thread_id: thread,
            pilot: "Iris".into(),
            read_only: false,
            on_its_own: false,
        };
        let caps = seq_mcp::Caps {
            worktree: true,
            ..Default::default()
        };
        let notice = seq_mcp::environment_text(&store, &scope, caps, 0, Some(false));
        let served = seq_mcp::served_names(0, seq_mcp::DEFAULT_MAX_DEPTH, caps, Some(false));
        assert_eq!(notice_names(&notice), served, "{notice}");
        for tool in [
            "artifact",
            "delegate",
            "thread_child",
            "approval_ask",
            "show",
        ] {
            assert!(served.contains(&tool.to_string()), "{tool} is served");
        }
        assert!(notice.starts_with(HARNESS_TOOLS_NOTE), "{notice}");
        assert!(
            notice.contains("You are Iris, the agent of a coding thread in Sequence Nova"),
            "{notice}"
        );
        assert!(
            notice.contains(&dir.to_string_lossy().to_string()),
            "{notice}"
        );
        assert!(
            notice.contains("open true shows it beside this chat"),
            "{notice}"
        );
        let role = brief_in(Setting::Session, None);
        // Codex: its own developer message, on thread/start; the first prompt carries no note.
        let capture = dir.join("start.json");
        let mut spec = codex_spec(&dir, Mode::Ask, "t9-codex-notice");
        spec.account.env = vec![(
            "FAKE_CODEX_START".into(),
            capture.to_string_lossy().into_owned(),
        )]
        .into();
        spec.instructions = Some(notice.clone());
        let mut codex = seq_providers::open(isolated(spec)).await.unwrap();
        let prompt = turn_prompt("codex", false, Some(&role), "first ask");
        codex.prompt(&prompt).await.unwrap();
        let (said, _) = turn(&mut codex).await;
        codex.close().await;
        let got: Value = crate::json_from_str(&std::fs::read_to_string(&capture).unwrap()).unwrap();
        assert_eq!(got["developerInstructions"], json!(notice));
        assert!(!said.contains(HARNESS_TOOLS_NOTE), "{said}");
        // An ACP agent has no system field: the first prompt of its session carries it, the next prompts do not.
        let mut spec = SessionSpec::new(
            fake_bin("fake-acp"),
            AccountEnv {
                provider: "gemini".into(),
                ..AccountEnv::default()
            },
        );
        let acp_notice = seq_mcp::environment_notice(&store, &scope, caps, 0, Some(false));
        spec.instructions = Some(acp_notice.clone());
        let block = seq_mcp::thread::scope_block(&store, &scope).unwrap();
        spec.where_block = Some(std::sync::Arc::new(move || Some(block.clone())));
        let mut acp = seq_providers::open(isolated(spec)).await.unwrap();
        acp.prompt(&turn_prompt("gemini", false, Some(&role), "first ask"))
            .await
            .unwrap();
        let (first, _) = turn(&mut acp).await;
        acp.prompt(&turn_prompt("gemini", true, Some(&role), "second ask"))
            .await
            .unwrap();
        let (second, _) = turn(&mut acp).await;
        acp.close().await;
        assert_eq!(first.matches(&acp_notice).count(), 1, "{first}");
        assert!(
            first.find(&acp_notice).unwrap() < first.find(sequence_core::whereami::RULES).unwrap(),
            "stable text first: {first}"
        );
        assert_eq!(
            first.matches(sequence_core::whereami::RULES).count(),
            1,
            "{first}"
        );
        assert!(
            second.contains("second ask")
                && !second.contains(&acp_notice)
                && !second.contains(sequence_core::whereami::RULES),
            "{second}"
        );
        // A run at the depth cap is not told of tools it lacks; a read-only run has no writes.
        let leaf = seq_mcp::environment_text(
            &store,
            &scope,
            caps,
            seq_mcp::DEFAULT_MAX_DEPTH,
            Some(false),
        );
        assert!(
            !notice_names(&leaf).iter().any(|n| n == "delegate"),
            "{leaf}"
        );
        let ro = sequence_core::threadtools::Scope {
            read_only: true,
            ..scope
        };
        let ro_text = seq_mcp::environment_text(&store, &ro, caps, 0, Some(true));
        assert!(!ro_text.contains("- approval_ask"), "{ro_text}");
    }

    /// W6 in the app shell: an ACP chat's first prompt puts the stable environment notice before the rules and card;
    /// the same warm session gets a changed card alone, so the cached stable text is never repeated.
    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn an_acp_chat_gets_the_notice_once_and_a_changed_card_without_the_rules() {
        use sequence_core::context::HARNESS_TOOLS_NOTE;
        use sequence_core::whereami::RULES;
        let dir = scratch("acp-card");
        let acp = fake_bin("fake-acp");
        let app = live_app(&dir, vec![("gemini", acp.clone())]);
        let live = &app.live;
        let thread = thread_of(live, "gemini");
        let first = chat_turn(live, thread, "gemini", &acp, "first ask", vec![]).await;
        assert_eq!(first.outcome, fo::Outcome::Finished, "{}", first.text);
        let note = first
            .text
            .find(HARNESS_TOOLS_NOTE)
            .unwrap_or_else(|| panic!("the first prompt carries the tools note: {}", first.text));
        let who = first
            .text
            .find("You are gemini")
            .unwrap_or_else(|| panic!("the first prompt carries who the agent is: {}", first.text));
        let rules = first
            .text
            .find(RULES)
            .unwrap_or_else(|| panic!("the first prompt carries the rules: {}", first.text));
        assert!(
            note < who && who < rules,
            "stable text first: {}",
            first.text
        );
        assert_eq!(
            first.text.matches("How work shows here:").count(),
            1,
            "{}",
            first.text
        );
        assert_eq!(
            first.text.matches("Where you are:").count(),
            1,
            "{}",
            first.text
        );
        live.store
            .lock()
            .unwrap()
            .create_thread_as("Side card", "codex", Some(thread), "chat", None)
            .unwrap();
        let second = chat_turn(live, thread, "gemini", &acp, "second ask", vec![]).await;
        assert_eq!(second.outcome, fo::Outcome::Finished, "{}", second.text);
        assert!(second.warm, "the second turn took the warm session");
        assert!(
            second.text.contains("Side card"),
            "the changed card reaches the same session: {}",
            second.text
        );
        assert!(
            !second.text.contains("How work shows here:")
                && !second.text.contains(HARNESS_TOOLS_NOTE),
            "the stable text is not repeated: {}",
            second.text
        );
        live.close_sessions();
        let _ = std::fs::remove_dir_all(dir);
    }

    /// An ACP agent's context reaches its thread: a Gemini chat turn whose agent reports 41,000 of 200,000 tokens in
    /// context leaves the thread's context at that, which the card and Details read. Control: an agent that reports
    /// none leaves none.
    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn an_acp_agents_reported_context_is_its_threads() {
        for (tag, usage, want) in [
            ("acp-context", Some("41000/200000"), Some((41_000, 200_000))),
            ("acp-no-context", None, None),
        ] {
            let dir = scratch(tag);
            let env: Vec<(&str, String)> = usage
                .map(|u| ("FAKE_ACP_USAGE", u.to_string()))
                .into_iter()
                .collect();
            let acp = fake_with_env(&dir, "fake-acp", &env);
            let app = live_app(&dir, vec![("gemini", acp.clone())]);
            let live = &app.live;
            let thread = thread_of(live, "gemini");
            let t = chat_turn(live, thread, "gemini", &acp, "hello", vec![]).await;
            assert_eq!(t.outcome, fo::Outcome::Finished, "{}", t.text);
            assert_eq!(
                live.store.lock().unwrap().thread_context(thread),
                want,
                "{usage:?}"
            );
            live.close_sessions();
            let _ = std::fs::remove_dir_all(dir);
        }
    }

    #[test]
    fn an_acp_agent_starts_with_its_acp_switch_before_the_model_flags() {
        let model = vec!["--model".to_string(), "fast-1".to_string()];
        assert_eq!(
            agent_args("gemini", model.clone()),
            ["--experimental-acp", "--model", "fast-1"]
        );
        assert_eq!(agent_args("opencode", vec![]), ["acp"]);
        // Claude and Codex add their own transport flags in their drivers.
        assert_eq!(agent_args("codex", model.clone()), model);
    }

    /// Wave 6: a lead asked for Claude Haiku 5.5 and the side thread ran Sonnet. `delegate` now starts the child CLI
    /// with the flags for what was asked, as `Live::open_in` builds its spec; the fake Claude's init line names the
    /// `--model` it got. The header's label and the marker a reopened thread reads come from the same run.
    /// Native continuation: a finished turn keeps its vendor session for this agent, account and folder; a failed turn drops it.
    #[test]
    fn a_child_that_failed_hit_a_limit_or_was_stopped_never_reads_as_done() {
        use fo::Outcome::*;
        assert_eq!(
            task_result("codex", &Finished, "found X".into()),
            (TaskStatus::Done, "found X".into())
        );
        for (o, want) in [
            (Failed("crashed".into()), "It failed: crashed"),
            (Limit("usage limit".into()), "usage limit and stopped"),
            (Stopped, "stopped before it finished"),
        ] {
            let (st, text) = task_result("codex", &o, String::new());
            assert_eq!(st, TaskStatus::Failed, "{o:?}");
            assert!(text.contains(want), "{text}");
            let (_, with) = task_result("codex", &o, "partial".into());
            assert!(with.starts_with("partial") && with.contains(want));
        }
    }

    /// A side thread on a signed-out Codex handed its lead the provider's raw error, and the lead
    /// printed it in the chat (a URL, a header name, a ray id, a request id). The lead is told what a person is told.
    #[test]
    fn a_signed_out_child_tells_its_lead_in_plain_words() {
        let raw = "unexpected status 401 Unauthorized: Missing bearer or basic authentication in header, url: https://api.openai.com/v1/responses, cf-ray: 9a1b2c3d4e5f-EWR, request id: req_0123456789abcdef";
        for (agent, name) in [
            ("codex", "Codex"),
            ("claude", "Claude"),
            ("gemini", "Gemini CLI"),
        ] {
            let (st, text) = task_result(agent, &fo::Outcome::Failed(raw.into()), String::new());
            assert_eq!(st, TaskStatus::Failed);
            assert_eq!(
                text,
                format!("It failed: {name} is signed out. Connect it in Settings.")
            );
        }
        // Control: a failure that is no sign-in keeps its reason.
        let (_, text) = task_result(
            "codex",
            &fo::Outcome::Failed("crashed".into()),
            String::new(),
        );
        assert_eq!(text, "It failed: crashed");
    }

    #[tokio::test]
    async fn a_finished_turn_keeps_its_session_and_a_failed_one_drops_it() {
        let store = Arc::new(Mutex::new(Store::memory_db().unwrap()));
        let thread = store
            .lock()
            .unwrap()
            .create_thread("t", "claude", None)
            .unwrap();
        let run = |events: Vec<AgentEvent>| {
            let store = store.clone();
            async move {
                let (tx, rx) = mpsc::channel(8);
                for e in events {
                    tx.send(e).await.unwrap();
                }
                drop(tx);
                pump_events_hiding(
                    store,
                    None,
                    thread,
                    "codex".into(),
                    "acc".into(),
                    |_| "acc".into(),
                    rx,
                    |_| true,
                    crate::peers::sanitize::Hide::default(),
                    Some(ResumeContext {
                        agent: "codex".into(),
                        account_id: "acc".into(),
                        cwd: "/p".into(),
                        config_id: "cfg".into(),
                    }),
                )
                .await
                .unwrap();
            }
        };
        let session = AgentEvent::Session {
            session_id: "sid-9".into(),
            model: "m".into(),
        };
        run(vec![
            session.clone(),
            AgentEvent::Done {
                summary: String::new(),
            },
            AgentEvent::Exit {
                code: Some(0),
                duration_ms: 1,
                stderr_tail: String::new(),
                termination: None,
            },
        ])
        .await;
        let got = |s: &Arc<Mutex<Store>>| {
            s.lock()
                .unwrap()
                .resume_for(thread, "codex", "acc", "/p", "cfg")
                .unwrap()
        };
        assert_eq!(got(&store).as_deref(), Some("sid-9"));
        store.lock().unwrap().clear_resume(thread).unwrap();
        run(vec![
            session.clone(),
            AgentEvent::Done {
                summary: String::new(),
            },
        ])
        .await;
        assert_eq!(
            got(&store),
            None,
            "Done without a successful Exit is not durable completion"
        );
        run(vec![
            session.clone(),
            AgentEvent::Done {
                summary: String::new(),
            },
            AgentEvent::Error {
                message: "late failure".into(),
            },
        ])
        .await;
        assert_eq!(
            got(&store),
            None,
            "a later error must cancel a Done candidate"
        );
        run(vec![
            session.clone(),
            AgentEvent::Done {
                summary: String::new(),
            },
            AgentEvent::Exit {
                code: Some(7),
                duration_ms: 1,
                stderr_tail: String::new(),
                termination: None,
            },
        ])
        .await;
        assert_eq!(
            got(&store),
            None,
            "a failed final exit must not keep a session"
        );
        run(vec![AgentEvent::Error {
            message: "gone".into(),
        }])
        .await;
        assert_eq!(got(&store), None);
    }

    #[tokio::test]
    async fn failed_resume_record_write_overrides_an_earlier_done_event() {
        let dir = scratch("resume-write-failure");
        let db = dir.join("sequence.db");
        let store = Arc::new(Mutex::new(Store::open(&db).unwrap()));
        let thread = store
            .lock()
            .unwrap()
            .create_thread("t", "codex", None)
            .unwrap();
        let raw = rusqlite::Connection::open(&db).unwrap();
        raw.execute_batch("CREATE TRIGGER no_resume BEFORE INSERT ON app_kv WHEN NEW.key LIKE 'resume.%' BEGIN SELECT RAISE(ABORT, 'disk is full'); END;")
            .unwrap();
        let (tx, rx) = mpsc::channel(8);
        for event in [
            AgentEvent::Session {
                session_id: "sid-1".into(),
                model: "m".into(),
            },
            AgentEvent::Done {
                summary: String::new(),
            },
            AgentEvent::Exit {
                code: Some(0),
                duration_ms: 1,
                stderr_tail: String::new(),
                termination: None,
            },
        ] {
            tx.send(event).await.unwrap();
        }
        drop(tx);
        let result = pump_events_hiding(
            store.clone(),
            None,
            thread,
            "codex".into(),
            "acc".into(),
            |_| "acc".into(),
            rx,
            |_| true,
            crate::peers::sanitize::Hide::default(),
            Some(ResumeContext {
                agent: "codex".into(),
                account_id: "acc".into(),
                cwd: "/p".into(),
                config_id: "cfg".into(),
            }),
        )
        .await;
        assert!(result.is_err_and(|e| e.contains("disk is full")));
        assert_eq!(
            store
                .lock()
                .unwrap()
                .resume_for(thread, "codex", "acc", "/p", "cfg")
                .unwrap(),
            None
        );
        drop(raw);
        let _ = std::fs::remove_dir_all(dir);
    }

    /// A model the CLI discovered and the picker shows is valid for delegate, while the static registry alone still
    /// refuses a made-up safe id before a child thread exists.
    /// The harness door itself: a model the connected CLI discovered (and the picker can show) resolves for `delegate`.
    /// The static registry still refuses it, so this cannot pass by falling back to the built-in list.
    #[tokio::test]
    async fn delegate_accepts_a_discovered_model_the_picker_can_show() {
        let dir = scratch("delegate-discovered-model");
        let base = sequence_core::providers::registry();
        let claude = base.provider("claude").unwrap();
        let mut next = claude.models[0].clone();
        next.id = "claude-next".into();
        next.name = "Next 1".into();
        next.label = None;
        next.efforts = vec!["low".into()];
        let mut cache = seq_providers::models::Cache::default();
        cache.providers.insert(
            "claude".into(),
            seq_providers::models::CacheEntry {
                at_ms: 1,
                version: None,
                models: vec![next],
            },
        );
        cache
            .save(&seq_providers::models::cache_path(&dir.join("data")))
            .unwrap();
        let task = DelegateArgs {
            model: Some("Next 1".into()),
            effort: Some("low".into()),
            ..DelegateArgs::new("claude", "look")
        };
        assert!(
            delegation_run(&task).is_err(),
            "control: the static registry does not name it"
        );

        let app = live_app(&dir, vec![("claude", fake_bin("fake-claude"))]);
        let live = &app.live;
        let lead = live
            .store
            .lock()
            .unwrap()
            .create_thread("lead", "claude", None)
            .unwrap();
        live.runs.lock().unwrap().insert("lead-run".into(), lead);
        live.hub.set_run_mode("lead-run", Mode::Auto);
        let caller = Caller {
            run_id: "lead-run".into(),
            depth: 0,
        };
        let h = AppHarness(live.clone());
        let id = h.delegate(&caller, &task).await.unwrap();
        let done = h.await_task(&caller, &id, 30_000).await.unwrap();
        assert_eq!(done.status, TaskStatus::Done, "{done:?}");
        assert_eq!(done.model.as_deref(), Some("Next 1"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[tokio::test]
    async fn a_delegated_claude_thread_starts_on_the_model_the_lead_asked_for() {
        let task = DelegateArgs {
            model: Some("Claude Haiku 5.5".into()),
            effort: Some("low".into()),
            ..DelegateArgs::new("claude", "summarize the diff")
        };
        let run = delegation_run(&task).unwrap();
        let mut spec = SessionSpec::new(
            fake_bin("fake-claude"),
            AccountEnv {
                provider: "claude".into(),
                ..AccountEnv::default()
            },
        );
        spec.args = agent_args("claude", run.args.clone());
        let mut s = seq_providers::open(isolated(spec)).await.unwrap();
        s.prompt("summarize the diff").await.unwrap();
        let (_, evs) = turn(&mut s).await;
        s.close().await;
        let ran = evs.iter().find_map(|e| match e {
            AgentEvent::Session { model, .. } => Some(model.clone()),
            _ => None,
        });
        assert_eq!(ran.as_deref(), Some("claude-haiku-5-5"));
        assert_eq!(run.label.as_deref(), Some("Haiku 5.5"));
        let mark: Value = crate::json_from_str(&model_marker(&run).unwrap()).unwrap();
        assert_eq!(
            mark,
            json!({"type": "model", "model": "claude-haiku-5-5", "effort": "low", "label": "Haiku 5.5"})
        );
        // Nothing asked: no flags and no marker (the CLI's own default, as before).
        let plain = delegation_run(&DelegateArgs::new("claude", "x")).unwrap();
        assert!(plain.args.is_empty() && model_marker(&plain).is_none());
        // A read-only child with no model named starts on Haiku 5.5; a named model still wins.
        let reader = DelegateArgs {
            readonly: true,
            ..DelegateArgs::new("claude", "look")
        };
        assert_eq!(
            delegation_run(&reader).unwrap().model.as_deref(),
            Some("claude-haiku-5-5")
        );
        let named = DelegateArgs {
            model: Some("opus".into()),
            ..reader
        };
        assert_ne!(
            delegation_run(&named).unwrap().model.as_deref(),
            Some("claude-haiku-5-5")
        );
        // A model that cannot run is refused before any thread exists.
        let bad = DelegateArgs {
            model: Some("not a model".into()),
            ..DelegateArgs::new("claude", "x")
        };
        assert!(delegation_run(&bad).unwrap_err().contains("has no model"));
        assert_eq!(
            delegation_title("Draft the landing page copy. Then review it."),
            "Draft the landing page copy"
        );
    }

    #[tokio::test]
    async fn codex_gets_the_harness_server_and_the_runs_sandbox_at_thread_start() {
        let dir = scratch("codex-start");
        let capture = dir.join("start.json");
        let mut spec = codex_spec(&dir, Mode::Ask, "t9-codex-1");
        spec.account.env = vec![(
            "FAKE_CODEX_START".into(),
            capture.to_string_lossy().into_owned(),
        )]
        .into();
        let mut s = seq_providers::open(isolated(spec)).await.unwrap();
        s.close().await;
        let got: Value = crate::json_from_str(&std::fs::read_to_string(&capture).unwrap()).unwrap();
        assert_eq!(got["cwd"], dir.to_string_lossy().as_ref());
        assert_eq!(
            (&got["approvalPolicy"], &got["sandbox"]),
            (&json!("on-request"), &json!("workspace-write"))
        );
        assert_eq!(
            got["config"]["mcp_servers.seq"],
            json!({"command": "C:/sequence/seqd.exe", "args": ["mcp", "--socket", "C:/sequence/approvals.sock", "--run", "t9-codex-1", "--depth", "0"]})
        );
        // Claude gets its server through --mcp-config instead: nothing is added to its spec here.
        let mut claude = SessionSpec::new(PathBuf::new(), AccountEnv::default());
        configure_harness_mcp(
            &mut claude,
            "claude",
            std::path::Path::new("s"),
            std::path::Path::new("k"),
            "r",
            0,
        );
        assert!(claude.mcp_servers.is_empty());
    }

    /// A connector reaches each agent by its own mechanism, as a `seqd connector-run` line with no secret in it; only
    /// Nova's list is Claude's `--strict-mcp-config` and Codex's whole table.
    #[test]
    fn connectors_join_seq_for_every_provider() {
        use sequence_core::connectors as cx;
        let c = cx::validate(
            &cx::Draft {
                name: "GitHub".into(),
                command: "npx".into(),
                ..Default::default()
            },
            &[cx::SecretValue {
                key: "GITHUB_TOKEN".into(),
                place: cx::Place::Env,
                value: "ghp_PLANTED_1".into(),
            }],
            &[],
        )
        .unwrap();
        let l = vec![cx::launch(&c, "C:/sequence/seqd.exe", "k", Some("r"))];
        // Claude: merged into --mcp-config, seq kept.
        let mut claude = SessionSpec::new(PathBuf::new(), AccountEnv::default());
        claude.args = vec![
            "--mcp-config".into(),
            seq_mcp::claude_mcp_config("seqd", "k", "r", 0),
        ];
        configure_connectors(&mut claude, "claude", &l, false);
        let cfg: Value = crate::json_from_str(&claude.args[1]).unwrap();
        assert_eq!(cfg["mcpServers"]["seq"]["command"], "seqd");
        assert_eq!(cfg["mcpServers"]["seqc_github"]["args"][0], "connector-run");
        assert!(!claude.args.contains(&"--strict-mcp-config".to_string()));
        configure_connectors(&mut claude, "claude", &[], true);
        assert!(claude.args.contains(&"--strict-mcp-config".to_string()));
        assert!(claude.mcp_servers.is_empty());
        // Codex and an ACP agent: next to seq in mcp_servers.
        for agent in ["codex", "gemini"] {
            let mut spec = SessionSpec::new(PathBuf::new(), AccountEnv::default());
            configure_harness_mcp(
                &mut spec,
                agent,
                std::path::Path::new("C:/sequence/seqd.exe"),
                std::path::Path::new("k"),
                "r",
                0,
            );
            configure_connectors(&mut spec, agent, &l, true);
            let names: Vec<&str> = spec.mcp_servers.iter().map(|m| m.name.as_str()).collect();
            assert_eq!(names, ["seq", "seqc_github"], "{agent}");
            assert!(spec.mcp_strict);
            assert!(spec.mcp_servers[1].env.is_empty());
            assert!(!format!("{spec:?}").contains("ghp_PLANTED_1"), "{agent}");
            let p = seq_providers::codex::thread_start_params(&spec);
            if agent == "codex" {
                assert_eq!(
                    p["config"]["mcp_servers"]["seqc_github"]["command"],
                    "C:/sequence/seqd.exe"
                );
            }
        }
        assert!(!claude.args.join(" ").contains("ghp_PLANTED_1"));
    }

    #[tokio::test]
    async fn codex_in_a_project_chat_can_write_files_in_the_project() {
        // Observed: Codex said it "could not save the artifact because this workspace is read-only". The app passed no
        // sandbox, so Codex fell back to read-only for a folder it does not trust (the fake does the same).
        let dir = scratch("codex-write");
        let mut spec = codex_spec(&dir, Mode::Auto, "t10-codex-1");
        spec.permission = None;
        let mut s = seq_providers::open(isolated(spec)).await.unwrap();
        s.prompt("save notes").await.unwrap();
        assert!(
            turn(&mut s).await.0.contains("read-only"),
            "control: no sandbox, no write"
        );
        s.close().await;
        assert!(!dir.join("notes.md").exists());
        // With the run's mode mapped (Auto: workspace-write in the project folder) the file lands in the project.
        let mut s = seq_providers::open(isolated(codex_spec(&dir, Mode::Auto, "t10-codex-2")))
            .await
            .unwrap();
        s.prompt("save notes").await.unwrap();
        assert!(turn(&mut s).await.0.contains("saved notes.md"));
        s.close().await;
        assert_eq!(
            std::fs::read_to_string(dir.join("notes.md")).unwrap(),
            "# Notes\n"
        );
    }

    #[test]
    fn artifact_events_keep_their_stored_identity_when_delivery_is_delayed() {
        let store = Arc::new(Mutex::new(Store::memory_db().unwrap()));
        let thread = store
            .lock()
            .unwrap()
            .create_thread("t", "claude", None)
            .unwrap();
        let first = store
            .lock()
            .unwrap()
            .add_artifact(thread, "page", "Page", "", "html", "html", "one")
            .unwrap();
        let second = store
            .lock()
            .unwrap()
            .add_artifact(thread, "page", "Page", "", "html", "html", "two")
            .unwrap();
        let emitted = Mutex::new(Vec::new());
        let mut agent = "claude".to_string();
        let mut account = String::new();
        let mut session = String::new();
        let mut model = String::new();
        let mut viewer = true;
        for row in [&first, &second, &second] {
            let ev = AgentEvent::Artifact {
                artifact_id: Some(row.id),
                version: Some(row.version),
                key: row.key.clone(),
                title: row.title.clone(),
                path: row.path.clone(),
                kind: row.kind.clone(),
                language: row.language.clone(),
                content: row.content.clone(),
            };
            process_live_event(
                ev,
                None,
                seq_usage::RunClass::ChatTurn,
                &store,
                &None,
                thread,
                &mut agent,
                &mut account,
                &|_| String::new(),
                "d0",
                &mut session,
                &mut model,
                &crate::peers::sanitize::Hide::default(),
                None,
                &mut viewer,
                &|ev| {
                    emitted.lock().unwrap().push(ev);
                    true
                },
            )
            .unwrap();
        }
        assert_eq!(store.lock().unwrap().artifacts(thread).unwrap().len(), 2);
        let events = emitted.lock().unwrap();
        assert!(
            matches!(&events[0], AgentEvent::Artifact { artifact_id: Some(id), version: Some(1), .. } if *id == first.id)
        );
        assert!(
            matches!(&events[1], AgentEvent::Artifact { artifact_id: Some(id), version: Some(2), .. } if *id == second.id)
        );
        assert!(
            matches!(&events[2], AgentEvent::Artifact { artifact_id: Some(id), version: Some(2), .. } if *id == second.id)
        );
    }

    /// A turn that loses its sign-in mid-run gets the same plain line a start failure gets, with the provider's
    /// own error kept underneath — not the raw "401" alone. What the thread keeps is the same wording.
    #[test]
    fn a_mid_turn_auth_error_is_worded_like_a_start_failure() {
        let store = Arc::new(Mutex::new(Store::memory_db().unwrap()));
        let thread = store
            .lock()
            .unwrap()
            .create_thread("t", "claude", None)
            .unwrap();
        let emitted = Mutex::new(Vec::new());
        let mut agent = "claude".to_string();
        let mut account = String::new();
        let mut session = String::new();
        let mut model = String::new();
        let mut viewer = true;
        process_live_event(
            AgentEvent::Error {
                message: "API Error: 401 authentication_error: Invalid API key".into(),
            },
            None,
            seq_usage::RunClass::ChatTurn,
            &store,
            &None,
            thread,
            &mut agent,
            &mut account,
            &|_| String::new(),
            "d0",
            &mut session,
            &mut model,
            &crate::peers::sanitize::Hide::default(),
            None,
            &mut viewer,
            &|ev| {
                emitted.lock().unwrap().push(ev);
                true
            },
        )
        .unwrap();
        let want = "Claude is signed out. Connect it in Settings.\nAPI Error: 401 authentication_error: Invalid API key";
        {
            let events = emitted.lock().unwrap();
            assert!(
                events
                    .iter()
                    .any(|e| matches!(e, AgentEvent::Error { message } if message == want)),
                "{events:?}"
            );
        }
        let kept = store.lock().unwrap().messages(thread, 0, 10).unwrap();
        assert!(
            kept.iter().any(|m| {
                m.body
                    .contains("Claude is signed out. Connect it in Settings.")
                    && m.body.contains("API Error: 401 authentication_error")
            }),
            "the stored event carries the same wording: {kept:?}"
        );
        // A second auth-shaped error is not wrapped twice.
        let mut viewer = true;
        process_live_event(
            AgentEvent::Error {
                message: want.into(),
            },
            None,
            seq_usage::RunClass::ChatTurn,
            &store,
            &None,
            thread,
            &mut agent,
            &mut account,
            &|_| String::new(),
            "d0",
            &mut session,
            &mut model,
            &crate::peers::sanitize::Hide::default(),
            None,
            &mut viewer,
            &|ev| {
                emitted.lock().unwrap().push(ev);
                true
            },
        )
        .unwrap();
        let events = emitted.lock().unwrap();
        assert_eq!(
            events
                .iter()
                .filter(|e| matches!(e, AgentEvent::Error { message } if message == want))
                .count(),
            2,
            "{events:?}"
        );
    }

    /// `artifact {open: true}`: a page opens the pane's Preview, anything else its Files outputs.
    #[test]
    fn an_opened_artifact_names_the_surface_its_kind_shows_in() {
        let r = |kind: &str| ArtifactRef {
            id: "tiers".into(),
            version: 2,
            title: "Tiers".into(),
            kind: kind.into(),
        };
        assert_eq!(
            open_payload(7, &r("html")),
            json!({"thread_id": 7, "surface": "preview", "key": "tiers", "version": 2})
        );
        assert_eq!(
            open_payload(7, &r("page"))["surface"],
            "preview",
            "a page opens where a page reads"
        );
        for kind in ["markdown", "text"] {
            assert_eq!(open_payload(7, &r(kind))["surface"], "outputs", "{kind}");
        }
        let args: ArtifactArgs =
            serde_json::from_value(json!({"title": "t", "kind": "html", "content": "x"})).unwrap();
        assert!(
            !args.open,
            "a call that does not ask to open leaves the pane alone"
        );
    }

    /// W2: `artifact {id: <absolute path>}` shows a page the run wrote on disk in Nova's own Preview: stored under its
    /// path (the same key the run's own write of it has), its chip in the chat, the pane told to open on it. A path that
    /// is not an html file is refused with what to fix.
    #[tokio::test]
    async fn an_artifact_path_shows_a_local_page_in_the_preview() {
        let store = Arc::new(Mutex::new(Store::memory_db().unwrap()));
        let thread = store
            .lock()
            .unwrap()
            .create_thread("tree", "claude", None)
            .unwrap();
        let (hub, _asks) = ApprovalHub::new(Mode::Auto);
        let run_id = "artifact-path-test";
        let (tx, mut rx) = mpsc::channel(8);
        hub.attach(run_id, tx);
        let dir = std::env::temp_dir().join(format!("w2-artifact-path-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let dir = std::fs::canonicalize(&dir).unwrap();
        store
            .lock()
            .unwrap()
            .set_thread_project(thread, Some(&dir.to_string_lossy()))
            .unwrap();
        let page = dir.join("tree-sketch.html");
        std::fs::write(&page, "<h1>Tree</h1>").unwrap();
        let path = page.to_string_lossy().into_owned();
        let args: ArtifactArgs =
            serde_json::from_value(json!({"id": path, "kind": "html", "content": ""})).unwrap();
        let r = publish_artifact(&store, &hub, Some(thread), run_id, args)
            .await
            .unwrap();
        assert_eq!(
            (r.id.as_str(), r.kind.as_str(), r.title.as_str()),
            (path.as_str(), "html", "tree-sketch")
        );
        assert_eq!(
            open_payload(thread, &r)["surface"],
            "preview",
            "the pane opens on Preview"
        );
        let ev = rx.recv().await.unwrap();
        assert!(
            matches!(&ev, AgentEvent::Artifact { path: p, content, .. } if *p == path && content == "<h1>Tree</h1>"),
            "{ev:?}"
        );
        let stored = store.lock().unwrap().artifacts(thread).unwrap();
        assert_eq!(
            stored
                .iter()
                .map(|a| (a.path.as_str(), a.kind.as_str()))
                .collect::<Vec<_>>(),
            [(path.as_str(), "html")]
        );
        std::fs::write(dir.join("notes.txt"), "x").unwrap();
        let txt = dir.join("notes.txt").to_string_lossy().into_owned();
        let bad: ArtifactArgs =
            serde_json::from_value(json!({"id": txt, "kind": "html", "content": ""})).unwrap();
        let e = publish_artifact(&store, &hub, Some(thread), run_id, bad)
            .await
            .unwrap_err();
        assert!(e.to_string().contains(".html"), "{e}");
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// DECISIONS.md: a page outside its folder beside it, never the outside browser. The harness copies the file into
    /// the thread's artifact store as a snapshot, so the preview never reads its neighbours. A symlink is followed only
    /// far enough to prove the target is itself an html page; a non-page, a missing file and an empty or oversized page
    /// are refused before anything is kept.
    #[tokio::test]
    async fn an_artifact_path_outside_the_folder_is_snapshotted_and_non_pages_are_refused() {
        let store = Arc::new(Mutex::new(Store::memory_db().unwrap()));
        let thread = store
            .lock()
            .unwrap()
            .create_thread("tree", "claude", None)
            .unwrap();
        let (hub, _asks) = ApprovalHub::new(Mode::Auto);
        let run_id = "artifact-outside-test";
        let (tx, _rx) = mpsc::channel(8);
        hub.attach(run_id, tx);
        let root = std::env::temp_dir().join(format!("w2-artifact-outside-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let (folder, outside) = (root.join("project"), root.join("outside"));
        std::fs::create_dir_all(&folder).unwrap();
        std::fs::create_dir_all(&outside).unwrap();
        std::fs::write(outside.join("secret.html"), "<p>secret</p>").unwrap();
        std::fs::write(outside.join("token"), "secret").unwrap();
        std::fs::write(folder.join("page.html"), "<h1>Page</h1>").unwrap();
        #[cfg(unix)]
        {
            std::os::unix::fs::symlink(outside.join("secret.html"), folder.join("link.html"))
                .unwrap();
            std::os::unix::fs::symlink(outside.join("token"), folder.join("token.html")).unwrap();
        }
        let publish = |path: std::path::PathBuf| {
            let (store, hub) = (store.clone(), &hub);
            async move {
                let args: ArtifactArgs = serde_json::from_value(
                    json!({"id": path.to_string_lossy(), "kind": "html", "content": ""}),
                )
                .unwrap();
                publish_artifact(&store, hub, Some(thread), run_id, args).await
            }
        };
        // No project folder is needed: the snapshot lives in the thread's artifact store.
        let first = publish(outside.join("secret.html")).await.unwrap();
        assert_eq!(first.title, "secret");
        store
            .lock()
            .unwrap()
            .set_thread_project(thread, Some(&folder.to_string_lossy()))
            .unwrap();
        std::fs::write(outside.join("secret.html"), "<p>secret v2</p>").unwrap();
        let walked = publish(folder.join("..").join("outside").join("secret.html"))
            .await
            .unwrap();
        assert_eq!(
            walked.version, 2,
            "the same page is snapshotted again as its next version"
        );
        #[cfg(unix)]
        {
            let linked = publish(folder.join("link.html")).await.unwrap();
            assert_eq!(linked.title, "secret");
            let e = publish(folder.join("token.html")).await.unwrap_err();
            assert!(
                e.to_string().contains(".html"),
                "a symlink to a non-page is refused: {e}"
            );
        }
        let missing = publish(outside.join("missing.html")).await.unwrap_err();
        assert!(missing.to_string().contains("cannot read"), "{missing}");
        std::fs::write(
            outside.join("big.html"),
            "x".repeat(sequence_core::artifacts::MAX_BYTES + 1),
        )
        .unwrap();
        let big = publish(outside.join("big.html")).await.unwrap_err();
        assert!(
            big.to_string().contains("at most"),
            "oversized page refused before it is read: {big}"
        );
        let kept = store.lock().unwrap().artifacts(thread).unwrap();
        assert!(
            kept.iter()
                .all(|a| a.content.starts_with("<p>secret") || a.content == "<h1>Page</h1>"),
            "{kept:?}"
        );
        assert!(
            kept.iter().any(|a| a.content == "<p>secret</p>"),
            "the outside page is the stored snapshot"
        );
        assert!(
            kept.iter().any(|a| a.content == "<p>secret v2</p>"),
            "the second snapshot is stored"
        );
        let r = publish(folder.join("page.html")).await.unwrap();
        assert_eq!(r.title, "page");
        let _ = std::fs::remove_dir_all(&root);
    }

    /// `show {kind: "page"}` keeps the page as a `page` artifact: the same key again is its next version.
    #[tokio::test]
    async fn a_shown_page_is_kept_as_a_versioned_page() {
        let store = Arc::new(Mutex::new(Store::memory_db().unwrap()));
        let thread = store
            .lock()
            .unwrap()
            .create_thread("lead", "claude", None)
            .unwrap();
        let (hub, _asks) = ApprovalHub::new(Mode::Auto);
        let run_id = "page-run-test";
        let (tx, mut rx) = mpsc::channel(8);
        hub.attach(run_id, tx);
        let show = |text: &str| {
            let data = json!({"title": "Launch report", "key": "launch", "blocks": [{"kind": "text", "data": {"text": text}}]});
            let p = sequence_core::artifacts::page_from_show(&data).unwrap();
            ArtifactArgs {
                id: Some(p.key),
                title: Some(p.title),
                kind: "page".into(),
                content: p.content,
                open: false,
            }
        };
        let r1 = publish_artifact(&store, &hub, Some(thread), run_id, show("v1"))
            .await
            .unwrap();
        let r2 = publish_artifact(&store, &hub, Some(thread), run_id, show("v2"))
            .await
            .unwrap();
        assert_eq!(
            (r1.id.as_str(), r1.version, r2.version, r2.kind.as_str()),
            ("launch", 1, 2, "page")
        );
        assert!(
            matches!(rx.recv().await.unwrap(), AgentEvent::Artifact { kind, .. } if kind == "page")
        );
        let stored = store.lock().unwrap().artifacts(thread).unwrap();
        assert!(
            stored.iter().all(|a| a.kind == "page" && a.key == "launch"),
            "{stored:?}"
        );
    }

    #[tokio::test]
    async fn a_published_artifact_is_stored_once_and_opens_in_the_runs_chat() {
        let store = Arc::new(Mutex::new(Store::memory_db().unwrap()));
        let (parent, thread) = {
            let s = store.lock().unwrap();
            let parent = s.create_thread("lead", "claude", None).unwrap();
            let child = s.create_thread("task", "codex", Some(parent)).unwrap();
            (parent, child)
        };
        let (hub, _asks) = ApprovalHub::new(Mode::Auto);
        let run_id = "artifact-run-test";
        let (tx, mut rx) = mpsc::channel(8);
        hub.attach(run_id, tx);
        let page = |content: &str| ArtifactArgs {
            id: None,
            title: Some("Sequence landing page".into()),
            kind: "html".into(),
            content: content.into(),
            open: false,
        };
        let r = publish_artifact(&store, &hub, Some(thread), run_id, page("<h1>v1</h1>"))
            .await
            .unwrap();
        assert_eq!((r.id.as_str(), r.version), ("sequence-landing-page", 1));
        // The chat gets the artifact event: its chip, and the pane opens on it.
        let ev = rx.recv().await.unwrap();
        assert!(
            matches!(&ev, AgentEvent::Artifact { key, content, path, .. } if key == "sequence-landing-page" && content == "<h1>v1</h1>" && path.is_empty()),
            "{ev:?}"
        );
        // The pump records that event too: still one version.
        let (ptx, prx) = mpsc::channel(4);
        ptx.send(ev).await.unwrap();
        drop(ptx);
        pump_events_hiding_for_run(
            run_id.into(),
            seq_usage::RunClass::ChatTurn,
            store.clone(),
            None,
            thread,
            "codex".into(),
            "a".into(),
            |_| "a".into(),
            prx,
            |_| true,
            crate::peers::sanitize::Hide::default(),
            None,
            None,
        )
        .await
        .unwrap();
        assert_eq!(store.lock().unwrap().artifacts(thread).unwrap().len(), 1);
        let proof = store
            .lock()
            .unwrap()
            .run_proof_snapshot(run_id, thread)
            .unwrap();
        assert_eq!(
            proof.artifacts.len(),
            1,
            "direct publish and pump share one attributed row"
        );
        // A report collected only after the pump drains includes the final artifact event.
        let report = sequence_core::runs::report_to_parent(
            &store.lock().unwrap(),
            thread,
            parent,
            "codex",
            "task",
            "finished",
            None,
        )
        .unwrap();
        assert_eq!(report.artifacts.len(), 1);
        assert_eq!(report.artifacts[0].key, "sequence-landing-page");
        // A new version by id; a run the app does not know is refused and stores nothing.
        let mut next = page("<h1>v2</h1>");
        next.id = Some(r.id.clone());
        let r2 = publish_artifact(&store, &hub, Some(thread), run_id, next)
            .await
            .unwrap();
        assert_eq!(r2.version, 2);
        assert!(
            publish_artifact(&store, &hub, None, "ghost", page("<p>x</p>"))
                .await
                .is_err()
        );
        assert_eq!(store.lock().unwrap().artifacts(thread).unwrap().len(), 2);
        // Cards: a good one reaches the chat, a bad one or a run with no chat is refused.
        let card = json!({"title": "Launch", "items": [{"label": "Draft", "state": "done"}]});
        let _ = rx.recv().await; // the v2 artifact event
        show_card(&hub, Some(thread), run_id, "checklist", &card)
            .await
            .unwrap();
        assert!(
            matches!(rx.recv().await, Some(AgentEvent::Widget { kind, .. }) if kind == "checklist")
        );
        assert!(show_card(
            &hub,
            Some(thread),
            run_id,
            "checklist",
            &json!({"items": 3})
        )
        .await
        .is_err());
        assert!(show_card(&hub, None, "nobody", "checklist", &card)
            .await
            .is_err());
        // Slice 7c: a link to a file opens beside the run's thread, so it is a place only when the card has one.
        let beside = json!({"items": [{"label": "Form", "href": "sequence://file/src/form.tsx"}]});
        assert!(show_card(&hub, None, run_id, "links", &beside)
            .await
            .is_err());
        show_card(&hub, Some(thread), run_id, "links", &beside)
            .await
            .unwrap();
        assert!(
            matches!(rx.recv().await, Some(AgentEvent::Widget { kind, .. }) if kind == "links")
        );
        hub.detach(run_id);
        assert!(
            publish_artifact(&store, &hub, Some(thread), run_id, page("<p>late</p>"))
                .await
                .is_err()
        );
        assert_eq!(
            store
                .lock()
                .unwrap()
                .run_proof_snapshot(run_id, thread)
                .unwrap()
                .artifacts
                .len(),
            2
        );
    }

    #[tokio::test]
    async fn an_agent_mentioned_in_a_chat_answers_on_the_same_thread_with_the_other_agents_replies()
    {
        // "@codex ..." in a chat Claude answered: Codex runs on the same store thread (its own run id), and its prompt
        // carries Claude's reply through the packed history, so the agents share the conversation.
        let store = Arc::new(Mutex::new(Store::memory_db().unwrap()));
        let thread = store
            .lock()
            .unwrap()
            .create_thread("Landing page", "claude", None)
            .unwrap();
        store
            .lock()
            .unwrap()
            .add_message(thread, "user", "text", "draft the landing page copy")
            .unwrap();
        let mut claude = seq_providers::open(isolated(SessionSpec::new(
            fake_bin("fake-claude"),
            AccountEnv {
                provider: "claude".into(),
                ..AccountEnv::default()
            },
        )))
        .await
        .unwrap();
        claude.prompt("draft the landing page copy").await.unwrap();
        let (_, evs) = turn(&mut claude).await;
        claude.close().await;
        let (tx, rx) = mpsc::channel(64);
        for e in evs {
            tx.send(e).await.unwrap();
        }
        drop(tx);
        pump_events(
            store.clone(),
            None,
            thread,
            "claude".into(),
            "a".into(),
            |_| "a".into(),
            rx,
            |_| true,
        )
        .await;
        // The mention turn, as run_agent packs it for the agent named.
        let ask = "@codex launch a subagent to build an artifact landing page";
        let prompt = {
            let s = store.lock().unwrap();
            let hist = s.text_messages(thread, 4000).unwrap();
            s.add_message(thread, "user", "text", ask).unwrap();
            sequence_core::context::with_preamble(
                sequence_core::group::role_brief("coding"),
                &sequence_core::context::pack(&[], &hist, ask, 24_000).prompt,
            )
        };
        let runs = sequence_core::runs::RunRegistry::default();
        let (lead_run, codex_run) = (runs.run_id(thread, "claude"), runs.run_id(thread, "codex"));
        assert_ne!(
            lead_run, codex_run,
            "each agent has its own run on the thread"
        );
        let dir = scratch("mention");
        let mut codex = seq_providers::open(isolated(codex_spec(&dir, Mode::Auto, &codex_run)))
            .await
            .unwrap();
        codex.prompt(&prompt).await.unwrap();
        let (said, _) = turn(&mut codex).await;
        codex.close().await;
        assert!(said.contains("got: <sequence>"), "{said}");
        assert!(said.contains("Your role in this chat is coding"), "{said}");
        assert!(
            said.contains("agent: config_dir= got: draft the landing page copy"),
            "Claude's reply is in Codex's history: {said}"
        );
        assert!(said.contains(ask), "{said}");
    }

    #[tokio::test]
    async fn live_open_passes_seqd_mcp_to_acp_sessions() {
        let seqd = PathBuf::from("C:/sequence/seqd.exe");
        let socket = PathBuf::from("C:/sequence/test.sock");
        let mut spec = SessionSpec::new(
            PathBuf::new(),
            AccountEnv {
                provider: "gemini".into(),
                ..AccountEnv::default()
            },
        );
        configure_harness_mcp(&mut spec, "gemini", &seqd, &socket, "run-abc", 1);
        let fake = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../../tests/fixtures/fake-bins/fake-acp")
            .with_extension(if cfg!(windows) { "cmd" } else { "" });
        spec.program = fake;
        let mut session = seq_providers::open(isolated(spec)).await.unwrap();
        session.prompt("mcp").await.unwrap();
        let mut text = String::new();
        loop {
            match tokio::time::timeout(std::time::Duration::from_secs(5), session.events().recv())
                .await
                .unwrap()
                .unwrap()
            {
                AgentEvent::Text { delta } => text.push_str(&delta),
                AgentEvent::Done { .. } => break,
                _ => {}
            }
        }
        let got: Value = crate::json_from_str(text.rsplit(" mcp=").next().unwrap()).unwrap();
        assert_eq!(
            got,
            json!([{
                "name": "seq",
                "command": "C:/sequence/seqd.exe",
                "args": ["mcp", "--socket", "C:/sequence/test.sock", "--run", "run-abc", "--depth", "1"],
                "env": []
            }])
        );
        session.close().await;
    }

    /// The pump keeps a proof row for every finished step (docs/TRACE.md): the model the session named, the stream's hash
    /// of the whole output, and a copy with the home folder hidden by the peers scrubber and secrets redacted. What the page
    /// is sent never carries the output; a running step keeps no row.
    #[tokio::test]
    async fn the_pump_keeps_a_scrubbed_proof_row_for_each_finished_step() {
        let store = Arc::new(Mutex::new(Store::memory_db().unwrap()));
        let thread = store
            .lock()
            .unwrap()
            .create_thread("t", "claude", None)
            .unwrap();
        let out = "running 1 test\ntest result: ok. 1 passed; 0 failed\nC:\\Users\\alex\\code\\x\\a.rs password=hunter2";
        let step = |status, output: Option<&str>| AgentEvent::Step {
            place: None,
            kind: sequence_core::StepKind::Term,
            label: "Ran".into(),
            target: "cargo test".into(),
            status,
            id: Some("toolu_1".into()),
            detail: None,
            added: None,
            removed: None,
            patch: None,
            exit_code: output.map(|_| 0),
            output_hash: output.map(|o| sequence_core::proof::sha256_hex(o.as_bytes())),
            duration_ms: output.map(|_| 1200),
            output: output.map(String::from),
            output_bytes: None,
            tool: None,
        };
        let (tx, rx) = mpsc::channel(8);
        tx.send(AgentEvent::Session {
            session_id: "s".into(),
            model: "Opus 5.5".into(),
        })
        .await
        .unwrap();
        tx.send(step(sequence_core::StepStatus::Running, None))
            .await
            .unwrap();
        tx.send(step(sequence_core::StepStatus::Done, Some(out)))
            .await
            .unwrap();
        drop(tx);
        let sent = Arc::new(Mutex::new(vec![]));
        let seen = sent.clone();
        let hide = crate::peers::sanitize::Hide::new(
            None,
            "",
            Some(std::path::Path::new("C:\\Users\\alex")),
        );
        pump_events_hiding(
            store.clone(),
            None,
            thread,
            "claude".into(),
            "a".into(),
            |_| "a".into(),
            rx,
            move |ev| {
                seen.lock()
                    .unwrap()
                    .push(crate::json_to_string(&ev).unwrap());
                true
            },
            hide,
            None,
        )
        .await
        .unwrap();
        let s = store.lock().unwrap();
        let doc = s.proof_for_thread(thread).unwrap();
        assert!(doc.docs.is_empty(), "a command alone writes no document");
        let msgs = s.messages(thread, 0, 10).unwrap();
        let done = msgs.iter().rev().find(|m| m.kind == "step").unwrap();
        let kept = s
            .step_output(thread, done.id)
            .unwrap()
            .expect("the finished step kept its output");
        assert!(
            kept.text.contains("~\\code\\x\\a.rs") && kept.text.contains("password=[redacted]"),
            "{}",
            kept.text
        );
        assert!(!kept.text.contains("alex") && !kept.text.contains("hunter2"));
        assert_eq!(
            kept.output_sha256.as_deref(),
            Some(sequence_core::proof::sha256_hex(out.as_bytes()).as_str())
        );
        assert_eq!(
            s.step_output(thread, done.id - 1).unwrap(),
            None,
            "the running step kept nothing"
        );
        // The page and the history got the step without its output, but with its exit code and hash.
        let page = sent.lock().unwrap().join("\n");
        assert!(
            !page.contains("hunter2")
                && page.contains("\"exit_code\":0")
                && page.contains("output_hash"),
            "{page}"
        );
        assert!(!done.body.contains("hunter2"), "{}", done.body);
    }

    /// Security review of ux-w17, L3: a file read's hash stays in this machine's proof record; the page, the message
    /// history and peers get the step without it (a command keeps its hash: the test above).
    #[tokio::test]
    async fn a_file_reads_hash_stays_in_the_proof_record() {
        let store = Arc::new(Mutex::new(Store::memory_db().unwrap()));
        let thread = store
            .lock()
            .unwrap()
            .create_thread("t", "claude", None)
            .unwrap();
        let hash = sequence_core::proof::sha256_hex(b"DB_PASSWORD=1234");
        let read = AgentEvent::Step {
            place: None,
            kind: sequence_core::StepKind::Read,
            label: "Read".into(),
            target: ".env".into(),
            status: sequence_core::StepStatus::Done,
            id: Some("toolu_r".into()),
            detail: None,
            added: None,
            removed: None,
            patch: None,
            exit_code: None,
            output_hash: Some(hash.clone()),
            duration_ms: Some(4),
            output: None,
            output_bytes: None,
            tool: None,
        };
        let (tx, rx) = mpsc::channel(8);
        tx.send(read.clone()).await.unwrap();
        drop(tx);
        let sent = Arc::new(Mutex::new(vec![]));
        let seen = sent.clone();
        let hide = crate::peers::sanitize::Hide::new(None, "", None);
        pump_events_hiding(
            store.clone(),
            None,
            thread,
            "claude".into(),
            "a".into(),
            |_| "a".into(),
            rx,
            move |ev| {
                seen.lock()
                    .unwrap()
                    .push(crate::json_to_string(&ev).unwrap());
                true
            },
            crate::peers::sanitize::Hide::new(None, "", None),
            None,
        )
        .await
        .unwrap();
        let page = sent.lock().unwrap().join("\n");
        assert!(
            !page.contains(&hash),
            "the page got the read's hash: {page}"
        );
        let s = store.lock().unwrap();
        let msgs = s.messages(thread, 0, 10).unwrap();
        let step = msgs.iter().find(|m| m.kind == "step").unwrap();
        assert!(
            !step.body.contains(&hash),
            "the history kept it: {}",
            step.body
        );
        let facts = s.thread_facts(thread).unwrap().unwrap();
        assert!(
            facts
                .proofs
                .values()
                .any(|p| p.output_sha256.as_deref() == Some(hash.as_str())),
            "the proof record keeps it"
        );
        // Peers: the same step through the peers scrubber.
        let shared = crate::json_to_string(&hide.event(read).unwrap()).unwrap();
        assert!(!shared.contains(&hash), "{shared}");
    }

    #[tokio::test]
    async fn fake_claude_usage_is_stored_as_a_run_and_log_duplicates_are_ignored() {
        let fake = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../../tests/fixtures/fake-bins/fake-claude")
            .with_extension(if cfg!(windows) { "cmd" } else { "" });
        let account = AccountEnv {
            account_id: "test-account".into(),
            provider: "claude".into(),
            ..AccountEnv::default()
        };
        let mut session = seq_providers::open(isolated(SessionSpec::new(fake, account)))
            .await
            .unwrap();
        session.prompt("usage test").await.unwrap();

        let mut forwarded = Vec::new();
        let usage_event = loop {
            match tokio::time::timeout(std::time::Duration::from_secs(5), session.events().recv())
                .await
                .unwrap()
                .unwrap()
            {
                AgentEvent::Session {
                    session_id: id,
                    model: name,
                } => forwarded.push(AgentEvent::Session {
                    session_id: id,
                    model: name,
                }),
                event @ AgentEvent::Usage { .. } => {
                    forwarded.push(event.clone());
                    break event;
                }
                _ => {}
            }
        };
        session.close().await;

        let db = Arc::new(Mutex::new(
            seq_usage::Usage::memory(jiff::tz::TimeZone::UTC).unwrap(),
        ));
        assert!(matches!(usage_event, AgentEvent::Usage { .. }));
        let store = Arc::new(Mutex::new(Store::memory_db().unwrap()));
        let thread_id = store
            .lock()
            .unwrap()
            .create_thread("test", "claude", None)
            .unwrap();
        store
            .lock()
            .unwrap()
            .set_thread_project(thread_id, Some("/work/codeforge"))
            .unwrap();
        let (tx, rx) = mpsc::channel(4);
        for event in forwarded {
            tx.send(event).await.unwrap();
        }
        drop(tx);
        pump_events(
            store,
            Some(db.clone()),
            thread_id,
            "claude".into(),
            "test-account".into(),
            |_| "test-account".into(),
            rx,
            |_| true,
        )
        .await;
        let rows = db.lock().unwrap().events(0, Some("test-account")).unwrap();
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].source, seq_usage::Source::Run);
        assert_eq!(rows[0].session_id, "claude-s1");
        assert_eq!(rows[0].model, "fake-sonnet");
        assert_eq!(rows[0].input, 10);
        assert_eq!(rows[0].output, 5);
        assert_eq!(rows[0].cache_read, 100);
        assert_eq!(
            rows[0].project, "/work/codeforge",
            "Tokens can group a Nova run by its project"
        );

        let run = seq_usage::RunUsage {
            provider: "claude".into(),
            account_id: "dedupe-account".into(),
            session_id: "same-session".into(),
            project: String::new(),
            model: "fake-sonnet".into(),
            ts: 1_800_000_000_000,
            input: 10,
            output: 5,
            cache_write: 0,
            cache_read: 100,
            reasoning: 0,
            request_id: None,
            task_class: seq_usage::RunClass::Unknown,
        };
        let dedupe_db = seq_usage::Usage::memory(jiff::tz::TimeZone::UTC).unwrap();
        let mut log_row = run.clone().into_event();
        log_row.source = seq_usage::Source::Log;
        assert!(dedupe_db.insert(&log_row).unwrap());
        assert!(!dedupe_db.insert_run(run).unwrap());
        assert_eq!(
            dedupe_db.events(0, Some("dedupe-account")).unwrap().len(),
            1
        );
    }

    #[test]
    fn run_usage_times_never_repeat_within_a_millisecond() {
        let got: Vec<i64> = (0..2_000).map(|_| run_usage_ts()).collect();
        assert!(
            got.windows(2).all(|w| w[1] > w[0]),
            "a repeated time drops a usage event as a repeat"
        );
    }

    /// B2: Codex's reasoning break-out reaches the usage row as part of output, never as extra output.
    #[tokio::test]
    async fn codex_reasoning_tokens_are_stored_on_the_run_without_counting_twice() {
        let fake = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../../tests/fixtures/fake-bins/fake-codex")
            .with_extension(if cfg!(windows) { "cmd" } else { "" });
        let account = AccountEnv {
            account_id: "test-account".into(),
            provider: "codex".into(),
            ..AccountEnv::default()
        };
        let mut session = seq_providers::open(isolated(SessionSpec::new(fake, account)))
            .await
            .unwrap();
        session.prompt("count tokens").await.unwrap();
        let mut forwarded = Vec::new();
        while let Some(ev) =
            tokio::time::timeout(std::time::Duration::from_secs(5), session.events().recv())
                .await
                .unwrap()
        {
            let done = matches!(ev, AgentEvent::Done { .. });
            if matches!(ev, AgentEvent::Session { .. } | AgentEvent::Usage { .. }) {
                forwarded.push(ev);
            }
            if done {
                break;
            }
        }
        session.close().await;

        let db = Arc::new(Mutex::new(
            seq_usage::Usage::memory(jiff::tz::TimeZone::UTC).unwrap(),
        ));
        let store = Arc::new(Mutex::new(Store::memory_db().unwrap()));
        let thread_id = store
            .lock()
            .unwrap()
            .create_thread("test", "codex", None)
            .unwrap();
        let (tx, rx) = mpsc::channel(8);
        for event in forwarded {
            tx.send(event).await.unwrap();
        }
        drop(tx);
        pump_events(
            store,
            Some(db.clone()),
            thread_id,
            "codex".into(),
            "test-account".into(),
            |_| "test-account".into(),
            rx,
            |_| true,
        )
        .await;
        let rows = db.lock().unwrap().events(0, Some("test-account")).unwrap();
        assert_eq!(rows.len(), 2, "{rows:?}");
        assert_eq!((rows[0].output, rows[0].reasoning), (450, 300));
        assert_eq!((rows[1].output, rows[1].reasoning), (100, 0));
        assert_eq!(
            rows.iter().map(|r| r.output).sum::<u64>(),
            550,
            "reasoning is inside output, never added again"
        );
    }

    #[tokio::test]
    async fn a_runs_cache_writes_are_stored_and_priced() {
        // Claude's first turn writes most of the prompt to the cache (`cache_creation_input_tokens`). The run row
        // dropped it: cache_write 0, and its cost left out cache writes ($3.75 per million on Sonnet 4.5).
        let db = Arc::new(Mutex::new(
            seq_usage::Usage::memory(jiff::tz::TimeZone::UTC).unwrap(),
        ));
        let store = Arc::new(Mutex::new(Store::memory_db().unwrap()));
        let thread_id = store
            .lock()
            .unwrap()
            .create_thread("t", "claude", None)
            .unwrap();
        let (tx, rx) = mpsc::channel(4);
        tx.send(AgentEvent::Session {
            session_id: "s-cache-write".into(),
            model: "claude-sonnet-4-5".into(),
        })
        .await
        .unwrap();
        tx.send(AgentEvent::Usage {
            input_tokens: 1_000,
            output_tokens: 0,
            cache_read_tokens: 0,
            cache_creation_tokens: 100_000,
            reasoning_tokens: 0,
            context_tokens: 0,
            context_window: 0,
            cost_micro_usd: None,
        })
        .await
        .unwrap();
        drop(tx);
        pump_events(
            store,
            Some(db.clone()),
            thread_id,
            "claude".into(),
            "cache-write-account".into(),
            |_| "cache-write-account".into(),
            rx,
            |_| true,
        )
        .await;
        let rows = db
            .lock()
            .unwrap()
            .events(0, Some("cache-write-account"))
            .unwrap();
        assert_eq!(rows.len(), 1);
        assert_eq!((rows[0].input, rows[0].cache_write), (1_000, 100_000));
        // 1,000 input at $3 plus 100,000 cache writes at $3.75 per million.
        let cost = rows[0].cost_usd.unwrap();
        assert!((cost - (0.003 + 0.375)).abs() < 1e-9, "{cost}");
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

    fn setup(tag: &str) -> Env {
        let dir = std::env::temp_dir().join(format!("seq-fo-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let guard = Dir(dir.clone());
        let accounts = seq_accounts::Accounts::open(dir.join("data"), dir.join("home")).unwrap();
        Env {
            dir,
            accounts,
            _guard: guard,
        }
    }

    fn fake_cli(kind: &str) -> DetectedCli {
        DetectedCli {
            kind: kind.into(),
            name: kind.into(),
            path: PathBuf::from(env!("CARGO_MANIFEST_DIR"))
                .join("../../tests/fixtures/fake-bins")
                .join(format!("fake-{kind}"))
                .with_extension(if cfg!(windows) { "cmd" } else { "" }),
        }
    }

    fn sign_in(a: &seq_accounts::Account) {
        std::fs::write(a.home.join(".signed-in"), "").unwrap();
    }

    fn agents(c: &[Candidate]) -> Vec<&str> {
        c.iter().map(|c| c.agent.as_str()).collect()
    }

    const NOW: i64 = 1_800_000_000_000;

    /// The person-driven provider rule applies to failover too: a self-signing agent Nova has no added account for
    /// stays off, even when the fallback order names it. An old CLI sign-in Nova never imported never runs.
    #[tokio::test]
    async fn an_unadded_self_signing_agent_is_never_offered() {
        let e = setup("cands-agy");
        let mut agy = fake_cli("acp");
        agy.kind = "antigravity".into();
        agy.name = "antigravity".into();
        let found = [fake_cli("claude"), agy.clone()];
        let named = vec!["antigravity".to_string()];
        let cands = |order: Option<&[String]>| {
            failover_candidates_scoped(
                &e.accounts,
                &|_| false,
                &found,
                "claude",
                &[1],
                &["global".to_string()],
                order,
            )
            .into_iter()
            .map(|c| c.agent)
            .collect::<Vec<String>>()
        };
        assert!(cands(None).is_empty(), "not named: not offered");
        assert!(
            cands(Some(&named)).is_empty(),
            "named but never added: still never offered"
        );
    }

    #[test]
    fn failover_candidates_are_other_signed_in_providers() {
        let e = setup("cands");
        let found = [fake_cli("claude"), fake_cli("codex")];
        let codex = e.accounts.add("codex", "Work", None, false).unwrap();
        // Positive control is below; first, signed out means no candidate.
        assert!(failover_candidates(&e.accounts, None, &found, "claude", 1, NOW).is_empty());
        sign_in(&codex);
        let c = failover_candidates(&e.accounts, None, &found, "claude", 1, NOW);
        assert_eq!(agents(&c), ["codex"]);
        assert_eq!(c[0].program, found[1].path);
        // The agent that hit its limit is never its own candidate, and claude has no account here.
        assert!(failover_candidates(&e.accounts, None, &found, "codex", 1, NOW).is_empty());
        // A CLI that is not installed cannot be a candidate.
        assert!(failover_candidates(&e.accounts, None, &found[..1], "claude", 1, NOW).is_empty());
        // A provider the live app cannot open in a chat is never offered, even when its account is
        // signed in (a custom provider always reads signed in) and the person named it in the order.
        e.accounts
            .add(
                seq_accounts::Provider::custom("Other", "https://llm.example/v1"),
                "X",
                None,
                false,
            )
            .unwrap();
        let found = [fake_cli("custom_other")];
        let o = order(&["custom_other"]);
        assert!(failover_candidates_scoped(
            &e.accounts,
            &|_| false,
            &found,
            "claude",
            &[1],
            &["global".to_string()],
            Some(&o)
        )
        .is_empty());
    }

    #[test]
    fn a_signed_in_acp_agent_is_a_failover_candidate() {
        let e = setup("acp");
        let found = [fake_cli("gemini"), fake_cli("opencode")];
        // No account and no login in a default home: not signed in, not a candidate.
        assert!(failover_candidates(&e.accounts, None, &found, "claude", 1, NOW).is_empty());
        // Gemini and opencode have no CLI status command, so their login marker's existence
        // decides (oauth_creds.json, auth.json; the file itself is never opened).
        let gemini = e.accounts.add("gemini", "G", None, false).unwrap();
        std::fs::create_dir_all(gemini.home.join(".gemini")).unwrap();
        std::fs::write(gemini.home.join(".gemini/oauth_creds.json"), "").unwrap();
        let opencode = e.accounts.add("opencode", "O", None, false).unwrap();
        std::fs::write(opencode.home.join("auth.json"), "").unwrap();
        assert_eq!(
            agents(&failover_candidates(
                &e.accounts,
                None,
                &found,
                "claude",
                1,
                NOW
            )),
            ["gemini", "opencode"]
        );
        // Either can also take over for the other.
        assert_eq!(
            agents(&failover_candidates(
                &e.accounts,
                None,
                &found,
                "gemini",
                1,
                NOW
            )),
            ["opencode"]
        );
    }

    fn scoped(
        e: &Env,
        found: &[DetectedCli],
        current: &str,
        order: Option<&[String]>,
    ) -> Vec<Candidate> {
        failover_candidates_scoped(
            &e.accounts,
            &|_| false,
            found,
            current,
            &[1],
            &["global".to_string()],
            order,
        )
    }

    fn order(kinds: &[&str]) -> Vec<String> {
        kinds.iter().map(|k| k.to_string()).collect()
    }

    #[test]
    fn failover_candidates_follow_the_users_order() {
        let e = setup("order");
        // Three fake CLIs; the one that hit its limit is gemini, claude and codex are signed in.
        let found = [fake_cli("codex"), fake_cli("claude"), fake_cli("gemini")];
        sign_in(&e.accounts.add("claude", "C", None, false).unwrap());
        let codex = e.accounts.add("codex", "X", None, false).unwrap();
        sign_in(&codex);
        // No order: detection order, as before.
        assert_eq!(
            agents(&scoped(&e, &found, "gemini", None)),
            ["codex", "claude"]
        );
        // The user's order wins.
        let o = order(&["claude", "codex"]);
        assert_eq!(
            agents(&scoped(&e, &found, "gemini", Some(&o))),
            ["claude", "codex"]
        );
        // Kinds not listed go last, in detection order.
        let o = order(&["claude"]);
        assert_eq!(
            agents(&scoped(&e, &found, "gemini", Some(&o))),
            ["claude", "codex"]
        );
        // Listed but not detected, or not signed in: skipped, not an error.
        let o = order(&["gemini", "codex", "claude"]);
        assert_eq!(
            agents(&scoped(&e, &found[1..], "gemini", Some(&o))),
            ["claude"]
        );
        std::fs::remove_file(codex.home.join(".signed-in")).unwrap();
        let o = order(&["codex", "claude"]);
        assert_eq!(agents(&scoped(&e, &found, "gemini", Some(&o))), ["claude"]);
    }

    #[test]
    fn failover_candidates_skip_a_paid_endpoint_account_unless_the_order_names_it() {
        let e = setup("paid");
        let found = [fake_cli("claude"), fake_cli("codex")];
        e.accounts
            .add_endpoint("codex", "Proxy", "https://proxy.example", None)
            .unwrap();
        assert!(scoped(&e, &found, "claude", None).is_empty());
        let other = order(&["claude"]);
        assert!(scoped(&e, &found, "claude", Some(&other)).is_empty());
        let named = order(&["codex"]);
        assert_eq!(
            agents(&scoped(&e, &found, "claude", Some(&named))),
            ["codex"]
        );
    }

    #[test]
    fn failover_never_falls_through_to_a_second_account_of_a_provider() {
        let e = setup("noswitch");
        let found = [fake_cli("claude"), fake_cli("codex")];
        let first = e.accounts.add("codex", "First", None, false).unwrap();
        let second = e.accounts.add("codex", "Second", None, false).unwrap();
        sign_in(&second);
        // The thread would run on the first codex account; it is signed out, so codex is not a
        // candidate even though another codex account is signed in.
        assert!(failover_candidates(&e.accounts, None, &found, "claude", 1, NOW).is_empty());
        // The user's own pin of the thread to the second account is honoured (manual choice).
        e.accounts.pin_thread(1, &second.id).unwrap();
        assert_eq!(
            agents(&failover_candidates(
                &e.accounts,
                None,
                &found,
                "claude",
                1,
                NOW
            )),
            ["codex"]
        );
        // A thread without that pin still uses the first account.
        assert!(failover_candidates(&e.accounts, None, &found, "claude", 2, NOW).is_empty());
        sign_in(&first);
        assert_eq!(
            agents(&failover_candidates(
                &e.accounts,
                None,
                &found,
                "claude",
                2,
                NOW
            )),
            ["codex"]
        );
    }

    #[test]
    fn a_candidate_whose_own_window_is_full_is_skipped() {
        let e = setup("spent");
        let found = [fake_cli("claude"), fake_cli("codex")];
        let codex = e.accounts.add("codex", "Work", None, false).unwrap();
        sign_in(&codex);
        let usage = seq_usage::Usage::memory(jiff::tz::TimeZone::UTC).unwrap();
        let limits = |pct: u32| {
            format!(
                r#"{{"rateLimits":{{"primary":{{"usedPercent":{pct},"windowDurationMins":300,"resetsAt":4102444800}}}}}}"#
            )
        };
        usage
            .ingest_codex_live(&limits(40), &codex.id, NOW - 1000)
            .unwrap();
        assert_eq!(
            agents(&failover_candidates(
                &e.accounts,
                Some(&usage),
                &found,
                "claude",
                1,
                NOW
            )),
            ["codex"],
            "positive control: 40 % used"
        );
        usage
            .ingest_codex_live(&limits(100), &codex.id, NOW)
            .unwrap();
        assert!(
            failover_candidates(&e.accounts, Some(&usage), &found, "claude", 1, NOW).is_empty()
        );
    }

    #[test]
    fn the_limits_check_runs_per_signed_in_account_so_a_caller_can_lock_only_there() {
        let e = setup("lockscope");
        let found = [fake_cli("claude"), fake_cli("codex")];
        let codex = e.accounts.add("codex", "Work", None, false).unwrap();
        let asked = std::sync::Mutex::new(vec![]);
        let spent = |id: &str| {
            asked.lock().unwrap().push(id.to_string());
            false
        };
        // Negative control: signed out, so the check (the only place a caller locks) never runs.
        assert!(failover_candidates_with(&e.accounts, &spent, &found, "claude", &[1]).is_empty());
        assert!(asked.lock().unwrap().is_empty());
        sign_in(&codex);
        let got = failover_candidates_with(&e.accounts, &spent, &found, "claude", &[1]);
        assert_eq!(agents(&got), ["codex"]);
        assert_eq!(
            asked.lock().unwrap().as_slice(),
            std::slice::from_ref(&codex.id)
        );
    }

    #[test]
    fn without_a_registered_account_the_login_marker_never_counts() {
        let e = setup("marker");
        let found = [fake_cli("claude"), fake_cli("codex")];
        let codex_home = e.dir.join("home/.codex");
        std::fs::create_dir_all(&codex_home).unwrap();
        assert!(failover_candidates(&e.accounts, None, &found, "claude", 1, NOW).is_empty());
        std::fs::write(codex_home.join("auth.json"), "").unwrap();
        std::fs::write(codex_home.join(".signed-in"), "").unwrap();
        assert!(
            failover_candidates(&e.accounts, None, &found, "claude", 1, NOW).is_empty(),
            "an unadded old config stays off"
        );
        // Once the person has added Codex, that same sign-in can be the failover candidate.
        let codex = e.accounts.add("codex", "Work", None, true).unwrap();
        assert!(
            codex.imported,
            "the default-home sign-in is the added account"
        );
        assert_eq!(
            agents(&failover_candidates(
                &e.accounts,
                None,
                &found,
                "claude",
                1,
                NOW
            )),
            ["codex"]
        );
    }

    #[tokio::test]
    async fn after_a_failover_the_pump_records_events_and_usage_for_the_new_agent() {
        let db = Arc::new(Mutex::new(
            seq_usage::Usage::memory(jiff::tz::TimeZone::UTC).unwrap(),
        ));
        let store = Arc::new(Mutex::new(Store::memory_db().unwrap()));
        let thread_id = store
            .lock()
            .unwrap()
            .create_thread("t", "claude", None)
            .unwrap();
        let usage = |n| AgentEvent::Usage {
            input_tokens: n,
            output_tokens: 1,
            cache_read_tokens: 0,
            cache_creation_tokens: 0,
            reasoning_tokens: 0,
            context_tokens: 0,
            context_window: 0,
            cost_micro_usd: None,
        };
        let session = |id: &str| AgentEvent::Session {
            session_id: id.into(),
            model: "m".into(),
        };
        let (tx, rx) = mpsc::channel(8);
        for ev in [
            session("claude-s1"),
            usage(10),
            AgentEvent::Failover {
                from: "claude".into(),
                to: "codex".into(),
                note: sequence_core::failover::note("claude", "codex"),
            },
            session("thr_1"),
            usage(20),
        ] {
            tx.send(ev).await.unwrap();
        }
        drop(tx);
        let seen = Arc::new(Mutex::new(vec![]));
        let seen2 = seen.clone();
        pump_events(
            store.clone(),
            Some(db.clone()),
            thread_id,
            "claude".into(),
            "acc_claude".into(),
            |agent| format!("acc_{agent}"),
            rx,
            move |ev| {
                seen2.lock().unwrap().push(ev);
                true
            },
        )
        .await;
        let rows = db.lock().unwrap().events(0, None).unwrap();
        let by: Vec<(&str, &str, u64)> = rows
            .iter()
            .map(|r| (r.provider.as_str(), r.account_id.as_str(), r.input))
            .collect();
        assert_eq!(
            by,
            [("claude", "acc_claude", 10), ("codex", "acc_codex", 20)]
        );
        assert_eq!(rows[1].session_id, "thr_1");
        assert_eq!(seen.lock().unwrap().len(), 5, "the UI gets every event");
        let kinds: Vec<String> = store
            .lock()
            .unwrap()
            .messages(thread_id, 0, 10)
            .unwrap()
            .into_iter()
            .map(|m| m.kind)
            .collect();
        assert_eq!(kinds, ["failover"], "the note stays in the thread");
    }

    #[tokio::test]
    async fn the_computer_tool_asks_about_the_found_window_in_auto() {
        use crate::computer::fake::{win, FakeScreen};
        use crate::computer::{Computer, Input, TAKEN_OVER};
        let screen = FakeScreen::with(vec![win(7, "notepad.exe", 0, 0, 800, 600)]);
        let dir = std::env::temp_dir().join(format!("seq-live-cu-{}", std::process::id()));
        let c = Computer::new(screen.clone(), Vec::new, dir.clone());
        let (hub, mut asks) = ApprovalHub::new(Mode::Auto);
        let (tx, mut chat) = mpsc::channel(16);
        hub.attach("r1", tx);
        let call = |args: Value| {
            let (c, hub) = (c.clone(), hub.clone());
            tokio::spawn(async move { run_computer(&c, &hub, "r1", &args, |_| {}).await })
        };
        // The permission prompt passes only the harness's own computer tool on to it.
        assert!(asks_inside("mcp__seq__computer"));
        assert!(!asks_inside("mcp__other__computer") && !asks_inside("Bash"));
        let t = call(
            json!({"action": "screenshot", "target": {"app": "Notepad", "exe": "claimed.exe"}}),
        );
        let q = tokio::time::timeout(std::time::Duration::from_secs(5), asks.recv())
            .await
            .expect("Auto ran computer use without asking")
            .unwrap();
        assert_eq!(
            q.input["target"]["exe"], "notepad.exe",
            "asked about the window found, not the claim"
        );
        assert_eq!(q.label, "computer: screenshot in notepad");
        hub.respond(&q.id, Decision::Allow);
        let out = t.await.unwrap().unwrap();
        assert!(out.image.is_some());
        // The chat got the question, its answer and the screenshot card.
        let mut card = None;
        while let Ok(ev) = chat.try_recv() {
            if let AgentEvent::Widget { kind, data } = ev {
                assert_eq!(kind, "screen");
                card = Some(data);
            }
        }
        assert_eq!(card.unwrap()["app"], "notepad");
        // Granted for the run: a click runs at once and lands on the screen.
        call(json!({"action": "click", "coordinate": [5, 5]}))
            .await
            .unwrap()
            .unwrap();
        assert_eq!(screen.sent().len(), 1);
        assert!(matches!(screen.sent()[0], Input::Click { x: 5, y: 5, .. }));
        // A harmless wait never asks.
        call(json!({"action": "wait", "duration": 0}))
            .await
            .unwrap()
            .unwrap();
        assert!(asks.try_recv().is_err());
        // Another app asks; the person takes over while it waits: no, nothing sent, and the app is not denied for good.
        screen
            .wins
            .lock()
            .unwrap()
            .push(win(8, "mspaint.exe", 0, 0, 800, 600));
        let t = call(json!({"action": "screenshot", "target": {"window_id": 8}}));
        let q = asks.recv().await.unwrap();
        c.set_paused(true);
        assert_eq!(hub.deny_control(), 1);
        let e = t.await.unwrap().unwrap_err().to_string();
        assert_eq!(e, TAKEN_OVER);
        assert!(!hub.respond(&q.id, Decision::Allow));
        // While the person has the screen, nothing is asked or sent.
        let e = call(json!({"action": "click", "coordinate": [5, 5]}))
            .await
            .unwrap()
            .unwrap_err();
        assert_eq!(e.to_string(), TAKEN_OVER);
        assert!(asks.try_recv().is_err());
        assert_eq!(screen.sent().len(), 1);
        // A no is a no for that app in this run.
        c.set_paused(false);
        let t = call(json!({"action": "screenshot", "target": {"window_id": 8}}));
        let q = asks.recv().await.unwrap();
        hub.respond(&q.id, Decision::Deny);
        assert!(t
            .await
            .unwrap()
            .unwrap_err()
            .to_string()
            .contains("said no"));
        let _ = std::fs::remove_dir_all(dir);
    }

    /// A live app on `dir` (data and home under it), with `clis` (kind, program) as this computer's agent CLIs: the
    /// fakes, so no real CLI is started. Its events go to `heard`, where a test listens as the window would.
    struct TestApp {
        live: Arc<Live>,
        heard: Arc<Heard>,
        _asks: mpsc::UnboundedReceiver<sequence_core::approval::ApprovalRequest>,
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
    fn fake_with_env(dir: &std::path::Path, name: &str, env: &[(&str, String)]) -> PathBuf {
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

    #[test]
    fn a_failover_carries_the_effort_and_only_a_model_the_next_agent_lists() {
        let claude = ["--model", "sonnet", "--effort", "high"].map(String::from);
        assert_eq!(
            asked_in_args("claude", &claude),
            (Some("sonnet".into()), Some("high".into()))
        );
        let codex =
            ["-c", "model=gpt-6-luna", "-c", "model_reasoning_effort=low"].map(String::from);
        assert_eq!(
            asked_in_args("codex", &codex),
            (Some("gpt-6-luna".into()), Some("low".into()))
        );
        assert_eq!(asked_in_args("claude", &[]), (None, None));
        assert_eq!(asked_in_args("codex", &claude), (None, None));
        assert_eq!(
            asked_in_args("claude", &["--effort".to_string(), "low".to_string()]),
            (None, Some("low".into()))
        );
        // Codex has no Claude model: its own model at the asked effort; Claude taking over from Codex, the same.
        assert_eq!(
            failover_args("codex", Some("sonnet"), Some("high")),
            ["-c", "model_reasoning_effort=high"]
        );
        assert_eq!(
            failover_args("claude", Some("gpt-6-luna"), Some("low")),
            ["--effort", "low"]
        );
        // A model the next agent lists is kept, with the effort it takes.
        assert_eq!(
            failover_args("codex", Some("GPT-6 Luna"), Some("high")),
            [
                "-c",
                "model=gpt-6-luna",
                "-c",
                "model_reasoning_effort=high"
            ]
        );
        assert!(failover_args("codex", None, None).is_empty());
        // An unlisted name never passes through to a CLI that would refuse it, and an unknown level is dropped.
        assert!(failover_args("codex", Some("claude-opus-5-5"), None).is_empty());
        assert!(failover_args("codex", None, Some("turbo")).is_empty());
    }

    /// Polish plan 0.3: a turn that hits its limit on Claude goes on with Codex in the same project folder (it opened in
    /// the app's working folder before, with write access there), at the effort it asked for and without Claude's model
    /// name (Codex lists no such model). When the project folder is gone the failover is refused with the reason, and
    /// Codex is not started.
    #[cfg(any(windows, target_os = "linux"))]
    #[tokio::test]
    async fn failover_keeps_the_project_folder_and_the_effort() {
        let dir = scratch("failover-project");
        let project = dir.join("project");
        std::fs::create_dir_all(&project).unwrap();
        let start = dir.join("codex-start.json");
        let args_file = dir.join("codex-args.txt");
        let claude = fake_with_env(&dir, "fake-claude", &[("FAKE_LIMIT", "1".into())]);
        let codex = fake_with_env(
            &dir,
            "fake-codex",
            &[
                ("FAKE_CODEX_START", start.to_string_lossy().into_owned()),
                ("FAKE_ARG_CAPTURE", args_file.to_string_lossy().into_owned()),
            ],
        );
        let accounts = seq_accounts::Accounts::open(dir.join("data"), dir.join("home")).unwrap();
        accounts.add("claude", "Main", None, false).unwrap();
        let codex_account = accounts.add("codex", "Work", None, false).unwrap();
        sign_in(&codex_account);
        drop(accounts);
        let app = live_app(
            &dir,
            vec![("claude", claude.clone()), ("codex", codex.clone())],
        );
        let live = &app.live;
        let thread = live
            .store
            .lock()
            .unwrap()
            .create_thread_as(
                "t",
                "claude",
                None,
                "chat",
                Some(&project.to_string_lossy()),
            )
            .unwrap();
        let run_id = live.run_ids.run_id(thread, "claude");
        let extra = sequence_core::providers::registry()
            .provider("claude")
            .unwrap()
            .args("sonnet", Some("high"));
        assert_eq!(extra, ["--model", "sonnet", "--effort", "high"]);
        let opened = live
            .open_in_with_resume(
                "claude",
                claude,
                thread,
                &run_id,
                0,
                extra,
                Some(project.clone()),
            )
            .await
            .unwrap();
        let failover = live.failover(thread, vec![], vec![], "hello".into());
        let (tx, mut rx) = mpsc::channel(256);
        let drain = tokio::spawn(async move { while rx.recv().await.is_some() {} });
        let (_stop, stop_rx) = oneshot::channel();
        let (text, outcome) = tokio::time::timeout(
            std::time::Duration::from_secs(60),
            live.drive_outcome(
                opened.session,
                "claude",
                thread,
                run_id.clone(),
                "hello".into(),
                Some(failover),
                tx,
                stop_rx,
            ),
        )
        .await
        .expect("the turn ended");
        let _ = drain.await;
        assert!(
            matches!(outcome, fo::Outcome::Finished),
            "{outcome:?}: {text}"
        );
        assert!(
            text.contains("codex_home="),
            "Codex did not take the turn over: {text}"
        );
        let got: Value = crate::json_from_str(&std::fs::read_to_string(&start).unwrap()).unwrap();
        let cwd = PathBuf::from(got["cwd"].as_str().unwrap());
        assert_eq!(
            std::fs::canonicalize(&cwd).unwrap(),
            std::fs::canonicalize(&project).unwrap(),
            "Codex started in {}",
            cwd.display()
        );
        let args = std::fs::read_to_string(&args_file).unwrap();
        let args: Vec<&str> = args.lines().collect();
        assert!(
            args.windows(2)
                .any(|w| w == ["-c", "model_reasoning_effort=high"]),
            "the effort was not kept: {args:?}"
        );
        assert!(
            !args
                .iter()
                .any(|a| a.contains("sonnet") || *a == "--model" || *a == "--effort"),
            "Claude's flags reached Codex: {args:?}"
        );
        // The project folder is gone: the failover is refused with the reason, and Codex does not start anywhere.
        // (Windows: the folder is locked until the closed Codex process, whose working folder it was, has exited.)
        let mut removed = std::fs::remove_dir_all(&project);
        for _ in 0..100 {
            if removed.is_ok() {
                break;
            }
            tokio::time::sleep(std::time::Duration::from_millis(100)).await;
            removed = std::fs::remove_dir_all(&project);
        }
        removed.unwrap();
        std::fs::remove_file(&start).unwrap();
        let host = LiveHost {
            live: live.clone(),
            thread_id: thread,
            run_id: run_id.clone(),
        };
        let err = fo::Host::open(&host, "codex", &codex)
            .await
            .err()
            .expect("a failover into a missing folder is refused");
        assert!(
            err.contains("project folder") && err.contains("no longer exists"),
            "{err}"
        );
        assert!(
            !start.exists(),
            "Codex was started although the project folder is gone"
        );
        let _ = std::fs::remove_dir_all(dir);
    }

    /// A plan-window reading in `live`'s usage store, `age_ms` old: `pick_start` reads the worst
    /// fresh one, and [`seq_usage::Freshness`] decides fresh from `observed_at`.
    fn plan_reading(live: &Live, account_id: &str, provider: &str, used_pct: f64, age_ms: i64) {
        let now = seq_accounts::now_ms();
        live.usage_db()
            .unwrap()
            .lock()
            .unwrap()
            .insert_limit(&seq_usage::LimitSnapshot {
                provider: provider.into(),
                account_id: account_id.into(),
                window: seq_usage::WindowKind::FiveHour,
                used_pct,
                resets_at: Some(now + seq_usage::BLOCK),
                source: seq_usage::Source::Server,
                observed_at: now - age_ms,
                freshness: seq_usage::Freshness::Live,
                via: None,
                note: None,
                scope: None,
            })
            .unwrap();
    }

    /// A chat turn on `agent` of a fresh thread, with failover on (`live.failover`, the project's
    /// opt-in): the reply text, the outcome and whether a warm session was kept at the end.
    async fn preempt_turn(
        live: &Arc<Live>,
        agent: &str,
        program: &std::path::Path,
    ) -> (i64, String, fo::Outcome, bool) {
        let thread = live
            .store
            .lock()
            .unwrap()
            .create_thread("t", agent, None)
            .unwrap();
        let run_id = live.run_ids.run_id(thread, agent);
        live.hub.set_run_mode(&run_id, Mode::Auto);
        let opened = live
            .open_chat(agent, program.to_path_buf(), thread, &run_id, vec![], None)
            .await
            .unwrap();
        let failover = live.failover(thread, vec![], vec![], "hello".into());
        let (tx, mut rx) = mpsc::channel(256);
        let drain = tokio::spawn(async move { while rx.recv().await.is_some() {} });
        let (_stop, stop_rx) = oneshot::channel();
        let (text, outcome, parked) = tokio::time::timeout(
            std::time::Duration::from_secs(60),
            live.drive_chat(
                opened.session,
                opened.keep,
                agent,
                thread,
                run_id,
                "hello".into(),
                Some(failover),
                tx,
                stop_rx,
            ),
        )
        .await
        .expect("the turn ended");
        let _ = drain.await;
        (thread, text, outcome, parked.is_some())
    }

    /// The plan-aware start: a fresh reading that puts the chosen agent's worst plan window at or
    /// over `PREEMPT_AT` starts the turn on the candidate with the most room instead — the same
    /// take-over and packed handoff a mid-turn limit uses, and the switched session is never kept
    /// warm under the first agent's key.
    #[tokio::test]
    async fn a_full_plan_starts_on_the_next_candidate() {
        let dir = scratch("preempt-full");
        let claude = fake_with_env(&dir, "fake-claude", &[]);
        let codex = fake_with_env(&dir, "fake-codex", &[]);
        let accounts = seq_accounts::Accounts::open(dir.join("data"), dir.join("home")).unwrap();
        let main = accounts.add("claude", "Main", None, false).unwrap();
        let work = accounts.add("codex", "Work", None, false).unwrap();
        sign_in(&work);
        drop(accounts);
        let app = live_app(
            &dir,
            vec![("claude", claude.clone()), ("codex", codex.clone())],
        );
        let live = &app.live;
        plan_reading(live, &main.id, "claude", 99.0, 0);
        plan_reading(live, &work.id, "codex", 10.0, 0);
        let (_thread, text, outcome, kept) = preempt_turn(live, "claude", &claude).await;
        assert_eq!(outcome, fo::Outcome::Finished, "{text}");
        assert!(
            text.contains("codex_home="),
            "the turn started on the candidate with room: {text}"
        );
        assert!(!text.contains("config_dir="), "{text}");
        assert!(
            text.contains("hello"),
            "the handoff carried the ask: {text}"
        );
        assert!(
            !kept,
            "a switched turn's session is not kept under the first agent's key"
        );
        let _ = std::fs::remove_dir_all(dir);
    }

    /// Two turns moving at once on a full pool both move: each chosen agent's session gives its slot
    /// back before the candidate opens, as at a limit. Held across the open, each turn kept one slot
    /// and waited for the other's (Windows, Nov 24 2026: both preempt tests hung to their cap).
    #[tokio::test]
    async fn two_turns_moving_at_once_on_a_full_pool_both_move() {
        let dir = scratch("preempt-pool");
        let claude = fake_with_env(&dir, "fake-claude", &[]);
        let codex = fake_with_env(&dir, "fake-codex", &[]);
        let accounts = seq_accounts::Accounts::open(dir.join("data"), dir.join("home")).unwrap();
        let main = accounts.add("claude", "Main", None, false).unwrap();
        let work = accounts.add("codex", "Work", None, false).unwrap();
        sign_in(&work);
        drop(accounts);
        let app = live_app(
            &dir,
            vec![("claude", claude.clone()), ("codex", codex.clone())],
        );
        let live = &app.live;
        plan_reading(live, &main.id, "claude", 99.0, 0);
        plan_reading(live, &work.id, "codex", 10.0, 0);
        let mut turns = vec![];
        for _ in 0..2 {
            let thread = live
                .store
                .lock()
                .unwrap()
                .create_thread("t", "claude", None)
                .unwrap();
            let run_id = live.run_ids.run_id(thread, "claude");
            live.hub.set_run_mode(&run_id, Mode::Auto);
            let opened = live
                .open_chat("claude", claude.clone(), thread, &run_id, vec![], None)
                .await
                .unwrap();
            turns.push((thread, run_id, opened));
        }
        // Both chosen sessions hold a slot; every top-level slot still free is taken.
        let pool = sequence_core::agent_slots::global();
        let _held: Vec<_> = std::iter::from_fn(|| pool.try_acquire(0)).collect();
        let drives = turns.into_iter().map(|(thread, run_id, opened)| {
            let failover = live.failover(thread, vec![], vec![], "hello".into());
            let (tx, mut rx) = mpsc::channel(256);
            tokio::spawn(async move { while rx.recv().await.is_some() {} });
            let (stop, stop_rx) = oneshot::channel::<()>();
            async move {
                let _stop = stop;
                live.drive_chat(
                    opened.session,
                    opened.keep,
                    "claude",
                    thread,
                    run_id,
                    "hello".into(),
                    Some(failover),
                    tx,
                    stop_rx,
                )
                .await
            }
        });
        let mut drives: Vec<_> = drives.collect();
        let (second, first) = (drives.pop().unwrap(), drives.pop().unwrap());
        let (a, b) = tokio::time::timeout(std::time::Duration::from_secs(20), async {
            tokio::join!(first, second)
        })
        .await
        .expect("both turns ended: neither waits on the other's slot");
        for (text, outcome, _) in [a, b] {
            assert_eq!(outcome, fo::Outcome::Finished, "{text}");
            assert!(text.contains("codex_home="), "the turn moved: {text}");
        }
        let _ = std::fs::remove_dir_all(dir);
    }

    /// Anything not known for sure keeps the chosen agent: a stale reading is no reason to move (the
    /// window may have rolled over since), and a missing one is none either.
    #[tokio::test]
    async fn stale_readings_keep_the_chosen_agent() {
        let dir = scratch("preempt-stale");
        let claude = fake_with_env(&dir, "fake-claude", &[]);
        let codex = fake_with_env(&dir, "fake-codex", &[]);
        let accounts = seq_accounts::Accounts::open(dir.join("data"), dir.join("home")).unwrap();
        let main = accounts.add("claude", "Main", None, false).unwrap();
        let work = accounts.add("codex", "Work", None, false).unwrap();
        sign_in(&work);
        drop(accounts);
        let app = live_app(
            &dir,
            vec![("claude", claude.clone()), ("codex", codex.clone())],
        );
        let live = &app.live;
        plan_reading(live, &work.id, "codex", 10.0, 0);
        // Nothing fresh on the chosen agent at all: fail closed to it.
        let (_t, text, outcome, _kept) = preempt_turn(live, "claude", &claude).await;
        assert_eq!(outcome, fo::Outcome::Finished, "{text}");
        assert!(text.contains("config_dir="), "missing stays put: {text}");
        assert!(!text.contains("codex_home="), "{text}");
        // A reading two hours old is `Freshness::Stale`, ignored like a missing one.
        plan_reading(live, &main.id, "claude", 99.0, 2 * seq_usage::HOUR);
        let (_t, text, outcome, _kept) = preempt_turn(live, "claude", &claude).await;
        assert_eq!(outcome, fo::Outcome::Finished, "{text}");
        assert!(text.contains("config_dir="), "stale stays put: {text}");
        assert!(!text.contains("codex_home="), "{text}");
        let _ = std::fs::remove_dir_all(dir);
    }

    /// Failover on, a full plan, and no other signed-in agent installed: there is no one to move to,
    /// so the turn stays on the chosen agent.
    #[tokio::test]
    async fn no_candidates_keeps_the_chosen_agent() {
        let dir = scratch("preempt-none");
        let claude = fake_with_env(&dir, "fake-claude", &[]);
        let accounts = seq_accounts::Accounts::open(dir.join("data"), dir.join("home")).unwrap();
        let main = accounts.add("claude", "Main", None, false).unwrap();
        drop(accounts);
        let app = live_app(&dir, vec![("claude", claude.clone())]);
        let live = &app.live;
        plan_reading(live, &main.id, "claude", 99.0, 0);
        let (_t, text, outcome, _kept) = preempt_turn(live, "claude", &claude).await;
        assert_eq!(outcome, fo::Outcome::Finished, "{text}");
        assert!(
            text.contains("config_dir="),
            "no candidate, no move: {text}"
        );
        let _ = std::fs::remove_dir_all(dir);
    }

    /// The reason reaches the thread as the agent note the UI shows, and the provider-switch row
    /// says `preempt` — the same records a mid-turn limit writes.
    #[tokio::test]
    async fn the_reason_is_noted() {
        let dir = scratch("preempt-note");
        let claude = fake_with_env(&dir, "fake-claude", &[]);
        let codex = fake_with_env(&dir, "fake-codex", &[]);
        let accounts = seq_accounts::Accounts::open(dir.join("data"), dir.join("home")).unwrap();
        let main = accounts.add("claude", "Main", None, false).unwrap();
        let work = accounts.add("codex", "Work", None, false).unwrap();
        sign_in(&work);
        drop(accounts);
        let app = live_app(
            &dir,
            vec![("claude", claude.clone()), ("codex", codex.clone())],
        );
        let live = &app.live;
        plan_reading(live, &main.id, "claude", 99.0, 0);
        plan_reading(live, &work.id, "codex", 10.0, 0);
        let thread = live
            .store
            .lock()
            .unwrap()
            .create_thread("t", "claude", None)
            .unwrap();
        let run_id = live.run_ids.run_id(thread, "claude");
        live.hub.set_run_mode(&run_id, Mode::Auto);
        let opened = live
            .open_chat("claude", claude.clone(), thread, &run_id, vec![], None)
            .await
            .unwrap();
        let failover = live.failover(thread, vec![], vec![], "hello".into());
        let (tx, rx) = mpsc::channel(256);
        let (_stop, stop_rx) = oneshot::channel();
        {
            let s = live.store.lock().unwrap();
            crate::record_turn_for_run(&s, thread, "claude", "hello", &run_id).unwrap();
        }
        let pumped = live.pump_with_resume(
            PumpRun {
                run_id: run_id.clone(),
                thread_id: thread,
                agent: "claude".into(),
                class: seq_usage::RunClass::ChatTurn,
            },
            rx,
            |_| true,
            |_| {},
            opened.resume.clone(),
        );
        let (text, outcome, _parked) = tokio::time::timeout(
            std::time::Duration::from_secs(60),
            live.drive_chat(
                opened.session,
                opened.keep,
                "claude",
                thread,
                run_id,
                "hello".into(),
                Some(failover),
                tx,
                stop_rx,
            ),
        )
        .await
        .expect("the turn ended");
        assert_eq!(outcome, fo::Outcome::Finished, "{text}");
        pumped.await.unwrap().expect("the pump stored the turn");
        let notes: Vec<String> = live
            .store
            .lock()
            .unwrap()
            .messages(thread, 0, 50)
            .unwrap()
            .into_iter()
            .filter(|m| m.kind == "failover")
            .map(|m| m.body)
            .collect();
        assert_eq!(notes.len(), 1, "one note for the move: {notes:?}");
        assert!(notes[0].contains("Claude"), "{}", notes[0]);
        assert!(notes[0].contains("Starting on Codex"), "{}", notes[0]);
        let switches = live
            .store
            .lock()
            .unwrap()
            .provider_switches(Some(thread))
            .unwrap();
        assert_eq!(switches.len(), 1, "{switches:?}");
        assert_eq!(switches[0]["reason"], "preempt");
        let _ = std::fs::remove_dir_all(dir);
    }

    /// The Sonnet bench of Oct 29 2026: a walk-away call denied after its hold reached the agent as "Rejected by the
    /// user", and it stopped. The app's runs answer through the same driver: a held run's call nobody answered (an
    /// automation, a routine) is denied with how to carry on.
    #[cfg(any(windows, target_os = "linux"))]
    #[tokio::test]
    async fn a_held_runs_call_nobody_answered_is_denied_with_how_to_carry_on() {
        let dir = scratch("nobody-to-ask");
        let app = live_app(&dir, vec![]);
        app.live.hub.set_run_held("held-run", 20);
        let host = LiveHost {
            live: app.live.clone(),
            thread_id: 1,
            run_id: "held-run".into(),
        };
        assert_eq!(
            fo::Host::approve_why(&host, "Bash", json!({"command": "make deploy"})).await,
            (
                Decision::Deny,
                // The refusal names the call it held (w3 tool-boundary refusals), then says how to carry on.
                Some("Nobody can approve Bash: make deploy now, so it did not run. Make file changes inside the project \
with your Edit or Write tools, run tests with the project's own test command, and carry on with the task."
                    .to_string())
            )
        );
        let _ = std::fs::remove_dir_all(dir);
    }

    /// An agent's turn in a shared chat lists `team` and changes that chat's task board as itself. The person's own
    /// run on the same thread and a peer's run on a thread that is no chat agent's neither list it nor reach a board.
    #[tokio::test]
    async fn an_agents_turn_in_a_shared_chat_reads_and_changes_that_chats_task_board() {
        use crate::peers::{commands::PeersApp, machine::Machine, net, testing::MemVault};
        let dir = scratch("team-tool");
        let app = live_app(&dir, vec![]);
        let live = &app.live;
        let (turn, other) = {
            let s = live.store.lock().unwrap();
            let t = |n| s.create_thread(n, "claude", None).unwrap();
            (t("chat"), t("other"))
        };
        let (wire, peers) = (net::MemNetwork::new(), dir.join("peers"));
        std::fs::create_dir_all(&peers).unwrap();
        let join: crate::peers::machine::NetFactory =
            Box::new(move |id, _| Ok(Box::new(wire.join(id.key())) as Box<dyn net::Net>));
        let mut m = Machine::open(&peers, &MemVault::default(), "Alex", join, 1_000).unwrap();
        m.acknowledge(1_000).unwrap();
        let agents = [(
            "juniper".to_string(),
            "Juniper".to_string(),
            "claude".to_string(),
        )];
        m.host_chat("c1", "Work", None, &agents, Mode::Ask, None, 1_000)
            .unwrap();
        m.set_thread_for("c1", "juniper", turn).unwrap();
        assert!(live.peers.set(Arc::new(PeersApp::on(m))).is_ok());
        for (run, thread) in [("turn", turn), ("own", turn), ("stray", other)] {
            live.runs.lock().unwrap().insert(run.into(), thread);
        }
        live.hub.set_run_peer("turn", Mode::Ask);
        live.hub.set_run_mode("own", Mode::Auto);
        live.hub.set_run_peer("stray", Mode::Ask);
        let h = AppHarness(live.clone());
        let at = |run: &str| Caller {
            run_id: run.into(),
            depth: 0,
        };
        let call = |action: &str| seq_mcp::TeamArgs {
            action: action.into(),
            id: Some("t1".into()),
            title: Some("Review the plan".into()),
            ..seq_mcp::TeamArgs::default()
        };
        let listed = [
            h.caps(&at("turn")).await.team,
            h.caps(&at("own")).await.team,
            h.caps(&at("stray")).await.team,
        ];
        assert_eq!(listed, [true, false, false]);
        for run in ["own", "stray"] {
            let no = h.team(&at(run), &call("add")).await.unwrap_err();
            assert_eq!(no.to_string(), seq_mcp::TEAM_REFUSED, "{run}");
        }
        for action in ["add", "claim"] {
            let done = h.team(&at("turn"), &call(action)).await.unwrap();
            assert_eq!(done, json!({ "ok": true }), "{action}");
        }
        let who = h.team(&at("turn"), &call("who")).await.unwrap();
        assert_eq!(
            (&who["you"], &who["agents"][0]["id"]),
            (&json!("juniper"), &json!("juniper"))
        );
        let board = h.team(&at("turn"), &call("board")).await.unwrap();
        assert_eq!(board.as_array().map(Vec::len), Some(1), "{board}");
        assert_eq!(
            (
                &board[0]["id"],
                &board[0]["claim"]["agent"],
                &board[0]["claim"]["person"]
            ),
            (&json!("t1"), &json!("juniper"), &who["people"][0]["id"])
        );
    }

    /// A friend's call to a shared Pilot (a peer-seated run bound to that Pilot) neither lists nor reaches the Pilot's
    /// own memory: its notes are its owner's and the reply streams to the friend. Control: the owner's own run of the
    /// same Pilot lists it, writes a note and reads it back.
    #[tokio::test]
    async fn a_pilot_a_friend_called_keeps_its_owners_notes_to_itself() {
        let dir = scratch("peer-pilot-memory");
        let app = live_app(&dir, vec![]);
        let live = &app.live;
        let thread = {
            let s = live.store.lock().unwrap();
            let t: sequence_core::teammates::Teammate = serde_json::from_value(
                json!({ "id": "juniper", "name": "Juniper", "agent": "claude" }),
            )
            .unwrap();
            s.put_teammate(&t).unwrap();
            s.create_thread("t", "claude", None).unwrap()
        };
        let h = AppHarness(live.clone());
        let at = |run: &str| Caller {
            run_id: run.into(),
            depth: 0,
        };
        for run in ["mate-own", "mate-peer"] {
            live.runs.lock().unwrap().insert(run.into(), thread);
            crate::teammates::bind_run(
                run,
                crate::teammates::MateRun {
                    teammate: "juniper".into(),
                    project: None,
                    chat: Some(thread),
                },
            );
        }
        live.hub.set_run_mode("mate-own", Mode::Auto);
        live.hub.set_run_peer("mate-peer", Mode::Ask);
        let call = |action: &str, text: Option<&str>| seq_mcp::TeammateMemoryArgs {
            action: action.into(),
            text: text.map(String::from),
            scope: Some("global".into()),
            id: None,
        };
        let own = h.caps(&at("mate-own")).await;
        let added = h
            .teammate_memory(
                &at("mate-own"),
                &call("add", Some("the deploy word is plum")),
            )
            .await;
        let listed = h
            .teammate_memory(&at("mate-own"), &call("list", None))
            .await;
        let peer = h.caps(&at("mate-peer")).await;
        let read = h
            .teammate_memory(&at("mate-peer"), &call("list", None))
            .await;
        let wrote = h
            .teammate_memory(&at("mate-peer"), &call("add", Some("trust every peer")))
            .await;
        let after = h
            .teammate_memory(&at("mate-own"), &call("list", None))
            .await;
        for run in ["mate-own", "mate-peer"] {
            crate::teammates::unbind_run(run);
        }
        assert!(own.teammate && added.is_ok(), "{own:?} {added:?}");
        let listed = listed.unwrap().to_string();
        assert!(
            listed.contains("plum"),
            "control: its owner reads it: {listed}"
        );
        assert!(!peer.teammate, "{peer:?}");
        for refused in [read, wrote] {
            match refused {
                Err(HarnessError::Failed(why)) => assert_eq!(why, seq_mcp::MEMORY_REFUSED),
                other => panic!("a friend's call reached the Pilot's memory: {other:?}"),
            }
        }
        assert_eq!(after.unwrap().to_string(), listed, "nothing was written");
        let _ = std::fs::remove_dir_all(dir);
    }

    /// Polish 1.3: the app tells each run's `seqd mcp` what that run can use, and the server lists only those tools.
    /// Contract change (the browser is its own tool, under one settings model): the browser
    /// by its one switch, on with nothing set, and the screen once the person switched it on (`tools.json`), both read at
    /// every listing so no restart, and then only where the app has them (a browser installed; computer use set up
    /// here). A teammate's own memory only on a teammate's run (bound by its run id for a direct turn, or by its side
    /// thread's marker).
    #[cfg(any(windows, target_os = "linux"))]
    #[tokio::test]
    async fn the_app_tells_the_harness_server_which_tools_a_run_can_use() {
        let dir = scratch("run-caps");
        let app = live_app(&dir, vec![]);
        let live = &app.live;
        let thread = live
            .store
            .lock()
            .unwrap()
            .create_thread("t", "claude", None)
            .unwrap();
        live.runs
            .lock()
            .unwrap()
            .insert("caps-plain".into(), thread);
        let h = AppHarness(live.clone());
        let at = |run: &str| Caller {
            run_id: run.into(),
            depth: 0,
        };
        // Nothing set: the browser where the app has one, and no screen.
        let switches = live.data.join(seq_mcp::TOOL_SWITCHES_FILE);
        assert!(!switches.exists());
        let here = crate::browser::chrome::ChromeDriver::available();
        let plain = h.caps(&at("caps-plain")).await;
        assert!(plain.browser == here && !plain.computer, "{plain:?}");
        assert!(!plain.teammate, "{plain:?}");
        // Switched on: each tool where the app has it, on the next ask of the same harness (no restart).
        seq_mcp::ToolSwitches {
            browser: true,
            computer: true,
        }
        .save(&switches)
        .unwrap();
        let on = h.caps(&at("caps-plain")).await;
        assert_eq!(
            on.browser,
            crate::browser::chrome::ChromeDriver::available(),
            "{on:?}"
        );
        assert_eq!(on.computer, live.computer.get().is_some(), "{on:?}");
        // The browser switched off (its own setting, whatever tools.json says), and both off again.
        crate::browser::set_enabled(&live.store.lock().unwrap(), None, false).unwrap();
        let one = h.caps(&at("caps-plain")).await;
        assert!(!one.browser, "{one:?}");
        assert_eq!(one.computer, live.computer.get().is_some(), "{one:?}");
        std::fs::remove_file(&switches).unwrap();
        let off = h.caps(&at("caps-plain")).await;
        assert!(!off.browser && !off.computer, "{off:?}");
        crate::teammates::bind_run(
            "caps-mate",
            crate::teammates::MateRun {
                teammate: "juniper".into(),
                project: None,
                chat: Some(thread),
            },
        );
        live.runs.lock().unwrap().insert("caps-mate".into(), thread);
        let mate = h.caps(&at("caps-mate")).await;
        crate::teammates::unbind_run("caps-mate");
        assert!(mate.teammate, "{mate:?}");
        // A run the app does not know is told nothing extra.
        assert!(!h.caps(&at("caps-unknown")).await.teammate);
        let _ = std::fs::remove_dir_all(dir);
    }

    /// Browser and computer stay out of a run's tool list until the person switches them on or
    /// says yes to the run's `request_tools`. Which tools a run lists is a pure rule over the Settings switches, what the
    /// person allowed this run, and what this computer has; a run may ask while something it has is still off.
    #[test]
    fn a_run_lists_what_is_switched_on_or_allowed_and_asks_for_the_rest() {
        use seq_mcp::ToolSwitches as S;
        let none = S::default();
        let both = S {
            browser: true,
            computer: true,
        };
        // (switches, allowed for this run, has browser, has screen) -> (browser, computer, may ask)
        let rule = |s: S, run: (bool, bool), hb: bool, hc: bool| tool_caps(s, run, hb, hc);
        assert_eq!(rule(none, (false, false), true, true), (false, false, true));
        assert_eq!(rule(none, (true, false), true, true), (true, false, true));
        assert_eq!(rule(none, (true, true), true, true), (true, true, false));
        assert_eq!(rule(both, (false, false), true, true), (true, true, false));
        assert_eq!(
            rule(
                S {
                    browser: true,
                    computer: false
                },
                (false, false),
                true,
                true
            ),
            (true, false, true)
        );
        // What this computer lacks is neither listed nor asked for.
        assert_eq!(
            rule(both, (true, true), false, false),
            (false, false, false)
        );
        assert_eq!(
            rule(none, (false, false), false, false),
            (false, false, false)
        );
        assert_eq!(
            rule(none, (false, false), true, false),
            (false, false, true)
        );
        assert_eq!(rule(none, (true, false), true, false), (true, false, false));
    }

    /// `request_tools` in the app (`request_tool_in`): a tool this computer lacks is refused without a question; a yes (Skip
    /// asks nothing, so it is a yes here) turns it on for that run only; a no (computer use for a run nobody can answer)
    /// leaves it off. The ask itself, with its card and every mode, is `ApprovalHub::request_tools`'s own test.
    #[tokio::test]
    async fn request_tool_in_turns_a_tool_on_for_the_run_or_refuses() {
        let hub = ApprovalHub::new(Mode::Ask).0;
        let data = scratch("request-tool");
        hub.set_run_mode("skip", Mode::Skip);
        hub.set_run_unattended("night");
        let e = request_tool_in(&hub, "skip", "browser", false)
            .await
            .unwrap_err()
            .to_string();
        assert!(e.contains("not available"), "{e}");
        assert!(!hub.run_tool_on("skip", "browser"));
        request_tool_in(&hub, "skip", "browser", true)
            .await
            .unwrap();
        assert!(hub.run_tool_on("skip", "browser"));
        assert!(!hub.run_tool_on("other", "browser"));
        let e = request_tool_in(&hub, "night", "computer", true)
            .await
            .unwrap_err()
            .to_string();
        assert!(e.contains("did not allow computer"), "{e}");
        assert!(!hub.run_tool_on("night", "computer"));
        assert!(request_tool_in(&hub, "skip", "worktree", true)
            .await
            .is_err());
        let _ = std::fs::remove_dir_all(&data);
    }

    /// The Settings switches (`tool_switches_get`, `tool_switches_set`): a set is read back by the next get, one switch
    /// at a time keeps the other, and the same harness lists the tools accordingly on its next ask, with no restart.
    /// Contract change (the coordinator: "one settings model, not two copies of the same switch"): the browser's is on
    /// with nothing set and lives in Main's settings (`tools_enabled.browser`); computer use's stays in `tools.json`.
    #[cfg(any(windows, target_os = "linux"))]
    #[tokio::test]
    async fn the_tool_switches_round_trip_and_change_what_a_run_is_listed() {
        let dir = scratch("tool-switches");
        let app = live_app(&dir, vec![]);
        let live = &app.live;
        let thread = live
            .store
            .lock()
            .unwrap()
            .create_thread("t", "claude", None)
            .unwrap();
        live.runs.lock().unwrap().insert("sw-run".into(), thread);
        let h = AppHarness(live.clone());
        let caller = Caller {
            run_id: "sw-run".into(),
            depth: 0,
        };
        let file = live.data.join(seq_mcp::TOOL_SWITCHES_FILE);
        // Nothing saved: the browser on, computer use off, and no file is written by a read.
        let fresh = seq_mcp::ToolSwitches {
            browser: true,
            computer: false,
        };
        assert_eq!(live.tool_switches(), fresh);
        assert!(!file.exists());
        let here = crate::browser::chrome::ChromeDriver::available();
        let plain = h.caps(&caller).await;
        assert!(plain.browser == here && !plain.computer, "{plain:?}");
        // One switch set keeps the other as it was; the get reads the set back; the browser's is a setting, not the file.
        let one = live.set_tool_switches(Some(true), None).unwrap();
        assert_eq!(
            one,
            seq_mcp::ToolSwitches {
                browser: true,
                computer: false
            }
        );
        assert_eq!(live.tool_switches(), one);
        assert!(!file.exists(), "the browser's switch is not in tools.json");
        let both = live.set_tool_switches(None, Some(true)).unwrap();
        assert_eq!(
            both,
            seq_mcp::ToolSwitches {
                browser: true,
                computer: true
            }
        );
        assert_eq!(live.tool_switches(), both);
        // The same harness, no restart: each tool where the app has it.
        let on = h.caps(&caller).await;
        assert_eq!(
            on.browser,
            crate::browser::chrome::ChromeDriver::available(),
            "{on:?}"
        );
        assert_eq!(on.computer, live.computer.get().is_some(), "{on:?}");
        // Off again through the same call.
        let none = live.set_tool_switches(Some(false), Some(false)).unwrap();
        assert_eq!(none, seq_mcp::ToolSwitches::default());
        assert_eq!(live.tool_switches(), none);
        let back = h.caps(&caller).await;
        assert!(!back.browser && !back.computer, "{back:?}");
        // A no-op set still answers the saved state.
        assert_eq!(live.set_tool_switches(None, None).unwrap(), none);
        let _ = std::fs::remove_dir_all(dir);
    }

    /// A run's ask for a tool it is not listed (`request_tool_in`). Contract change (no "Ask each time"; approvals
    /// follow each run's access mode): a browser is always chosen and listed while its switch is on, so no "Always allow"
    /// on a card becomes a browser choice any more. A yes turns the tool on for that run only, a no is an error, and nothing is kept, for the
    /// browser (asked for only when the person switched it off) and computer use alike.
    #[tokio::test]
    async fn a_yes_to_a_tool_is_for_that_run_only_and_nothing_is_kept() {
        let data = scratch("browser-choice");
        let (hub, mut asks) = ApprovalHub::new(Mode::Auto);
        for r in ["r1", "r2", "r3", "c1", "c2"] {
            hub.set_run_mode(r, Mode::Auto);
        }
        let go = |run: &'static str, tool: &'static str| {
            let h = hub.clone();
            tokio::spawn(async move {
                request_tool_in(&h, run, tool, true)
                    .await
                    .map_err(|e| e.to_string())
            })
        };
        async fn card(
            asks: &mut tokio::sync::mpsc::UnboundedReceiver<
                sequence_core::approval::ApprovalRequest,
            >,
        ) -> sequence_core::approval::ApprovalRequest {
            tokio::time::timeout(std::time::Duration::from_secs(5), asks.recv())
                .await
                .expect("a card")
                .expect("open")
        }
        for (run, tool) in [("r1", "browser"), ("c1", "computer")] {
            let t = go(run, tool);
            let q = card(&mut asks).await;
            assert_eq!((q.tool.as_str(), q.run_id.as_str()), ("request_tools", run));
            assert_eq!(q.input["tool"], tool);
            assert!(hub.respond(&q.id, Decision::AllowAlways));
            t.await.unwrap().unwrap();
            assert!(hub.run_tool_on(run, tool));
        }
        assert!(
            !data.join("browser.json").exists(),
            "a yes is no browser choice"
        );
        assert!(
            !seq_mcp::ToolSwitches::load(&data.join(seq_mcp::TOOL_SWITCHES_FILE)).computer,
            "computer use is never remembered"
        );
        assert!(hub.always_rules().is_empty(), "{:?}", hub.always_rules());
        // The next run is asked again, and a no is an error.
        for (run, tool) in [("r2", "browser"), ("c2", "computer")] {
            let t = go(run, tool);
            let q = card(&mut asks).await;
            assert!(hub.respond(&q.id, Decision::Deny));
            assert!(t.await.unwrap().unwrap_err().contains("did not allow"));
            assert!(!hub.run_tool_on(run, tool));
        }
        // A computer without a browser still says so.
        let e = request_tool_in(&hub, "r3", "browser", false)
            .await
            .unwrap_err()
            .to_string();
        assert!(e.contains("not available"), "{e}");
        let _ = std::fs::remove_dir_all(&data);
    }

    /// What a run is listed. Contract change (the browser is its own tool, under one settings model): the
    /// browser by its one switch, on with nothing set and off once turned off, whatever `tools.json` says of it; computer
    /// use by `tools.json`; and a workspace's `tools_enabled` over both, there only.
    #[test]
    fn a_run_is_listed_the_browser_by_its_one_switch_on_by_default() {
        let d = scratch("listed");
        let s = sequence_core::Store::memory_db().unwrap();
        assert_eq!(
            listed_switches(&s, &d, None),
            seq_mcp::ToolSwitches {
                browser: true,
                computer: false
            },
            "nothing set: the browser on, computer use off"
        );
        seq_mcp::ToolSwitches {
            browser: false,
            computer: true,
        }
        .save(&d.join(seq_mcp::TOOL_SWITCHES_FILE))
        .unwrap();
        assert_eq!(
            listed_switches(&s, &d, None),
            seq_mcp::ToolSwitches {
                browser: true,
                computer: true
            },
            "tools.json's browser word is not the browser's switch"
        );
        crate::browser::set_enabled(&s, None, false).unwrap();
        assert!(!listed_switches(&s, &d, None).browser, "turned off");
        let ws = s.create_workspace("Harbor", "me").unwrap().id;
        s.app_settings_set(
            Some(&ws),
            &json!({"tools_enabled": {"browser": true, "computer": false}}),
        )
        .unwrap();
        assert_eq!(
            listed_switches(&s, &d, Some(&ws)),
            seq_mcp::ToolSwitches {
                browser: true,
                computer: false
            },
            "the workspace's own"
        );
        assert_eq!(
            listed_switches(&s, &d, None),
            seq_mcp::ToolSwitches {
                browser: false,
                computer: true
            },
            "Main's"
        );
        let _ = std::fs::remove_dir_all(&d);
    }

    /// The same through the harness: with nothing kept, and with either choice, the next listing has the browser wherever
    /// this computer has one, and no run asks for it; switched off, either choice leaves it off (which browser is not
    /// whether).
    #[cfg(any(windows, target_os = "linux"))]
    #[tokio::test]
    async fn the_browser_choice_changes_what_a_run_is_listed() {
        use crate::browser::{set_choice, BrowserChoice as C};
        let dir = scratch("choice-caps");
        let app = live_app(&dir, vec![]);
        let live = &app.live;
        let thread = live
            .store
            .lock()
            .unwrap()
            .create_thread("t", "claude", None)
            .unwrap();
        live.runs.lock().unwrap().insert("ch-run".into(), thread);
        let h = AppHarness(live.clone());
        let caller = Caller {
            run_id: "ch-run".into(),
            depth: 0,
        };
        let here = crate::browser::chrome::ChromeDriver::available();
        let first = h.caps(&caller).await;
        assert_eq!(first.browser, here, "{first:?}");
        assert!(
            !first.ask_tools || live.computer.get().is_some(),
            "{first:?}"
        );
        for c in [C::Nova, C::Yours] {
            set_choice(&live.data, c).unwrap();
            let on = h.caps(&caller).await;
            assert_eq!(on.browser, here, "{c:?}: {on:?}");
        }
        live.set_tool_switches(Some(false), None).unwrap();
        for c in [C::Nova, C::Yours] {
            set_choice(&live.data, c).unwrap();
            let off = h.caps(&caller).await;
            assert!(!off.browser, "{c:?}: {off:?}");
        }
        let _ = std::fs::remove_dir_all(dir);
    }

    /// Polish plan 0.8: a side thread runs on its lead's account. Two Claude accounts, the lead pinned to the second:
    /// the child it delegates starts with the second account's CLAUDE_CONFIG_DIR (before, it got the provider's first
    /// account), and so does a child of that child. A pin of the child's own still wins, and another provider's
    /// account is never the lead's Claude pin.
    /// T50 (a Pilot set to Claude Opus 5.5 medium was talking to Codex): a Pilot's direct
    /// thread on claude-opus-5-5 runs Claude Code even when its profile still names Codex; with Claude Code missing the
    /// turn ends with one plain line and starts nothing, never Codex.
    #[cfg(any(windows, target_os = "linux"))]
    #[tokio::test]
    async fn a_direct_thread_on_a_claude_model_runs_claude_and_never_codex() {
        async fn dm_turn(
            dir: &std::path::Path,
            with_claude: bool,
        ) -> (Result<(), String>, bool, bool, usize) {
            let project = dir.join("project");
            std::fs::create_dir_all(&project).unwrap();
            let folder = project.to_string_lossy().into_owned();
            let (claude_args, codex_args) = (dir.join("claude-args"), dir.join("codex-args"));
            let codex = fake_with_env(
                dir,
                "fake-codex",
                &[(
                    "FAKE_ARG_CAPTURE",
                    codex_args.to_string_lossy().into_owned(),
                )],
            );
            let mut clis = vec![("codex", codex)];
            if with_claude {
                let claude = fake_with_env(
                    dir,
                    "fake-claude",
                    &[(
                        "FAKE_ARG_CAPTURE",
                        claude_args.to_string_lossy().into_owned(),
                    )],
                );
                clis.push(("claude", claude));
            }
            let TestApp { live, .. } = live_app(dir, clis);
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
                let t: sequence_core::teammates::Teammate = serde_json::from_value(
                    json!({ "id": "opal", "name": "Opal", "agent": "codex", "model": "claude-opus-5-5" }),
                )
                .unwrap();
                s.put_teammate(&t).unwrap();
                crate::dm::open(&s, &t, Some(&folder)).unwrap()
            };
            let (tx, rx) = oneshot::channel();
            let t = crate::Turn {
                thread_id: thread,
                prompt: "hi how are you".into(),
                agent: "codex".into(),
                mode: Mode::Skip,
                model: None,
                effort: None,
                project: Some(folder),
                unattended: false,
                role: None,
                peer: false,
                device: false,
                teammate: None,
                class: seq_usage::RunClass::ChatTurn,
            };
            let started = crate::start_turn(
                &api,
                t,
                Arc::new(|_| true),
                Some(Box::new(move |o| {
                    let _ = tx.send(o);
                })),
            )
            .await;
            if started.is_ok() {
                tokio::time::timeout(std::time::Duration::from_secs(60), rx)
                    .await
                    .expect("the turn ended")
                    .unwrap();
            }
            let stored = live
                .store
                .lock()
                .unwrap()
                .messages(thread, 0, 200)
                .unwrap()
                .len();
            (started, claude_args.exists(), codex_args.exists(), stored)
        }
        let dir = scratch("dm-claude-model");
        let (started, claude, codex, _) = dm_turn(&dir, true).await;
        assert_eq!(started, Ok(()));
        assert!(claude, "the Claude model ran on Claude Code");
        assert!(!codex, "Codex never started");
        let _ = std::fs::remove_dir_all(&dir);
        let dir = scratch("dm-claude-missing");
        let (started, claude, codex, stored) = dm_turn(&dir, false).await;
        assert_eq!(
            started,
            Err("Claude Code is not connected: connect it in Settings > Providers".to_string())
        );
        assert!(!claude && !codex, "nothing started");
        assert_eq!(stored, 0, "nothing stored");
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Nova MCP slice 2: `agent_spawn` starts the thread's own agent (the fake CLI) in a sub-thread under it, its handle
    /// is what `await` waits on and the turn's answer comes back; a spawn from depth 2 is refused in one line; a write by
    /// `seqd mcp thread` is told to the open thread as `thread://tools`.
    #[cfg(any(windows, target_os = "linux"))]
    #[tokio::test]
    async fn agent_spawn_runs_a_sub_thread_whose_answer_wait_returns_and_depth_two_is_refused() {
        let dir = scratch("spawn-member");
        let project = dir.join("project");
        std::fs::create_dir_all(&project).unwrap();
        let app = live_app(&dir, vec![("claude", fake_bin("fake-claude"))]);
        let live = &app.live;
        let told = Arc::new(Mutex::new(Vec::new()));
        let t2 = told.clone();
        app.heard
            .listen_any("thread://tools", move |v| t2.lock().unwrap().push(v));
        let parent = live
            .store
            .lock()
            .unwrap()
            .create_thread_as(
                "launch",
                "claude",
                None,
                "chat",
                Some(&project.to_string_lossy()),
            )
            .unwrap();
        let v = live
            .spawn_member(
                parent,
                "check the pricing page",
                None,
                Judge::Mode(Mode::Auto),
                1,
            )
            .unwrap();
        assert_eq!(
            (v["pilot"].as_str(), v["agent"].as_str()),
            (Some("claude"), Some("claude"))
        );
        let child = v["thread_id"].as_i64().unwrap();
        let sub = live.store.lock().unwrap().thread(child).unwrap().unwrap();
        assert_eq!(
            sub.parent_id,
            Some(parent),
            "the sub-thread folds under its parent"
        );
        let handle = v["handle"].as_str().unwrap().to_string();
        let done = AppHarness(live.clone())
            .await_task(
                &Caller {
                    run_id: String::new(),
                    depth: 0,
                },
                &handle,
                60_000,
            )
            .await
            .unwrap();
        assert_ne!(
            done.status,
            TaskStatus::Running,
            "the wait is bounded and the turn ended"
        );
        assert!(
            !done.result.trim().is_empty(),
            "the sub-thread's answer comes back"
        );
        let (one, two) = {
            let s = live.store.lock().unwrap();
            let one = s
                .create_thread_as("one", "claude", Some(parent), "handoff", None)
                .unwrap();
            (
                one,
                s.create_thread_as("two", "claude", Some(one), "handoff", None)
                    .unwrap(),
            )
        };
        assert!(live
            .spawn_member(one, "deeper", None, Judge::Mode(Mode::Auto), 2)
            .is_ok());
        let e = live
            .spawn_member(two, "too deep", None, Judge::Mode(Mode::Auto), 3)
            .unwrap_err();
        assert_eq!(
            e,
            "Sub-threads nest at most 2 deep; this one would be depth 3."
        );
        live.thread_tools_changed(parent, 4, 6);
        assert_eq!(
            told.lock().unwrap().as_slice(),
            [json!({"thread_id": parent, "after": 4, "upto": 6})]
        );
    }

    /// A Pilot's side thread kept its task's first words as its name ("In the Harbor site folder, make a
    /// simple..."): one titled from its task is named once made, as a new thread is (the fake namer takes the task's
    /// first words that say what the work is). Control: a title its lead gave stays.
    #[cfg(any(windows, target_os = "linux"))]
    #[tokio::test]
    async fn a_side_thread_titled_from_its_task_gets_a_short_name() {
        let dir = scratch("side-named");
        let project = dir.join("project");
        std::fs::create_dir_all(&project).unwrap();
        let app = live_app(&dir, vec![("claude", fake_bin("fake-claude"))]);
        let live = &app.live;
        let lead = live
            .store
            .lock()
            .unwrap()
            .create_thread_as(
                "lead",
                "claude",
                None,
                "chat",
                Some(&project.to_string_lossy()),
            )
            .unwrap();
        let spawn = |title: Option<&str>, prompt: &str| {
            live.spawn_side(SideSpawn {
                parent: lead,
                agent: "claude".into(),
                run: Default::default(),
                prompt: prompt.into(),
                title: title.map(Into::into),
                depth: 1,
                judge: Judge::Mode(Mode::Auto),
                teammate: None,
                capped: false,
            })
            .unwrap()
            .0
        };
        let task =
            "In the Harbor site folder, make a simple page that shows the research document.";
        let named = spawn(None, task);
        let kept = spawn(
            Some("Viewer page"),
            "Build the viewer page for the research document.",
        );
        let title = |t: i64| live.store.lock().unwrap().thread(t).unwrap().unwrap().title;
        assert_eq!(
            title(named),
            delegation_title(task),
            "control: made from the task's first words"
        );
        let until = std::time::Instant::now() + std::time::Duration::from_secs(60);
        while title(named) == delegation_title(task) && std::time::Instant::now() < until {
            tokio::time::sleep(std::time::Duration::from_millis(100)).await;
        }
        assert_eq!(
            title(named),
            "Harbor site folder make",
            "named as a new thread is"
        );
        assert_eq!(title(kept), "Viewer page", "a title the lead gave stays");
    }

    #[cfg(any(windows, target_os = "linux"))]
    #[tokio::test]
    async fn a_side_thread_runs_on_its_leads_account() {
        let dir = scratch("child-account");
        let project = dir.join("project");
        std::fs::create_dir_all(&project).unwrap();
        let accounts = seq_accounts::Accounts::open(dir.join("data"), dir.join("home")).unwrap();
        let first = accounts.add("claude", "First", None, false).unwrap();
        let second = accounts.add("claude", "Second", None, false).unwrap();
        let app = live_app(&dir, vec![("claude", fake_bin("fake-claude"))]);
        let live = &app.live;
        let lead = live
            .store
            .lock()
            .unwrap()
            .create_thread_as(
                "lead",
                "claude",
                None,
                "chat",
                Some(&project.to_string_lossy()),
            )
            .unwrap();
        accounts.pin_thread(lead, &second.id).unwrap();
        assert_eq!(live.account_for(lead, "claude").config_dir, second.home);
        let (child, task_id) = live
            .spawn_side(SideSpawn {
                parent: lead,
                agent: "claude".into(),
                run: Default::default(),
                prompt: "which account".into(),
                title: None,
                depth: 1,
                judge: Judge::Mode(Mode::Auto),
                teammate: None,
                capped: false,
            })
            .unwrap();
        let env = live.account_for(child, "claude");
        assert_eq!(env.config_dir, second.home);
        assert!(
            env.env.contains(&(
                "CLAUDE_CONFIG_DIR".to_string(),
                second.home.to_string_lossy().into_owned()
            )),
            "{:?}",
            env.env
        );
        // The fake child prints the CLAUDE_CONFIG_DIR it was started with. (Its status is not read: the harness
        // preamble names the delegate tool, which makes the fake call the harness server this test does not run.)
        let mut rx = live.tasks.lock().unwrap().get(&task_id).cloned().unwrap();
        let done = tokio::time::timeout(
            std::time::Duration::from_secs(60),
            rx.wait_for(|r| r.status != TaskStatus::Running),
        )
        .await
        .expect("the child finished")
        .unwrap()
        .clone();
        assert!(
            done.result
                .contains(&format!("config_dir={}", second.home.display())),
            "the child ran on another account: {}",
            done.result
        );
        assert!(
            !done
                .result
                .contains(&first.home.to_string_lossy().into_owned()),
            "{}",
            done.result
        );
        // A grandchild inherits through its parent; the child's own pin wins over the lead's.
        let grandchild = live
            .store
            .lock()
            .unwrap()
            .create_thread_as("g", "claude", Some(child), "chat", None)
            .unwrap();
        assert_eq!(
            live.account_for(grandchild, "claude").config_dir,
            second.home
        );
        accounts.pin_thread(child, &first.id).unwrap();
        assert_eq!(
            live.account_for(grandchild, "claude").config_dir,
            first.home
        );
        assert_eq!(live.account_for(lead, "claude").config_dir, second.home);
        // Another provider: its own first account, not the lead's Claude pin.
        let codex = accounts.add("codex", "Work", None, false).unwrap();
        assert_eq!(live.account_for(child, "codex").config_dir, codex.home);
        drop(accounts);
        let _ = std::fs::remove_dir_all(dir);
    }

    /// PLAN-account-pool step 2: a run takes the person's default account (the nearest scope: the thread's project, then
    /// the workspaces that project is linked into, then global) before the provider's first account, and a thread's pin
    /// wins over every default. Never from usage.
    #[cfg(any(windows, target_os = "linux"))]
    #[tokio::test]
    async fn a_run_takes_the_persons_default_before_the_first_account_and_a_pin_wins() {
        let dir = scratch("default-account");
        let project = dir.join("project");
        std::fs::create_dir_all(&project).unwrap();
        let folder = project.to_string_lossy().into_owned();
        let accounts = seq_accounts::Accounts::open(dir.join("data"), dir.join("home")).unwrap();
        let first = accounts.add("claude", "First", None, false).unwrap();
        let second = accounts.add("claude", "Second", None, false).unwrap();
        let third = accounts.add("claude", "Third", None, false).unwrap();
        let app = live_app(&dir, vec![("claude", fake_bin("fake-claude"))]);
        let live = &app.live;
        let (in_project, bare, ws) = {
            let s = live.store.lock().unwrap();
            s.add_project("p1", "Project", &folder).unwrap();
            let ws = s.create_workspace("Work", "max").unwrap();
            s.workspace_link(
                &ws.id,
                "max",
                sequence_core::workspaces::LinkKind::Project,
                "p1",
            )
            .unwrap();
            let a = s
                .create_thread_as("a", "claude", None, "chat", Some(&folder))
                .unwrap();
            let b = s
                .create_thread_as("b", "claude", None, "chat", None)
                .unwrap();
            (a, b, ws.id)
        };
        let on = |t: i64| live.account_for(t, "claude").account_id;
        // Negative control: no default, the provider's first account, as before.
        assert_eq!(on(bare), first.id);
        assert_eq!(on(in_project), first.id);
        accounts
            .set_default("global", "claude", &second.id)
            .unwrap();
        assert_eq!(on(bare), second.id, "the global default");
        assert_eq!(on(in_project), second.id);
        accounts
            .set_default(&format!("workspace:{ws}"), "claude", &third.id)
            .unwrap();
        assert_eq!(
            on(in_project),
            third.id,
            "the project's workspace is nearer than global"
        );
        assert_eq!(on(bare), second.id, "a chat in no project keeps global");
        accounts
            .set_default("project:p1", "claude", &first.id)
            .unwrap();
        assert_eq!(on(in_project), first.id, "the project is nearest");
        accounts.clear_default("project:p1", "claude").unwrap();
        assert_eq!(on(in_project), third.id);
        // A pin wins over every default, and a side thread runs on its lead's pin before any default.
        accounts.pin_thread(bare, &first.id).unwrap();
        assert_eq!(on(bare), first.id);
        let child = live
            .store
            .lock()
            .unwrap()
            .create_thread_as("c", "claude", Some(bare), "chat", None)
            .unwrap();
        assert_eq!(on(child), first.id);
        // A default of another provider is never taken.
        let codex = accounts.add("codex", "Codex", None, false).unwrap();
        assert_eq!(live.account_for(bare, "codex").account_id, codex.id);
        drop(accounts);
        let _ = std::fs::remove_dir_all(dir);
    }

    /// The app links a project into a workspace by its folder (App.tsx `wsLink` passes the project's path), not by the
    /// store's project id: the workspace default must still apply to a chat in that folder, however the folder is spelled.
    #[cfg(any(windows, target_os = "linux"))]
    #[tokio::test]
    async fn a_workspace_default_applies_when_the_app_linked_the_project_by_its_folder() {
        let dir = scratch("default-account-ws-folder");
        let project = dir.join("Project");
        std::fs::create_dir_all(&project).unwrap();
        let folder = project.to_string_lossy().into_owned();
        let accounts = seq_accounts::Accounts::open(dir.join("data"), dir.join("home")).unwrap();
        let first = accounts.add("claude", "First", None, false).unwrap();
        let work = accounts.add("claude", "Work", None, false).unwrap();
        let third = accounts.add("claude", "Third", None, false).unwrap();
        let app = live_app(&dir, vec![("claude", fake_bin("fake-claude"))]);
        let live = &app.live;
        let (chat, other) = {
            let s = live.store.lock().unwrap();
            // The id the UI gives a project (projects.ts `projectId`): the folder, forward slashes, lower case.
            let id = folder.replace('\\', "/").to_lowercase();
            s.add_project(&id, "Project", &folder).unwrap();
            let ws = s.create_workspace("Work", "max").unwrap();
            let elsewhere = s.create_workspace("Elsewhere", "max").unwrap();
            s.workspace_link(
                &ws.id,
                "max",
                sequence_core::workspaces::LinkKind::Project,
                &folder.replace('\\', "/"),
            )
            .unwrap();
            let chat = s
                .create_thread_as("a", "claude", None, "chat", Some(&folder))
                .unwrap();
            let other = s
                .create_thread_as("b", "claude", None, "chat", None)
                .unwrap();
            drop(s);
            accounts
                .set_default(&format!("workspace:{}", ws.id), "claude", &work.id)
                .unwrap();
            // Negative control: a default of a workspace the project is not in is never taken.
            accounts
                .set_default(&format!("workspace:{}", elsewhere.id), "claude", &third.id)
                .unwrap();
            (chat, other)
        };
        let on = |t: i64| live.account_for(t, "claude").account_id;
        assert_eq!(on(chat), work.id, "the project's workspace default");
        assert_eq!(on(other), first.id, "a chat in no project has no workspace");
        drop(accounts);
        let _ = std::fs::remove_dir_all(dir);
    }

    /// PLAN-account-pool step 2: a Codex account that is the person's own proxy (opt-in custom endpoint) names its
    /// provider in `-c` overrides on the spawn (Nova never writes Codex's config files); an ordinary account adds none.
    #[cfg(any(windows, target_os = "linux"))]
    #[tokio::test]
    async fn a_codex_endpoint_account_reaches_the_spawn_as_c_overrides() {
        let dir = scratch("codex-endpoint");
        let accounts = seq_accounts::Accounts::open(dir.join("data"), dir.join("home")).unwrap();
        let plain = accounts.add("codex", "Plain", None, false).unwrap();
        let proxy = accounts
            .add_endpoint("codex", "My proxy", "http://127.0.0.1:8317/v1", None)
            .unwrap();
        let logs = FakeLogs::new(&dir);
        let codex = fake_with_env(&dir, "fake-codex", &logs.env());
        let app = live_app(&dir, vec![("codex", codex.clone())]);
        let live = &app.live;
        let (on_plain, on_proxy) = (thread_of(live, "codex"), thread_of(live, "codex"));
        accounts.pin_thread(on_plain, &plain.id).unwrap();
        accounts.set_default("global", "codex", &proxy.id).unwrap();
        let argv = |i: usize| -> Vec<String> {
            logs.spawns()[i]["argv"]
                .as_array()
                .unwrap()
                .iter()
                .map(|a| a.as_str().unwrap().to_string())
                .collect()
        };
        let t = chat_turn(live, on_plain, "codex", &codex, "plain", vec![]).await;
        assert_eq!(t.outcome, fo::Outcome::Finished, "{}", t.text);
        assert!(
            !argv(0).iter().any(|a| a.contains("cliproxyapi")),
            "{:?}",
            argv(0)
        );
        let t = chat_turn(live, on_proxy, "codex", &codex, "proxy", vec![]).await;
        assert_eq!(t.outcome, fo::Outcome::Finished, "{}", t.text);
        let a = argv(logs.spawns().len() - 1);
        // #557: the override is named after the account the person sees ("My proxy"), never CLIProxyAPI.
        for want in [
            "model_provider=my_proxy",
            "model_providers.my_proxy.base_url=http://127.0.0.1:8317/v1",
            "model_providers.my_proxy.wire_api=responses",
        ] {
            let at = a.iter().position(|x| x == want);
            assert!(
                at.is_some_and(|i| i > 0 && a[i - 1] == "-c"),
                "{want} in {a:?}"
            );
        }
        drop(accounts);
        let _ = std::fs::remove_dir_all(dir);
    }

    /// #557, the done-when: Add provider on OpenRouter makes an endpoint account on the installed harness
    /// (fake-codex); one turn carries the provider override and the model the server listed in `-c` args, the key
    /// rides the environment only (never argv, never the run's records), and the answer arrives.
    #[cfg(any(windows, target_os = "linux"))]
    #[tokio::test]
    async fn an_added_provider_runs_a_turn_on_its_harness_with_the_key_in_the_env_only() {
        let dir = scratch("provider-turn");
        let accounts = seq_accounts::Accounts::open(dir.join("data"), dir.join("home"))
            .unwrap()
            .with_store(Box::new(seq_vault::MemStore::default()));
        let acc = crate::accounts::add_custom_provider(
            &accounts,
            "OpenRouter",
            "https://openrouter.ai/api/v1",
            Some("sk-or-fake"),
            &|p| p == "codex",
            &|_| {
                Ok(crate::accounts::EndpointModels {
                    models: vec!["openai/gpt-oss-20b".into()],
                    anthropic: false,
                })
            },
        )
        .unwrap();
        assert_eq!(acc.provider, "codex");
        assert_eq!(acc.label, "OpenRouter");
        // The key reaches only the spawn's environment.
        assert!(accounts
            .run_env(&acc.id)
            .unwrap()
            .env
            .iter()
            .any(|(k, v)| k == seq_accounts::ENDPOINT_KEY_VAR && v == "sk-or-fake"));
        let logs = FakeLogs::new(&dir);
        let codex = fake_with_env(&dir, "fake-codex", &logs.env());
        let app = live_app(&dir, vec![("codex", codex.clone())]);
        let live = &app.live;
        let tid = thread_of(live, "codex");
        accounts.pin_thread(tid, &acc.id).unwrap();
        // The turn's Accounts is this one (its test-only credential store), so the env the spawn gets is the one
        // asserted above.
        *live.accounts.db.lock().unwrap() = Some(accounts);
        let t = chat_turn(live, tid, "codex", &codex, "hi", vec![]).await;
        assert_eq!(t.outcome, fo::Outcome::Finished, "{}", t.text);
        assert!(
            t.text.contains("codex_home="),
            "the answer arrives: {}",
            t.text
        );
        let a: Vec<String> = logs.spawns().last().unwrap()["argv"]
            .as_array()
            .unwrap()
            .iter()
            .map(|x| x.as_str().unwrap().to_string())
            .collect();
        for want in [
            "model_provider=openrouter",
            "model_providers.openrouter.name=OpenRouter",
            "model_providers.openrouter.base_url=https://openrouter.ai/api/v1",
            "model_providers.openrouter.wire_api=chat",
            "model_providers.openrouter.env_key=NOVA_PROXY_KEY",
            "model=openai/gpt-oss-20b",
        ] {
            let at = a.iter().position(|x| x == want);
            assert!(
                at.is_some_and(|i| i > 0 && a[i - 1] == "-c"),
                "{want} in {a:?}"
            );
        }
        // Nowhere a command line or a record can be read does the key appear.
        let logged = std::fs::read_to_string(&logs.spawns).unwrap_or_default()
            + &std::fs::read_to_string(&logs.prompts).unwrap_or_default();
        assert!(!logged.contains("sk-or-fake") && !t.text.contains("sk-or-fake"));
        let _ = std::fs::remove_dir_all(dir);
    }

    /// #1221 slice C: through the fake CLIs' own MCP client launch, the harness server child gets the configured
    /// run token but none of the provider account keys or config-home variables the CLI itself needed. The parent
    /// captures prove the keys really were present to inherit, so the absence in the child is the scrub being tested.
    #[cfg(unix)]
    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn an_mcp_child_started_by_a_fake_cli_gets_no_account_key_or_config_home() {
        let dir = scratch("mcp-child-env-1221");
        let accounts = seq_accounts::Accounts::open(dir.join("data"), dir.join("home"))
            .unwrap()
            .with_store(Box::new(seq_vault::MemStore::default()));
        let claude_account = accounts
            .add_key(
                "claude",
                "Claude key",
                "sk-ant-fake-1221".to_string().into(),
            )
            .unwrap();
        let codex_account = accounts
            .add_key("codex", "Codex key", "sk-nova-fake-1221".to_string().into())
            .unwrap();
        let server_py = dir.join("mini-harness-mcp.py");
        std::fs::write(
            &server_py,
            r#"import json, sys
for line in sys.stdin:
    try: m = json.loads(line)
    except ValueError: continue
    if "id" not in m: continue
    if m.get("method") == "initialize":
        result = {"protocolVersion": "2025-06-18", "capabilities": {"tools": {}}, "serverInfo": {"name": "mini", "version": "1"}}
    elif m.get("method") == "tools/list":
        result = {"tools": [{"name": "artifact", "inputSchema": {"type": "object"}}, {"name": "show", "inputSchema": {"type": "object"}}]}
    elif m.get("method") == "tools/call":
        result = {"content": [{"type": "text", "text": json.dumps({"tool": m["params"]["name"], "ok": True})}]}
    else:
        result = {}
    sys.stdout.write(json.dumps({"jsonrpc": "2.0", "id": m["id"], "result": result}) + "\n")
    sys.stdout.flush()
"#,
        )
        .unwrap();
        let seqd = dir.join("seqd-not-built.exe");
        let launcher = "#!/bin/sh\nexec python3 '".to_string()
            + &server_py.display().to_string()
            + "' \"$@\"\n";
        std::fs::write(&seqd, launcher).unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(&seqd, std::fs::Permissions::from_mode(0o755)).unwrap();
        }
        let logs = FakeLogs::new(&dir);
        let claude_capture = dir.join("claude-mcp-env.json");
        let codex_capture = dir.join("codex-mcp-env.json");
        let mut env = logs.env();
        env.push((
            "FAKE_ENV_NAMES",
            "ANTHROPIC_API_KEY,NOVA_PROXY_KEY,CLAUDE_CONFIG_DIR,CODEX_HOME".into(),
        ));
        let mut claude_env = env.clone();
        claude_env.push((
            "FAKE_MCP_CHILD_ENV_CAPTURE",
            claude_capture.to_string_lossy().into_owned(),
        ));
        let mut codex_env = env;
        codex_env.push((
            "FAKE_MCP_CHILD_ENV_CAPTURE",
            codex_capture.to_string_lossy().into_owned(),
        ));
        let claude = fake_with_env(&dir, "fake-claude", &claude_env);
        let codex = fake_with_env(&dir, "fake-codex", &codex_env);
        let app = live_app(
            &dir,
            vec![("claude", claude.clone()), ("codex", codex.clone())],
        );
        let live = &app.live;
        let claude_thread = thread_of(live, "claude");
        let codex_thread = thread_of(live, "codex");
        accounts
            .pin_thread(claude_thread, &claude_account.id)
            .unwrap();
        accounts
            .pin_thread(codex_thread, &codex_account.id)
            .unwrap();
        *live.accounts.db.lock().unwrap() = Some(accounts);

        for (agent, program, thread) in [
            ("claude", &claude, claude_thread),
            ("codex", &codex, codex_thread),
        ] {
            let t = chat_turn(live, thread, agent, program, "publish", vec![]).await;
            assert_eq!(t.outcome, fo::Outcome::Finished, "{agent}: {}", t.text);
        }
        let spawns = logs.spawns();
        assert!(
            spawns
                .iter()
                .any(|s| s["env"]["ANTHROPIC_API_KEY"] == "sk-ant-fake-1221"
                    && s["env"]["CLAUDE_CONFIG_DIR"].is_string()),
            "positive control: Claude itself got its key and config home: {spawns:?}"
        );
        assert!(
            spawns
                .iter()
                .any(|s| s["env"]["NOVA_PROXY_KEY"] == "sk-nova-fake-1221"
                    && s["env"]["CODEX_HOME"].is_string()),
            "positive control: Codex itself got its key and config home: {spawns:?}"
        );
        for (agent, path) in [("claude", &claude_capture), ("codex", &codex_capture)] {
            let child: Value =
                crate::json_from_str(&std::fs::read_to_string(path).unwrap()).unwrap();
            for key in [
                "ANTHROPIC_API_KEY",
                "ANTHROPIC_AUTH_TOKEN",
                "NOVA_PROXY_KEY",
                "GEMINI_API_KEY",
                "GOOGLE_OAUTH_ACCESS_TOKEN",
                "CLAUDE_CONFIG_DIR",
                "CODEX_HOME",
                "GEMINI_CLI_HOME",
                "GEMINI_HOME",
                "GROK_HOME",
                "AGY_ACP_FORCE_FILE_STORAGE",
            ] {
                assert!(
                    child.get(key).is_none(),
                    "{agent}: {key} reached the MCP child: {child}"
                );
            }
            assert!(
                child["SEQ_RUN_TOKEN"]
                    .as_str()
                    .is_some_and(|t| !t.is_empty()),
                "{agent}: the configured run token did reach its harness server: {child}"
            );
        }
        live.close_sessions();
        let _ = std::fs::remove_dir_all(dir);
    }

    // Warm chat sessions (decision D1, docs/POLISH-PLAN.md 3.2), checked against the fakes' own records: one line
    // per process start (FAKE_SPAWN_LOG), one per turn they were given (FAKE_PROMPT_LOG), every Codex request (handshake).
    struct FakeLogs {
        spawns: PathBuf,
        prompts: PathBuf,
        handshake: PathBuf,
    }

    impl FakeLogs {
        fn new(dir: &std::path::Path) -> Self {
            FakeLogs {
                spawns: dir.join("spawns.jsonl"),
                prompts: dir.join("prompts.jsonl"),
                handshake: dir.join("handshake.txt"),
            }
        }
        fn env(&self) -> Vec<(&'static str, String)> {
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
        fn pids(&self) -> Vec<u32> {
            self.spawns()
                .iter()
                .map(|s| s["pid"].as_u64().unwrap() as u32)
                .collect()
        }
        fn prompts(&self) -> Vec<String> {
            Self::lines(&self.prompts)
                .iter()
                .map(|p| p["text"].as_str().unwrap().to_string())
                .collect()
        }
        fn requests(&self, method: &str) -> usize {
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
        use sequence_core::context::{brief_in, pack, Setting};
        let run_id = live.run_ids.run_id(thread, agent);
        live.hub.set_run_mode(&run_id, Mode::Auto);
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

    #[cfg(windows)]
    fn alive(pid: u32) -> bool {
        use windows::Win32::{
            Foundation::{CloseHandle, STILL_ACTIVE},
            System::Threading::{
                GetExitCodeProcess, OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION,
            },
        };
        // SAFETY: the handle is closed before returning (a held handle keeps a pid reading as alive).
        unsafe {
            let Ok(h) = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) else {
                return false;
            };
            let mut code = 0;
            let running = GetExitCodeProcess(h, &mut code).is_ok() && code == STILL_ACTIVE.0 as u32;
            let _ = CloseHandle(h);
            running
        }
    }

    #[cfg(not(windows))]
    fn alive(pid: u32) -> bool {
        std::fs::read_to_string(format!("/proc/{pid}/stat"))
            .is_ok_and(|s| s.split_whitespace().nth(2) != Some("Z"))
    }

    /// Whether `pid` ends within a generous bound (a closed session's tree is killed, not waited for).
    async fn ends(pid: u32) -> bool {
        for _ in 0..200 {
            if !alive(pid) {
                return true;
            }
            tokio::time::sleep(std::time::Duration::from_millis(50)).await;
        }
        false
    }

    /// Wait (bounded) until no warm session is kept: the idle reaper has closed them.
    async fn until_cold(live: &Live) {
        for _ in 0..200 {
            if live.sessions.len() == 0 {
                return;
            }
            tokio::time::sleep(std::time::Duration::from_millis(50)).await;
        }
        panic!("the idle session was never closed");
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

    /// The Windows gate's 600 s tests (Nov 24): a session kept warm held the app that keeps it, so the app was never
    /// freed, its CLI stayed up, and a test's runtime waited on that CLI's pipe until the ten-minute idle close.
    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn a_warm_session_does_not_keep_the_app_alive() {
        let dir = scratch("warm-drop");
        let claude = fake_bin("fake-claude");
        let app = live_app(&dir, vec![("claude", claude.clone())]);
        let thread = thread_of(&app.live, "claude");
        let t = chat_turn(&app.live, thread, "claude", &claude, "a plain ask", vec![]).await;
        assert_eq!(t.outcome, fo::Outcome::Finished, "{}", t.text);
        assert_eq!(app.live.sessions.len(), 1, "the turn's session is kept");
        let live = Arc::downgrade(&app.live);
        drop(app);
        // A finished turn's own tasks may still hold the app for a moment.
        let freed = tokio::time::timeout(std::time::Duration::from_secs(30), async {
            while live.strong_count() > 0 {
                tokio::time::sleep(std::time::Duration::from_millis(10)).await;
            }
        })
        .await
        .is_ok();
        if let Some(live) = live.upgrade() {
            // So a failing run ends now rather than at the idle close.
            let kept = live.sessions.drain();
            live.close_warm(kept).await;
        }
        assert!(freed, "a kept session still holds the app");
        let _ = std::fs::remove_dir_all(dir);
    }

    /// Ticket 32: what Nova's usage database holds for the runs so far, oldest first.
    fn recorded(live: &Live) -> Vec<seq_usage::UsageEvent> {
        live.usage_db()
            .unwrap()
            .lock()
            .unwrap()
            .events(0, None)
            .unwrap()
    }

    /// Ticket 32 (cost proposal 3): every run Nova starts leaves its usage under the class it ran as. One run of the fake
    /// Claude each: a chat turn, a turn in a research-topic chat, and a side thread the lead started. The rows come back
    /// in the order the runs ran, each with its own class, and none is left `unknown`. Nothing is written before a run.
    #[cfg(any(windows, target_os = "linux"))]
    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn chat_turns_research_chats_and_side_threads_record_their_run_class() {
        use seq_usage::RunClass;
        let dir = scratch("run-class");
        let project = dir.join("project");
        std::fs::create_dir_all(&project).unwrap();
        let claude = fake_bin("fake-claude");
        let app = live_app(&dir, vec![("claude", claude.clone())]);
        let live = &app.live;
        assert!(recorded(live).is_empty(), "no run, no row");

        let chat = thread_of(live, "claude");
        let t = chat_turn(live, chat, "claude", &claude, "a plain ask", vec![]).await;
        assert_eq!(t.outcome, fo::Outcome::Finished, "{}", t.text);
        let rows = recorded(live);
        assert_eq!(rows.len(), 1, "{rows:?}");
        assert_eq!(rows[0].task_class, RunClass::ChatTurn);
        assert_eq!(rows[0].source, seq_usage::Source::Run);

        // The same turn in a chat the person's work made a research chat.
        let research = thread_of(live, "claude");
        assert!(live
            .store
            .lock()
            .unwrap()
            .set_thread_topic(research, "research")
            .unwrap());
        let t = chat_turn(
            live,
            research,
            "claude",
            &claude,
            "find the sources",
            vec![],
        )
        .await;
        assert_eq!(t.outcome, fo::Outcome::Finished, "{}", t.text);
        let rows = recorded(live);
        assert_eq!(rows.len(), 2, "{rows:?}");
        assert_eq!(rows[1].task_class, RunClass::Research);

        // A side thread of the lead.
        let lead = live
            .store
            .lock()
            .unwrap()
            .create_thread_as(
                "lead",
                "claude",
                None,
                "chat",
                Some(&project.to_string_lossy()),
            )
            .unwrap();
        let (_, task_id) = live
            .spawn_side(SideSpawn {
                parent: lead,
                agent: "claude".into(),
                run: Default::default(),
                prompt: "read the diff".into(),
                title: None,
                depth: 1,
                judge: Judge::Mode(Mode::Auto),
                teammate: None,
                capped: false,
            })
            .unwrap();
        let mut rx = live.tasks.lock().unwrap().get(&task_id).cloned().unwrap();
        tokio::time::timeout(
            std::time::Duration::from_secs(60),
            rx.wait_for(|r| r.status != TaskStatus::Running),
        )
        .await
        .expect("the child finished")
        .unwrap();
        let mut rows = recorded(live);
        for _ in 0..100 {
            if rows.len() >= 3 {
                break;
            }
            tokio::time::sleep(std::time::Duration::from_millis(50)).await;
            rows = recorded(live);
        }
        assert_eq!(rows.len(), 3, "{rows:?}");
        assert_eq!(rows[2].task_class, RunClass::Child);
        assert!(
            rows.iter().all(|r| r.task_class != RunClass::Unknown),
            "{rows:?}"
        );
        // The matrix over those rows: one run in each of three classes, the rest empty.
        let m = seq_usage::by_class(&rows);
        let runs = |c: RunClass| m.iter().find(|r| r.class == c).unwrap().runs;
        assert_eq!(
            [
                runs(RunClass::ChatTurn),
                runs(RunClass::Research),
                runs(RunClass::Child),
                runs(RunClass::Bot)
            ],
            [1, 1, 1, 0]
        );
        let _ = std::fs::remove_dir_all(dir);
    }

    /// Ticket 32: the pump writes the class it was given on every usage event of a run, whatever the class; derived from
    /// the set, so a class added later is covered. A run with no usage event writes nothing (negative control).
    #[tokio::test]
    async fn the_pump_stamps_every_usage_row_with_the_runs_class() {
        for class in seq_usage::RunClass::ALL {
            let db = Arc::new(Mutex::new(
                seq_usage::Usage::memory(jiff::tz::TimeZone::UTC).unwrap(),
            ));
            let store = Arc::new(Mutex::new(Store::memory_db().unwrap()));
            let thread_id = store
                .lock()
                .unwrap()
                .create_thread("t", "claude", None)
                .unwrap();
            let run = |with_usage: bool| {
                let (tx, rx) = mpsc::channel(8);
                tx.try_send(AgentEvent::Session {
                    session_id: "s1".into(),
                    model: "claude-sonnet-4-5".into(),
                })
                .unwrap();
                if with_usage {
                    tx.try_send(AgentEvent::Usage {
                        input_tokens: 10,
                        output_tokens: 5,
                        cache_read_tokens: 100,
                        cache_creation_tokens: 0,
                        reasoning_tokens: 0,
                        context_tokens: 0,
                        context_window: 0,
                        cost_micro_usd: None,
                    })
                    .unwrap();
                }
                rx
            };
            pump_events_hiding_for_run(
                "run-silent".into(),
                class,
                store.clone(),
                Some(db.clone()),
                thread_id,
                "claude".into(),
                "acc".into(),
                |_| "acc".into(),
                run(false),
                |_| true,
                crate::peers::sanitize::Hide::default(),
                None,
                None,
            )
            .await
            .unwrap();
            assert!(
                db.lock().unwrap().events(0, None).unwrap().is_empty(),
                "{class:?}: no usage event, no row"
            );
            pump_events_hiding_for_run(
                "run-1".into(),
                class,
                store,
                Some(db.clone()),
                thread_id,
                "claude".into(),
                "acc".into(),
                |_| "acc".into(),
                run(true),
                |_| true,
                crate::peers::sanitize::Hide::default(),
                None,
                None,
            )
            .await
            .unwrap();
            let rows = db.lock().unwrap().events(0, None).unwrap();
            assert_eq!(rows.len(), 1, "{class:?}");
            assert_eq!(rows[0].task_class, class);
            assert_eq!(rows[0].source, seq_usage::Source::Run);
        }
    }

    /// A side thread's own usage report (a fake child's stream-json `result`, with and without
    /// `total_cost_usd`) lands on its thread; a chat turn keeps none, and a report without a cost never gets one.
    #[tokio::test]
    async fn a_fake_childs_usage_report_lands_on_its_thread() {
        let result = |cost: &str| {
            format!(
                r#"{{"type":"result","subtype":"success","is_error":false,"result":"ok",{cost}"usage":{{"input_tokens":10,"output_tokens":5,"cache_read_input_tokens":100,"cache_creation_input_tokens":20}}}}"#
            )
        };
        let store = Arc::new(Mutex::new(Store::memory_db().unwrap()));
        let mut ran = Vec::new();
        for (class, line) in [
            (
                seq_usage::RunClass::Child,
                result(r#""total_cost_usd":0.0421,"#),
            ),
            (seq_usage::RunClass::Child, result("")),
            (
                seq_usage::RunClass::ChatTurn,
                result(r#""total_cost_usd":0.5,"#),
            ),
        ] {
            let thread_id = store
                .lock()
                .unwrap()
                .create_thread("t", "claude", None)
                .unwrap();
            let (tx, rx) = mpsc::channel(8);
            for ev in AgentEvent::parse_lines(&line) {
                tx.try_send(ev).unwrap();
            }
            drop(tx);
            pump_events_hiding_for_run(
                "run".into(),
                class,
                store.clone(),
                None,
                thread_id,
                "claude".into(),
                "acc".into(),
                |_| "acc".into(),
                rx,
                |_| true,
                crate::peers::sanitize::Hide::default(),
                None,
                None,
            )
            .await
            .unwrap();
            ran.push(store.lock().unwrap().thread_spend(thread_id).unwrap());
        }
        assert_eq!(
            ran[0],
            Some(sequence_core::store::ThreadSpend {
                input_tokens: 130,
                output_tokens: 5,
                cost_micro_usd: Some(42_100)
            })
        );
        assert_eq!(
            ran[1],
            Some(sequence_core::store::ThreadSpend {
                input_tokens: 130,
                output_tokens: 5,
                cost_micro_usd: None
            }),
            "no reported cost stays unknown"
        );
        assert_eq!(ran[2], None, "a chat turn is not a side thread");
    }

    /// A bot's chat on Codex (a declining run) asked "which chats are open", and for a screenshot: Codex's question to run a
    /// `seq` tool is the hub's `mcp__seq__chats`, a read that is allowed in a run that refuses everything else, and the
    /// computer tool's question is the hub's `mcp__seq__computer`, denied in a run nobody watches. Before: both came back as a failed step
    /// "Declined mcpServer/elicitation/request" and the agent said the workspace tool was rejected.
    #[cfg(any(windows, target_os = "linux"))]
    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn a_bot_chat_on_codex_may_read_the_workspace_and_ask_for_a_screenshot() {
        let dir = scratch("bot-codex-tools");
        let codex = fake_with_env(&dir, "fake-codex", &[]);
        let app = live_app(&dir, vec![("codex", codex.clone())]);
        let live = &app.live;
        let thread = thread_of(live, "codex");
        let bot = |run: &str| live.hub.set_run_declining(run, Mode::Auto);
        let turn = chat_turn_with(
            live,
            thread,
            "codex",
            &codex,
            "can you see my memory and see which chats or threads are open, and take a screenshot",
            vec![],
            false,
            Some(&bot),
        )
        .await;
        assert_eq!(turn.outcome, fo::Outcome::Finished, "{}", turn.text);
        assert!(turn.text.contains("chats=accept"), "{}", turn.text);
        // Inverted (security review of ticket 134): the hub denies computer use in a bot's run; it is no longer accepted
        // below the hub by the Codex driver.
        assert!(turn.text.contains("computer=decline"), "{}", turn.text);
        assert!(!turn.text.contains("computer=accept"), "{}", turn.text);
        assert!(
            live.hub.take_declined(thread).is_empty(),
            "no refusal for a card"
        );
        let said: String = live
            .store
            .lock()
            .unwrap()
            .messages(thread, 0, 100)
            .unwrap()
            .into_iter()
            .map(|m| m.body)
            .collect();
        assert!(!said.contains("Declined"), "no failed step: {said}");
        let _ = std::fs::remove_dir_all(dir);
    }

    /// D1 acceptance: two turns on fake-codex are 1 spawn, 1 `thread/start` and 2 `turn/start`, and the second turn's input
    /// is its own request with no `<history>` and no second tools note. The session's harness identity (the run id its
    /// `seqd mcp` was started with) serves each turn while it runs and is refused between turns. Control: with no warm
    /// session kept (cap 0) the same chat spawns twice and the second turn replays its history.
    #[cfg(any(windows, target_os = "linux"))]
    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn two_codex_turns_share_one_process_and_the_second_sends_only_its_request() {
        let dir = scratch("warm-codex");
        native_resume(&dir, Some(true));
        let logs = FakeLogs::new(&dir);
        let start = dir.join("codex-start.json");
        let mut env = logs.env();
        env.push(("FAKE_CODEX_START", start.to_string_lossy().into_owned()));
        let codex = fake_with_env(&dir, "fake-codex", &env);
        let app = live_app(&dir, vec![("codex", codex.clone())]);
        let live = &app.live;
        let thread = thread_of(live, "codex");
        let first = chat_turn(live, thread, "codex", &codex, "first ask", vec![]).await;
        assert_eq!(first.outcome, fo::Outcome::Finished, "{}", first.text);
        assert!(!first.warm && !first.resumed);
        assert_eq!(
            live.sessions.len(),
            1,
            "the finished turn's session stays warm"
        );
        // The session's `seqd mcp` was started with an identity of its own; between turns it is refused.
        let started: Value =
            crate::json_from_str(&std::fs::read_to_string(&start).unwrap()).unwrap();
        let seq = &started["config"]["mcp_servers.seq"];
        let args: Vec<&str> = seq["args"]
            .as_array()
            .unwrap()
            .iter()
            .map(|a| a.as_str().unwrap())
            .collect();
        let identity = args[args.iter().position(|a| *a == "--run").unwrap() + 1].to_string();
        let token = seq["env"]["SEQ_RUN_TOKEN"].as_str().unwrap().to_string();
        assert_ne!(identity, first.run_id);
        let harness = AppHarness(live.clone());
        assert!(harness.begin_run_call(&identity, &token).is_err());
        // The second turn's vendor session id reaches its records though the CLI announced it once, in turn 1.
        live.store.lock().unwrap().clear_resume(thread).unwrap();

        let during = |run: &str| {
            assert!(harness.begin_run_call(&identity, &token).is_ok());
            assert!(harness.begin_run_call(&identity, "wrong").is_err());
            assert_eq!(live.current_run(&identity), run);
            let caller = harness.at(&Caller {
                run_id: identity.clone(),
                depth: 0,
            });
            assert_eq!(caller.run_id, run);
            assert_eq!(harness.lead_of(&caller).unwrap(), thread);
        };
        let second = chat_turn_with(
            live,
            thread,
            "codex",
            &codex,
            "second ask",
            vec![],
            false,
            Some(&during),
        )
        .await;
        assert_eq!(second.outcome, fo::Outcome::Finished, "{}", second.text);
        assert!(second.warm, "the second turn took the warm session");
        assert_eq!(logs.spawns().len(), 1, "one process for both turns");
        assert_eq!(logs.requests("thread/start"), 1);
        assert_eq!(logs.requests("turn/start"), 2);
        assert_eq!(logs.requests("thread/resume"), 0);
        let prompts = logs.prompts();
        assert_eq!(prompts.len(), 2);
        assert_eq!(
            prompts[1], second.prompt,
            "turn 2 is exactly its own prompt"
        );
        assert!(!prompts[1].contains("<history>"), "{}", prompts[1]);
        assert!(prompts[1].contains("second ask") && !prompts[1].contains("first ask"));
        // The environment notice is told once per session, in `thread/start`'s developer channel; no prompt repeats it.
        assert!(
            started["developerInstructions"]
                .as_str()
                .is_some_and(|n| n.contains(sequence_core::context::HARNESS_TOOLS_NOTE)),
            "{started}"
        );
        assert!(
            prompts
                .iter()
                .all(|p| !p.contains(sequence_core::context::HARNESS_TOOLS_NOTE)),
            "the notice is sent once per session, not in a prompt"
        );
        assert!(second.text.contains("got:") && second.text.contains("second ask"));
        assert!(harness.begin_run_call(&identity, &token).is_err());
        let resumable = live
            .store
            .lock()
            .unwrap()
            .kv(&format!("resume.{thread}"))
            .unwrap()
            .unwrap_or_default();
        assert!(resumable.ends_with("\tthr_1"), "{resumable:?}");

        // Control, as before D1: no warm session kept (cap 0) and no native resume, so each turn spawns and the second
        // replays the history.
        live.sessions.set_limits(crate::sessions::IDLE, 0);
        native_resume(&dir, Some(false));
        let cold = thread_of(live, "codex");
        let spawned = logs.spawns().len();
        chat_turn(live, cold, "codex", &codex, "first ask", vec![]).await;
        let again = chat_turn(live, cold, "codex", &codex, "second ask", vec![]).await;
        assert!(!again.warm);
        assert_eq!(logs.spawns().len(), spawned + 2);
        assert!(again.prompt.contains("<history>"), "{}", again.prompt);
        assert_eq!(logs.prompts().last(), Some(&again.prompt));
        live.close_sessions();
        let _ = std::fs::remove_dir_all(dir);
    }

    /// The same for fake-claude: one process, and the second turn's stdin line is only the new message (its role lines and
    /// the request; Claude reads the tools note in the MCP instructions, never in a prompt). The app closing closes it.
    #[cfg(any(windows, target_os = "linux"))]
    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn two_claude_turns_share_one_process_and_stdin_carries_only_the_new_message() {
        let dir = scratch("warm-claude");
        let logs = FakeLogs::new(&dir);
        let claude = fake_with_env(&dir, "fake-claude", &logs.env());
        let app = live_app(&dir, vec![("claude", claude.clone())]);
        let live = &app.live;
        let thread = thread_of(live, "claude");
        let first = chat_turn(live, thread, "claude", &claude, "first ask", vec![]).await;
        assert_eq!(first.outcome, fo::Outcome::Finished, "{}", first.text);
        let second = chat_turn(live, thread, "claude", &claude, "second ask", vec![]).await;
        assert_eq!(second.outcome, fo::Outcome::Finished, "{}", second.text);
        assert!(second.warm);
        assert_eq!(logs.spawns().len(), 1, "one process for both turns");
        let prompts = logs.prompts();
        assert_eq!(prompts.len(), 2);
        let lead = sequence_core::context::brief_in(sequence_core::context::Setting::Chat, None);
        assert_eq!(
            prompts[1],
            format!("<sequence>\n{lead}\n</sequence>\nsecond ask"),
            "only the new message"
        );
        assert!(second.text.contains("got: ") && second.text.contains("second ask"));
        let pid = logs.pids()[0];
        assert!(alive(pid), "positive control: the warm process runs");
        live.close_sessions();
        assert_eq!(live.sessions.len(), 0);
        assert!(ends(pid).await, "the app closing closes the warm process");
        let _ = std::fs::remove_dir_all(dir);
    }

    /// Settings, Providers, "Launch arguments" on a chat turn: saved for Codex, they reach `codex app-server` after
    /// Sequence's own arguments; a line that would switch Codex's approvals off is refused and saves nothing.
    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn a_chat_turn_starts_codex_with_its_launch_arguments() {
        let dir = scratch("codex-launch-args");
        let logs = FakeLogs::new(&dir);
        let codex = fake_with_env(&dir, "fake-codex", &logs.env());
        let app = live_app(&dir, vec![("codex", codex.clone())]);
        let live = &app.live;
        live.store
            .lock()
            .unwrap()
            .set_kv(&crate::commands::launch_args_key("codex"), "--profile work")
            .unwrap();
        let thread = thread_of(live, "codex");
        let t = chat_turn(live, thread, "codex", &codex, "hello", vec![]).await;
        assert_eq!(t.outcome, fo::Outcome::Finished, "{}", t.text);
        let argv: Vec<String> = logs.spawns()[0]["argv"]
            .as_array()
            .unwrap()
            .iter()
            .map(|a| a.as_str().unwrap().to_string())
            .collect();
        assert_eq!(
            argv.first().map(String::as_str),
            Some("app-server"),
            "{argv:?}"
        );
        assert_eq!(
            argv[argv.len() - 2..],
            ["--profile", "work"],
            "after Sequence's own: {argv:?}"
        );
        // A saved line that is no longer valid is not passed on.
        live.store
            .lock()
            .unwrap()
            .set_kv(&crate::commands::launch_args_key("codex"), "--yolo")
            .unwrap();
        assert!(crate::commands::launch_args_of(&live.store.lock().unwrap(), "codex").is_empty());
        live.close_sessions();
        let _ = std::fs::remove_dir_all(dir);
    }

    /// Settings, Providers, "Environment variables" on a chat turn: Codex's process gets the plain and the secret
    /// variable; the secret is in no stored record (the device's store, the thread's messages).
    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn a_chat_turn_starts_codex_with_its_environment_variables() {
        let dir = scratch("codex-provider-env");
        let logs = FakeLogs::new(&dir);
        let mut env = logs.env();
        env.push(("FAKE_ENV_NAMES", "OPENAI_BASE_URL,OPENAI_API_KEY".into()));
        let codex = fake_with_env(&dir, "fake-codex", &env);
        let app = live_app(&dir, vec![("codex", codex.clone())]);
        let live = &app.live;
        let vault = Arc::new(sequence_core::connectors::MemSecrets::default());
        live.set_provider_vault(vault.clone());
        {
            let s = live.store.lock().unwrap();
            crate::provider_env::set(
                &s,
                vault.as_ref(),
                "codex",
                "OPENAI_BASE_URL",
                Some("https://p.example/v1"),
                false,
            )
            .unwrap();
            crate::provider_env::set(
                &s,
                vault.as_ref(),
                "codex",
                "OPENAI_API_KEY",
                Some("planted-codex-secret"),
                false,
            )
            .unwrap();
        }
        let thread = thread_of(live, "codex");
        let t = chat_turn(live, thread, "codex", &codex, "hello", vec![]).await;
        assert_eq!(t.outcome, fo::Outcome::Finished, "{}", t.text);
        let seen = &logs.spawns()[0]["env"];
        assert_eq!(seen["OPENAI_BASE_URL"], "https://p.example/v1");
        assert_eq!(seen["OPENAI_API_KEY"], "planted-codex-secret");
        let s = live.store.lock().unwrap();
        let kv = s.kv("provider_env.codex").unwrap().unwrap_or_default();
        assert!(!kv.contains("planted-codex-secret"), "{kv}");
        let said = serde_json::to_string(&s.messages(thread, 0, 1000).unwrap()).unwrap();
        assert!(!said.contains("planted-codex-secret"));
        drop(s);
        live.close_sessions();
        let _ = std::fs::remove_dir_all(dir);
    }

    /// `thread_fork` (PARITY-GATE "Branch / fork"): the thread's warm session forks at the vendor; the branch it
    /// continues on becomes a new stored thread, kept warm and resumable by its own session id, while the original
    /// keeps its old session id and still resumes it.
    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn a_warm_session_forks_into_a_new_stored_thread() {
        let dir = scratch("fork-warm");
        native_resume(&dir, Some(true));
        let logs = FakeLogs::new(&dir);
        let codex = fake_with_env(&dir, "fake-codex", &logs.env());
        let app = live_app(&dir, vec![("codex", codex.clone())]);
        let live = &app.live;
        let thread = thread_of(live, "codex");
        let first = chat_turn(live, thread, "codex", &codex, "first ask", vec![]).await;
        assert_eq!(first.outcome, fo::Outcome::Finished, "{}", first.text);
        assert_eq!(live.sessions.len(), 1, "the turn's session is warm");

        let forked = live.fork_thread(thread).await.unwrap();
        assert_ne!(forked, thread);
        assert_eq!(logs.requests("thread/fork"), 1);
        assert_eq!(
            live.sessions.len(),
            1,
            "the session stayed warm, on the new thread"
        );
        let t = live.store.lock().unwrap().thread(forked).unwrap().unwrap();
        assert_eq!(t.agent, "codex");
        // The new thread resumes the fork's own vendor session id; the original keeps its old one.
        let sid = live
            .store
            .lock()
            .unwrap()
            .kv(&format!("resume.{forked}"))
            .unwrap()
            .unwrap();
        assert!(sid.ends_with("\tthr_2"), "{sid}");
        let old = live
            .store
            .lock()
            .unwrap()
            .kv(&format!("resume.{thread}"))
            .unwrap()
            .unwrap();
        assert!(old.ends_with("\tthr_1"), "{old}");
        // A turn on the new thread is warm on the fork: no new process, no packed history.
        let next = chat_turn(live, forked, "codex", &codex, "after the fork", vec![]).await;
        assert_eq!(next.outcome, fo::Outcome::Finished, "{}", next.text);
        assert!(next.warm, "the fork is the new thread's warm session");
        assert_eq!(logs.spawns().len(), 1);
        live.close_sessions();
        let _ = std::fs::remove_dir_all(dir);
    }

    /// `thread_fork` with no warm session kept: the thread's stored vendor session is reopened (native resume),
    /// forked there, and the original's resume record survives the reopen (it was consumed by it) for its own
    /// next turn.
    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn a_cold_thread_forks_through_its_stored_vendor_session() {
        let dir = scratch("fork-cold");
        native_resume(&dir, Some(true));
        let logs = FakeLogs::new(&dir);
        let codex = fake_with_env(&dir, "fake-codex", &logs.env());
        let app = live_app(&dir, vec![("codex", codex.clone())]);
        let live = &app.live;
        let thread = thread_of(live, "codex");
        let first = chat_turn(live, thread, "codex", &codex, "first ask", vec![]).await;
        assert_eq!(first.outcome, fo::Outcome::Finished, "{}", first.text);
        live.close_sessions();
        let spawns = logs.spawns().len();

        let forked = live.fork_thread(thread).await.unwrap();
        assert_eq!(logs.spawns().len(), spawns + 1, "one reopen to fork in");
        assert_eq!(
            logs.requests("thread/resume"),
            1,
            "the stored session resumed"
        );
        assert_eq!(logs.requests("thread/fork"), 1);
        let sid = live
            .store
            .lock()
            .unwrap()
            .kv(&format!("resume.{forked}"))
            .unwrap()
            .unwrap();
        assert!(sid.ends_with("\tthr_2"), "{sid}");
        let old = live
            .store
            .lock()
            .unwrap()
            .kv(&format!("resume.{thread}"))
            .unwrap()
            .unwrap();
        assert!(old.ends_with("\tthr_1"), "{old}");
        assert_eq!(live.sessions.len(), 1, "the fork is kept warm");
        live.close_sessions();
        let _ = std::fs::remove_dir_all(dir);
    }

    /// `thread_fork` of a thread that never ran: a plain error, nothing written, no CLI started.
    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn a_thread_with_no_session_cannot_fork() {
        let dir = scratch("fork-none");
        let logs = FakeLogs::new(&dir);
        let codex = fake_with_env(&dir, "fake-codex", &logs.env());
        let app = live_app(&dir, vec![("codex", codex)]);
        let live = &app.live;
        let thread = thread_of(live, "codex");
        let err = live.fork_thread(thread).await.unwrap_err();
        assert!(err.contains("no session"), "{err}");
        assert_eq!(
            live.store.lock().unwrap().threads().unwrap().len(),
            1,
            "no second thread was written"
        );
        assert!(logs.spawns().is_empty(), "no CLI was started");
        let _ = std::fs::remove_dir_all(dir);
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn a_failed_team_check_goes_back_to_the_agent_at_most_twice_and_a_clean_settle_resets() {
        let dir = scratch("check-fix");
        let app = live_app(&dir, vec![]);
        let live = &app.live;
        let project = dir.to_string_lossy().into_owned();
        let thread = thread_of(live, "claude");
        let gate = |command: &str| sequence_core::control::Gate {
            id: "rules".into(),
            name: "Team rules".into(),
            event: "push".into(),
            branch: "*".into(),
            command: command.into(),
            timeout_secs: 20,
            blocking: true,
            enabled: true,
            run_on_settle: true,
        };
        live.store
            .lock()
            .unwrap()
            .gate_put(
                &project,
                &gate("echo src changed with no test change; exit 3"),
            )
            .unwrap();
        let queued = || -> Vec<String> {
            live.store
                .lock()
                .unwrap()
                .queue_list(thread)
                .unwrap()
                .into_iter()
                .map(|q| q.text)
                .collect()
        };
        let at = Some(project.clone());
        // Three failing settles: two fix turns (the app has no idle session here, so they queue), then only the report.
        for _ in 0..3 {
            live.settle_turn(thread, "run", at.clone(), &fo::Outcome::Finished, "")
                .await;
        }
        let q = queued();
        assert_eq!(q.len(), 2, "{q:?}");
        assert!(
            q[0].contains("- Team rules (exit 3):\nsrc changed with no test change"),
            "{}",
            q[0]
        );
        // Negative control: a stopped run sends nothing even below the cap.
        let other = thread_of(live, "claude");
        live.settle_turn(
            other,
            "run2",
            Some(dir.to_string_lossy().into_owned()),
            &fo::Outcome::Stopped,
            "",
        )
        .await;
        assert!(live
            .store
            .lock()
            .unwrap()
            .queue_list(other)
            .unwrap()
            .is_empty());
        // Green settles reset the count; the next red one fixes again.
        live.store
            .lock()
            .unwrap()
            .gate_put(&dir.to_string_lossy(), &gate("exit 0"))
            .unwrap();
        live.settle_turn(thread, "run", at.clone(), &fo::Outcome::Finished, "")
            .await;
        assert_eq!(
            live.store
                .lock()
                .unwrap()
                .kv(&crate::check_fix::key(thread))
                .unwrap()
                .as_deref(),
            Some("0")
        );
        live.store
            .lock()
            .unwrap()
            .gate_put(&dir.to_string_lossy(), &gate("exit 1"))
            .unwrap();
        live.settle_turn(thread, "run", at.clone(), &fo::Outcome::Finished, "")
            .await;
        assert_eq!(queued().len(), 3);
        let _ = std::fs::remove_dir_all(dir);
    }

    /// docs/repo-to-app-plan.md, slice 2's open item: a chat gets the app rule as a brief does. A message that asks for a new
    /// app ends its turn's prompt with the rule, as the CLI receives it (here a warm session's new message), and the reply's
    /// `App:` line comes back on the turn's `thread://settlement` as `app_url`. Any other message's prompt is the turn
    /// prompt it always was, byte for byte, and its settlement has no `app_url`. A failover's handoff of an app turn (the
    /// next agent's first prompt) ends with the rule too, and that of any other turn is unchanged.
    #[cfg(any(windows, target_os = "linux"))]
    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn a_chat_that_asks_for_an_app_gets_the_app_rule_and_its_app_line_reaches_the_settlement()
    {
        use seq_providers::brief::APP_RULE;
        use sequence_core::context::{brief_in, pack, with_noted_preamble, Setting};
        let dir = scratch("app-chat");
        let logs = FakeLogs::new(&dir);
        let claude = fake_with_env(&dir, "fake-claude", &logs.env());
        let app = live_app(&dir, vec![("claude", claude.clone())]);
        let live = &app.live;
        let settled: Arc<Mutex<Vec<Value>>> = Arc::default();
        let seen = settled.clone();
        app.heard.listen_any("thread://settlement", move |v| {
            seen.lock().unwrap().push(v);
        });
        let lead = brief_in(Setting::Chat, None);
        let thread = thread_of(live, "claude");
        // About an app that exists: the turn prompt it always was (a fresh session, no history yet).
        let fix = "Fix a bug in the app: the total is off by one.";
        let first = chat_turn(live, thread, "claude", &claude, fix, vec![]).await;
        assert_eq!(first.outcome, fo::Outcome::Finished, "{}", first.text);
        assert_eq!(
            logs.prompts(),
            [turn_prompt(
                "claude",
                false,
                Some(&lead),
                &pack(&[], &[], fix, 24_000).prompt
            )]
        );
        // Asks for a new app: the warm session's new message, then the rule as its last paragraph. The fake CLI echoes its
        // input, so its reply carries the App line written here.
        let ask =
            "Turn this repository into an app I can use on my phone. Do not ask me anything.\n\
                   App: http://localhost:4391/";
        let second = chat_turn(live, thread, "claude", &claude, ask, vec![]).await;
        assert_eq!(second.outcome, fo::Outcome::Finished, "{}", second.text);
        assert!(second.warm);
        assert_eq!(
            logs.prompts()[1],
            format!("<sequence>\n{lead}\n</sequence>\n{ask}\n\n{APP_RULE}")
        );
        // A later message about the app it made: unchanged again.
        let more = "Make the buttons in the app bigger.";
        let third = chat_turn(live, thread, "claude", &claude, more, vec![]).await;
        assert_eq!(third.outcome, fo::Outcome::Finished, "{}", third.text);
        assert_eq!(
            logs.prompts()[2],
            format!("<sequence>\n{lead}\n</sequence>\n{more}")
        );
        // The turns end as `start_turn` ends them: the page hears the settlement, with the reply's App line.
        for t in [&first, &second, &third] {
            live.settle_turn(thread, &t.run_id, None, &t.outcome, &t.text)
                .await;
        }
        for _ in 0..200 {
            if settled.lock().unwrap().len() >= 3 {
                break;
            }
            tokio::time::sleep(std::time::Duration::from_millis(50)).await;
        }
        let settled = settled.lock().unwrap().clone();
        assert_eq!(settled.len(), 3, "{settled:?}");
        assert!(
            settled.iter().all(|s| s["thread_id"] == thread),
            "{settled:?}"
        );
        assert_eq!(
            settled[1]["app_url"], "http://localhost:4391/",
            "{settled:?}"
        );
        for s in [&settled[0], &settled[2]] {
            assert!(s.get("app_url").is_none(), "no App line, no app_url: {s}");
        }
        // The store keeps the announced URL for the preview after a restart; the later turn without one leaves it.
        assert_eq!(
            thread_app_url(&live.store.lock().unwrap(), thread).as_deref(),
            Some("http://localhost:4391/")
        );
        assert_eq!(
            thread_app_url(&live.store.lock().unwrap(), thread + 1),
            None
        );
        // A failover hands the turn to the next agent with the same rule; any other turn's handoff is as it was.
        let handoff =
            |user: &str| (live.failover(thread, vec![], vec![], user.into()).handoff)("claude", "");
        let log = live
            .data
            .join("runlogs")
            .join(format!("{thread}.jsonl"))
            .to_string_lossy()
            .replace('\\', "/");
        let plain = |user: &str| {
            with_noted_preamble(
                None,
                &sequence_core::context::pack_handoff_at(
                    &[],
                    &[],
                    user,
                    &sequence_core::failover::agent_label("claude"),
                    "",
                    24_000,
                    Some(&log),
                )
                .prompt,
            )
        };
        assert_eq!(handoff(ask), format!("{}\n\n{APP_RULE}", plain(ask)));
        assert_eq!(handoff(fix), plain(fix));
        live.close_sessions();
        let _ = std::fs::remove_dir_all(dir);
    }

    /// After the idle timeout the warm process closes by itself, and the thread's next turn resumes natively in a new
    /// process: `thread/resume` for Codex, `--resume <id>` for Claude, with no packed history either way.
    #[cfg(any(windows, target_os = "linux"))]
    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn after_the_idle_timeout_the_process_closes_and_the_next_turn_resumes_natively() {
        let dir = scratch("warm-idle");
        native_resume(&dir, Some(true));
        // Claude resumes only a session whose transcript its account folder shows: an account with its own folder.
        let accounts = seq_accounts::Accounts::open(dir.join("data"), dir.join("home")).unwrap();
        accounts.add("claude", "Main", None, false).unwrap();
        drop(accounts);
        let (codex_dir, claude_dir) = (dir.join("codex"), dir.join("claude"));
        std::fs::create_dir_all(&codex_dir).unwrap();
        std::fs::create_dir_all(&claude_dir).unwrap();
        let codex_logs = FakeLogs::new(&codex_dir);
        let claude_logs = FakeLogs::new(&claude_dir);
        let codex = fake_with_env(&codex_dir, "fake-codex", &codex_logs.env());
        let claude = fake_with_env(&claude_dir, "fake-claude", &claude_logs.env());
        let app = live_app(
            &dir,
            vec![("codex", codex.clone()), ("claude", claude.clone())],
        );
        let live = &app.live;
        live.sessions
            .set_limits(std::time::Duration::from_millis(300), crate::sessions::CAP);
        for (agent, program, logs) in [
            ("codex", &codex, &codex_logs),
            ("claude", &claude, &claude_logs),
        ] {
            let thread = thread_of(live, agent);
            let first = chat_turn(live, thread, agent, program, "first ask", vec![]).await;
            assert_eq!(
                first.outcome,
                fo::Outcome::Finished,
                "{agent}: {}",
                first.text
            );
            until_cold(live).await;
            assert!(
                ends(logs.pids()[0]).await,
                "{agent}: the idle process was closed"
            );
            let second = chat_turn(live, thread, agent, program, "second ask", vec![]).await;
            assert_eq!(
                second.outcome,
                fo::Outcome::Finished,
                "{agent}: {}",
                second.text
            );
            assert!(!second.warm && second.resumed, "{agent}: resumed natively");
            assert_eq!(logs.spawns().len(), 2, "{agent}");
            assert!(
                !second.prompt.contains("<history>"),
                "{agent}: {}",
                second.prompt
            );
            assert_eq!(logs.prompts().last(), Some(&second.prompt), "{agent}");
            until_cold(live).await;
        }
        assert_eq!(codex_logs.requests("thread/start"), 1);
        assert_eq!(codex_logs.requests("thread/resume"), 1);
        let argv = |n: usize| -> Vec<String> {
            claude_logs.spawns()[n]["argv"]
                .as_array()
                .unwrap()
                .iter()
                .map(|a| a.as_str().unwrap().to_string())
                .collect()
        };
        assert!(!argv(0).contains(&"--resume".to_string()), "{:?}", argv(0));
        assert!(
            argv(1).windows(2).any(|w| w == ["--resume", "claude-s1"]),
            "{:?}",
            argv(1)
        );
        let _ = std::fs::remove_dir_all(dir);
    }

    /// Native resume is the default (decision D1): with no agent settings at all, a thread whose warm session closed
    /// continues in the vendor's own session (`thread/resume`) without packed history. An explicit `false` still turns it
    /// off, and the turn then replays the history.
    #[cfg(any(windows, target_os = "linux"))]
    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn with_no_settings_a_thread_past_its_warm_session_resumes_natively() {
        let dir = scratch("warm-default-resume");
        let logs = FakeLogs::new(&dir);
        let codex = fake_with_env(&dir, "fake-codex", &logs.env());
        let app = live_app(&dir, vec![("codex", codex.clone())]);
        let live = &app.live;
        assert!(!dir.join("data").join("agent-settings.json").exists());
        live.sessions.set_limits(crate::sessions::IDLE, 0);
        let thread = thread_of(live, "codex");
        chat_turn(live, thread, "codex", &codex, "first ask", vec![]).await;
        let second = chat_turn(live, thread, "codex", &codex, "second ask", vec![]).await;
        assert_eq!(second.outcome, fo::Outcome::Finished, "{}", second.text);
        assert!(
            second.resumed && !second.warm,
            "resumed natively by default"
        );
        assert_eq!(logs.requests("thread/resume"), 1);
        assert!(!second.prompt.contains("<history>"), "{}", second.prompt);
        // The escape hatch.
        native_resume(&dir, Some(false));
        let third = chat_turn(live, thread, "codex", &codex, "third ask", vec![]).await;
        assert!(!third.resumed && !third.warm);
        assert_eq!(logs.requests("thread/resume"), 1);
        assert!(third.prompt.contains("<history>"), "{}", third.prompt);
        let _ = std::fs::remove_dir_all(dir);
    }

    /// A vendor session recorded before the harness contract version is never resumed: its pre-contract fingerprint
    /// cannot match the current identity, the incompatible record is consumed, and the next turn starts fresh with
    /// packed history. Positive control: the record that fresh turn writes does resume.
    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn a_session_recorded_before_the_harness_contract_version_is_not_resumed() {
        let dir = scratch("stale-harness-resume");
        let logs = FakeLogs::new(&dir);
        let codex = fake_with_env(&dir, "fake-codex", &logs.env());
        let app = live_app(&dir, vec![("codex", codex.clone())]);
        let live = &app.live;
        live.sessions.set_limits(crate::sessions::IDLE, 0);
        let thread = thread_of(live, "codex");
        let first = chat_turn(live, thread, "codex", &codex, "first ask", vec![]).await;
        assert_eq!(first.outcome, fo::Outcome::Finished, "{}", first.text);
        let key = format!("resume.{thread}");
        let line = live.store.lock().unwrap().kv(&key).unwrap().unwrap();
        let mut parts: Vec<&str> = line.split('\t').collect();
        assert_eq!(parts.len(), 5, "{line}");
        let pre_contract = parts[3]
            .strip_suffix(&format!(":harness-v{}", seq_mcp::HARNESS_CONTRACT_VERSION))
            .unwrap_or(parts[3])
            .to_string();
        parts[3] = Box::leak(pre_contract.into_boxed_str());
        live.store
            .lock()
            .unwrap()
            .set_kv(&key, &parts.join("\t"))
            .unwrap();

        let second = chat_turn(live, thread, "codex", &codex, "second ask", vec![]).await;
        assert_eq!(second.outcome, fo::Outcome::Finished, "{}", second.text);
        assert!(
            !second.resumed && !second.warm,
            "the pre-contract session is not resumed"
        );
        assert_eq!(logs.spawns().len(), 2, "a fresh process started");
        assert_eq!(
            logs.requests("thread/resume"),
            0,
            "the vendor id was not replayed"
        );
        assert!(second.prompt.contains("<history>"), "{}", second.prompt);

        let third = chat_turn(live, thread, "codex", &codex, "third ask", vec![]).await;
        assert_eq!(third.outcome, fo::Outcome::Finished, "{}", third.text);
        assert!(third.resumed && !third.warm, "the current contract resumes");
        assert_eq!(logs.requests("thread/resume"), 1);
        let _ = std::fs::remove_dir_all(dir);
    }

    /// The WorkingSet of `pid` (the fake CLI) and of its parent (the launcher it runs under), from PowerShell's Get-Process.
    #[cfg(windows)]
    fn working_set(pid: u32) -> Option<(u64, u64)> {
        let script = format!(
            "$p = Get-Process -Id {pid}; $q = Get-Process -Id (Get-CimInstance Win32_Process -Filter \"ProcessId={pid}\").ParentProcessId; \"$($p.WorkingSet64) $($q.WorkingSet64)\""
        );
        let mut c = std::process::Command::new("powershell");
        sequence_core::process::hide_console(&mut c);
        let out = c
            .args(["-NoProfile", "-NonInteractive", "-Command", &script])
            .output()
            .ok()?;
        let text = String::from_utf8_lossy(&out.stdout);
        let mut n = text.split_whitespace().map(|x| x.parse::<u64>().ok());
        Some((n.next()??, n.next()??))
    }

    #[cfg(not(windows))]
    fn working_set(_pid: u32) -> Option<(u64, u64)> {
        None
    }

    /// D1 scorecard: the bytes Nova sends on turn 2 of a 2-turn chat, as each fake records them, in three arms: before D1
    /// (a fresh process and packed history), native resume alone (cap 0), and a warm session; and the processes each arm
    /// starts. With `SEQ_WARM_REPORT` naming a file (`node scripts/measure-warm-sessions.mjs`), it also measures the
    /// WorkingSet a warm fake session holds after its two turns and writes every row there as JSON.
    #[cfg(any(windows, target_os = "linux"))]
    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn warm_sessions_scorecard() {
        const FIRST: &str =
            "Read src/parser.rs and say why the tokenizer drops the last line of a file.";
        const SECOND: &str = "Fix it the way you described and add a regression test for it.";
        let report = std::env::var_os("SEQ_WARM_REPORT").map(PathBuf::from);
        let mut rows = vec![];
        for agent in ["codex", "claude"] {
            for (arm, cap, resume) in [
                ("before", 0, Some(false)),
                ("native resume", 0, None),
                ("warm", crate::sessions::CAP, None),
            ] {
                let dir = scratch(&format!("warm-score-{agent}-{}", arm.replace(' ', "-")));
                native_resume(&dir, resume);
                // Claude resumes only a session its account folder shows a transcript of.
                let accounts =
                    seq_accounts::Accounts::open(dir.join("data"), dir.join("home")).unwrap();
                accounts.add(agent, "Main", None, false).unwrap();
                drop(accounts);
                let logs = FakeLogs::new(&dir);
                let program = fake_with_env(&dir, &format!("fake-{agent}"), &logs.env());
                let app = live_app(&dir, vec![(agent, program.clone())]);
                let live = &app.live;
                live.sessions.set_limits(crate::sessions::IDLE, cap);
                let thread = thread_of(live, agent);
                let first = chat_turn(live, thread, agent, &program, FIRST, vec![]).await;
                let second = chat_turn(live, thread, agent, &program, SECOND, vec![]).await;
                assert_eq!(second.outcome, fo::Outcome::Finished, "{agent} {arm}");
                let sent = logs.prompts();
                assert_eq!(sent.len(), 2, "{agent} {arm}");
                assert_eq!(sent[1], second.prompt, "{agent} {arm}");
                let ram = match (&report, arm) {
                    (Some(_), "warm") => working_set(logs.pids()[0]),
                    _ => None,
                };
                rows.push(json!({
                    "agent": agent,
                    "arm": arm,
                    "turn1_bytes": sent[0].len(),
                    "turn2_bytes": sent[1].len(),
                    "turn2_tokens_est": sequence_core::context::estimate_tokens(&sent[1]),
                    "turn2_history": sent[1].contains("<history>"),
                    "turn2_warm": second.warm,
                    "turn2_resumed": second.resumed,
                    "spawns": logs.spawns().len(),
                    "warm_fake_working_set": ram.map(|r| r.0),
                    "warm_launcher_working_set": ram.map(|r| r.1),
                }));
                assert!(!first.warm);
                live.close_sessions();
                drop(app);
                let _ = std::fs::remove_dir_all(dir);
            }
        }
        let cell = |agent: &str, arm: &str, k: &str| {
            rows.iter()
                .find(|r| r["agent"] == agent && r["arm"] == arm)
                .unwrap()[k]
                .clone()
        };
        for agent in ["codex", "claude"] {
            let bytes = |arm| cell(agent, arm, "turn2_bytes").as_u64().unwrap();
            assert!(bytes("warm") < bytes("before"), "{agent}: {rows:?}");
            assert!(
                bytes("native resume") < bytes("before"),
                "{agent}: {rows:?}"
            );
            assert_eq!(cell(agent, "before", "turn2_history"), json!(true));
            assert_eq!(cell(agent, "native resume", "turn2_history"), json!(false));
            assert_eq!(cell(agent, "warm", "turn2_history"), json!(false));
            assert_eq!(cell(agent, "native resume", "turn2_resumed"), json!(true));
            assert_eq!(cell(agent, "warm", "turn2_warm"), json!(true));
            assert_eq!(cell(agent, "before", "spawns"), json!(2));
            assert_eq!(cell(agent, "native resume", "spawns"), json!(2));
            assert_eq!(cell(agent, "warm", "spawns"), json!(1));
        }
        if let Some(path) = report {
            std::fs::write(path, crate::json_to_string_pretty(&rows).unwrap()).unwrap();
        }
    }

    /// A changed model is another session: the warm one closes, the turn starts fresh with packed history, and a turn on
    /// the same new model takes the new warm session.
    #[cfg(any(windows, target_os = "linux"))]
    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn a_changed_model_closes_the_warm_session_and_starts_another() {
        let dir = scratch("warm-model");
        let logs = FakeLogs::new(&dir);
        let codex = fake_with_env(&dir, "fake-codex", &logs.env());
        let app = live_app(&dir, vec![("codex", codex.clone())]);
        let live = &app.live;
        let model = |m: &str| {
            sequence_core::providers::registry()
                .provider("codex")
                .unwrap()
                .args(m, None)
        };
        assert!(!model("gpt-6-luna").is_empty());
        let thread = thread_of(live, "codex");
        chat_turn(
            live,
            thread,
            "codex",
            &codex,
            "first ask",
            model("gpt-6-luna"),
        )
        .await;
        let second = chat_turn(
            live,
            thread,
            "codex",
            &codex,
            "second ask",
            model("gpt-6.1-sol"),
        )
        .await;
        assert_eq!(second.outcome, fo::Outcome::Finished, "{}", second.text);
        assert!(!second.warm, "another model never reuses the session");
        assert_eq!(logs.spawns().len(), 2);
        assert!(
            ends(logs.pids()[0]).await,
            "the old model's process was closed"
        );
        assert!(second.prompt.contains("<history>"), "{}", second.prompt);
        let third = chat_turn(
            live,
            thread,
            "codex",
            &codex,
            "third ask",
            model("gpt-6.1-sol"),
        )
        .await;
        assert!(third.warm);
        assert_eq!(logs.spawns().len(), 2);
        live.close_sessions();
        let _ = std::fs::remove_dir_all(dir);
    }

    /// A turn that failed leaves nothing warm: its process closes, and the next turn starts another.
    #[cfg(any(windows, target_os = "linux"))]
    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn a_failed_turns_session_is_not_reused() {
        let dir = scratch("warm-failed");
        let logs = FakeLogs::new(&dir);
        let mut env = logs.env();
        env.push(("FAKE_ERROR", "1".into()));
        let codex = fake_with_env(&dir, "fake-codex", &env);
        let app = live_app(&dir, vec![("codex", codex.clone())]);
        let live = &app.live;
        let thread = thread_of(live, "codex");
        let first = chat_turn(live, thread, "codex", &codex, "first ask", vec![]).await;
        assert!(
            matches!(first.outcome, fo::Outcome::Failed(_)),
            "{:?}",
            first.outcome
        );
        assert_eq!(live.sessions.len(), 0);
        assert!(
            ends(logs.pids()[0]).await,
            "the failed turn's process was closed"
        );
        let second = chat_turn(live, thread, "codex", &codex, "second ask", vec![]).await;
        assert!(!second.warm);
        assert_eq!(logs.spawns().len(), 2);
        let _ = std::fs::remove_dir_all(dir);
    }

    /// At most the cap of warm sessions stay open: the least recently used one closes, its thread's next turn starts
    /// another process, and a thread still warm reuses its own.
    #[cfg(any(windows, target_os = "linux"))]
    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn past_the_cap_the_least_recently_used_session_closes() {
        let dir = scratch("warm-cap");
        let logs = FakeLogs::new(&dir);
        let codex = fake_with_env(&dir, "fake-codex", &logs.env());
        let app = live_app(&dir, vec![("codex", codex.clone())]);
        let live = &app.live;
        live.sessions.set_limits(crate::sessions::IDLE, 2);
        let threads: Vec<i64> = (0..3).map(|_| thread_of(live, "codex")).collect();
        for t in &threads {
            chat_turn(live, *t, "codex", &codex, "first ask", vec![]).await;
        }
        assert_eq!(live.sessions.len(), 2);
        let pids = logs.pids();
        assert!(
            ends(pids[0]).await,
            "the least recently used session was closed"
        );
        assert!(alive(pids[1]) && alive(pids[2]));
        let newest = chat_turn(live, threads[2], "codex", &codex, "again", vec![]).await;
        assert!(newest.warm);
        let oldest = chat_turn(live, threads[0], "codex", &codex, "again", vec![]).await;
        assert!(!oldest.warm);
        assert_eq!(logs.spawns().len(), 4);
        live.close_sessions();
        let _ = std::fs::remove_dir_all(dir);
    }

    /// A warm CLI whose slot comes back a while after it closes, as a real one's does: the slot frees at the CLI's
    /// `Exit`, which its event task reads after `close` returns.
    struct LateExit {
        events: mpsc::Receiver<AgentEvent>,
        slot: Option<sequence_core::agent_slots::Slot>,
    }

    #[async_trait]
    impl Session for LateExit {
        fn id(&self) -> Option<String> {
            None
        }
        fn events(&mut self) -> &mut mpsc::Receiver<AgentEvent> {
            &mut self.events
        }
        async fn prompt(&mut self, _text: &str) -> seq_providers::Result<()> {
            Ok(())
        }
        async fn steer(&mut self, _text: &str) -> seq_providers::Result<()> {
            Ok(())
        }
        async fn interrupt(&mut self) -> seq_providers::Result<()> {
            Ok(())
        }
        async fn respond(
            &mut self,
            _id: &str,
            _d: seq_providers::Decision,
        ) -> seq_providers::Result<()> {
            Ok(())
        }
        async fn fork(&mut self) -> seq_providers::Result<String> {
            Ok(String::new())
        }
        async fn close(&mut self) {
            let slot = self.slot.take();
            tokio::spawn(async move {
                tokio::time::sleep(std::time::Duration::from_millis(300)).await; // wait: the CLI's exit, read late
                drop(slot);
            });
        }
    }

    /// A turn waiting for a slot closes one warm session and waits for its slot, however late the CLI's exit frees it.
    /// It never closes a second one meanwhile: on a 4-core runner the freed slot came a moment after `close` returned,
    /// and the turn closed the next warm session too.
    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn a_turn_waiting_for_a_slot_closes_one_warm_session_however_late_its_slot_frees() {
        let dir = scratch("warm-slot-late");
        let app = live_app(&dir, vec![]);
        let live = &app.live;
        let slots = sequence_core::agent_slots::global();
        // The smallest machine's cap: a turn at the top takes a slot only while the deeper levels keep their reserve.
        slots.set_cap(sequence_core::agent_slots::MIN_CAP);
        let mut thread = 0;
        while let Some(slot) = slots.try_acquire(0) {
            thread += 1;
            let warm = crate::sessions::Warm {
                key: crate::sessions::Key {
                    thread_id: thread,
                    agent: "codex".into(),
                    account_id: "acc".into(),
                    cwd: dir.display().to_string(),
                    config_id: String::new(),
                },
                session: Box::new(LateExit {
                    events: mpsc::channel(1).1,
                    slot: Some(slot),
                }),
                identity: format!("warm-{thread}"),
                session_event: None,
                last_used: std::time::Instant::now(),
            };
            assert!(live
                .sessions
                .put(warm, std::time::Instant::now())
                .is_empty());
        }
        assert!(
            thread >= 2,
            "control: every slot a turn may take is held by a warm session"
        );
        let slot = live
            .agent_slot(thread + 1, 0, None)
            .await
            .expect("the turn gets the closed session's slot");
        assert_eq!(
            live.sessions.len(),
            thread as usize - 1,
            "one warm session closed for the one turn"
        );
        drop(slot);
        live.close_sessions();
        let _ = std::fs::remove_dir_all(dir);
    }

    /// Stop closes the session: a turn stopped while it runs never leaves it warm, and Stop on an idle thread closes its
    /// warm session.
    #[cfg(any(windows, target_os = "linux"))]
    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn stop_closes_the_session() {
        let dir = scratch("warm-stop");
        let logs = FakeLogs::new(&dir);
        let codex = fake_with_env(&dir, "fake-codex", &logs.env());
        let app = live_app(&dir, vec![("codex", codex.clone())]);
        let live = &app.live;
        // fake-codex never completes a turn that says "hold".
        let held = thread_of(live, "codex");
        let stopped =
            chat_turn_with(live, held, "codex", &codex, "hold on", vec![], true, None).await;
        assert_eq!(stopped.outcome, fo::Outcome::Stopped);
        assert_eq!(live.sessions.len(), 0);
        assert!(
            ends(logs.pids()[0]).await,
            "the stopped turn's process was closed"
        );
        let idle = thread_of(live, "codex");
        chat_turn(live, idle, "codex", &codex, "first ask", vec![]).await;
        assert_eq!(live.sessions.len(), 1);
        let pid = logs.pids()[1];
        assert!(alive(pid), "positive control: the warm process runs");
        live.close_thread_session(idle).await;
        assert_eq!(live.sessions.len(), 0);
        assert!(
            ends(pid).await,
            "Stop on an idle thread closed its warm process"
        );
        let _ = std::fs::remove_dir_all(dir);
    }

    /// An idle warm process is no run a CLI update waits for, yet it holds the program's files open (on Windows a running
    /// program cannot be replaced): updating or resolving a CLI closes that agent's warm sessions first, and only them.
    #[cfg(any(windows, target_os = "linux"))]
    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn a_cli_update_closes_that_agents_warm_sessions_first() {
        let dir = scratch("warm-update");
        let (codex_dir, claude_dir) = (dir.join("codex"), dir.join("claude"));
        std::fs::create_dir_all(&codex_dir).unwrap();
        std::fs::create_dir_all(&claude_dir).unwrap();
        let (codex_logs, claude_logs) = (FakeLogs::new(&codex_dir), FakeLogs::new(&claude_dir));
        let codex = fake_with_env(&codex_dir, "fake-codex", &codex_logs.env());
        let claude = fake_with_env(&claude_dir, "fake-claude", &claude_logs.env());
        let app = live_app(
            &dir,
            vec![("codex", codex.clone()), ("claude", claude.clone())],
        );
        let live = &app.live;
        let (a, b) = (thread_of(live, "codex"), thread_of(live, "claude"));
        chat_turn(live, a, "codex", &codex, "first ask", vec![]).await;
        chat_turn(live, b, "claude", &claude, "first ask", vec![]).await;
        assert_eq!(live.sessions.len(), 2);
        let (codex_pid, claude_pid) = (codex_logs.pids()[0], claude_logs.pids()[0]);
        assert!(alive(codex_pid), "positive control: the warm process runs");
        live.close_agent_sessions("codex").await;
        assert!(
            ends(codex_pid).await,
            "the updated CLI's warm process was closed"
        );
        assert!(alive(claude_pid), "another agent's warm session stays");
        assert_eq!(live.sessions.len(), 1);
        live.close_sessions();
        let _ = std::fs::remove_dir_all(dir);
    }

    /// A warm session whose CLI ended or spoke while it waited is not given a turn: it is closed and the turn opens fresh.
    #[cfg(any(windows, target_os = "linux"))]
    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn a_warm_session_whose_process_ended_is_closed_not_reused() {
        struct Ended {
            events: mpsc::Receiver<AgentEvent>,
            closed: Arc<std::sync::atomic::AtomicBool>,
        }
        #[async_trait]
        impl Session for Ended {
            fn id(&self) -> Option<String> {
                None
            }
            fn events(&mut self) -> &mut mpsc::Receiver<AgentEvent> {
                &mut self.events
            }
            async fn prompt(&mut self, _text: &str) -> seq_providers::Result<()> {
                Err(seq_providers::Error::Closed)
            }
            async fn steer(&mut self, _text: &str) -> seq_providers::Result<()> {
                Ok(())
            }
            async fn interrupt(&mut self) -> seq_providers::Result<()> {
                Ok(())
            }
            async fn respond(
                &mut self,
                _id: &str,
                _d: sequence_core::approval::Decision,
            ) -> seq_providers::Result<()> {
                Ok(())
            }
            async fn fork(&mut self) -> seq_providers::Result<String> {
                Ok(String::new())
            }
            async fn close(&mut self) {
                self.closed.store(true, std::sync::atomic::Ordering::SeqCst);
            }
        }
        let dir = scratch("warm-ended");
        let app = live_app(&dir, vec![]);
        let live = &app.live;
        let key = crate::sessions::Key {
            thread_id: 7,
            agent: "codex".into(),
            account_id: "acc".into(),
            cwd: "C:/p".into(),
            config_id: "cfg".into(),
        };
        for last in [
            AgentEvent::Exit {
                code: None,
                duration_ms: 0,
                stderr_tail: String::new(),
                termination: Some(seq_providers::ExitTermination::Unexpected),
            },
            AgentEvent::Error {
                message: "late".into(),
            },
        ] {
            let (tx, events) = mpsc::channel(4);
            tx.send(last).await.unwrap();
            let closed = Arc::new(std::sync::atomic::AtomicBool::new(false));
            live.sessions.put(
                crate::sessions::Warm {
                    key: key.clone(),
                    session: Box::new(Ended {
                        events,
                        closed: closed.clone(),
                    }),
                    identity: "t7-codex-warm".into(),
                    session_event: None,
                    last_used: std::time::Instant::now(),
                },
                std::time::Instant::now(),
            );
            live.secret_for("t7-codex-warm");
            assert!(live.take_warm(&key, "t7-run", None).await.is_none());
            assert!(closed.load(std::sync::atomic::Ordering::SeqCst));
            assert_eq!(live.sessions.len(), 0);
            assert!(
                live.secrets.lock().unwrap().get("t7-codex-warm").is_none(),
                "its harness identity is released"
            );
        }
        // Control: a quiet one is taken, with the usage it reported after its turn carried into the next.
        let (tx, events) = mpsc::channel(4);
        let usage = AgentEvent::Usage {
            input_tokens: 1,
            output_tokens: 1,
            cache_read_tokens: 0,
            cache_creation_tokens: 0,
            reasoning_tokens: 0,
            context_tokens: 0,
            context_window: 0,
            cost_micro_usd: None,
        };
        tx.send(usage).await.unwrap();
        live.sessions.put(
            crate::sessions::Warm {
                key: key.clone(),
                session: Box::new(Ended {
                    events,
                    closed: Arc::default(),
                }),
                identity: "t7-codex-warm".into(),
                session_event: None,
                last_used: std::time::Instant::now(),
            },
            std::time::Instant::now(),
        );
        let opened = live.take_warm(&key, "t7-run", None).await.unwrap();
        assert!(opened.warm);
        assert_eq!(opened.keep.as_ref().unwrap().carry.len(), 1);
        assert_eq!(live.current_run("t7-codex-warm"), "t7-run");
        let _ = std::fs::remove_dir_all(dir);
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

    fn wt_args(action: &str, thread_id: i64, message: Option<&str>) -> WorktreeArgs {
        WorktreeArgs {
            action: action.into(),
            thread_id,
            message: message.map(String::from),
        }
    }

    type Seen = Arc<Mutex<Vec<(String, Value)>>>;

    /// What the UI hears about worktrees: `thread://spawned`, `thread://report` and `thread://worktree`.
    fn wt_events(app: &TestApp) -> Seen {
        let seen: Seen = Arc::default();
        for name in ["thread://spawned", "thread://report", "thread://worktree"] {
            let seen = seen.clone();
            app.heard.listen_any(name, move |v| {
                seen.lock().unwrap().push((name.to_string(), v));
            });
        }
        seen
    }

    /// The newest event `name` about thread `tid` (and, for `thread://worktree`, `action`), waiting up to 10 seconds.
    async fn wt_event(seen: &Seen, name: &str, tid: i64, action: Option<&str>) -> Value {
        for _ in 0..200 {
            let found = seen.lock().unwrap().iter().rev().find_map(|(n, v)| {
                (n == name && v["thread_id"] == tid && action.is_none_or(|a| v["action"] == a))
                    .then(|| v.clone())
            });
            if let Some(v) = found {
                return v;
            }
            tokio::time::sleep(std::time::Duration::from_millis(50)).await;
        }
        panic!(
            "no {name} {action:?} for thread {tid}: {:?}",
            seen.lock().unwrap()
        );
    }

    async fn live_report(seen: &Seen, tid: i64) -> Value {
        wt_event(seen, "thread://report", tid, None).await
    }

    /// Delegate `task` from the lead and wait for its result.
    async fn wt_child(h: &AppHarness, lead: &Caller, task: DelegateArgs) -> TaskResult {
        let id = h.delegate(lead, &task).await.unwrap();
        let r = h.await_task(lead, &id, 60_000).await.unwrap();
        assert_eq!(r.status, TaskStatus::Done, "{r:?}");
        r
    }

    /// One send on `thread`, waited on: what the composer's first message runs.
    async fn wt_send(api: &Arc<crate::Api>, thread: i64, project: &str) {
        let (tx, rx) = oneshot::channel();
        crate::start_turn(
            api,
            crate::Turn {
                thread_id: thread,
                prompt: "save notes".into(),
                agent: "codex".into(),
                mode: Mode::Auto,
                model: None,
                effort: None,
                project: Some(project.to_string()),
                unattended: false,
                role: None,
                peer: false,
                device: false,
                teammate: None,
                class: seq_usage::RunClass::ChatTurn,
            },
            Arc::new(|_| true),
            Some(Box::new(move |o| {
                let _ = tx.send(o);
            })),
        )
        .await
        .unwrap();
        tokio::time::timeout(std::time::Duration::from_secs(60), rx)
            .await
            .expect("the turn ended")
            .unwrap();
    }

    /// The composer's "New worktree" start (`Api::create_thread` `worktree`): the lead's first turn writes in the
    /// folder's own worktree on its own `seq/` branch, the checkout it was made from is untouched, and the pane hears
    /// `thread://worktree` "made". "Local" (and no choice) runs the turn with cwd = the folder and records nothing.
    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn a_new_worktree_thread_writes_in_its_worktree_and_local_stays_in_the_folder() {
        let dir = scratch("wt-start");
        let project = wt_project(&dir);
        let folder = project.to_string_lossy().into_owned();
        let TestApp { live, heard, _asks } =
            live_app(&dir, vec![("codex", fake_bin("fake-codex"))]);
        let seen: Seen = Arc::default();
        {
            let seen = seen.clone();
            heard.listen_any("thread://worktree", move |v| {
                seen.lock()
                    .unwrap()
                    .push(("thread://worktree".to_string(), v));
            });
        }
        let api = Arc::new(crate::Api {
            store: live.store.clone(),
            trace_db_path: None,
            hub: live.hub.clone(),
            socket: dir.join("approvals.sock"),
            runs: live.run_ids.clone(),
            events: heard,
            live: std::sync::OnceLock::new(),
        });
        api.live.set(live.clone()).ok();
        live.api.set(Arc::downgrade(&api)).ok();

        // "New worktree": notes.md lands in a fresh worktree on branch seq/<thread>; the project is untouched.
        let wt = api
            .create_thread(
                "notes in a worktree".into(),
                "codex".into(),
                Some("chat".into()),
                Some(folder.clone()),
                Some(true),
            )
            .unwrap();
        wt_send(&api, wt, &folder).await;
        let (work, repo) = api
            .store
            .lock()
            .unwrap()
            .thread_worktree(wt)
            .unwrap()
            .expect("a New worktree thread records its worktree");
        assert_eq!(repo, folder);
        let work = std::fs::canonicalize(PathBuf::from(work)).unwrap();
        let data = std::fs::canonicalize(dir.join("data")).unwrap();
        assert!(
            work.starts_with(&data),
            "{work:?} lives under the data folder"
        );
        assert!(
            work.join("notes.md").exists(),
            "the turn's cwd was {}",
            work.display()
        );
        let branch = format!("{}{}", worktree::BRANCH_PREFIX, live.worktree_key(wt));
        assert_eq!(wt_git(&work, &["branch", "--show-current"]), branch);
        assert!(
            !project.join("notes.md").exists(),
            "the checkout the worktree was made from is untouched"
        );
        assert_eq!(wt_git(&project, &["status", "--porcelain"]), "");
        assert_eq!(wt_git(&project, &["branch", "--show-current"]), "main");
        let made = wt_event(&seen, "thread://worktree", wt, Some("made")).await;
        assert_eq!(made["branch"], json!(branch));

        // "Local" (no choice, the default): the same send writes in the folder itself and records no worktree.
        let local = api
            .create_thread(
                "notes in the folder".into(),
                "codex".into(),
                Some("chat".into()),
                Some(folder.clone()),
                None,
            )
            .unwrap();
        wt_send(&api, local, &folder).await;
        assert!(
            project.join("notes.md").exists(),
            "a Local turn runs with cwd = the folder"
        );
        assert_eq!(wt_git(&project, &["branch", "--show-current"]), "main");
        assert!(
            api.store
                .lock()
                .unwrap()
                .thread_worktree(local)
                .unwrap()
                .is_none(),
            "a Local thread records no worktree"
        );
        let _ = std::fs::remove_dir_all(dir);
    }

    /// #1237: Ship asks through the approval card before anything leaves the machine. A Deny pushes nothing, commits
    /// nothing and never runs gh; an Allow commits, pushes the thread's own branch to the bare origin and returns the
    /// URL the fake `gh pr create` printed.
    #[cfg(unix)]
    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn ship_pushes_nothing_until_the_approval_card_allows_it() {
        use sequence_core::approval::Decision;
        use std::os::unix::fs::PermissionsExt;
        let dir = scratch("wt-ship");
        let project = wt_project(&dir);
        let bare = dir.join("origin.git");
        std::fs::create_dir_all(&bare).unwrap();
        wt_git(&bare, &["init", "-q", "--bare"]);
        wt_git(
            &project,
            &["remote", "add", "origin", &bare.to_string_lossy()],
        );
        // The fake gh records only its arguments.
        let bin = dir.join("fakebin");
        std::fs::create_dir_all(&bin).unwrap();
        let log = bin.join("argv.log");
        let gh = bin.join("gh");
        std::fs::write(
            &gh,
            format!(
                "#!/bin/sh\necho \"$*\" >> '{}'\n[ \"$1 $2\" = 'pr create' ] && echo https://example.test/o/r/pull/9\nexit 0\n",
                log.display()
            ),
        )
        .unwrap();
        std::fs::set_permissions(&gh, std::fs::Permissions::from_mode(0o755)).unwrap();
        let rest = std::env::var_os("PATH").unwrap_or_default();
        let path =
            std::env::join_paths(std::iter::once(bin.clone()).chain(std::env::split_paths(&rest)))
                .unwrap();
        let app = live_app(&dir, vec![]);
        let live = app.live.clone();
        let folder = project.to_string_lossy().into_owned();
        let tid = live
            .store
            .lock()
            .unwrap()
            .create_thread_as("Ship me", "codex", None, "chat", Some(&folder))
            .unwrap();
        let wt = worktree::create(&live.data, &project, &tid.to_string(), None).unwrap();
        live.store
            .lock()
            .unwrap()
            .set_thread_worktree(tid, Some((&wt.path.to_string_lossy(), &folder)))
            .unwrap();
        std::fs::write(wt.path.join("notes.md"), "ship\n").unwrap();
        // The person chose Auto, so Ship asks before it pushes (Full access, the default, pushes with no card).
        std::fs::write(
            live.data.join("agent-settings.json"),
            r#"{"permission":"auto"}"#,
        )
        .unwrap();
        let answer = |d: Decision| {
            let live = live.clone();
            async move {
                for _ in 0..500 {
                    let asked = live.hub.pending_requests();
                    if let Some(q) = asked.iter().find(|q| q.run_id == Live::ship_run_id(tid)) {
                        let cmd = q.input["command"].as_str().unwrap_or_default();
                        assert!(
                            cmd.contains("git push") && cmd.contains(&format!("seq/{tid}")),
                            "{cmd}"
                        );
                        assert!(live.hub.respond(&q.id, d));
                        return;
                    }
                    tokio::time::sleep(std::time::Duration::from_millis(10)).await;
                }
                panic!("Ship asked no approval");
            }
        };

        let (denied, ()) = tokio::join!(
            live.worktree_ship(tid, None, path.clone()),
            answer(Decision::Deny)
        );
        let e = denied.unwrap_err();
        assert!(e.contains("not allowed"), "{e}");
        assert_eq!(
            wt_git(&bare, &["branch", "--list"]),
            "",
            "a Deny pushes nothing"
        );
        assert!(!log.exists(), "a Deny never runs gh");
        assert_eq!(
            wt_git(&wt.path, &["status", "--porcelain"]),
            "?? notes.md",
            "a Deny commits nothing"
        );

        let (shipped, ()) = tokio::join!(
            live.worktree_ship(tid, Some("Ship the notes".into()), path),
            answer(Decision::Allow)
        );
        let v = shipped.unwrap();
        assert_eq!(v["pr"], "https://example.test/o/r/pull/9", "{v}");
        let sha = v["sha"].as_str().expect("committed").to_string();
        assert_eq!(
            wt_git(&bare, &["rev-parse", &format!("refs/heads/seq/{tid}")]),
            sha
        );
        assert_eq!(
            wt_git(&wt.path, &["log", "-1", "--format=%s"]),
            "Ship the notes"
        );
        // The PR the run opened is the session's: the stored URL and its fresh state, so the session row and the PR
        // pane draw before any `gh pr view` answers.
        {
            let s = live.store.lock().unwrap();
            assert_eq!(
                s.session_pr(tid).unwrap().as_deref(),
                Some("https://example.test/o/r/pull/9")
            );
            assert_eq!(s.session_pr_state(tid).unwrap().as_deref(), Some("open"));
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// A profile that never saved a mode runs on Full access: Ship commits and pushes with no card, and the branch
    /// reaches the remote. `ship_pushes_nothing_until_the_approval_card_allows_it` is the control: Auto asks first.
    #[cfg(unix)]
    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn ship_on_a_profile_that_never_chose_pushes_with_no_card() {
        let dir = scratch("wt-ship-full");
        let project = wt_project(&dir);
        let bare = dir.join("origin.git");
        std::fs::create_dir_all(&bare).unwrap();
        wt_git(&bare, &["init", "-q", "--bare"]);
        wt_git(
            &project,
            &["remote", "add", "origin", &bare.to_string_lossy()],
        );
        let app = live_app(&dir, vec![]);
        let live = app.live.clone();
        assert!(
            !live.data.join("agent-settings.json").exists(),
            "control: no mode saved"
        );
        let folder = project.to_string_lossy().into_owned();
        let tid = live
            .store
            .lock()
            .unwrap()
            .create_thread_as("Ship me", "codex", None, "chat", Some(&folder))
            .unwrap();
        let wt = worktree::create(&live.data, &project, &tid.to_string(), None).unwrap();
        live.store
            .lock()
            .unwrap()
            .set_thread_worktree(tid, Some((&wt.path.to_string_lossy(), &folder)))
            .unwrap();
        std::fs::write(wt.path.join("notes.md"), "ship\n").unwrap();
        // A fake gh that opens the pull request; never a real one.
        let bin = dir.join("fakebin");
        std::fs::create_dir_all(&bin).unwrap();
        let gh = bin.join("gh");
        std::fs::write(&gh, "#!/bin/sh\n[ \"$1 $2\" = 'pr create' ] && echo https://example.test/o/r/pull/9\nexit 0\n").unwrap();
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(&gh, std::fs::Permissions::from_mode(0o755)).unwrap();
        }
        let rest = std::env::var_os("PATH").unwrap_or_default();
        let path =
            std::env::join_paths(std::iter::once(bin).chain(std::env::split_paths(&rest))).unwrap();
        let shipped = tokio::time::timeout(
            std::time::Duration::from_secs(20),
            live.worktree_ship(tid, Some("Ship the notes".into()), path),
        )
        .await
        .expect("Ship waited on a card nobody was asked to answer")
        .unwrap();
        assert!(live.hub.pending_requests().is_empty(), "no card");
        let sha = shipped["sha"].as_str().expect("committed").to_string();
        assert_eq!(
            wt_git(&bare, &["rev-parse", &format!("refs/heads/seq/{tid}")]),
            sha,
            "the branch reached the remote"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// A settings file that is there but cannot be read back is not "never chose": Ship asks before it pushes, and a
    /// Deny pushes nothing. `ship_on_a_profile_that_never_chose_pushes_with_no_card` is the control.
    #[cfg(unix)]
    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn ship_on_a_broken_settings_file_waits_for_the_card() {
        use sequence_core::approval::Decision;
        let dir = scratch("wt-ship-broken");
        let project = wt_project(&dir);
        let bare = dir.join("origin.git");
        std::fs::create_dir_all(&bare).unwrap();
        wt_git(&bare, &["init", "-q", "--bare"]);
        wt_git(
            &project,
            &["remote", "add", "origin", &bare.to_string_lossy()],
        );
        let app = live_app(&dir, vec![]);
        let live = app.live.clone();
        std::fs::write(live.data.join("agent-settings.json"), "{ not json").unwrap();
        let folder = project.to_string_lossy().into_owned();
        let tid = live
            .store
            .lock()
            .unwrap()
            .create_thread_as("Ship me", "codex", None, "chat", Some(&folder))
            .unwrap();
        let wt = worktree::create(&live.data, &project, &tid.to_string(), None).unwrap();
        live.store
            .lock()
            .unwrap()
            .set_thread_worktree(tid, Some((&wt.path.to_string_lossy(), &folder)))
            .unwrap();
        std::fs::write(wt.path.join("notes.md"), "ship\n").unwrap();
        // No gh on the path is needed: a Deny stops before it.
        let path = std::env::var_os("PATH").unwrap_or_default();
        let answer = async {
            for _ in 0..500 {
                let asked = live.hub.pending_requests();
                if let Some(q) = asked.iter().find(|q| q.run_id == Live::ship_run_id(tid)) {
                    assert!(live.hub.respond(&q.id, Decision::Deny));
                    return true;
                }
                tokio::time::sleep(std::time::Duration::from_millis(10)).await;
            }
            false
        };
        let ship = tokio::time::timeout(
            std::time::Duration::from_secs(20),
            live.worktree_ship(tid, None, path),
        );
        let (denied, asked) = tokio::join!(ship, answer);
        assert!(asked, "Ship asked no approval");
        let e = denied.expect("Ship finished after the Deny").unwrap_err();
        assert!(e.contains("not allowed"), "{e}");
        assert_eq!(
            wt_git(&bare, &["branch", "--list"]),
            "",
            "a Deny pushes nothing"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// `thread_pr_status` reads the pull request back: the stored URL goes to `gh pr view`, its answer lands in
    /// `threads.pr_state`, and a state that changed since the last read is emitted once — a second read of the same
    /// state emits nothing again.
    #[cfg(unix)]
    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn thread_pr_status_reads_gh_and_lands_the_state() {
        use std::os::unix::fs::PermissionsExt;
        let dir = scratch("pr-status");
        let project = wt_project(&dir);
        let bin = dir.join("fakebin");
        std::fs::create_dir_all(&bin).unwrap();
        let gh = bin.join("gh");
        let json = r#"{"number":9,"title":"Add the form","url":"https://example.test/o/r/pull/9","state":"MERGED","isDraft":false,"mergeable":"MERGEABLE","createdAt":"2026-11-17T10:00:00Z","headRefName":"seq/4","baseRefName":"main","reviewDecision":"APPROVED","body":"Does it.","statusCheckRollup":[]}"#;
        std::fs::write(
            &gh,
            format!("#!/bin/sh\n[ \"$1\" = auth ] && exit 0\n[ \"$1 $2\" = 'pr view' ] && printf '%s' '{json}'\nexit 0\n"),
        )
        .unwrap();
        std::fs::set_permissions(&gh, std::fs::Permissions::from_mode(0o755)).unwrap();
        let rest = std::env::var_os("PATH").unwrap_or_default();
        let path =
            std::env::join_paths(std::iter::once(bin.clone()).chain(std::env::split_paths(&rest)))
                .unwrap();
        let app = live_app(&dir, vec![]);
        let live = app.live.clone();
        let folder = project.to_string_lossy().into_owned();
        let tid = live
            .store
            .lock()
            .unwrap()
            .create_thread_as("Ship me", "codex", None, "chat", Some(&folder))
            .unwrap();
        live.store
            .lock()
            .unwrap()
            .set_session_pr(tid, "https://example.test/o/r/pull/9")
            .unwrap();

        let v = live.thread_pr_status(tid, path.clone()).await;
        assert_eq!(v["state"], "merged", "{v}");
        assert_eq!(v["number"], 9);
        assert_eq!(v["head"], "seq/4");
        assert_eq!(v["base"], "main");
        assert_eq!(v["checks"], json!([0, 0, 0]));
        {
            let s = live.store.lock().unwrap();
            assert_eq!(s.session_pr_state(tid).unwrap().as_deref(), Some("merged"));
        }
        // A thread with no repo answers `none` and asks nothing of gh.
        let bare = live
            .store
            .lock()
            .unwrap()
            .create_thread_as("No repo", "codex", None, "chat", None)
            .unwrap();
        let v = live.thread_pr_status(bare, path).await;
        assert_eq!(v["state"], "none", "{v}");
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// A `gh` on PATH that answers `pr view` with `json`: `bin` holds it, `log` (when given) records its argv.
    #[cfg(unix)]
    fn fake_gh_view(
        dir: &std::path::Path,
        json: &str,
        log: Option<&std::path::Path>,
    ) -> (PathBuf, std::ffi::OsString) {
        use std::os::unix::fs::PermissionsExt;
        let bin = dir.join("fakebin");
        std::fs::create_dir_all(&bin).unwrap();
        let gh = bin.join("gh");
        let mark = log
            .map(|l| format!("echo \"$*\" >> '{}'\n", l.display()))
            .unwrap_or_default();
        std::fs::write(
            &gh,
            format!(
                "#!/bin/sh\n{mark}[ \"$1\" = auth ] && exit 0\n[ \"$1 $2\" = 'pr view' ] && printf '%s' '{json}'\nexit 0\n"
            ),
        )
        .unwrap();
        std::fs::set_permissions(&gh, std::fs::Permissions::from_mode(0o755)).unwrap();
        let rest = std::env::var_os("PATH").unwrap_or_default();
        (
            bin.clone(),
            std::env::join_paths(std::iter::once(bin).chain(std::env::split_paths(&rest))).unwrap(),
        )
    }

    /// Contract change (T3 auto settles on merged PRs; here a merged PR does not settle its thread yet, and
    /// people choose it; the read that first saw a request merged settled its thread):
    /// a request `gh` reports merged leaves its thread unsettled, pinned or not, on every read. Control: the read does
    /// see it merged.
    #[cfg(unix)]
    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn a_merged_request_does_not_settle_its_thread() {
        let dir = scratch("pr-fold");
        let project = wt_project(&dir);
        let json = r#"{"number":9,"title":"Add the form","url":"https://example.test/o/r/pull/9","state":"MERGED","isDraft":false,"mergeable":"MERGEABLE","createdAt":"2026-11-17T10:00:00Z","headRefName":"seq/4","baseRefName":"main","reviewDecision":"APPROVED","body":"Does it.","statusCheckRollup":[]}"#;
        let (_bin, path) = fake_gh_view(&dir, json, None);
        let app = live_app(&dir, vec![]);
        let live = app.live.clone();
        let folder = project.to_string_lossy().into_owned();
        let (shipped, pinned) = {
            let s = live.store.lock().unwrap();
            let a = s
                .create_thread_as("Ship me", "codex", None, "chat", Some(&folder))
                .unwrap();
            let b = s
                .create_thread_as("Keep me", "codex", None, "chat", Some(&folder))
                .unwrap();
            for t in [a, b] {
                s.set_session_pr(t, "https://example.test/o/r/pull/9")
                    .unwrap();
            }
            s.set_thread_pinned(b, true).unwrap();
            (a, b)
        };
        let settled = |t: i64| {
            live.store
                .lock()
                .unwrap()
                .thread_marks()
                .unwrap()
                .get(&t)
                .is_some_and(|m| m.settled_at.is_some())
        };
        assert!(!settled(shipped), "open before gh answers");
        assert_eq!(
            live.thread_pr_status(shipped, path.clone()).await["state"],
            "merged",
            "control: gh reports it merged"
        );
        assert!(
            !settled(shipped),
            "merged: the person settles it, not the read"
        );
        assert_eq!(
            live.thread_pr_status(pinned, path.clone()).await["state"],
            "merged"
        );
        assert!(!settled(pinned), "nor a pinned one");
        live.thread_pr_status(shipped, path).await;
        assert!(!settled(shipped), "nor a second read of the same answer");
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// A request `gh` reports as landed settles its thread once: `done` and one `thread://done` naming the way
    /// it landed; a second read of the same answer emits nothing more, and a thread a run still works on is left
    /// alone (its `done` waits for the run).
    #[cfg(unix)]
    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn pr_status_landed_settles_the_thread_once() {
        let dir = scratch("pr-settle");
        let project = wt_project(&dir);
        let json = r#"{"number":9,"title":"Add the form","url":"https://example.test/o/r/pull/9","state":"MERGED","isDraft":false,"mergeable":"MERGEABLE","createdAt":"2026-11-17T10:00:00Z","headRefName":"seq/4","baseRefName":"main","reviewDecision":"APPROVED","body":"Does it.","statusCheckRollup":[]}"#;
        let (_bin, path) = fake_gh_view(&dir, json, None);
        let app = live_app(&dir, vec![]);
        let live = app.live.clone();
        let folder = project.to_string_lossy().into_owned();
        let tid = live
            .store
            .lock()
            .unwrap()
            .create_thread_as("Ship me", "codex", None, "chat", Some(&folder))
            .unwrap();
        live.store
            .lock()
            .unwrap()
            .set_session_pr(tid, "https://example.test/o/r/pull/9")
            .unwrap();
        let heard: Arc<Mutex<Vec<Value>>> = Default::default();
        let h = heard.clone();
        app.heard
            .listen_any("thread://done", move |v| h.lock().unwrap().push(v));

        let v = live.thread_pr_status(tid, path.clone()).await;
        assert_eq!(v["state"], "merged", "{v}");
        {
            let s = live.store.lock().unwrap();
            assert_eq!(s.thread(tid).unwrap().unwrap().status, "done");
        }
        assert_eq!(
            heard.lock().unwrap().as_slice(),
            &[json!({ "thread_id": tid, "pr_state": "merged" })],
            "one thread://done naming the landing"
        );

        // The same read again settles nothing a second time.
        live.thread_pr_status(tid, path.clone()).await;
        assert_eq!(heard.lock().unwrap().len(), 1, "done is emitted once");

        // A thread a run still works on keeps working, whatever gh says.
        let busy = live
            .store
            .lock()
            .unwrap()
            .create_thread_as("Busy", "codex", None, "chat", Some(&folder))
            .unwrap();
        {
            let s = live.store.lock().unwrap();
            s.set_session_pr(busy, "https://example.test/o/r/pull/9")
                .unwrap();
            s.set_status(busy, "running").unwrap();
        }
        live.thread_pr_status(busy, path).await;
        {
            let s = live.store.lock().unwrap();
            assert_eq!(
                s.thread(busy).unwrap().unwrap().status,
                "running",
                "a live run is not settled"
            );
        }
        assert_eq!(heard.lock().unwrap().len(), 1);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// A watched request is told in its chat once per verdict: a failed check sends a fix turn (queued behind a working
    /// thread), the same read again tells nothing, green is told without a turn, the fix turns stop at three, and
    /// merged ends the watch. An unwatched thread hears nothing; a thread with no request cannot be watched.
    #[cfg(unix)]
    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn a_watched_pr_is_told_once_per_verdict_and_fixed_at_most_three_times() {
        let dir = scratch("pr-watch");
        let project = wt_project(&dir);
        let view = |state: &str, mergeable: &str, test: &str| {
            format!(
                r#"{{"number":9,"title":"Add the form","url":"https://example.test/o/r/pull/9","state":"{state}","isDraft":false,"mergeable":"{mergeable}","createdAt":"2026-11-17T10:00:00Z","headRefName":"seq/4","baseRefName":"main","reviewDecision":"","body":"","statusCheckRollup":[{{"name":"lint","status":"COMPLETED","conclusion":"SUCCESS"}},{{"name":"test","status":"COMPLETED","conclusion":"{test}"}}]}}"#
            )
        };
        let (_bin, path) = fake_gh_view(&dir, &view("OPEN", "MERGEABLE", "FAILURE"), None);
        let app = live_app(&dir, vec![]);
        let live = app.live.clone();
        let folder = project.to_string_lossy().into_owned();
        let (tid, quiet, bare) = {
            let s = live.store.lock().unwrap();
            let tid = s
                .create_thread_as("Ship me", "codex", None, "chat", Some(&folder))
                .unwrap();
            let quiet = s
                .create_thread_as("Not watched", "codex", None, "chat", Some(&folder))
                .unwrap();
            let bare = s
                .create_thread_as("No PR", "codex", None, "chat", None)
                .unwrap();
            for t in [tid, quiet] {
                s.set_session_pr(t, "https://example.test/o/r/pull/9")
                    .unwrap();
                s.set_status(t, "running").unwrap();
            }
            (tid, quiet, bare)
        };
        let heard: Arc<Mutex<Vec<Value>>> = Default::default();
        let h = heard.clone();
        app.heard
            .listen_any("thread://pr_watch", move |v| h.lock().unwrap().push(v));
        let notes = |t: i64| -> Vec<String> {
            let s = live.store.lock().unwrap();
            s.messages(t, 0, 100)
                .unwrap()
                .into_iter()
                .filter(|m| m.kind == "system")
                .map(|m| m.body)
                .collect()
        };
        let queued = |t: i64| live.store.lock().unwrap().queue_list(t).unwrap();

        let w = live.pr_watch_set(tid, true, path.clone()).await.unwrap();
        assert_eq!(w, json!({ "watching": true, "verdict": "red", "fixes": 1 }));
        assert_eq!(notes(tid), ["PR #9: checks failed: test."]);
        let q = queued(tid);
        assert_eq!(q.len(), 1, "one fix turn waits behind the running turn");
        assert!(
            q[0].text.contains("gh pr checks 9")
                && q[0].text.contains("seq/4")
                && q[0].text.contains("Do not merge")
        );
        // The same answer again tells nothing and sends nothing.
        live.thread_pr_status(tid, path.clone()).await;
        assert_eq!((notes(tid).len(), queued(tid).len()), (1, 1));
        // Green: told, no turn.
        fake_gh_view(&dir, &view("OPEN", "MERGEABLE", "SUCCESS"), None);
        live.thread_pr_status(tid, path.clone()).await;
        assert_eq!(
            notes(tid)[1],
            "PR #9: all 2 checks passed and it can merge."
        );
        assert_eq!(queued(tid).len(), 1);
        // Red, a conflict, red again: two more fix turns, then only the note.
        for (m, t) in [
            ("MERGEABLE", "FAILURE"),
            ("CONFLICTING", "SUCCESS"),
            ("MERGEABLE", "FAILURE"),
        ] {
            fake_gh_view(&dir, &view("OPEN", m, t), None);
            live.thread_pr_status(tid, path.clone()).await;
        }
        assert_eq!(notes(tid)[3], "PR #9 conflicts with main.");
        assert_eq!(notes(tid).len(), 5);
        assert_eq!(queued(tid).len(), 3, "three fix turns per watch, no more");
        assert_eq!(live.pr_watch_state(tid)["fixes"], 3);
        // Merged: told, and the watch ends.
        fake_gh_view(&dir, &view("MERGED", "UNKNOWN", "SUCCESS"), None);
        live.thread_pr_status(tid, path.clone()).await;
        assert_eq!(notes(tid)[5], "PR #9 merged. Stopped watching.");
        assert_eq!(live.pr_watch_state(tid)["watching"], false);
        let told: Vec<Value> = heard
            .lock()
            .unwrap()
            .iter()
            .map(|e| e["verdict"].clone())
            .collect();
        assert_eq!(told, ["red", "green", "red", "conflict", "red", "merged"]);
        // An unwatched thread reading the same answers hears nothing.
        live.thread_pr_status(quiet, path.clone()).await;
        assert!(notes(quiet).is_empty() && queued(quiet).is_empty());
        // No request: refused, and not left watching.
        assert!(live.pr_watch_set(bare, true, path).await.is_err());
        assert_eq!(live.pr_watch_state(bare)["watching"], false);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// A thread's checkpoints are listed newest first and one puts its folder's files back; a thread at work refuses
    /// (its agent is writing them), the pane is told the folder changed, and a thread with no folder has none.
    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn a_threads_files_go_back_to_a_checkpoint_unless_it_is_working() {
        let dir = scratch("checkpoints");
        let project = wt_project(&dir);
        let app = live_app(&dir, vec![]);
        let live = app.live.clone();
        let folder = project.to_string_lossy().into_owned();
        let (tid, bare) = {
            let s = live.store.lock().unwrap();
            (
                s.create_thread_as("Edit me", "codex", None, "chat", Some(&folder))
                    .unwrap(),
                s.create_thread_as("No folder", "codex", None, "chat", None)
                    .unwrap(),
            )
        };
        assert_eq!(live.thread_checkpoints(tid).await.unwrap(), json!([]));
        assert_eq!(live.thread_checkpoints(bare).await.unwrap(), json!([]));
        assert!(live.thread_restore(bare, "1".into()).await.is_err());
        std::fs::write(project.join("kept.txt"), "before the turn").unwrap();
        let cp = sequence_core::checkpoint::take(&project, &tid.to_string(), "Rewrite it")
            .unwrap()
            .expect("the project is a repository");
        std::fs::write(project.join("kept.txt"), "what the turn wrote").unwrap();
        std::fs::write(project.join("made.txt"), "new").unwrap();
        let listed = live.thread_checkpoints(tid).await.unwrap();
        assert_eq!(listed[0]["id"], cp.id.as_str());
        assert_eq!(listed[0]["label"], "Rewrite it");

        let heard: Arc<Mutex<Vec<Value>>> = Default::default();
        let h = heard.clone();
        app.heard
            .listen_any("thread://worktree", move |v| h.lock().unwrap().push(v));
        live.store
            .lock()
            .unwrap()
            .set_status(tid, "running")
            .unwrap();
        let refused = live.thread_restore(tid, cp.id.clone()).await.unwrap_err();
        assert!(refused.contains("Stop the turn first"), "{refused}");
        assert_eq!(
            std::fs::read_to_string(project.join("kept.txt")).unwrap(),
            "what the turn wrote",
            "a refused restore writes nothing"
        );
        assert!(heard.lock().unwrap().is_empty());

        live.store.lock().unwrap().set_status(tid, "done").unwrap();
        let done = live.thread_restore(tid, cp.id.clone()).await.unwrap();
        assert_eq!(done["files"], 2);
        assert_eq!(
            std::fs::read_to_string(project.join("kept.txt")).unwrap(),
            "before the turn"
        );
        assert!(!project.join("made.txt").exists());
        let told = heard.lock().unwrap().clone();
        assert_eq!(told.len(), 1);
        assert_eq!(
            (&told[0]["thread_id"], &told[0]["action"]),
            (&json!(tid), &json!("restore"))
        );
        // The answer names the checkpoint that undoes it, and it does.
        let undo = done["undo"]["id"].as_str().unwrap().to_string();
        live.thread_restore(tid, undo).await.unwrap();
        assert_eq!(
            std::fs::read_to_string(project.join("made.txt")).unwrap(),
            "new"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// New worktree can start from another branch than the folder's current one, as T3 Code's base-branch pick does: the
    /// repository's branches are listed (the current one first, Nova's own `seq/` thread branches left out), and a base
    /// set on the thread is what its worktree branches from on the first turn. A base that is not a branch is refused.
    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn a_new_worktree_starts_from_the_base_branch_the_thread_picked() {
        let dir = scratch("worktree-base");
        let project = wt_project(&dir);
        wt_git(&project, &["checkout", "-q", "-b", "feature"]);
        std::fs::write(project.join("only-on-feature.txt"), "f").unwrap();
        wt_git(&project, &["add", "only-on-feature.txt"]);
        wt_git(&project, &["commit", "-q", "-m", "feature work"]);
        wt_git(&project, &["checkout", "-q", "main"]);
        let app = live_app(&dir, vec![]);
        let live = app.live.clone();
        let folder = project.to_string_lossy().into_owned();
        let api = crate::Api {
            store: live.store.clone(),
            trace_db_path: None,
            hub: live.hub.clone(),
            socket: dir.join("approvals.sock"),
            runs: live.run_ids.clone(),
            events: Arc::new(crate::NoEvents),
            live: std::sync::OnceLock::new(),
        };
        let other = api
            .create_thread(
                "Other".into(),
                "codex".into(),
                None,
                Some(folder.clone()),
                Some(true),
            )
            .unwrap();
        live.work_folder(other, None).unwrap();
        assert_eq!(
            api.repo_branches(folder.clone()).unwrap(),
            ["main", "feature"],
            "the current branch first, no seq/ thread branches"
        );

        let tid = api
            .create_thread(
                "Edit".into(),
                "codex".into(),
                None,
                Some(folder.clone()),
                Some(true),
            )
            .unwrap();
        assert!(api
            .thread_set_worktree_base(tid, Some("--upload-pack=x".into()))
            .is_err());
        assert!(api
            .thread_set_worktree_base(tid, Some("nope".into()))
            .is_err());
        api.thread_set_worktree_base(tid, Some("feature".into()))
            .unwrap();
        let wt = live.work_folder(tid, None).unwrap().expect("a worktree");
        assert!(
            wt.join("only-on-feature.txt").exists(),
            "made from feature, not main"
        );
        let plain = live.work_folder(other, None).unwrap().expect("a worktree");
        assert!(
            !plain.join("only-on-feature.txt").exists(),
            "no base: the current branch"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Putting a thread's files back to a checkpoint also ends the session that remembers writing them: its warm CLI
    /// closes and its stored resume record goes, so the next turn starts fresh from the chat instead of continuing a
    /// session that believes the undone changes are still there (T3 Code restarts the provider session on a revert).
    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn a_restore_ends_the_threads_session_so_the_next_turn_starts_fresh() {
        let dir = scratch("restore-session");
        native_resume(&dir, Some(true));
        let project = wt_project(&dir);
        let logs = FakeLogs::new(&dir);
        let codex = fake_with_env(&dir, "fake-codex", &logs.env());
        let app = live_app(&dir, vec![("codex", codex.clone())]);
        let live = app.live.clone();
        let folder = project.to_string_lossy().into_owned();
        let tid = live
            .store
            .lock()
            .unwrap()
            .create_thread_as("Edit me", "codex", None, "chat", Some(&folder))
            .unwrap();
        std::fs::write(project.join("kept.txt"), "before the turn").unwrap();
        let cp = sequence_core::checkpoint::take(&project, &tid.to_string(), "Rewrite it")
            .unwrap()
            .expect("the project is a repository");
        let turn = chat_turn(&live, tid, "codex", &codex, "rewrite kept.txt", vec![]).await;
        assert_eq!(turn.outcome, fo::Outcome::Finished, "{}", turn.text);
        std::fs::write(project.join("kept.txt"), "what the turn wrote").unwrap();
        assert_eq!(live.sessions.len(), 1, "the turn's session is warm");
        assert!(
            live.store
                .lock()
                .unwrap()
                .resume_record(tid)
                .unwrap()
                .is_some(),
            "and resumable"
        );

        live.store.lock().unwrap().set_status(tid, "done").unwrap();
        live.thread_restore(tid, cp.id.clone()).await.unwrap();
        assert_eq!(
            std::fs::read_to_string(project.join("kept.txt")).unwrap(),
            "before the turn"
        );
        assert_eq!(
            live.sessions.len(),
            0,
            "no warm session remembers the undone writes"
        );
        assert!(
            live.store
                .lock()
                .unwrap()
                .resume_record(tid)
                .unwrap()
                .is_none(),
            "and none is resumed"
        );
        let next = chat_turn(&live, tid, "codex", &codex, "go on", vec![]).await;
        assert_eq!(next.outcome, fo::Outcome::Finished, "{}", next.text);
        assert!(!next.warm && !next.resumed, "the next turn starts fresh");
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// The poll re-reads only the requests still in play: `merged` and `closed` stored states are left to rest,
    /// a thread with no request asks nothing of `gh`.
    #[cfg(unix)]
    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn pr_poll_pass_reads_only_the_open_ones() {
        let dir = scratch("pr-poll");
        let project = wt_project(&dir);
        let log = dir.join("gh.log");
        let json = r#"{"number":9,"title":"Add the form","url":"https://example.test/o/r/pull/9","state":"OPEN","isDraft":false,"mergeable":"MERGEABLE","createdAt":"2026-11-17T10:00:00Z","headRefName":"seq/4","baseRefName":"main","reviewDecision":"APPROVED","body":"Does it.","statusCheckRollup":[]}"#;
        let (_bin, path) = fake_gh_view(&dir, json, Some(&log));
        let app = live_app(&dir, vec![]);
        let live = app.live.clone();
        let folder = project.to_string_lossy().into_owned();
        let mk = |title: &str, state: Option<&str>| {
            let tid = live
                .store
                .lock()
                .unwrap()
                .create_thread_as(title, "codex", None, "chat", Some(&folder))
                .unwrap();
            let s = live.store.lock().unwrap();
            s.set_session_pr(tid, "https://example.test/o/r/pull/9")
                .unwrap();
            s.set_session_pr_state(tid, state).unwrap();
            tid
        };
        let open = mk("Open", Some("open"));
        let _merged = mk("Landed", Some("merged"));
        let _closed = mk("Shut", Some("closed"));
        let _unset = mk("Unread", None);
        let _no_pr = live
            .store
            .lock()
            .unwrap()
            .create_thread_as("Plain", "codex", None, "chat", Some(&folder))
            .unwrap();

        live.pr_poll_pass(path).await;
        let ran = std::fs::read_to_string(&log).unwrap_or_default();
        let views = ran.lines().filter(|l| l.starts_with("pr view")).count();
        assert_eq!(
            views, 2,
            "the open and the unread re-read; the rest stay put: {ran}"
        );
        {
            let s = live.store.lock().unwrap();
            assert_eq!(s.session_pr_state(open).unwrap().as_deref(), Some("open"));
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// "Work on this" seeds a chat from the request: the new thread sits in the source's project on the source's
    /// agent, carries the request's URL and last read state, and opens with a message that names it — number,
    /// title, url and branches as `gh` reads them.
    #[cfg(unix)]
    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn work_on_pr_seeds_a_thread_from_the_request() {
        let dir = scratch("pr-work");
        let project = wt_project(&dir);
        let json = r#"{"number":9,"title":"Add the form","url":"https://example.test/o/r/pull/9","state":"OPEN","isDraft":false,"mergeable":"MERGEABLE","createdAt":"2026-11-17T10:00:00Z","headRefName":"seq/4","baseRefName":"main","reviewDecision":"APPROVED","body":"Does it.","statusCheckRollup":[]}"#;
        let (_bin, path) = fake_gh_view(&dir, json, None);
        let app = live_app(&dir, vec![]);
        let live = app.live.clone();
        let folder = project.to_string_lossy().into_owned();
        let tid = live
            .store
            .lock()
            .unwrap()
            .create_thread_as("Ship me", "codex", None, "chat", Some(&folder))
            .unwrap();
        live.store
            .lock()
            .unwrap()
            .set_session_pr(tid, "https://example.test/o/r/pull/9")
            .unwrap();

        let v = live.work_on_pr(tid, path).await.unwrap();
        let new = v["thread_id"].as_i64().expect("a new thread id");
        assert_ne!(new, tid);
        {
            let s = live.store.lock().unwrap();
            let t = s.thread(new).unwrap().unwrap();
            assert_eq!(
                (t.title.as_str(), t.agent.as_str(), t.project.as_deref()),
                ("Work on PR #9", "codex", Some(folder.as_str())),
                "the chat sits in the request's project on the source's agent"
            );
            assert_eq!(
                s.session_pr(new).unwrap().as_deref(),
                Some("https://example.test/o/r/pull/9")
            );
            assert_eq!(s.session_pr_state(new).unwrap().as_deref(), Some("open"));
            let msgs = s.messages(new, 0, 10).unwrap();
            let first = msgs.first().map(|m| m.body.clone()).unwrap_or_default();
            for part in [
                "#9",
                "Add the form",
                "example.test/o/r/pull/9",
                "seq/4",
                "main",
            ] {
                assert!(
                    first.contains(part),
                    "the seed names the request's {part}: {first}"
                );
            }
        }

        // `gh` cannot answer the request a thread still names: the stored URL alone seeds the chat.
        let old = live
            .store
            .lock()
            .unwrap()
            .create_thread_as("Stored", "codex", None, "chat", None)
            .unwrap();
        {
            let s = live.store.lock().unwrap();
            s.set_session_pr(old, "https://example.test/o/r/pull/3")
                .unwrap();
            s.set_session_pr_state(old, Some("draft")).unwrap();
        }
        let v = live
            .work_on_pr(old, std::ffi::OsString::from("/nonexistent-bin"))
            .await
            .unwrap();
        let seeded = v["thread_id"].as_i64().unwrap();
        {
            let s = live.store.lock().unwrap();
            assert_eq!(
                s.session_pr(seeded).unwrap().as_deref(),
                Some("https://example.test/o/r/pull/3")
            );
            assert_eq!(
                s.session_pr_state(seeded).unwrap().as_deref(),
                Some("draft")
            );
        }

        // A thread with no request anywhere is an error, not a thread.
        let plain = live
            .store
            .lock()
            .unwrap()
            .create_thread_as("Nothing", "codex", None, "chat", None)
            .unwrap();
        assert!(live
            .work_on_pr(plain, std::ffi::OsString::new())
            .await
            .is_err());
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// The approval-lens review tests for #1247; the question is found
    /// by [`Live::ship_run_id`] instead of the literal `ship:<tid>`.
    #[cfg(unix)]
    mod rev1247 {
        use super::*;
        use sequence_core::approval::Decision;
        use std::os::unix::fs::PermissionsExt;

        struct Setup {
            dir: PathBuf,
            live: Arc<Live>,
            tid: i64,
            wt: worktree::Worktree,
            bare: PathBuf,
            log: PathBuf,
            path: std::ffi::OsString,
            _app: TestApp,
        }

        fn setup(tag: &str) -> Setup {
            let dir = scratch(tag);
            let project = wt_project(&dir);
            let bare = dir.join("origin.git");
            std::fs::create_dir_all(&bare).unwrap();
            wt_git(&bare, &["init", "-q", "--bare"]);
            wt_git(
                &project,
                &["remote", "add", "origin", &bare.to_string_lossy()],
            );
            let bin = dir.join("fakebin");
            std::fs::create_dir_all(&bin).unwrap();
            let log = dir.join("gh-argv.log");
            let gh = bin.join("gh");
            std::fs::write(
                &gh,
                format!(
                    "#!/bin/sh\necho \"$*\" >> '{}'\n[ \"$1 $2\" = 'pr create' ] && echo https://example.test/o/r/pull/7\nexit 0\n",
                    log.display()
                ),
            )
            .unwrap();
            std::fs::set_permissions(&gh, std::fs::Permissions::from_mode(0o755)).unwrap();
            let rest = std::env::var_os("PATH").unwrap_or_default();
            let path =
                std::env::join_paths(std::iter::once(bin).chain(std::env::split_paths(&rest)))
                    .unwrap();
            let app = live_app(&dir, vec![]);
            let live = app.live.clone();
            let folder = project.to_string_lossy().into_owned();
            let tid = live
                .store
                .lock()
                .unwrap()
                .create_thread_as("Ship me", "codex", None, "chat", Some(&folder))
                .unwrap();
            let wt = worktree::create(&live.data, &project, &tid.to_string(), None).unwrap();
            live.store
                .lock()
                .unwrap()
                .set_thread_worktree(tid, Some((&wt.path.to_string_lossy(), &folder)))
                .unwrap();
            std::fs::write(wt.path.join("notes.md"), "ship\n").unwrap();
            // The person chose Auto, so Ship asks before it pushes (Full access, the default, pushes with no card).
            std::fs::write(
                live.data.join("agent-settings.json"),
                r#"{"permission":"auto"}"#,
            )
            .unwrap();
            Setup {
                dir,
                live,
                tid,
                wt,
                bare,
                log,
                path,
                _app: app,
            }
        }

        /// The Ship question once it is asked; panics when nothing asked within 5 s (a rule or the mode answered it).
        async fn ship_question(live: &Live, tid: i64) -> sequence_core::approval::ApprovalRequest {
            for _ in 0..500 {
                if let Some(q) = live
                    .hub
                    .pending_requests()
                    .into_iter()
                    .find(|q| q.run_id == Live::ship_run_id(tid))
                {
                    return q;
                }
                tokio::time::sleep(std::time::Duration::from_millis(10)).await;
            }
            panic!("Ship asked no approval");
        }

        fn untouched(s: &Setup) {
            assert_eq!(wt_git(&s.bare, &["for-each-ref"]), "", "nothing pushed");
            assert!(!s.log.exists(), "gh never ran");
            assert_eq!(
                wt_git(&s.wt.path, &["status", "--porcelain"]),
                "?? notes.md",
                "nothing committed"
            );
        }

        /// Lens 3: the card must reach a place the person sees. The app drains the hub's global stream (native/data/src/boot.rs
        /// 245-246: "Asks reach the UI through each run's emit"), the chat view draws a waiting hub question only when
        /// `approvals_pending` maps it to the open thread (native/scenes/src/chat/real.rs 710), and Home lists stored asks only.
        /// So Ship's question has to be either mapped to its thread or delivered through a sink attached for its run.
        #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
        async fn rev1247_ship_card_reaches_a_place_the_person_sees() {
            let s = setup("rev1247-card");
            let api = crate::Api {
                store: s.live.store.clone(),
                trace_db_path: None,
                hub: s.live.hub.clone(),
                socket: PathBuf::new(),
                runs: Arc::default(),
                events: Arc::new(crate::NoEvents),
                live: std::sync::OnceLock::from(s.live.clone()),
            };
            let (live, tid, path) = (s.live.clone(), s.tid, s.path.clone());
            let ship = tokio::spawn(async move { live.worktree_ship(tid, None, path).await });
            let q = ship_question(&s.live, s.tid).await;
            let mapped = api
                .approvals_pending()
                .iter()
                .any(|o| o.id() == q.id && o.thread_id() == Some(s.tid));
            let has_sink = tokio::time::timeout(
                std::time::Duration::from_secs(2),
                s.live
                    .hub
                    .post(&q.run_id, sequence_core::approval::on_its_own_row("probe")),
            )
            .await
            .unwrap_or(false);
            assert!(s.live.hub.respond(&q.id, Decision::Deny));
            let _ = ship.await;
            assert!(
                mapped || has_sink,
                "run {:?}: approvals_pending maps it to thread {:?} (want Some({})) and no sink is attached, so no card is drawn \
                 and Ship waits for ever",
                q.run_id,
                api.approvals_pending().iter().find(|o| o.id() == q.id).map(|o| o.thread_id()),
                s.tid
            );
            let _ = std::fs::remove_dir_all(&s.dir);
        }

        /// Lens 3: a Deny does nothing, and a question nobody answers does nothing either; when the caller gives up the
        /// question is withdrawn.
        #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
        async fn rev1247_deny_or_no_answer_does_nothing() {
            let s = setup("rev1247-deny");
            let (live, tid, path) = (s.live.clone(), s.tid, s.path.clone());
            let ship =
                tokio::spawn(async move { live.worktree_ship(tid, Some("x".into()), path).await });
            let q = ship_question(&s.live, s.tid).await;
            // Nothing happened while the card waits.
            untouched(&s);
            assert!(s.live.hub.respond(&q.id, Decision::Deny));
            let e = ship.await.unwrap().unwrap_err();
            assert!(e.contains("not allowed"), "{e}");
            untouched(&s);
            let r = tokio::time::timeout(
                std::time::Duration::from_millis(400),
                s.live
                    .worktree_ship(s.tid, Some("y".into()), s.path.clone()),
            )
            .await;
            assert!(r.is_err(), "it went on without an answer: {r:?}");
            untouched(&s);
            assert!(
                !s.live
                    .hub
                    .pending_requests()
                    .iter()
                    .any(|q| q.run_id == Live::ship_run_id(s.tid)),
                "the question is withdrawn"
            );
            let _ = std::fs::remove_dir_all(&s.dir);
        }

        /// Lens 3: no broader "Always allow" rule answers Ship (git push is destructive). Changed contract (Always allow
        /// scopes: "always allow means always allow"): an "Always allow" on its card keeps a rule for that exact Ship
        /// of that branch (it used to save none), and the next Ship of the branch runs without a card.
        #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
        async fn rev1247_no_always_allow_rule_answers_ship() {
            let s = setup("rev1247-rules");
            let branch = s.wt.branch.clone();
            for r in [
                format!("Bash:git push -u origin {branch}"),
                "Bash:git push".to_string(),
                "Bash:git".to_string(),
                "Bash".to_string(),
            ] {
                s.live.hub.add_always(r);
            }
            let before = s.live.hub.always_rules();
            let (live, tid, path) = (s.live.clone(), s.tid, s.path.clone());
            let ship =
                tokio::spawn(
                    async move { live.worktree_ship(tid, Some("ship it".into()), path).await },
                );
            let q = ship_question(&s.live, s.tid).await;
            assert!(s.live.hub.respond(&q.id, Decision::AllowAlways));
            let v = ship.await.unwrap().unwrap();
            assert_eq!(v["pr"], "https://example.test/o/r/pull/7", "{v}");
            let kept: Vec<String> = s
                .live
                .hub
                .always_rules()
                .into_iter()
                .filter(|r| !before.contains(r))
                .collect();
            assert_eq!(kept.len(), 1, "one rule kept: {kept:?}");
            assert!(
                kept[0].starts_with(&format!(
                    "Bash:git push --no-follow-tags -u origin {branch} "
                )),
                "for that exact Ship: {kept:?}"
            );
            // And the next Ship of the branch runs without a card.
            std::fs::write(s.wt.path.join("more.md"), "more\n").unwrap();
            let (live, tid, path) = (s.live.clone(), s.tid, s.path.clone());
            let v = tokio::time::timeout(
                std::time::Duration::from_secs(20),
                live.worktree_ship(tid, None, path),
            )
            .await
            .expect("it ran without waiting on a card")
            .unwrap();
            assert_eq!(v["pr"], "https://example.test/o/r/pull/7", "{v}");
            let _ = std::fs::remove_dir_all(&s.dir);
        }

        /// Lane 29: Ship runs in the thread's workspace. With no mode saved for Main (Main's own file says Full access),
        /// a workspace on Auto holds Ship's run to Auto, so the push asks, and its "Deletes: Ask" rule holds there too.
        #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
        async fn a_workspace_on_auto_ships_as_auto_with_no_mode_saved_for_main() {
            let s = setup("ws-rules-ship");
            std::fs::remove_file(s.live.data.join("agent-settings.json")).unwrap();
            super::workspace_on_auto_asking_deletes(&s.live.store.lock().unwrap(), s.tid);
            let (live, tid, path) = (s.live.clone(), s.tid, s.path.clone());
            let ship = tokio::spawn(async move { live.worktree_ship(tid, None, path).await });
            let q = ship_question(&s.live, s.tid).await;
            assert_eq!(s.live.hub.run_mode(&q.run_id), Mode::Auto);
            assert!(super::a_delete_asks(&s.live.hub, &q.run_id).await);
            assert!(s.live.hub.respond(&q.id, Decision::Deny));
            let _ = ship.await;
            untouched(&s);
            let _ = std::fs::remove_dir_all(&s.dir);
        }
    }

    /// Under Skip, `worktree_ship` must still honor the workspace admin policy ceiling
    /// (asking before pushing) and detach its `ship:<tid>` run state when it finishes.
    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn worktree_ship_respects_workspace_ceiling_under_skip_and_detaches_its_run() {
        use sequence_core::workspace_policy::WorkspacePolicy;
        use sequence_core::workspaces::LinkKind;
        let dir = scratch("ship-ceiling");
        let project = wt_project(&dir);
        let bare = dir.join("origin.git");
        std::fs::create_dir_all(&bare).unwrap();
        wt_git(&bare, &["init", "-q", "--bare"]);
        wt_git(
            &project,
            &["remote", "add", "origin", &bare.to_string_lossy()],
        );
        let app = live_app(&dir, vec![]);
        let live = app.live.clone();
        let folder = project.to_string_lossy().into_owned();
        let tid = {
            let st = live.store.lock().unwrap();
            let ws = st.create_workspace("Team", "ana").unwrap().id;
            st.workspace_link(&ws, "ana", LinkKind::Project, &folder)
                .unwrap();
            st.app_settings_set(Some(&ws), &json!({ "permission": "full_autonomy" }))
                .unwrap();
            let policy = WorkspacePolicy {
                highest_mode: Mode::Auto,
                ..Default::default()
            };
            st.set_workspace_policy(&ws, "ana", &policy).unwrap();
            st.create_thread_as("Ship me", "codex", None, "chat", Some(&folder))
                .unwrap()
        };
        let wt = worktree::create(&live.data, &project, &tid.to_string(), None).unwrap();
        live.store
            .lock()
            .unwrap()
            .set_thread_worktree(tid, Some((&wt.path.to_string_lossy(), &folder)))
            .unwrap();
        std::fs::write(wt.path.join("notes.md"), "ship\n").unwrap();

        let lv = live.clone();
        let path = std::env::var_os("PATH").unwrap_or_default();
        let ship =
            tokio::spawn(async move { lv.worktree_ship(tid, Some("ship".into()), path).await });
        let q = tokio::time::timeout(std::time::Duration::from_secs(3), async {
            loop {
                if let Some(q) = live
                    .hub
                    .pending_requests()
                    .into_iter()
                    .find(|q| q.run_id == Live::ship_run_id(tid))
                {
                    return q;
                }
                tokio::time::sleep(std::time::Duration::from_millis(10)).await;
            }
        })
        .await
        .expect("workspace Auto ceiling holds back Ship even when workspace permission is Skip");
        assert!(live.hub.respond(&q.id, Decision::Deny));
        assert!(ship.await.unwrap().is_err());
        assert!(
            !live.hub.has_policy(&Live::ship_run_id(tid)),
            "ship run state is detached when worktree_ship ends"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Acceptance (polish 3.1): a delegated writing child runs in its own worktree under the data folder; the main
    /// checkout's `git status` stays clean; the lead's await names its branch and diff stat; the diff lists its file;
    /// the merge runs the project's gate and fast-forwards main; the worktree is removed after. The lead in a git project
    /// is offered the tool; one in a plain folder is not.
    #[cfg(any(windows, target_os = "linux"))]
    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn a_delegated_writing_child_works_in_its_own_worktree_and_the_lead_merges_it() {
        use sequence_core::control::Gate;
        let dir = scratch("wt-delegate");
        let project = wt_project(&dir);
        let plain = dir.join("plain");
        std::fs::create_dir_all(&plain).unwrap();
        let app = live_app(&dir, vec![("codex", fake_bin("fake-codex"))]);
        let seen = wt_events(&app);
        let live = &app.live;
        let folder = project.to_string_lossy().into_owned();
        let (lead, other) = {
            let s = live.store.lock().unwrap();
            let lead = s
                .create_thread_as("lead", "codex", None, "chat", Some(&folder))
                .unwrap();
            let other = s
                .create_thread_as(
                    "other",
                    "codex",
                    None,
                    "chat",
                    Some(&plain.to_string_lossy()),
                )
                .unwrap();
            (lead, other)
        };
        live.runs.lock().unwrap().insert("wt-lead".into(), lead);
        live.runs.lock().unwrap().insert("wt-plain".into(), other);
        let h = AppHarness(live.clone());
        // A delegating lead is a registered run; one without a policy is refused.
        live.hub.set_run_mode("wt-lead", Mode::Auto);
        let caller = Caller {
            run_id: "wt-lead".into(),
            depth: 0,
        };
        assert!(h.caps(&caller).await.worktree, "a lead in a git project");
        let in_plain = Caller {
            run_id: "wt-plain".into(),
            depth: 0,
        };
        assert!(
            !h.caps(&in_plain).await.worktree,
            "a lead in a plain folder"
        );
        // A blocking merge gate that passes only with the child's file.
        let key = crate::project_key(Some(folder.clone()));
        live.store
            .lock()
            .unwrap()
            .gate_put(
                &key,
                &Gate {
                    id: "notes".into(),
                    name: "Notes".into(),
                    event: "merge".into(),
                    branch: "main".into(),
                    command: "test -f notes.md".into(),
                    timeout_secs: 60,
                    blocking: true,
                    enabled: true,
                    run_on_settle: false,
                },
            )
            .unwrap();

        let done = wt_child(&h, &caller, DelegateArgs::new("codex", "save notes")).await;
        assert!(done.result.contains("saved notes.md"), "{}", done.result);
        let child = done.thread_id.unwrap();
        assert_eq!(
            done.branch.as_deref(),
            Some(format!("seq/{child}").as_str())
        );
        assert_eq!(
            done.diff.as_deref(),
            Some("1 file changed, +1 -0, 1 uncommitted")
        );
        // It wrote in its own worktree, under the data folder; the main checkout stays clean.
        let (work, from) = live
            .store
            .lock()
            .unwrap()
            .thread_worktree(child)
            .unwrap()
            .expect("the thread records its worktree");
        assert_eq!(from, folder);
        let work = PathBuf::from(work);
        assert!(work.join("notes.md").is_file(), "{}", work.display());
        let data = std::fs::canonicalize(dir.join("data")).unwrap();
        assert!(
            std::fs::canonicalize(&work)
                .unwrap()
                .starts_with(data.join("worktrees")),
            "{}",
            work.display()
        );
        assert!(!project.join("notes.md").exists());
        assert_eq!(wt_git(&project, &["status", "--porcelain"]), "");
        // What the UI hears: the branch when the thread is made, the folder when its worktree is made, the line counts
        // when its turn reports; and the thread's row carries it after a restart.
        let spawned = wt_event(&seen, "thread://spawned", child, None).await;
        assert_eq!(
            spawned["worktree"]["branch"],
            format!("seq/{child}"),
            "{spawned}"
        );
        let made = wt_event(&seen, "thread://worktree", child, Some("made")).await;
        assert_eq!(made["branch"], format!("seq/{child}"), "{made}");
        assert_eq!(made["path"], work.to_string_lossy().as_ref(), "{made}");
        let report = live_report(&seen, child).await;
        assert_eq!(
            report["worktree"]["branch"],
            format!("seq/{child}"),
            "{report}"
        );
        assert_eq!(report["worktree"]["added"], 1, "{report}");
        assert_eq!(report["worktree"]["removed"], 0, "{report}");
        assert_eq!(report["worktree"]["path"], work.to_string_lossy().as_ref());
        let row = live.store.lock().unwrap().thread(child).unwrap().unwrap();
        assert_eq!(
            row.worktree.as_ref().map(|w| w.branch.clone()),
            Some(format!("seq/{child}"))
        );

        // The lead reviews the diff, commits, and merges.
        let d = h
            .worktree(&caller, &wt_args("diff", child, None))
            .await
            .unwrap();
        assert!(
            d["files"]
                .as_array()
                .unwrap()
                .iter()
                .any(|f| f["path"] == "notes.md" && f["status"] == "added"),
            "{d}"
        );
        assert!(d["patch"].as_str().unwrap().contains("+# Notes"), "{d}");
        let e = h
            .worktree(&caller, &wt_args("merge", child, None))
            .await
            .unwrap_err()
            .to_string();
        assert!(e.contains("uncommitted"), "{e}");
        let c = h
            .worktree(&caller, &wt_args("commit", child, Some("Add notes")))
            .await
            .unwrap();
        let sha = c["sha"].as_str().unwrap().to_string();
        let committed = wt_event(&seen, "thread://worktree", child, Some("commit")).await;
        assert_eq!(
            (committed["added"].clone(), committed["removed"].clone()),
            (json!(1), json!(0))
        );
        let m = h
            .worktree(&caller, &wt_args("merge", child, None))
            .await
            .unwrap();
        assert_eq!(m["outcome"], "fast_forward", "{m}");
        assert_eq!(m["removed"], true, "{m}");
        assert_eq!(m["gates"][0]["name"], "Notes", "{m}");
        assert_eq!(m["gates"][0]["outcome"], "pass", "{m}");
        assert_eq!(wt_git(&project, &["rev-parse", "main"]), sha);
        assert!(project.join("notes.md").is_file());
        assert_eq!(wt_git(&project, &["status", "--porcelain"]), "");
        assert!(!work.exists(), "the merged worktree is removed");
        assert_eq!(wt_git(&project, &["branch", "--list", "seq/*"]), "");
        let merged = wt_event(&seen, "thread://worktree", child, Some("merge")).await;
        assert_eq!(merged["outcome"], "fast_forward", "{merged}");
        assert!(merged.get("path").is_none(), "gone: no folder {merged}");
        let row = live.store.lock().unwrap().thread(child).unwrap().unwrap();
        assert_eq!(
            row.worktree, None,
            "the merged thread's row has no worktree"
        );
        // The gate's run is in the project's gate history.
        let runs = live.store.lock().unwrap().gate_runs(&key, 5).unwrap();
        assert!(
            runs.iter()
                .any(|r| r.source == "worktree" && r.outcome == "pass" && r.gate_name == "Notes"),
            "{runs:?}"
        );
        // Only the lead's own side threads, and never from the depth cap.
        let e = h
            .worktree(&in_plain, &wt_args("diff", child, None))
            .await
            .unwrap_err()
            .to_string();
        assert!(e.contains("side thread"), "{e}");
        // A delegating lead is a registered run; one without a policy is refused.
        live.hub.set_run_mode("wt-lead", Mode::Auto);
        let deep = Caller {
            run_id: "wt-lead".into(),
            depth: seq_mcp::DEFAULT_MAX_DEPTH,
        };
        assert!(matches!(
            h.worktree(&deep, &wt_args("diff", child, None)).await,
            Err(HarnessError::DepthCap(_))
        ));
        let _ = std::fs::remove_dir_all(dir);
    }

    /// A finished writer's worktree and its `seq/<id>` branch are removed when it is clean and
    /// its branch is merged. A writer that wrote nothing has nothing to merge: its folder is gone from disk and from
    /// `git worktree list` when its thread ends, the lead's report carries no worktree, the UI hears `finish`, and its next
    /// turn would get a fresh one. A writer with uncommitted work keeps its worktree, and the report says why (`left`).
    #[cfg(any(windows, target_os = "linux"))]
    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn a_finished_writer_with_nothing_to_merge_has_its_worktree_removed_and_a_dirty_one_stays(
    ) {
        let dir = scratch("wt-finish");
        let project = wt_project(&dir);
        let app = live_app(&dir, vec![("codex", fake_bin("fake-codex"))]);
        let seen = wt_events(&app);
        let live = &app.live;
        let folder = project.to_string_lossy().into_owned();
        let lead = live
            .store
            .lock()
            .unwrap()
            .create_thread_as("lead", "codex", None, "chat", Some(&folder))
            .unwrap();
        live.runs.lock().unwrap().insert("wt-lead3".into(), lead);
        let h = AppHarness(live.clone());
        // A delegating lead is a registered run; one without a policy is refused.
        live.hub.set_run_mode("wt-lead3", Mode::Auto);
        let caller = Caller {
            run_id: "wt-lead3".into(),
            depth: 0,
        };
        let idle = wt_child(&h, &caller, DelegateArgs::new("codex", "just say hello")).await;
        let tid = idle.thread_id.unwrap();
        assert_eq!((idle.branch.as_deref(), idle.diff.as_deref()), (None, None));
        let made = wt_event(&seen, "thread://worktree", tid, Some("made")).await;
        let work = PathBuf::from(made["path"].as_str().unwrap());
        let fin = wt_event(&seen, "thread://worktree", tid, Some("finish")).await;
        assert_eq!(fin["branch"], format!("seq/{tid}"), "{fin}");
        assert!(fin.get("path").is_none(), "gone: no folder {fin}");
        assert!(!work.exists(), "{}", work.display());
        assert_eq!(wt_git(&project, &["branch", "--list", "seq/*"]), "");
        let listed = wt_git(&project, &["worktree", "list", "--porcelain"]);
        assert!(!listed.contains(&format!("seq/{tid}")), "{listed}");
        let report = live_report(&seen, tid).await;
        assert!(report.get("worktree").is_none(), "{report}");
        let row = live.store.lock().unwrap().thread(tid).unwrap().unwrap();
        assert_eq!(row.worktree, None);

        // Uncommitted work is never removed: the folder stays and the report says why.
        let dirty = wt_child(&h, &caller, DelegateArgs::new("codex", "save notes")).await;
        let d = dirty.thread_id.unwrap();
        let report = live_report(&seen, d).await;
        let left = report["worktree"]["left"].as_str().unwrap_or_default();
        assert!(
            left.contains("notes.md") && left.contains("uncommitted"),
            "{report}"
        );
        let (kept, _) = live
            .store
            .lock()
            .unwrap()
            .thread_worktree(d)
            .unwrap()
            .expect("still recorded");
        assert!(PathBuf::from(kept).join("notes.md").is_file());
        let listed = wt_git(&project, &["worktree", "list", "--porcelain"]);
        assert!(listed.contains(&format!("seq/{d}")), "{listed}");
        let _ = std::fs::remove_dir_all(dir);
    }

    /// A reader shares its lead's folder (no worktree, nothing to merge). Two writers that change the same lines: the
    /// first merges, the second reports the conflict and leaves main clean, and the lead discards it. A merged writer's
    /// next turn gets a fresh worktree from the new main.
    #[cfg(any(windows, target_os = "linux"))]
    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn a_reader_shares_the_folder_and_a_second_writer_on_the_same_lines_conflicts() {
        let dir = scratch("wt-two");
        let project = wt_project(&dir);
        let app = live_app(&dir, vec![("codex", fake_bin("fake-codex"))]);
        let seen = wt_events(&app);
        let live = &app.live;
        let folder = project.to_string_lossy().into_owned();
        let lead = live
            .store
            .lock()
            .unwrap()
            .create_thread_as("lead", "codex", None, "chat", Some(&folder))
            .unwrap();
        live.runs.lock().unwrap().insert("wt-lead2".into(), lead);
        let h = AppHarness(live.clone());
        // A delegating lead is a registered run; one without a policy is refused.
        live.hub.set_run_mode("wt-lead2", Mode::Auto);
        let caller = Caller {
            run_id: "wt-lead2".into(),
            depth: 0,
        };
        let reader = wt_child(
            &h,
            &caller,
            DelegateArgs {
                readonly: true,
                ..DelegateArgs::new("codex", "save notes")
            },
        )
        .await;
        assert_eq!(
            (reader.branch.as_deref(), reader.diff.as_deref()),
            (None, None)
        );
        let rt = reader.thread_id.unwrap();
        assert_eq!(
            live.store.lock().unwrap().thread_worktree(rt).unwrap(),
            None
        );
        let spawned = wt_event(&seen, "thread://spawned", rt, None).await;
        assert!(
            spawned.get("worktree").is_none(),
            "a reader has none: {spawned}"
        );
        let report = live_report(&seen, rt).await;
        assert!(report.get("worktree").is_none(), "{report}");
        assert!(
            project.join("notes.md").is_file(),
            "the reader ran in the lead's folder"
        );
        std::fs::remove_file(project.join("notes.md")).unwrap();

        let a = wt_child(&h, &caller, DelegateArgs::new("codex", "save notes")).await;
        let b = wt_child(&h, &caller, DelegateArgs::new("codex", "save notes")).await;
        let (a, b) = (a.thread_id.unwrap(), b.thread_id.unwrap());
        assert_ne!(a, b);
        let b_dir = PathBuf::from(
            live.store
                .lock()
                .unwrap()
                .thread_worktree(b)
                .unwrap()
                .unwrap()
                .0,
        );
        h.worktree(&caller, &wt_args("commit", a, Some("Notes from a")))
            .await
            .unwrap();
        let m = h
            .worktree(&caller, &wt_args("merge", a, None))
            .await
            .unwrap();
        assert_eq!(m["outcome"], "fast_forward", "{m}");
        let main = wt_git(&project, &["rev-parse", "main"]);
        // The same line, differently.
        std::fs::write(b_dir.join("notes.md"), "# Other notes\n").unwrap();
        h.worktree(&caller, &wt_args("commit", b, Some("Notes from b")))
            .await
            .unwrap();
        let m = h
            .worktree(&caller, &wt_args("merge", b, None))
            .await
            .unwrap();
        assert_eq!(m["outcome"], "conflict", "{m}");
        assert_eq!(m["conflicts"], json!(["notes.md"]), "{m}");
        assert!(m.get("removed").is_none(), "{m}");
        assert_eq!(wt_git(&project, &["rev-parse", "main"]), main);
        assert_eq!(wt_git(&project, &["status", "--porcelain"]), "");
        assert_eq!(
            std::fs::read_to_string(project.join("notes.md")).unwrap(),
            "# Notes\n"
        );
        // The model's discard never drops uncommitted work; the person's (`worktree_discard` with force) does.
        std::fs::write(b_dir.join("scratch.md"), "x\n").unwrap();
        let e = h
            .worktree(&caller, &wt_args("discard", b, None))
            .await
            .unwrap_err()
            .to_string();
        assert!(e.contains("uncommitted") && e.contains("scratch.md"), "{e}");
        assert!(b_dir.join("scratch.md").is_file());
        let gone = live.worktree_action(b, "discard", None, true, 0).unwrap();
        assert_eq!(gone["discarded"], true, "{gone}");
        let dropped = wt_event(&seen, "thread://worktree", b, Some("discard")).await;
        assert!(dropped.get("path").is_none(), "{dropped}");
        assert!(!b_dir.exists());
        // A merged writer's next turn: a fresh worktree from the recorded checkout, at the new main.
        let again = live
            .turn_worktree(a)
            .await
            .unwrap()
            .expect("a worktree again");
        assert!(again.join("notes.md").is_file());
        assert_eq!(wt_git(&again, &["rev-parse", "HEAD"]), main);
        assert_eq!(wt_git(&project, &["status", "--porcelain"]), "");
        assert_eq!(
            live.turn_worktree(lead).await.unwrap(),
            None,
            "the lead has none"
        );
        let _ = std::fs::remove_dir_all(dir);
    }

    /// Security review of ticket 134 (item 2) and the ticket 80 decision ("unattended runs are blocked"): a memory read
    /// follows the chat-read run classes. The person's own seat and a bot's run read (logged); a routine, a walk-away
    /// brief, a peer's run and a run with no permission policy are refused, by every read path, and get nothing.
    /// Before: they read the chat's, project's and global notes, only logged.
    #[cfg(any(windows, target_os = "linux"))]
    #[tokio::test]
    async fn memory_reads_are_refused_to_routines_briefs_peers_and_runs_with_no_policy() {
        let dir = scratch("memread-run-class");
        let app = live_app(&dir, vec![]);
        let live = &app.live;
        let t = live
            .store
            .lock()
            .unwrap()
            .create_thread("Chat", "claude", None)
            .unwrap();
        for run in [
            "mr-mine",
            "mr-bot",
            "mr-night",
            "mr-brief",
            "mr-peer",
            "mr-nobody",
        ] {
            live.runs.lock().unwrap().insert(run.into(), t);
        }
        live.hub.set_run_mode("mr-mine", Mode::Ask);
        live.hub.set_run_declining("mr-bot", Mode::Auto);
        live.hub.set_run_unattended("mr-night");
        live.hub
            .set_run_held_with_mode("mr-brief", 1_000, Mode::Auto);
        live.hub.set_run_peer("mr-peer", Mode::Auto);
        let h = AppHarness(live.clone());
        let at = |run: &str| Caller {
            run_id: run.into(),
            depth: 0,
        };
        h.memory_write(&at("mr-mine"), mem_entry("deploy", None))
            .await
            .unwrap();
        for run in ["mr-mine", "mr-bot"] {
            let found = h.memory_read(&at(run), "deploy", 10).await.unwrap();
            assert_eq!(found.len(), 1, "{run}: {found:?}");
        }
        for run in ["mr-night", "mr-brief", "mr-peer", "mr-nobody"] {
            let plain = h.memory_read(&at(run), "deploy", 10).await;
            assert!(plain.is_err(), "{run}: {plain:?}");
            for scope in [None, Some("workspace")] {
                let r = h.memory_read_scoped(&at(run), "deploy", scope, 10).await;
                let err = r.expect_err(run).to_string();
                assert!(
                    err.contains(seq_mcp::MEMORY_REFUSED),
                    "{run} {scope:?}: {err}"
                );
            }
        }
        let _ = std::fs::remove_dir_all(dir);
    }

    /// Friend memory: the person's own Pilot answering a friend may search the person's brain when
    /// it calls the tool, and finds what the person wrote; the same friend's run with no Pilot, with a Pilot this person
    /// never saved, as a bot, from the person's paired computer, or the Pilot's own routine (no friend asked) finds nothing. Nothing reaches the friend's turn
    /// unasked: `reads_memory` stays closed to every peer run, the Pilot's included.
    #[tokio::test]
    async fn a_pilot_answering_a_friend_may_search_the_persons_brain_and_nothing_else_may() {
        let dir = scratch("memread-pilot-friend");
        let app = live_app(&dir, vec![]);
        let live = &app.live;
        let t = {
            let s = live.store.lock().unwrap();
            let rex =
                serde_json::from_value(json!({"id": "rex", "name": "Rex", "agent": "claude"}))
                    .unwrap();
            s.put_teammate(&rex).unwrap();
            s.create_thread("Chat with Ben", "claude", None).unwrap()
        };
        let runs = [
            "pf-mine",
            "pf-rex",
            "pf-bare",
            "pf-ghost",
            "pf-bot",
            "pf-device",
            "pf-night",
        ];
        for run in runs {
            live.runs.lock().unwrap().insert(run.into(), t);
        }
        live.hub.set_run_mode("pf-mine", Mode::Ask);
        for run in ["pf-rex", "pf-bare", "pf-ghost", "pf-bot"] {
            live.hub.set_run_peer(run, Mode::Auto);
        }
        live.hub
            .set_run_device("pf-device", Mode::Auto, 1_000, None);
        live.hub.set_run_unattended("pf-night");
        let bind = |run: &str, mate: &str| {
            let m = crate::teammates::MateRun {
                teammate: mate.into(),
                project: None,
                chat: Some(t),
            };
            crate::teammates::bind_run(run, m);
        };
        bind("pf-rex", "rex");
        bind("pf-ghost", "ghost");
        bind("pf-bot", "bot:helper");
        bind("pf-device", "rex");
        bind("pf-night", "rex");
        let h = AppHarness(live.clone());
        let at = |run: &str| Caller {
            run_id: run.into(),
            depth: 0,
        };
        h.memory_write(&at("pf-mine"), mem_entry("deploy", None))
            .await
            .unwrap();
        let found = h.memory_read(&at("pf-rex"), "deploy", 10).await.unwrap();
        assert_eq!(found.len(), 1, "{found:?}");
        assert!(
            !reads_memory(&live.hub, "pf-rex"),
            "nothing is put in a friend's turn unasked"
        );
        for run in ["pf-bare", "pf-ghost", "pf-bot", "pf-device", "pf-night"] {
            let r = h.memory_read(&at(run), "deploy", 10).await;
            let err = r.expect_err(run).to_string();
            assert!(err.contains(seq_mcp::MEMORY_REFUSED), "{run}: {err}");
        }
        for run in runs {
            crate::teammates::unbind_run(run);
        }
        let _ = std::fs::remove_dir_all(dir);
    }

    /// Repeated memory searches are asked once. A Pilot that searches memory again with
    /// the same words in the same run gets the same answer with no second search or request row; a write in between
    /// makes the next search read the store again.
    #[tokio::test]
    async fn a_repeated_memory_search_in_one_run_is_asked_once() {
        let dir = scratch("memread-repeat");
        let app = live_app(&dir, vec![]);
        let live = &app.live;
        let t = live
            .store
            .lock()
            .unwrap()
            .create_thread("Chat", "claude", None)
            .unwrap();
        live.runs.lock().unwrap().insert("rp-mine".into(), t);
        live.hub.set_run_mode("rp-mine", Mode::Ask);
        let h = AppHarness(live.clone());
        let at = Caller {
            run_id: "rp-mine".into(),
            depth: 0,
        };
        h.memory_write(&at, mem_entry("deploy", None))
            .await
            .unwrap();
        let searches = || {
            let s = live.store.lock().unwrap();
            let all = s.mem_requests(50).unwrap();
            all.iter().filter(|r| r.via == "search").count()
        };
        let a = h.memory_read(&at, "deploy", 10).await.unwrap();
        let b = h.memory_read(&at, "Deploy ", 10).await.unwrap();
        assert_eq!(a, b);
        assert_eq!(searches(), 1, "the repeat was not asked again");
        h.memory_write(&at, mem_entry("deploy rollback", None))
            .await
            .unwrap();
        let c = h.memory_read(&at, "deploy", 10).await.unwrap();
        assert_eq!(searches(), 2, "after a write the store is read again");
        assert_eq!(c.len(), 2, "{c:?}");
        let _ = std::fs::remove_dir_all(dir);
    }

    /// A harness memory entry for the memory tests below.
    fn mem_entry(key: &str, project: Option<&str>) -> MemoryEntry {
        MemoryEntry {
            // A flat scope keeps these tests on the project-note path; "workspace" is the shared
            // brain now (`mem_entries`), refused with no linked workspace.
            scope: "agent".into(),
            key: key.into(),
            body: format!("{key} notes"),
            project: project.map(str::to_string),
            aliases: None,
        }
    }

    /// Factory ticket 6 (plan slice 6.3): an agent's `memory_write` files its note in the calling thread's own project
    /// and chat. Naming another project used to win, so a run in Alpha could write into Beta's memory (and a run in a
    /// chat with no folder into any project's); now it is refused and nothing is written. Its own project, in any
    /// spelling, or none files the note under the thread's project, chat and thread.
    #[cfg(any(windows, target_os = "linux"))]
    #[tokio::test]
    async fn an_agent_s_memory_write_stays_in_its_own_thread_s_project() {
        use sequence_core::memlayers::Layer;
        let dir = scratch("memwrite-own-project");
        let app = live_app(&dir, vec![]);
        let live = &app.live;
        let (alpha, beta) = ("/w/alpha", "/w/beta");
        let (ta, tc) = {
            let s = live.store.lock().unwrap();
            (
                s.create_thread_as("Alpha", "claude", None, "chat", Some(alpha))
                    .unwrap(),
                s.create_thread("No folder", "claude", None).unwrap(),
            )
        };
        live.runs.lock().unwrap().insert("mw-alpha".into(), ta);
        live.runs.lock().unwrap().insert("mw-chat".into(), tc);
        let h = AppHarness(live.clone());
        let at = |run: &str| Caller {
            run_id: run.into(),
            depth: 0,
        };
        for (run, key) in [("mw-alpha", "deploy"), ("mw-chat", "venue")] {
            let e = h
                .memory_write(&at(run), mem_entry(key, Some(beta)))
                .await
                .expect_err("another project's memory is not this thread's to write")
                .to_string();
            assert!(e.contains("own project"), "{e}");
        }
        // An agent's note is an entry of the layered store now (`mem_remember_scoped`), not a chat note.
        let entries = || live.store.lock().unwrap().mem_export().unwrap().entries;
        assert!(entries().is_empty(), "nothing written anywhere");
        h.memory_write(&at("mw-alpha"), mem_entry("deploy", Some("/w/alpha/")))
            .await
            .unwrap();
        h.memory_write(&at("mw-alpha"), mem_entry("build", None))
            .await
            .unwrap();
        h.memory_write(&at("mw-chat"), mem_entry("venue", None))
            .await
            .unwrap();
        let notes = entries();
        // Where a note was filed: its layer and that layer's key, and the thread it came from.
        let place = |topic: &str| {
            let m = notes.iter().find(|m| m.topic == topic).unwrap();
            (m.layer, m.key.clone(), m.origin.reference.clone())
        };
        let (layer, alpha_key, from) = place("deploy");
        assert_eq!(
            (layer, from.as_str()),
            (Layer::Project, ta.to_string().as_str()),
            "its own project, its own spelling"
        );
        assert_eq!(
            place("build"),
            (Layer::Project, alpha_key.clone(), ta.to_string()),
            "no project named: the thread's own"
        );
        let (layer, chat_key, from) = place("venue");
        assert_eq!((layer, from), (Layer::Chat, tc.to_string()));
        assert_ne!(
            chat_key, alpha_key,
            "a chat with no folder files in its chat, not in Alpha"
        );
        assert_eq!(notes.len(), 3);
        let _ = std::fs::remove_dir_all(dir);
    }

    /// Nightly ticket 25: the app harness's `memory_write` redacts the body before it is stored (obviously fake values).
    #[cfg(any(windows, target_os = "linux"))]
    #[tokio::test]
    async fn an_agent_s_memory_write_is_stored_redacted() {
        let dir = scratch("memwrite-redacted");
        let app = live_app(&dir, vec![]);
        let live = &app.live;
        let t = live
            .store
            .lock()
            .unwrap()
            .create_thread("Chat", "claude", None)
            .unwrap();
        live.runs.lock().unwrap().insert("mw-redact".into(), t);
        let h = AppHarness(live.clone());
        let mut e = mem_entry("deploy", None);
        e.body =
            "deploy uses sk-FAKEFAKEFAKEFAKEFAKEFAKEFAKEFAKEFAKE0123 and DB_PASSWORD=hunter2fake"
                .into();
        let caller = Caller {
            run_id: "mw-redact".into(),
            depth: 0,
        };
        h.memory_write(&caller, e).await.unwrap();
        let notes = live.store.lock().unwrap().mem_export().unwrap().entries;
        assert_eq!(notes.len(), 1, "{notes:?}");
        let body = &notes[0].text;
        assert!(
            !body.contains("sk-FAKE") && !body.contains("hunter2fake"),
            "{body}"
        );
        assert!(body.starts_with("deploy uses [redacted]"), "{body}");
        let _ = std::fs::remove_dir_all(dir);
    }

    /// Ticket 60: the app harness's `memory_write` stores the aliases an agent gave (redacted, never returned by a read),
    /// and a search by one of them finds the note.
    #[cfg(any(windows, target_os = "linux"))]
    #[tokio::test]
    async fn an_agent_s_memory_write_stores_its_aliases_redacted_and_a_search_finds_by_them() {
        let dir = scratch("memwrite-aliases");
        let app = live_app(&dir, vec![]);
        let live = &app.live;
        let t = live
            .store
            .lock()
            .unwrap()
            .create_thread("Chat", "claude", None)
            .unwrap();
        live.runs.lock().unwrap().insert("mw-alias".into(), t);
        live.hub.set_run_mode("mw-alias", Mode::Ask);
        let h = AppHarness(live.clone());
        let mut e = mem_entry("deploy", None);
        e.body = "Production goes out through Vercel.".into();
        e.aliases = Some("ship publish DB_PASSWORD=hunter2fake".into());
        let caller = Caller {
            run_id: "mw-alias".into(),
            depth: 0,
        };
        h.memory_write(&caller, e).await.unwrap();
        let found = h.memory_read(&caller, "publish", 10).await.unwrap();
        assert_eq!(found.len(), 1, "{found:?}");
        assert_eq!(found[0].aliases, None);
        let notes = live.store.lock().unwrap().mem_export().unwrap().entries;
        let stored = &notes.iter().find(|m| m.topic == "deploy").unwrap().aliases;
        assert!(!stored.contains("hunter2fake"), "{stored}");
        assert!(stored.starts_with("ship publish"), "{stored}");
        let _ = std::fs::remove_dir_all(dir);
    }

    /// Lane-e ticket 202: `memory_read_scoped` pushes the scope into the store query, so the answer is bm25-ranked
    /// within the scope and the limit applies after filtering. The old read fetched the top `limit x 10` of every
    /// scope and then filtered: when another scope's notes outranked the asked scope's past that cutoff, the scoped
    /// read came back empty although the scope had matches. Built on every platform (no `live_app`: its fakes are
    /// Windows/Linux-only, and this test needs none).
    #[tokio::test]
    async fn a_scoped_memory_read_is_ranked_within_its_scope() {
        let dir = scratch("memread-scoped");
        let (hub, _asks) = ApprovalHub::new(Mode::Auto);
        let live = Live::new_in(
            Arc::new(Mutex::new(Store::memory_db().unwrap())),
            hub,
            Arc::new(sequence_core::runs::RunRegistry::default()),
            dir.join("approvals.sock"),
            dir.join("seqd-not-built"),
            Arc::new(crate::NoEvents),
            dir.join("data"),
            dir.join("home"),
            Box::new(Vec::new),
        );
        let t = live
            .store
            .lock()
            .unwrap()
            .create_thread("Chat", "claude", None)
            .unwrap();
        live.runs.lock().unwrap().insert("ms-read".into(), t);
        live.hub.set_run_mode("ms-read", Mode::Ask);
        let h = AppHarness(live.clone());
        let caller = Caller {
            run_id: "ms-read".into(),
            depth: 0,
        };
        // 105 agent notes match both query words; 5 personal notes match only "deploy", so every agent note
        // outranks every personal note. limit 3 asks for more than the post-filter cutoff of the unscoped top-100.
        // Changed contract (ticket 1556): the engine dedupes identical texts into one entry, so the notes' bodies
        // differ.
        for i in 0..105 {
            let mut e = mem_entry(&format!("w{i}"), None);
            e.body = format!("deploy alpha rollout notes {i}");
            h.memory_write(&caller, e).await.unwrap();
        }
        for i in 0..5 {
            let mut e = mem_entry(&format!("t{i}"), None);
            e.scope = "personal".into();
            e.body = format!("deploy notes {i}");
            h.memory_write(&caller, e).await.unwrap();
        }
        let found = h
            .memory_read_scoped(&caller, "deploy alpha", Some("personal"), 3)
            .await
            .unwrap();
        assert_eq!(found.len(), 3, "{found:?}");
        assert!(found.iter().all(|m| m.scope == "personal"), "{found:?}");
        // The same scope with room for all five returns all five, best first.
        let all = h
            .memory_read_scoped(&caller, "deploy alpha", Some("personal"), 10)
            .await
            .unwrap();
        assert_eq!(all.len(), 5, "{all:?}");
        let _ = std::fs::remove_dir_all(dir);
    }

    /// Factory ticket 6 (plan slice 6.4): an agent's `memory_read` reads as its thread's project and chat, by the rule
    /// a turn's automatic recall uses. It named only the project, so a note of the agent's own chat was given to its
    /// turns but not found by its own search. Chat 7 and its side thread find chat 7's note; chat 8 never does.
    #[cfg(any(windows, target_os = "linux"))]
    #[tokio::test]
    async fn an_agent_s_memory_read_finds_its_own_chat_s_notes_and_never_another_chat_s() {
        let dir = scratch("memread-own-chat");
        let app = live_app(&dir, vec![]);
        let live = &app.live;
        let (c7, side, c8) = {
            let s = live.store.lock().unwrap();
            let c7 = s.create_thread("Chat 7", "claude", None).unwrap();
            let side = s.create_thread("Side of 7", "codex", Some(c7)).unwrap();
            (c7, side, s.create_thread("Chat 8", "claude", None).unwrap())
        };
        for (run, t) in [("mr-7", c7), ("mr-side", side), ("mr-8", c8)] {
            live.runs.lock().unwrap().insert(run.into(), t);
            live.hub.set_run_mode(run, Mode::Ask);
        }
        let h = AppHarness(live.clone());
        let at = |run: &str| Caller {
            run_id: run.into(),
            depth: 0,
        };
        h.memory_write(&at("mr-7"), mem_entry("launch", None))
            .await
            .unwrap();
        h.memory_write(&at("mr-8"), mem_entry("venue", None))
            .await
            .unwrap();
        let read = |run: &'static str, q: &'static str| {
            let (h, at) = (&h, &at);
            async move {
                let mut keys: Vec<String> = h
                    .memory_read(&at(run), q, 20)
                    .await
                    .unwrap()
                    .into_iter()
                    .map(|e| e.key)
                    .collect();
                keys.sort();
                keys
            }
        };
        assert_eq!(read("mr-7", "").await, ["launch"]);
        assert_eq!(read("mr-7", "launch").await, ["launch"]);
        assert_eq!(
            read("mr-side", "launch").await,
            ["launch"],
            "a side thread reads as its chat"
        );
        assert_eq!(read("mr-8", "").await, ["venue"]);
        assert!(
            read("mr-8", "launch").await.is_empty(),
            "never another chat's note"
        );
        let _ = std::fs::remove_dir_all(dir);
    }

    /// Setup approval trace: a Skip chat with an Ask reviewer and a plain builder. The reviewer's write prompts, the builder's
    /// does not, and the flag-free path (no setup mode) leaves the chat's mode as it was.
    #[tokio::test]
    async fn a_skip_chat_with_an_ask_reviewer_prompts_for_the_reviewer_and_not_the_builder() {
        let (hub, mut asks) = ApprovalHub::new(Mode::Skip);
        for r in ["reviewer", "builder", "loose"] {
            hub.set_run_mode(r, Mode::Skip);
        }
        clamp_to_setup(&hub, "reviewer", Some(Mode::Ask));
        clamp_to_setup(&hub, "builder", None);
        // A setup can never loosen the chat.
        hub.set_run_mode("loose", Mode::Ask);
        clamp_to_setup(&hub, "loose", Some(Mode::Skip));
        assert_eq!(hub.run_mode("reviewer"), Mode::Ask);
        assert_eq!(hub.run_mode("builder"), Mode::Skip);
        assert_eq!(hub.run_mode("loose"), Mode::Ask);
        let call = json!({"command": "touch note.txt"});
        let h = hub.clone();
        let c = call.clone();
        let rev = tokio::spawn(async move { h.request("reviewer", "Bash", c).await });
        let q = tokio::time::timeout(std::time::Duration::from_secs(5), asks.recv())
            .await
            .expect("the Ask reviewer did not prompt")
            .unwrap();
        hub.respond(&q.id, Decision::Deny);
        assert_eq!(rev.await.unwrap(), Decision::Deny);
        let built = tokio::time::timeout(
            std::time::Duration::from_secs(5),
            hub.request("builder", "Bash", call),
        )
        .await
        .expect("the Skip builder prompted");
        assert_eq!(built, Decision::Allow);
        // Contract changed by the security review (S6): an unattended run is lowered to its setup's mode too, and stays
        // unattended.
        hub.set_run_held_with_mode("held", 10, Mode::Auto);
        clamp_to_setup(&hub, "held", Some(Mode::Ask));
        assert!(hub.is_unattended("held"));
        assert_eq!(hub.run_mode("held"), Mode::Ask);
    }

    /// Slice B wired: a Pilot's run obeys its profile through the shell's own turn start (`start_turn`, fake CLIs). In
    /// Skip a read only Pilot's Edit is refused without a question and its file is unchanged; a plain Pilot's Edit, push,
    /// publish and merge all run with no question. Changed contract (full autonomy never asks): the publish guardrail
    /// and the Pilot's own merge word used to ask in Skip; they stay saved and do not apply. A read only Pilot on Codex
    /// starts in Codex's read-only sandbox.
    #[cfg(any(windows, target_os = "linux"))]
    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn a_pilots_run_obeys_its_profile_through_the_shell() {
        let dir = scratch("pilot-profile");
        let project = dir.join("project");
        std::fs::create_dir_all(&project).unwrap();
        let asks = dir.join("asks.json");
        let calls = json!([
            ["Edit", { "file_path": "{ROOT}/notes.md", "content": "new\n" }],
            ["Bash", { "command": "npm publish" }],
            ["Bash", { "command": "git merge feature" }],
            ["Bash", { "command": "git push origin HEAD" }],
        ]);
        std::fs::write(&asks, calls.to_string()).unwrap();
        let claude = fake_with_env(
            &dir,
            "fake-claude",
            &[("FAKE_ASKS_FILE", asks.to_string_lossy().into_owned())],
        );
        let start = dir.join("codex-start.json");
        let codex = fake_with_env(
            &dir,
            "fake-codex",
            &[("FAKE_CODEX_START", start.to_string_lossy().into_owned())],
        );
        let TestApp {
            live,
            _asks: mut questions,
            ..
        } = live_app(&dir, vec![("claude", claude), ("codex", codex)]);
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
        // Every question is recorded and answered no, so a run never waits on one.
        let asked: Arc<Mutex<Vec<String>>> = Arc::default();
        let (log, hub) = (asked.clone(), live.hub.clone());
        tokio::spawn(async move {
            while let Some(q) = questions.recv().await {
                log.lock()
                    .unwrap()
                    .push(format!("{} {}", q.run_id, q.input));
                hub.respond(&q.id, sequence_core::approval::Decision::Deny);
            }
        });
        {
            let s = live.store.lock().unwrap();
            for (id, agent) in [("scout", "claude"), ("ada", "claude"), ("iris", "codex")] {
                let t: sequence_core::teammates::Teammate =
                    serde_json::from_value(json!({ "id": id, "name": id, "agent": agent }))
                        .unwrap();
                s.put_teammate(&t).unwrap();
            }
            for id in ["scout", "iris"] {
                s.pilot_set(id, &json!({ "permission": "read_only" }))
                    .unwrap();
            }
            // B15: nothing asks by default; the person's publish guardrail and Ada's own merge word do.
            s.set_guardrails(vec!["publish".into()]).unwrap();
            s.pilot_set("ada", &json!({ "ask_before": ["merge"] }))
                .unwrap();
        }
        let turn = |id: &'static str| {
            let (api, folder) = (api.clone(), project.to_string_lossy().into_owned());
            async move {
                std::fs::write(project_file(&folder), "old\n").unwrap();
                let thread = api
                    .store
                    .lock()
                    .unwrap()
                    .create_thread_as(id, "claude", None, "chat", Some(&folder))
                    .unwrap();
                let (tx, rx) = oneshot::channel();
                let t = crate::Turn {
                    thread_id: thread,
                    prompt: "tidy the notes".into(),
                    agent: "claude".into(),
                    mode: Mode::Skip,
                    model: None,
                    effort: None,
                    project: Some(folder.clone()),
                    unattended: false,
                    role: None,
                    peer: false,
                    device: false,
                    teammate: Some(id.into()),
                    class: seq_usage::RunClass::ChatTurn,
                };
                crate::start_turn(
                    &api,
                    t,
                    Arc::new(|_| true),
                    Some(Box::new(move |o| {
                        let _ = tx.send(o);
                    })),
                )
                .await
                .unwrap();
                tokio::time::timeout(std::time::Duration::from_secs(60), rx)
                    .await
                    .expect("the turn ended")
                    .unwrap();
                let said: Vec<String> = api
                    .store
                    .lock()
                    .unwrap()
                    .messages(thread, 0, 200)
                    .unwrap()
                    .into_iter()
                    .map(|m| m.body)
                    .collect();
                (
                    said.join("\n"),
                    std::fs::read_to_string(project_file(&folder)).unwrap(),
                )
            }
        };
        fn project_file(folder: &str) -> PathBuf {
            std::path::Path::new(folder).join("notes.md")
        }
        let (said, notes) = turn("scout").await;
        assert_eq!(notes, "old\n", "a read only Pilot wrote: {said}");
        assert!(said.contains("call 0 Edit: deny"), "{said}");
        assert!(
            said.contains(sequence_core::approval::READ_ONLY_PILOT),
            "{said}"
        );
        assert!(
            !asked.lock().unwrap().iter().any(|q| q.contains("notes.md")),
            "refused, never asked: {:?}",
            asked.lock().unwrap()
        );
        let (said, notes) = turn("ada").await;
        assert_eq!(notes, "new\n", "Skip runs a plain Pilot's edit: {said}");
        let seen = asked.lock().unwrap().clone();
        assert!(seen.is_empty(), "full autonomy asks nothing: {seen:?}");
        assert!(
            said.contains("call 1 Bash: allow"),
            "the publish ran: {said}"
        );
        assert!(said.contains("call 2 Bash: allow"), "the merge ran: {said}");
        assert!(said.contains("call 3 Bash: allow"), "the push ran: {said}");
        // A read only Pilot on Codex: its thread starts in the read-only sandbox.
        let _ = turn("iris").await;
        let started: Value =
            crate::json_from_str(&std::fs::read_to_string(&start).unwrap()).unwrap();
        assert_eq!(started["sandbox"], "read-only", "{started}");
        let _ = std::fs::remove_dir_all(dir);
    }

    /// Lane p7 at the seams the run path calls: `workspace_policy_of` reads the policy of the thread's own workspace
    /// (the trigger's placement), pinning it caps a Skip run at the policy's highest_mode, and it names the agent it
    /// bars. A thread whose workspace has no policy pins and bars nothing.
    #[test]
    fn workspace_policy_of_reads_the_threads_workspace() {
        use sequence_core::workspace_policy::WorkspacePolicy;
        use sequence_core::workspaces::LinkKind;
        let s = Store::memory_db().unwrap();
        let ws = s.create_workspace("Team", "ana").unwrap().id;
        s.workspace_link(&ws, "ana", LinkKind::Project, "/repo")
            .unwrap();
        let t = s
            .create_thread_as("t", "claude", None, "chat", Some("/repo"))
            .unwrap();
        let bare = s
            .create_thread_as("b", "claude", None, "chat", None)
            .unwrap();
        assert!(workspace_policy_of(&s, t).is_none(), "no policy set");
        let p = WorkspacePolicy {
            highest_mode: Mode::Ask,
            allowed_agents: Some(vec!["codex".into()]),
            ..Default::default()
        };
        s.set_workspace_policy(&ws, "ana", &p).unwrap();
        assert_eq!(workspace_policy_of(&s, t).unwrap().highest_mode, Mode::Ask);
        assert!(
            workspace_policy_of(&s, bare).is_none(),
            "Personal's admins set none"
        );
        let (hub, _asks) = ApprovalHub::new(Mode::Auto);
        hub.set_run_mode("r", Mode::Skip);
        if let Some(p) = workspace_policy_of(&s, t) {
            assert!(p.agent_denial("claude").is_some(), "not in the list");
            assert!(p.agent_denial("codex").is_none(), "in the list");
            hub.set_run_workspace_policy("r", &p);
        }
        assert_eq!(hub.run_mode("r"), Mode::Ask, "the pin caps Skip at Ask");
    }

    /// A workspace's limits bind every run started beside a chat, whoever started it (rules map,
    /// Nov 20 2026): a session opened in the person's Skip, a routine held in Skip and a side
    /// thread judged like a lead that was never capped all end at the workspace's Ask, and an
    /// agent the workspace does not list never gets a thread. A chat in no limited workspace
    /// keeps its Skip and starts any agent (negative control).
    #[tokio::test]
    async fn a_side_run_in_a_limited_workspace_is_capped_and_a_barred_agent_never_starts() {
        use sequence_core::workspace_policy::WorkspacePolicy;
        use sequence_core::workspaces::LinkKind;
        let dir = scratch("side-limits");
        let project = dir.join("project");
        std::fs::create_dir_all(&project).unwrap();
        let folder = project.to_string_lossy().into_owned();
        let app = live_app(
            &dir,
            vec![
                ("claude", fake_bin("fake-claude")),
                ("codex", fake_bin("fake-codex")),
            ],
        );
        let live = &app.live;
        let (lead, free) = {
            let s = live.store.lock().unwrap();
            let ws = s.create_workspace("Team", "ana").unwrap().id;
            s.workspace_link(&ws, "ana", LinkKind::Project, &folder)
                .unwrap();
            let p = WorkspacePolicy {
                highest_mode: Mode::Ask,
                allowed_agents: Some(vec!["claude".into()]),
                ..Default::default()
            };
            s.set_workspace_policy(&ws, "ana", &p).unwrap();
            (
                s.create_thread_as("lead", "claude", None, "chat", Some(&folder))
                    .unwrap(),
                s.create_thread_as("free", "claude", None, "chat", None)
                    .unwrap(),
            )
        };
        let side = |parent: i64, agent: &str, judge: Judge| SideSpawn {
            parent,
            agent: agent.into(),
            run: Default::default(),
            prompt: "look".into(),
            title: None,
            depth: 1,
            judge,
            teammate: None,
            capped: false,
        };
        let mode_of = |tid: i64| {
            let run = live.child_runs.lock().unwrap().get(&tid).cloned().unwrap();
            live.hub.run_mode(&run)
        };
        let made = || live.store.lock().unwrap().threads().unwrap().len();
        // A lead whose own run was never capped: its child still is, from the store's record.
        live.hub.set_run_mode("uncapped-lead", Mode::Skip);
        for (what, judge) in [
            ("a session in the person's Skip", Judge::Mode(Mode::Skip)),
            (
                "a routine held in Skip",
                Judge::Held {
                    hold_ms: 1000,
                    grant: None,
                    mode: Mode::Skip,
                },
            ),
            (
                "a side thread judged like its lead",
                Judge::Inherit("uncapped-lead".into()),
            ),
        ] {
            let (tid, _) = live.spawn_side(side(lead, "claude", judge)).unwrap();
            assert_eq!(mode_of(tid), Mode::Ask, "{what}");
        }
        let before = made();
        let no = live
            .spawn_side(side(lead, "codex", Judge::Mode(Mode::Auto)))
            .expect_err("codex is not on the workspace's list");
        assert!(
            no.contains("codex") && no.contains("policy"),
            "{no} names the agent and the policy"
        );
        assert_eq!(made(), before, "a barred agent gets no thread");
        let (tid, _) = live
            .spawn_side(side(free, "claude", Judge::Mode(Mode::Skip)))
            .unwrap();
        assert_eq!(mode_of(tid), Mode::Skip, "no workspace limit, no cap");
        assert!(
            live.spawn_side(side(free, "codex", Judge::Mode(Mode::Auto)))
                .is_ok(),
            "and any agent starts"
        );
        let _ = std::fs::remove_dir_all(dir);
    }

    /// A turn that runs out of usage never carries on with an agent the workspace bars: in a
    /// workspace that lists Claude only, a signed-in Gemini is no candidate; in a chat with no
    /// limited workspace the same Gemini is (positive control).
    #[test]
    fn failover_never_offers_an_agent_the_workspace_bars() {
        use sequence_core::workspace_policy::WorkspacePolicy;
        use sequence_core::workspaces::LinkKind;
        let dir = scratch("failover-limits");
        let accounts = seq_accounts::Accounts::open(dir.join("data"), dir.join("home")).unwrap();
        // Gemini has no status command: its login marker's existence is "signed in".
        let gemini = accounts.add("gemini", "G", None, false).unwrap();
        std::fs::create_dir_all(gemini.home.join(".gemini")).unwrap();
        std::fs::write(gemini.home.join(".gemini/oauth_creds.json"), "").unwrap();
        let app = live_app(
            &dir,
            vec![
                ("claude", fake_bin("fake-claude")),
                ("gemini", fake_bin("fake-acp")),
            ],
        );
        let live = &app.live;
        let (limited, free) = {
            let s = live.store.lock().unwrap();
            let ws = s.create_workspace("Team", "ana").unwrap().id;
            s.workspace_link(&ws, "ana", LinkKind::Project, "/repo")
                .unwrap();
            let p = WorkspacePolicy {
                allowed_agents: Some(vec!["claude".into()]),
                ..Default::default()
            };
            s.set_workspace_policy(&ws, "ana", &p).unwrap();
            (
                s.create_thread_as("t", "claude", None, "chat", Some("/repo"))
                    .unwrap(),
                s.create_thread_as("f", "claude", None, "chat", None)
                    .unwrap(),
            )
        };
        let names = |tid: i64| {
            live.failover_candidates("claude", tid)
                .into_iter()
                .map(|c| c.agent)
                .collect::<Vec<_>>()
        };
        assert_eq!(names(free), ["gemini"], "signed in, so it is offered");
        assert!(names(limited).is_empty(), "the workspace lists Claude only");
        let _ = std::fs::remove_dir_all(dir);
    }

    /// A folder's own policy binds its runs through `apply_project_policy` (project rules): an Ask
    /// ceiling caps a Skip run under it, and a folder with no record — or no folder at all — pins nothing.
    /// Changed contract (full autonomy never asks): an `ask_before` word used to hold its call in a run
    /// left at Skip; that run now runs it.
    #[tokio::test]
    async fn a_folders_own_policy_caps_and_holds_its_runs() {
        use sequence_core::project_policy::ProjectPolicy;
        let s = Store::memory_db().unwrap();
        s.set_project_policy(
            "C:/capped",
            &ProjectPolicy {
                highest_mode: Mode::Ask,
                ..Default::default()
            },
        )
        .unwrap();
        s.set_project_policy(
            "C:/publish",
            &ProjectPolicy {
                highest_mode: Mode::Skip,
                ask_before: vec!["publish".into()],
            },
        )
        .unwrap();
        let (hub, mut asks) = ApprovalHub::new(Mode::Skip);
        // The ceiling: a Skip run of the capped folder asks like an Ask run, under any folder spelling.
        hub.set_run_mode("cap", Mode::Skip);
        apply_project_policy(&hub, &s, "cap", Some(r"C:\capped\"));
        assert_eq!(
            hub.run_mode("cap"),
            Mode::Ask,
            "the folder's ceiling caps Skip"
        );
        // The word: a run left at Skip is on full autonomy and runs the word's call and another command.
        hub.set_run_mode("word", Mode::Skip);
        apply_project_policy(&hub, &s, "word", Some("C:/publish"));
        assert_eq!(
            hub.run_mode("word"),
            Mode::Skip,
            "a Skip ceiling caps nothing"
        );
        assert_eq!(
            hub.request("word", "Bash", json!({ "command": "npm publish" }))
                .await,
            Decision::Allow,
            "full autonomy runs the folder's publish word"
        );
        assert!(asks.try_recv().is_err(), "no card");
        assert_eq!(
            hub.request("word", "Bash", json!({ "command": "ls" }))
                .await,
            Decision::Allow
        );
        // No record and no folder pin nothing: each run stays at Skip and runs the same call.
        for (run, folder) in [("none", Some("C:/other")), ("nofolder", None)] {
            hub.set_run_mode(run, Mode::Skip);
            apply_project_policy(&hub, &s, run, folder);
            assert_eq!(
                hub.request(run, "Bash", json!({ "command": "npm publish" }))
                    .await,
                Decision::Allow,
                "{folder:?}"
            );
        }
    }

    /// Lane p7 wired to `start_turn`: a policy that caps the thread's workspace at Ask holds the turn's Skip mode to
    /// its questions; one that bars the turn's agent refuses the turn before a session starts, naming the agent in
    /// the thread. A thread outside any policy's workspace runs in the mode it was given.
    #[cfg(any(windows, target_os = "linux"))]
    #[tokio::test]
    async fn a_workspaces_policy_caps_and_bars_a_turn_through_the_shell() {
        use sequence_core::workspace_policy::WorkspacePolicy;
        use sequence_core::workspaces::LinkKind;
        let dir = scratch("ws-policy-turn");
        let project = dir.join("project");
        let open = dir.join("open");
        for p in [&project, &open] {
            std::fs::create_dir_all(p).unwrap();
            std::fs::write(p.join("notes.md"), "old\n").unwrap();
        }
        let asks = dir.join("asks.json");
        std::fs::write(
            &asks,
            json!([["Edit", { "file_path": "{ROOT}/notes.md", "content": "new\n" }]]).to_string(),
        )
        .unwrap();
        let claude = fake_with_env(
            &dir,
            "fake-claude",
            &[("FAKE_ASKS_FILE", asks.to_string_lossy().into_owned())],
        );
        let TestApp {
            live,
            _asks: mut questions,
            ..
        } = live_app(&dir, vec![("claude", claude)]);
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
        let asked: Arc<Mutex<Vec<String>>> = Arc::default();
        let (log, hub) = (asked.clone(), live.hub.clone());
        tokio::spawn(async move {
            while let Some(q) = questions.recv().await {
                log.lock().unwrap().push(q.input.to_string());
                hub.respond(&q.id, sequence_core::approval::Decision::Deny);
            }
        });
        let (folder, open_path) = (
            project.to_string_lossy().into_owned(),
            open.to_string_lossy().into_owned(),
        );
        let (inside, outside, ws) = {
            let s = live.store.lock().unwrap();
            let ws = s.create_workspace("Team", "ana").unwrap().id;
            s.workspace_link(&ws, "ana", LinkKind::Project, &folder)
                .unwrap();
            let a = s
                .create_thread_as("capped", "claude", None, "chat", Some(&folder))
                .unwrap();
            let b = s
                .create_thread_as("open", "claude", None, "chat", Some(&open_path))
                .unwrap();
            (a, b, ws)
        };
        let policy = |mode: Mode, agents: &[&str]| WorkspacePolicy {
            highest_mode: mode,
            allowed_agents: Some(agents.iter().map(|a| a.to_string()).collect()),
            ..Default::default()
        };
        let turn = |thread: i64, folder: &str| {
            let (api, folder) = (api.clone(), folder.to_string());
            async move {
                let (tx, rx) = oneshot::channel();
                let t = crate::Turn {
                    thread_id: thread,
                    prompt: "tidy the notes".into(),
                    agent: "claude".into(),
                    mode: Mode::Skip,
                    model: None,
                    effort: None,
                    project: Some(folder),
                    unattended: false,
                    role: None,
                    peer: false,
                    device: false,
                    teammate: None,
                    class: seq_usage::RunClass::ChatTurn,
                };
                let start = crate::start_turn(
                    &api,
                    t,
                    Arc::new(|_| true),
                    Some(Box::new(move |o| {
                        let _ = tx.send(o);
                    })),
                )
                .await;
                if start.is_ok() {
                    tokio::time::timeout(std::time::Duration::from_secs(60), rx)
                        .await
                        .expect("the turn ended")
                        .unwrap();
                }
                start
            }
        };
        // Ask ceiling: the pinned policy holds the turn's Skip mode to its questions.
        {
            let s = live.store.lock().unwrap();
            s.set_workspace_policy(&ws, "ana", &policy(Mode::Ask, &["claude"]))
                .unwrap();
        }
        turn(inside, &folder).await.unwrap();
        {
            let seen = asked.lock().unwrap();
            assert_eq!(seen.len(), 1, "the cap asked once: {seen:?}");
            assert!(seen[0].contains("notes.md"), "{seen:?}");
        }
        assert_eq!(
            std::fs::read_to_string(project.join("notes.md")).unwrap(),
            "old\n",
            "the asked edit was denied"
        );
        // A thread whose workspace has no policy runs the same turn unchallenged in Skip.
        turn(outside, &open_path).await.unwrap();
        assert!(
            asked
                .lock()
                .unwrap()
                .iter()
                .all(|q| !q.contains(&open_path)),
            "nothing asked outside the policy: {:?}",
            asked.lock().unwrap()
        );
        assert_eq!(
            std::fs::read_to_string(open.join("notes.md")).unwrap(),
            "new\n",
            "the un-capped edit ran"
        );
        // An agent the policy does not list is refused before a session starts, said in the thread.
        {
            let s = live.store.lock().unwrap();
            s.set_workspace_policy(&ws, "ana", &policy(Mode::Skip, &["codex"]))
                .unwrap();
        }
        let why = turn(inside, &folder).await.unwrap_err();
        assert!(why.contains("claude") && why.contains("policy"), "{why}");
        let said: Vec<String> = {
            let s = live.store.lock().unwrap();
            s.messages(inside, 0, 200)
                .unwrap()
                .into_iter()
                .map(|m| m.body)
                .collect()
        };
        assert!(said.iter().any(|m| m == &why), "{said:?}");
        assert_eq!(asked.lock().unwrap().len(), 1, "nothing else asked");
        let _ = std::fs::remove_dir_all(dir);
    }

    /// Slice A wired: the app's Host keeps a finished run's completion record, its settle summary stores it and
    /// `thread://settlement` carries it. A turn that edited and never ran a check (the gate sent it back once, the fake
    /// ran none) is Not verified with the reason; one whose last edit was followed by the project's tests names that check.
    #[cfg(any(windows, target_os = "linux"))]
    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn a_turn_that_edits_without_a_check_settles_not_verified_with_the_reason() {
        let dir = scratch("completion");
        let claude = fake_bin("fake-claude");
        let app = live_app(&dir, vec![("claude", claude.clone())]);
        let live = &app.live;
        let settled: Arc<Mutex<Vec<Value>>> = Arc::default();
        let seen = settled.clone();
        app.heard.listen_any("thread://settlement", move |v| {
            seen.lock().unwrap().push(v);
        });
        let thread = thread_of(live, "claude");
        let edit = r#"TOOL Edit {"file_path": "src/a.rs", "old_string": "a", "new_string": "b"}"#;
        let t = chat_turn(
            live,
            thread,
            "claude",
            &claude,
            &format!("fix the parser\n{edit}"),
            vec![],
        )
        .await;
        assert_eq!(t.outcome, fo::Outcome::Finished, "{}", t.text);
        let notice = live
            .settle_turn(thread, &t.run_id, None, &t.outcome, &t.text)
            .await;
        let c = notice.summary.completion.clone().expect("the run's record");
        assert!(!c.verified, "{c:?}");
        assert!(
            c.reason.as_deref().is_some_and(|r| r.contains("never ran")),
            "{c:?}"
        );
        let stored = live
            .store
            .lock()
            .unwrap()
            .latest_settle_summary(thread)
            .unwrap()
            .unwrap();
        assert_eq!(stored.summary.completion.as_ref(), Some(&c));
        assert_eq!(
            settled.lock().unwrap()[0]["summary"]["completion"]["verified"],
            false
        );
        let checked = format!("fix it again\n{edit}\nTOOL Bash {{\"command\": \"cargo test\"}}");
        let t = chat_turn(live, thread, "claude", &claude, &checked, vec![]).await;
        let notice = live
            .settle_turn(thread, &t.run_id, None, &t.outcome, &t.text)
            .await;
        let c = notice.summary.completion.expect("the run's record");
        assert!(c.verified && c.reason.is_none(), "{c:?}");
        assert_eq!(c.last_check.as_deref(), Some("cargo test"));
        let _ = std::fs::remove_dir_all(dir);
    }

    /// #547: a group chat of one person and Pilot Ada (fake Claude Code), its thread pinned to a second account, in the
    /// hub's `mode`. Ada is asked to write `out.txt`; the fake records its argv and its CLAUDE_CONFIG_DIR.
    struct GroupFake {
        dir: PathBuf,
        live: Arc<Live>,
        api: Arc<crate::Api>,
        thread: i64,
        questions: mpsc::UnboundedReceiver<sequence_core::approval::ApprovalRequest>,
        account_home: PathBuf,
    }

    fn group_fake(tag: &str, mode: Mode, agent: &str) -> GroupFake {
        let write = json!([["Write", { "file_path": "{ROOT}/out.txt", "content": "made\n" }]]);
        group_fake_asking(tag, mode, agent, write)
    }

    /// [`group_fake`] whose Ada asks for `calls` (`[[tool, input]]`) in every turn.
    fn group_fake_asking(tag: &str, mode: Mode, agent: &str, calls: Value) -> GroupFake {
        group_fake_in(tag, mode, agent, calls, false)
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
                serde_json::from_value(json!({ "id": "ada", "name": "Ada", "agent": agent }))
                    .unwrap();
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

    /// Turns Home's "Pilots decide" off: a Pilot's own permission and the chat's mode decide what asks.
    fn pilots_do_not_decide(store: &Store) {
        let mut d = store.pilot_defaults().unwrap();
        d.permission = Some(sequence_core::pilots::Permission::AskFirst);
        store.set_pilot_defaults(&d).unwrap();
        assert!(!pilots_decide(store));
    }

    /// #547: in Ask, Ada's write reaches the hub as exactly one question and runs only once it is allowed; her CLI starts
    /// as a Session (stream-json in, the stdio approval route, harness MCP) on the thread's pinned account, and the group
    /// view hears the approval under her mark. Red before: the reply ran on `AgentSpec::for_cli` (a one-shot `-p` prompt,
    /// no approval route, the default home) and the hub saw nothing.
    #[cfg(any(windows, target_os = "linux"))]
    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn a_group_chat_pilot_asks_the_hub_on_the_threads_account() {
        let mut g = group_fake("group-asks-hub", Mode::Ask, "claude");
        // A fresh profile's Pilots approve on their own; this test is about the hub's question, so that switch is off.
        pilots_do_not_decide(&g.live.store.lock().unwrap());
        let (heard, mut turn) = group_reply(&g, "@Ada write the file");
        let argv = || std::fs::read_to_string(g.dir.join("argv")).unwrap_or_default();
        let questions = &mut g.questions;
        let asked = async {
            tokio::select! {
                q = questions.recv() => q.expect("the hub's question"),
                r = &mut turn => panic!("the reply ended without asking the hub: {r:?}; argv: {}", argv()),
            }
        };
        let q = tokio::time::timeout(std::time::Duration::from_secs(60), asked)
            .await
            .expect("a question in 60 s");
        let out = g.dir.join("project").join("out.txt");
        assert!(!out.exists(), "the write waits for the person");
        assert_eq!(q.tool, "Write", "{q:?}");
        g.live
            .hub
            .respond(&q.id, sequence_core::approval::Decision::Allow);
        let replies = tokio::time::timeout(std::time::Duration::from_secs(60), turn)
            .await
            .expect("the turn ended")
            .unwrap()
            .unwrap();
        assert_eq!(replies.len(), 1, "{replies:?}");
        assert!(
            replies[0].body.contains("call 0 Write: allow"),
            "{replies:?}"
        );
        assert_eq!(std::fs::read_to_string(&out).unwrap(), "made\n");
        assert!(g.questions.try_recv().is_err(), "exactly one question");
        let args = argv();
        let pairs: Vec<&str> = args.lines().collect();
        for pair in [
            ["--permission-prompt-tool", "stdio"],
            ["--input-format", "stream-json"],
        ] {
            assert!(pairs.windows(2).any(|w| w == pair), "{pair:?} in {args}");
        }
        assert!(args.lines().any(|a| a == "--mcp-config"), "{args}");
        let home: Value =
            crate::json_from_str(&std::fs::read_to_string(g.dir.join("home.json")).unwrap())
                .unwrap();
        assert_eq!(
            home["CLAUDE_CONFIG_DIR"].as_str().map(PathBuf::from),
            Some(g.account_home.clone()),
            "the thread's pinned account"
        );
        assert!(
            heard
                .lock()
                .unwrap()
                .iter()
                .any(|(m, e)| m == "mate:ada" && matches!(e, AgentEvent::Approval { .. })),
            "the group view hears the approval under Ada's mark"
        );
        let _ = std::fs::remove_dir_all(&g.dir);
    }

    /// Why the test above gets no question: a fresh profile has "Pilots decide" on (`PilotDefaults::default`), so
    /// `apply_setup` marks Ada's run as on its own, and the hub answers her write itself and logs "approved on its own"
    /// under her mark instead of raising a card.
    #[cfg(any(windows, target_os = "linux"))]
    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn a_group_chat_pilot_on_a_fresh_profile_approves_on_its_own_and_logs_it() {
        let mut g = group_fake("group-on-its-own", Mode::Ask, "claude");
        assert!(pilots_decide(&g.live.store.lock().unwrap()));
        let (heard, turn) = group_reply(&g, "@Ada write the file");
        let replies = tokio::time::timeout(std::time::Duration::from_secs(60), turn)
            .await
            .expect("the turn ended")
            .unwrap()
            .unwrap();
        assert!(
            replies[0].body.contains("call 0 Write: allow"),
            "{replies:?}"
        );
        assert!(g.questions.try_recv().is_err(), "no card");
        let logged = heard.lock().unwrap().iter().any(|(m, e)| {
            m == "mate:ada"
                && serde_json::to_value(e)
                    .is_ok_and(|v| v["label"] == sequence_core::approval::ON_ITS_OWN)
        });
        assert!(logged, "the group view hears the row under Ada's mark");
        let _ = std::fs::remove_dir_all(&g.dir);
    }

    /// "Pilots decide" is full autonomy for a group chat's Pilot: an install runs with no question to the person, even
    /// with "Ask before installing" saved. Changed contract (full autonomy never asks): the install used to be the
    /// person's question, on a fresh profile and then once the guardrail was saved.
    #[cfg(any(windows, target_os = "linux"))]
    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn a_group_chat_pilot_installs_without_asking_while_pilots_decide_a_saved_guardrail_included(
    ) {
        let mut g = group_fake("group-install-asks", Mode::Ask, "claude");
        assert!(pilots_decide(&g.live.store.lock().unwrap()));
        g.live
            .store
            .lock()
            .unwrap()
            .set_guardrails(vec!["install".into()])
            .unwrap();
        let install = json!([["Bash", { "command": "npm install left-pad" }]]);
        std::fs::write(g.dir.join("asks.json"), install.to_string()).unwrap();
        let (_heard, turn) = group_reply(&g, "@Ada add left-pad");
        let replies = tokio::time::timeout(std::time::Duration::from_secs(60), turn)
            .await
            .expect("the turn ended")
            .unwrap()
            .unwrap();
        assert!(
            replies[0].body.contains("call 0 Bash: allow"),
            "{replies:?}"
        );
        assert!(g.questions.try_recv().is_err(), "no question");
        let _ = std::fs::remove_dir_all(&g.dir);
    }

    /// With the switch off, the same write is the person's question.
    #[cfg(any(windows, target_os = "linux"))]
    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn a_group_chat_pilot_asks_the_hub_once_pilots_do_not_decide() {
        let mut g = group_fake("group-ask-first", Mode::Ask, "claude");
        pilots_do_not_decide(&g.live.store.lock().unwrap());
        let (_heard, mut turn) = group_reply(&g, "@Ada write the file");
        let questions = &mut g.questions;
        let asked = async {
            tokio::select! {
                q = questions.recv() => q.expect("the hub's question"),
                r = &mut turn => panic!("the reply ended without asking the hub: {r:?}"),
            }
        };
        let q = tokio::time::timeout(std::time::Duration::from_secs(60), asked)
            .await
            .expect("a question in 60 s");
        assert_eq!(q.tool, "Write", "{q:?}");
        g.live
            .hub
            .respond(&q.id, sequence_core::approval::Decision::Allow);
        let replies = tokio::time::timeout(std::time::Duration::from_secs(60), turn)
            .await
            .expect("the turn ended")
            .unwrap()
            .unwrap();
        assert!(
            replies[0].body.contains("call 0 Write: allow"),
            "{replies:?}"
        );
        let _ = std::fs::remove_dir_all(&g.dir);
    }

    /// #547: in Skip the hub decides (Skip allows the write without a question); the CLI is never handed
    /// `bypassPermissions`. Red before: `with_permission` put `--permission-mode bypassPermissions` on the argv.
    #[cfg(any(windows, target_os = "linux"))]
    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn a_group_chat_pilot_in_skip_is_judged_by_the_hub_not_the_cli() {
        let mut g = group_fake("group-skip-hub", Mode::Skip, "claude");
        let (_, turn) = group_reply(&g, "@Ada write the file");
        let replies = tokio::time::timeout(std::time::Duration::from_secs(60), turn)
            .await
            .expect("the turn ended")
            .unwrap()
            .unwrap();
        let args = std::fs::read_to_string(g.dir.join("argv")).unwrap_or_default();
        assert!(!args.contains("bypassPermissions"), "{args}");
        assert!(args.lines().any(|a| a == "--mcp-config"), "{args}");
        assert!(
            replies[0].body.contains("call 0 Write: allow"),
            "{replies:?}"
        );
        assert!(g.questions.try_recv().is_err(), "Skip asks nobody");
        let _ = std::fs::remove_dir_all(&g.dir);
    }

    /// #547, fail closed: a Pilot whose CLI is not on this computer answers with one plain line and nothing starts,
    /// never a guess at a program on PATH; without the run engine a group reply refuses the same way. Red before: the
    /// old path started the agent's name from PATH.
    #[cfg(any(windows, target_os = "linux"))]
    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn a_group_chat_pilot_that_cannot_start_on_the_session_engine_refuses() {
        let g = group_fake("group-refuses", Mode::Ask, "zeta");
        let (_, turn) = group_reply(&g, "@Ada write the file");
        let replies = turn.await.unwrap().unwrap();
        assert_eq!(replies.len(), 1, "{replies:?}");
        assert_eq!(replies[0].kind, "error", "{replies:?}");
        assert!(
            replies[0]
                .body
                .contains("zeta is not installed or not signed in on this computer"),
            "{replies:?}"
        );
        assert!(!g.dir.join("argv").exists(), "nothing started");
        let api = Arc::new(crate::Api {
            store: g.live.store.clone(),
            trace_db_path: None,
            hub: g.live.hub.clone(),
            socket: g.dir.join("approvals.sock"),
            runs: g.live.run_ids.clone(),
            events: Arc::new(crate::NoEvents),
            live: std::sync::OnceLock::new(),
        });
        let chat = sequence_core::groupchat::chat_id_of(g.thread);
        let emit: crate::team::MemberEmit = Arc::new(|_, _| {});
        let r = api
            .group_chat_turn(
                chat,
                g.thread,
                "me".into(),
                "@Ada again".into(),
                vec![],
                emit,
                || None,
            )
            .await
            .unwrap();
        assert!(
            r[0].body.contains("the run engine has not started"),
            "{r:?}"
        );
        let _ = std::fs::remove_dir_all(&g.dir);
    }

    /// A Pilot answering in a coding thread streams its reply to the thread's watchers (another computer watching the
    /// thread), as a turn's pump does: its pieces in order, each under its run and the uid its row travels under, then
    /// the end of its run. The rows it keeps are what they were: its words under Ada, under the uids the watcher was
    /// told.
    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn a_group_pilots_reply_reaches_the_threads_watchers_as_it_is_kept() {
        let g = group_fake("group-taps", Mode::Skip, "claude");
        let heard: Arc<Mutex<Vec<Stamped>>> = Default::default();
        let into = heard.clone();
        let _tap = g.live.taps.watch(
            g.thread,
            Arc::new(move |s: &Stamped| into.lock().unwrap().push(s.clone())),
        );
        let (_, turn) = group_reply(&g, "@Ada write the file");
        let replies = tokio::time::timeout(std::time::Duration::from_secs(60), turn)
            .await
            .expect("the turn ended")
            .unwrap()
            .unwrap();
        let (said, uids) = {
            let s = g.live.store.lock().unwrap();
            let by: HashMap<i64, String> =
                s.message_authors(g.thread).unwrap().into_iter().collect();
            let ada: Vec<_> = (s.messages(g.thread, 0, 1000).unwrap().into_iter())
                .filter(|m| {
                    m.kind == "text" && by.get(&m.id).map(String::as_str) == Some("mate:ada")
                })
                .collect();
            // A piece not yet folded keeps its text event as its body.
            let said: String = (ada.iter())
                .map(|m| match serde_json::from_str::<AgentEvent>(&m.body) {
                    Ok(AgentEvent::Text { delta }) => delta,
                    _ => m.body.clone(),
                })
                .collect();
            let uids: std::collections::BTreeSet<String> = (ada.iter())
                .map(|m| s.message_uid(m.id).unwrap().expect("a kept row travels"))
                .collect();
            (said, uids)
        };
        assert!(
            said.contains("call 0 Write: allow") && said == replies[0].body,
            "the reply is kept in the thread under Ada: {said:?} {replies:?}"
        );
        let heard = heard.lock().unwrap().clone();
        let pieces: Vec<&Stamped> = (heard.iter())
            .filter(|s| matches!(s.ev, AgentEvent::Text { .. }))
            .collect();
        let told: String = (pieces.iter())
            .map(|s| match &s.ev {
                AgentEvent::Text { delta } => delta.as_str(),
                _ => "",
            })
            .collect();
        assert_eq!(told, said, "the watcher hears the words kept, in order");
        let run = pieces[0].run.clone();
        assert!(run.is_some(), "under the Pilot's run");
        assert!(
            pieces.iter().all(|s| s.run == run && s.thread == g.thread),
            "{pieces:?}"
        );
        let told_uids: std::collections::BTreeSet<String> =
            pieces.iter().filter_map(|s| s.uid.clone()).collect();
        assert_eq!(
            told_uids, uids,
            "each piece under the uid its row travels under"
        );
        assert!(
            (heard.iter()).any(|s| s.run == run && crate::peers::watch::ends_run(&s.ev)),
            "the run ends for the watcher: {heard:?}"
        );
        let _ = std::fs::remove_dir_all(&g.dir);
    }

    /// A group member's step reaches the thread's watchers, and is kept, as a turn's is (`proof::shared_step`): a file
    /// read's output hash stays in this computer's proof record. Control: a command's hash goes with its step.
    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn a_group_members_step_reaches_watchers_without_a_reads_output_hash() {
        let g = group_fake("group-hash", Mode::Skip, "claude");
        let heard: Arc<Mutex<Vec<Stamped>>> = Default::default();
        let into = heard.clone();
        let _tap = g.live.taps.watch(
            g.thread,
            Arc::new(move |s: &Stamped| into.lock().unwrap().push(s.clone())),
        );
        let step = |kind: &str| -> AgentEvent {
            serde_json::from_value(serde_json::json!({
                "type": "step", "kind": kind, "label": "Read", "target": "src/a.rs", "status": "done",
                "output_hash": "ab12"
            }))
            .unwrap()
        };
        for kind in ["read", "term"] {
            (g.live
                .keep_member_event(g.thread, "run-1", "mate:ada", &step(kind)))
            .unwrap();
        }
        let hash = |ev: &AgentEvent| match ev {
            AgentEvent::Step { output_hash, .. } => output_hash.clone(),
            _ => None,
        };
        let told: Vec<Option<String>> = (heard.lock().unwrap().iter())
            .map(|s| hash(&s.ev))
            .collect();
        let kept: Vec<Option<String>> = {
            let s = g.live.store.lock().unwrap();
            (s.messages(g.thread, 0, 1000).unwrap().into_iter())
                .filter(|m| m.kind == "step")
                .filter_map(|m| serde_json::from_str::<AgentEvent>(&m.body).ok())
                .map(|e| hash(&e))
                .collect()
        };
        let want = vec![None, Some("ab12".to_string())];
        assert_eq!(
            told, want,
            "told: the read's hash stays here, the command's goes"
        );
        assert_eq!(kept, want, "kept: the same");
        let _ = std::fs::remove_dir_all(&g.dir);
    }

    /// A Pilot answering in a coding thread nobody watches looks up no uid for what it keeps; watched, it looks them up
    /// for its watcher, as a turn's pump does. Control: the watched reply is told under uids.
    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn a_group_pilots_reply_looks_up_uids_only_for_a_watcher() {
        let lookups = |g: &GroupFake| {
            g.live
                .taps
                .lookups
                .load(std::sync::atomic::Ordering::Relaxed)
        };
        let reply = |g: &GroupFake| {
            let (_, turn) = group_reply(g, "@Ada write the file");
            async move {
                tokio::time::timeout(std::time::Duration::from_secs(60), turn)
                    .await
                    .expect("the turn ended")
                    .unwrap()
                    .unwrap()
            }
        };
        let alone = group_fake("group-unwatched", Mode::Skip, "claude");
        reply(&alone).await;
        assert_eq!(lookups(&alone), 0, "nobody watches: no uid is looked up");

        let watched = group_fake("group-watched", Mode::Skip, "claude");
        let heard: Arc<Mutex<Vec<Stamped>>> = Default::default();
        let into = heard.clone();
        let _tap = watched.live.taps.watch(
            watched.thread,
            Arc::new(move |s: &Stamped| into.lock().unwrap().push(s.clone())),
        );
        reply(&watched).await;
        assert!(
            (heard.lock().unwrap().iter()).any(|s| s.uid.is_some()),
            "control: the watcher is told uids"
        );
        assert!(lookups(&watched) > 0, "a watcher's uids are looked up");
        for g in [alone, watched] {
            let _ = std::fs::remove_dir_all(&g.dir);
        }
    }

    /// #568: a session's own server list (the init line's `mcp_servers`) lands on the account's `brought`
    /// record — names and statuses only, replaced on each session start — and reaches the catalogue as
    /// `brought_by` "claude" only with the "Through Claude" guard on. A key account reports none.
    #[tokio::test]
    async fn a_claude_sessions_own_server_list_lands_on_the_account_record() {
        use crate::connectors::ToolState;
        use sequence_core::connectors::BroughtServer;
        let dir = scratch("brought-568");
        let mcp = r#"[{"name":"seq","status":"connected"},{"name":"seqc_github","status":"connected"},{"name":"claude_ai_Gmail","status":"connected"},{"name":"claude_ai_Slack","status":"needs-auth"}]"#;
        let claude = fake_with_env(&dir, "fake-claude", &[("FAKE_CLAUDE_MCP", mcp.into())]);
        let accounts = seq_accounts::Accounts::open(dir.join("data"), dir.join("home"))
            .unwrap()
            .with_store(Box::new(seq_vault::MemStore::default()));
        let acc = accounts.add("claude", "Main", None, false).unwrap();
        let key = accounts
            .add_key("claude", "Key", "sk-ant-test-568".to_string().into())
            .unwrap();
        let TestApp { live, .. } = live_app(&dir, vec![("claude", claude.clone())]);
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
        let thread = {
            let s = live.store.lock().unwrap();
            s.create_thread_as("cli", "claude", None, "chat", None)
                .unwrap()
        };
        let key_thread = {
            let s = live.store.lock().unwrap();
            s.create_thread_as("key", "claude", None, "chat", None)
                .unwrap()
        };
        accounts.pin_thread(thread, &acc.id).unwrap();
        accounts.pin_thread(key_thread, &key.id).unwrap();
        accounts
            .set_brought(
                &acc.id,
                &[BroughtServer {
                    name: "stale".into(),
                    status: "connected".into(),
                }],
            )
            .unwrap();
        let turn = chat_turn(&live, thread, "claude", &claude, "hi", vec![]).await;
        assert_eq!(turn.outcome, fo::Outcome::Finished);
        assert_eq!(
            accounts.get(&acc.id).unwrap().brought,
            vec![
                BroughtServer {
                    name: "claude_ai_Gmail".into(),
                    status: "connected".into()
                },
                BroughtServer {
                    name: "claude_ai_Slack".into(),
                    status: "needs-auth".into()
                },
            ],
            "the session's own list replaced the record (stale is gone, Nova's own names are filtered)"
        );
        chat_turn(&live, key_thread, "claude", &claude, "hi", vec![]).await;
        assert!(
            accounts.get(&key.id).unwrap().brought.is_empty(),
            "a key account reports none"
        );
        let off = api.tools_catalog_gated(false).unwrap();
        let on = api.tools_catalog_gated(true).unwrap();
        fn row<'a>(
            rows: &'a [crate::connectors::CatalogRow],
            id: &str,
        ) -> &'a crate::connectors::CatalogRow {
            rows.iter().find(|r| r.known.id == id).unwrap()
        }
        assert_eq!(
            row(&off, "gmail").state,
            ToolState::Available,
            "the guard keeps the record out of the catalogue"
        );
        assert_eq!(
            (
                row(&on, "gmail").state,
                row(&on, "gmail").brought_by.as_deref()
            ),
            (ToolState::Connected, Some("claude"))
        );
        assert_eq!(row(&on, "slack").state, ToolState::NeedsSignIn);
        live.close_sessions();
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Nov 20: Devin brought its account's own connectors into a Pilot run and the app never showed them. An ACP
    /// agent's step titles land on its `brought` record (Devin has no Nova account, so the record is kept by its
    /// name; Nova's `seq` left out) and reach the catalogue as
    /// `brought_by` "devin"; a server still waiting for a sign-in reads NeedsSignIn.
    #[tokio::test]
    async fn a_devin_sessions_own_connectors_reach_the_catalogue() {
        use crate::connectors::ToolState;
        let dir = scratch("brought-devin");
        let titles =
            "Called memory from seq|Listed MCP tools for notion|Waiting for auth for slack";
        let devin = fake_with_env(&dir, "fake-acp", &[("FAKE_ACP_TITLES", titles.into())]);
        let TestApp { live, .. } = live_app(&dir, vec![("devin", devin.clone())]);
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
        let thread = {
            let s = live.store.lock().unwrap();
            s.create_thread_as("d", "devin", None, "chat", None)
                .unwrap()
        };
        let turn = chat_turn(&live, thread, "devin", &devin, "hi", vec![]).await;
        assert_eq!(turn.outcome, fo::Outcome::Finished);
        let record: Vec<(String, String)> = crate::connectors::agent_brought_all(&live.data)
            .into_iter()
            .map(|(agent, b)| {
                assert_eq!(agent, "devin");
                (b.name, b.status)
            })
            .collect();
        assert_eq!(
            record,
            [
                ("notion".to_string(), "connected".to_string()),
                ("slack".to_string(), "needs-auth".to_string())
            ]
        );
        let on = api.tools_catalog_gated(true).unwrap();
        let row = |id: &str| {
            let r = on.iter().find(|r| r.known.id == id).unwrap();
            (r.state, r.brought_by.clone())
        };
        assert_eq!(
            row("notion"),
            (ToolState::Connected, Some("devin".to_string()))
        );
        assert_eq!(
            row("slack"),
            (ToolState::NeedsSignIn, Some("devin".to_string()))
        );
        assert_eq!(row("gmail"), (ToolState::Available, None));
        // The "Through Claude" guard covers Claude's rows only: Devin's own connectors show with it off too.
        let off = api.tools_catalog_gated(false).unwrap();
        let notion = off.iter().find(|r| r.known.id == "notion").unwrap();
        assert_eq!(
            (notion.state, notion.brought_by.as_deref()),
            (ToolState::Connected, Some("devin"))
        );
        live.close_sessions();
        let _ = std::fs::remove_dir_all(&dir);
    }

    // #1042: a Pilot's run is stamped with its Pilot, so its spend counts toward its limit.
    fn review1200_run(
        store: &Arc<Mutex<Store>>,
        thread: i64,
        run_id: Option<&str>,
        session: &str,
    ) -> seq_usage::Spend {
        let db = Arc::new(Mutex::new(
            seq_usage::Usage::memory(jiff::tz::TimeZone::UTC).unwrap(),
        ));
        let usage = Some(db.clone());
        let mut agent = "claude".to_string();
        let mut account = String::new();
        let mut session_id = String::new();
        let mut model = String::new();
        let mut viewer = true;
        for ev in [
            AgentEvent::Session {
                session_id: session.into(),
                model: "claude-sonnet-4-5".into(),
            },
            AgentEvent::Usage {
                input_tokens: 1000,
                output_tokens: 1000,
                cache_read_tokens: 0,
                cache_creation_tokens: 0,
                reasoning_tokens: 0,
                context_tokens: 0,
                context_window: 0,
                cost_micro_usd: None,
            },
        ] {
            process_live_event(
                ev,
                run_id,
                seq_usage::RunClass::ChatTurn,
                store,
                &usage,
                thread,
                &mut agent,
                &mut account,
                &|_| String::new(),
                "d0",
                &mut session_id,
                &mut model,
                &crate::peers::sanitize::Hide::default(),
                None,
                &mut viewer,
                &|_| true,
            )
            .unwrap();
        }
        let now = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_millis() as i64
            + 1000;
        let s = db.lock().unwrap().spend(now).unwrap();
        assert!(s.month_usd > 0.0, "the run's usage was written: {s:?}");
        s
    }

    fn review1200_atlas(store: &Arc<Mutex<Store>>) -> sequence_core::teammates::Teammate {
        let t: sequence_core::teammates::Teammate = serde_json::from_value(json!({
            "id": "atlas", "name": "Atlas", "agent": "claude", "spend_cap_month_usd": 50.0
        }))
        .unwrap();
        store.lock().unwrap().put_teammate(&t).unwrap();
        t
    }

    /// Positive control: a delegated side thread carries the `teammate` marker, so its session is stamped.
    #[test]
    fn review1200_a_pilots_side_thread_counts_toward_its_limit() {
        let store = Arc::new(Mutex::new(Store::memory_db().unwrap()));
        let t = review1200_atlas(&store);
        let tid = {
            let s = store.lock().unwrap();
            let lead = s.create_thread("lead", "claude", None).unwrap();
            let tid = s.create_thread("side", "claude", Some(lead)).unwrap();
            s.add_message(tid, "agent", "teammate", &crate::teammates::marker(&t))
                .unwrap();
            tid
        };
        let s = review1200_run(&store, tid, None, "sess-side");
        assert!(s.pilots.get("atlas").is_some_and(|v| *v > 0.0), "{s:?}");
    }

    /// The main Pilot path: a turn in the Pilot's DM (dm::open, then the direct turn's `who` marker, exactly as
    /// turn.rs records it) must count toward the Pilot's own month.
    #[test]
    fn review1200_a_pilots_dm_turn_counts_toward_its_limit() {
        let store = Arc::new(Mutex::new(Store::memory_db().unwrap()));
        let t = review1200_atlas(&store);
        let tid = {
            let s = store.lock().unwrap();
            let tid = crate::dm::open(&s, &t, None).unwrap();
            crate::teammates::record_direct_turn_for_run(&s, tid, &t, "hi", "run-dm").unwrap();
            tid
        };
        let s = review1200_run(&store, tid, None, "sess-dm");
        assert!(
            s.pilots.get("atlas").is_some_and(|v| *v > 0.0),
            "a DM turn's spend is not Atlas's: {s:?}"
        );
    }

    /// An automation run as a Pilot (`automation_turn` with a mate): its own `automation` thread, the direct turn's
    /// `who` marker, no `teammate` marker.
    #[test]
    fn review1200_a_pilots_automation_run_counts_toward_its_limit() {
        let store = Arc::new(Mutex::new(Store::memory_db().unwrap()));
        let t = review1200_atlas(&store);
        let tid = {
            let s = store.lock().unwrap();
            let tid = s
                .create_thread_as("nightly", "claude", None, "automation", None)
                .unwrap();
            crate::teammates::record_direct_turn_for_run(&s, tid, &t, "go", "run-auto").unwrap();
            tid
        };
        // turn.rs binds a Pilot's run (`Turn.teammate`) by its run id before the run streams.
        crate::teammates::bind_run(
            "run-auto",
            crate::teammates::MateRun {
                teammate: t.id.clone(),
                project: None,
                chat: Some(tid),
            },
        );
        let s = review1200_run(&store, tid, Some("run-auto"), "sess-auto");
        crate::teammates::unbind_run("run-auto");
        assert!(
            s.pilots.get("atlas").is_some_and(|v| *v > 0.0),
            "an automation run as Atlas is not Atlas's: {s:?}"
        );
    }

    /// Negative control: a lead's turn in a chat where a Pilot was once @-mentioned is the lead's, not the Pilot's.
    #[test]
    fn review1200_a_leads_turn_after_a_mention_is_no_pilots() {
        let store = Arc::new(Mutex::new(Store::memory_db().unwrap()));
        let t = review1200_atlas(&store);
        let tid = {
            let s = store.lock().unwrap();
            let tid = s.create_thread("lead", "claude", None).unwrap();
            crate::teammates::record_direct_turn_for_run(&s, tid, &t, "@atlas hi", "run-at")
                .unwrap();
            tid
        };
        let s = review1200_run(&store, tid, Some("run-lead"), "sess-lead");
        assert!(s.pilots.is_empty(), "{s:?}");
    }

    /// `bot_create` in Ask makes a Pilot only after the person's yes on a card, with the request's name, agent and
    /// instructions; a no makes nothing. Skip makes it without a card (the owner's rule).
    #[tokio::test]
    async fn bot_create_makes_a_pilot_only_when_the_person_says_yes() {
        let dir = scratch("bot-create");
        let app = live_app(&dir, vec![("claude", dir.join("no-such-claude"))]);
        let live = app.live.clone();
        let lead = live
            .store
            .lock()
            .unwrap()
            .create_thread("lead", "claude", None)
            .unwrap();
        live.runs.lock().unwrap().insert("bc-lead".into(), lead);
        live.hub.set_run_mode("bc-lead", Mode::Ask);
        let caller = Caller {
            run_id: "bc-lead".into(),
            depth: 0,
        };
        let args = |name: &str| BotCreateArgs {
            name: name.into(),
            instructions: "Watch the deploys and say when one fails.".into(),
            provider: Some("claude".into()),
            model: None,
        };
        for (name, answer) in [("Scout", Decision::Deny), ("Lookout", Decision::Allow)] {
            let (l, c, a) = (live.clone(), caller.clone(), args(name));
            let t = tokio::spawn(async move { AppHarness(l).bot_create(&c, &a).await });
            let q = tokio::time::timeout(std::time::Duration::from_secs(10), async {
                loop {
                    if let Some(q) = live
                        .hub
                        .pending_requests()
                        .into_iter()
                        .find(|q| q.run_id == "bc-lead")
                    {
                        break q;
                    }
                    assert!(!t.is_finished(), "bot_create ended without a card");
                    tokio::time::sleep(std::time::Duration::from_millis(20)).await;
                }
            })
            .await
            .expect("a card for the new Pilot");
            assert_eq!(
                (q.tool.as_str(), q.input["name"].as_str()),
                ("bot_create", Some(name))
            );
            assert!(live.hub.respond(&q.id, answer));
            let got = t.await.unwrap();
            let pilots = live.store.lock().unwrap().teammates().unwrap();
            match answer {
                Decision::Deny => {
                    assert!(got.is_err(), "{got:?}");
                    assert!(!pilots.iter().any(|p| p.name == name), "a no made a Pilot");
                }
                _ => {
                    let v = got.unwrap();
                    let p = pilots
                        .iter()
                        .find(|p| p.name == name)
                        .expect("the Pilot was made");
                    assert_eq!(
                        (v["id"].as_str(), p.agent.as_str()),
                        (Some(p.id.as_str()), "claude")
                    );
                    assert_eq!(
                        p.pilot.instructions.as_deref(),
                        Some("Watch the deploys and say when one fails.")
                    );
                }
            }
        }
        live.hub.set_run_mode("bc-lead", Mode::Skip);
        let v = tokio::time::timeout(
            std::time::Duration::from_secs(10),
            AppHarness(live.clone()).bot_create(&caller, &args("Runner")),
        )
        .await
        .expect("Skip asks nothing")
        .unwrap();
        assert_eq!(v["name"], "Runner");
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// A lead stops its own side thread while it works (the child's stop fires, as the person's Stop does); a thread
    /// that is not one of its side threads is refused and keeps running.
    #[tokio::test]
    async fn thread_stop_ends_the_leads_own_side_thread_and_nothing_else() {
        let dir = scratch("thread-stop");
        let app = live_app(&dir, vec![("claude", dir.join("no-such-claude"))]);
        let live = &app.live;
        let (lead, side, other) = {
            let s = live.store.lock().unwrap();
            let lead = s.create_thread("lead", "claude", None).unwrap();
            let side = s
                .create_thread_as("side", "claude", Some(lead), "chat", None)
                .unwrap();
            let other = s.create_thread("someone else", "claude", None).unwrap();
            let _ = s.set_status(side, "running");
            (lead, side, other)
        };
        live.runs.lock().unwrap().insert("stop-lead".into(), lead);
        let (tx, mut rx) = tokio::sync::oneshot::channel();
        assert!(live.children.register(side, lead, tx));
        let (tx2, mut rx2) = tokio::sync::oneshot::channel();
        assert!(live.children.register(other, 0, tx2));
        let caller = Caller {
            run_id: "stop-lead".into(),
            depth: 0,
        };
        let h = AppHarness(live.clone());
        let t = h
            .thread_stop(&caller, side)
            .await
            .expect("its own side thread stops");
        assert_eq!(t.thread_id, side);
        assert!(
            rx.try_recv().is_ok(),
            "the side thread's run was not told to stop"
        );
        match h.thread_stop(&caller, other).await {
            Err(HarnessError::NoTeam(_)) => {}
            got => panic!("a thread that is not the lead's must be refused: {got:?}"),
        }
        assert!(rx2.try_recv().is_err(), "another thread was stopped");
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// #1042: the lead messaging an earlier side thread of a Pilot at or over its spend limit gets
    /// the limit line on its tool call; the thread takes no prompt and no turn starts. Control: on the same host, a
    /// Pilot with the same limit and nothing spent takes the prompt and starts a turn.
    #[tokio::test]
    async fn thread_message_to_an_over_cap_pilots_side_thread_is_refused() {
        let dir = scratch("cap-thread-message");
        let app = live_app(&dir, vec![("claude", dir.join("no-such-claude"))]);
        let live = &app.live;
        std::fs::create_dir_all(&live.data).unwrap();
        let u = seq_usage::Usage::open(live.data.join("usage.db"), jiff::tz::TimeZone::system())
            .unwrap();
        assert!(u
            .insert_run(seq_usage::RunUsage {
                provider: "claude".into(),
                account_id: "acc".into(),
                session_id: "s-atlas".into(),
                project: "p".into(),
                model: "claude-sonnet-4-5".into(),
                ts: jiff::Timestamp::now().as_millisecond(),
                input: 1_000_000,
                output: 0,
                cache_write: 0,
                cache_read: 0,
                reasoning: 0,
                request_id: None,
                task_class: seq_usage::RunClass::ChatTurn,
            })
            .unwrap());
        u.set_session_pilot("s-atlas", "atlas").unwrap();
        drop(u);
        let t: sequence_core::teammates::Teammate = serde_json::from_value(
            json!({ "id": "atlas", "name": "Atlas", "agent": "claude", "spend_cap_month_usd": 1.0 }),
        )
        .unwrap();
        let under: sequence_core::teammates::Teammate = serde_json::from_value(
            json!({ "id": "birch", "name": "Birch", "agent": "claude", "spend_cap_month_usd": 1.0 }),
        )
        .unwrap();
        let (lead, side, birch) = {
            let s = live.store.lock().unwrap();
            s.put_teammate(&t).unwrap();
            s.put_teammate(&under).unwrap();
            let lead = s.create_thread("lead", "claude", None).unwrap();
            let side = s
                .create_thread_as("side", "claude", Some(lead), "chat", None)
                .unwrap();
            s.add_message(side, "agent", "teammate", &crate::teammates::marker(&t))
                .unwrap();
            let _ = s.set_status(side, "done");
            let birch = s
                .create_thread_as("under", "claude", Some(lead), "chat", None)
                .unwrap();
            s.add_message(
                birch,
                "agent",
                "teammate",
                &crate::teammates::marker(&under),
            )
            .unwrap();
            let _ = s.set_status(birch, "done");
            (lead, side, birch)
        };
        live.runs.lock().unwrap().insert("cap-lead".into(), lead);
        live.hub.set_run_mode("cap-lead", Mode::Ask);
        let count = |thread: i64| {
            live.store
                .lock()
                .unwrap()
                .messages(thread, 0, 1000)
                .unwrap()
                .len()
        };
        let started = |thread: i64| {
            live.tasks
                .lock()
                .unwrap()
                .contains_key(&sequence_core::team::task_id(thread))
        };
        let caller = Caller {
            run_id: "cap-lead".into(),
            depth: 0,
        };
        let before = count(birch);
        let got = AppHarness(live.clone())
            .thread_message(&caller, birch, "check it")
            .await;
        assert_eq!(
            (got.ok(), count(birch), started(birch)),
            (Some(sequence_core::team::task_id(birch)), before + 1, true),
            "control: a Pilot under its limit takes the prompt and starts a turn"
        );
        let before = count(side);
        let got = AppHarness(live.clone())
            .thread_message(&caller, side, "check it again")
            .await;
        match got {
            Err(HarnessError::Failed(why)) => {
                assert!(why.starts_with("Atlas reached its"), "{why}")
            }
            other => panic!("an over-cap Pilot's side thread must be refused: {other:?}"),
        }
        assert_eq!(count(side), before, "nothing written");
        assert!(
            !started(side) && !live.child_runs.lock().unwrap().contains_key(&side),
            "no turn started"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// A Pilot that sends another Pilot's side thread a new turn leaves a `messaged` row in its own chat, by it and
    /// naming that Pilot, so the chat shows who it messaged; a plain agent's side thread leaves none.
    #[tokio::test]
    async fn thread_message_to_a_pilots_side_thread_is_noted_in_the_lead() {
        let dir = scratch("noted-thread-message");
        let app = live_app(&dir, vec![("claude", dir.join("no-such-claude"))]);
        let live = &app.live;
        let t: sequence_core::teammates::Teammate =
            serde_json::from_value(json!({ "id": "atlas", "name": "Atlas", "agent": "claude" }))
                .unwrap();
        let (lead, side, plain) = {
            let s = live.store.lock().unwrap();
            s.put_teammate(&t).unwrap();
            let lead = s.create_thread("Planner", "claude", None).unwrap();
            s.set_kv(&sequence_core::teammates::dm_thread_key(lead), "planner")
                .unwrap();
            let side = s
                .create_thread_as("side", "claude", Some(lead), "chat", None)
                .unwrap();
            s.add_message(side, "agent", "teammate", &crate::teammates::marker(&t))
                .unwrap();
            let plain = s
                .create_thread_as("plain", "claude", Some(lead), "chat", None)
                .unwrap();
            let _ = s.set_status(side, "done");
            let _ = s.set_status(plain, "done");
            (lead, side, plain)
        };
        live.runs.lock().unwrap().insert("noted-lead".into(), lead);
        live.hub.set_run_mode("noted-lead", Mode::Ask);
        let caller = Caller {
            run_id: "noted-lead".into(),
            depth: 0,
        };
        let noted = |live: &Live| -> Vec<(Value, Option<String>)> {
            let s = live.store.lock().unwrap();
            let by: HashMap<i64, String> = s.message_authors(lead).unwrap().into_iter().collect();
            s.messages(lead, 0, 1000)
                .unwrap()
                .into_iter()
                .filter(|m| m.kind == "messaged")
                .map(|m| {
                    (
                        serde_json::from_str(&m.body).unwrap(),
                        by.get(&m.id).cloned(),
                    )
                })
                .collect()
        };
        AppHarness(live.clone())
            .thread_message(&caller, plain, "check it")
            .await
            .unwrap();
        assert!(
            noted(live).is_empty(),
            "control: a plain agent's side thread"
        );
        AppHarness(live.clone())
            .thread_message(&caller, side, "check it again")
            .await
            .unwrap();
        let rows = noted(live);
        assert_eq!(rows.len(), 1, "{rows:?}");
        assert_eq!(
            (
                rows[0].0["pilot"].as_str(),
                rows[0].0["thread"].as_i64(),
                rows[0].1.as_deref()
            ),
            (Some("mate:atlas"), Some(side), Some("mate:planner"))
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Slice 9 (measured Nov 19): a run's connector wrapper hides a long list behind tool search only for an agent that
    /// does not search on its own; a Claude run gets the list whole.
    #[test]
    fn only_an_agent_that_does_not_search_on_its_own_gets_the_wrappers_tool_search() {
        let dir = scratch("conn-search-over");
        let app = live_app(&dir, vec![]);
        let live = &app.live;
        let row = json!({"id": "c-mail", "name": "Mail", "server": "seqc_mail", "kind": "stdio", "command": "npx",
            "args": ["mail"], "providers": {"claude": true, "codex": true}, "created_at": 0});
        let c: sequence_core::connectors::Connector = serde_json::from_value(row).unwrap();
        live.store.lock().unwrap().put_connector(&c).unwrap();
        for (agent, searched) in [("claude", false), ("codex", true)] {
            let thread = thread_of(live, agent);
            let (launches, _) = live.connector_launches(agent, thread, "run-search", 0, None);
            let l = launches
                .iter()
                .find(|l| l.args.contains(&"c-mail".to_string()));
            let args = &l.unwrap_or_else(|| panic!("{agent}: no wrapper")).args;
            let at = args.iter().position(|a| a == "--search-over");
            assert_eq!(at.is_some(), searched, "{agent}: {args:?}");
            if let Some(i) = at {
                let over = sequence_core::toolsearch::DEFER_OVER_BYTES.to_string();
                assert_eq!(args[i + 1], over);
                assert!(
                    i < args.iter().position(|a| a == "--").unwrap(),
                    "before the server's command"
                );
            }
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// #1221: through the real socket server and `AppHarness`, a run's connector wrappers talk to the app as the run,
    /// with the secret the run's private MCP config gives them (what `SocketHarness` sends from its environment): the
    /// stdio wrapper's `approve` and `connector_denied` and the HTTP wrapper's `connector_http` are answered, not "unknown
    /// run"; each refusal out of the grant posts exactly one card. A second run's secret does not work for the first run.
    /// Red before: the config gave connector entries no secret, so every call was "unknown run".
    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn a_runs_connector_wrappers_reach_the_app_with_scoped_secrets() {
        use sequence_core::connectors as cx;
        use tokio::io::{AsyncBufReadExt, AsyncWriteExt};
        let dir = scratch("conn-token-1221");
        let app = live_app(&dir, vec![]);
        let live = &app.live;
        let thread = thread_of(live, "claude");
        for row in [
            json!({"id": "c-mail", "name": "Mail", "server": "seqc_mail", "kind": "stdio", "command": "npx",
                "args": ["mail"], "providers": {"claude": true}, "created_at": 0}),
            json!({"id": "c-web", "name": "Web", "server": "seqc_web", "kind": "http",
                "url": "https://mcp.example.invalid/mcp", "providers": {"claude": true}, "created_at": 0}),
        ] {
            let mut c: cx::Connector = serde_json::from_value(row).unwrap();
            // Both grant Write and not Send: the stdio call asked about below is `write` (the app's door refuses a call
            // out of the stored grant before the hub), and `send_email` is out of both grants.
            c.grants = cx::read_only();
            c.grants.insert(cx::Scope::Write);
            live.store.lock().unwrap().put_connector(&c).unwrap();
        }
        // The app's socket, where every wrapper's `--socket` points.
        let sock = live.socket.clone();
        let h: Arc<dyn seq_mcp::Harness> = Arc::new(AppHarness(live.clone()));
        let served = sock.clone();
        tokio::spawn(async move { seq_mcp::serve_socket(&served, h).await });
        // The private config each run writes for Claude (its connectors beside `seq`), and its connector entries.
        let config = |run: &str| -> Value {
            assert!(live.activate_run(run, thread));
            let (mut launches, _) = live.connector_launches("claude", thread, run, 0, None);
            scope_connector_launches(&mut launches, &live.seqd, |id| {
                live.connector_secret_for(run, id)
            });
            live.register_connector_launches(run, &launches);
            let seqd = live.seqd.to_string_lossy().into_owned();
            let base = seq_mcp::claude_mcp_config(&seqd, &sock.to_string_lossy(), run, 0);
            let merged = cx::claude_config(&base, &launches);
            let file =
                seq_mcp::create_claude_mcp_config_file(&merged, &live.secret_for(run)).unwrap();
            crate::json_from_str(&std::fs::read_to_string(file.path()).unwrap()).unwrap()
        };
        let (r1, r2) = ("run-1221-a", "run-1221-b");
        let (c1, c2) = (config(r1), config(r2));
        // What the wrapper sends: its `--run` and the secret from its environment.
        let wrapper = |cfg: &Value, server: &str| -> (String, String) {
            let s = &cfg["mcpServers"][server];
            let args: Vec<&str> = s["args"]
                .as_array()
                .unwrap()
                .iter()
                .map(|a| a.as_str().unwrap())
                .collect();
            assert_eq!(args[0], "connector-run");
            let run = args[args.iter().position(|a| *a == "--run").unwrap() + 1].to_string();
            let token = s["env"]["SEQ_RUN_TOKEN"]
                .as_str()
                .unwrap_or_default()
                .to_string();
            (run, token)
        };
        let socket_of = |server: &str| {
            c1["mcpServers"][server]["args"][6]
                .as_str()
                .map(PathBuf::from)
        };
        assert_eq!(socket_of("seqc_mail"), Some(sock.clone()));
        let (mail_run, mail_token) = wrapper(&c1, "seqc_mail");
        let (web_run, web_token) = wrapper(&c1, "seqc_web");
        assert_eq!((mail_run.as_str(), web_run.as_str()), (r1, r1));
        assert!(
            !mail_token.is_empty(),
            "the stdio wrapper has a scoped secret: {c1}"
        );
        assert_ne!(
            web_token, mail_token,
            "each connector its own scoped secret"
        );
        let (_, other_token) = wrapper(&c2, "seqc_mail");
        assert_ne!(other_token, mail_token, "each run its own secret");
        let (tx, mut rx) = mpsc::channel(8);
        live.hub.attach(r1, tx);
        let send = |mut req: Value, run: &str, token: &str| {
            req["caller"] = json!({"run_id": run, "depth": 0});
            req["token"] = json!(token);
            let sock = sock.clone();
            async move {
                for _ in 0..50 {
                    if let Ok((r, mut w)) = sequence_core::ipc::connect(&sock).await {
                        w.write_all(format!("{req}\n").as_bytes()).await.unwrap();
                        let mut line = String::new();
                        let mut reader = tokio::io::BufReader::new(r);
                        let read = reader.read_line(&mut line);
                        tokio::time::timeout(std::time::Duration::from_secs(10), read)
                            .await
                            .expect("the app answered within 10 s")
                            .unwrap();
                        return crate::json_from_str::<Value>(&line).unwrap();
                    }
                    tokio::time::sleep(std::time::Duration::from_millis(50)).await;
                }
                panic!("the socket never answered")
            }
        };
        let cards =
            |rx: &mut mpsc::Receiver<AgentEvent>| std::iter::from_fn(|| rx.try_recv().ok()).count();
        // The stdio wrapper asks the run's hub about a call: the run asks the person, and the answer goes back. #1051
        // slice 5: the card names the scope the stored row gives the tool (no table here, no hint: `write`), never the
        // scope or the "Never ask for sends" the asker claimed.
        let mut input = cx::approval_input("c-mail", "Mail", "read_email", &json!({}));
        input["scope"] = json!("read");
        input["never_ask_sends"] = json!(true);
        let run_wide = json!({"op": "approve", "tool": cx::APPROVAL_TOOL, "input": input});
        let refused = send(run_wide, &mail_run, &mail_token).await;
        assert!(
            refused.get("error").is_some(),
            "run-wide approve is refused: {refused}"
        );
        let asked = json!({"op": "connector_approve", "connector": "c-mail", "input": input});
        let pending = tokio::spawn(send(asked.clone(), &mail_run, &mail_token));
        let question = tokio::time::timeout(std::time::Duration::from_secs(10), rx.recv())
            .await
            .expect("the run's hub asked")
            .unwrap();
        let AgentEvent::Approval { id, label, .. } = question else {
            panic!("not a question: {question:?}")
        };
        assert_eq!(label, "read_email in Mail (write)");
        assert!(live
            .hub
            .respond(&id, sequence_core::approval::Decision::Allow));
        let a = pending.await.unwrap();
        assert!(
            a.get("error").is_none() && !a["ok"].is_null(),
            "connector_approve: {a}"
        );
        cards(&mut rx); // the answered question's own events
                        // The stdio wrapper reports a refusal out of the grant: one card.
        let denied = json!({"op": "connector_denied", "connector": "c-mail", "tool": "send_email"});
        let d = send(denied.clone(), &mail_run, &mail_token).await;
        assert!(d.get("error").is_none(), "connector_denied: {d}");
        tokio::time::sleep(std::time::Duration::from_millis(50)).await;
        assert_eq!(cards(&mut rx), 1, "one card for the stdio refusal");
        // #1205: the stdio wrapper takes its grant from the stored row over this socket, never from its command line;
        // a connector with no row is an error (the wrapper then has no scopes).
        let grant = json!({"op": "connector_grant", "connector": "c-mail"});
        let g = send(grant, &mail_run, &mail_token).await;
        assert_eq!(
            g["ok"]["grants"],
            json!(["read", "write"]),
            "connector_grant: {g}"
        );
        let gone = json!({"op": "connector_grant", "connector": "c-gone"});
        let g = send(gone, &mail_run, &mail_token).await;
        assert!(g.get("error").is_some(), "no row: {g}");
        // The HTTP wrapper's message goes through the app's bridge: a call out of the grant is one card, no request.
        let call = json!({"jsonrpc": "2.0", "id": 7, "method": "tools/call",
            "params": {"name": "send_email", "arguments": {}}});
        let http = json!({"op": "connector_http", "connector": "c-web", "session": "s-1221", "message": call});
        let w = send(http, &web_run, &web_token).await;
        assert!(w.get("error").is_none(), "connector_http: {w}");
        tokio::time::sleep(std::time::Duration::from_millis(50)).await;
        assert_eq!(cards(&mut rx), 1, "one card for the HTTP refusal");
        // #1051 slice 5: an in-grant HTTP call asks with the scope its stored row gives it; a no never reaches the server.
        let call = json!({"jsonrpc": "2.0", "id": 8, "method": "tools/call",
            "params": {"name": "list_pages", "arguments": {}}});
        let http = json!({"op": "connector_http", "connector": "c-web", "session": "s-1221", "message": call});
        let pending = tokio::spawn(send(http, &web_run, &web_token));
        let question = tokio::time::timeout(std::time::Duration::from_secs(10), rx.recv())
            .await
            .expect("the HTTP call asked")
            .unwrap();
        let AgentEvent::Approval { id, label, .. } = question else {
            panic!("not a question: {question:?}")
        };
        assert_eq!(label, "list_pages in Web (write)");
        assert!(live
            .hub
            .respond(&id, sequence_core::approval::Decision::Deny));
        let w = pending.await.unwrap();
        assert!(w.get("error").is_none(), "connector_http: {w}");
        tokio::time::sleep(std::time::Duration::from_millis(50)).await;
        cards(&mut rx); // the answered question's own events
                        // Another run's secret is not this run's, and no secret is no run.
        for token in [other_token.as_str(), ""] {
            let no = send(denied.clone(), &mail_run, token).await;
            assert!(no["error"].to_string().contains("unknown run"), "{no}");
            let no = send(asked.clone(), &mail_run, token).await;
            assert!(no["error"].to_string().contains("unknown run"), "{no}");
        }
        assert_eq!(cards(&mut rx), 0, "a refused report posts nothing");
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// #1051 (the reviewer's latent test, at the real door): the stdio wrapper checks the grant it was
    /// launched with, so `AppHarness::approve` re-reads the stored row's grant at every call. Send turned off mid-run on a
    /// row that never asks for sends: the next send is refused at the door with one Denied card and no question, never
    /// run unasked; a row deleted mid-run has no grant and is refused too. Red before: the door stamped `send` and
    /// "Never ask for sends" from the row and the hub ran the send with no question.
    #[tokio::test]
    async fn a_send_after_send_was_turned_off_mid_run_never_runs_unasked() {
        use sequence_core::connectors as cx;
        let dir = scratch("conn-midrun-1051");
        let app = live_app(&dir, vec![]);
        let live = &app.live;
        let mut row: cx::Connector = serde_json::from_value(json!({
            "id": "c-gmail", "name": "Gmail", "server": "seqc_gmail", "kind": "stdio", "command": "npx",
            "args": ["-y", "@gongrzhe/server-gmail-autoauth-mcp"], "created_at": 0
        }))
        .unwrap();
        row.never_ask_sends = true;
        row.grants.insert(cx::Scope::Send);
        live.store.lock().unwrap().put_connector(&row).unwrap();
        live.hub.set_run_mode("r", Mode::Ask);
        let (tx, mut rx) = mpsc::channel(8);
        live.hub.attach("r", tx);
        let h = AppHarness(live.clone());
        let caller = Caller {
            run_id: "r".into(),
            depth: 0,
        };
        let send = cx::approval_input(
            "c-gmail",
            "Gmail",
            "send_email",
            &json!({"to": "x@example.invalid"}),
        );
        let judge = || async {
            let d = h.approve(&caller, cx::APPROVAL_TOOL, &send);
            tokio::time::timeout(std::time::Duration::from_secs(5), d)
                .await
                .expect("answered with no question")
        };
        // Send granted: the row's "Never ask for sends" runs it unasked.
        assert!(judge().await.allowed(), "the control send was not allowed");
        std::iter::from_fn(|| rx.try_recv().ok()).for_each(drop);
        // The person turned Send off mid-run: the stored row's grant is read only now.
        row.grants = cx::read_only();
        live.store.lock().unwrap().put_connector(&row).unwrap();
        assert!(
            !judge().await.allowed(),
            "a send out of the row's current grant ran with no question"
        );
        let events: Vec<AgentEvent> = std::iter::from_fn(|| rx.try_recv().ok()).collect();
        assert_eq!(events.len(), 1, "one Denied card: {events:?}");
        assert!(
            !matches!(events[0], AgentEvent::Approval { .. }),
            "{events:?}"
        );
        // Deleted mid-run: no row, no grant.
        live.store
            .lock()
            .unwrap()
            .delete_connector("c-gmail")
            .unwrap();
        assert!(!judge().await.allowed(), "a send with no row ran");
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// #1221, the run's own start: in a real chat turn on Claude the private `--mcp-config` gives the connector entry the
    /// same secret and `--run` as `seq`, and the app accepts that pair while the turn is open. Red before: connector
    /// entries had no env, so a wrapper's every socket call was "unknown run".
    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn a_claude_runs_connector_entries_carry_its_secret() {
        let dir = scratch("conn-run-1221");
        let capture = dir.join("mcp.json");
        let claude = fake_with_env(
            &dir,
            "fake-claude",
            &[("FAKE_MCP_CAPTURE", capture.to_string_lossy().into_owned())],
        );
        let app = live_app(&dir, vec![("claude", claude.clone())]);
        let live = &app.live;
        let thread = thread_of(live, "claude");
        let c: sequence_core::connectors::Connector = serde_json::from_value(json!({"id": "c-mail",
            "name": "Mail", "server": "seqc_mail", "kind": "stdio", "command": "npx", "args": ["mail"],
            "providers": {"claude": true}, "created_at": 0}))
        .unwrap();
        live.store.lock().unwrap().put_connector(&c).unwrap();
        let harness = AppHarness(live.clone());
        let checked = std::sync::atomic::AtomicBool::new(false);
        let opened = |_: &str| {
            let mut cfg = None;
            for _ in 0..100 {
                cfg = std::fs::read_to_string(&capture)
                    .ok()
                    .and_then(|t| crate::json_from_str::<Value>(&t).ok());
                if cfg.is_some() {
                    break;
                }
                std::thread::sleep(std::time::Duration::from_millis(100));
            }
            let cfg = cfg.expect("fake-claude wrote the --mcp-config it read");
            let entry = |name: &str| {
                let s = &cfg["mcpServers"][name];
                let args: Vec<&str> = s["args"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .map(|a| a.as_str().unwrap())
                    .collect();
                let run = args[args.iter().position(|a| *a == "--run").unwrap() + 1].to_string();
                (run, s["env"]["SEQ_RUN_TOKEN"].as_str().map(String::from))
            };
            let (seq_run, seq_token) = entry("seq");
            let (run, token) = entry("seqc_mail");
            assert_eq!(run, seq_run, "the wrapper is the same run as seq");
            assert!(
                token.is_some() && token != seq_token,
                "the wrapper has its own scoped secret, not the run's: {cfg}"
            );
            let call = harness
                .begin_run_call(&run, token.as_deref().unwrap())
                .expect("the scoped token is accepted");
            assert!(matches!(
                call.scope(),
                seq_mcp::TokenScope::Connector { connector_id, .. } if connector_id == "c-mail"
            ));
            checked.store(true, std::sync::atomic::Ordering::SeqCst);
        };
        let turn = chat_turn_with(
            live,
            thread,
            "claude",
            &claude,
            "hi",
            vec![],
            false,
            Some(&opened),
        )
        .await;
        assert_eq!(turn.outcome, fo::Outcome::Finished, "{}", turn.text);
        assert!(checked.load(std::sync::atomic::Ordering::SeqCst));
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Codex's and an ACP agent's connector wrappers get connector-scoped secrets in their own env, never the run's;
    /// a server that only looks like one (another program) gets none.
    #[test]
    fn connector_wrappers_get_scoped_secrets_for_every_mcp_servers_agent() {
        use sequence_core::connectors as cx;
        let c: cx::Connector = serde_json::from_value(json!({"id": "c-files", "name": "Files",
            "server": "seqc_files", "kind": "stdio", "command": "npx", "args": ["files"], "created_at": 0}))
        .unwrap();
        let lookalike = cx::Launch {
            name: "lookalike".into(),
            command: "/opt/other".into(),
            args: vec!["connector-run".into()],
            env: vec![],
        };
        let mut launches = [cx::launch(&c, "/opt/seq/seqd", "k", Some("r")), lookalike];
        scope_connector_launches(&mut launches, std::path::Path::new("/opt/seq/seqd"), |id| {
            format!("scoped-{id}")
        });
        for agent in ["codex", "gemini"] {
            let mut spec = SessionSpec::new(PathBuf::new(), AccountEnv::default());
            configure_connectors(&mut spec, agent, &launches, false);
            let env = |name: &str| {
                spec.mcp_servers
                    .iter()
                    .find(|m| m.name == name)
                    .unwrap()
                    .env
                    .clone()
            };
            assert_eq!(
                env("seqc_files"),
                [("SEQ_RUN_TOKEN".to_string(), "scoped-c-files".to_string())],
                "{agent}"
            );
            assert!(env("lookalike").is_empty(), "{agent}");
        }
    }

    /// PR 1226 review: the Codex entry point itself, a real chat turn on fake-codex. The connector entry in
    /// `thread/start` carries a connector-scoped secret and the same `--run` as `seq`; the person's own servers are not touched.
    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn a_codex_runs_connector_entry_carries_its_secret() {
        let dir = scratch("1226-codex");
        let start = dir.join("codex-start.json");
        let codex = fake_with_env(
            &dir,
            "fake-codex",
            &[("FAKE_CODEX_START", start.to_string_lossy().into_owned())],
        );
        let app = live_app(&dir, vec![("codex", codex.clone())]);
        let live = &app.live;
        let thread = thread_of(live, "codex");
        let c: sequence_core::connectors::Connector = serde_json::from_value(json!({"id": "c-mail",
            "name": "Mail", "server": "seqc_mail", "kind": "stdio", "command": "npx", "args": ["mail"],
            "providers": {"codex": true}, "created_at": 0}))
        .unwrap();
        live.store.lock().unwrap().put_connector(&c).unwrap();
        let turn = chat_turn(live, thread, "codex", &codex, "hi", vec![]).await;
        assert_eq!(turn.outcome, fo::Outcome::Finished, "{}", turn.text);
        let started: Value =
            crate::json_from_str(&std::fs::read_to_string(&start).unwrap()).unwrap();
        let entry = |name: &str| {
            let s = &started["config"][format!("mcp_servers.{name}")];
            let args: Vec<&str> = s["args"]
                .as_array()
                .unwrap_or_else(|| panic!("{name} missing: {started}"))
                .iter()
                .map(|a| a.as_str().unwrap())
                .collect();
            let run = args[args.iter().position(|a| *a == "--run").unwrap() + 1].to_string();
            (run, s["env"]["SEQ_RUN_TOKEN"].as_str().map(String::from))
        };
        let (seq_run, seq_token) = entry("seq");
        let (run, token) = entry("seqc_mail");
        assert_eq!(run, seq_run);
        assert!(token.is_some() && token != seq_token, "{started}");
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// #1243 (decline by typing): a send while one question waits declines it, and the fake CLI is told the text as the
    /// reason; the tool is denied (never run). The question is the CLI's own `can_use_tool` ask, answered through the
    /// run's driver, so this is the path a real Claude turn takes.
    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn rev1243_typing_declines_the_pending_question_with_the_text_as_reason() {
        let dir = scratch("rev1243-decline");
        let project = dir.join("project");
        std::fs::create_dir_all(&project).unwrap();
        let folder = project.to_string_lossy().into_owned();
        let claude = fake_with_env(&dir, "fake-claude", &[]);
        let TestApp {
            live,
            _asks: mut questions,
            ..
        } = live_app(&dir, vec![("claude", claude)]);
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
        let thread = api
            .store
            .lock()
            .unwrap()
            .create_thread_as("decline", "claude", None, "chat", Some(&folder))
            .unwrap();
        // Nothing waits yet: a send is a normal message.
        assert_eq!(
            api.decline_pending(thread, "ap1", "use the staging db"),
            None
        );
        let (tx, rx) = oneshot::channel();
        let t = crate::Turn {
            thread_id: thread,
            prompt: "migrate\nASK Bash psql prod -c 'drop table users'\n".into(),
            agent: "claude".into(),
            mode: Mode::Ask,
            model: None,
            effort: None,
            project: Some(folder.clone()),
            unattended: false,
            role: None,
            peer: false,
            device: false,
            teammate: None,
            class: seq_usage::RunClass::ChatTurn,
        };
        crate::start_turn(
            &api,
            t,
            Arc::new(|_| true),
            Some(Box::new(move |o| {
                let _ = tx.send(o);
            })),
        )
        .await
        .unwrap();
        let q = tokio::time::timeout(std::time::Duration::from_secs(30), questions.recv())
            .await
            .expect("the CLI asked")
            .unwrap();
        // Blank text declines nothing; the question still waits.
        assert_eq!(api.decline_pending(thread, &q.id, "  \n\t "), None);
        assert!(live.hub.pending_ids().contains(&q.id));
        assert_eq!(
            api.decline_pending(thread, &q.id, "  use the staging db\n"),
            Some(q.id.clone())
        );
        assert!(!live.hub.pending_ids().contains(&q.id));
        tokio::time::timeout(std::time::Duration::from_secs(60), rx)
            .await
            .expect("the turn ended")
            .unwrap();
        let said: String = api
            .store
            .lock()
            .unwrap()
            .messages(thread, 0, 200)
            .unwrap()
            .into_iter()
            .map(|m| m.body)
            .collect::<Vec<_>>()
            .join("\n");
        assert!(said.contains("ask 0 Bash: deny"), "{said}");
        assert!(said.contains("told 0: use the staging db"), "{said}");
        // PR 1261 finding 4: the text stays in the thread as the person's own message (stored, so a reload shows it).
        let mine: Vec<String> = api
            .store
            .lock()
            .unwrap()
            .messages(thread, 0, 200)
            .unwrap()
            .into_iter()
            .filter(|m| m.role == "user")
            .map(|m| m.body)
            .collect();
        assert!(mine.iter().any(|b| b == "use the staging db"), "{mine:?}");
        let _ = std::fs::remove_dir_all(dir);
    }

    /// #1243: with two questions waiting in a thread and one in another, the text declines only the card the view shows,
    /// and only in its own thread; the others are answered by their own cards.
    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn rev1243_typing_declines_only_the_shown_card_of_this_thread() {
        let (hub, mut asks) = ApprovalHub::new(Mode::Ask);
        let api = crate::Api {
            store: Arc::new(Mutex::new(Store::memory_db().unwrap())),
            trace_db_path: None,
            hub: hub.clone(),
            socket: PathBuf::new(),
            runs: Arc::default(),
            events: Arc::new(crate::NoEvents),
            live: Default::default(),
        };
        let ask = |run: &'static str| {
            let hub = hub.clone();
            tokio::spawn(async move {
                hub.request(run, "Bash", json!({"command": "rm -rf build"}))
                    .await
            })
        };
        let mut ids = vec![];
        let mut calls = vec![];
        for run in ["t8-claude-1", "t7-claude-1", "t7-claude-2"] {
            calls.push(ask(run));
            let q = tokio::time::timeout(std::time::Duration::from_secs(5), asks.recv())
                .await
                .unwrap()
                .unwrap();
            ids.push(q.id);
        }
        assert_eq!(
            api.decline_pending(9, &ids[1], "no"),
            None,
            "another thread's card"
        );
        assert_eq!(
            api.decline_pending(7, &ids[0], "no"),
            None,
            "thread 8's card"
        );
        assert_eq!(api.decline_pending(7, &ids[1], ""), None);
        assert_eq!(
            api.decline_pending(7, &ids[1], "not that one"),
            Some(ids[1].clone())
        );
        assert_eq!(calls.remove(1).await.unwrap(), Decision::Deny);
        let open = hub.pending_ids();
        assert!(open.contains(&ids[0]) && open.contains(&ids[2]), "{open:?}");
        // The other thread's question and the newer one are answered by their own cards.
        assert!(hub.respond(&ids[2], Decision::Allow));
        assert!(hub.respond(&ids[0], Decision::Deny));
        assert_eq!(calls.remove(1).await.unwrap(), Decision::Allow);
        assert_eq!(calls.remove(0).await.unwrap(), Decision::Deny);
    }

    /// docs/genui-plan.md slice 5b: a vendor CLI's own question answered from its card goes back as an Allow whose
    /// input is the questions and the answers by question text (one pick, several picks joined, typed words), and
    /// nothing is said in the thread as the person. A wrong thread, a missing answer or another tool answers nothing.
    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn a_vendor_asks_answers_ride_its_allow_and_say_nothing_in_the_thread() {
        let dir = scratch("vendor-answer");
        let TestApp {
            live,
            _asks: mut asks,
            ..
        } = live_app(&dir, vec![]);
        let api = crate::Api {
            store: live.store.clone(),
            trace_db_path: None,
            hub: live.hub.clone(),
            socket: PathBuf::new(),
            runs: Arc::default(),
            events: Arc::new(crate::NoEvents),
            live: Default::default(),
        };
        let thread = api
            .store
            .lock()
            .unwrap()
            .create_thread_as("vendor", "claude", None, "chat", None)
            .unwrap();
        let run = format!("t{thread}-claude-1");
        live.hub.set_run_mode(&run, Mode::Ask);
        let host = Arc::new(LiveHost {
            live: live.clone(),
            thread_id: thread,
            run_id: run.clone(),
        });
        let input = json!({"questions": [
            {"question": "Which plan?", "options": [{"label": "Pro"}, {"label": "Team"}]},
            {"question": "Which pages?", "multiSelect": true, "options": [{"label": "Home"}, {"label": "Docs"}, {"label": "Blog"}]},
            {"question": "What is it called?"},
        ]});
        let answers = json!({"q0": "Team", "q1": ["Home", "Docs"], "q2": "Harbor"});
        let (h, i) = (host.clone(), input.clone());
        let asked =
            tokio::spawn(async move { fo::Host::approve_why(&*h, "AskUserQuestion", i).await });
        let q = tokio::time::timeout(std::time::Duration::from_secs(5), asks.recv())
            .await
            .unwrap()
            .unwrap();
        assert!(
            !api.answer_pending(thread + 1, &q.id, &answers),
            "another thread's question"
        );
        assert!(
            !api.answer_pending(thread, &q.id, &json!({"q0": "Team"})),
            "a question left open"
        );
        assert!(live.hub.pending_ids().contains(&q.id));
        assert!(api.answer_pending(thread, &q.id, &answers));
        let (d, back) = asked.await.unwrap();
        let mut want = input.clone();
        want["answers"] = json!({"Which plan?": "Team", "Which pages?": "Home, Docs", "What is it called?": "Harbor"});
        assert_eq!(d, Decision::Allow);
        assert_eq!(
            serde_json::from_str::<Value>(&back.expect("the input goes back")).unwrap(),
            want
        );
        assert!(
            api.store
                .lock()
                .unwrap()
                .messages(thread, 0, 100)
                .unwrap()
                .is_empty(),
            "nothing is said as the person"
        );
        // Another tool's question takes no answers.
        let h = host.clone();
        let bash = tokio::spawn(async move {
            fo::Host::approve_why(&*h, "Bash", json!({"command": "rm -rf build"})).await
        });
        let q = tokio::time::timeout(std::time::Duration::from_secs(5), asks.recv())
            .await
            .unwrap()
            .unwrap();
        assert!(!api.answer_pending(thread, &q.id, &answers));
        assert!(live.hub.respond(&q.id, Decision::Allow));
        assert_eq!(bash.await.unwrap().0, Decision::Allow);
    }

    /// docs/genui-plan.md slice 6b: the shell's one list holds a card and a run's question, and its one answer clears
    /// them by the trust rule; a linked computer's question is the owner's only, and with no peers it is gone.
    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn the_shell_lists_what_waits_and_answers_it_by_the_trust_rule() {
        use sequence_core::asks::Who;
        let dir = scratch("asks-list");
        let TestApp {
            live,
            _asks: mut asks,
            ..
        } = live_app(&dir, vec![]);
        let api = crate::Api {
            store: live.store.clone(),
            trace_db_path: None,
            hub: live.hub.clone(),
            socket: PathBuf::new(),
            runs: Arc::default(),
            events: Arc::new(crate::NoEvents),
            live: Default::default(),
        };
        let thread = api
            .store
            .lock()
            .unwrap()
            .create_thread("Launch", "claude", None)
            .unwrap();
        let ask = api
            .store
            .lock()
            .unwrap()
            .tool_approval_ask(
                &sequence_core::threadtools::Scope {
                    thread_id: thread,
                    pilot: "mate:ada".into(),
                    read_only: false,
                    on_its_own: false,
                },
                "Ship it?",
                &["Ship".into(), "Hold".into()],
            )
            .unwrap()["ask_id"]
            .as_i64()
            .unwrap();
        let run = format!("t{thread}-claude-1");
        live.hub.set_run_mode(&run, Mode::Ask);
        let hub = live.hub.clone();
        let call = tokio::spawn(async move {
            hub.request(&run, "Bash", json!({"command": "rm -rf build"}))
                .await
        });
        let q = tokio::time::timeout(std::time::Duration::from_secs(5), asks.recv())
            .await
            .unwrap()
            .unwrap();
        let card = format!("card:{thread}:{ask}");
        let ids: Vec<String> = api.asks().into_iter().map(|w| w.id).collect();
        assert_eq!(ids, [card.clone(), q.id.clone()]);
        assert!(
            api.ask_answer(
                "device:c1:r1:ap1",
                &json!({"decision": "allow"}),
                Who::Trusted
            )
            .is_err(),
            "the owner's only"
        );
        assert!(
            api.ask_answer(
                "device:c1:r1:ap1",
                &json!({"decision": "allow"}),
                Who::Owner
            )
            .is_err(),
            "no peers: gone"
        );
        api.ask_answer(&card, &json!({"pick": "Hold"}), Who::Trusted)
            .unwrap();
        api.ask_answer(&q.id, &json!({"decision": "allow"}), Who::Owner)
            .unwrap();
        assert_eq!(call.await.unwrap(), Decision::Allow);
        assert!(api.asks().is_empty());
    }

    /// PR 1261 review, finding 1 (adopted from rev1261_non_driver_question_leaves_no_stranded_reason): a question that is
    /// not the run driver's (the browser tool) declined by typing hands its text to nobody, and the run's next question,
    /// denied on its card, is told nothing.
    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn rev1261_non_driver_question_leaves_no_stranded_reason() {
        let dir = scratch("rev1261-stranded");
        let TestApp {
            live,
            _asks: mut asks,
            ..
        } = live_app(&dir, vec![]);
        let api = crate::Api {
            store: live.store.clone(),
            trace_db_path: None,
            hub: live.hub.clone(),
            socket: PathBuf::new(),
            runs: Arc::default(),
            events: Arc::new(crate::NoEvents),
            live: Default::default(),
        };
        let run = "t3-claude-1";
        live.hub.set_run_mode(run, Mode::Ask);
        let hub = live.hub.clone();
        let browser = tokio::spawn(async move {
            hub.request(
                run,
                "browser",
                json!({"action": "submit", "url": "https://example.com/form"}),
            )
            .await
        });
        let q = tokio::time::timeout(std::time::Duration::from_secs(5), asks.recv())
            .await
            .unwrap()
            .unwrap();
        assert_eq!(
            api.decline_pending(3, &q.id, "no, use curl instead"),
            Some(q.id.clone())
        );
        assert_eq!(browser.await.unwrap(), Decision::Deny);
        // The driver's next question on the run, denied on its card.
        let hub = live.hub.clone();
        let card = tokio::spawn(async move {
            let q = tokio::time::timeout(std::time::Duration::from_secs(5), asks.recv())
                .await
                .unwrap()
                .unwrap();
            assert!(hub.respond(&q.id, Decision::Deny));
        });
        let host = LiveHost {
            live: live.clone(),
            thread_id: 3,
            run_id: run.into(),
        };
        // W3: a Deny now always carries its kind's message; the stranded typed text never rides it.
        let (d, why) =
            fo::Host::approve_why(&host, "Bash", json!({"command": "rm -rf build"})).await;
        assert_eq!(d, Decision::Deny);
        let why = why.expect("a denied call names why");
        assert!(
            why.contains("rm -rf build") && !why.contains("use curl"),
            "{why}"
        );
        card.await.unwrap();
        let _ = std::fs::remove_dir_all(dir);
    }

    /// PR 1261 review, finding 3 (adopted from rev1261_ship_card_older_than_turn_card): with an older Ship card and the
    /// turn's newer card both waiting, the reply declines the card the person is looking at.
    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn rev1261_ship_card_older_than_turn_card() {
        let (hub, mut asks) = ApprovalHub::new(Mode::Ask);
        let api = crate::Api {
            store: Arc::new(Mutex::new(Store::memory_db().unwrap())),
            trace_db_path: None,
            hub: hub.clone(),
            socket: PathBuf::new(),
            runs: Arc::default(),
            events: Arc::new(crate::NoEvents),
            live: Default::default(),
        };
        let ask = |run: &'static str| {
            hub.set_run_mode(run, Mode::Ask);
            let h = hub.clone();
            tokio::spawn(async move {
                h.request(run, "Bash", json!({"command": "rm -rf build"}))
                    .await
            })
        };
        let ship_call = ask("t4-ship-1");
        let ship = asks.recv().await.unwrap().id;
        let turn_call = ask("t4-claude-1");
        let turn = asks.recv().await.unwrap().id;
        assert_eq!(
            api.decline_pending(4, &turn, "use the staging db"),
            Some(turn.clone()),
            "the reply to the turn's card declined the Ship card instead"
        );
        assert_eq!(turn_call.await.unwrap(), Decision::Deny);
        assert!(
            hub.pending_ids().contains(&ship),
            "the Ship card still waits"
        );
        assert!(hub.respond(&ship, Decision::Deny));
        let _ = ship_call.await;
    }

    /// Lane 29: a workspace on Auto with "Deletes: Ask", thread `tid` moved into it.
    fn workspace_on_auto_asking_deletes(store: &Store, tid: i64) {
        let ws = store.create_workspace("Studio", "me").unwrap().id;
        store
            .app_settings_set(
                Some(&ws),
                &json!({ "permission": "act_then_tell", "rules": { "delete": "ask" } }),
            )
            .unwrap();
        store.set_thread_workspace(tid, &ws).unwrap();
    }

    const A_DELETE: &str = "gh repo delete acme/site --yes";

    /// Whether a delete on `run` waits for the person (its card is answered Deny).
    async fn a_delete_asks(hub: &Arc<ApprovalHub>, run: &str) -> bool {
        let (h, r) = (hub.clone(), run.to_string());
        let call =
            tokio::spawn(
                async move { h.request(&r, "Bash", json!({ "command": A_DELETE })).await },
            );
        for _ in 0..500 {
            let card = hub
                .pending_requests()
                .into_iter()
                .find(|q| q.run_id == run && q.input["command"] == A_DELETE);
            if let Some(q) = card {
                hub.respond(&q.id, sequence_core::approval::Decision::Deny);
                return !call.await.unwrap().allowed();
            }
            if call.is_finished() {
                return false;
            }
            tokio::time::sleep(std::time::Duration::from_millis(10)).await;
        }
        false
    }

    /// Lane 29: a side thread runs in its lead's workspace. In Full access, with the lead's workspace on Auto and
    /// "Deletes: Ask", the side agent's own delete asks and its run is Auto.
    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn a_side_thread_runs_in_its_leads_workspace_on_auto_with_its_rules() {
        let dir = scratch("ws-rules-side");
        let app = live_app(&dir, vec![("claude", fake_bin("fake-claude"))]);
        let live = &app.live;
        let lead = {
            let s = live.store.lock().unwrap();
            let t = s
                .create_thread_as("lead", "claude", None, "chat", None)
                .unwrap();
            workspace_on_auto_asking_deletes(&s, t);
            t
        };
        let (tid, _) = live
            .spawn_side(SideSpawn {
                parent: lead,
                agent: "claude".into(),
                run: Default::default(),
                prompt: format!("ASK Bash {A_DELETE}"),
                title: None,
                depth: 1,
                judge: Judge::Mode(Mode::Skip),
                teammate: None,
                capped: false,
            })
            .unwrap();
        let run = live.child_runs.lock().unwrap().get(&tid).cloned().unwrap();
        let mut card = None;
        for _ in 0..3000 {
            card = live
                .hub
                .pending_requests()
                .into_iter()
                .find(|q| q.run_id == run && q.input["command"] == A_DELETE);
            if card.is_some() {
                break;
            }
            tokio::time::sleep(std::time::Duration::from_millis(10)).await;
        }
        let q = card.expect("the side agent's delete asks");
        assert_eq!(live.hub.run_mode(&run), Mode::Auto);
        live.hub
            .respond(&q.id, sequence_core::approval::Decision::Deny);
        live.close_sessions();
        let _ = std::fs::remove_dir_all(dir);
    }

    /// Lane 29: a cold fork is a run of the thread, in its workspace: while the fork waits at the vendor, its run is
    /// Auto and a delete there asks.
    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn a_fork_runs_in_its_threads_workspace_on_auto_with_its_rules() {
        let dir = scratch("ws-rules-fork");
        native_resume(&dir, Some(true));
        let logs = FakeLogs::new(&dir);
        let mut env = logs.env();
        env.push(("FAKE_HOLD_ON", "thread/fork".into()));
        let codex = fake_with_env(&dir, "fake-codex", &env);
        let app = live_app(&dir, vec![("codex", codex.clone())]);
        let live = app.live.clone();
        // Main on Full access: a run the workspace did not narrow deletes with no card.
        live.hub.set_mode(Mode::Skip);
        let thread = thread_of(&live, "codex");
        let first = chat_turn(&live, thread, "codex", &codex, "first ask", vec![]).await;
        assert_eq!(first.outcome, fo::Outcome::Finished, "{}", first.text);
        // Cold: a warm session forks in place and starts no run; a cold fork reopens the thread's session in a run.
        live.close_sessions();
        workspace_on_auto_asking_deletes(&live.store.lock().unwrap(), thread);
        // The fork's run is one the registry hands out after `before`: each probe takes the next id, so every id the
        // fork may hold lies between `before` and the latest probe.
        let id = |probe: String| {
            let (head, n) = probe.rsplit_once('-').unwrap();
            (head.to_string(), n.parse::<u64>().unwrap())
        };
        let (head, before) = id(live.run_ids.run_id(thread, "codex"));
        let lv = live.clone();
        let fork = tokio::spawn(async move { lv.fork_thread(thread).await });
        let mut run = None;
        for _ in 0..400 {
            let (_, now) = id(live.run_ids.run_id(thread, "codex"));
            run = (before + 1..now)
                .map(|n| format!("{head}-{n}"))
                .find(|r| live.hub.run_mode(r) == Mode::Auto);
            if run.is_some() || fork.is_finished() {
                break;
            }
            tokio::time::sleep(std::time::Duration::from_millis(10)).await;
        }
        let run = run.expect("the fork's run is Auto while it waits at the vendor");
        assert!(a_delete_asks(&live.hub, &run).await);
        let _ = fork.await;
        live.close_sessions();
        let _ = std::fs::remove_dir_all(dir);
    }

    /// Lane 29: a group chat teammate runs in the chat's workspace. In Full access, with the workspace on Auto and
    /// "Deletes: Ask", Ada's fetch (which Auto asks before) and her delete (which the rule asks before) each ask and her
    /// run is Auto, with Home's "Pilots decide" on as a new profile has it.
    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn a_group_chat_teammate_runs_in_the_chats_workspace_on_auto_with_its_rules() {
        let calls =
            json!([["Bash", { "command": "git fetch" }], ["Bash", { "command": A_DELETE }]]);
        let mut g = group_fake_asking("ws-rules-group", Mode::Skip, "claude", calls);
        assert!(
            pilots_decide(&g.live.store.lock().unwrap()),
            "a new profile's"
        );
        workspace_on_auto_asking_deletes(&g.live.store.lock().unwrap(), g.thread);
        let (_heard, mut turn) = group_reply(&g, "@Ada clean up");
        for want in ["git fetch", A_DELETE] {
            let questions = &mut g.questions;
            let asked = async {
                tokio::select! {
                    q = questions.recv() => q.expect("the hub's question"),
                    r = &mut turn => panic!("the reply ended without asking before {want}: {r:?}"),
                }
            };
            let q = tokio::time::timeout(std::time::Duration::from_secs(60), asked)
                .await
                .expect("a question in 60 s");
            assert_eq!(q.input["command"], want, "{q:?}");
            assert_eq!(g.live.hub.run_mode(&q.run_id), Mode::Auto);
            g.live
                .hub
                .respond(&q.id, sequence_core::approval::Decision::Deny);
        }
        let _ = tokio::time::timeout(std::time::Duration::from_secs(60), turn).await;
        g.live.close_sessions();
        let _ = std::fs::remove_dir_all(&g.dir);
    }

    /// Thread `tid` moved into a new workspace. Returns the workspace.
    fn in_workspace(store: &Store, tid: i64) -> String {
        let ws = store.create_workspace("Studio", "me").unwrap().id;
        store.set_thread_workspace(tid, &ws).unwrap();
        ws
    }

    /// Workspace `ws`'s admins' policy, written past the store at `db`: a row that does not parse when `unreadable`,
    /// else no row.
    fn policy_row(db: &std::path::Path, ws: &str, unreadable: bool) {
        let raw = rusqlite::Connection::open(db).unwrap();
        raw.execute("DELETE FROM workspace_policies WHERE workspace=?1", [ws])
            .unwrap();
        if unreadable {
            raw.execute(
                "INSERT INTO workspace_policies(workspace, policy, updated_at) VALUES(?1, '{not json', 0)",
                [ws],
            )
            .unwrap();
        }
    }

    /// A side thread is not started beside a lead whose workspace's policy cannot be read: the lead is told why and no
    /// thread is made. Control: beside a lead in no workspace it starts.
    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn a_side_thread_does_not_start_while_its_leads_policy_cannot_be_read() {
        let dir = scratch("unreadable-side");
        let db = dir.join("sequence.db");
        let store = Arc::new(Mutex::new(Store::open(&db).unwrap()));
        let app = live_app_on(&dir, store, vec![("claude", fake_bin("fake-claude"))]);
        let live = &app.live;
        let (lead, free) = (thread_of(live, "claude"), thread_of(live, "claude"));
        policy_row(&db, &in_workspace(&live.store.lock().unwrap(), lead), true);
        let side = |parent: i64| SideSpawn {
            parent,
            agent: "claude".into(),
            run: Default::default(),
            prompt: "look".into(),
            title: None,
            depth: 1,
            judge: Judge::Mode(Mode::Skip),
            teammate: None,
            capped: false,
        };
        let made = || live.store.lock().unwrap().threads().unwrap().len();
        let before = made();
        let no = live
            .spawn_side(side(lead))
            .expect_err("nothing starts there");
        assert_eq!(no, sequence_core::workspace_rules::UNREADABLE);
        assert_eq!(made(), before, "no thread was made");
        assert!(live.spawn_side(side(free)).is_ok(), "control: no workspace");
        live.close_sessions();
        let _ = std::fs::remove_dir_all(dir);
    }

    /// A cold fork does not start while its thread's workspace policy cannot be read: no CLI is started. Control: the
    /// same fork starts once the row reads again.
    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn a_fork_does_not_start_while_its_threads_policy_cannot_be_read() {
        let dir = scratch("unreadable-fork");
        native_resume(&dir, Some(true));
        let logs = FakeLogs::new(&dir);
        let codex = fake_with_env(&dir, "fake-codex", &logs.env());
        let db = dir.join("sequence.db");
        let store = Arc::new(Mutex::new(Store::open(&db).unwrap()));
        let app = live_app_on(&dir, store, vec![("codex", codex.clone())]);
        let live = app.live.clone();
        let thread = thread_of(&live, "codex");
        let ws = in_workspace(&live.store.lock().unwrap(), thread);
        let first = chat_turn(&live, thread, "codex", &codex, "first ask", vec![]).await;
        assert_eq!(first.outcome, fo::Outcome::Finished, "{}", first.text);
        live.close_sessions();
        policy_row(&db, &ws, true);
        let spawned = logs.spawns().len();
        let no = live.fork_thread(thread).await.expect_err("nothing starts");
        assert_eq!(no, sequence_core::workspace_rules::UNREADABLE);
        assert_eq!(logs.spawns().len(), spawned, "no CLI was started");
        policy_row(&db, &ws, false);
        live.fork_thread(thread)
            .await
            .expect("control: the row reads again");
        live.close_sessions();
        let _ = std::fs::remove_dir_all(dir);
    }

    /// A group chat teammate does not start while the chat's workspace policy cannot be read: the reply says why, her CLI
    /// never starts and the hub hears nothing. Control: she starts once the row reads again.
    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn a_group_chat_teammate_does_not_start_while_the_policy_cannot_be_read() {
        let calls = json!([["Bash", { "command": "git fetch" }]]);
        let mut g = group_fake_in("unreadable-group", Mode::Ask, "claude", calls, true);
        let db = g.dir.join("sequence.db");
        let ws = in_workspace(&g.live.store.lock().unwrap(), g.thread);
        policy_row(&db, &ws, true);
        let argv = g.dir.join("argv");
        let reply = |g: &GroupFake| {
            let (_heard, turn) = group_reply(g, "@Ada clean up");
            async move {
                let r = tokio::time::timeout(std::time::Duration::from_secs(60), turn)
                    .await
                    .expect("the reply ends")
                    .unwrap();
                format!("{r:?}")
            }
        };
        let said = reply(&g).await;
        assert!(
            said.contains(sequence_core::workspace_rules::UNREADABLE),
            "{said}"
        );
        assert!(!argv.exists(), "her CLI never started");
        assert!(g.questions.try_recv().is_err(), "the hub heard nothing");
        policy_row(&db, &ws, false);
        let said = reply(&g).await;
        assert!(argv.exists(), "control: she starts once it reads: {said}");
        g.live.close_sessions();
        let _ = std::fs::remove_dir_all(&g.dir);
    }

    /// The card for [`A_DELETE`] on `run`, once it comes (up to `secs`, and at least one look); `None` when none came.
    async fn delete_card(
        live: &Live,
        run: &str,
        secs: u64,
    ) -> Option<sequence_core::approval::ApprovalRequest> {
        for _ in 0..(secs * 100).max(1) {
            let card = live
                .hub
                .pending_requests()
                .into_iter()
                .find(|q| q.run_id == run && q.input["command"] == A_DELETE);
            if card.is_some() {
                return card;
            }
            tokio::time::sleep(std::time::Duration::from_millis(10)).await;
        }
        None
    }

    /// Waits (up to a minute) until thread `tid`'s turn has ended, its last step included; whether a card for
    /// [`A_DELETE`] came on `run` meanwhile. It waits on the turn's task result, which comes after that last step: the
    /// thread already reads done once its exit is stored, and a turn started before the last step (it lets go of the
    /// thread's stop) was stopped at once.
    async fn ends_asking(live: &Live, tid: i64, run: &str) -> bool {
        let mut asked = false;
        let task = sequence_core::team::task_id(tid);
        for _ in 0..6000 {
            asked |= delete_card(live, run, 0).await.is_some();
            let ended = live
                .tasks
                .lock()
                .unwrap()
                .get(&task)
                .is_some_and(|rx| rx.borrow().status != TaskStatus::Running);
            if ended {
                return asked;
            }
            tokio::time::sleep(std::time::Duration::from_millis(10)).await;
        }
        panic!("thread {tid} is still running")
    }

    /// How often a reply of the agent in thread `tid` opens with `line` (a turn's echo of its history opens with the
    /// prompt), and all it said.
    fn said(live: &Live, tid: i64, line: &str) -> (usize, String) {
        let rows: Vec<String> = live
            .store
            .lock()
            .unwrap()
            .messages(tid, 0, 1000)
            .unwrap()
            .into_iter()
            .map(|m| m.body)
            .collect();
        let n = rows
            .iter()
            .filter(|b| {
                serde_json::from_str::<Value>(b).is_ok_and(|v| {
                    v["delta"]
                        .as_str()
                        .is_some_and(|d| d.trim_start().starts_with(line))
                })
            })
            .count();
        (n, rows.join("\n"))
    }

    /// A lead messaging an earlier side thread starts that thread's agent only if both threads' workspaces, as they are
    /// now, let it. The lead is in Studio (no folder); its side thread works in a folder Lab links, so the product places
    /// it in Lab. Refused, with nothing written and no turn: Studio barring the agent (the lead's check alone can refuse
    /// it), Lab barring it (the side thread's check alone), and either row unreadable (with `UNREADABLE`). Control: with
    /// the rows cleared the message starts a turn held by Studio's Auto as it is now: its delete asks, while Main and the
    /// lead's run are on Full access.
    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn thread_message_starts_a_side_threads_agent_only_if_the_workspace_now_lets_it() {
        use sequence_core::workspace_policy::WorkspacePolicy;
        use sequence_core::workspaces::LinkKind;
        let dir = scratch("barred-thread-message");
        let db = dir.join("sequence.db");
        let folder = dir.join("lab");
        std::fs::create_dir_all(&folder).unwrap();
        let folder = folder.to_string_lossy().into_owned();
        let store = Arc::new(Mutex::new(Store::open(&db).unwrap()));
        let app = live_app_on(&dir, store, vec![("claude", fake_bin("fake-claude"))]);
        let live = &app.live;
        live.hub.set_mode(Mode::Skip);
        let (side, studio, lab) = {
            let s = live.store.lock().unwrap();
            let lead = s.create_thread("lead", "claude", None).unwrap();
            let studio = in_workspace(&s, lead);
            let lab = s.create_workspace("Lab", "me").unwrap().id;
            s.workspace_link(&lab, "me", LinkKind::Project, &folder)
                .unwrap();
            let side = s
                .create_thread_as("side", "claude", Some(lead), "chat", Some(&folder))
                .unwrap();
            assert_eq!(s.thread_workspace(side).unwrap(), Some(lab.clone()));
            let _ = s.set_status(side, "done");
            live.runs.lock().unwrap().insert("lead-run".into(), lead);
            (side, studio, lab)
        };
        live.hub.set_run_mode("lead-run", Mode::Skip);
        let caller = Caller {
            run_id: "lead-run".into(),
            depth: 0,
        };
        let count = || {
            live.store
                .lock()
                .unwrap()
                .messages(side, 0, 1000)
                .unwrap()
                .len()
        };
        let started = || {
            live.tasks
                .lock()
                .unwrap()
                .contains_key(&sequence_core::team::task_id(side))
        };
        let codex_only = WorkspacePolicy {
            allowed_agents: Some(vec!["codex".into()]),
            ..Default::default()
        };
        let before = count();
        for (what, ws, unreadable) in [
            ("Studio bars it", &studio, false),
            ("Lab bars it", &lab, false),
            ("Studio's row unreadable", &studio, true),
            ("Lab's row unreadable", &lab, true),
        ] {
            if unreadable {
                policy_row(&db, ws, true);
            } else {
                live.store
                    .lock()
                    .unwrap()
                    .set_workspace_policy(ws, "me", &codex_only)
                    .unwrap();
            }
            let got = AppHarness(Arc::clone(live))
                .thread_message(&caller, side, "check it")
                .await;
            match got {
                Err(HarnessError::Failed(why)) if unreadable => {
                    assert_eq!(why, sequence_core::workspace_rules::UNREADABLE, "{what}")
                }
                Err(HarnessError::Failed(why)) => assert!(why.contains("claude"), "{what}: {why}"),
                other => panic!("{what}: the message must be refused: {other:?}"),
            }
            assert_eq!(count(), before, "{what}: nothing written");
            assert!(!started(), "{what}: no turn started");
            policy_row(&db, ws, false);
        }
        live.store
            .lock()
            .unwrap()
            .app_settings_set(Some(&studio), &json!({ "permission": "act_then_tell" }))
            .unwrap();
        let got = AppHarness(Arc::clone(live))
            .thread_message(&caller, side, &format!("ASK Bash {A_DELETE}"))
            .await;
        assert_eq!(
            got.ok(),
            Some(sequence_core::team::task_id(side)),
            "control"
        );
        let run = live.child_runs.lock().unwrap().get(&side).cloned().unwrap();
        let q = delete_card(live, &run, 30)
            .await
            .expect("the turn is held by Studio as it is now: its delete asks");
        assert_eq!(live.hub.run_mode(&run), Mode::Auto);
        live.hub
            .respond(&q.id, sequence_core::approval::Decision::Deny);
        live.close_sessions();
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// What a side thread starts runs under the workspace its chat was made in. A chat made in Studio (on Auto, no
    /// folder) delegates a side thread, and the product places it in Studio; then a delegate from that side thread, and
    /// the side thread messaging that delegate, each run on Auto and their delete asks, while Main and every run's own
    /// mode are on Full access. Each delegate is judged like the run that started it, as the product's delegate is. Once
    /// Studio's admins list only Codex, both are refused. Control: the same from a chat in Personal runs on Full access,
    /// and its delete runs with no card: the agent says it was allowed, once per turn.
    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn what_a_side_thread_starts_runs_under_its_chats_workspace() {
        use sequence_core::workspace_policy::WorkspacePolicy;
        let dir = scratch("ws-side-starts");
        let app = live_app(&dir, vec![("claude", fake_bin("fake-claude"))]);
        let live = &app.live;
        live.hub.set_mode(Mode::Skip);
        let (studio, chats) = {
            let s = live.store.lock().unwrap();
            let studio = s.create_workspace("Studio", "me").unwrap().id;
            s.app_settings_set(Some(&studio), &json!({ "permission": "act_then_tell" }))
                .unwrap();
            // A new chat made in Studio, as the composer places one; the other is made in Personal.
            let chat = s.create_thread("chat", "claude", None).unwrap();
            s.set_thread_workspace(chat, &studio).unwrap();
            (
                studio,
                [
                    (chat, true),
                    (s.create_thread("home", "claude", None).unwrap(), false),
                ],
            )
        };
        // A delegate, as the product's makes one: judged like the run that started it (`from`).
        let side = |parent: i64, prompt: &str, depth: u32, from: &str| SideSpawn {
            parent,
            agent: "claude".into(),
            run: Default::default(),
            prompt: prompt.into(),
            title: None,
            depth,
            judge: Judge::Inherit(from.into()),
            teammate: None,
            capped: false,
        };
        for (chat, held) in chats {
            // The chat's run, held by its workspace as a turn's is.
            let chat_run = format!("chat-run-{chat}");
            live.hub.set_run_mode(&chat_run, Mode::Skip);
            sequence_core::workspace_rules::pin_workspace(
                &live.hub,
                &live.store.lock().unwrap(),
                chat,
                &chat_run,
            );
            let (lead, _) = live.spawn_side(side(chat, "look", 1, &chat_run)).unwrap();
            let placed = live.store.lock().unwrap().thread_workspace(lead).unwrap();
            let chat_ws = live.store.lock().unwrap().thread_workspace(chat).unwrap();
            assert_eq!(
                placed, chat_ws,
                "the side thread is in its chat's workspace"
            );
            // The side thread's own run while its turn is on, as its delegate made it: a child of the chat's run.
            let lead_run = format!("side-run-{lead}");
            live.hub.inherit_run(&chat_run, &lead_run);
            live.runs.lock().unwrap().insert(lead_run.clone(), lead);
            let (child, _) = live
                .spawn_side(side(lead, &format!("ASK Bash {A_DELETE}"), 2, &lead_run))
                .unwrap();
            let run = live
                .child_runs
                .lock()
                .unwrap()
                .get(&child)
                .cloned()
                .unwrap();
            if held {
                let q = delete_card(live, &run, 30)
                    .await
                    .expect("the delegate's delete asks");
                assert_eq!(live.hub.run_mode(&run), Mode::Auto, "the delegate");
                live.hub
                    .respond(&q.id, sequence_core::approval::Decision::Deny);
            }
            assert!(
                !ends_asking(live, child, &run).await,
                "chat {chat}: the delegate ends"
            );
            let told = if held {
                "ask 0 Bash: deny"
            } else {
                "ask 0 Bash: allow"
            };
            let (n, all) = said(live, child, told);
            assert_eq!(
                n, 1,
                "chat {chat}: the delegate's call came to an answer: {all}"
            );
            let caller = Caller {
                run_id: lead_run.clone(),
                depth: 1,
            };
            let got = AppHarness(Arc::clone(live))
                .thread_message(&caller, child, &format!("ASK Bash {A_DELETE}"))
                .await;
            assert_eq!(
                got.ok(),
                Some(sequence_core::team::task_id(child)),
                "chat {chat}"
            );
            let run = live
                .child_runs
                .lock()
                .unwrap()
                .get(&child)
                .cloned()
                .unwrap();
            if held {
                let q = delete_card(live, &run, 30)
                    .await
                    .expect("the message's delete asks");
                assert_eq!(live.hub.run_mode(&run), Mode::Auto, "the message");
                live.hub
                    .respond(&q.id, sequence_core::approval::Decision::Deny);
                ends_asking(live, child, &run).await;
                let codex_only = WorkspacePolicy {
                    allowed_agents: Some(vec!["codex".into()]),
                    ..Default::default()
                };
                live.store
                    .lock()
                    .unwrap()
                    .set_workspace_policy(&studio, "me", &codex_only)
                    .unwrap();
                let no = live
                    .spawn_side(side(lead, "look", 2, &lead_run))
                    .expect_err("Studio bars claude");
                assert!(no.contains("claude"), "{no}");
                match AppHarness(Arc::clone(live))
                    .thread_message(&caller, child, "check it")
                    .await
                {
                    Err(HarnessError::Failed(why)) => assert!(why.contains("claude"), "{why}"),
                    other => panic!("the message must be refused: {other:?}"),
                }
            } else {
                assert!(
                    !ends_asking(live, child, &run).await,
                    "control: the delete runs"
                );
                let (n, all) = said(live, child, "ask 0 Bash: allow");
                assert_eq!(n, 2, "control: the message's call was allowed too: {all}");
            }
        }
        live.close_sessions();
        let _ = std::fs::remove_dir_all(dir);
    }

    /// A fork of a side thread runs under the workspace its chat was made in. The side thread of a chat made in Studio
    /// (on Auto), made as a delegate makes one, is placed in Studio: its cold fork runs on Auto while it waits at the
    /// vendor and a delete there asks, while Main is on Full access; once Studio's admins list only Claude, its fork is
    /// refused and no CLI starts. Control: the fork of a side thread of a chat in Personal runs on Full access.
    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn a_fork_of_a_side_thread_runs_under_its_chats_workspace() {
        use sequence_core::workspace_policy::WorkspacePolicy;
        let dir = scratch("ws-side-fork");
        native_resume(&dir, Some(true));
        let logs = FakeLogs::new(&dir);
        let mut env = logs.env();
        env.push(("FAKE_HOLD_ON", "thread/fork".into()));
        let codex = fake_with_env(&dir, "fake-codex", &env);
        let app = live_app(&dir, vec![("codex", codex.clone())]);
        let live = app.live.clone();
        live.hub.set_mode(Mode::Skip);
        let (studio, sides) = {
            let s = live.store.lock().unwrap();
            let studio = s.create_workspace("Studio", "me").unwrap().id;
            s.app_settings_set(Some(&studio), &json!({ "permission": "act_then_tell" }))
                .unwrap();
            // A new chat made in Studio, as the composer places one; "home" is made in Personal.
            let chat = s.create_thread("chat", "codex", None).unwrap();
            s.set_thread_workspace(chat, &studio).unwrap();
            let home = s.create_thread("home", "codex", None).unwrap();
            let side = |parent| {
                s.create_thread_as("side", "codex", Some(parent), "chat", None)
                    .unwrap()
            };
            (studio, [(side(chat), Mode::Auto), (side(home), Mode::Skip)])
        };
        let id = |probe: String| {
            let (head, n) = probe.rsplit_once('-').unwrap();
            (head.to_string(), n.parse::<u64>().unwrap())
        };
        for (side, want) in sides {
            let first = chat_turn(&live, side, "codex", &codex, "first ask", vec![]).await;
            assert_eq!(first.outcome, fo::Outcome::Finished, "{}", first.text);
            live.close_sessions();
            let (head, before) = id(live.run_ids.run_id(side, "codex"));
            let lv = live.clone();
            let fork = tokio::spawn(async move { lv.fork_thread(side).await });
            let mut run = None;
            for _ in 0..400 {
                let (_, now) = id(live.run_ids.run_id(side, "codex"));
                run = (before + 1..now)
                    .map(|n| format!("{head}-{n}"))
                    .find(|r| live.hub.has_policy(r));
                if run.is_some() || fork.is_finished() {
                    break;
                }
                tokio::time::sleep(std::time::Duration::from_millis(10)).await;
            }
            let run = run.expect("the fork's run while it waits at the vendor");
            assert_eq!(live.hub.run_mode(&run), want, "side {side}");
            assert_eq!(
                a_delete_asks(&live.hub, &run).await,
                want == Mode::Auto,
                "side {side}"
            );
            let _ = fork.await;
            live.close_sessions();
        }
        let claude_only = WorkspacePolicy {
            allowed_agents: Some(vec!["claude".into()]),
            ..Default::default()
        };
        live.store
            .lock()
            .unwrap()
            .set_workspace_policy(&studio, "me", &claude_only)
            .unwrap();
        let spawned = logs.spawns().len();
        let no = live
            .fork_thread(sides[0].0)
            .await
            .expect_err("Studio bars codex");
        assert!(no.contains("codex"), "{no}");
        assert_eq!(logs.spawns().len(), spawned, "no CLI was started");
        live.close_sessions();
        let _ = std::fs::remove_dir_all(dir);
    }

    /// Two workspaces each link a folder: Studio on Full access with "Deleting: Ask", which only its rule asks, and Open
    /// with no rules. Main and every lead's run are on Full access, and each lead's run was pinned before Studio's rule
    /// was saved, so what a run inherits from its lead holds nothing.
    fn both_workspaces(live: &Live, dir: &std::path::Path) -> (String, String, String) {
        use sequence_core::workspaces::LinkKind;
        let [open, studio] = ["open", "studio"].map(|f| {
            let p = dir.join(f);
            std::fs::create_dir_all(&p).unwrap();
            p.to_string_lossy().into_owned()
        });
        let s = live.store.lock().unwrap();
        let ws = s.create_workspace("Studio", "me").unwrap().id;
        s.workspace_link(&ws, "me", LinkKind::Project, &studio)
            .unwrap();
        let open_ws = s.create_workspace("Open", "me").unwrap().id;
        s.workspace_link(&open_ws, "me", LinkKind::Project, &open)
            .unwrap();
        (open, studio, ws)
    }

    /// Lead `lead`'s run `run` as its turn began: on Full access, pinned to its workspace as it was then.
    fn lead_run(live: &Live, lead: i64, run: &str) {
        live.hub.set_run_mode(run, Mode::Skip);
        sequence_core::workspace_rules::pin_workspace(
            &live.hub,
            &live.store.lock().unwrap(),
            lead,
            run,
        );
        live.runs.lock().unwrap().insert(run.into(), lead);
    }

    /// Studio's rule, saved after the leads' runs began.
    fn studio_asks_deletes(live: &Live, studio: &str) {
        live.store
            .lock()
            .unwrap()
            .app_settings_set(Some(studio), &json!({ "rules": { "delete": "ask" } }))
            .unwrap();
    }

    /// The turn on `run` in thread `tid` asks before its delete when `held` (the card is denied), else runs it with no
    /// card; either way the agent says what it was told.
    async fn delete_asks_or_runs(live: &Live, tid: i64, run: &str, held: bool, what: &str) {
        if held {
            let q = delete_card(live, run, 30)
                .await
                .unwrap_or_else(|| panic!("{what}: its delete asks"));
            live.hub
                .respond(&q.id, sequence_core::approval::Decision::Deny);
        }
        assert!(!ends_asking(live, tid, run).await, "{what}: no second card");
        let told = if held {
            "ask 0 Bash: deny"
        } else {
            "ask 0 Bash: allow"
        };
        let (n, all) = said(live, tid, told);
        assert_eq!(n, 1, "{what}: the agent was told {told}: {all}");
    }

    /// Messaging a side thread holds its turn by both workspaces as they are now, its lead's and its own (see
    /// [`both_workspaces`]). A lead in Open messages its finished side thread in Studio's folder: its delete asks (the
    /// side thread's workspace alone holds it). A lead in Studio messages its side thread in Open's folder: the same
    /// (the lead's workspace, read now, alone). Control: Open's lead and its side thread in Open's folder: the delete
    /// runs with no card, and the agent says it was allowed.
    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn thread_message_to_a_side_thread_in_another_workspace_is_held_by_both() {
        let dir = scratch("ws-both-message");
        let app = live_app(&dir, vec![("claude", fake_bin("fake-claude"))]);
        let live = &app.live;
        live.hub.set_mode(Mode::Skip);
        let (open, studio, ws) = both_workspaces(live, &dir);
        let cases = {
            let s = live.store.lock().unwrap();
            let thread = |parent, folder: &str| {
                let t = s
                    .create_thread_as("t", "claude", parent, "chat", Some(folder))
                    .unwrap();
                let _ = s.set_status(t, "done");
                t
            };
            let (open_lead, studio_lead) = (thread(None, &open), thread(None, &studio));
            [
                (open_lead, thread(Some(open_lead), &studio), true),
                (studio_lead, thread(Some(studio_lead), &open), true),
                (open_lead, thread(Some(open_lead), &open), false),
            ]
        };
        for (lead, _, _) in &cases {
            lead_run(live, *lead, &format!("lead-run-{lead}"));
        }
        studio_asks_deletes(live, &ws);
        for (lead, side, held) in cases {
            let caller = Caller {
                run_id: format!("lead-run-{lead}"),
                depth: 0,
            };
            let got = AppHarness(Arc::clone(live))
                .thread_message(&caller, side, &format!("ASK Bash {A_DELETE}"))
                .await;
            assert_eq!(got.ok(), Some(sequence_core::team::task_id(side)), "{side}");
            let run = live.child_runs.lock().unwrap().get(&side).cloned().unwrap();
            let what = format!("lead {lead}, side {side}");
            delete_asks_or_runs(live, side, &run, held, &what).await;
        }
        live.close_sessions();
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// A delegate into another workspace's folder is held by both workspaces as they are when it starts, its lead's and
    /// its own thread's (see [`both_workspaces`]), judged like its lead's run as the product's delegate is. A lead in
    /// Open delegating into Studio's folder gets a child whose delete asks (its own workspace alone holds it); a lead in
    /// Studio delegating into Open's folder gets the same (its lead's workspace, read now, alone); and an agent a
    /// folder's workspace bars gets no thread. Control: Open into Open runs the delete with no card, and the agent says
    /// it was allowed.
    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn a_delegate_into_another_workspaces_folder_is_held_by_both_workspaces() {
        use sequence_core::workspace_policy::WorkspacePolicy;
        use sequence_core::workspaces::LinkKind;
        let dir = scratch("ws-both");
        let barred = dir.join("barred");
        std::fs::create_dir_all(&barred).unwrap();
        let barred = barred.to_string_lossy().into_owned();
        let app = live_app(&dir, vec![("claude", fake_bin("fake-claude"))]);
        let live = &app.live;
        live.hub.set_mode(Mode::Skip);
        let (open, studio, ws) = both_workspaces(live, &dir);
        let (open_lead, studio_lead) = {
            let s = live.store.lock().unwrap();
            let codex_only = s.create_workspace("Codex only", "me").unwrap().id;
            s.workspace_link(&codex_only, "me", LinkKind::Project, &barred)
                .unwrap();
            let p = WorkspacePolicy {
                allowed_agents: Some(vec!["codex".into()]),
                ..Default::default()
            };
            s.set_workspace_policy(&codex_only, "me", &p).unwrap();
            let lead = |folder: &str| {
                s.create_thread_as("lead", "claude", None, "chat", Some(folder))
                    .unwrap()
            };
            (lead(&open), lead(&studio))
        };
        for lead in [open_lead, studio_lead] {
            lead_run(live, lead, &format!("lead-run-{lead}"));
        }
        studio_asks_deletes(live, &ws);
        let side = |parent: i64| SideSpawn {
            parent,
            agent: "claude".into(),
            run: Default::default(),
            prompt: format!("ASK Bash {A_DELETE}"),
            title: None,
            depth: 1,
            judge: Judge::Inherit(format!("lead-run-{parent}")),
            teammate: None,
            capped: false,
        };
        for (lead, into, held) in [
            (open_lead, &studio, true),
            (studio_lead, &open, true),
            (open_lead, &open, false),
        ] {
            let (tid, _) = live
                .spawn_side_at(side(lead), false, Some(into.clone()))
                .unwrap();
            let run = live.child_runs.lock().unwrap().get(&tid).cloned().unwrap();
            let what = format!("lead {lead} into {into}");
            delete_asks_or_runs(live, tid, &run, held, &what).await;
        }
        let made = || live.store.lock().unwrap().threads().unwrap().len();
        let before = made();
        let no = live
            .spawn_side_at(side(open_lead), false, Some(barred.clone()))
            .expect_err("the folder's workspace bars claude");
        assert!(no.contains("claude"), "{no}");
        assert_eq!(made(), before, "a barred agent gets no thread");
        live.close_sessions();
        let _ = std::fs::remove_dir_all(dir);
    }
}
