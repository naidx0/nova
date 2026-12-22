//! Live agent runs on the provider sessions (seq-providers) with the harness MCP server
//! (seq-mcp) on the app's IPC endpoint. Claude runs carry `SessionSpec.settings` (statusline ->
//! `seqd statusline`) and `limit_sink` (stream-json `rate_limit_event` -> seq-usage), so limits are
//! live in the same usage.db that `seqd usage` reads. `delegate` from any agent opens a side thread:
//! its events stream to the UI as `thread://event`, and when it finishes it reports back to the
//! parent (`thread://report`) and to the waiting `await` call.
use async_trait::async_trait;
use seq_mcp::{
    ArtifactArgs, ArtifactRef, BotCreateArgs, BrowserArgs, BrowserOut, Caller, ComputerOut,
    Decision, DelegateArgs, EditedThread, Harness, HarnessError, MemoryEntry, RunCall,
    RunCancellation, TaskResult, TaskStatus, TeamThread, TeamTranscript, ThreadEdit, TokenScope,
    WorktreeArgs,
};
use seq_peer::stream::{PeerOutcome, PeerOutcomeKind};
use seq_providers::failover::{self as fo, Failover};
use seq_providers::{AccountEnv, AgentEvent, LimitSink, McpServerSpec, Session, SessionSpec};
use sequence_core::approval::{ApprovalHub, Mode};
use sequence_core::detect::DetectedCli;
use sequence_core::failover::{note_why, pick_start, Candidate, Why, PREEMPT_AT};
use sequence_core::store::{MemoryItem, Message, ThreadStatus};
use sequence_core::sync::Mutex;
use sequence_core::Store;
use serde_json::{json, Value};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;
use std::time::{SystemTime, UNIX_EPOCH};
use tokio::sync::{broadcast, mpsc, oneshot, watch, Notify};

mod children;
mod failover;
mod harness;
mod members;
mod pump;
mod remote;
mod seats;
mod sessions;
mod tools;
mod worktree;
pub use children::*;
pub use failover::*;
pub use harness::*;
pub use pump::*;
use remote::*;
pub use seats::*;
use sessions::*;
pub use tools::*;
pub use worktree::*;

/// The guard of a poison-free [`Mutex`], whose `lock` never fails, taken without an `unwrap`.
pub(crate) trait Guard<T: ?Sized> {
    fn guard(&self) -> std::sync::MutexGuard<'_, T>;
}

impl<T: ?Sized> Guard<T> for Mutex<T> {
    fn guard(&self) -> std::sync::MutexGuard<'_, T> {
        self.lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }
}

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
        let mut state = self.state.guard();
        if !state.0 {
            return None;
        }
        state.1 += 1;
        Some(RunLease(self.clone()))
    }

    fn revoke(&self) {
        self.state.guard().0 = false;
        self.cancellation.cancel();
        self.drained.notify_waiters();
    }

    async fn wait_drained(&self) {
        loop {
            let notified = self.drained.notified();
            tokio::pin!(notified);
            notified.as_mut().enable();
            if self.state.guard().1 == 0 {
                return;
            }
            notified.await;
        }
    }
}

struct RunLease(Arc<RunFence>);

impl Drop for RunLease {
    fn drop(&mut self) {
        let mut state = self.0.state.guard();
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
    /// A chat turn's open: the id of the Pilot the turn is for (named directly, or the DM's) when it
    /// is one, so the session's identity keys on the same Pilot the brief is for.
    Chat(Option<&'a str>),
    Continuation(&'a str),
    Member(&'a str),
    /// Another agent, or the same one after its reset, taking a turn over ([`Live::take_over`]): opened as a run, in
    /// the thread's permission pick when the turn it takes over ran in it.
    TakeOver(bool),
}

/// The thread's kept pick as `agent` runs it. A restrictive provider mode has no implicit equivalent on another CLI,
/// and a mode its own CLI no longer offers has none at all: either is refused, never run as the CLI's full auto. An ACP
/// agent whose modes this process has not learned yet gets its pick as is; its session sets it or refuses to start.
pub(crate) fn thread_mode(
    store: &sequence_core::Store,
    thread: i64,
    agent: &str,
) -> Result<Option<String>, String> {
    use seq_providers::modes::{provider_modes, ModeKind};
    let Some((provider, mode)) = store
        .checked_thread_permission_mode(thread)
        .map_err(crate::e)?
    else {
        return Ok(None);
    };
    let offered = provider_modes(&provider);
    let selected = offered
        .as_ref()
        .and_then(|p| p.modes.iter().find(|m| m.id == mode));
    match selected {
        Some(_) if provider == agent => Ok(Some(mode)),
        None if provider == agent
            && offered.is_none()
            && seq_providers::transport_for(agent) == seq_providers::Transport::Acp =>
        {
            Ok(Some(mode))
        }
        Some(m) if m.kind == ModeKind::Full => Ok(None),
        _ => Err(format!(
            "Choose a permission mode for {agent} before continuing."
        )),
    }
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

#[derive(Clone)]
struct LiveTask {
    rx: watch::Receiver<TaskResult>,
    // A room run may await the turn it placed in its Pilot's DM. A new turn replaces both.
    routed_from: Option<(i64, String)>,
}

type ProviderChoices = fn(&crate::Api) -> crate::R<Vec<String>>;

pub struct Live {
    /// Desktop supplies its current choices. Headless hosts use their own launch policy.
    pub provider_choices: std::sync::OnceLock<ProviderChoices>,
    /// Optional launch policy for this headless process, independent of saved desktop settings.
    pub headless_providers: std::sync::OnceLock<Vec<String>>,
    pub store: Arc<Mutex<Store>>,
    pub hub: Arc<ApprovalHub>,
    card_waiters: Mutex<HashMap<String, Vec<oneshot::Sender<()>>>>,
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
    /// `usage.db` held open for the Usage view's reads ([`crate::Api::usage_read`]).
    pub(crate) usage_reader: Mutex<seq_usage::Reader>,
    tasks: Mutex<HashMap<String, LiveTask>>,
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
    /// The run each side thread was started for (`spawn_side_at`'s `Judge::Inherit`): outlives the child's run
    /// state and its `child_runs` entry, so a read only run still names the side threads its own run made after
    /// they finish; a thread made before it, or in another process, has none and a read only run is refused it.
    thread_starts: Mutex<HashMap<i64, String>>,
    /// Threads whose turn is a Leave this plan: it only reads, so its agent starts without its shell and edit tools
    /// (Codex in its read-only sandbox). The provider refuses a write, not the hub (`leave::spawn_run`).
    pub(crate) plan_turns: Mutex<std::collections::HashSet<i64>>,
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
    /// The build preview the person shares in the Browser tab: the desktop bridge sets it; without it
    /// `preview_inspect` refuses.
    pub preview: std::sync::OnceLock<PreviewInspect>,
    /// The same preview as a live coding thread's guests see it: only while it shows that thread
    /// (`peers::session_bench`), whatever agents may inspect.
    pub guest_preview: std::sync::OnceLock<GuestPreview>,
    /// The project's one-click actions as agents run them (`project_actions`): the desktop bridge sets it; without it the
    /// tool refuses.
    pub actions: std::sync::OnceLock<ProjectActions>,
    /// Told of every worktree made for a thread, so the desktop bridge runs the project's setup there when it opted in.
    pub worktree_made: std::sync::OnceLock<WorktreeMade>,
    /// Side threads whose turn runs on another of the person's computers (17d), by task id.
    remote: Mutex<HashMap<String, RemoteSide>>,
    pub(crate) review_slots: Arc<sequence_core::agent_slots::AgentSlots>,
    /// Cancellation handles by parent, held from the snapshot through publication.
    pub(crate) reviews: Mutex<HashMap<i64, crate::review::ActiveReview>>,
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
    /// Wakes the always-on keep-awake watcher on run, host, peer-presence, or preference changes.
    pub(crate) alwayson: Arc<Notify>,
    /// Wakes background service loops when relevant state changes instead of polling at idle.
    pub(crate) resume_wake: Arc<Notify>,
    /// The runs of each thread's chat turns whose task has not yet written what the thread's next turn reads
    /// ([`Live::turn_tail`]); `tails_done` wakes the turns waiting for them.
    tails: Mutex<HashMap<i64, Vec<String>>>,
    pub(crate) tails_done: Notify,
    pub(crate) steers: Mutex<crate::v2_bridge::Steers>,
    /// A "Switch now" from the limit card, by thread: the agent it moves to, the account that agent was checked on, the
    /// binding's token and when it was made. The thread's next open of that agent runs on that account or not at all, as
    /// a take-over does; a binding older than [`SWITCH_BINDING_TTL`] has lapsed.
    pub(crate) switch_checked: Mutex<HashMap<i64, SwitchBinding>>,
    pub(crate) pr_wake: Arc<Notify>,
    /// Every in-app merge of a pull request, by URL and head commit (`crate::pr_merge`).
    pub(crate) pr_merges: Mutex<crate::pr_merge::Book>,
    /// Each thread's pull request reader (`crate::pr_read`): one read at a time per thread.
    pub(crate) pr_readers: Mutex<HashMap<i64, crate::pr_read::Slot>>,
    /// Called as each pull request read begins; empty in the app.
    pub(crate) pr_read_hook: Mutex<Option<crate::pr_read::Hook>>,
    /// This app, for the tasks it starts on its own (`crate::pr_read`).
    pub(crate) me: std::sync::Weak<Live>,
    pub(crate) events_wake: Arc<Notify>,
    pub(crate) automations_wake: Arc<Notify>,
    pub(crate) teammates_wake: Arc<Notify>,
    pub(crate) idle_archive_wake: Arc<Notify>,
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

/// One look at the shared build preview (`state`, `console`, `screenshot` or `dom`) and its answer, or why it was refused.
pub type PreviewInspect = Arc<dyn Fn(&str) -> Result<serde_json::Value, String> + Send + Sync>;

/// One look at the build preview for a guest of thread `i64`: refused unless the preview shows that thread.
pub type GuestPreview = Arc<dyn Fn(&str, i64) -> Result<serde_json::Value, String> + Send + Sync>;

/// An agent's `project_actions` call (`{action, name?, run?}`) in a folder of a project, and its answer or why not.
pub type ProjectActions = Arc<
    dyn Fn(&std::path::Path, &str, &serde_json::Value) -> Result<serde_json::Value, String>
        + Send
        + Sync,
>;

/// Thread `i64`'s new worktree is ready at this folder, made from this project.
pub type WorktreeMade = Arc<dyn Fn(i64, &std::path::Path, &str) + Send + Sync>;

/// The project a thread's project actions are approved under: its own project, else the repository its worktree was
/// made from. The Actions menu, the harness and a new worktree's setup all key approvals by it.
pub fn thread_project(s: &Store, thread: i64) -> Option<String> {
    let own = (s.thread(thread).ok().flatten())
        .and_then(|t| t.project)
        .filter(|p| !p.is_empty());
    own.or_else(|| {
        (s.thread_worktree(thread).ok().flatten())
            .map(|(_, repo)| repo)
            .filter(|r| !r.is_empty())
    })
}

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
            .guard()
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
        let mut by = self.by_thread.guard();
        if let Some(taps) = by.get_mut(&thread) {
            taps.retain(|(i, _)| *i != id);
            if taps.is_empty() {
                by.remove(&thread);
            }
        }
    }

    fn of(&self, thread: i64) -> Vec<Tap> {
        let by = self.by_thread.guard();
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
    reply_mark: Option<String>,
    provider_pinned: bool,
    project: Option<PathBuf>,
    model: Option<String>,
    effort: Option<String>,
    depth: u32,
    /// The account each failover candidate was checked on (agent to account id): a take-over opens on it or not at all.
    checked: std::collections::HashMap<String, String>,
    /// The turn ran in the thread's permission pick ([`thread_mode`]), so a take-over does too or is refused.
    picks_mode: bool,
}

/// The limit card's "Switch now" for one thread ([`Live::bind_switch`]).
#[derive(Debug)]
pub(crate) struct SwitchBinding {
    pub(crate) agent: String,
    pub(crate) account: String,
    token: u64,
    pub(crate) at: std::time::Instant,
}

/// How long a "Switch now" binding waits for the turn it started to open its agent: the turn opens it at once, so a
/// binding older than this belongs to no turn.
pub(crate) const SWITCH_BINDING_TTL: std::time::Duration = std::time::Duration::from_secs(120);

/// How long a turn waits for its checkpoint before it starts anyway.
pub const CHECKPOINT_WAIT: std::time::Duration = std::time::Duration::from_secs(5);

/// Where the store keeps the app URL a thread's turn last announced (`app_kv`).
pub fn app_url_key(store: &sequence_core::Store, thread_id: i64) -> Option<String> {
    // Old numeric keys can belong to deleted threads. Only a fresh room-bound announcement counts.
    let room = store.room_by_thread_id(thread_id).ok()??;
    Some(format!("thread.app_url.{}", room.room_uid))
}

/// The app URL a thread's turn last announced (its reply's `App:` line), after a restart too.
pub fn thread_app_url(store: &sequence_core::store::Store, thread_id: i64) -> Option<String> {
    store.kv(&app_url_key(store, thread_id)?).ok().flatten()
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
        *self.0.guard().entry(agent.into()).or_default() += 1;
        ActiveRun {
            agent: agent.into(),
            of: self,
        }
    }
    pub fn count(&self, agent: &str) -> usize {
        self.0.guard().get(agent).copied().unwrap_or(0)
    }
    /// Whether any run is in flight.
    pub fn any(&self) -> bool {
        self.0.guard().values().any(|n| *n > 0)
    }
}

impl Drop for ActiveRun {
    fn drop(&mut self) {
        let mut g = self.of.0.guard();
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
        *self.provider_vault.guard() = vault;
    }

    /// Wakes the always-on keep-awake watcher after a change to active runs, peers, or the keep-awake preference.
    pub fn notify_alwayson(&self) {
        self.alwayson.notify_one();
    }

    /// The limit card's "Switch now" on `thread_id`: its next open of `agent` runs on `account` or is refused.
    /// Returns the binding's token, for [`Self::unbind_switch`].
    pub(crate) fn bind_switch(&self, thread_id: i64, agent: &str, account: String) -> u64 {
        static NEXT: AtomicU64 = AtomicU64::new(1);
        let token = NEXT.fetch_add(1, Ordering::Relaxed);
        let binding = SwitchBinding {
            agent: agent.to_string(),
            account,
            token,
            at: std::time::Instant::now(),
        };
        (self.switch_checked.guard()).insert(thread_id, binding);
        token
    }

    /// Drop the binding `token` made, if it is still there: never a newer one.
    pub(crate) fn unbind_switch(&self, thread_id: i64, token: u64) {
        let mut bound = self.switch_checked.guard();
        if bound.get(&thread_id).is_some_and(|b| b.token == token) {
            bound.remove(&thread_id);
        }
    }

    /// The thread number and its stored mark can both be recycled while the turn waits for an agent.
    pub(crate) fn bind_reply(&self, run_id: &str, mark: String) {
        self.starts
            .guard()
            .entry(run_id.to_owned())
            .or_default()
            .reply_mark = Some(mark);
    }

    /// "Switch now" on a turn waiting in its pause: its take-over of `agent` opens on `account`, the one `agent` was just
    /// checked on, not the one it was checked on when the turn paused. False when no run of the thread waits here.
    pub(crate) fn recheck_switch(&self, thread_id: i64, agent: &str, account: &str) -> bool {
        let mut starts = self.starts.guard();
        let mut found = false;
        for (run_id, start) in starts.iter_mut() {
            if sequence_core::runs::thread_id_from_run_id(run_id) == Some(thread_id) {
                start.checked.insert(agent.to_string(), account.to_string());
                found = true;
            }
        }
        found
    }

    /// A desktop steer can interrupt only the single chat turn it saw running.
    pub(crate) fn steer_target(&self, thread: i64) -> Option<String> {
        match self.tails.guard().get(&thread)?.as_slice() {
            [run] => Some(run.clone()),
            _ => None,
        }
    }

    pub(crate) fn activate_run(&self, run_id: &str, thread_id: i64) -> bool {
        self.runs.guard().insert(run_id.into(), thread_id);
        self.notify_alwayson();
        let mut fences = self.fences.guard();
        if fences.contains_key(run_id) {
            return false;
        }
        fences.insert(run_id.into(), Arc::new(RunFence::default()));
        drop(fences);
        true
    }

    fn detach_run(&self, run_id: &str) {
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
        let fence = self.fences.guard().remove(run_id);
        if let Some(fence) = &fence {
            fence.revoke();
        }
        // A question this run never settled detaches for the owner at once, still pending.
        if self.store.guard().detach_held_for_run(run_id).unwrap_or(0) > 0 {
            crate::routines::emit_routine_approval_list_changed(self);
        }
        self.detach_run(run_id);
        fence
    }

    pub(crate) fn clear_run_context(&self, run_id: &str) {
        self.runs.guard().remove(run_id);
        self.notify_alwayson();
        self.idle_archive_wake.notify_one();
        // A timed resume its thread could not take while it worked is due again now (`next_resume_at` skips
        // working threads, so nothing else would wake the loop for it).
        self.resume_wake.notify_one();
        self.secrets.guard().remove(run_id);
        self.connector_runs.guard().remove(run_id);
        self.connector_tokens.guard().retain(
            |_, scope| !matches!(scope, TokenScope::Connector { run_id: r, .. } if r == run_id),
        );
        self.starts.guard().remove(run_id);
        crate::connectors::forget_denied(Some(run_id), None);
        crate::connectors::forget_sign_in(Some(run_id), None);
    }

    /// The run a harness call is for: a warm session's `seqd mcp` keeps the identity it was started with, so its calls
    /// belong to the turn running on that session now. Any other id is its own run.
    pub fn current_run(&self, run_id: &str) -> String {
        self.aliases
            .guard()
            .get(run_id)
            .cloned()
            .unwrap_or_else(|| run_id.to_string())
    }

    fn run_call(&self, run_id: &str, token: &str) -> Result<RunCall, HarnessError> {
        let fence = self
            .fences
            .guard()
            .get(run_id)
            .cloned()
            .ok_or_else(|| HarnessError::Failed("unknown run".into()))?;
        let want = self
            .secrets
            .guard()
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
        let scoped = self.connector_tokens.guard().get(token).cloned();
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
        #[cfg(all(windows, any(test, feature = "testing")))]
        crate::browser::contain_test_children();

        if let Err(error) = store.guard().recover_prompts() {
            crate::save_failed(events.as_ref(), 0, &error.to_string());
        }
        // A handoff claimed by a process that died before it recorded the delivery goes back to waiting.
        let _ = sequence_core::inbox::recover(&store.guard());
        // A linked-computer child has no local process to resume. Record its result as unknown and close the local
        // thread before the generic orphan pass; never infer success from an absent remote receipt.
        if let Err(e) = store.guard().recover_remote_tasks(
            "The app closed before the linked computer's result was confirmed.",
        ) {
            eprintln!("could not recover linked-computer tasks: {e}");
        }
        // A local run the last close left working (its CLI tree was killed) ends failed, with the reason in the thread.
        if let Err(e) = store
            .guard()
            .settle_orphans("This run ended when the app closed.")
        {
            eprintln!("could not settle interrupted runs: {e}");
        }
        if let Err(e) = store
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .recover_pilot_tasks()
        {
            eprintln!("could not recover Pilot task results: {e}");
        }
        let live = Arc::new_cyclic(|me| Live {
            me: me.clone(),
            card_waiters: Mutex::default(),
            browser: crate::browser::BrowserHub::new(data.clone(), hub.clone()),
            store,
            hub,
            socket,
            seqd,
            accounts: AccountsDb::new(data.clone(), home.clone()),
            usage_reader: Mutex::new(seq_usage::Reader::new(
                data.join("usage.db"),
                jiff::tz::TimeZone::system(),
            )),
            data,
            home,
            run_ids,
            events,
            peers: Default::default(),
            api: Default::default(),
            provider_choices: Default::default(),
            headless_providers: Default::default(),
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
            thread_starts: Mutex::default(),
            plan_turns: Mutex::default(),
            children: Default::default(),
            turn_spawns: Default::default(),
            limits: broadcast::channel(16).0,
            slots: Default::default(),
            computer: Default::default(),
            preview: Default::default(),
            guest_preview: Default::default(),
            actions: Default::default(),
            worktree_made: Default::default(),
            review_slots: if cfg!(test) {
                sequence_core::agent_slots::AgentSlots::new(sequence_core::agent_slots::MIN_CAP)
            } else {
                sequence_core::agent_slots::global().clone()
            },
            reviews: Mutex::default(),
            remote: Mutex::default(),
            detect,
            unattended_hold_ms: AtomicU64::new(crate::UNATTENDED_HOLD_MS),
            taps: Default::default(),
            alwayson: Arc::new(Notify::new()),
            resume_wake: Arc::new(Notify::new()),
            tails: Mutex::default(),
            tails_done: Notify::new(),
            steers: Mutex::default(),
            switch_checked: Mutex::default(),
            pr_wake: Arc::new(Notify::new()),
            pr_merges: Mutex::default(),
            pr_readers: Mutex::default(),
            pr_read_hook: Mutex::default(),
            events_wake: Arc::new(Notify::new()),
            automations_wake: Arc::new(Notify::new()),
            teammates_wake: Arc::new(Notify::new()),
            idle_archive_wake: Arc::new(Notify::new()),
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

    fn chosen_providers(&self) -> crate::R<Option<Vec<String>>> {
        if let Some(ids) = self.headless_providers.get() {
            return Ok(Some(ids.clone()));
        }
        let Some(read) = self.provider_choices.get() else {
            return Ok(None);
        };
        let api = self.api().ok_or("Provider settings are unavailable.")?;
        read(&api).map(Some)
    }

    pub(crate) fn require_provider(&self, agent: &str) -> crate::R<()> {
        if self
            .chosen_providers()?
            .is_some_and(|ids| !ids.iter().any(|id| id == agent))
        {
            if self.headless_providers.get().is_some() {
                return Err(format!("This host does not allow {agent}. Check --providers on the computer running Connect."));
            }
            return Err(format!(
                "Add {agent} in Settings on this computer before starting a run."
            ));
        }
        Ok(())
    }

    // Discovery for Settings must still see unselected CLIs. Automatic picks, including
    // ones that probe an account before opening a session, may use only chosen providers.
    pub(crate) fn run_candidates(&self) -> Vec<DetectedCli> {
        let mut found = self.detected();
        match self.chosen_providers() {
            Ok(None) => {}
            Ok(Some(ids)) => found.retain(|d| ids.contains(&d.kind)),
            Err(_) => found.clear(),
        }
        found
    }

    /// How long an unattended run waits for the owner's answer before a question is denied (milliseconds).
    pub fn unattended_hold_ms(&self) -> u64 {
        self.unattended_hold_ms.load(Ordering::Relaxed)
    }

    /// A test's shorter hold, for this `Live` only.
    pub fn set_unattended_hold_ms(&self, ms: u64) {
        self.unattended_hold_ms.store(ms, Ordering::Relaxed);
    }

    pub(crate) fn run_agents(&self) -> Vec<String> {
        self.run_candidates().into_iter().map(|d| d.kind).collect()
    }

    /// The program of an agent CLI on this computer (the detected list, fakes in tests), if it is installed.
    /// The agent CLIs found on this computer, by kind ("claude", "codex").
    pub(crate) fn cli_kinds(&self) -> Vec<String> {
        (self.detect)().into_iter().map(|d| d.kind).collect()
    }

    pub(crate) fn program_for(&self, agent: &str) -> Option<PathBuf> {
        self.run_candidates()
            .into_iter()
            .find(|d| d.kind == agent)
            .map(|d| d.path)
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
        mut stop: Option<&mut oneshot::Receiver<()>>,
    ) -> Result<OpenedSession, String> {
        // Only a run a start seated opens: one the hub never seated would be judged at its default mode.
        if !self.hub.has_policy(run_id) {
            return Err(sequence_core::refusal::Refusal::Unseated.message());
        }
        let (chat, mate, pilot) = match how {
            Opening::Chat(pilot) => (true, None, pilot),
            Opening::Continuation(_) => (true, None, None),
            Opening::Member(mate) => (false, Some(mate), Some(mate)),
            Opening::Run | Opening::TakeOver(_) => (false, None, None),
        };
        // Establish cleanup ownership before any fallible project, resume, connector or private
        // config work. If setup fails, a fresh run is synchronously revoked by Drop; failover
        // opens reuse the existing fence and stay owned by their parent turn.
        let fresh_run = self.activate_run(run_id, thread_id);
        let open_guard = fresh_run.then(|| self.run_guard(run_id));
        // Even a Stop during the version probe must revoke the run's policy and project.
        if stop
            .as_deref_mut()
            .is_some_and(|rx| !matches!(rx.try_recv(), Err(oneshot::error::TryRecvError::Empty)))
        {
            return Err(OPEN_STOPPED.into());
        }
        self.require_provider(agent)?;
        // The person's pick of this agent's own permission mode for the thread (the composer's mode pill), on the
        // thread's own chat runs and their take-overs; a Pilot's member run keeps its own, and a friend's run its
        // asking mode. Refused before anything is kept for the turn.
        let picks_mode = (chat && mate.is_none()) || matches!(how, Opening::TakeOver(true));
        let mode = if picks_mode {
            thread_mode(&self.store.guard(), thread_id, agent)?
        } else {
            None
        };
        let account = self.try_account_for(thread_id, agent)?;
        let account_id = account.account_id.clone();
        // A take-over runs on the account its candidate was checked on (signed in, plan and usage): one changed since
        // the check (a new pin or default) refuses it.
        let (checked, reply_mark) = self
            .starts
            .guard()
            .get(run_id)
            .map(|s| (s.checked.get(agent).cloned(), s.reply_mark.clone()))
            .unwrap_or_default();
        // The turn the limit card's "Switch now" started: the account its target was checked on, taken once.
        let switched = if let Opening::Continuation(expected) = how {
            Some(expected.to_owned())
        } else {
            let mut bound = self.switch_checked.guard();
            match bound.get(&thread_id) {
                Some(b) if b.agent == agent => (bound.remove(&thread_id))
                    .filter(|b| b.at.elapsed() < SWITCH_BINDING_TTL)
                    .map(|b| b.account),
                _ => None,
            }
        };
        if checked
            .into_iter()
            .chain(switched)
            .any(|want| want != account_id)
        {
            return Err(format!(
                "{agent} cannot take over: its account changed after it was checked"
            ));
        }
        let mut spec = SessionSpec::new(program, account);
        if agent == "claude" {
            let settings = sequence_core::router::load(&self.data.join("agent-settings.json"));
            spec.account
                .env
                .extend(crate::agents::entrypoint_env(agent, &settings));
        }
        // Kept for the agent that may take this turn over at a limit (`take_over`): the same folder, model and effort.
        let (model, effort) = asked_in_args(agent, &extra);
        let device_model = model.is_some() && (reply_mark.is_some() || self.hub.is_device(run_id));
        self.starts.guard().insert(
            run_id.to_string(),
            TurnStart {
                agent: agent.to_string(),
                reply_mark: reply_mark.clone(),
                provider_pinned: matches!(how, Opening::Continuation(_)),
                project: project.clone(),
                model,
                effort,
                depth,
                checked: Default::default(),
                picks_mode,
            },
        );
        spec.args = agent_args(agent, extra);
        // Preserve account endpoint overrides without replacing a linked computer's selected model.
        spec.args.extend(
            self.accounts
                .with(|a| {
                    a.cli_args_for_model(&account_id, device_model)
                        .unwrap_or_default()
                })
                .unwrap_or_default(),
        );
        // The person's own launch arguments for this provider (Settings, Providers), after every one of Sequence's.
        spec.launch_args = crate::commands::launch_args_of(&self.store.guard(), agent);
        set_session_cwd(&mut spec, project, self.hub.is_friend(run_id))?;
        // Coding goes to coding threads: a run that is not one reads, and hands every code change to one through
        // `delegate`; a coding thread keeps every tool.
        {
            let s = self.store.guard();
            let pilot = mate.is_some() || s.thread_teammate(thread_id).is_some();
            if sequence_core::groupchat::routes_code(&s, thread_id, pilot) {
                self.hub.set_run_codes_elsewhere(run_id);
            }
            // A turn started for a run outside a coding thread (its wake) keeps to it too.
            spec.codes_elsewhere |= self.hub.run_codes_elsewhere(run_id);
        }
        // A Leave this plan turn reads until the person's yes, and so do the children it delegates to.
        if self.plan_turns.guard().contains(&thread_id) {
            self.hub.set_run_plan(run_id);
        }
        // A read only Pilot, and a plan turn, read as a run outside a coding thread does: its CLI refuses its writes
        // itself, and the hub refuses an ACP agent's ask to write.
        if self.hub.run_read_only(run_id) {
            spec.codes_elsewhere = true;
        }
        // The run's effective read only — its Pilot's own, its plan turn's or its being outside a coding thread — is
        // decided before its connectors launch, so the thread scope they carry says the same (the seq server's own
        // caps gate reads `Caps::read_only` again at every call and listing).
        let held = self.hub.run_read_only(run_id);
        let read_only = held || self.hub.run_codes_elsewhere(run_id);
        // Strict loads only the servers Nova dispatches (`configure_connectors`). A run held to reads takes it: under
        // bypassPermissions a user-configured write-capable MCP server could run the writes it is held from. A run
        // outside a coding thread only hands its code off and keeps its other tools, among them Claude Code's own
        // claude.ai connectors, which strict drops: Gmail, Drive, Calendar and Slack reach Pilots only through them
        // (`through_agents`). The flag shapes the session identity, so a held turn never warms a writable session.
        let (launches, strict) =
            self.connector_launches(agent, thread_id, run_id, depth, mate, read_only);
        let strict = strict || held;
        // Full auto, but a friend's run: its agent starts in its own asking mode and each ask reaches the person. A run
        // from the person's own paired computer is theirs.
        spec.asks = self.hub.is_friend(run_id);
        if let Some(mode) = &mode {
            seq_providers::modes::apply(&mut spec, mode);
        }
        // Claude and Codex omit their full-access presets. ACP can omit a selected mode that is already current.
        self.hub.set_driver_asks(
            run_id,
            spec.permission_mode.is_some()
                || (mode.is_some()
                    && seq_providers::transport_for(agent) == seq_providers::Transport::Acp),
        );
        let vault = self.provider_vault.guard().clone();
        provider_env_into(&mut spec, &self.store.guard(), vault.as_ref(), agent);
        spec.setup_tools = self.hub.run_setup_tools(run_id);
        let mut shaped = self.session_identity(
            thread_id,
            agent,
            &account_id,
            &spec,
            &launches,
            strict,
            pilot,
        );
        // The harness depth is fixed at launch. A shallower session must not supply a deeper turn's tools.
        if let Some(key) = shaped.as_mut().filter(|_| depth > 0) {
            key.config_id.push_str(&format!(":depth={depth}"));
        }
        let resume = shaped
            .clone()
            .filter(|_| mate.is_none() && self.native_resume_on());
        // A warm session runs in the mode it was started in, so another mode opens a new one; the resume key leaves the
        // mode out, so the new one resumes the same conversation.
        let key = shaped.filter(|_| chat).map(|s| crate::sessions::Key {
            thread_id,
            agent: s.agent,
            account_id: s.account_id,
            cwd: s.cwd,
            config_id: match &spec.permission_mode {
                Some(m) => format!("{}:mode={m}", s.config_id),
                None => s.config_id,
            },
        });
        if let Some(key) = &key {
            // A placed run takes the thread's warm agent only in a folder this computer still shares, as it is now
            // (`peers::commands::vet_placed_open`); refused, that agent closes.
            if let Err(error) = crate::peers::commands::vet_placed_open(
                &self.store,
                thread_id,
                &spec.cwd,
                reply_mark.as_deref(),
            ) {
                let taken = self.sessions.take(key, std::time::Instant::now());
                self.close_warm(taken.close.into_iter().chain(taken.hit).collect())
                    .await;
                return failed_open(open_guard, error).await;
            }
            self.require_provider(agent)?;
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
            // The identity is not the turn's run id: its scope takes the turn's read only, not flags it never had.
            let (launches, strict) =
                self.connector_launches(agent, thread_id, &identity, depth, mate, read_only);
            (launches, strict || held)
        };
        let mut unclaimed =
            Unclaimed((identity != run_id).then(|| (self.as_ref(), identity.clone())));
        if let Some(identity) = &resume {
            // A chat turn sets another agent's saved session aside for the way back (context handoff); any other
            // open (failover's) consumes what it finds.
            let s = self.store.guard();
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
                .guard()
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
                let usage = move |f: &mut dyn FnMut(&seq_usage::Usage)| {
                    if let Ok(u) = u.lock() {
                        f(&u)
                    }
                };
                spec.limit_sink = Some(LimitSink(seq_usage::live_sink(usage, &account_id)));
            }
        }
        spec.brought_sink = Some(brought_sink(Arc::downgrade(self), &account_id, agent));
        configure_harness_mcp(&mut spec, agent, &self.seqd, &self.socket, &identity, depth);
        let secret = self.secret_for(&identity);
        if let Some(m) = spec.mcp_servers.iter_mut().find(|m| m.name == "seq") {
            m.env
                .retain(|(key, _)| !key.eq_ignore_ascii_case("SEQ_RUN_TOKEN"));
            m.env.push(("SEQ_RUN_TOKEN".into(), secret));
        }
        let mut launches = launches;
        let thread_scope = thread_scope_into_seq(&mut spec, &mut launches);
        scope_connector_launches(&mut launches, &self.seqd, |id| {
            self.connector_secret_for(&identity, id)
        });
        self.register_connector_launches(&identity, &launches);
        configure_connectors(&mut spec, agent, &launches, strict);
        if agent == "claude" {
            seal_claude_mcp_config(&mut spec, &self.secret_for(&identity))?;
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
                        .and_then(|store| seq_mcp::thread::scope_block(&store, &scope, true))
                }) as seq_providers::WhereBlock
            });
        }
        // The session's own identity serves this turn from its first harness call (`seqd mcp` lists its tools at start).
        if identity != run_id {
            self.open_identity(&identity, run_id);
        }
        // Codex maps the run's mode onto its approval policy and sandbox (Ask and Auto: workspace-write in the project
        // folder; Skip, which the person chose: no sandbox). An unattended run is judged as Ask.
        let started = async {
            // The machine-wide agent slot (ticket 1054): idle warm CLIs give theirs up first, then the turn waits.
            let slot = self
                .agent_slot(thread_id, depth, stop.as_deref_mut(), reply_mark.as_deref())
                .await?;
            spec.keepalive.push(Arc::new(slot));
            // A run another of the person's computers placed in a folder here starts only in a folder this computer
            // still shares, checked now that the slot is held (`peers::commands::vet_placed_open`).
            crate::peers::commands::vet_placed_open(
                &self.store,
                thread_id,
                &spec.cwd,
                reply_mark.as_deref(),
            )?;
            let (mut session, resumed) = open_native_session(spec, Some(self)).await?;
            // A provider removed during initialization must not receive the turn.
            if let Err(error) = self.require_provider(agent) {
                session.close().await;
                if stop.is_some_and(|rx| {
                    !matches!(rx.try_recv(), Err(oneshot::error::TryRecvError::Empty))
                }) {
                    return Err(OPEN_STOPPED.into());
                }
                return Err(error);
            }
            Ok((session, resumed))
        };
        let (session, resumed) = match started.await {
            Ok(opened) => opened,
            Err(error) => {
                drop(unclaimed);
                return failed_open(open_guard, error).await;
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
        let harness = AppHarness(self.clone());
        let caps = seq_mcp::Harness::caps(&harness, &caller).await;
        let machines = seq_mcp::Harness::machines(&harness, &caller).await;
        let store = self.store.guard();
        let thread_tools = Some(scope.read_only);
        let mut text = if with_card {
            seq_mcp::environment_text(&store, scope, caps, depth, thread_tools)
        } else {
            seq_mcp::environment_notice(&store, scope, caps, depth, thread_tools)
        };
        if let Some(note) = seq_mcp::machines_note(&machines) {
            text.push_str("\n\n");
            text.push_str(&note);
        }
        text
    }
}

/// An open that failed after its run's fence was set: a fresh run's guard finishes (the run revoked and drained) before
/// the error is returned.
async fn failed_open<T>(open_guard: Option<RunGuard>, error: String) -> Result<T, String> {
    if let Some(guard) = open_guard {
        guard.finish().await;
    }
    Err(error)
}

async fn open_native_session(
    mut spec: SessionSpec,
    live: Option<&Live>,
) -> Result<(Box<dyn Session>, bool), String> {
    // A slot wait or a rejected resume can outlast the person's choice.
    if let Some(live) = live {
        live.require_provider(&spec.account.provider)?;
    }
    // Each driver settles a resume before any prompt (Codex `thread/resume`, ACP `session/load`, Claude's own
    // transcript of the session) and fails its start when it cannot confirm it.
    let requested_resume = spec.resume.is_some();
    match seq_providers::open(spec.clone()).await {
        Ok(session) => Ok((session, requested_resume)),
        Err(error) if requested_resume => {
            // A rejected resume has not started a turn, so retrying once as a new session is safe.
            // The consumed token cannot be replayed, and callers must send packed history.
            spec.resume = None;
            if let Some(live) = live {
                live.require_provider(&spec.account.provider)?;
            }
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

#[cfg(test)]
pub(crate) use tests::{fake_with_env, FakeLogs};

#[cfg(test)]
mod tests;
