//! Off-thread, customer-routed real-data bridge for `NovaV2`.
//!
//! Projects [`V2WorkbenchSnapshot`] and [`V2ThreadDetail`] off the foreground UI thread on the store's read owner
//! ([`crate::store_actor::StoreActor`]): [`Api::sidebar_summary_snapshot`] and one read per detail.
//! Works identically whether the customer has zero Pilots or many Pilots configured: no Pilot
//! handles or mock records are ever hardcoded.
use crate::live::Guard;
use crate::peers::devices::DeviceRow;
use crate::{Api, Events, R};
use sequence_core::memlayers::project_repo;
use sequence_core::rooms::RoomSummaryRow;
use sequence_core::store::{Store, Thread, ThreadStatus};
use sequence_core::sync::Mutex;
use sequence_core::teammates::Teammate;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Arc;

pub mod defaults;
pub mod limits;
pub mod mesh;
pub mod stations;
pub use defaults::{V2ModelDefaults, V2ModelPick};
pub use mesh::{V2MeshMachine, V2MeshProject, V2MeshThread, V2MeshThreads};
pub use stations::{
    V2FleetMachine, V2FleetRun, V2FleetSnapshot, V2GithubNote, V2GithubPr, V2GithubSnapshot,
    V2MemorySnapshot, V2Run, V2RunsSnapshot, V2UsageSnapshot,
};

/// Fallback routing label for PR work actions when no Pilot is installed in the customer's store.
pub const ACTIVE_THREAD_TARGET: &str = "Active thread";

/// Status of a thread row in the `NovaV2` workbench sidebar.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum V2ThreadStatus {
    Working,
    Waiting,
    NeedsYou,
    Failed,
    Done,
    Idle,
    /// The person (or its lead) stopped the run: its own status, neither done nor failed.
    Stopped,
}

/// One top-level thread row projected for the `NovaV2` workbench.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct V2ThreadRow {
    #[serde(default)]
    pub imported: bool,
    pub thread_uid: Option<String>,
    pub id: String,
    /// The project it is filed under: its repository's name when its folder is in a git repository (here, or on the
    /// computer that owns it), the same on every computer; else the folder's name, its workspace, or Main.
    pub workspace: String,
    /// Its folder on this computer; empty for none and for a copy of another computer's thread.
    #[serde(default)]
    pub folder: String,
    /// A synced copy, even before the owner key arrives.
    #[serde(default)]
    pub copy: bool,
    /// Its project's identity on every computer ([`sequence_core::memlayers::project_repo`]): `git:host/owner/repo`
    /// for any spelling of one remote, `path:<hash>` for a folder with no remote, empty for none. Rows group and match
    /// by it, so two repositories that share a name (`workspace`) stay apart.
    #[serde(default)]
    pub repo: String,
    pub title: String,
    pub status: V2ThreadStatus,
    pub elapsed_secs: u64,
    /// When its running turn began (ms since the epoch); `None` while nothing runs. A view counts its clock from it.
    pub started_at_ms: Option<i64>,
    /// Stable host identity for matching that computer's provider offers.
    #[serde(default)]
    pub machine_key: Option<String>,
    pub machine_name: String,
    pub machine_transport: String,
    /// The agent the thread runs on now (`Store::thread_side`), for the row's provider mark.
    #[serde(default)]
    pub agent: String,
    pub branch: String,
    pub diff_add: u32,
    pub diff_del: u32,
    pub pr_number: Option<u32>,
    pub running_subagents: usize,
    pub pinned: bool,
    pub settled: bool,
    pub unread: bool,
    /// When the thread last moved (ms since the epoch): its last message or status change.
    #[serde(default)]
    pub last_at_ms: i64,
    /// What its turn does now; absent while none runs, and until a turn has done something.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub doing: Option<sequence_core::sessions::Doing>,
    /// What its own edits came to, whatever else changed in its folder.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub edits: Option<sequence_core::sessions::Edits>,
}

/// One coding subagent (side session) belonging to a thread.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct V2SubagentRow {
    /// Name of the linked computer, omitted for local work.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub machine_name: Option<String>,
    pub id: String,
    pub title: String,
    pub model: String,
    pub effort: String,
    pub worktree: String,
    pub elapsed_secs: u64,
    /// When its running turn began (ms since the epoch); `None` once it is not running.
    pub started_at_ms: Option<i64>,
    pub running: bool,
    /// Ended: finished, failed or stopped.
    pub done: bool,
    /// Ended because it was stopped (`done` is true too).
    pub stopped: bool,
    /// Ended because its run failed (`done` is true too).
    pub failed: bool,
    /// It works in its lead's folder on this computer (`sessions::SessionRow::parent_folder`): only then do its file
    /// links open the lead's Files.
    #[serde(default)]
    pub parent_folder: bool,
}

/// The refusal of a follow-up queued here for a thread another computer runs: the queue is this computer's.
const QUEUED_ELSEWHERE: &str =
    "This thread runs on another computer, so a message cannot wait in line for it here. \
                                Send it again once the current reply ends.";

/// How a thread's subagents stand: every one is counted once, as running (queued and waiting too), stopped,
/// failed or done (finished, or idle at rest).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct V2SubagentCounts {
    pub total: usize,
    pub running: usize,
    pub done: usize,
    pub stopped: usize,
    pub failed: usize,
}

/// The step a running turn is on now, and when that step began (ms since the epoch).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct V2StepClock {
    pub label: String,
    pub target: String,
    pub started_at_ms: i64,
}

/// Delivery state of a relay trace between threads, agents, or Pilots.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum V2RelayStatus {
    Replied,
    Delivered,
    Waiting,
}

/// One inter-thread or Pilot handoff / relay trace.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct V2RelayTrace {
    pub id: String,
    pub from_id: String,
    pub from_name: String,
    pub to_id: String,
    pub to_name: String,
    pub to_is_pilot: bool,
    pub timestamp: String,
    pub status: V2RelayStatus,
    pub message: String,
    pub reply: Option<(String, String)>,
    pub pr_number: Option<u32>,
}

/// Pull request summary attached to a thread, with customer-routed work target.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct V2PrSummary {
    pub number: u32,
    pub repo: String,
    pub title: String,
    pub author: String,
    pub updated_label: String,
    pub base_branch: String,
    pub head_branch: String,
    pub files_changed: u32,
    pub additions: u32,
    pub deletions: u32,
    pub checks_passing: u32,
    pub checks_total: u32,
    pub checks_running: u32,
    pub watching: bool,
    pub has_pilot_reviewer: bool,
    pub work_target_label: String,
}

/// Immutable off-thread snapshot of the `NovaV2` workbench.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct V2WorkbenchSnapshot {
    pub threads: Vec<V2ThreadRow>,
    pub attention_count: usize,
    pub pilot_count: usize,
    pub machines_online: usize,
    pub machines_total: usize,
    pub has_pilots: bool,
    /// The computer each thread runs on, by thread id: every thread, a side thread too (its Pilot's linked computer,
    /// else its lead's), an archived one included.
    pub machine_by_thread: HashMap<String, String>,
}

/// Detailed real-data projection for a single thread in `NovaV2`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct V2ThreadDetail {
    pub thread_id: String,
    pub subagents: Vec<V2SubagentRow>,
    /// `subagents` counted by how each stands.
    pub subagent_counts: V2SubagentCounts,
    pub relays: Vec<V2RelayTrace>,
    pub pr: Option<V2PrSummary>,
    /// How full the thread's context is: the tokens its last usage said (`Store::thread_context`) of that window;
    /// both values are zero until a window is reported.
    pub context_used: u64,
    pub context_max: u64,
    pub context_compact: Option<u64>,
    pub usage_label: Option<String>,
    pub usage_pct: Option<u8>,
    /// The thread's agent's plan limits, one per account that reported one, for bars with no number.
    pub limits: Vec<V2LimitBar>,
    /// When the thread's running turn began (ms since the epoch); `None` while nothing runs.
    pub turn_started_at_ms: Option<i64>,
    /// This machine's process limiter has a waiter for this thread.
    #[serde(default)]
    pub waiting_for_agent_slot: bool,
    /// The step the running turn is on now; `None` between steps and at rest.
    pub step: Option<V2StepClock>,
    /// A turn a plan limit stopped: the card over the composer. `None` when no limit holds the thread.
    pub limit: Option<limits::V2LimitHold>,
    /// The agent, model and effort the thread runs on now (`Store::thread_side`): what its composer shows until the
    /// person picks another.
    pub seat: sequence_core::context_handoff::Side,
    /// How the account the thread runs on now is connected: `cli` is the person's own sign-in, the others are billed
    /// by the token. `None` when it is not known, as for a thread another computer runs. Never its name.
    #[serde(default)]
    pub account: Option<seq_accounts::AccountKind>,
}

/// One plan limit under the chat box: how much of an account's tightest current window is used, in thousandths
/// (`used_permille / 1000` is the bar's fraction, 0 to 1). No percentage text: the view draws the bar.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct V2LimitBar {
    pub provider: String,
    pub window: seq_usage::WindowKind,
    pub used_permille: u16,
}

/// The bars of `agent`'s provider (`claude`, `claude@ab12cd34` on a linked computer, `claude-opus`, ...) among `limits`:
/// each account with a limit, in their order.
fn limit_bars(limits: &[crate::accounts::AccountPlanLimit], agent: &str) -> Vec<V2LimitBar> {
    let provider = agent
        .split(['@', ':', '-', '/'])
        .next()
        .unwrap_or(agent)
        .trim()
        .to_ascii_lowercase();
    limits
        .iter()
        .filter_map(|row| row.limit.as_ref())
        .filter(|l| l.provider.eq_ignore_ascii_case(&provider))
        .map(|l| V2LimitBar {
            provider: l.provider.clone(),
            window: l.window,
            used_permille: (l.used_pct * 10.0).round().clamp(0.0, 1000.0) as u16,
        })
        .collect()
}

/// One live process or detected local server associated with a thread in `NovaV2`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct V2ProcessRow {
    pub id: String,
    pub label: String,
    pub address: String,
    pub is_server: bool,
    pub tool_target: String,
}

/// Live composer prompt submission request from `NovaV2`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct V2PromptRequest {
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub mentions: Vec<sequence_core::store::ThreadMention>,
    /// Picker identity. Older callers supplied the model alone.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub provider: Option<String>,
    pub thread_id: Option<String>,
    pub project: Option<String>,
    /// The expected repository of a new thread's checkout, as its computer reported it (`host/path`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub project_remote: Option<String>,
    pub machine: Option<String>,
    pub model: String,
    pub effort: String,
    pub text: String,
    /// A new thread starts in a worktree of its own (`create_thread`'s `worktree`): refused, with no thread made,
    /// unless `project` is a git repository. An open thread keeps what it has.
    #[serde(default)]
    pub worktree: bool,
    /// The permission mode picked in the composer, in the agent's own words ([`V2PermissionModes`]): kept for the
    /// thread and passed to its runs. `None` keeps what the thread has.
    #[serde(default)]
    pub permission_mode: Option<String>,
}

pub(crate) type Steers = HashMap<i64, std::collections::VecDeque<(i64, V2PromptRequest)>>;

pub use seq_providers::modes::{ModeKind as V2PermissionKind, ModeOption as V2PermissionMode};

/// The permission modes the composer offers for a thread: the modes of the agent its model runs on, in that CLI's own
/// words and cycle order (`seq_providers::modes`), the CLI's default (full auto) and the one picked for the thread.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct V2PermissionModes {
    pub provider: String,
    pub modes: Vec<V2PermissionMode>,
    pub default: String,
    pub selected: String,
}

/// `mode` is one `agent` offers, or the error that says it is not.
pub(crate) fn offered_mode(agent: &str, mode: &str) -> R<()> {
    match seq_providers::modes::provider_modes(agent) {
        Some(m) if m.has(mode) => Ok(()),
        _ => Err(format!("{agent} has no permission mode called {mode}.")),
    }
}

/// Sidebar action on one workbench thread. Persists through the same store calls as the home sidebar.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum V2ThreadAction {
    Pin,
    Unpin,
    Rename(String),
    Settle,
    Unsettle,
    Archive,
}

fn now_ms() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_millis() as i64)
}

fn elapsed_secs_since(now: i64, updated_at: i64) -> u64 {
    if updated_at <= 0 || now <= updated_at {
        0
    } else {
        ((now - updated_at) / 1000) as u64
    }
}

fn relative_age_label(now: i64, ts_ms: i64) -> String {
    let secs = elapsed_secs_since(now, ts_ms);
    if secs < 60 {
        "just now".to_string()
    } else if secs < 3600 {
        format!("{}m ago", secs / 60)
    } else if secs < 86_400 {
        format!("{}h ago", secs / 3600)
    } else {
        format!("{}d ago", secs / 86_400)
    }
}

/// How many of a thread's newest rows are read for the step its run is on now.
const STEP_WINDOW: i64 = 200;

/// When thread `tid`'s running turn began: its run's first row, else its newest prompt.
fn turn_started_at(s: &Store, tid: i64) -> Option<i64> {
    s.run_started_at(tid)
        .ok()
        .flatten()
        .or_else(|| s.last_prompt_author(tid).ok().flatten().map(|(_, at)| at))
}

/// The step thread `tid`'s newest run is on now: its last `running` step that no later row of the same id ended.
fn open_step(s: &Store, tid: i64) -> Option<V2StepClock> {
    let rows = s.messages(tid, 0, STEP_WINDOW).ok()?;
    let run = rows.iter().rev().find_map(|m| m.run_id.clone());
    let mut open: Vec<(Option<String>, V2StepClock)> = Vec::new();
    for m in rows.iter().filter(|m| m.kind == "step" && m.run_id == run) {
        let Ok(v) = crate::json_from_str::<serde_json::Value>(&m.body) else {
            continue;
        };
        let field = |k: &str| {
            v.get(k)
                .and_then(|x| x.as_str())
                .unwrap_or_default()
                .to_string()
        };
        let id = v.get("id").and_then(|x| x.as_str()).map(str::to_string);
        let (label, target) = (field("label"), field("target"));
        let same = |(oid, c): &(Option<String>, V2StepClock)| match (&id, oid) {
            (Some(a), Some(b)) => a == b,
            _ => c.label == label && c.target == target,
        };
        if field("status") == "running" {
            if !open.iter().any(same) {
                let clock = V2StepClock {
                    label,
                    target,
                    started_at_ms: m.created_at,
                };
                open.push((id, clock));
            }
        } else {
            open.retain(|o| !same(o));
        }
    }
    open.pop().map(|(_, c)| c)
}

fn path_basename(raw: &str) -> String {
    let trimmed = raw.trim().trim_end_matches(['/', '\\']);
    if trimmed.is_empty() {
        return "Main".to_string();
    }
    trimmed
        .rsplit(['/', '\\'])
        .next()
        .filter(|s| !s.is_empty())
        .unwrap_or("Main")
        .to_string()
}

/// The project a thread is filed under ([`V2ThreadRow::workspace`]). `repo` is its folder's repository
/// ([`sequence_core::memlayers::project_repo`]): this computer's folder's, or for a copy of another computer's thread the
/// one that computer logged. A git repository is named by its last path part, so a worktree folder named `main` and
/// every computer's clone file under one name.
fn workspace_for_thread(
    thread: &Thread,
    repo: Option<&str>,
    workspaces: &HashMap<i64, String>,
) -> String {
    if let Some(name) = repo
        .and_then(|r| r.strip_prefix("git:"))
        .and_then(|r| r.rsplit('/').next())
        .filter(|n| !n.is_empty())
    {
        return name.to_string();
    }
    if let Some(project) = thread.project.as_deref().filter(|p| !p.trim().is_empty()) {
        return path_basename(project);
    }
    if let Some(ws) = workspaces
        .get(&thread.id)
        .filter(|w| !w.trim().is_empty() && !w.starts_with("personal-local-"))
    {
        return ws.clone();
    }
    "Main".to_string()
}

fn parse_pr_number(text: &str) -> Option<u32> {
    if let Some(pos) = text.find("/pull/") {
        let rest = &text[pos + "/pull/".len()..];
        let digits: String = rest.chars().take_while(|c| c.is_ascii_digit()).collect();
        if !digits.is_empty() {
            return digits.parse::<u32>().ok();
        }
    }
    let bytes = text.as_bytes();
    for i in 0..bytes.len() {
        if bytes[i] == b'#' {
            let digits: String = text[i + 1..]
                .chars()
                .take_while(|c| c.is_ascii_digit())
                .collect();
            if !digits.is_empty() {
                if let Ok(n) = digits.parse::<u32>() {
                    if n > 0 {
                        return Some(n);
                    }
                }
            }
        }
    }
    None
}

fn parse_pr_repo(url: &str) -> Option<String> {
    let pos = url.find("/pull/")?;
    let prefix = &url[..pos];
    let parts: Vec<&str> = prefix.split('/').filter(|s| !s.is_empty()).collect();
    if parts.len() >= 2 {
        let owner = parts[parts.len() - 2];
        let repo = parts[parts.len() - 1];
        Some(format!("{owner}/{repo}"))
    } else {
        None
    }
}

fn row_status(status: &str, summary: Option<&RoomSummaryRow>, settled: bool) -> V2ThreadStatus {
    if summary.is_some_and(|r| r.waiting_count > 0) {
        return V2ThreadStatus::NeedsYou;
    }
    match status {
        "running" | "queued" => V2ThreadStatus::Working,
        "waiting" => V2ThreadStatus::Waiting,
        "failed" | "error" => V2ThreadStatus::Failed,
        "done" => V2ThreadStatus::Done,
        "stopped" => V2ThreadStatus::Stopped,
        _ => {
            if summary.is_some_and(|r| r.failed_count > 0) {
                V2ThreadStatus::Failed
            } else if settled {
                V2ThreadStatus::Done
            } else {
                V2ThreadStatus::Idle
            }
        }
    }
}

fn device_transport(dev: &DeviceRow) -> String {
    if dev.this {
        "local".to_string()
    } else if dev.remote {
        "ssh".to_string()
    } else {
        dev.path
            .as_deref()
            .filter(|p| !p.trim().is_empty())
            .unwrap_or("relay")
            .to_string()
    }
}

/// Choose the customer-configured Pilot to route PR work to, if any Pilot is installed.
/// Never invents or hardcodes a Pilot handle: returns `None` when the store has 0 Pilots.
fn pick_pr_pilot<'a>(
    pilots: &'a [Teammate],
    active_pilot_id: Option<&str>,
) -> Option<&'a Teammate> {
    if pilots.is_empty() {
        return None;
    }
    if let Some(active) = active_pilot_id.filter(|id| !id.trim().is_empty()) {
        if let Some(found) = pilots.iter().find(|p| p.id.eq_ignore_ascii_case(active)) {
            return Some(found);
        }
    }
    let mentions_review = |p: &Teammate| {
        let hay = format!(
            "{} {} {}",
            p.role.to_ascii_lowercase(),
            p.job.to_ascii_lowercase(),
            p.routing
                .as_deref()
                .unwrap_or_default()
                .to_ascii_lowercase()
        );
        hay.contains("review") || hay.contains("pull request") || hay.contains("pr ")
    };
    pilots
        .iter()
        .find(|p| mentions_review(p))
        .or_else(|| pilots.first())
}

fn pr_watch_verdict(store: &Store, tid: i64) -> (bool, Option<String>) {
    let key = format!("thread.pr_watch.{tid}");
    let raw = store.kv(&key).ok().flatten();
    match raw.and_then(|r| crate::json_from_str::<serde_json::Value>(&r).ok()) {
        Some(v) => (
            true,
            v.get("verdict")
                .and_then(|x| x.as_str())
                .map(str::to_string),
        ),
        None => (false, None),
    }
}

fn build_thread_detail(
    s: &Store,
    data: Option<PathBuf>,
    tid: i64,
    usage_label: Option<String>,
    usage_pct: Option<u8>,
    plan_limits: &[crate::accounts::AccountPlanLimit],
) -> R<V2ThreadDetail> {
    let thread = s
        .thread(tid)
        .map_err(crate::e)?
        .ok_or_else(|| format!("thread {tid} not found"))?;
    let now = now_ms();

    let pilots: Vec<Teammate> = s
        .teammates_in_workspace(None)
        .unwrap_or_default()
        .into_iter()
        .filter(|t| t.device.is_none())
        .collect();
    let pilot_by_id: HashMap<String, &Teammate> = pilots
        .iter()
        .map(|p| (p.id.to_ascii_lowercase(), p))
        .collect();

    // 1. Subagents (side coding sessions).
    let session_rows = sequence_core::sessions::rows(s, data.as_deref(), tid).unwrap_or_default();
    let handoffs = s.handoffs(tid).unwrap_or_default();
    let (pending, delivered) = sequence_core::inbox::received(s, tid).unwrap_or_default();
    // Only the threads this one names: its side threads, the threads it handed work to, its inbox's senders.
    let named: Vec<i64> = (session_rows.iter().map(|r| r.id))
        .chain(handoffs.iter().map(|h| h.thread_id))
        .chain((pending.iter().chain(&delivered)).flat_map(|h| [h.from_thread, h.to_thread]))
        .collect();
    let named = s.threads_among(&named).unwrap_or_default();
    let thread_by_id: HashMap<i64, &Thread> = named.iter().map(|t| (t.id, t)).collect();
    let mut subagents = Vec::with_capacity(session_rows.len());
    for row in &session_rows {
        let child = thread_by_id.get(&row.id).copied();
        let running = ThreadStatus::parse(&row.status).is_some_and(ThreadStatus::is_working);
        let stopped = row.status == ThreadStatus::Stopped.as_str();
        let failed = row.status == ThreadStatus::Failed.as_str();
        let done = stopped || failed || row.status == ThreadStatus::Done.as_str();
        let started_at_ms = running.then(|| turn_started_at(s, row.id)).flatten();
        let effort = pilot_by_id
            .get(&row.agent.to_ascii_lowercase())
            .and_then(|p| p.effort.clone())
            .unwrap_or_default();
        let worktree = child
            .and_then(|c| c.worktree.as_ref())
            .map(|w| w.branch.clone())
            .unwrap_or_default();
        let elapsed_secs = match started_at_ms {
            Some(at) => elapsed_secs_since(now, at),
            None if running => child.map_or(0, |c| elapsed_secs_since(now, c.updated_at)),
            None => 0,
        };
        subagents.push(V2SubagentRow {
            machine_name: row.machine_name.clone(),
            id: row.id.to_string(),
            title: row.title.clone(),
            model: if row.model.is_empty() {
                row.agent.clone()
            } else {
                row.model.clone()
            },
            effort,
            worktree,
            elapsed_secs,
            started_at_ms,
            running,
            done,
            stopped,
            failed,
            parent_folder: row.parent_folder,
        });
    }
    let mut subagent_counts = V2SubagentCounts {
        total: subagents.len(),
        ..V2SubagentCounts::default()
    };
    for a in &subagents {
        if a.running {
            subagent_counts.running += 1;
        } else if a.stopped {
            subagent_counts.stopped += 1;
        } else if a.failed {
            subagent_counts.failed += 1;
        } else {
            subagent_counts.done += 1;
        }
    }

    // 2. Relays: groupchat handoffs + inter-thread inbox handoffs.
    let mut relays = Vec::new();
    let summary_row = s.room_summary_of_thread(tid).ok().flatten();
    let thread_pr_url = s.session_pr(tid).ok().flatten();
    let thread_pr_num = summary_row
        .as_ref()
        .and_then(|r| r.pr_number)
        .and_then(|n| u32::try_from(n).ok())
        .or_else(|| thread_pr_url.as_deref().and_then(parse_pr_number));

    for h in handoffs {
        let from_pilot = pilot_by_id.get(&h.from.to_ascii_lowercase()).copied();
        let to_pilot = pilot_by_id.get(&h.to.to_ascii_lowercase()).copied();
        let from_name = from_pilot
            .map(|p| p.name.clone())
            .unwrap_or_else(|| h.from.clone());
        let to_name = to_pilot
            .map(|p| p.name.clone())
            .unwrap_or_else(|| h.to.clone());
        let handoff_thread = thread_by_id.get(&h.thread_id).copied();
        let reply_text = s
            .last_reply(h.thread_id)
            .ok()
            .flatten()
            .filter(|t| !t.trim().is_empty())
            .or_else(|| {
                s.transcript(h.thread_id, 50)
                    .ok()?
                    .into_iter()
                    .rev()
                    .find(|m| m.role != "user" && !m.body.trim().is_empty())
                    .map(|m| m.body)
            });
        let (status, reply) = if let Some(text) = reply_text {
            (V2RelayStatus::Replied, Some((to_name.clone(), text)))
        } else if handoff_thread
            .is_some_and(|t| ThreadStatus::parse(&t.status).is_some_and(ThreadStatus::is_working))
        {
            (V2RelayStatus::Waiting, None)
        } else {
            (V2RelayStatus::Delivered, None)
        };
        let ts = handoff_thread.map_or(thread.updated_at, |t| t.updated_at);
        relays.push(V2RelayTrace {
            id: format!("handoff-{}", h.thread_id),
            from_id: h.from,
            from_name,
            to_id: h.to,
            to_name,
            to_is_pilot: to_pilot.is_some(),
            timestamp: relative_age_label(now, ts),
            status,
            message: h.task.clone(),
            reply,
            pr_number: parse_pr_number(&h.task).or(thread_pr_num),
        });
    }

    for h in pending.into_iter().chain(delivered) {
        let from_title = thread_by_id
            .get(&h.from_thread)
            .map(|t| t.title.clone())
            .unwrap_or_else(|| format!("Thread {}", h.from_thread));
        let to_thread = thread_by_id.get(&h.to_thread).copied();
        let to_title = to_thread
            .map(|t| t.title.clone())
            .unwrap_or_else(|| format!("Thread {}", h.to_thread));
        let to_is_pilot =
            to_thread.is_some_and(|t| pilot_by_id.contains_key(&t.agent.to_ascii_lowercase()));
        let status = match h.state.as_str() {
            "pending" | "inflight" => V2RelayStatus::Waiting,
            _ => V2RelayStatus::Delivered,
        };
        relays.push(V2RelayTrace {
            id: format!("inbox-{}", h.id),
            from_id: h.from_thread.to_string(),
            from_name: from_title,
            to_id: h.to_thread.to_string(),
            to_name: to_title,
            to_is_pilot,
            timestamp: relative_age_label(now, thread.updated_at),
            status,
            message: h.body.clone(),
            reply: None,
            pr_number: parse_pr_number(&h.body).or(thread_pr_num),
        });
    }

    // 3. PR Summary with customer-routed work target (0-Pilot or Pilot-enabled).
    let pr = thread_pr_num.map(|number| {
        let repo = thread_pr_url
            .as_deref()
            .and_then(parse_pr_repo)
            .unwrap_or_else(|| {
                thread
                    .project
                    .as_deref()
                    .map(path_basename)
                    .unwrap_or_else(|| "Main".to_string())
            });
        let base_branch = s
            .kv(&format!("thread.worktree_base.{tid}"))
            .ok()
            .flatten()
            .filter(|b| !b.trim().is_empty())
            .unwrap_or_else(|| "main".to_string());
        let head_branch = thread
            .worktree
            .as_ref()
            .map(|w| w.branch.clone())
            .unwrap_or_default();
        let additions = summary_row.as_ref().map_or(0, |r| {
            u32::try_from(r.diff_added.max(0)).unwrap_or(u32::MAX)
        });
        let deletions = summary_row.as_ref().map_or(0, |r| {
            u32::try_from(r.diff_removed.max(0)).unwrap_or(u32::MAX)
        });
        let files_changed = session_rows
            .iter()
            .map(|r| u32::try_from(r.files).unwrap_or(u32::MAX))
            .fold(0u32, u32::saturating_add);
        let (watching, verdict) = pr_watch_verdict(s, tid);
        let (checks_passing, checks_total, checks_running) = match verdict.as_deref() {
            Some("green") => (1, 1, 0),
            Some("pending") => (0, 1, 1),
            Some("red") | Some("conflict") => (0, 1, 0),
            _ => (0, 0, 0),
        };
        let active_pilot = summary_row
            .as_ref()
            .and_then(|r| r.active_pilot_id.as_deref());
        let picked_pilot = pick_pr_pilot(&pilots, active_pilot);
        let (has_pilot_reviewer, work_target_label) = match picked_pilot {
            Some(p) => (true, format!("@{}", p.id)),
            None => (false, ACTIVE_THREAD_TARGET.to_string()),
        };
        let author = std::env::var("USER")
            .or_else(|_| std::env::var("USERNAME"))
            .ok()
            .filter(|u| !u.trim().is_empty())
            .unwrap_or_else(|| "you".to_string());
        V2PrSummary {
            number,
            repo,
            title: thread.title.clone(),
            author,
            updated_label: relative_age_label(now, thread.updated_at),
            base_branch,
            head_branch,
            files_changed,
            additions,
            deletions,
            checks_passing,
            checks_total,
            checks_running,
            watching,
            has_pilot_reviewer,
            work_target_label,
        }
    });

    // Lifetime spend cannot tell us how much is in the current window.
    let (context_used, context_max) = s.thread_context(tid).unwrap_or_default();

    // 5. Clocks: when the running turn and its open step began.
    let working = ThreadStatus::parse(&thread.status).is_some_and(ThreadStatus::is_working);
    let turn_started_at_ms = working.then(|| turn_started_at(s, tid)).flatten();
    let step = if working { open_step(s, tid) } else { None };
    let seat =
        s.thread_side(tid)
            .ok()
            .flatten()
            .unwrap_or_else(|| sequence_core::context_handoff::Side {
                agent: thread.agent.clone(),
                ..Default::default()
            });

    Ok(V2ThreadDetail {
        thread_id: tid.to_string(),
        subagents,
        subagent_counts,
        relays,
        pr,
        context_used,
        context_max,
        context_compact: None,
        usage_label,
        usage_pct,
        limits: limit_bars(plan_limits, &seat.agent),
        turn_started_at_ms,
        waiting_for_agent_slot: sequence_core::agent_slots::global().is_waiting(tid),
        step,
        limit: limits::thread_hold(s, &thread, now),
        seat,
        account: None,
    })
}

fn prompt_title(text: &str) -> String {
    let first_line = text
        .lines()
        .map(str::trim)
        .find(|line| !line.is_empty())
        .unwrap_or("New thread");
    // Only drop a greeting when it introduces a request. "Hello world" remains a valid title.
    fn after<'a>(line: &'a str, prefixes: &[&str]) -> Option<&'a str> {
        prefixes.iter().find_map(|p| {
            line.get(..p.len())?
                .eq_ignore_ascii_case(p)
                .then(|| &line[p.len()..])
        })
    }
    let line = first_line
        .split_whitespace()
        .take(73)
        .collect::<Vec<_>>()
        .join(" ");
    let ask = after(
        &line,
        &["hello, ", "hello ", "hi, ", "hi ", "hey, ", "hey "],
    )
    .unwrap_or(&line);
    let request = after(ask, &["can you ", "could you ", "would you ", "please "])
        .map(|s| s.trim_end_matches('?'))
        .and_then(|s| {
            let mut chars = s.chars();
            let first = chars.next()?.to_ascii_uppercase();
            Some(format!("{first}{}", chars.as_str()))
        });
    let title = request.as_deref().unwrap_or(&line);
    let mut out: String = title.chars().take(72).collect();
    if title.len() > out.len() && !title[out.len()..].starts_with(' ') {
        if let Some(end) = out.rfind(' ').filter(|&end| end >= 36) {
            out.truncate(end);
        }
    }
    out.trim_end().to_string()
}

fn resolve_agent_for_model(
    reg: &sequence_core::providers::Registry,
    model: &str,
    existing: Option<&str>,
) -> String {
    let m = model.trim();
    if !m.is_empty() {
        if let Some(p) = reg.providers.iter().find(|p| p.id.eq_ignore_ascii_case(m)) {
            return p.id.clone();
        }
        if let Some(p) = reg.providers.iter().find(|p| {
            p.models
                .iter()
                .any(|pm| pm.id.eq_ignore_ascii_case(m) || pm.name.eq_ignore_ascii_case(m))
        }) {
            return p.id.clone();
        }
    }
    if let Some(agent) = existing.filter(|a| !a.trim().is_empty()) {
        return agent.to_string();
    }
    Api::detect_agents()
        .into_iter()
        .next()
        .map(|d| d.kind)
        .unwrap_or_else(|| "auto".to_string())
}

/// The agent a composer pick is for: the provider it names, else the one its model resolves to
/// ([`resolve_agent_for_model`]). A model id can name another agent's model (Grok's and Cursor's `auto`) or none.
fn picked_agent(
    reg: &sequence_core::providers::Registry,
    provider: Option<&str>,
    model: &str,
    existing: Option<&str>,
) -> String {
    match provider.map(str::trim).filter(|p| !p.is_empty()) {
        Some(p) => p.to_string(),
        None => resolve_agent_for_model(reg, model, existing),
    }
}

fn is_loopback_url(url: &str) -> bool {
    let lower = url.trim().to_ascii_lowercase();
    let rest = lower
        .strip_prefix("http://")
        .or_else(|| lower.strip_prefix("https://"))
        .unwrap_or("");
    rest.starts_with("localhost:")
        || rest.starts_with("localhost/")
        || rest == "localhost"
        || rest.starts_with("127.0.0.1:")
        || rest.starts_with("127.0.0.1/")
        || rest == "127.0.0.1"
        || rest.starts_with("[::1]:")
        || rest.starts_with("[::1]/")
        || rest == "[::1]"
}

fn server_label_for_url(url: &str) -> String {
    let trimmed = url.trim();
    let host_port = trimmed
        .strip_prefix("http://")
        .or_else(|| trimmed.strip_prefix("https://"))
        .unwrap_or(trimmed)
        .split('/')
        .next()
        .unwrap_or(trimmed);
    if host_port.is_empty() {
        "Local server".to_string()
    } else {
        host_port.to_string()
    }
}

fn extract_loopback_urls(text: &str) -> Vec<String> {
    let mut found = Vec::new();
    for token in text.split_whitespace() {
        let cleaned = token.trim_matches(|c: char| {
            matches!(
                c,
                '"' | '\'' | '(' | ')' | '[' | ']' | '<' | '>' | ',' | ';'
            )
        });
        let cleaned = cleaned.trim_end_matches('.');
        if is_loopback_url(cleaned) && !found.iter().any(|u: &String| u == cleaned) {
            found.push(cleaned.to_string());
        }
    }
    found
}

fn build_live_processes(s: &Store, data: Option<PathBuf>, tid: i64) -> R<Vec<V2ProcessRow>> {
    let thread = s
        .thread(tid)
        .map_err(crate::e)?
        .ok_or_else(|| format!("thread {tid} not found"))?;

    let mut rows = Vec::new();
    let mut seen_addresses = Vec::new();

    // 1. Detected localhost app URL stored for this thread.
    if let Some(url) = crate::live::thread_app_url(s, tid) {
        let trimmed = url.trim().to_string();
        if is_loopback_url(&trimmed) {
            seen_addresses.push(trimmed.clone());
            rows.push(V2ProcessRow {
                id: format!("app-{tid}"),
                label: server_label_for_url(&trimmed),
                address: trimmed,
                is_server: true,
                tool_target: "preview".to_string(),
            });
        }
    }

    // 2. Active thread run and any loopback URLs announced while running.
    if ThreadStatus::Running.is(&thread.status) {
        let title = if thread.title.trim().is_empty() {
            format!("Thread {tid}")
        } else {
            thread.title.clone()
        };
        rows.push(V2ProcessRow {
            id: format!("thread-{tid}"),
            label: title,
            address: "local".to_string(),
            is_server: false,
            tool_target: thread.agent.clone(),
        });
        if let Ok(msgs) = s.transcript(tid, 30) {
            for (idx, msg) in msgs.iter().enumerate() {
                for url in extract_loopback_urls(&msg.body) {
                    if !seen_addresses.iter().any(|a| a == &url) {
                        seen_addresses.push(url.clone());
                        rows.push(V2ProcessRow {
                            id: format!("server-{tid}-{idx}"),
                            label: server_label_for_url(&url),
                            address: url,
                            is_server: true,
                            tool_target: "preview".to_string(),
                        });
                    }
                }
            }
        }
    }

    // 3. Running child coding sessions belonging to this thread.
    let session_rows = sequence_core::sessions::rows(s, data.as_deref(), tid).unwrap_or_default();
    for row in session_rows {
        if ThreadStatus::Running.is(&row.status) {
            rows.push(V2ProcessRow {
                id: format!("session-{}", row.id),
                label: if row.title.trim().is_empty() {
                    format!("Session {}", row.id)
                } else {
                    row.title
                },
                address: if row.runs_on.trim().is_empty() {
                    "local".to_string()
                } else {
                    row.runs_on
                },
                is_server: false,
                tool_target: row.agent,
            });
        }
    }

    Ok(rows)
}

fn coding_row(t: &Thread) -> bool {
    // Project leads still belong here. A Workspace channel has no lead agent.
    !t.archived
        && t.parent_id.is_none()
        && !matches!(t.kind.as_str(), "member" | "handoff")
        && (t.kind != "project" || !t.agent.is_empty())
}

impl Api {
    /// Project an immutable [`V2WorkbenchSnapshot`] off the foreground thread using
    /// [`Api::sidebar_summary_snapshot`] plus live machine and Pilot counts. Never locks the
    /// writer SQLite connection on the UI thread.
    pub fn v2_workbench_snapshot(&self) -> R<Arc<V2WorkbenchSnapshot>> {
        let snap = self.sidebar_summary_snapshot();
        let devices = self.devices_list().map(|l| l.devices).unwrap_or_default();
        let continuing = self
            .peers()
            .and_then(|p| p.with_quiet(|m| Ok(m.continuation_threads())))
            .unwrap_or_default();
        let machines_total = devices.len().max(1);
        let machines_online = devices.iter().filter(|d| d.online).count().max(1);
        let local_key = devices
            .iter()
            .find(|d| d.this)
            .map(|d| d.key.as_str())
            .filter(|k| !k.is_empty());
        let local_name = devices
            .iter()
            .find(|d| d.this)
            .map(|d| d.name.clone())
            .filter(|n| !n.trim().is_empty())
            .unwrap_or_else(|| "This computer".to_string());
        let device_by_key: HashMap<&str, &DeviceRow> = devices
            .iter()
            .filter(|d| !d.key.is_empty())
            .map(|d| (d.key.as_str(), d))
            .collect();

        let pilot_count = snap.teammates.iter().filter(|t| t.device.is_none()).count();
        let has_pilots = pilot_count > 0;

        let mut running_kids: HashMap<i64, usize> = HashMap::new();
        for t in &snap.threads {
            if let Some(pid) = t.parent_id {
                if !t.archived
                    && ThreadStatus::parse(&t.status).is_some_and(ThreadStatus::is_working)
                {
                    *running_kids.entry(pid).or_insert(0) += 1;
                }
            }
        }

        let channel = self.peers().ok().and_then(|p| p.env().cloned());
        // One read for the clocks of the rows at work and the linked computers of side threads.
        let live_ids: Vec<i64> = snap
            .threads
            .iter()
            .filter(|t| {
                !t.archived
                    && t.parent_id.is_none()
                    && ThreadStatus::parse(&t.status).is_some_and(ThreadStatus::is_working)
            })
            .map(|t| t.id)
            .collect();
        let side_ids: Vec<i64> = snap
            .threads
            .iter()
            .filter(|t| t.parent_id.is_some())
            .map(|t| t.id)
            .collect();
        let working = |t: &Thread| {
            let there = channel.as_ref().and_then(|env| env.live_status(t.id));
            ThreadStatus::parse(there.as_deref().unwrap_or(&t.status))
                .is_some_and(ThreadStatus::is_working)
        };
        let top: Vec<(i64, bool)> = (snap.threads.iter())
            .filter(|t| coding_row(t))
            .map(|t| (t.id, working(t)))
            .collect();
        let top_ids: Vec<i64> = top.iter().map(|t| t.0).collect();
        let (started, side_devices, agents, pins, elsewhere, owners, mut glances) =
            self.reads(move |s| {
                let mut glances = HashMap::new();
                for (id, working) in top {
                    let doing = match working {
                        true => sequence_core::sessions::doing(s, id).map_err(crate::e)?,
                        false => None,
                    };
                    let edits = sequence_core::sessions::edits(s, id).map_err(crate::e)?;
                    glances.insert(id, (doing, edits));
                }
                let agents: HashMap<i64, String> = top_ids
                    .iter()
                    .filter_map(|&id| Some((id, s.thread_side(id).ok()??.agent)))
                    .collect();
                let pins: HashMap<i64, String> = top_ids
                    .iter()
                    .filter_map(|&id| Some((id, crate::peers::devices::run_on(s, id)?)))
                    .collect();
                let started: HashMap<i64, i64> = live_ids
                    .into_iter()
                    .filter_map(|id| turn_started_at(s, id).map(|at| (id, at)))
                    .collect();
                let devices: HashMap<i64, String> = side_ids
                    .into_iter()
                    .filter_map(|id| Some((id, sequence_core::sessions::runs_on(s, id)?)))
                    .collect();
                let elsewhere: HashMap<i64, (String, String)> = top_ids
                    .into_iter()
                    .filter_map(|id| {
                        let there = s.run_on_project(id).ok()??;
                        Some((id, (there.folder, there.project)))
                    })
                    .collect();
                Ok::<_, String>((
                    started,
                    devices,
                    agents,
                    pins,
                    elsewhere,
                    s.thread_owners()?,
                    glances,
                ))
            })?;
        // Another computer's folder is filed by what that computer reported, never by this computer's disk.
        let started_elsewhere = |t: &Thread| {
            (elsewhere.get(&t.id)).is_some_and(|(folder, _)| t.project.as_deref() == Some(folder))
        };
        // Each folder here by its repository, read on the blocking pool (each looks for its `.git`).
        let mut folders: Vec<String> = snap
            .threads
            .iter()
            .filter(|t| coding_row(t) && !owners.contains_key(&t.id) && !started_elsewhere(t))
            .filter_map(|t| t.project.clone())
            .filter(|f| !f.trim().is_empty())
            .collect();
        folders.sort();
        folders.dedup();
        let repos: HashMap<String, String> = off_ui(move || {
            folders
                .into_iter()
                .map(|f| {
                    let k = sequence_core::memlayers::project_key(&f);
                    (f, project_repo(&k).to_string())
                })
                .collect()
        })?;

        let now = now_ms();
        let mut threads = Vec::new();
        for t in &snap.threads {
            if !coding_row(t) {
                continue;
            }
            let summary = snap.summary_by_thread.get(&t.id);
            let settled = snap
                .thread_marks
                .get(&t.id)
                .is_some_and(|m| m.settled_at.is_some())
                || summary.is_some_and(|r| r.settled_at.is_some());
            let owner = owners.get(&t.id);
            let remote_status = owner
                .filter(|o| o.confirmed)
                .and_then(|_| channel.as_ref()?.live_status(t.id));
            let state = remote_status.as_deref().unwrap_or(&t.status);
            let status = if continuing.contains(&t.id) {
                V2ThreadStatus::Working
            } else {
                row_status(state, summary, settled)
            };
            // An approval changes the badge, but the underlying turn can still be stopped.
            let live = ThreadStatus::parse(state).is_some_and(ThreadStatus::is_working);
            let started_at_ms = started.get(&t.id).copied();
            let elapsed_secs = if live {
                elapsed_secs_since(now, started_at_ms.unwrap_or(t.updated_at))
            } else {
                0
            };
            // A synced copy runs on its owner, even before the circle has supplied its key.
            let host = summary
                .and_then(|r| r.host_device_id.as_deref())
                .filter(|k| !k.is_empty());
            let pin = pins
                .get(&t.id)
                .map(String::as_str)
                .filter(|k| !k.is_empty());
            let target = match owner {
                Some(o) if o.confirmed => o.key.as_deref(),
                Some(_) => None,
                None => host.or(pin),
            };
            let (machine_name, machine_transport) =
                match target.and_then(|k| device_by_key.get(k).copied()) {
                    Some(dev) if owner.is_none() || !dev.this => {
                        (dev.name.clone(), device_transport(dev))
                    }
                    _ if owner.is_some() || (target.is_some() && target != local_key) => {
                        ("Another computer".to_string(), "relay".to_string())
                    }
                    _ => (local_name.clone(), "local".to_string()),
                };
            let branch = t
                .worktree
                .as_ref()
                .map(|w| w.branch.clone())
                .unwrap_or_default();
            let diff_add = summary.map_or(0, |r| {
                u32::try_from(r.diff_added.max(0)).unwrap_or(u32::MAX)
            });
            let diff_del = summary.map_or(0, |r| {
                u32::try_from(r.diff_removed.max(0)).unwrap_or(u32::MAX)
            });
            let pr_number = summary
                .and_then(|r| r.pr_number)
                .and_then(|n| u32::try_from(n).ok());
            // The summary's `subagent_count` is every child it ever had; the row says how many still run.
            let running_subagents = running_kids.get(&t.id).copied().unwrap_or(0);
            let title = if t.title.trim().is_empty() {
                format!("Thread {}", t.id)
            } else {
                t.title.clone()
            };
            let (repo, folder) = match owner {
                Some(o) => (o.project.as_deref().map(project_repo), None),
                None if started_elsewhere(t) => (
                    elsewhere.get(&t.id).map(|(_, repo)| project_repo(repo)),
                    t.project.clone(),
                ),
                None => (
                    t.project
                        .as_deref()
                        .and_then(|f| repos.get(f))
                        .map(String::as_str),
                    t.project.clone(),
                ),
            };
            let (doing, edits) = glances.remove(&t.id).unwrap_or_default();
            threads.push(V2ThreadRow {
                // Hide sharing actions when the store could not verify a row.
                imported: snap
                    .imported_threads
                    .as_ref()
                    .is_none_or(|ids| ids.contains(&t.id)),
                thread_uid: summary.map(|r| r.room_uid.clone()),
                id: t.id.to_string(),
                workspace: owner
                    .and_then(|o| o.project_leaf.clone())
                    .unwrap_or_else(|| workspace_for_thread(t, repo, &snap.thread_workspaces)),
                folder: folder.unwrap_or_default(),
                copy: owner.is_some(),
                repo: repo.unwrap_or_default().to_string(),
                title,
                status,
                elapsed_secs,
                started_at_ms,
                machine_key: target
                    .filter(|_| machine_transport != "local")
                    .map(str::to_owned),
                machine_name,
                machine_transport,
                agent: agents
                    .get(&t.id)
                    .cloned()
                    .unwrap_or_else(|| t.agent.clone()),
                branch,
                diff_add,
                diff_del,
                pr_number,
                running_subagents,
                pinned: t.pinned,
                settled,
                unread: summary.is_some_and(|r| r.unread_count > 0),
                last_at_ms: t.updated_at,
                doing,
                edits,
            });
        }

        let row_attention = threads
            .iter()
            .filter(|r| matches!(r.status, V2ThreadStatus::NeedsYou | V2ThreadStatus::Failed))
            .count();
        // Command Center files a finished worktree thread under Settled, so its merge is no attention here.
        let attention_count = (snap.store_waiting - snap.store_merges).max(row_attention);

        // Every thread's computer: a top-level row's own; a side thread's linked computer, else its lead's.
        let mut machine_by_thread: HashMap<String, String> = threads
            .iter()
            .map(|r| (r.id.clone(), r.machine_name.clone()))
            .collect();
        let parent_of: HashMap<i64, Option<i64>> =
            snap.threads.iter().map(|t| (t.id, t.parent_id)).collect();
        for t in &snap.threads {
            if machine_by_thread.contains_key(&t.id.to_string()) {
                continue;
            }
            let name = side_devices.get(&t.id).cloned().unwrap_or_else(|| {
                // Walk up to the top-level lead (bounded: a broken chain never loops).
                let mut at = t.parent_id;
                for _ in 0..parent_of.len() {
                    match at {
                        Some(p) => match machine_by_thread.get(&p.to_string()) {
                            Some(name) => return name.clone(),
                            None => at = parent_of.get(&p).copied().flatten(),
                        },
                        None => break,
                    }
                }
                local_name.clone()
            });
            machine_by_thread.insert(t.id.to_string(), name);
        }

        Ok(Arc::new(V2WorkbenchSnapshot {
            threads,
            attention_count,
            pilot_count,
            machines_online,
            machines_total,
            has_pilots,
            machine_by_thread,
        }))
    }

    /// Project real subagents, inter-thread/Pilot relays, PR status, and customer-routed
    /// `work_target_label` for `thread_id` on the store's read owner.
    pub fn v2_thread_detail(&self, thread_id: String) -> R<V2ThreadDetail> {
        let tid = thread_id
            .trim()
            .parse::<i64>()
            .map_err(|_| format!("invalid thread id: {thread_id}"))?;

        let plan_limits = self.plan_limits().unwrap_or_default();
        let (usage_label, usage_pct) = plan_limits
            .iter()
            .filter_map(|row| row.limit.clone())
            .max_by(|a, b| a.used_pct.total_cmp(&b.used_pct))
            .map_or((None, None), |lim| {
                let pct = lim.used_pct.round().clamp(0.0, 100.0) as u8;
                (Some(format!("{} {}%", lim.provider, pct)), Some(pct))
            });

        let data = self.live.get().map(|l| l.data.clone());
        let mut detail = self.reads(move |s| {
            build_thread_detail(s, data, tid, usage_label, usage_pct, &plan_limits)
        })?;
        let provider = detail
            .seat
            .agent
            .split(['@', ':', '-', '/'])
            .next()
            .unwrap_or_default();
        if detail.context_max > 0 && seq_providers::compacts(provider) {
            detail.context_compact = match self.live.get() {
                Some(live) => live.compact_at(tid, provider, detail.context_max),
                None => seq_providers::compact_at(provider, detail.context_max, &|_| None),
            };
        }
        // "claude@ab12cd34" runs on another computer, on an account of that computer's.
        if !detail.seat.agent.is_empty() && !detail.seat.agent.contains('@') {
            let live = self.live.get();
            detail.account = live.and_then(|l| l.account_kind(tid, &detail.seat.agent));
        }
        Ok(detail)
    }

    /// Submit a live composer prompt, creating a new thread or routing to an existing `thread_id`.
    /// Respects the customer's chosen `model`, `effort`, `project`, and `machine` without
    /// hardcoding any model or Pilot handles. A run needs a project folder: with the run engine up
    /// and none given or kept on the thread, nothing is made or sent and the answer is
    /// [`crate::turn::NO_PROJECT`]. A run that then fails to start leaves the prompt and the reason
    /// in the thread and says so on `thread://event`.
    pub fn v2_send_prompt(&self, req: V2PromptRequest) -> R<String> {
        self.submit_prompt(req, None, None)?
            .map(|(tid, _)| tid.to_string())
            .ok_or_else(|| "A turn is already starting on this thread.".into())
    }

    /// The desktop steers only the row this submission inserted locally. A start or a remote
    /// continuation has no such row. The public send reply remains the thread ID string.
    pub fn v2_send_prompt_with_queue(&self, req: V2PromptRequest) -> R<(i64, Option<i64>)> {
        self.submit_prompt_inner(req.clone(), None, None, Some(req))?
            .ok_or_else(|| "A turn is already starting on this thread.".into())
    }

    /// Retry the same steer while another turn is running or starting. A removed row is already handled.
    pub fn v2_try_send_queued(&self, req: V2PromptRequest, row: i64) -> R<bool> {
        Ok(self.submit_prompt(req, Some(row), None)?.is_some())
    }

    /// Desktop has no open chat to drain queued turns. Keep only its own receipts, in insertion order.
    async fn drain_steers(weak: std::sync::Weak<Api>, tid: i64) {
        while let Some(api) = weak.upgrade() {
            let Some(live) = api.live.get() else { return };
            let done = live.tails_done.notified();
            tokio::pin!(done);
            done.as_mut().enable();
            let (row, req) = {
                let mut steers = live.steers.guard();
                let Some(next) = steers.get(&tid).and_then(|q| q.front()).cloned() else {
                    steers.remove(&tid);
                    return;
                };
                next
            };
            match api.v2_try_send_queued(req, row) {
                Ok(false) => {
                    // Startup reservations and edits from another connection have no turn-tail signal.
                    let _ = tokio::time::timeout(std::time::Duration::from_millis(250), done).await;
                    continue;
                }
                Err(why) => {
                    if let Ok(db) = api.store.lock() {
                        let _ = db.add_message(tid, "agent", "error", &why);
                    }
                    api.events.emit(
                        "thread://event",
                        serde_json::json!({"thread_id":tid,"event":{"type":"error","message":why}}),
                    );
                }
                Ok(true) => {}
            }
            if let Some(queue) = live.steers.guard().get_mut(&tid) {
                // Stop can clear this worker's receipts while a new send appends another.
                if queue.front().is_some_and(|(id, _)| *id == row) {
                    queue.pop_front();
                }
            }
        }
    }

    pub(crate) fn submit_prompt(
        &self,
        req: V2PromptRequest,
        queued: Option<i64>,
        reservation: Option<sequence_core::runs::StartReservation>,
    ) -> R<Option<(i64, Option<i64>)>> {
        self.submit_prompt_inner(req, queued, reservation, None)
    }

    fn submit_prompt_inner(
        &self,
        req: V2PromptRequest,
        queued: Option<i64>,
        mut reservation: Option<sequence_core::runs::StartReservation>,
        desktop: Option<V2PromptRequest>,
    ) -> R<Option<(i64, Option<i64>)>> {
        let text = req.text.trim();
        if text.is_empty() {
            return Err("Prompt text cannot be empty.".into());
        }
        let live_app = self.live.get().and_then(|l| l.api());

        let picked_mode = req.permission_mode.filter(|m| !m.trim().is_empty());
        let project = req.project.filter(|p| !p.trim().is_empty());
        let model = (!req.model.trim().is_empty()).then(|| req.model.trim().to_string());
        let effort = (!req.effort.trim().is_empty()).then(|| req.effort.trim().to_string());
        let new_thread = req.thread_id.as_deref().is_none_or(|t| t.trim().is_empty());
        if queued.is_some() && (new_thread || live_app.is_none()) {
            return Err("A queued message needs a live thread.".into());
        }
        // What the prompt leaves out comes from this computer's defaults: a new thread naming no model starts on the
        // default, a named model with no effort runs at the one last chosen for it.
        let reg = Api::models_for(self.live.get().map(Arc::as_ref));
        // A synced thread's model may exist only in its owner's CLI. Never borrow this computer's
        // per-model effort when sending a choice there.
        let remote_device = req.machine.as_deref().map(str::trim).filter(|m| {
            !m.is_empty()
                && !m.eq_ignore_ascii_case("local")
                && !m.eq_ignore_ascii_case("this computer")
        });
        let route = req
            .thread_id
            .as_deref()
            .filter(|_| model.is_some() && req.provider.is_some())
            .and_then(|id| id.trim().parse::<i64>().ok())
            .map(|id| self.run_route(id));
        use crate::peers::devices::RunRoute;
        let hosted_pick = matches!(route, Some(RunRoute::Elsewhere(_)));
        let machine_pick = matches!(route, Some(RunRoute::Machine(_) | RunRoute::Device(_)))
            || (remote_device.is_some() && model.is_some() && req.provider.is_some());
        if (hosted_pick || machine_pick)
            && !model
                .as_deref()
                .is_some_and(sequence_core::providers::safe_model_id)
        {
            return Err("Choose an available model on the selected computer.".into());
        }
        if let Some(provider) = req
            .provider
            .as_ref()
            .filter(|_| !hosted_pick && !machine_pick)
        {
            if reg
                .provider(provider)
                .and_then(|p| p.model(model.as_deref()?))
                .is_none()
            {
                return Err("The selected model is no longer available from this provider. Choose another model.".into());
            }
        }
        let (default, effort) =
            if hosted_pick || machine_pick || (model.is_some() && effort.is_some()) {
                (None, effort)
            } else if new_thread || model.is_some() {
                let s = self.store.lock().unwrap_or_else(|e| e.into_inner());
                defaults::prompt_pick(&s, &reg, req.provider.as_deref(), model.as_deref(), effort)
            } else {
                (None, effort)
            };
        let model = model.or_else(|| default.as_ref().map(|d| d.model.clone()));

        if remote_device.is_some() && (!new_thread || req.worktree) {
            return Err(
                "Choose a linked computer when starting a new thread without a local worktree."
                    .into(),
            );
        }

        let mut target = None;
        let (tid, agent, resolved_project, is_working) = if let Some(raw_id) =
            req.thread_id.as_deref().filter(|s| !s.trim().is_empty())
        {
            let tid = raw_id
                .trim()
                .parse::<i64>()
                .map_err(|_| format!("invalid thread id: {raw_id}"))?;
            let (thread, owner, pilot_dm, is_working) = {
                let s = self.store.lock().map_err(crate::e)?;
                let thread = s
                    .thread(tid)
                    .map_err(crate::e)?
                    .ok_or_else(|| format!("thread {tid} not found"))?;
                sequence_core::sessions::check_local_resume(&s, &thread).map_err(|e| e.message)?;
                // A steer only adds a queue row. Reserve fresh starts under the same lock as the status read.
                let working =
                    ThreadStatus::parse(&thread.status).is_some_and(ThreadStatus::is_working);
                if let Some(row) = queued {
                    let items = s.queue_list(tid).map_err(|e| e.message)?;
                    if !items
                        .iter()
                        .any(|q| q.id == row && q.who.is_none() && q.text.trim() == text)
                    {
                        return Ok(Some((tid, None)));
                    }
                }
                let working = if let Some(live) = self.live.get().filter(|_| desktop.is_some()) {
                    if working {
                        target = live.steer_target(tid);
                    }
                    working || live.steers.guard().contains_key(&tid)
                } else {
                    working
                };
                if working && (queued.is_some() || reservation.is_some()) {
                    return Ok(None);
                }
                if live_app.is_some() && !working && reservation.is_none() {
                    let Ok(start) = self.runs.reserve_start(tid) else {
                        return Ok(None);
                    };
                    reservation = Some(start);
                }
                let pilot_dm = project.is_none()
                    && thread.project.is_none()
                    && (s.dm_teammate(tid).map_err(crate::e)?.is_some()
                        || s.thread_teammate(tid).is_some());
                (thread, s.thread_owner(tid)?, pilot_dm, working)
            };
            if hosted_pick && owner.is_none() {
                return Err("The thread's computer changed. Open the thread again.".into());
            }
            let agent = req.provider.unwrap_or_else(|| {
                resolve_agent_for_model(&reg, model.as_deref().unwrap_or(""), Some(&thread.agent))
            });
            // With no pick in the send, the thread's own must hold for this agent: refused here, before anything is
            // kept or queued, rather than when the run opens.
            let saved = match &picked_mode {
                Some(_) => None,
                None => {
                    crate::live::thread_mode(&*self.store.lock().map_err(crate::e)?, tid, &agent)?
                }
            };
            if owner.is_some()
                || matches!(
                    self.run_route(tid),
                    crate::peers::devices::RunRoute::Machine(_)
                        | crate::peers::devices::RunRoute::Device(_)
                )
            {
                crate::peers::commands::machine_mode(
                    &agent,
                    picked_mode.as_deref().or(saved.as_deref()),
                )?;
            } else if machine_pick {
                return Err("The thread's computer changed. Open the thread again.".into());
            } else if !pilot_dm {
                if let Some(live) = self.live.get() {
                    live.require_provider(&agent)?;
                }
            }
            if let Some(owner) = owner {
                if queued.is_some() {
                    return Err(QUEUED_ELSEWHERE.into());
                }
                use crate::peers::devices::{DevicePick, DeviceTarget};
                let computer = self.online_thread_owner(&owner)?;
                if req.worktree || project.is_some() || (!hosted_pick && agent != thread.agent) {
                    return Err(
                        "Continue with the original agent and folder on that computer.".into(),
                    );
                }
                if let Some(model) = &model {
                    if !sequence_core::providers::safe_model_id(model)
                        || sequence_core::providers::agent_for(&agent, Some(model)) != agent
                    {
                        return Err("Choose a model from the thread's provider.".into());
                    }
                }
                let uid = {
                    let s = self.store.lock().map_err(crate::e)?;
                    if sequence_core::settings::device_off(&s, &computer.key) {
                        return Err(sequence_core::settings::device_off_line(&computer.name));
                    }
                    s.thread_uid(tid)?
                        .ok_or("The original thread is unavailable.")?
                };
                // A provider-less model from a legacy client is a hint, not a request to change
                // the owner's selection. The explicit picker always names both.
                let pick = DevicePick {
                    provider: agent,
                    model: model.filter(|_| hosted_pick),
                    effort: effort.filter(|_| hosted_pick),
                };
                let place = seq_peer::social::DevicePlace {
                    thread: Some(uid),
                    ..Default::default()
                };
                self.peers()?.with(|m| {
                    m.device_ask_routed(
                        &computer.key,
                        &pick.provider,
                        text,
                        sequence_core::approval::Mode::Ask,
                        None,
                        None,
                        Some(&pick),
                        place,
                        DeviceTarget::Continue(tid),
                        now_ms(),
                    )
                })?;
                return Ok(Some((tid, None)));
            }
            let resolved_project = project.or(thread.project);
            if live_app.is_some() && resolved_project.is_none() && !pilot_dm {
                return Err(crate::turn::NO_PROJECT.into());
            }
            if let Some(m) = &picked_mode {
                offered_mode(&agent, m)?;
            }
            (tid, agent, resolved_project, is_working)
        } else {
            if live_app.is_some() && project.is_none() {
                return Err(crate::turn::NO_PROJECT.into());
            }
            let title = prompt_title(text);
            let expected = req
                .project_remote
                .as_deref()
                .map(|r| {
                    sequence_core::memlayers::repo_identity(r)
                        .ok_or("The repository is unknown. Choose the project again.")
                })
                .transpose()?;
            let agent = match &default {
                Some(d) => d.provider.clone(),
                None => req.provider.unwrap_or_else(|| {
                    resolve_agent_for_model(&reg, model.as_deref().unwrap_or(""), None)
                }),
            };
            if let Some(m) = &picked_mode {
                offered_mode(&agent, m)?;
            }
            let tid = if let Some(device_key) = remote_device {
                if let Some(repo) = &expected {
                    seq_peer::social::DevicePlace::check_checkout(project.as_deref(), repo)?;
                }
                crate::peers::commands::machine_mode(&agent, picked_mode.as_deref())?;
                let row = self
                    .devices_list()?
                    .devices
                    .into_iter()
                    .find(|d| !d.this && d.key == device_key && d.pair_number.is_none())
                    .ok_or("That computer is unlinked.")?;
                if !row.online {
                    return Err("That computer is offline.".into());
                }
                if sequence_core::settings::device_off(
                    &self.store.lock().unwrap_or_else(|e| e.into_inner()),
                    device_key,
                ) {
                    return Err(sequence_core::settings::device_off_line(&row.name));
                }
                if !row.agents.iter().any(|a| a.provider == agent) {
                    return Err(format!("{} does not offer {agent}.", row.name));
                }
                if live_app.is_none() {
                    return Err("The run engine is not ready.".into());
                }
                self.create_thread_placed(
                    title,
                    agent.clone(),
                    Some("chat".to_string()),
                    project.clone(),
                    req.worktree.then_some(true),
                    Some(device_key.to_owned()),
                    expected.map(|repo| format!("git:{repo}")).as_deref(),
                )?
            } else {
                if let Some(live) = self.live.get() {
                    live.require_provider(&agent)?;
                }
                if let Some(repo) = expected {
                    let folder = project.clone().ok_or(crate::turn::NO_PROJECT)?;
                    let key = off_ui(move || sequence_core::memlayers::project_key(&folder))?;
                    if project_repo(&key) != format!("git:{repo}") {
                        return Err(format!("This folder is no longer a checkout of {repo}. Choose the project again."));
                    }
                }
                self.create_thread(
                    title,
                    agent.clone(),
                    Some("chat".to_string()),
                    project.clone(),
                    req.worktree.then_some(true),
                )?
            };
            if live_app.is_some() {
                reservation = Some(self.runs.reserve_start(tid)?);
            }
            (tid, agent, project, false)
        };
        if let (true, Some(request), Some(app)) = (is_working, desktop, &live_app) {
            let live = app
                .live
                .get()
                .ok_or("A queued message needs a live thread.")?;
            let s = self.store.lock().map_err(crate::e)?;
            let mut steers = live.steers.guard();
            let row = s.queue_add(tid, text).map_err(|e| e.message)?.id;
            let first = !steers.contains_key(&tid);
            let pending = steers.entry(tid).or_default();
            pending.push_back((row, request));
            // Reordering is cosmetic. A concurrent writer can change the list, so always
            // start the drain and recheck the exact receipt before claiming it.
            if let Ok(items) = s.queue_list(tid) {
                let mut ids: Vec<_> = items.iter().map(|q| q.id).collect();
                ids.sort_by_key(|id| {
                    pending
                        .iter()
                        .position(|(r, _)| r == id)
                        .unwrap_or(usize::MAX)
                });
                if !ids.iter().copied().eq(items.iter().map(|q| q.id)) {
                    let _ = s.queue_reorder(tid, &ids);
                }
            }
            if let Some(run) = target {
                self.runs.stop_run(&run);
            }
            if first {
                crate::rt::spawn(Self::drain_steers(Arc::downgrade(app), tid));
            }
            return Ok(Some((tid, Some(row))));
        }
        let mut claimed = None;
        if let Some(row) = queued {
            let s = self.store.lock().map_err(crate::e)?;
            // Stop may have cleared the FIFO after the worker copied its head.
            if !self.live.get().is_some_and(|live| {
                live.steers
                    .guard()
                    .get(&tid)
                    .and_then(|q| q.front())
                    .is_some_and(|(id, _)| *id == row)
            }) {
                return Ok(Some((tid, None)));
            }
            let start = reservation
                .as_mut()
                .ok_or("A queued turn needs a start reservation.")?;
            // A second connection can edit or remove the row. Check and claim in one transaction.
            let taken = s.queue_transaction(|| {
                let own = s
                    .queue_list(tid)
                    .map_err(|e| e.message)?
                    .into_iter()
                    .any(|q| q.id == row && q.who.is_none() && q.text.trim() == text);
                if !own {
                    return Ok(false);
                }
                if let Some(m) = &picked_mode {
                    s.set_thread_permission_mode(tid, &agent, m)
                        .map_err(crate::e)?;
                }
                s.queue_remove(row).map_err(|e| e.message)
            })?;
            if !taken {
                return Ok(Some((tid, None)));
            }
            // Stop uses this same lock. From dequeue through startup it can signal this exact run.
            let run_id = self.runs.run_id(tid, &agent);
            claimed = Some((start.watch(&run_id), run_id));
        } else if let Some(m) = &picked_mode {
            self.store
                .lock()
                .map_err(crate::e)?
                .set_thread_permission_mode(tid, &agent, m)
                .map_err(crate::e)?;
        }

        if let Some(app) = live_app {
            if is_working {
                let item = self.queue_add(tid, text).map_err(|e| e.message)?;
                return Ok(Some((tid, Some(item.id))));
            } else {
                if let Some(live) = self.live.get().filter(|_| new_thread) {
                    live.name_new_thread(tid, text.to_owned(), prompt_title(text));
                }
                let text_owned = text.to_string();
                let events = Arc::clone(&app.events);
                let emit: crate::Emit = Arc::new(move |event| {
                    let _ = events.send(
                        "thread://event",
                        serde_json::json!({ "thread_id": tid, "event": event }),
                    );
                    true
                });
                let started = now_ms();
                let said = text_owned.clone();
                crate::rt::spawn(async move {
                    let claim =
                        claimed
                            .zip(reservation.as_mut())
                            .map(|((stop, run_id), reservation)| crate::turn::ClaimedTurn {
                                run_id,
                                stop,
                                reservation,
                            });
                    let run = app
                        .run_agent_as(
                            tid,
                            text_owned,
                            agent,
                            sequence_core::approval::Mode::Ask,
                            model,
                            effort,
                            resolved_project,
                            None,
                            None,
                            None,
                            emit,
                            None,
                            None,
                            None,
                            &req.mentions,
                            claim,
                        )
                        .await;
                    if let Err(why) = run {
                        note_failed_start(&app, tid, &said, &why, started);
                    }
                });
            }
        } else {
            let s = self.store.lock().unwrap_or_else(|e| e.into_inner());
            s.add_message(tid, "user", "text", text).map_err(crate::e)?;
            let _ = s.set_thread_settled(tid, false, now_ms());
        }

        Ok(Some((tid, None)))
    }

    /// The permission modes the composer offers for `thread_id` (none: a new thread) on `provider` and `model`: the
    /// modes of `provider`, else of the agent that model runs on, or the thread's own agent when `model` names none, and
    /// the thread's pick when it is that agent's. Read off the UI thread. `None` when no modes are available.
    /// Only unknown ACP modes need the caller's permission to start discovery.
    pub fn v2_permission_modes(
        &self,
        thread_id: Option<String>,
        model: String,
        provider: Option<String>,
        can_probe: impl FnOnce(&str) -> R<bool> + Send + 'static,
    ) -> R<Option<V2PermissionModes>> {
        let tid = thread_id
            .as_deref()
            .filter(|t| !t.trim().is_empty())
            .map(parse_thread_id)
            .transpose()?;
        let store = Arc::clone(&self.store);
        let live = self.live.get().cloned();
        off_ui(move || {
            let reg = Api::models_for(live.as_deref());
            let (agent, picked) = match tid {
                Some(tid) => {
                    let s = store.lock().unwrap_or_else(|e| e.into_inner());
                    let thread = s
                        .thread(tid)
                        .map_err(crate::e)?
                        .ok_or_else(|| format!("thread {tid} not found"))?;
                    (
                        picked_agent(
                            &reg,
                            provider.as_deref(),
                            &model,
                            Some(thread.agent.as_str()),
                        ),
                        s.thread_permission_mode(tid),
                    )
                }
                None => (picked_agent(&reg, provider.as_deref(), &model, None), None),
            };
            let modes = match seq_providers::modes::provider_modes(&agent) {
                None if seq_providers::acp_args(&agent).is_some() && can_probe(&agent)? => {
                    crate::provider_status::acp_modes_before_first_run(live, &agent)
                }
                known => known,
            };
            Ok(modes.map(|m| {
                let selected = picked
                    .filter(|(p, mode)| *p == agent && m.has(mode))
                    .map_or_else(|| m.default.clone(), |(_, mode)| mode);
                V2PermissionModes {
                    provider: m.provider,
                    modes: m.modes,
                    default: m.default,
                    selected,
                }
            }))
        })?
    }

    /// Keeps `mode` as `thread_id`'s permission mode for `provider`, else the agent `model` runs on (the thread's own
    /// when `model` names none), off the UI thread; the thread's next run starts in it. A mode that agent does not
    /// offer, or an unknown thread, is an error.
    pub fn v2_set_permission_mode(
        &self,
        thread_id: String,
        model: String,
        mode: String,
        provider: Option<String>,
    ) -> R<()> {
        let tid = parse_thread_id(&thread_id)?;
        let store = Arc::clone(&self.store);
        let live = self.live.get().cloned();
        off_ui(move || {
            let reg = Api::models_for(live.as_deref());
            let s = store.lock().unwrap_or_else(|e| e.into_inner());
            let thread = s
                .thread(tid)
                .map_err(crate::e)?
                .ok_or_else(|| format!("thread {tid} not found"))?;
            let agent = picked_agent(
                &reg,
                provider.as_deref(),
                &model,
                Some(thread.agent.as_str()),
            );
            offered_mode(&agent, &mode)?;
            s.set_thread_permission_mode(tid, &agent, &mode)
                .map_err(crate::e)
        })?
    }

    /// Project live running processes and detected `localhost:*` servers for `thread_id`
    /// on the store's read owner. Returns an empty `Vec` when idle.
    pub fn v2_live_processes(&self, thread_id: String) -> R<Vec<V2ProcessRow>> {
        let tid = thread_id
            .trim()
            .parse::<i64>()
            .map_err(|_| format!("invalid thread id: {thread_id}"))?;

        let data = self.live.get().map(|l| l.data.clone());
        self.reads(move |s| build_live_processes(s, data, tid))
    }

    /// Stop `thread_id`'s running turn through [`Api::stop_agent`] (the run registry and, when the
    /// shell is live, the delegated children and the warm session). An unknown thread is an error.
    pub fn v2_stop_thread(&self, thread_id: String) -> R<()> {
        let tid = parse_thread_id(&thread_id)?;
        let store = Arc::clone(&self.store);
        off_ui(move || require_stored_thread(&store, tid))??;
        let cancelled = self.cancel_desktop_steers(tid);
        self.stop_thread(tid)?;
        cancelled
    }

    // Only explicit Stop cancels delivery. Keep the worker until it observes an empty queue.
    fn cancel_desktop_steers(&self, tid: i64) -> R<()> {
        let Some(live) = self.live.get() else {
            return Ok(());
        };
        let s = self.store.lock().map_err(crate::e)?;
        let mut steers = live.steers.guard();
        let Some(queue) = steers.get_mut(&tid) else {
            return Ok(());
        };
        let pending = std::mem::take(queue);
        drop(steers);
        s.queue_transaction(|| {
            for item in s.queue_list(tid).map_err(|e| e.message)? {
                if item.who.is_none()
                    && pending
                        .iter()
                        .any(|(id, req)| *id == item.id && req.text.trim() == item.text)
                {
                    s.queue_remove(item.id).map_err(|e| e.message)?;
                }
            }
            Ok(())
        })
    }

    /// Stop one subagent of `thread_id`. A subagent is a child thread, and [`Api::stop_agent`]
    /// already stops one thread, so this is that path after checking the child belongs to the parent.
    /// A missing thread, a missing child, or a thread that is not that parent's subagent is an error.
    pub fn v2_stop_subagent(&self, thread_id: String, agent_id: String) -> R<()> {
        let tid = parse_thread_id(&thread_id)?;
        let aid = agent_id
            .trim()
            .parse::<i64>()
            .map_err(|_| format!("invalid agent id: {agent_id}"))?;
        let store = Arc::clone(&self.store);
        off_ui(move || require_subagent(&store, tid, aid))??;
        self.stop_thread(aid)
    }

    /// Called from the Workspace background task. Returns the new chat key.
    pub fn v2_create_channel(&self, title: &str, owner: &str) -> R<String> {
        self.store
            .lock()
            .map_err(|_| "Workspace is unavailable.")?
            .create_channel(title, owner)
            .map_err(crate::e)
    }

    /// Persist a sidebar action for `thread_id` off the UI thread, through the same store calls as
    /// `thread_set_pinned`, `thread_rename`, `thread_settle` and `thread_set_archived`.
    /// An unknown thread is an error. An empty rename is the store's own error.
    pub fn v2_thread_action(&self, thread_id: String, action: V2ThreadAction) -> R<()> {
        let tid = parse_thread_id(&thread_id)?;
        let store = Arc::clone(&self.store);
        let events = Arc::clone(&self.events);
        off_ui(move || apply_thread_action(&store, events.as_ref(), tid, action))?
    }
}

/// A run that never started: the prompt (unless the run kept it already) and the reason stay in the
/// thread, and the views hear it, so a refused turn never reads as sent or as silence.
fn note_failed_start(app: &Api, tid: i64, said: &str, why: &str, started: i64) {
    {
        let s = app.store.lock().unwrap_or_else(|e| e.into_inner());
        // A driver can already have recorded the structured failure followed by an exit.
        // Read only this attempt, starting at the tail even on threads longer than 20,000 rows.
        let mut before = i64::MAX;
        let mut recorded = false;
        let kept = 'attempt: loop {
            let Ok(page) = s.messages_before(tid, before, 16) else {
                break false;
            };
            let Some(first) = page.first() else {
                break false;
            };
            before = first.id;
            for m in page.iter().rev() {
                if m.created_at < started {
                    break 'attempt false;
                }
                if m.role == "user" {
                    break 'attempt m.body.trim() == said.trim();
                }
                if m.role == "agent" && m.kind == "error" {
                    recorded |= m.body == why
                        || crate::json_from_str::<serde_json::Value>(&m.body)
                            .is_ok_and(|event| event["message"].as_str() == Some(why));
                }
            }
        };
        if kept && recorded {
            return;
        }
        if !kept {
            let _ = s.add_message(tid, "user", "text", said);
        }
        let _ = s.add_message(tid, "agent", "error", why);
    }
    let _ = app.events.send(
        "thread://event",
        serde_json::json!({ "thread_id": tid, "event": { "type": "error", "message": why } }),
    );
}

/// For a shell's tests: registers a run for `thread_id` as the run engine does. The answer says
/// whether that run was told to stop.
#[cfg(any(test, feature = "testing"))]
pub fn test_run(api: &Api, thread_id: i64) -> impl FnMut() -> bool {
    let (tx, mut rx) = tokio::sync::oneshot::channel();
    api.runs
        .register(&api.runs.run_id(thread_id, "claude"), thread_id, tx);
    move || rx.try_recv().is_ok()
}

fn parse_thread_id(raw: &str) -> R<i64> {
    raw.trim()
        .parse::<i64>()
        .map_err(|_| format!("invalid thread id: {raw}"))
}

fn off_ui<T: Send + 'static>(work: impl FnOnce() -> T + Send + 'static) -> R<T> {
    let (tx, rx) = std::sync::mpsc::sync_channel(1);
    crate::rt::spawn_blocking(move || {
        let _ = tx.send(work());
    });
    rx.recv()
        .map_err(|_| "the v2 bridge runtime stopped".into())
}

fn require_stored_thread(store: &Arc<Mutex<Store>>, tid: i64) -> R<()> {
    let s = store.lock().unwrap_or_else(|e| e.into_inner());
    match s.thread(tid).map_err(crate::e)? {
        Some(_) => Ok(()),
        None => Err(format!("thread {tid} not found")),
    }
}

fn require_subagent(store: &Arc<Mutex<Store>>, parent: i64, agent: i64) -> R<()> {
    let s = store.lock().unwrap_or_else(|e| e.into_inner());
    if s.thread(parent).map_err(crate::e)?.is_none() {
        return Err(format!("thread {parent} not found"));
    }
    let child = s
        .thread(agent)
        .map_err(crate::e)?
        .ok_or_else(|| format!("thread {agent} not found"))?;
    if child.parent_id != Some(parent) {
        return Err(format!(
            "thread {agent} is not a subagent of thread {parent}"
        ));
    }
    Ok(())
}

fn apply_thread_action(
    store: &Arc<Mutex<Store>>,
    events: &dyn Events,
    tid: i64,
    action: V2ThreadAction,
) -> R<()> {
    let notice = {
        let s = store.lock().unwrap_or_else(|e| e.into_inner());
        if s.thread(tid).map_err(crate::e)?.is_none() {
            return Err(format!("thread {tid} not found"));
        }
        match action {
            V2ThreadAction::Pin => {
                if !s.set_thread_pinned(tid, true).map_err(crate::e)? {
                    return Err(format!("thread {tid} not found"));
                }
                None
            }
            V2ThreadAction::Unpin => {
                if !s.set_thread_pinned(tid, false).map_err(crate::e)? {
                    return Err(format!("thread {tid} not found"));
                }
                None
            }
            V2ThreadAction::Rename(title) => {
                if !s.rename_thread(tid, &title).map_err(crate::e)? {
                    return Err(format!("thread {tid} not found"));
                }
                Some(ThreadNotice::Renamed(title))
            }
            V2ThreadAction::Settle | V2ThreadAction::Unsettle => {
                let settled = matches!(action, V2ThreadAction::Settle);
                if !s
                    .set_thread_settled(tid, settled, crate::routines::now_ms())
                    .map_err(crate::e)?
                {
                    return Err(format!("thread {tid} not found"));
                }
                None
            }
            V2ThreadAction::Archive => {
                let source = sequence_core::store::ArchiveSource::Menu;
                if !s.set_archived(tid, true, source).map_err(crate::e)? {
                    return Err(format!("thread {tid} not found"));
                }
                Some(ThreadNotice::Archived(source))
            }
        }
    };
    match notice {
        Some(ThreadNotice::Renamed(title)) => {
            Events::emit(
                events,
                "thread://renamed",
                serde_json::json!({ "thread_id": tid, "title": title }),
            );
        }
        Some(ThreadNotice::Archived(source)) => {
            events.emit(
                "thread://archived",
                crate::archived_event(tid, true, source),
            );
        }
        None => {}
    }
    Ok(())
}

enum ThreadNotice {
    Renamed(String),
    Archived(sequence_core::store::ArchiveSource),
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A follow-up queued for a thread another computer runs is refused with what to do, not only whose it is.
    #[test]
    fn a_queued_follow_up_for_another_computers_thread_says_what_to_do() {
        assert!(
            QUEUED_ELSEWHERE.contains("another computer"),
            "{QUEUED_ELSEWHERE}"
        );
        assert!(
            QUEUED_ELSEWHERE.contains("Send it again"),
            "{QUEUED_ELSEWHERE}"
        );
    }
    use sequence_core::approval::{ApprovalHub, Mode};
    use sequence_core::teammates::Teammate;
    use std::path::PathBuf;

    pub(super) fn test_api() -> Api {
        let (hub, _asks) = ApprovalHub::new(Mode::Auto);
        Api {
            store: Arc::new(Mutex::new(Store::memory_db().unwrap())),
            trace_db_path: None,
            hub,
            socket: PathBuf::new(),
            runs: Arc::default(),
            events: Arc::new(crate::NoEvents),
            live: Default::default(),
        }
    }

    fn sample_pilot(id: &str, name: &str, role: &str) -> Teammate {
        serde_json::from_value(serde_json::json!({
            "id": id,
            "name": name,
            "role": role,
            "agent": "claude",
            "model": "claude-sonnet-4",
            "effort": "high"
        }))
        .unwrap()
    }

    #[test]
    fn workspace_channel_stays_out_of_both_coding_lists() {
        let api = test_api();
        api.v2_create_channel("Launch", "Owner").unwrap();
        let lead = {
            let s = api.store.lock().unwrap();
            s.create_thread_as("Plan", "claude", None, "project", Some("/work/nova"))
                .unwrap()
                .to_string()
        };
        let snap = api.v2_workbench_snapshot().unwrap();
        assert_eq!(snap.threads.len(), 1);
        assert_eq!(snap.threads[0].id, lead);
        let mesh = api.v2_mesh_threads(None).unwrap();
        let ids: Vec<_> = mesh
            .projects
            .iter()
            .flat_map(|p| p.threads.iter().map(|r| &r.thread_id))
            .collect();
        assert_eq!(ids, [&lead]);
    }

    #[test]
    fn v2_bridge_empty_store_projects_cleanly_without_blocking() {
        let api = test_api();
        let snap = api.v2_workbench_snapshot().unwrap();
        assert!(snap.threads.is_empty());
        assert_eq!(snap.attention_count, 0);
        assert_eq!(snap.pilot_count, 0);
        assert!(!snap.has_pilots);
        assert!(snap.machines_total >= 1);
        assert!(snap.machines_online >= 1);

        let err = api.v2_thread_detail("999".into()).unwrap_err();
        assert!(err.contains("not found"), "unexpected err: {err}");
        let bad = api.v2_thread_detail("not-a-number".into()).unwrap_err();
        assert!(bad.contains("invalid thread id"), "unexpected err: {bad}");
    }

    /// A thread's detail reads its own side threads, handoffs and inbox, never every thread in the store: the page asks
    /// for it after each write while a turn streams. Its SQLite steps are the same beside 20 other threads as beside 200
    /// (each with words and a room), and it still names its side thread, its handoff and the handoff in its inbox.
    #[test]
    fn a_threads_detail_costs_the_same_however_many_threads_the_store_has() {
        let detail_beside = |others: usize| {
            let mut s = Store::memory_db().unwrap();
            for i in 0..others {
                let t = s
                    .create_thread(&format!("other {i}"), "claude", None)
                    .unwrap();
                s.add_message(t, "user", "text", "hi").unwrap();
                s.add_text_events(t, &["an ".into(), "answer".into()])
                    .unwrap();
            }
            let lead = s.create_thread("lead", "claude", None).unwrap();
            let side = s.create_thread("side", "codex", Some(lead)).unwrap();
            let helper = s.create_thread("helper", "claude", Some(lead)).unwrap();
            let handoff = serde_json::json!({"thread": helper, "from": "lead", "to": "helper",
                "task": "check the tests"});
            s.add_message(lead, "agent", "handoff", &handoff.to_string())
                .unwrap();
            sequence_core::inbox::send(&s, side, lead, "", "review my change", 1).unwrap();
            let steps = s.count_steps().unwrap();
            let detail = build_thread_detail(&s, None, lead, None, None, &[]).unwrap();
            let named = (
                detail
                    .subagents
                    .iter()
                    .map(|a| a.id.clone())
                    .collect::<Vec<_>>(),
                detail
                    .relays
                    .iter()
                    .map(|r| r.message.clone())
                    .collect::<Vec<_>>(),
            );
            (steps.get(), named, (side, helper))
        };
        let (few, named, (side, helper)) = detail_beside(20);
        assert_eq!(
            named,
            (
                vec![side.to_string(), helper.to_string()],
                vec![
                    "check the tests".to_string(),
                    "review my change".to_string()
                ]
            )
        );
        let (many, named_beside_more, _) = detail_beside(200);
        assert_eq!(named_beside_more.1, named.1);
        assert_eq!(
            few, many,
            "the detail took {few} steps beside 20 threads and {many} beside 200"
        );
    }

    /// The line under the chat box reads the thread's context meter, the window its last usage named, not the
    /// thread's accumulated spend. Without telemetry there is no denominator to display.
    #[test]
    fn the_context_is_the_threads_meter_used_and_total() {
        let api = test_api();
        let tid = {
            let s = api.store.lock().unwrap();
            let tid = s.create_thread("Ctx", "claude", None).unwrap();
            let usage = |input: u64, ctx: u64| {
                serde_json::from_value::<sequence_core::AgentEvent>(serde_json::json!({
                    "type": "usage", "input_tokens": input, "output_tokens": 10,
                    "context_tokens": ctx, "context_window": 1_000_000
                }))
                .unwrap()
            };
            for ev in [usage(90_000, 40_000), usage(120_000, 52_000)] {
                s.record_run_event_id("r1", tid, "claude", "2026-12-11", &ev)
                    .unwrap();
            }
            tid
        };
        let d = api.v2_thread_detail(tid.to_string()).unwrap();
        assert_eq!((d.context_used, d.context_max), (52_000, 1_000_000));
        assert_eq!(
            serde_json::to_value(&d).unwrap()["context_compact"],
            967_000
        );
        let bare = api
            .store
            .lock()
            .unwrap()
            .create_thread("Bare", "claude", None)
            .unwrap();
        for _ in 0..2 {
            api.store
                .lock()
                .unwrap()
                .add_thread_spend(bare, 150_000, 10, None)
                .unwrap();
        }
        let d = api.v2_thread_detail(bare.to_string()).unwrap();
        assert_eq!((d.context_used, d.context_max), (0, 0));
    }

    /// The composer of a thread shows the seat it runs on, and its sidebar row that seat's agent: its own agent before a
    /// turn, then the seat that ran its last chat turn, model and effort included, never the app's default pick.
    #[test]
    fn the_detail_and_row_name_the_seat_the_thread_runs_on() {
        use sequence_core::context_handoff::{Seat, Side};
        let api = test_api();
        let tid = api
            .store
            .lock()
            .unwrap()
            .create_thread_as("Seat", "codex", None, "chat", Some("/work/nova"))
            .unwrap();
        let d = api.v2_thread_detail(tid.to_string()).unwrap();
        assert_eq!(d.seat.agent, "codex");
        assert_eq!(d.seat.model, "");
        let side = Side {
            agent: "claude".into(),
            model: "opus".into(),
            effort: Some("high".into()),
        };
        {
            let s = api.store.lock().unwrap();
            let msg = s.add_message(tid, "user", "text", "hi").unwrap();
            let seat = Seat {
                agent: "claude".into(),
                account: "home".into(),
            };
            s.handoff_begin(tid, &seat, &side, msg).unwrap();
        }
        assert_eq!(api.v2_thread_detail(tid.to_string()).unwrap().seat, side);
        let snap = api.v2_workbench_snapshot().unwrap();
        assert_eq!(snap.threads[0].agent, "claude");
    }

    /// A thread pinned to run on a linked computer (`run_on`) is that computer's in its row, even with no room host,
    /// so the composer keeps its agent instead of switching a thread this computer does not run.
    #[test]
    fn a_thread_pinned_to_another_computer_is_remote_in_its_row() {
        let api = test_api();
        let (pinned, here) = {
            let s = api.store.lock().unwrap();
            let pinned = s
                .create_thread_as("Pinned", "codex", None, "chat", Some("/work/nova"))
                .unwrap();
            let here = s
                .create_thread_as("Here", "codex", None, "chat", Some("/work/nova"))
                .unwrap();
            s.set_kv(&crate::peers::devices::run_on_key(pinned), "ab12cd34")
                .unwrap();
            (pinned, here)
        };
        let snap = api.v2_workbench_snapshot().unwrap();
        let row = |id: i64| {
            snap.threads
                .iter()
                .find(|t| t.id == id.to_string())
                .unwrap()
        };
        assert_eq!(
            serde_json::to_value(row(pinned)).unwrap()["machine_key"],
            "ab12cd34"
        );
        assert!(serde_json::to_value(row(here)).unwrap()["machine_key"].is_null());
        assert_ne!(row(pinned).machine_transport, "local");
        assert_eq!(row(pinned).machine_name, "Another computer");
        assert_eq!(row(here).machine_transport, "local");
    }

    #[test]
    fn a_thread_hosted_by_an_unlisted_remote_device_is_remote_in_its_row() {
        let api = test_api();
        let (hosted, here) = {
            let s = api.store.lock().unwrap();
            let hosted = s
                .create_thread_as("Remote host", "codex", None, "chat", Some("/work/nova"))
                .unwrap();
            let here = s
                .create_thread_as("Here", "codex", None, "chat", Some("/work/nova"))
                .unwrap();
            s.resolve_or_create_room(
                hosted,
                None,
                sequence_core::ids::RoomKind::CodeThread,
                Some("unlisted-remote-host"),
                None,
            )
            .unwrap();
            (hosted, here)
        };
        let snap = api.v2_workbench_snapshot().unwrap();
        let row = |id: i64| {
            snap.threads
                .iter()
                .find(|t| t.id == id.to_string())
                .unwrap()
        };
        assert_eq!(
            serde_json::to_value(row(hosted)).unwrap()["machine_key"],
            "unlisted-remote-host"
        );
        assert_ne!(row(hosted).machine_transport, "local");
        assert_eq!(row(hosted).machine_name, "Another computer");
        assert_eq!(row(here).machine_transport, "local");
    }

    /// A row says what its turn does only while the turn runs, and what the thread changed always.
    #[test]
    fn a_row_carries_what_its_turn_does_and_what_its_thread_changed() {
        let api = test_api();
        let id = {
            let s = api.store.lock().unwrap();
            let id = s.create_thread("Work", "claude", None).unwrap();
            let step = r#"{"type":"step","kind":"edit","label":"Edited","target":"a.rs","status":"done","added":2,"removed":1}"#;
            s.add_message(id, "agent", "step", step).unwrap();
            id
        };
        let row = |status: &str| {
            api.store.lock().unwrap().set_status(id, status).unwrap();
            let snap = api.v2_workbench_snapshot().unwrap();
            serde_json::to_value(&snap.threads[0]).unwrap()
        };
        let edits = serde_json::json!({"files":1,"added":2,"removed":1});
        let working = row("running");
        let doing = serde_json::json!({"kind":"edit","label":"Edited","target":"a.rs"});
        assert_eq!((&working["doing"], &working["edits"]), (&doing, &edits));
        let done = row("done");
        assert_eq!((done.get("doing"), &done["edits"]), (None, &edits));
    }

    /// `SEQ_BENCH=1 cargo test --release -p seq-shell home_of_many -- --nocapture` measures it with 200 threads, each with
    /// 600 rows and one in ten at work: the whole workbench, and what each row's doing and changes cost of it.
    #[test]
    fn home_of_many_sessions_stays_cheap() {
        let threads = if std::env::var_os("SEQ_BENCH").is_some() {
            200
        } else {
            20
        };
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("sequence.db");
        let api = Api {
            store: Arc::new(Mutex::new(Store::open(&file).unwrap())),
            ..test_api()
        };
        let ids: Vec<i64> = {
            let s = api.store.lock().unwrap();
            let ids = (0..threads).map(|t| {
                let id = s
                    .create_thread(&format!("Work {t}"), "claude", None)
                    .unwrap();
                let status = if t % 10 == 0 { "running" } else { "done" };
                s.set_status(id, status).unwrap();
                id
            });
            ids.collect()
        };
        // Written in one go: a row at a time takes minutes.
        rusqlite::Connection::open(&file)
            .unwrap()
            .execute_batch(
                "WITH RECURSIVE n(i) AS (SELECT 0 UNION ALL SELECT i+1 FROM n WHERE i<599)
                 INSERT INTO messages(thread_id,role,kind,body,created_at)
                 SELECT t.id,'agent','step',json_object('type','step','kind',iif(i%6=0,'edit','read'),'label','Did',
                   'target','/w/src/'||(i%40)||'.rs','status','done','added',60,'removed',4,
                   'patch',replace(hex(zeroblob(500)),'00','a')),i FROM threads t, n",
            )
            .unwrap();
        let best = |f: &dyn Fn()| {
            let time = || {
                let began = std::time::Instant::now();
                f();
                began.elapsed()
            };
            (0..20).map(|_| time()).min().unwrap()
        };
        api.v2_workbench_snapshot().unwrap();
        let whole = best(&|| drop(api.v2_workbench_snapshot().unwrap()));
        let reads = best(&|| {
            let ids = ids.clone();
            let read = move |s: &Store| -> R<()> {
                for id in ids {
                    sequence_core::sessions::edits(s, id).map_err(crate::e)?;
                    if id % 10 == 1 {
                        sequence_core::sessions::doing(s, id).map_err(crate::e)?;
                    }
                }
                Ok(())
            };
            api.reads(read).unwrap()
        });
        println!(
            "{threads} threads of 600 rows: home's workbench {whole:?}, of it the new reads {reads:?}"
        );
        assert!(reads < std::time::Duration::from_millis(10), "{reads:?}");
    }

    /// The thread's agent's limits only, each account's tightest window as thousandths (the view draws a bar and no
    /// number): another provider's limit and an account with none are not drawn.
    #[test]
    fn limit_bars_are_the_threads_agents_fractions_only() {
        use crate::accounts::{AccountPlanLimit, LimitState, PlanLimit};
        let row = |id: &str, provider: &str, pct: Option<f64>| AccountPlanLimit {
            account_id: id.into(),
            limit: pct.map(|used_pct| PlanLimit {
                provider: provider.into(),
                account_label: id.into(),
                plan: None,
                used_pct,
                window: seq_usage::WindowKind::FiveHour,
                resets_at: None,
            }),
            reason: None,
            state: LimitState::Fresh,
        };
        let all = [
            row("c1", "claude", Some(78.04)),
            row("x1", "codex", Some(12.0)),
            row("c2", "claude", None),
            row("c3", "claude", Some(140.0)),
        ];
        let bars = limit_bars(&all, "claude");
        assert_eq!(
            bars,
            vec![
                V2LimitBar {
                    provider: "claude".into(),
                    window: seq_usage::WindowKind::FiveHour,
                    used_permille: 780
                },
                V2LimitBar {
                    provider: "claude".into(),
                    window: seq_usage::WindowKind::FiveHour,
                    used_permille: 1000
                },
            ]
        );
        assert_eq!(
            limit_bars(&all, "claude@ab12cd34").len(),
            2,
            "a linked computer's claude"
        );
        assert_eq!(limit_bars(&all, "codex")[0].used_permille, 120);
        assert!(limit_bars(&all, "gemini").is_empty());
    }

    #[test]
    fn v2_bridge_zero_pilot_store_routes_pr_to_active_thread() {
        let api = test_api();
        let tid = {
            let s = api.store.lock().unwrap();
            let tid = s
                .create_thread_as("Fix retry loop", "codex", None, "chat", Some("/work/nova"))
                .unwrap();
            s.set_session_pr(tid, "https://github.com/acme/nova/pull/412")
                .unwrap();
            s.set_thread_pinned(tid, true).unwrap();
            let sub = s
                .create_thread_as("Audit retry tests", "claude", Some(tid), "chat", None)
                .unwrap();
            s.set_status(sub, "running").unwrap();
            tid
        };

        let snap = api.v2_workbench_snapshot().unwrap();
        assert!(!snap.has_pilots);
        assert_eq!(snap.pilot_count, 0);
        assert_eq!(snap.threads.len(), 1);
        let row = &snap.threads[0];
        assert_eq!(row.id, tid.to_string());
        assert_eq!(row.workspace, "nova");
        assert_eq!(row.title, "Fix retry loop");
        let room = api
            .store
            .lock()
            .unwrap()
            .room_by_thread_id(tid)
            .unwrap()
            .unwrap();
        assert_eq!(row.thread_uid.as_ref(), Some(&room.room_uid));
        assert!(row.pinned);
        assert_eq!(row.running_subagents, 1);

        let detail = api.v2_thread_detail(tid.to_string()).unwrap();
        assert_eq!(detail.thread_id, tid.to_string());
        assert_eq!(detail.subagents.len(), 1);
        assert_eq!(detail.subagents[0].title, "Audit retry tests");
        assert!(detail.subagents[0].running);
        assert!(serde_json::to_value(&detail.subagents[0])
            .unwrap()
            .get("machine_name")
            .is_none());
        assert!(!detail.subagents[0].done);

        let pr = detail.pr.expect("expected PR summary");
        assert_eq!(pr.number, 412);
        assert_eq!(pr.repo, "acme/nova");
        assert!(!pr.has_pilot_reviewer);
        assert_eq!(pr.work_target_label, ACTIVE_THREAD_TARGET);
    }

    fn created_at(api: &Api, tid: i64, id: i64) -> i64 {
        let s = api.store.lock().unwrap();
        s.messages(tid, 0, 200)
            .unwrap()
            .into_iter()
            .find(|m| m.id == id)
            .unwrap()
            .created_at
    }

    /// A reopened thread's clocks restarted at 0: they counted from the thread's last write, not its run's start. The
    /// bridge now gives when the running turn, each running subagent and the open step began, from the run's own rows,
    /// so later activity never moves them.
    #[test]
    fn v2_clocks_count_from_the_runs_real_start() {
        let api = test_api();
        let pause = || std::thread::sleep(std::time::Duration::from_millis(4));
        let (tid, kid, idle, prompt, kid_prompt) = {
            let s = api.store.lock().unwrap();
            let tid = s
                .create_thread_as("Long run", "claude", None, "chat", Some("/work/nova"))
                .unwrap();
            let idle = s
                .create_thread_as("Resting", "claude", None, "chat", Some("/work/nova"))
                .unwrap();
            s.set_status(tid, "running").unwrap();
            let prompt = s
                .add_run_message("run-1", tid, "user", "text", "go")
                .unwrap();
            let kid = s
                .create_thread_as("Side check", "codex", Some(tid), "chat", None)
                .unwrap();
            s.set_status(kid, "running").unwrap();
            let kid_prompt = s
                .add_run_message("run-k", kid, "user", "text", "check it")
                .unwrap();
            (tid, kid, idle, prompt, kid_prompt)
        };
        pause();
        let step = api
            .store
            .lock()
            .unwrap()
            .add_run_message(
                "run-1",
                tid,
                "agent",
                "step",
                r#"{"type":"step","kind":"term","label":"Ran","target":"cargo test","status":"running","id":"s1"}"#,
            )
            .unwrap();
        pause();
        // Later activity on both threads: the clocks must not move with it.
        {
            let s = api.store.lock().unwrap();
            s.add_run_message("run-1", tid, "agent", "text", "still going")
                .unwrap();
            s.add_run_message("run-k", kid, "agent", "text", "reading")
                .unwrap();
        }
        let (p_at, s_at, k_at) = (
            created_at(&api, tid, prompt),
            created_at(&api, tid, step),
            created_at(&api, kid, kid_prompt),
        );
        let snap = api.v2_workbench_snapshot().unwrap();
        let row = snap
            .threads
            .iter()
            .find(|r| r.id == tid.to_string())
            .unwrap();
        assert_eq!(row.status, V2ThreadStatus::Working);
        assert_eq!(
            row.started_at_ms,
            Some(p_at),
            "the row counts from the prompt"
        );
        let rest = snap
            .threads
            .iter()
            .find(|r| r.id == idle.to_string())
            .unwrap();
        assert_eq!(rest.started_at_ms, None, "nothing runs, no clock");

        let detail = api.v2_thread_detail(tid.to_string()).unwrap();
        assert_eq!(detail.turn_started_at_ms, Some(p_at));
        let open = detail.step.clone().expect("the open step");
        assert_eq!(
            (
                open.label.as_str(),
                open.target.as_str(),
                open.started_at_ms
            ),
            ("Ran", "cargo test", s_at)
        );
        assert_eq!(detail.subagents[0].id, kid.to_string());
        assert_eq!(detail.subagents[0].started_at_ms, Some(k_at));

        // The step ends: no open step; the turn's clock stays where it began.
        api.store
            .lock()
            .unwrap()
            .add_run_message(
                "run-1",
                tid,
                "agent",
                "step",
                r#"{"type":"step","kind":"term","label":"Ran","target":"cargo test","status":"done","id":"s1"}"#,
            )
            .unwrap();
        let detail = api.v2_thread_detail(tid.to_string()).unwrap();
        assert_eq!(detail.step, None);
        assert_eq!(detail.turn_started_at_ms, Some(p_at));
    }

    /// A finished thread in its own worktree raised the Command Center badge to 1 while Command Center said nothing
    /// waits and filed the thread under Settled (the live v2-workspace run). The badge counts what Command Center
    /// lists: a worktree left to merge is settled work, not attention.
    #[test]
    fn v2_a_finished_worktree_thread_is_not_attention() {
        let api = test_api();
        {
            let s = api.store.lock().unwrap();
            let tid = s
                .create_thread_as("In a worktree", "claude", None, "chat", Some("/work/atlas"))
                .unwrap();
            s.set_thread_worktree(tid, Some(("/work/wt/atlas-3", "/work/atlas")))
                .unwrap();
            s.set_status(tid, "running").unwrap();
            s.set_status(tid, "done").unwrap();
            assert_eq!(
                s.waiting(i64::MAX / 2).unwrap().merges,
                1,
                "the store still counts the merge"
            );
        }
        let snap = api.v2_workbench_snapshot().unwrap();
        assert_eq!(snap.attention_count, 0);
    }

    /// A side thread stopped through `v2_stop_subagent` read "Run failed" and had no computer. Its stored `stopped`
    /// is its own status everywhere the bridge projects it, and every thread, a side thread too, names its computer.
    #[test]
    fn v2_a_stopped_thread_reads_stopped_and_keeps_its_computer() {
        let api = test_api();
        let (lead, kid, alone) = {
            let s = api.store.lock().unwrap();
            let lead = s
                .create_thread_as("Lead", "claude", None, "chat", Some("/work/nova"))
                .unwrap();
            let kid = s
                .create_thread_as("Side", "codex", Some(lead), "chat", None)
                .unwrap();
            s.set_status(kid, "running").unwrap();
            s.set_status(kid, "stopped").unwrap();
            let alone = s
                .create_thread_as("Halted", "claude", None, "chat", Some("/work/nova"))
                .unwrap();
            s.set_status(alone, "running").unwrap();
            s.set_status(alone, "stopped").unwrap();
            (lead, kid, alone)
        };
        let snap = api.v2_workbench_snapshot().unwrap();
        let row = snap
            .threads
            .iter()
            .find(|r| r.id == alone.to_string())
            .unwrap();
        assert_eq!(row.status, V2ThreadStatus::Stopped);
        assert_eq!(
            snap.attention_count, 0,
            "a stop is not a failure to look at"
        );
        let here = &snap
            .threads
            .iter()
            .find(|r| r.id == lead.to_string())
            .unwrap()
            .machine_name;
        assert_eq!(snap.machine_by_thread.get(&kid.to_string()), Some(here));
        assert_eq!(snap.machine_by_thread.get(&alone.to_string()), Some(here));
        // A finished side thread its lead archived still names the computer it ran on.
        api.store
            .lock()
            .unwrap()
            .set_archived(kid, true, sequence_core::store::ArchiveSource::Menu)
            .unwrap();
        let snap = api.v2_workbench_snapshot().unwrap();
        assert_eq!(snap.machine_by_thread.get(&kid.to_string()), Some(here));

        let detail = api.v2_thread_detail(lead.to_string()).unwrap();
        let side = &detail.subagents[0];
        assert!(side.stopped && side.done && !side.running, "{side:?}");
    }

    /// A lead with one child stopped read "3 agents, 0 running, 3 done": the detail counted a stopped child as done.
    /// The detail now counts done, stopped and failed apart, and a row says which of the three it ended as.
    #[test]
    fn v2_detail_counts_stopped_and_failed_subagents_apart_from_done() {
        let api = test_api();
        let lead = {
            let s = api.store.lock().unwrap();
            let lead = s
                .create_thread_as("Split the work", "claude", None, "chat", Some("/work/nova"))
                .unwrap();
            for (title, status) in [
                ("Pricing check", "done"),
                ("Launch docs", "stopped"),
                ("Flaky test", "failed"),
                ("Docs pass", "done"),
                ("Bench", "running"),
            ] {
                let sub = s
                    .create_thread_as(title, "claude", Some(lead), "chat", None)
                    .unwrap();
                s.set_status(sub, "running").unwrap();
                s.set_status(sub, status).unwrap();
            }
            lead
        };
        let detail = api.v2_thread_detail(lead.to_string()).unwrap();
        assert_eq!(
            detail.subagent_counts,
            V2SubagentCounts {
                total: 5,
                running: 1,
                done: 2,
                stopped: 1,
                failed: 1
            }
        );
        let by = |t: &str| detail.subagents.iter().find(|a| a.title == t).unwrap();
        assert!(by("Flaky test").failed && !by("Flaky test").stopped);
        assert!(by("Launch docs").stopped && !by("Launch docs").failed);
        assert!(!by("Pricing check").failed && !by("Pricing check").stopped);
    }

    #[test]
    fn v2_bridge_a_row_counts_only_the_subagents_still_running() {
        let api = test_api();
        let tid = {
            let s = api.store.lock().unwrap();
            let tid = s
                .create_thread_as(
                    "Split the review",
                    "claude",
                    None,
                    "chat",
                    Some("/work/nova"),
                )
                .unwrap();
            for (title, status) in [("Pricing check", "done"), ("Launch docs", "running")] {
                let sub = s
                    .create_thread_as(title, "claude", Some(tid), "chat", None)
                    .unwrap();
                s.set_status(sub, "running").unwrap();
                s.set_status(sub, status).unwrap();
            }
            tid
        };
        let row = |api: &Api| api.v2_workbench_snapshot().unwrap().threads[0].clone();
        assert_eq!(row(&api).id, tid.to_string());
        assert_eq!(row(&api).running_subagents, 1, "one of two still runs");
        {
            let s = api.store.lock().unwrap();
            let kids: Vec<i64> = s
                .threads()
                .unwrap()
                .iter()
                .filter(|t| t.parent_id == Some(tid))
                .map(|t| t.id)
                .collect();
            for k in kids {
                let _ = s.set_status(k, "done");
            }
        }
        assert_eq!(
            row(&api).running_subagents,
            0,
            "a finished agent is not running"
        );
    }

    #[test]
    fn v2_bridge_installed_pilots_route_dynamically_from_store() {
        let api = test_api();
        let tid = {
            let s = api.store.lock().unwrap();
            s.put_teammate(&sample_pilot("builder", "Builder", "Implements features"))
                .unwrap();
            s.put_teammate(&sample_pilot(
                "reviewer",
                "Code Reviewer",
                "PR review and security checks",
            ))
            .unwrap();
            let tid = s
                .create_thread_as("Ship v2 bridge", "codex", None, "chat", Some("/work/nova"))
                .unwrap();
            s.set_session_pr(tid, "https://github.com/acme/nova/pull/77")
                .unwrap();
            let htid = s
                .create_thread_as("Handoff", "claude", Some(tid), "handoff", None)
                .unwrap();
            let handoff_msg = serde_json::json!({
                "thread": htid,
                "from": "builder",
                "to": "reviewer",
                "task": "Review PR #77 diff"
            });
            s.add_message(tid, "assistant", "handoff", &handoff_msg.to_string())
                .unwrap();
            s.add_message(htid, "assistant", "text", "Looks clean, approved.")
                .unwrap();
            tid
        };

        let snap = api.v2_workbench_snapshot().unwrap();
        assert!(snap.has_pilots);
        assert_eq!(snap.pilot_count, 2);

        let detail = api.v2_thread_detail(tid.to_string()).unwrap();
        let pr = detail.pr.expect("expected PR summary");
        assert_eq!(pr.number, 77);
        assert!(pr.has_pilot_reviewer);
        assert_eq!(pr.work_target_label, "@reviewer");

        assert_eq!(detail.relays.len(), 1);
        let relay = &detail.relays[0];
        assert_eq!(relay.from_id, "builder");
        assert_eq!(relay.from_name, "Builder");
        assert_eq!(relay.to_id, "reviewer");
        assert_eq!(relay.to_name, "Code Reviewer");
        assert!(relay.to_is_pilot);
        assert_eq!(relay.status, V2RelayStatus::Replied);
        assert_eq!(relay.pr_number, Some(77));
        assert!(relay.reply.is_some());
    }

    #[test]
    fn checkout_binding_rechecks_local_origin_before_creating_a_thread() {
        let api = test_api();
        let dir = tempfile::tempdir().unwrap();
        std::fs::create_dir(dir.path().join(".git")).unwrap();
        let ask = || V2PromptRequest {
            mentions: vec![],
            provider: None,
            thread_id: None,
            project: Some(dir.path().to_string_lossy().into_owned()),
            project_remote: Some("git.example.org/team/comet".into()),
            machine: None,
            model: "claude-sonnet-4".into(),
            effort: "high".into(),
            text: "Wire the rail".into(),
            worktree: false,
            permission_mode: None,
        };
        let origin = |owner: &str| {
            std::fs::write(
                dir.path().join(".git/config"),
                format!("[remote \"origin\"]\nurl = git@git.example.org:{owner}/comet.git\n"),
            )
            .unwrap();
        };
        origin("fork");
        let why = api.v2_send_prompt(ask()).unwrap_err();
        assert!(why.contains("git.example.org/team/comet"), "{why}");
        assert!(api.list_threads().unwrap().is_empty());
        origin("team");
        api.v2_send_prompt(ask()).unwrap();
    }

    /// New worktree on the composer reaches `create_thread`: a repository's new thread is stored with its worktree
    /// intent, a plain folder's is refused before any thread is made, and without the flag neither asks for one.
    #[test]
    fn v2_bridge_send_prompt_starts_a_worktree_only_in_a_repository() {
        let api = test_api();
        let tmp = tempfile::tempdir().unwrap();
        let plain = tmp.path().join("notes");
        std::fs::create_dir_all(&plain).unwrap();
        let repo =
            crate::new_project::create_in("atlas", tmp.path(), Some(("Test", "test@example.com")))
                .unwrap();
        let ask = |project: &std::path::Path, worktree: bool| V2PromptRequest {
            mentions: vec![],
            provider: None,
            thread_id: None,
            project: Some(project.to_string_lossy().into_owned()),
            project_remote: None,
            machine: None,
            model: "claude-sonnet-4".into(),
            effort: "high".into(),
            text: "Wire the rail".into(),
            worktree,
            permission_mode: None,
        };
        let refused = api.v2_send_prompt(ask(&plain, true)).unwrap_err();
        assert!(refused.contains("git repository"), "{refused}");
        assert!(
            api.list_threads().unwrap().is_empty(),
            "no thread is made for a worktree git cannot make"
        );
        let intent = |id: String| {
            api.store
                .lock()
                .unwrap()
                .thread_worktree(id.parse().unwrap())
                .unwrap()
        };
        let made = api
            .v2_send_prompt(ask(std::path::Path::new(&repo.path), true))
            .unwrap();
        assert_eq!(
            intent(made),
            Some((String::new(), repo.path.clone())),
            "the thread is to work in a worktree of the repository"
        );
        let plain_thread = api
            .v2_send_prompt(ask(std::path::Path::new(&repo.path), false))
            .unwrap();
        assert_eq!(
            intent(plain_thread),
            None,
            "without the flag it works in the folder itself"
        );
        assert!(
            api.v2_send_prompt(ask(&plain, false)).is_ok(),
            "a plain folder is fine without a worktree"
        );
    }

    /// The composer's modes are the agent's own: a thread's model picks the agent, its pick is kept for the thread and
    /// read back as selected, another agent's pick reads as that agent's default, and a mode the agent does not offer
    /// is refused.
    #[test]
    fn v2_permission_modes_are_the_agents_own_and_the_threads_pick_is_kept() {
        let api = test_api();
        let tid = api
            .store
            .lock()
            .unwrap()
            .create_thread("Fix the rail", "codex", None)
            .unwrap();
        let read = |model: &str| {
            api.v2_permission_modes(Some(tid.to_string()), model.into(), None, |_| Ok(true))
                .unwrap()
                .expect("Codex and Claude offer modes")
        };
        let m = read("codex");
        assert_eq!(m.provider, "codex");
        assert_eq!(
            m.modes.iter().map(|x| x.id.as_str()).collect::<Vec<_>>(),
            ["read-only", "auto", "full-access"]
        );
        assert_eq!(
            (m.default.as_str(), m.selected.as_str()),
            ("full-access", "full-access")
        );
        api.v2_set_permission_mode(tid.to_string(), "codex".into(), "read-only".into(), None)
            .unwrap();
        assert_eq!(read("codex").selected, "read-only", "the pick is kept");
        assert_eq!(
            api.store.lock().unwrap().thread_permission_mode(tid),
            Some(("codex".into(), "read-only".into()))
        );
        let claude = read("claude");
        assert_eq!(
            (claude.provider.as_str(), claude.selected.as_str()),
            ("claude", "bypassPermissions"),
            "Codex's pick is not Claude's"
        );
        let refused = api
            .v2_set_permission_mode(tid.to_string(), "codex".into(), "plan".into(), None)
            .unwrap_err();
        assert!(refused.contains("plan"), "{refused}");
        assert_eq!(
            read("codex").selected,
            "read-only",
            "a refused pick changes nothing"
        );
        let fresh = api
            .v2_permission_modes(None, "claude".into(), None, |_| Ok(true))
            .unwrap()
            .unwrap();
        assert_eq!(
            fresh.selected, "bypassPermissions",
            "a new thread starts full auto"
        );
        assert!(api
            .v2_permission_modes(Some("999".into()), "claude".into(), None, |_| Ok(true))
            .is_err());
        assert!(api
            .v2_set_permission_mode("999".into(), "claude".into(), "plan".into(), None)
            .is_err());
    }

    /// Grok's Auto model is `auto`, which another agent's model list names too (or none does): the composer's
    /// provider picks the agent, so the modes it reads are that provider's, a prompt to that provider sent in one of
    /// them starts, and a pick is kept for that provider. Without a provider, or with an empty one, the model still
    /// picks.
    #[test]
    fn the_composers_provider_picks_the_agent_when_its_model_names_another() {
        let api = test_api();
        let fresh = api
            .v2_permission_modes(None, "auto".into(), Some("codex".into()), |_| Ok(true))
            .unwrap()
            .expect("Codex offers modes");
        assert_eq!(
            (fresh.provider.as_str(), fresh.selected.as_str()),
            ("codex", "full-access")
        );
        // The send checks the provider offers the model; only Grok's live list offers `auto`, so it names a Codex one.
        let offered = Api::models_for(None).provider("codex").unwrap().models[0]
            .id
            .clone();
        let sent = api.v2_send_prompt(V2PromptRequest {
            mentions: vec![],
            provider: Some("codex".into()),
            thread_id: None,
            project: Some("/work/nova".into()),
            project_remote: None,
            machine: None,
            model: offered,
            effort: "high".into(),
            text: "Plan the rail".into(),
            worktree: false,
            permission_mode: Some(fresh.selected.clone()),
        });
        let tid: i64 = sent
            .expect("the mode it offered starts the thread")
            .parse()
            .unwrap();
        api.v2_set_permission_mode(
            tid.to_string(),
            "auto".into(),
            "read-only".into(),
            Some("codex".into()),
        )
        .unwrap();
        assert_eq!(
            api.store.lock().unwrap().thread_permission_mode(tid),
            Some(("codex".into(), "read-only".into()))
        );
        let picked = api
            .v2_permission_modes(
                Some(tid.to_string()),
                "auto".into(),
                Some("codex".into()),
                |_| Ok(true),
            )
            .unwrap()
            .unwrap();
        assert_eq!(
            (picked.provider.as_str(), picked.selected.as_str()),
            ("codex", "read-only")
        );
        let by_model = |provider: Option<&str>| {
            api.v2_permission_modes(None, "claude".into(), provider.map(Into::into), |_| {
                Ok(true)
            })
            .unwrap()
            .unwrap()
            .provider
        };
        assert_eq!(by_model(None), "claude", "no provider: the model picks");
        assert_eq!(by_model(Some(" ")), "claude", "a blank provider is none");
    }

    /// A prompt carries the composer's pick: kept for the new thread it makes, and a mode its agent does not offer
    /// makes no thread.
    #[test]
    fn v2_send_prompt_keeps_the_picked_permission_mode() {
        let api = test_api();
        let ask = |mode: &str| V2PromptRequest {
            mentions: vec![],
            provider: None,
            thread_id: None,
            project: Some("/work/nova".into()),
            project_remote: None,
            machine: None,
            model: "claude".into(),
            effort: "high".into(),
            text: "Plan the rail".into(),
            worktree: false,
            permission_mode: Some(mode.into()),
        };
        let refused = api.v2_send_prompt(ask("read-only")).unwrap_err();
        assert!(refused.contains("read-only"), "{refused}");
        assert!(
            api.list_threads().unwrap().is_empty(),
            "no thread for a refused mode"
        );
        let tid: i64 = api.v2_send_prompt(ask("plan")).unwrap().parse().unwrap();
        assert_eq!(
            api.store.lock().unwrap().thread_permission_mode(tid),
            Some(("claude".into(), "plan".into()))
        );
    }

    /// A thread's pick belongs to the agent it was made for. Sent on another agent with no pick of its own, a narrower
    /// mode is refused before anything is kept, never run as that agent's full auto; another agent's full auto carries
    /// as the new agent's own default. A pick its own agent no longer offers is refused too, and a pick in the send
    /// itself is checked against the agent it runs on and kept.
    #[test]
    fn a_threads_pick_never_reaches_another_agent_as_full_auto() {
        let api = test_api();
        let tid = api
            .store
            .lock()
            .unwrap()
            .create_thread("Fix the rail", "claude", None)
            .unwrap();
        let first = |p: &str| {
            Api::models_for(None).provider(p).unwrap().models[0]
                .id
                .clone()
        };
        let (codex, claude) = (first("codex"), first("claude"));
        let send = |provider: &str, model: &str, mode: Option<&str>| {
            api.v2_send_prompt(V2PromptRequest {
                mentions: vec![],
                provider: Some(provider.into()),
                thread_id: Some(tid.to_string()),
                project: Some("/work/nova".into()),
                project_remote: None,
                machine: None,
                model: model.into(),
                effort: "high".into(),
                text: "Go on".into(),
                worktree: false,
                permission_mode: mode.map(Into::into),
            })
        };
        let said = |api: &Api| {
            api.store
                .lock()
                .unwrap()
                .messages(tid, 0, 100)
                .unwrap()
                .len()
        };
        let keep = |p: &str, m: &str| {
            api.store
                .lock()
                .unwrap()
                .set_thread_permission_mode(tid, p, m)
                .unwrap()
        };

        keep("claude", "plan");
        let refused = send("codex", &codex, None).unwrap_err();
        assert!(
            refused.contains("Choose a permission mode for codex"),
            "{refused}"
        );
        assert_eq!(said(&api), 0, "a refused send says nothing");

        keep("claude", "dontAsk");
        let stale = send("claude", &claude, None).unwrap_err();
        assert!(stale.contains("Choose a permission mode"), "{stale}");
        assert_eq!(said(&api), 0);

        keep("claude", "bypassPermissions");
        send("codex", &codex, None).expect("full auto carries as Codex's own default");

        keep("claude", "plan");
        send("codex", &codex, Some("read-only")).expect("a pick in the send is the new agent's");
        assert_eq!(
            api.store.lock().unwrap().thread_permission_mode(tid),
            Some(("codex".into(), "read-only".into()))
        );
    }

    #[test]
    fn v2_bridge_send_prompt_rejects_empty_text() {
        let api = test_api();
        let err = api
            .v2_send_prompt(V2PromptRequest {
                mentions: vec![],
                provider: None,
                thread_id: None,
                project: Some("/work/nova".into()),
                project_remote: None,
                machine: None,
                model: "claude-sonnet-4".into(),
                effort: "high".into(),
                text: "   \n\t  ".into(),
                worktree: false,
                permission_mode: None,
            })
            .unwrap_err();
        assert!(
            err.to_ascii_lowercase().contains("empty"),
            "unexpected err: {err}"
        );
    }

    #[test]
    fn v2_bridge_send_prompt_routes_new_and_existing_threads() {
        let api = test_api();
        // New thread creation with customer's model, effort, and project.
        let created_id = api
            .v2_send_prompt(V2PromptRequest {
                mentions: vec![],
                provider: None,
                thread_id: None,
                project: Some("/work/nova".into()),
                project_remote: None,
                machine: None,
                model: "claude-sonnet-4".into(),
                effort: "high".into(),
                text: "Investigate flaky reconnect test".into(),
                worktree: false,
                permission_mode: None,
            })
            .unwrap();
        let tid = created_id.parse::<i64>().unwrap();
        {
            let s = api.store.lock().unwrap();
            let thread = s.thread(tid).unwrap().expect("created thread");
            assert_eq!(thread.project.as_deref(), Some("/work/nova"));
            let msgs = s.messages(tid, 0, 10).unwrap();
            assert_eq!(msgs.len(), 1);
            assert_eq!(msgs[0].role, "user");
            assert_eq!(msgs[0].body, "Investigate flaky reconnect test");
        }

        // Existing thread routing appends to the same thread id.
        let same_id = api
            .v2_send_prompt(V2PromptRequest {
                mentions: vec![],
                provider: None,
                thread_id: Some(created_id.clone()),
                project: None,
                project_remote: None,
                machine: None,
                model: "claude-sonnet-4".into(),
                effort: "medium".into(),
                text: "Also check timeout handling".into(),
                worktree: false,
                permission_mode: None,
            })
            .unwrap();
        assert_eq!(same_id, created_id);
        {
            let s = api.store.lock().unwrap();
            let msgs = s.messages(tid, 0, 10).unwrap();
            assert_eq!(msgs.len(), 2);
            assert_eq!(msgs[1].body, "Also check timeout handling");
        }

        // Unknown thread id fails cleanly.
        let err = api
            .v2_send_prompt(V2PromptRequest {
                mentions: vec![],
                provider: None,
                thread_id: Some("999999".into()),
                project: None,
                project_remote: None,
                machine: None,
                model: "claude-sonnet-4".into(),
                effort: "low".into(),
                text: "Ping".into(),
                worktree: false,
                permission_mode: None,
            })
            .unwrap_err();
        assert!(err.contains("not found"), "unexpected err: {err}");
    }

    #[test]
    fn v2_failed_start_keeps_one_error_per_attempt() {
        let api = test_api();
        let tid = {
            let s = api.store.lock().unwrap();
            let tid = s.create_thread("Review", "antigravity", None).unwrap();
            s.add_message(tid, "user", "text", "Review").unwrap();
            s.add_message(
                tid,
                "agent",
                "error",
                r#"{"type":"error","message":"Refused"}"#,
            )
            .unwrap();
            s.add_message(tid, "agent", "exit", r#"{"type":"exit","code":1}"#)
                .unwrap();
            tid
        };
        let rows = || api.store.lock().unwrap().messages(tid, 0, 10).unwrap();
        note_failed_start(&api, tid, "Review", "Refused", 0);
        assert_eq!(rows().len(), 3);
        // A subsequent prompt still needs its own refusal even with the same reason.
        note_failed_start(&api, tid, "Again", "Refused", 0);
        note_failed_start(&api, tid, "Again", "Refused", 0);
        let messages = rows();
        assert_eq!(messages.len(), 5);
        assert_eq!(messages[3].body, "Again");
        assert_eq!(messages[4].body, "Refused");
    }

    #[test]
    fn v2_send_prompt_refuses_a_stale_picker_provider() {
        let api = test_api();
        let reg = Api::list_models();
        let model = &reg.provider("codex").unwrap().models[0].id;
        let request = |provider: &str| {
            serde_json::from_value(serde_json::json!({
                "project": "/work/nova", "provider": provider, "model": model,
                "effort": "medium", "text": "Check the project"
            }))
            .unwrap()
        };
        assert!(api.v2_send_prompt(request("missing-provider")).is_err());
        assert!(api.v2_send_prompt(request("codex")).is_ok());
    }

    /// A new thread that names no model starts on the default kept on this computer, at its effort; with none kept the
    /// agent is picked as before. A thread already open keeps its own agent.
    #[test]
    fn v2_send_prompt_starts_a_new_thread_on_the_default_model() {
        let api = test_api();
        let reg = Api::list_models();
        let codex = reg.provider("codex").expect("the registry lists Codex");
        let model = codex.models[0].id.clone();
        api.v2_set_default_model("codex".into(), model.clone(), "high".into())
            .unwrap();
        let req = |thread_id: Option<String>| V2PromptRequest {
            mentions: vec![],
            provider: None,
            thread_id,
            project: Some("/work/nova".into()),
            project_remote: None,
            machine: None,
            model: String::new(),
            effort: String::new(),
            text: "Start on the default".into(),
            worktree: false,
            permission_mode: None,
        };
        let tid: i64 = api.v2_send_prompt(req(None)).unwrap().parse().unwrap();
        let mut stale = req(Some(tid.to_string()));
        stale.machine = Some("not-a-linked-key".into());
        assert!(
            api.v2_send_prompt(stale).is_err(),
            "a stale target must not fall back to a local send"
        );
        let agent = |tid: i64| {
            api.store
                .lock()
                .unwrap()
                .thread(tid)
                .unwrap()
                .unwrap()
                .agent
        };
        assert_eq!(agent(tid), "codex");
        {
            let s = api.store.lock().unwrap();
            let (pick, effort) = defaults::prompt_pick(&s, &reg, None, None, None);
            assert_eq!(
                pick.map(|p| (p.provider, p.model)),
                Some(("codex".into(), model.clone()))
            );
            assert_eq!(effort.as_deref(), Some("high"));
        }
        // An open thread keeps its own agent whatever the default.
        let open = api
            .create_thread("Open".into(), "claude".into(), None, None, None)
            .unwrap();
        api.v2_send_prompt(req(Some(open.to_string()))).unwrap();
        assert_eq!(agent(open), "claude");
        // A named model keeps its name, at the effort last chosen for it when none is asked.
        let other = codex.models[1].id.clone();
        api.v2_set_model_effort("codex".into(), other.clone(), "low".into())
            .unwrap();
        let s = api.store.lock().unwrap();
        assert_eq!(
            defaults::prompt_pick(&s, &reg, None, Some(&other), None),
            (None, Some("low".into()))
        );
        assert_eq!(
            defaults::prompt_pick(&s, &reg, None, Some(&other), Some("max".into()))
                .1
                .as_deref(),
            Some("max"),
            "an asked effort wins"
        );
    }

    #[test]
    fn v2_bridge_live_processes_empty_when_idle_and_projects_real_servers() {
        let api = test_api();
        let tid = {
            let s = api.store.lock().unwrap();
            s.create_thread_as("Preview test", "codex", None, "chat", Some("/work/nova"))
                .unwrap()
        };

        // Idle thread with no detected server must return empty Vec (never fake servers).
        let idle = api.v2_live_processes(tid.to_string()).unwrap();
        assert!(
            idle.is_empty(),
            "expected empty process list when idle: {idle:?}"
        );

        // Once a real localhost app URL and a running child session exist, both project cleanly.
        {
            let s = api.store.lock().unwrap();
            s.set_kv(
                &crate::live::app_url_key(&s, tid).unwrap(),
                "http://localhost:4391/",
            )
            .unwrap();
            let sub = s
                .create_thread_as("Run dev server", "codex", Some(tid), "chat", None)
                .unwrap();
            s.set_status(sub, "running").unwrap();
        }
        let live = api.v2_live_processes(tid.to_string()).unwrap();
        assert_eq!(live.len(), 2, "expected server + running session: {live:?}");
        assert!(live
            .iter()
            .any(|p| p.is_server && p.address == "http://localhost:4391/"));
        assert!(live
            .iter()
            .any(|p| !p.is_server && p.label == "Run dev server"));
    }

    fn register_run(api: &Api, thread_id: i64) -> tokio::sync::oneshot::Receiver<()> {
        let (tx, rx) = tokio::sync::oneshot::channel();
        let run_id = api.runs.run_id(thread_id, "claude");
        api.runs.register(&run_id, thread_id, tx);
        rx
    }

    #[test]
    fn v2_stop_thread_ends_the_running_run_and_unknown_id_errors() {
        let api = test_api();
        let (tid, other) = {
            let s = api.store.lock().unwrap();
            let tid = s
                .create_thread_as("Running turn", "claude", None, "chat", None)
                .unwrap();
            s.set_status(tid, "running").unwrap();
            let other = s
                .create_thread_as("Other turn", "claude", None, "chat", None)
                .unwrap();
            s.set_status(other, "running").unwrap();
            (tid, other)
        };
        let mut stopped = register_run(&api, tid);
        let mut kept = register_run(&api, other);

        api.v2_stop_thread(tid.to_string()).unwrap();
        assert!(
            stopped.try_recv().is_ok(),
            "stop must signal the thread's running turn"
        );
        assert!(
            matches!(
                kept.try_recv(),
                Err(tokio::sync::oneshot::error::TryRecvError::Empty)
            ),
            "stop must not end another thread's run"
        );

        let missing = api.v2_stop_thread("999999".into()).unwrap_err();
        assert!(missing.contains("not found"), "unexpected err: {missing}");
        let bad = api.v2_stop_thread("not-a-number".into()).unwrap_err();
        assert!(bad.contains("invalid thread id"), "unexpected err: {bad}");
    }

    #[test]
    fn v2_stop_subagent_ends_only_that_child_run() {
        let api = test_api();
        let (parent, child, stranger) = {
            let s = api.store.lock().unwrap();
            let parent = s
                .create_thread_as("Lead", "claude", None, "chat", None)
                .unwrap();
            let child = s
                .create_thread_as("Side", "codex", Some(parent), "chat", None)
                .unwrap();
            s.set_status(child, "running").unwrap();
            let stranger = s
                .create_thread_as("Stranger", "codex", None, "chat", None)
                .unwrap();
            s.set_status(stranger, "running").unwrap();
            (parent, child, stranger)
        };
        let mut child_run = register_run(&api, child);
        let mut parent_run = register_run(&api, parent);
        let mut stranger_run = register_run(&api, stranger);

        api.v2_stop_subagent(parent.to_string(), child.to_string())
            .unwrap();
        assert!(child_run.try_recv().is_ok(), "the subagent run must end");
        assert!(matches!(
            parent_run.try_recv(),
            Err(tokio::sync::oneshot::error::TryRecvError::Empty)
        ));
        assert!(matches!(
            stranger_run.try_recv(),
            Err(tokio::sync::oneshot::error::TryRecvError::Empty)
        ));

        let missing = api
            .v2_stop_subagent(parent.to_string(), "999999".into())
            .unwrap_err();
        assert!(missing.contains("not found"), "unexpected err: {missing}");
        let not_child = api
            .v2_stop_subagent(parent.to_string(), stranger.to_string())
            .unwrap_err();
        assert!(
            not_child.contains("not a subagent"),
            "unexpected err: {not_child}"
        );
        assert!(matches!(
            stranger_run.try_recv(),
            Err(tokio::sync::oneshot::error::TryRecvError::Empty)
        ));
    }

    #[test]
    fn v2_thread_action_persists_pin_rename_settle_archive_and_rejects_unknown() {
        let api = test_api();
        let tid = {
            let s = api.store.lock().unwrap();
            s.create_thread_as("Draft name", "claude", None, "chat", Some("/work/nova"))
                .unwrap()
        };
        let id = tid.to_string();

        api.v2_thread_action(id.clone(), V2ThreadAction::Pin)
            .unwrap();
        let snap = api.v2_workbench_snapshot().unwrap();
        let row = snap.threads.iter().find(|r| r.id == id).expect("row");
        assert!(row.pinned);
        assert_eq!(row.title, "Draft name");
        assert!(!row.settled);

        api.v2_thread_action(id.clone(), V2ThreadAction::Rename("Shipped name".into()))
            .unwrap();
        api.v2_thread_action(id.clone(), V2ThreadAction::Settle)
            .unwrap();
        let snap = api.v2_workbench_snapshot().unwrap();
        let row = snap.threads.iter().find(|r| r.id == id).expect("row");
        assert_eq!(row.title, "Shipped name");
        assert!(row.settled);
        assert!(row.pinned);

        api.v2_thread_action(id.clone(), V2ThreadAction::Unpin)
            .unwrap();
        let snap = api.v2_workbench_snapshot().unwrap();
        let row = snap.threads.iter().find(|r| r.id == id).expect("row");
        assert!(!row.pinned);

        api.v2_thread_action(id.clone(), V2ThreadAction::Archive)
            .unwrap();
        let snap = api.v2_workbench_snapshot().unwrap();
        assert!(
            snap.threads.iter().all(|r| r.id != id),
            "an archived thread leaves the workbench list"
        );
        {
            let s = api.store.lock().unwrap();
            let thread = s.thread(tid).unwrap().expect("still stored");
            assert!(thread.archived);
        }

        let missing = api
            .v2_thread_action("999999".into(), V2ThreadAction::Pin)
            .unwrap_err();
        assert!(missing.contains("not found"), "unexpected err: {missing}");
        let bad = api
            .v2_thread_action("nope".into(), V2ThreadAction::Settle)
            .unwrap_err();
        assert!(bad.contains("invalid thread id"), "unexpected err: {bad}");
        let empty = api
            .v2_thread_action(id, V2ThreadAction::Rename("  ".into()))
            .unwrap_err();
        assert!(!empty.is_empty());
    }
}
