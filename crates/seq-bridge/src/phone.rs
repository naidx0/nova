//! Phone access: the person's phone or browser reaches this computer's threads, end to end encrypted, with no server to
//! set up (crates/seq-remote). A paired phone is one more window of the persistent host (host.rs) that may make only
//! the calls in [`CALLS`] and hears only the events in [`hears`].
//!
//! A device paired with a computer link is the person's own second computer ([`Role::Computer`], its end is
//! computers.rs). It is a window like the desktop's: the calls in [`CALLS`] and [`COMPUTER_CALLS`]. The role is fixed
//! when this computer approves the request and is kept with the device. Nothing the device says changes it.
//!
//! Off until the person turns it on. Then one endpoint listens under a key of its own, kept in the OS credential store.
//! `phone.json` in the data folder holds the switch and the paired devices' public keys, nothing secret.
#[path = "roster.rs"]
mod roster;
use futures_util::StreamExt;
use seq_remote::iroh::endpoint::{self, Connection, ConnectionError};
use seq_remote::iroh::{Endpoint, SecretKey};
use seq_remote::pairing::Pairing;
use seq_remote::ticket::{hex, SECRET};
use seq_remote::wire::{read, write, Hello, Role, Welcome, COMPUTER, HELLO, TO_HOST, VERSION};
use seq_remote::{Ticket, CANCELLED};
use seq_shell::{e, Api, R};
use sequence_core::sync::Mutex;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::{
    collections::HashMap,
    path::PathBuf,
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc,
    },
    time::Duration,
};
use tokio::{
    sync::{mpsc, OwnedSemaphorePermit, Semaphore},
    time::timeout,
};

/// Where the phone page is served: GitHub Pages under a name of its own, so no other site shares the browser storage
/// that holds a device's key. The code travels in the fragment, which is never sent to it.
pub const PAGE: &str = "https://go.trysequence.app/";
pub const LABEL: &str = "phone-access";
/// Devices one computer remembers, and phones connected at once. As many computers may be, so neither takes the other's
/// places. The host keeps window places for the desktop.
const MAX_DEVICES: usize = 16;
const MAX_RETIRED: usize = 256;
pub const MAX_LIVE: usize = 4;
const HANDSHAKE: Duration = Duration::from_secs(10);
/// Connections whose key is not proven yet, and how long each may take to prove it.
const ARRIVING: usize = 64;
const ARRIVE: Duration = Duration::from_secs(3);
const RELAY: Duration = Duration::from_millis(if cfg!(test) { 200 } else { 10_000 });
/// How long the far end of a slow relay gets to take a frame of `len` bytes before its connection is dropped.
pub fn take(len: usize) -> Duration {
    Duration::from_secs(30 + len as u64 / 100_000)
}

/// The largest reply a phone is sent, and the most bytes that may wait for one slow phone.
const REPLY: usize = 8 * 1024 * 1024;
/// The messages of one page of a thread: the bytes they may take, and how many.
const PAGE_BYTES: usize = 4 * 1024 * 1024;
const PAGE_ROWS: i64 = 200;
pub const ELSEWHERE: &str = "Do this on the computer.";

/// A computer can use the phone operations with desktop arguments, plus these exact methods.
#[rustfmt::skip]
const COMPUTER_CALLS: &[&str] = &[
    "access", "account", "account_status", "account_url", "accounts_pin", "accounts_pinned",
    "accounts_read_plans", "accounts_refresh", "accounts_rename", "accounts_set_default",
    "accounts_unfinished", "actions.list", "actions.output", "actions.run", "actions.stop", "activity",
    "agent_add_local", "agent_add_registry", "agent_commands", "agent_custom_command",
    "agent_failover_get", "agent_failover_set", "agent_registry", "agent_settings_get",
    "agent_settings_set", "always_allow", "archived_threads", "artifacts", "ask_trend", "asks", "audit",
    "audit_log", "auto_route", "automation_repos", "automation_run_now", "automation_scheduler_status",
    "board_ask", "branch", "branches", "browser_choice_get", "browser_choice_set", "browser_status",
    "browser_stop", "channel", "chat_create", "chat_members", "chat_rename", "chat_set_topic",
    "cli_auto_update", "cli_update", "cli_updates", "cli_versions", "clone_repo", "code_review",
    "code_review.cancel", "code_review.dismiss", "code_review.fix", "code_review.start", "compact_chat",
    "connect", "connect.auth", "connect.handoff", "connect.machines", "connect.ping", "connect.status",
    "connector_launch", "connector_set_scope", "connector_test", "connector_try", "connectors_import",
    "connectors_import_scan", "connectors_import_show", "connectors_strict_set", "control_delete",
    "control_list", "control_put", "control_run_mate", "control_toggle", "custom_presets",
    "custom_providers", "decline_pending", "default", "default_project", "device_question_answer",
    "device_questions", "device_route", "device_run_turn", "devices_account_start_seen",
    "devices_from_host", "devices_host", "devices_joined", "devices_joined_seen", "devices_list",
    "devices_rename", "devices_set_folder", "devices_ssh_hosts", "dm", "doc_comment",
    "doc_comment_resolve", "doc_comments", "doc_create", "doc_edit", "draft_get", "drafts_list",
    "failover_default_get", "failover_default_set", "file_image", "file_locate", "file_preview", "files",
    "first_run", "first_run_set_done", "gate_hook_helper", "gate_hook_install", "gate_hook_remove",
    "gate_hook_status", "gate_run_now", "gates_list", "github_import_note", "github_signed_in",
    "gmail_import_count", "gmail_import_labels", "gmail_import_run", "gmail_import_source",
    "handoff_messages", "handoff_preview", "handoff_send", "history.batches", "history.import",
    "history.list", "history.undo", "history_sources", "idle_compact_status", "install", "job_events",
    "job_review", "keep_awake", "keep_awake_set", "leave_go", "leave_this", "limits_probe_wait",
    "machine_capabilities", "machine_models", "machines", "mcp", "mcp_inspect_tools", "mcp_test_tool",
    "members_list", "members_remove", "memory", "memory_forget", "memory_pin", "memory_recalled",
    "memory_recheck", "memory_restore", "memory_scan_secrets", "message", "mode", "models_refresh",
    "name_thread", "new_local_project", "output_file", "output_handler_roots", "owner_dev_actions",
    "owner_folder", "owner_models", "parallax_investigate", "parallax_investigate_git", "parallax_replay",
    "pasted_picture", "peer_wake_redial", "picture_save", "pilot", "pilot.export", "pilot.missing",
    "pilot_body_describe", "pilot_defaults_get", "pilot_defaults_set", "pilot_grant_connector",
    "pilot_pause", "pilot_set", "plugin_catalog", "plugins", "post", "pr_check_log", "pr_merge",
    "preview.detect", "preview.run", "preview.stop", "processes", "project", "project_checkouts",
    "project_clone", "project_create", "project_failover_get", "project_failover_order_get",
    "project_failover_order_set", "project_failover_set", "project_remove", "project_set_look",
    "project_set_style", "proof_for_doc", "proof_output", "provider_install_cancel",
    "provider_install_remove", "provider_install_start", "provider_launch_args",
    "provider_launch_args_set", "provider_program", "provider_program_set", "provider_status",
    "provider_status_check_one", "provider_test_run_kind", "prs", "queue_add", "queue_edit", "queue_list",
    "queue_remove", "queue_send", "queue_send_queued", "queue_send_unattended", "read", "recall_memory",
    "relay_card", "relay_poll", "remote_jobs", "remote_reads_held", "remove", "repo_branches",
    "restore_thread", "review", "room.state", "routine", "routine.toggle", "routine_approval_answer",
    "routine_approval_page", "routine_approvals", "routine_run_now", "routine_trigger", "routines",
    "routines_seen", "routines_set_brake", "routines_set_hold", "routines_state", "rules_files",
    "rules_save", "run_receipt", "runs", "sandbox_restart", "sandbox_setup", "save_thread_stage",
    "search", "send_held", "session.answer", "session.cancel", "session.changes", "session.files.list",
    "session.files.read", "session.member.remove", "session.presence", "session.preview.close",
    "session.preview.open", "session.preview.read", "session.send", "session.snapshot", "session.stop",
    "session.terminal.close", "session.terminal.open", "session.terminal.read", "session.unshare",
    "session_prompt", "session_start", "set_thread_namer", "settings", "settings.save", "sheet_create",
    "sheet_delete", "sheet_insert", "sheet_read", "sheet_set", "sidebar_layout_get", "skill_create",
    "skill_remove", "skill_save", "skill_set_enabled", "skill_text", "skills", "skills_import",
    "skills_import_scan", "skills_list", "slash_commands", "slash_parse", "slides_comment",
    "slides_create", "slides_read", "start_at_login", "start_at_login_set", "stop_agent",
    "subscription_connect", "subscription_connectors", "subscription_import_status", "switch",
    "team_pack_install", "team_packs", "team_remove", "teammate_ask", "teammate_memory_clear",
    "teammate_memory_list", "teammate_memory_remove", "teammate_remove", "teammates_agents_list",
    "terminal.close", "terminal.open", "terminal.resize", "terminal.write", "thread",
    "thread_auto_resume", "thread_computers", "thread_delete", "thread_file", "thread_fork",
    "thread_handoff", "thread_hotswap", "thread_limit_switch", "thread_limit_targets", "thread_mark_seen",
    "thread_namer", "thread_namers", "thread_pr_panel", "thread_pr_watch", "thread_pr_watch_state",
    "thread_rename", "thread_sessions", "thread_set_archived", "thread_set_color", "thread_set_pinned",
    "thread_set_topic", "thread_set_worktree_base", "thread_settle", "thread_settle_summary",
    "thread_stage", "thread_switch_now", "ticket_follow_up", "tickets_file", "tickets_propose",
    "tool_switches_get", "tool_switches_set", "tools", "tools_agents", "tools_remove", "tools_through",
    "tools_through_pick", "tools_through_remove", "uninstall", "uninstall_plugin", "update_check",
    "usage_by_person", "v2_memory_snapshot", "v2_mesh_threads", "v2_set_model_effort",
    "v2_set_model_speed", "witness_choose", "witness_distinguish", "witness_verify", "workspace",
    "workspace_link_project", "workspace_link_repo", "workspace_policy_get", "workspace_policy_set",
    "worktree_diff", "worktree_discard", "worktree_list", "worktree_merge", "ws_people",
];

/// What a phone may ask for, each with the arguments it may give: read threads and usage, drive a thread, answer a
/// question. Never settings, accounts, credentials, connectors, pairing, terminals or this computer's other files. An
/// argument that is not listed refuses the call. A call that takes `thread` must name one, so it never falls back to a
/// folder; only a new thread says where it starts.
pub const CALLS: &[(&str, &[&str])] = &[
    ("action", &["thread", "action"]),
    ("answer", &["thread", "id", "decision", "reason", "answers"]),
    ("artifact", &["thread", "id"]),
    ("changes", &["thread"]),
    ("detail", &["thread", "limit", "before"]),
    ("home", &[]),
    ("models", &[]),
    ("patch", &["thread", "name"]),
    (
        "send",
        &[
            "thread_id",
            "project",
            "machine",
            "worktree",
            "provider",
            "model",
            "effort",
            "text",
        ],
    ),
    ("stop", &["thread"]),
    ("stopChild", &["thread", "id"]),
    ("turnChanges", &["thread"]),
    ("usage", &[]),
    ("watch_threads", &["threads"]),
];

/// Whether a phone may make this call with these arguments.
pub fn may(method: &str, p: &Value) -> bool {
    let Some((_, args)) = CALLS.iter().find(|(m, _)| *m == method) else {
        return false;
    };
    let known = match p {
        Value::Null => true,
        Value::Object(o) => o.keys().all(|k| args.contains(&k.as_str())),
        _ => false,
    };
    let id = |v: &Value| {
        v.as_str()
            .and_then(|t| t.parse().ok())
            .is_some_and(|n: i64| n > 0)
    };
    known
        && (method != "watch_threads"
            || p["threads"]
                .as_array()
                .is_some_and(|threads| threads.len() <= 2 && threads.iter().all(id)))
        && (!args.contains(&"thread") || id(&p["thread"]))
        && (method != "send"
            || if p["thread_id"].is_null() {
                // Which folders: `registered`, once the store can be read.
                p["project"].is_string() && (p["machine"].is_null() || p["machine"] == "local")
            } else {
                // A thread keeps its folder, its computer and what it may do.
                id(&p["thread_id"])
                    && p["project"].is_null()
                    && p["machine"].is_null()
                    && p["worktree"] != true
            })
}

#[derive(Default)]
struct Work {
    cancelled: bool,
    terminal_calls: Option<Arc<Semaphore>>,
    actions: Vec<u64>,
    preview: Option<u64>,
    events: Option<Arc<dyn seq_shell::Events>>,
}

impl Work {
    fn cancel(&mut self) {
        self.cancelled = true;
        if let Some(events) = self.events.take() {
            for id in self.actions.drain(..) {
                crate::actions::stop(id, &*events);
            }
            if let Some(generation) = self.preview.take() {
                crate::preview::stop_generation(generation, &*events);
            }
        }
    }
}

/// A device's right to act, taken back the moment the person removes it or turns access off. A call that waits for a
/// thread asks again before it runs.
#[derive(Clone, Default)]
pub struct Session {
    ended: Arc<AtomicBool>,
    work: Arc<Mutex<Work>>,
    pub terminals: Arc<std::sync::OnceLock<crate::terminal::Wake>>,
    role: Role,
}

impl Session {
    fn new(role: Role) -> Self {
        Session {
            role,
            ..Session::default()
        }
    }

    pub fn same_device(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.work, &other.work)
    }

    pub fn terminal_call(&self) -> R<OwnedSemaphorePermit> {
        self.work
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .terminal_calls
            .get_or_insert_with(|| Arc::new(Semaphore::new(8)))
            .clone()
            .try_acquire_owned()
            .map_err(|_| "Terminal busy or closed".into())
    }

    pub fn ended(&self) -> bool {
        self.ended.load(Ordering::Acquire)
    }

    fn end(&self) {
        if !self.ended.swap(true, Ordering::AcqRel) {
            if let Some(worker) = self.terminals.get() {
                worker.wake();
            }
        }
    }

    pub fn is_phone(&self) -> bool {
        self.role == Role::Phone
    }

    pub fn may(&self, method: &str, p: &Value) -> bool {
        !self.ended()
            && match self.role {
                Role::Phone => may(method, p),
                Role::Computer => {
                    CALLS.iter().any(|(m, _)| *m == method)
                        || COMPUTER_CALLS.binary_search(&method).is_ok()
                }
            }
    }

    /// The largest frame it is sent, and the most bytes that may wait for it.
    fn reply(&self) -> usize {
        match self.role {
            Role::Phone => REPLY,
            Role::Computer => COMPUTER,
        }
    }

    /// A reply as it goes to the device. One the link cannot carry becomes that call's own error, not a dropped
    /// connection.
    pub fn frame(&self, reply: Value) -> String {
        let text = reply.to_string();
        if text.len() <= self.reply() {
            return text;
        }
        let why = match self.role {
            Role::Phone => "This is too long to send to a phone. Open it on the computer.",
            Role::Computer => "This is too long to send to another computer. Open it on that one.",
        };
        json!({"jsonrpc":"2.0","id":reply["id"],"error":{"code":-32000,"message":why}}).to_string()
    }

    /// Run a call the device may make, and keep from its reply what a phone has no use for.
    pub fn run(
        &self,
        api: &Api,
        method: &str,
        mut p: Value,
        call: impl FnOnce(Value) -> R<Value>,
    ) -> R<Value> {
        if self.ended() {
            return Err(ELSEWHERE.into());
        }
        if self.role == Role::Computer {
            let result = call(p)?;
            let id = match method {
                "actions.run" => result["id"].as_u64(),
                "preview.run" => result["generation"].as_u64(),
                _ => None,
            };
            if let Some(id) = id {
                let mut work = self.work.lock().unwrap_or_else(|p| p.into_inner());
                work.events = Some(api.events.clone());
                if method == "actions.run" {
                    work.actions.retain(|id| crate::actions::running(*id));
                    work.actions.push(id);
                } else {
                    work.preview = Some(id);
                }
                if work.cancelled {
                    work.cancel();
                    return Err(ELSEWHERE.into());
                }
            }
            return Ok(result);
        }
        if method == "send" && p["thread_id"].is_null() {
            let path = p["project"].as_str().unwrap_or_default();
            if !api.projects_list()?.iter().any(|row| row.path == path) {
                return Err("Add that project on the computer first.".into());
            }
        }
        let rows = p["limit"].as_i64().unwrap_or(PAGE_ROWS).clamp(1, PAGE_ROWS);
        if method == "detail" {
            // One more than a page says whether there is another.
            p["limit"] = json!(rows + 1);
        }
        if self.ended() {
            return Err(ELSEWHERE.into());
        }
        let mut out = call(p)?;
        match method {
            "detail" => page(&mut out, rows as usize),
            "models" => only(&mut out, &["providers", "configured", "defaults"]),
            "usage" => plans(&mut out),
            _ => {}
        }
        Ok(out)
    }
}

fn only(v: &mut Value, keys: &[&str]) {
    if let Some(o) = v.as_object_mut() {
        o.retain(|k, _| keys.contains(&k.as_str()));
    }
}

/// Usage as totals and plan windows. An account is a number, and only where a provider has several: its name can be an
/// email address.
fn plans(usage: &mut Value) {
    only(usage, &["summary", "limits"]);
    only(
        &mut usage["summary"],
        &["daily", "daily_models", "d7", "d30", "d90"],
    );
    let limits = usage["limits"].as_array().cloned().unwrap_or_default();
    let mut seen = HashMap::<String, usize>::new();
    let shown = limits.iter().map(|l| {
        let nth = seen.entry(l["provider"].to_string()).or_default();
        *nth += 1;
        let several = limits.iter().filter(|o| o["provider"] == l["provider"]).count() > 1;
        let label = if several { format!("Account {nth}") } else { String::new() };
        json!({"provider":l["provider"],"plan":l["plan"],"windows":l["windows"],"state":l["state"],"reason":l["reason"],"account_id":nth.to_string(),
            "account_label":label})
    });
    usage["limits"] = shown.collect();
}

/// Keep the newest messages that fit one page. `earlier` says the phone can ask for the ones `before` the first.
fn page(detail: &mut Value, rows: usize) {
    let cut = detail["imported"]["truncated"] == true;
    let Some(messages) = detail["messages"].as_array_mut() else {
        return;
    };
    let mut bytes = 0;
    let keep = (messages.iter().rev().take(rows))
        .take_while(|m| {
            bytes += m.to_string().len();
            bytes <= PAGE_BYTES
        })
        .count()
        // One message larger than a page still goes, up to the largest reply.
        .max(1)
        .min(messages.len());
    let earlier = cut || messages.len() > rows || keep < messages.len();
    messages.drain(..messages.len() - keep);
    detail["earlier"] = json!(earlier);
}

/// Whether a phone that has `open` threads on screen hears `topic`. Streamed text goes only to the thread it shows.
pub fn hears(topic: &str, thread: Option<i64>, open: &[i64]) -> bool {
    match topic {
        "thread://event" => thread.is_some_and(|t| open.contains(&t)),
        _ => {
            [
                "thread://",
                "threads://",
                "queue://",
                "usage://",
                "providers://",
            ]
            .iter()
            .any(|p| topic.starts_with(p))
                || topic == "peers://device_question"
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub(crate) struct Device {
    #[serde(default)]
    pub relay: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    local_name: Option<String>,
    #[serde(skip, default = "lifetime")]
    pub removed: tokio::sync::watch::Sender<bool>,
    #[serde(default)]
    binding: String,
    #[serde(default)]
    via: Vec<String>,
    pub key: String,
    pub name: String,
    /// A device saved before there were roles is a phone.
    #[serde(default)]
    role: Role,
    pub added_ms: i64,
    seen_ms: i64,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
struct Saved {
    #[serde(default)]
    on: bool,
    #[serde(default, deserialize_with = "readable")]
    devices: Vec<Device>,
    #[serde(default)]
    retired: HashMap<String, String>,
    #[serde(default)]
    direct_only: bool,
    #[serde(default)]
    untold: HashMap<String, Untold>,
}

/// A computer that has yet to confirm a removal.
#[derive(Debug, Clone, Serialize, Deserialize)]
struct Untold {
    name: String,
    /// The pairing to take back there. None for one that is still linked and only needs the news.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    leave: Option<String>,
}

/// A pairing this computer asked for, as the other one saves it.
pub(crate) struct Offer {
    pub key: String,
    pub name: String,
    pub relay: Option<String>,
    pub binding: String,
}

/// A device a later version saved in a way this one does not know pairs nobody, and takes no other with it.
fn readable<'de, D: serde::Deserializer<'de>>(from: D) -> Result<Vec<Device>, D::Error> {
    let rows = Vec::<Value>::deserialize(from)?;
    Ok((rows.into_iter())
        .filter_map(|row| serde_json::from_value(row).ok())
        .collect())
}

#[derive(Default)]
struct State {
    saved: Saved,
    checking: Option<tokio::sync::watch::Receiver<()>>,
    generation: u64,
    /// Whether a code is open; `link` is that code as the person sees it.
    codes: Pairing,
    pending: Option<Pending>,
    link: Option<Shown>,
    /// Counts codes asked for and closed. One that is still being made when a later step came is never opened.
    asked: u64,
    listening: Option<Listening>,
    live: HashMap<String, Vec<(Connection, Session)>>,
    work: HashMap<String, Arc<Mutex<Work>>>,
    last_error: Option<String>,
    dirty: bool,
    blocked: Option<String>,
    removed: Vec<Device>,
}

struct Pending {
    key: String,
    binding: String,
    name: String,
    role: Role,
    digits: String,
    until: i64,
    answer: tokio::sync::oneshot::Sender<bool>,
}

/// The open code as the person sees it.
struct Shown {
    link: String,
    until: i64,
}

fn lifetime() -> tokio::sync::watch::Sender<bool> {
    tokio::sync::watch::channel(false).0
}

impl State {
    fn revoke(&mut self, key: &str) {
        let mut ids = vec![key.to_owned()];
        for d in &self.saved.devices {
            if d.via.iter().any(|k| k == key) {
                ids.push(d.key.clone())
            }
        }
        for id in ids {
            self.cut(Some(&id));
            self.pending.take_if(|p| p.key == id);
            if let Some(i) = self.saved.devices.iter().position(|d| d.key == id) {
                let removed = self.saved.devices.remove(i);
                self.saved.retire(&removed);
                if let Some(told) = self.saved.untold.get_mut(&id) {
                    told.leave = Some(removed.binding.clone());
                }
                removed.removed.send_replace(true);
                self.removed.push(removed);
            }
        }
    }
    fn close_code(&mut self) {
        self.asked += 1;
        self.codes.close();
        self.pending = None;
        self.link = None;
    }

    /// End every connection of one device, or of all.
    fn cut(&mut self, key: Option<&str>) {
        self.work.retain(|k, work| {
            if key.is_some_and(|key| key != k) {
                return true;
            }
            work.lock().unwrap_or_else(|p| p.into_inner()).cancel();
            false
        });
        self.live.retain(|k, all| {
            if key.is_some_and(|key| key != k) {
                return true;
            }
            for (conn, session) in all {
                session.end();
                conn.close(403u32.into(), b"ended");
            }
            false
        });
    }
}

struct Listening {
    ep: Endpoint,
    task: tokio::task::JoinHandle<()>,
}

/// One paired device, connected. `window` in host.rs reads requests from `rx` and writes frames to `line`.
pub struct Phone {
    pub rx: mpsc::Receiver<String>,
    pub line: Line,
}

/// The host can end a window by itself, for one that missed events. What it asked for ends with it.
impl Drop for Phone {
    fn drop(&mut self) {
        self.line.session.end();
    }
}

/// The way back to a phone, and its right to act. A finished call writes its own reply here and keeps its place among
/// the phone's calls until there is room for it, so nothing piles up in between.
#[derive(Clone)]
pub struct Line {
    tx: mpsc::Sender<(String, OwnedSemaphorePermit)>,
    room: Arc<Semaphore>,
    pub session: Session,
}

impl Line {
    fn new(session: Session) -> (Self, mpsc::Receiver<(String, OwnedSemaphorePermit)>) {
        let (tx, frames) = mpsc::channel(64);
        let room = Arc::new(Semaphore::new(session.reply()));
        (Line { tx, room, session }, frames)
    }

    /// Queue a frame, waiting while a slow device has [`Session::reply`] bytes to take. False once the device is gone,
    /// or for a frame the link cannot carry.
    pub async fn send(&self, text: String) -> bool {
        let most = self.session.reply();
        let Some(room) = (u32::try_from(text.len()).ok()).filter(|n| *n as usize <= most) else {
            return false;
        };
        let place = tokio::select! {
            place = self.room.clone().acquire_many_owned(room) => place,
            () = self.tx.closed() => return false,
        };
        match place {
            Ok(place) => self.tx.send((text, place)).await.is_ok(),
            Err(_) => false,
        }
    }
}

pub type Bind =
    Box<dyn Fn() -> futures_util::future::BoxFuture<'static, R<Endpoint>> + Send + Sync>;

pub struct Phones {
    outbound: std::sync::OnceLock<std::sync::Weak<crate::computers::Computers>>,
    file: PathBuf,
    name: Box<dyn Fn() -> String + Send + Sync>,
    bind: Bind,
    emit: Box<dyn Fn() + Send + Sync>,
    joined: mpsc::Sender<Phone>,
    state: Mutex<State>,
    // Turning on and off are whole steps: a second click waits for the first.
    switch: tokio::sync::Mutex<()>,
    syncing: tokio::sync::Mutex<()>,
}

fn now_ms() -> i64 {
    seq_shell::routines::now_ms()
}

/// An endpoint of the app's: its key from the OS credential store, made on first use.
pub fn app_bind(label: &'static str, build: fn(SecretKey) -> endpoint::Builder) -> Bind {
    // The isolated desktop walk has no relay or vault. Only loopback ports cross processes.
    #[cfg(debug_assertions)]
    if let Some(dir) = std::env::var_os("NOVA_CAPTURE_PORTS") {
        // The loopback harness can supply the same in-memory identity across process restarts.
        let key = match std::env::var("NOVA_CAPTURE_IDENTITY") {
            Ok(value) => seq_remote::ticket::unhex::<32>(&value)
                .ok_or_else(|| "Invalid capture identity".to_owned()),
            Err(_) => seq_remote::wire::random_half(),
        }
        .map(|bytes| SecretKey::from_bytes(&bytes));
        return Box::new(move || {
            let (key, dir) = (key.clone(), PathBuf::from(&dir));
            Box::pin(async move {
                let serve = label == LABEL;
                let key = key?;
                // This loopback world has no relay or discovery. Retain its assigned address on
                // restart so a peer's cached UDP route still names this host.
                let port_file = dir.join(hex(key.public().as_bytes()));
                let port = std::fs::read_to_string(&port_file)
                    .ok()
                    .and_then(|s| s.parse::<u16>().ok())
                    .unwrap_or(0);
                let builder = Endpoint::builder(endpoint::presets::Minimal)
                    .secret_key(key)
                    .relay_mode(seq_remote::iroh::RelayMode::Disabled)
                    .clear_ip_transports()
                    .bind_addr(std::net::SocketAddr::from(([127, 0, 0, 1], port)))
                    .map_err(e)?;
                let builder = if serve {
                    builder.alpns(vec![seq_remote::ALPN.to_vec()])
                } else {
                    builder
                };
                let ep = builder.bind().await.map_err(e)?;
                if serve {
                    let port = ep
                        .bound_sockets()
                        .first()
                        .ok_or("Missing capture port")?
                        .port();
                    std::fs::write(port_file, port.to_string()).map_err(e)?;
                }
                Ok(ep)
            })
        });
    }
    Box::new(move || {
        Box::pin(async move {
            let key = tokio::task::spawn_blocking(move || -> R<[u8; 32]> {
                if let Some(k) = seq_vault::load(label).map_err(e)? {
                    return Ok(k);
                }
                let mut k = [0; 32];
                getrandom::fill(&mut k).map_err(e)?;
                seq_vault::store(label, &k).map_err(e)?;
                Ok(k)
            })
            .await
            .map_err(e)??;
            build(SecretKey::from_bytes(&key)).bind().await.map_err(e)
        })
    })
}

/// Replace a saved list whole, so a crash leaves the old one or the new one.
fn keep(file: &std::path::Path, saved: &Saved) -> R<()> {
    use std::io::Write;
    let tmp = file.with_extension("tmp");
    let mut data = serde_json::to_value(saved).map_err(e)?;
    data["format"] = json!(1);
    let mut writer = std::fs::File::create(&tmp).map_err(e)?;
    writer
        .write_all(&serde_json::to_vec(&data).map_err(e)?)
        .map_err(e)?;
    writer.sync_all().map_err(e)?;
    drop(writer);
    std::fs::rename(&tmp, file).map_err(e)
}

fn archive(path: &std::path::Path) -> R<()> {
    if !path.try_exists().map_err(e)? {
        return Ok(());
    }
    let mut copy = path.as_os_str().to_owned();
    loop {
        copy.push(".bak");
        if !std::path::Path::new(&copy).try_exists().map_err(e)? {
            return std::fs::rename(path, copy).map_err(e);
        }
    }
}

fn load(file: &std::path::Path) -> R<State> {
    archive(&file.with_file_name("computers.json"))?;
    let pending = file.with_extension("revoked.json");
    let dirty = pending.try_exists().map_err(e)?;
    if !dirty && !file.try_exists().map_err(e)? {
        return Ok(State::default());
    }
    let bytes = std::fs::read(if dirty { &pending } else { file }).map_err(e)?;
    let saved = serde_json::from_slice::<Value>(&bytes)
        .ok()
        .filter(|v| v["format"] == 1)
        .and_then(|v| serde_json::from_value(v).ok());
    if let Some(saved) = saved {
        return Ok(State {
            saved,
            dirty,
            ..Default::default()
        });
    }
    // Archive the main file first so an unreadable revocation never revives an older grant.
    archive(file)?;
    archive(&pending)?;
    Ok(State {
        last_error: Some(
            "Nova kept a backup of the old device list. Add your devices again.".into(),
        ),
        ..Default::default()
    })
}

impl Phones {
    pub fn new(
        file: PathBuf,
        name: Box<dyn Fn() -> String + Send + Sync>,
        bind: Bind,
        emit: Box<dyn Fn() + Send + Sync>,
    ) -> (Arc<Self>, mpsc::Receiver<Phone>) {
        let (joined, rx) = mpsc::channel(2 * MAX_LIVE);
        let state = load(&file).unwrap_or_else(|why| State {
            blocked: Some(why.clone()),
            last_error: Some(why),
            ..Default::default()
        });
        (
            Arc::new(Phones {
                outbound: Default::default(),
                file,
                name,
                bind,
                emit,
                joined,
                state: Mutex::new(state),
                switch: tokio::sync::Mutex::new(()),
                syncing: tokio::sync::Mutex::new(()),
            }),
            rx,
        )
    }

    /// Listen again after a restart when the person left it on.
    pub async fn resume(self: &Arc<Self>) {
        let _turn = self.switch.lock().await;
        self.flush();
        if self.with(|s| s.saved.on) && self.listen().await.is_ok() {
            self.ready().await;
        }
    }

    fn with<T>(&self, f: impl FnOnce(&mut State) -> T) -> T {
        f(&mut self.state.lock().unwrap_or_else(|p| p.into_inner()))
    }

    /// Persist new grants before allowing access.
    fn save(&self, s: &mut State, f: impl FnOnce(&mut Saved)) -> R<()> {
        if let Some(why) = &s.blocked {
            return Err(why.clone());
        }
        let mut next = s.saved.clone();
        f(&mut next);
        keep(&self.file, &next)?;
        if s.dirty {
            match std::fs::remove_file(self.file.with_extension("revoked.json")) {
                Err(err) if err.kind() != std::io::ErrorKind::NotFound => return Err(e(err)),
                _ => {}
            }
        }
        for old in &s.saved.devices {
            if !next
                .devices
                .iter()
                .any(|new| old.removed.same_channel(&new.removed))
            {
                old.removed.send_replace(true);
            }
        }
        s.saved = next;
        s.dirty = false;
        s.removed.clear();
        Ok(())
    }

    /// Answer a `phone.*` command. Asking for a code and closing it take their turn here, before the first wait, so a
    /// sheet closed while its code is being made leaves none open.
    pub fn call(
        self: &Arc<Self>,
        method: &str,
        p: &Value,
    ) -> impl std::future::Future<Output = R<Value>> + Send + 'static {
        let turn = self.with(|s| {
            if matches!(method, "phone.code" | "phone.code_close") {
                s.close_code();
            }
            s.asked
        });
        let (this, method, p) = (Arc::clone(self), method.to_owned(), p.clone());
        async move {
            match method.as_str() {
                "phone.status" | "phone.code_close" => {}
                "phone.set" => {
                    let on = p["on"].as_bool().ok_or("Missing on")?;
                    this.set(on).await?;
                    if on {
                        this.ready().await;
                    }
                }
                "phone.code" => {
                    this.set(true).await?;
                    this.open_code(turn).await?;
                }
                "phone.answer" => {
                    let key = p["key"].as_str().ok_or("Missing key")?;
                    let yes = p["yes"].as_bool().ok_or("Missing yes")?;
                    this.with(|s| s.pending.take_if(|r| r.key == key && r.until > now_ms()))
                        .ok_or("That request has ended.")?
                        .answer
                        .send(yes)
                        .map_err(|_| "That request has ended.")?;
                    (this.emit)();
                }
                "phone.forget" => this.remove(p["key"].as_str().ok_or("Missing key")?).await?,
                _ => return Err("Unknown command".into()),
            }
            Ok(this.status())
        }
    }

    /// The code asked for or closed last. A window keeps it for the code it asked for.
    pub fn turn(&self) -> u64 {
        self.with(|s| s.asked)
    }

    /// The window that asked for this code went, and its picture with it.
    pub fn close_turn(&self, turn: u64) {
        self.with(|s| {
            if s.asked == turn {
                s.close_code();
            }
        });
    }

    pub(crate) fn status(&self) -> Value {
        let now = now_ms();
        self.with(|s| {
            let devices: Vec<_> = s.saved.devices.iter().chain(&s.removed)
                .map(|d| {
                    json!({"by":d.via.last(),"chain":d.via,"key":d.key,"name":d.local_name.as_ref().unwrap_or(&d.name),"role":d.role,"added_ms":d.added_ms,"seen_ms":d.seen_ms,
                        "unsaved":s.removed.iter().any(|r| r.key==d.key),"online":s.live.contains_key(&d.key)})
                })
                .collect();
            json!({
                "untold":s.saved.untold.values().map(|u| &u.name).collect::<Vec<_>>(),
                "on": s.saved.on,
                "listening": s.listening.is_some(),
                "error": if s.dirty {Some("Access ended. Nova is still saving the change. Keep Nova open.".to_string())} else {s.last_error.clone()},
                "devices": devices,
                "pending": s.pending.iter().filter(|r|r.until>now).map(|r|json!({
                    "key":r.key,"role":r.role,"name":r.name,"digits":r.digits,"until_ms":r.until
                })).collect::<Vec<_>>(),
                "code": s.link.as_ref().filter(|_| s.codes.is_open(now)).map(|c| json!({
                    "link": c.link,
                    "until_ms": c.until,
                })),
            })
        })
    }

    pub(crate) async fn set(self: &Arc<Self>, on: bool) -> R<()> {
        let _turn = self.switch.lock().await;
        let turned = if on {
            self.listen().await?;
            self.with(|s| {
                if s.saved.on {
                    Ok(())
                } else {
                    self.save(s, |d| d.on = true)
                }
            })
        } else {
            self.with(|s| {
                s.generation += 1;
                s.saved.on = false;
                s.close_code();
                s.last_error = None;
                s.cut(None);
                self.persist_revocation(s)
            })
        };
        self.stop().await;
        (self.emit)();
        turned
    }

    /// With access off, or an on that could not be kept, nothing listens.
    async fn stop(&self) {
        if let Some(l) = self.with(|s| (!s.saved.on).then(|| s.listening.take()).flatten()) {
            l.task.abort();
            l.ep.close().await;
        }
    }

    /// Listen for the one computer this one is about to link with. Every other device stays out until access is on.
    pub(crate) async fn reach_out(self: &Arc<Self>) -> R<()> {
        let _turn = self.switch.lock().await;
        self.listen().await
    }

    /// That attempt is over: access is as it was before it.
    pub(crate) async fn reached(&self) {
        let _turn = self.switch.lock().await;
        self.stop().await;
    }

    async fn listen(self: &Arc<Self>) -> R<()> {
        if self.with(|s| s.listening.is_some()) {
            return Ok(());
        }
        match (self.bind)().await {
            Ok(ep) => {
                let (done, checking) = tokio::sync::watch::channel(());
                self.with(|s| {
                    let task = tokio::spawn(accept(Arc::clone(self), ep.clone()));
                    s.last_error = None;
                    s.checking = Some(checking);
                    s.listening = Some(Listening { ep, task });
                });
                self.check_start(done);
                Ok(())
            }
            Err(why) => {
                let why = PairError::KeyStore(&why).sentence();
                self.with(|s| s.last_error = Some(why.clone()));
                Err(why)
            }
        }
    }

    async fn open_code(&self, turn: u64) -> R<()> {
        let ep = self
            .with(|s| s.listening.as_ref().map(|l| l.ep.clone()))
            .ok_or("Phone access is off")?;
        let _ = timeout(RELAY, ep.online()).await;
        if offline(&ep) {
            return Err(PairError::Offline.sentence());
        }
        let mut secret = [0; SECRET];
        getrandom::fill(&mut secret).map_err(e)?;
        let ticket = Ticket {
            host: ep.id(),
            relay: ep.addr().relay_urls().next().cloned(),
            secret,
        };
        self.with(|s| {
            if s.asked != turn || s.listening.is_none() {
                return;
            }
            let until = s.codes.open(secret, now_ms());
            s.last_error = None;
            s.link = Some(Shown {
                link: format!("{PAGE}#{ticket}"),
                until,
            });
        });
        Ok(())
    }

    /// This computer's own address on the link, while it listens.
    pub fn address(&self) -> Option<String> {
        self.with(|s| (s.listening.as_ref()).map(|l| hex(l.ep.id().as_bytes())))
    }

    /// Whether a paired phone may come back: access is on and at least one is paired.
    pub fn paired(&self) -> bool {
        self.with(|s| s.saved.on && !s.saved.devices.is_empty())
    }

    pub fn attach(&self, outbound: &Arc<crate::computers::Computers>) {
        let _ = self.outbound.set(Arc::downgrade(outbound));
    }
    pub(crate) fn network_changed(self: &Arc<Self>) {
        self.background();
        if let Some(c) = self.outbound.get().and_then(std::sync::Weak::upgrade) {
            c.recheck();
        }
    }
    pub fn rename(&self, key: &str, name: String) -> R<()> {
        self.with(|s| {
            let i = s
                .saved
                .devices
                .iter()
                .position(|d| d.key == key && d.role == Role::Computer)
                .ok_or(ELSEWHERE)?;
            self.save(s, |saved| saved.devices[i].local_name = Some(name))
        })?;
        (self.emit)();
        Ok(())
    }
    pub(crate) fn computers(&self) -> Vec<Device> {
        self.with(|s| {
            s.saved
                .devices
                .iter()
                .filter(|d| d.role == Role::Computer)
                .cloned()
                .map(|mut d| {
                    if let Some(n) = d.local_name.take() {
                        d.name = n;
                    }
                    d
                })
                .collect()
        })
    }
    pub fn endpoint(&self) -> Option<Endpoint> {
        self.with(|s| s.listening.as_ref().map(|l| l.ep.clone()))
    }
    pub fn name(&self) -> String {
        (self.name)()
    }
    pub fn generation(&self) -> u64 {
        self.with(|s| s.generation)
    }
    /// Save the other computer once both people said yes. Linking them is what turns access on here.
    pub(crate) fn reverse(&self, to: &Offer, generation: u64) -> R<()> {
        self.with(|s| {
            if generation != s.generation {
                return Err("Connection cancelled.".into());
            }
            match s.saved.devices.iter().find(|d| d.key == to.key) {
                Some(d) if d.role != Role::Computer => return Err(ELSEWHERE.into()),
                None if s.saved.devices.len() >= MAX_DEVICES => {
                    return Err(PairError::DeviceLimit.sentence())
                }
                _ => {}
            }
            let now = now_ms();
            self.save(s, |saved| {
                saved.on = true;
                saved.pair(Device {
                    local_name: None,
                    removed: lifetime(),
                    key: to.key.clone(),
                    via: Vec::new(),
                    binding: to.binding.clone(),
                    name: to.name.clone(),
                    role: Role::Computer,
                    relay: to.relay.clone(),
                    added_ms: now,
                    seen_ms: now,
                })
            })
        })?;
        (self.emit)();
        Ok(())
    }

    pub(crate) fn forget(self: &Arc<Self>, key: &str) -> R<()> {
        self.forget_if(key, None)
    }

    fn forget_if(self: &Arc<Self>, key: &str, binding: Option<&str>) -> R<()> {
        let saved = self.with(|s| {
            if let Some(id) = binding {
                if !(s.saved.devices.iter())
                    .any(|d| d.key == key && (d.binding == id || !d.via.is_empty()))
                {
                    return Ok(());
                }
            } else {
                // The person's own Remove also ends every link still open or under way here.
                s.close_code();
                s.generation += 1;
            }
            if binding.is_none() && s.saved.devices.iter().any(|d| d.key == key) {
                for peer in s.saved.devices.iter().filter(|d| d.role == Role::Computer) {
                    let name = peer.local_name.as_ref().unwrap_or(&peer.name).clone();
                    let told = Untold { name, leave: None };
                    s.saved.untold.insert(peer.key.clone(), told);
                }
            }
            s.revoke(key);
            if binding.is_some() {
                // It is the one that said so.
                s.saved.untold.remove(key);
            }
            self.persist_revocation(s)
        });
        (self.emit)();
        saved
    }

    // A write error must never restore access in the running host.
    fn persist_revocation(self: &Arc<Self>, s: &mut State) -> R<()> {
        if let Some(why) = &s.blocked {
            return Err(why.clone());
        }
        if let Err(why) = self.save(s, |_| {}) {
            // If only the main file is locked, boot from the revoked state until it can be replaced.
            let _ = keep(&self.file.with_extension("revoked.json"), &s.saved);
            if !s.dirty {
                s.dirty = true;
                let weak = Arc::downgrade(self);
                tokio::spawn(async move {
                    loop {
                        tokio::time::sleep(Duration::from_secs(1)).await;
                        let Some(this) = weak.upgrade() else { return };
                        if this.flush() {
                            (this.emit)();
                            return;
                        }
                    }
                });
            }
            return Err(format!(
                "Access ended. Keep Nova open while it retries saving. {why}"
            ));
        }
        Ok(())
    }

    pub fn flush(&self) -> bool {
        self.with(|s| !s.dirty || self.save(s, |_| {}).is_ok())
    }

    /// Let this connection in if its key was paired before or it holds the open code. One step under one lock: a phone
    /// removed, or access turned off, while it says hello is not among the live ones afterwards.
    fn admit(
        self: &Arc<Self>,
        key: &str,
        hello: &Hello,
        conn: &Connection,
        approved: Option<u64>,
    ) -> R<Live> {
        let say = Words::to(hello);
        self.with(|s| {
            let now = now_ms();
            if !s.saved.on {
                return Err(say.off.into());
            }
            if hello.v != VERSION {
                return Err(say.version);
            }
            let known = s
                .saved
                .devices
                .iter()
                .find(|d| d.key == key)
                .map(|d| d.role);
            let role = hello.role;
            if known.is_some_and(|r| r != role) {
                return Err(say.code);
            }
            if hello.pair.is_some() {
                if approved != Some(s.asked) || conn.close_reason().is_some() {
                    return Err(say.code);
                }
            } else if known.is_none() {
                return Err(say.unknown.into());
            }
            let live = (s.live.values().flatten()).filter(|(_, session)| session.role == role);
            if live.count() >= MAX_LIVE {
                // A device that lost its signal leaves connections the computer has not missed yet: its own oldest one
                // makes room for it, never another device's.
                let Some((old, session)) =
                    (s.live.get_mut(key)).and_then(|v| (!v.is_empty()).then(|| v.remove(0)))
                else {
                    return Err(say.full.into());
                };
                session.end();
                old.close(0u32.into(), b"replaced");
            }
            if known.is_none() && s.saved.devices.len() >= MAX_DEVICES {
                return Err(PairError::DeviceLimit.sentence());
            }
            if hello.pair.is_none() {
                self.save(s, |saved| {
                    for d in saved.devices.iter_mut().filter(|d| d.key == key) {
                        d.seen_ms = now;
                    }
                })?;
            } else {
                let name = crate::computers::named(&hello.name);
                self.save(s, |saved| {
                    saved.pair(Device {
                        local_name: None,
                        removed: lifetime(),
                        relay: hello.back.as_ref().and_then(|b| b.relay.clone()),
                        key: key.to_owned(),
                        via: Vec::new(),
                        binding: hello
                            .commitment
                            .as_ref()
                            .map(|c| hex(c))
                            .unwrap_or_default(),
                        name: if name.is_empty() {
                            say.name.into()
                        } else {
                            name
                        },
                        role,
                        added_ms: now,
                        seen_ms: now,
                    })
                })?;
            }
            let mut session = Session::new(role);
            session.work = s.work.entry(key.to_owned()).or_default().clone();
            (s.live.entry(key.to_owned()).or_default()).push((conn.clone(), session.clone()));
            Ok(Live {
                phones: Arc::clone(self),
                key: key.to_owned(),
                conn: conn.clone(),
                session,
                binding: (s.saved.devices.iter().find(|d| d.key == key))
                    .map(|d| d.binding.clone())
                    .unwrap_or_default(),
            })
        })
    }

    /// The connection ended, and with it what it asked for that has not started: Remove would no longer find it.
    fn left(&self, key: &str, conn: &Connection) {
        self.with(|s| {
            if let Some(v) = s.live.get_mut(key) {
                v.retain(|(c, session)| {
                    let other = c.stable_id() != conn.stable_id();
                    if !other {
                        session.end();
                    }
                    other
                });
                if v.is_empty() {
                    s.live.remove(key);
                }
            }
        });
        (self.emit)();
    }
}

/// A place among the live phones, given back however its connection ends.
struct Live {
    phones: Arc<Phones>,
    key: String,
    conn: Connection,
    session: Session,
    /// The pairing this connection came in with.
    binding: String,
}

impl Drop for Live {
    fn drop(&mut self) {
        self.phones.left(&self.key, &self.conn);
        let gone = self.conn.close_reason();
        if matches!(&gone, Some(ConnectionError::ApplicationClosed(c)) if c.error_code == CANCELLED.into())
        {
            self.phones.withdraw(&self.key, &self.binding);
        }
        self.conn.close(0u32.into(), b"done");
    }
}

/// What a device that is not let in is told, in the words of what it says it is.
#[derive(Clone, Copy)]
pub(crate) enum PairError<'a> {
    InvalidLink,
    OwnLink,
    Expired,
    NoAnswer(&'a str),
    Offline,
    Declined(&'a str),
    Ended(&'a str),
    TimedOut(&'a str),
    Older,
    Newer,
    DeviceLimit,
    KeyStore(&'a str),
}
impl PairError<'_> {
    pub(crate) fn sentence(self) -> String {
        match self {
            Self::InvalidLink => {
                "That is not a link from Nova. Copy it again on the other computer.".into()
            }
            Self::OwnLink => {
                "That link is for this computer. Paste it in Nova on the other one.".into()
            }
            Self::Expired => {
                "That link was used or ran out. Make a new one on the other computer.".into()
            }
            Self::NoAnswer(name) => format!(
                "{name} did not answer. Check that it is awake, online and Nova is running."
            ),
            Self::Offline => {
                "Nova cannot reach the internet. Devices cannot be added until it can.".into()
            }
            Self::Declined(name) => format!("{name} said no."),
            Self::Ended(name) => {
                format!("The request on {name} ended. Make a new link there.")
            }
            Self::TimedOut(name) => {
                format!("Nobody pressed Allow on {name}. Make a new link there.")
            }
            Self::Older => {
                "That computer runs an older Nova than this one can talk to. Update Nova there."
                    .into()
            }
            Self::Newer => {
                "That computer runs a newer Nova than this one can talk to. Update Nova here."
                    .into()
            }
            Self::DeviceLimit => {
                "The computer has 16 paired devices. Remove one there first.".into()
            }
            Self::KeyStore(reason) => format!("Devices could not start: {reason}"),
        }
    }
}
/// What a computer hears where nothing is saved for it any more.
pub(crate) const UNKNOWN: &str =
    "That computer does not know this one any more. Make a new link there in Settings, Phone and computers.";

struct Words {
    name: &'static str,
    off: &'static str,
    version: String,
    unknown: &'static str,
    code: String,
    /// Starts with "Too many": the device keeps trying, as for a computer that is away (go/link.ts, computers.rs).
    full: &'static str,
}

impl Words {
    fn to(hello: &Hello) -> Words {
        match hello.role {
            Role::Phone => Words {
                name: "Phone",
                off: "Phone access is off on the computer.",
                version: "Nova on this computer and on your phone are different versions. Update Nova on the computer, then reload this page.".into(),
                unknown: "This device is not paired with the computer any more. Scan a new code.",
                code: "That code was used or ran out. Show a new one on the computer.".into(),
                full: "Too many phones are connected to this computer right now.",
            },
            Role::Computer => Words {
                name: "Computer",
                off: "That computer lets no device connect right now. Turn it on there in Settings, Phone and computers.",
                version: if hello.v > VERSION { PairError::Older } else { PairError::Newer }.sentence(),
                unknown: UNKNOWN,
                code: PairError::Expired.sentence(),
                full: "Too many computers are connected to that one right now.",
            },
        }
    }
}

/// Whether this computer itself has no way out. A test and an isolated walk have no relay by design.
pub(crate) fn offline(ep: &Endpoint) -> bool {
    let isolated =
        cfg!(test) || (cfg!(debug_assertions) && std::env::var_os("NOVA_CAPTURE_PORTS").is_some());
    !isolated && ep.addr().relay_urls().next().is_none()
}

async fn accept(phones: Arc<Phones>, ep: Endpoint) {
    use seq_remote::iroh::Watcher;
    let mut address = ep.watch_addr();
    let mut clock = tokio::time::interval(Duration::from_secs(2));
    clock.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
    let mut last = now_ms();
    let mut retry = tokio::time::Instant::now();
    let mut arriving = futures_util::stream::FuturesUnordered::new();
    // Bounded by its places: two for each key, and four strangers.
    let mut greeting = futures_util::stream::FuturesUnordered::new();
    let strangers = Arc::new(Semaphore::new(4));
    let keys = Arc::new(Mutex::new(HashMap::<String, Arc<Semaphore>>::new()));
    loop {
        tokio::select! {
            changed = address.updated() => {
                if changed.is_err() { return; }
                phones.network_changed();
            }
            _ = clock.tick() => {
                // Some platforms stop the monotonic clock during sleep.
                let now = now_ms();
                if now.saturating_sub(last) > 4000 {
                    phones.wake();
                    let endpoint=ep.clone();
                    tokio::spawn(async move { endpoint.network_change().await; });
                }
                last=now;
                if retry.elapsed()>=Duration::from_secs(60) && phones.with(|s|!s.saved.untold.is_empty()) {
                    retry=tokio::time::Instant::now();
                    phones.background();
                }
            }
            next = ep.accept(), if arriving.len() < ARRIVING => {
                let Some(incoming) = next else { return };
                arriving.push(timeout(ARRIVE, incoming));
            }
            Some(arrived) = arriving.next(), if !arriving.is_empty() => {
                let Ok(Ok(conn)) = arrived else { continue };
                let phones = Arc::clone(&phones);
                let strangers=strangers.clone();
                let keys=keys.clone();
                greeting.push(async move {
                    let key=hex(conn.remote_id().as_bytes());
                    let known=phones.with(|s|s.saved.devices.iter().any(|d|d.key==key));
                    let _guest=if known {None} else {
                        let Ok(permit)=strangers.try_acquire() else {return};
                        Some(permit)
                    };
                    let slots={
                        let mut keys=keys.lock().unwrap_or_else(|p|p.into_inner());
                        keys.retain(|_,v| Arc::strong_count(v)>1);
                        keys.entry(key).or_insert_with(||Arc::new(Semaphore::new(2))).clone()
                    };
                    let Ok(_place)=slots.try_acquire() else {return};
                    greet(phones,conn).await;
                });
            }
            Some(()) = greeting.next(), if !greeting.is_empty() => {}
        }
    }
}

async fn request(
    phones: &Phones,
    conn: &Connection,
    hello: &Hello,
    send: &mut endpoint::SendStream,
    recv: &mut endpoint::RecvStream,
) -> R<u64> {
    use seq_remote::wire::{random_half, Reveal};
    let say = Words::to(hello);
    if hello.v != VERSION {
        return Err(say.version);
    }
    let key = hex(conn.remote_id().as_bytes());
    if hello.role == Role::Computer {
        let back = hello.back.as_ref().ok_or_else(|| say.code.clone())?;
        if let Some(relay) = &back.relay {
            let relay = relay
                .parse::<seq_remote::iroh::RelayUrl>()
                .map_err(|_| say.code.clone())?;
            if !seq_remote::ticket::allowed_relay(&relay) {
                return Err(say.code);
            }
        }
    } else if hello.back.is_some() {
        return Err(say.code);
    }
    let commitment = hello.commitment.ok_or_else(|| say.code.clone())?;
    let (host, turn) = phones.with(|s| -> R<_> {
        if !s.saved.on {
            return Err(say.off.into());
        }
        let ep = &s.listening.as_ref().ok_or(say.off)?.ep;
        if s.saved
            .devices
            .iter()
            .any(|d| d.key == key && d.role != hello.role)
        {
            return Err(say.code.clone());
        }
        if s.live
            .values()
            .flatten()
            .filter(|(_, session)| session.role == hello.role)
            .count()
            >= MAX_LIVE
            && !s.live.contains_key(&key)
        {
            return Err(say.full.into());
        }
        if s.saved.devices.len() >= MAX_DEVICES && !s.saved.devices.iter().any(|d| d.key == key) {
            return Err(PairError::DeviceLimit.sentence());
        }
        if !s
            .codes
            .redeem(hello.pair.as_deref().unwrap_or_default(), now_ms())
        {
            return Err(say.code.clone());
        }
        s.link = None;
        Ok((ep.id(), s.asked))
    })?;
    (phones.emit)();
    let b = random_half()?;
    let host_name = (phones.name)();
    let waiting = Welcome {
        v: VERSION,
        role: hello.role,
        host: host_name.clone(),
        waiting: true,
        b: Some(b),
        ..Default::default()
    };
    let proof = timeout(HANDSHAKE, async {
        write(send, &serde_json::to_vec(&waiting).map_err(e)?).await?;
        let bytes = read(recv, HELLO).await?.ok_or_else(|| say.code.clone())?;
        serde_json::from_slice::<Reveal>(&bytes).map_err(e)
    })
    .await
    .map_err(|_| say.code.clone())??;
    let digits = proof.check(
        &commitment,
        host.as_bytes(),
        conn.remote_id().as_bytes(),
        &b,
    )?;
    let (tx, rx) = tokio::sync::oneshot::channel();
    let life = seq_remote::pairing::LIFE_MS;
    phones.with(|s| -> R<()> {
        if s.asked != turn || !s.saved.on || s.pending.is_some() {
            return Err(say.code.clone());
        }
        let name = crate::computers::named(&hello.name);
        s.pending = Some(Pending {
            key: key.clone(),
            binding: hex(&commitment),
            name,
            role: hello.role,
            digits,
            until: now_ms() + life,
            answer: tx,
        });
        Ok(())
    })?;
    (phones.emit)();
    let mut early = [0u8; 1];
    let answer = tokio::select! {
        biased;
        _=recv.read(&mut early)=>Err(say.code.to_owned()),
        _=tokio::time::sleep(Duration::from_millis(life as u64))=>Err(PairError::TimedOut(&host_name).sentence()),
        yes=rx=> match yes {
            Ok(true)=>Ok(turn),
            Ok(false)=>Err(PairError::Declined(&host_name).sentence()),
            Err(_)=>Err(PairError::Ended(&host_name).sentence()),
        }
    };
    phones.with(|s| {
        if s.asked == turn {
            s.pending.take_if(|p| p.key == key);
        }
    });
    (phones.emit)();
    answer
}

async fn greet(phones: Arc<Phones>, conn: Connection) {
    let key = hex(conn.remote_id().as_bytes());
    let Ok(Ok((mut send, mut recv))) = timeout(HANDSHAKE, conn.accept_bi()).await else {
        return;
    };
    let hello = match timeout(HANDSHAKE, read(&mut recv, HELLO)).await {
        Ok(Ok(Some(b))) => serde_json::from_slice::<Hello>(&b).ok(),
        _ => None,
    };
    let Some(hello) = hello else {
        return conn.close(400u32.into(), b"hello");
    };
    if hello.sync {
        let reply = phones.exchange_reply(&key, &hello);
        if let Ok(bytes) = serde_json::to_vec(&reply) {
            let _ = timeout(HANDSHAKE, write(&mut send, &bytes)).await;
            if reply.roster.is_some() {
                if let Ok(Ok(Some(bytes))) =
                    timeout(HANDSHAKE, read(&mut recv, seq_remote::wire::ROSTER)).await
                {
                    if let Ok(roster) = serde_json::from_slice(&bytes) {
                        if matches!(phones.merge(&key, roster), Ok(true)) {
                            let _ = timeout(HANDSHAKE, write(&mut send, b"ok")).await;
                        }
                    }
                }
            }
            let _ = send.finish();
            let _ = timeout(HANDSHAKE, send.stopped()).await;
        }
        return;
    }
    phones.ready().await;
    if hello.pair.is_none()
        && phones.with(|s| {
            s.saved
                .devices
                .iter()
                .any(|d| d.key == key && d.role == hello.role)
        })
    {
        phones.background();
    }
    // A place among the windows first: a phone there is no room for does not spend the code.
    let place = phones.joined.clone().try_reserve_owned();
    let answer = match &place {
        Ok(_) => {
            let approved = if hello.pair.is_some() {
                request(&phones, &conn, &hello, &mut send, &mut recv)
                    .await
                    .map(Some)
            } else {
                Ok(None)
            };
            approved.and_then(|turn| {
                let admitted = phones.admit(&key, &hello, &conn, turn);
                if let (Err(why), true) =
                    (&admitted, turn.is_some() && conn.close_reason().is_none())
                {
                    let name = crate::computers::named(&hello.name);
                    phones.with(|s| s.last_error = Some(format!("{name} was not added. {why}")));
                    (phones.emit)();
                }
                admitted
            })
        }
        Err(_) => Err(Words::to(&hello).full.into()),
    };
    if answer.is_ok() && hello.pair.is_some() {
        phones.refresh().await;
    }
    let welcome = match &answer {
        Ok(_) => Welcome {
            v: VERSION,
            host: (phones.name)(),
            version: env!("CARGO_PKG_VERSION").into(),
            role: hello.role,
            refused: None,
            roster: (hello.role == Role::Phone || hello.pair.is_some())
                .then(|| phones.roster(hello.role)),
            ..Default::default()
        },
        Err(why) => Welcome::refuse(why),
    };
    let told = match serde_json::to_vec(&welcome) {
        Ok(bytes) => matches!(
            timeout(HANDSHAKE, write(&mut send, &bytes)).await,
            Ok(Ok(()))
        ),
        Err(_) => false,
    };
    let (Ok(live), Ok(place)) = (answer, place) else {
        // Let the refusal arrive before the connection goes.
        let _ = send.finish();
        let _ = timeout(HANDSHAKE, send.stopped()).await;
        return conn.close(403u32.into(), b"refused");
    };
    if !told {
        return;
    }

    // What one device may have waiting here: its largest frame, a few times over.
    let (largest, waiting) = match live.session.role {
        Role::Phone => (TO_HOST, 16),
        Role::Computer => (COMPUTER, 2),
    };
    let (to_host, rx) = mpsc::channel::<String>(waiting);
    let (line, mut to_phone) = Line::new(live.session.clone());
    (phones.emit)();
    place.send(Phone { rx, line });
    tokio::spawn(async move {
        let reads = async {
            while let Ok(Some(b)) = read(&mut recv, largest).await {
                let Ok(text) = String::from_utf8(b) else {
                    break;
                };
                if to_host.send(text).await.is_err() {
                    break;
                }
            }
        };
        let writes = async {
            while let Some((text, _place)) = to_phone.recv().await {
                match timeout(take(text.len()), write(&mut send, text.as_bytes())).await {
                    Ok(Ok(())) => {}
                    _ => break,
                }
            }
        };
        // Either half ending ends the phone's window: dropping `to_host` is its end of input. The window ending ends
        // both, whatever calls still hold the way back.
        tokio::select! { _ = reads => {}, _ = writes => {}, () = to_host.closed() => {} }
        drop(live);
    });
}

#[cfg(test)]
pub mod tests {
    use super::*;
    use seq_remote::iroh::{endpoint::presets, EndpointAddr, RelayMode, TransportAddr};
    use seq_remote::Link;

    /// Explicit decisions for the coverage test. Never consulted to grant access.
    #[rustfmt::skip]
    pub const HERE_ONLY: &[&str] = &[
        "chat_add_member", "chat_add_teammate", "chat_invite_answer", "chat_invite_cancel",
        "chat_invite_person", "chat_invite_resend", "chat_invites", "chat_set_role", "group_add_teammate",
        "members_accept", "members_accept_relay", "members_invite", "relay_add_contact", "relay_set_url",
        "room.invite.create", "room.invite.preview", "room.invite.redeem", "room.invite.revoke",
        "room.join.answer", "session.member.set_access", "session.share", "session.workspace.set",
        "team_invite", "team_set_role", "team_start",
        "account_admit", "account_revoke", "account_set_url", "account_signin_finish", "account_signin_start",
        "account_signout", "accounts_add", "accounts_adopt_login", "accounts_confirm_login", "accounts_connect",
        "accounts_connect_own", "accounts_login", "accounts_recover", "accounts_remove",
        "accounts_sign_in_again", "accounts_submit_code", "browser_use", "computer_frame", "computer_pause",
        "computer_state", "computers.add", "computers.forget", "computers.list", "computers.rename",
        "connect.admit", "connect.allow", "connect.invite_allow", "connect.invite_cancel", "connect.invite_join",
        "connect.invite_start", "connect.port_forward", "connect.revoke", "connect.signin_cancel",
        "connect.signin_poll", "connect.signin_start", "connect.update", "connector_sign_in",
        "connector_sign_in_cancel", "devices_account_start", "devices_answer", "devices_confirm", "devices_link",
        "devices_link_again", "devices_link_over_ssh", "devices_pair", "devices_rejoin", "devices_remove",
        "devices_set_host", "env_call", "github_sign_in_cancel", "github_sign_in_start", "github_sign_in_wait",
        "computers.devices", "computers.confirm", "computers.cancel", "phone.answer", "host.hello", "host.stop", "oauth_cancel", "oauth_finish", "oauth_start", "peer_sas_code", "phone.code",
        "phone.code_close", "phone.forget", "phone.set", "phone.status", "preview.answer", "preview.inspect",
        "preview.share", "preview.state", "provider_code_cancel", "provider_code_login", "provider_code_submit",
        "provider_env", "provider_env_secure", "provider_env_set", "update_download", "update_unpack",
    ];

    /// An endpoint on this machine alone: no relay, no lookup.
    async fn local(seed: u8, serve: bool) -> Endpoint {
        let b = Endpoint::builder(presets::Minimal)
            .secret_key(SecretKey::from_bytes(&[seed; 32]))
            .relay_mode(RelayMode::Disabled)
            .clear_ip_transports()
            .bind_addr("127.0.0.1:0")
            .unwrap();
        let b = if serve {
            b.alpns(vec![seq_remote::ALPN.to_vec()])
        } else {
            b
        };
        b.bind().await.unwrap()
    }

    // The host reads its display name for Welcome after saving the grant. Break only this fixture's
    // live transports at that boundary, leaving the caller to recover over the real listener.
    pub fn lose_replies(phones: &mut Arc<Phones>, count: usize) {
        use std::sync::{atomic::AtomicUsize, OnceLock, Weak};
        let owner = Arc::new(OnceLock::<Weak<Phones>>::new());
        let weak = owner.clone();
        let remaining = AtomicUsize::new(count);
        let host = Arc::get_mut(phones).unwrap();
        let name = (host.name)();
        host.name = Box::new(move || {
            if let Some(host) = weak.get().and_then(Weak::upgrade) {
                host.with(|s| {
                    if let Some((conn, _)) = s
                        .live
                        .values()
                        .flatten()
                        .find(|(conn, _)| conn.close_reason().is_none())
                    {
                        if remaining
                            .try_update(Ordering::Relaxed, Ordering::Relaxed, |n| n.checked_sub(1))
                            .is_ok()
                        {
                            conn.close(0u32.into(), b"lost");
                        }
                    }
                });
            }
            name.clone()
        });
        assert!(owner.set(Arc::downgrade(phones)).is_ok());
    }

    pub async fn approve(phones: &Arc<Phones>, link: &mut Link) -> R<()> {
        let request = timeout(HANDSHAKE, async {
            loop {
                if let Some(p) = phones.status()["pending"].get(0) {
                    break p.clone();
                }
                tokio::task::yield_now().await;
            }
        })
        .await
        .map_err(e)?;
        assert_eq!(request["digits"], link.digits.as_deref().unwrap());
        assert_eq!(request["role"], json!(link.welcome.role));
        phones
            .call("phone.answer", &json!({"key":request["key"],"yes":true}))
            .await?;
        link.welcome = seq_remote::finish(&mut link.recv, link.welcome.role).await?;
        Ok(())
    }

    struct Bench {
        phones: Arc<Phones>,
        joined: mpsc::Receiver<Phone>,
        host: EndpointAddr,
        dir: tempfile::TempDir,
    }

    fn phones(dir: &std::path::Path, ep: Endpoint) -> (Arc<Phones>, mpsc::Receiver<Phone>) {
        Phones::new(
            dir.join("phone.json"),
            Box::new(|| "studio".into()),
            Box::new(move || {
                let ep = ep.clone();
                Box::pin(async move { Ok(ep) })
            }),
            Box::new(|| {}),
        )
    }

    async fn bench() -> Bench {
        let ep = local(1, true).await;
        let host = EndpointAddr::from_parts(
            ep.id(),
            ep.bound_sockets().into_iter().map(TransportAddr::Ip),
        );
        let dir = tempfile::tempdir().unwrap();
        let (phones, joined) = phones(dir.path(), ep);
        phones.set(true).await.unwrap();
        Bench {
            phones,
            joined,
            host,
            dir,
        }
    }

    impl Bench {
        /// A code, as `open_code` makes it, without waiting for a relay there is none of.
        fn code(&self) -> String {
            self.phones.with(|s| s.codes.open([6; SECRET], now_ms()));
            hex(&[6; SECRET])
        }

        async fn dial(&self, ep: &Endpoint, pair: Option<String>) -> Result<Link, String> {
            let hello = Hello {
                v: VERSION,
                name: "Pocket".into(),
                pair,
                ..Hello::default()
            };
            let mut link = seq_remote::dial(ep, self.host.clone(), &hello).await?;
            if hello.pair.is_some() {
                approve(&self.phones, &mut link).await?;
            }
            Ok(link)
        }
    }

    #[tokio::test]
    async fn a_full_host_never_offers_to_allow_a_seventeenth_device() {
        let b = bench().await;
        b.phones.with(|s| {
            for i in 0..MAX_DEVICES {
                s.saved.devices.push(Device {
                    local_name: None,
                    removed: lifetime(),
                    key: i.to_string(),
                    name: "Known".into(),
                    role: Role::Phone,
                    added_ms: 1,
                    seen_ms: 1,
                    binding: String::new(),
                    via: vec![],
                    relay: None,
                });
            }
        });
        let ep = local(9, false).await;
        let hello = Hello {
            v: VERSION,
            pair: Some(b.code()),
            ..Default::default()
        };
        let answer = seq_remote::dial(&ep, b.host.clone(), &hello).await;
        assert_eq!(
            answer.err().as_deref(),
            Some("The computer has 16 paired devices. Remove one there first.")
        );
        assert!(b.phones.status()["pending"].as_array().unwrap().is_empty());
    }

    #[test]
    fn a_spent_link_never_blames_the_requested_kind() {
        let hello = Hello {
            v: VERSION,
            role: Role::Computer,
            ..Default::default()
        };
        assert_eq!(
            Words::to(&hello).code,
            "That link was used or ran out. Make a new one on the other computer."
        );
    }
    #[tokio::test]
    async fn silent_strangers_leave_room_for_a_known_phone() {
        let mut b = bench().await;
        let phone = local(2, false).await;
        let first = b.dial(&phone, Some(b.code())).await.unwrap();
        let _w = b.joined.recv().await.unwrap();
        first.conn.close(0u32.into(), b"done");
        let stranger = local(3, false).await;
        let mut silent = Vec::new();
        for _ in 0..8 {
            silent.push(
                stranger
                    .connect(b.host.clone(), seq_remote::ALPN)
                    .await
                    .unwrap(),
            );
        }
        timeout(Duration::from_secs(3), b.dial(&phone, None))
            .await
            .unwrap()
            .unwrap();
    }

    #[tokio::test]
    async fn allow_is_local_and_a_redeemed_link_has_no_window_before_allow() {
        let mut b = bench().await;
        let phone = local(2, false).await;
        let other = local(3, false).await;
        let hello = Hello {
            v: VERSION,
            pair: Some(b.code()),
            ..Default::default()
        };
        let mut link = seq_remote::dial(&phone, b.host.clone(), &hello)
            .await
            .unwrap();
        assert!(b.joined.try_recv().is_err());
        assert_eq!(b.phones.status()["devices"], json!([]));
        assert!(seq_remote::dial(&other, b.host.clone(), &hello)
            .await
            .is_err());
        let pending = &b.phones.status()["pending"][0];
        assert_eq!(pending["key"], device_key(&phone));
        assert_eq!(pending["digits"].as_str().unwrap().len(), 6);
        for role in [Role::Phone, Role::Computer] {
            assert!(!Session::new(role).may("phone.answer", &json!({})));
        }
        b.phones
            .call(
                "phone.answer",
                &json!({"key":device_key(&phone),"yes":false}),
            )
            .await
            .unwrap();
        assert!(seq_remote::finish(&mut link.recv, Role::Phone)
            .await
            .unwrap_err()
            .contains("said no"));
        link.conn.closed().await;
        assert!(b.joined.try_recv().is_err());
        assert_eq!(b.phones.status()["pending"], json!([]));
        assert_eq!(b.phones.status()["devices"], json!([]));
        assert!(b.dial(&phone, None).await.is_err());
    }

    #[tokio::test]
    async fn a_disconnect_or_bad_reveal_never_grants_access() {
        use seq_remote::wire::{commit, Reveal};
        let mut b = bench().await;
        let ep = local(4, false).await;
        for step in 0..5 {
            let conn = ep.connect(b.host.clone(), seq_remote::ALPN).await.unwrap();
            let (mut send, mut recv) = conn.open_bi().await.unwrap();
            let hello = Hello {
                v: VERSION,
                pair: Some(b.code()),
                commitment: Some(commit(&[1; 32])),
                ..Default::default()
            };
            if step > 0 {
                write(&mut send, &serde_json::to_vec(&hello).unwrap())
                    .await
                    .unwrap();
            }
            if step > 1 {
                let waiting = read(&mut recv, HELLO).await.unwrap().unwrap();
                assert!(serde_json::from_slice::<Welcome>(&waiting).unwrap().waiting);
                assert_eq!(b.phones.status()["pending"], json!([]));
            }
            if step > 2 {
                let reveal = Reveal {
                    a: if step == 3 { [2; 32] } else { [1; 32] },
                };
                write(&mut send, &serde_json::to_vec(&reveal).unwrap())
                    .await
                    .unwrap();
                if step == 3 {
                    assert!(seq_remote::finish(&mut recv, Role::Phone).await.is_err());
                } else {
                    timeout(HANDSHAKE, async {
                        while b.phones.status()["pending"][0].is_null() {
                            tokio::task::yield_now().await;
                        }
                    })
                    .await
                    .unwrap();
                }
            }
            conn.close(0u32.into(), b"done");
            timeout(HANDSHAKE, async {
                while !b.phones.status()["pending"][0].is_null() {
                    tokio::task::yield_now().await;
                }
            })
            .await
            .unwrap();
            assert!(b.joined.try_recv().is_err());
            assert_eq!(b.phones.status()["devices"], json!([]));
        }
    }

    /// The digits are safe only while the host's number is new each time and comes after the device fixed its own.
    #[tokio::test]
    async fn each_request_gets_a_number_of_its_own_and_none_without_a_commitment() {
        use seq_remote::wire::{commit, Back, Half};
        let b = bench().await;
        let ep = local(4, false).await;
        let ask = async |hello: Hello| {
            let conn = ep.connect(b.host.clone(), seq_remote::ALPN).await.unwrap();
            let (mut send, mut recv) = conn.open_bi().await.unwrap();
            let hello = serde_json::to_vec(&hello).unwrap();
            write(&mut send, &hello).await.unwrap();
            let answer = read(&mut recv, HELLO).await.unwrap().unwrap();
            serde_json::from_slice::<Welcome>(&answer).unwrap()
        };
        let hello = |commitment: Option<Half>, role, back| Hello {
            v: VERSION,
            pair: Some(b.code()),
            commitment,
            role,
            back,
            ..Default::default()
        };
        let mine = Some(commit(&[1; 32]));
        let one = ask(hello(mine, Role::Phone, None)).await;
        let two = ask(hello(mine, Role::Phone, None)).await;
        assert!(one.waiting && two.waiting && one.b.is_some());
        assert_ne!(one.b, two.b);
        let away = Some(Back {
            relay: Some("https://relay.example.invalid".into()),
        });
        let here = Some(Back { relay: None });
        for (why, bad) in [
            ("no commitment", hello(None, Role::Phone, None)),
            ("a phone with a way back", hello(mine, Role::Phone, here)),
            ("no way back", hello(mine, Role::Computer, None)),
            ("a relay of its own", hello(mine, Role::Computer, away)),
        ] {
            let answer = ask(bad).await;
            assert!(answer.refused.is_some() && answer.b.is_none(), "{why}");
        }
        // The device's half is new each time too.
        let mut own = vec![];
        for _ in 0..2 {
            let hello = hello(None, Role::Phone, None);
            let link = seq_remote::dial(&ep, b.host.clone(), &hello).await.unwrap();
            own.push(link.binding.unwrap());
        }
        assert_ne!(own[0], own[1]);
    }

    #[tokio::test]
    async fn a_byte_before_allow_ends_the_request() {
        let b = bench().await;
        let phone = local(2, false).await;
        let hello = Hello {
            v: VERSION,
            pair: Some(b.code()),
            ..Default::default()
        };
        let mut link = seq_remote::dial(&phone, b.host.clone(), &hello)
            .await
            .unwrap();
        timeout(HANDSHAKE, async {
            while b.phones.status()["pending"][0].is_null() {
                tokio::task::yield_now().await;
            }
        })
        .await
        .unwrap();
        write(&mut link.send, b"early").await.unwrap();
        assert!(seq_remote::finish(&mut link.recv, Role::Phone)
            .await
            .is_err());
        assert_eq!(b.phones.status()["pending"], json!([]));
        assert_eq!(b.phones.status()["devices"], json!([]));
    }

    #[tokio::test]
    async fn a_phone_that_cancels_after_allow_is_forgotten() {
        let mut b = bench().await;
        let phone = local(2, false).await;
        for (code, left) in [(0u32, 1), (CANCELLED, 0)] {
            let link = b.dial(&phone, Some(b.code())).await.unwrap();
            let mut window = b.joined.recv().await.unwrap();
            assert_eq!(b.phones.status()["devices"].as_array().unwrap().len(), 1);
            link.conn.close(code.into(), b"");
            assert!(window.rx.recv().await.is_none());
            timeout(HANDSHAKE, async {
                while !b
                    .phones
                    .with(|s| s.live.is_empty() && s.saved.devices.len() == left)
                {
                    tokio::time::sleep(Duration::from_millis(10)).await;
                }
            })
            .await
            .unwrap();
        }
    }

    #[tokio::test]
    async fn a_phone_has_no_device_list_to_exchange() {
        let b = bench().await;
        let phone = local(2, false).await;
        b.dial(&phone, Some(b.code())).await.unwrap();
        for role in [Role::Phone, Role::Computer] {
            let hello = Hello {
                v: VERSION,
                role,
                sync: true,
                ..Default::default()
            };
            assert!(seq_remote::dial(&phone, b.host.clone(), &hello)
                .await
                .is_err());
        }
    }

    #[tokio::test]
    async fn a_remote_terminal_never_fills_the_shared_event_queue() {
        let (dir, api) = crate::engine::test_api();
        let path = dir.path().to_str().unwrap();
        api.store
            .lock()
            .unwrap()
            .add_project("p", "Site", path)
            .unwrap();
        let (prints, mut output) = mpsc::channel(1);
        let terminals = crate::terminal::Terminals::start(api, prints).unwrap();
        let (tx, mut rx) = mpsc::channel(64);
        let device = Session::new(Role::Computer);
        terminals
            .submit(
                1,
                "terminal.open".into(),
                json!({"id":"far","project":path,"cols":80,"rows":24}),
                tx.clone(),
                Some(device.clone()),
            )
            .unwrap();
        terminals
            .submit(
                2,
                "terminal.write".into(),
                json!({"id":"far","data":"echo remote\r"}),
                tx,
                Some(device.clone()),
            )
            .unwrap();
        let shared = timeout(HANDSHAKE, async {
            loop {
                tokio::select! {
                    data=output.recv()=>break data.is_some(),
                    reply=rx.recv()=>{
                        let frame=reply.unwrap();
                        assert!(frame["error"].is_null());
                        if frame["params"]["topic"]=="terminal://data" {break false}
                    }
                }
            }
        })
        .await
        .unwrap();
        device.end();
        drop(output);
        drop(rx);
        assert!(
            !shared,
            "remote terminal frames entered the shared broadcast queue"
        );
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn removal_stops_the_devices_actions_but_leaves_local_work_running() {
        use crate::actions::{Action, Kind};
        let mut b = bench().await;
        let ep = local(9, true).await;
        let hello = Hello {
            v: VERSION,
            role: Role::Computer,
            pair: Some(b.code()),
            back: Some(seq_remote::wire::Back { relay: None }),
            ..Default::default()
        };
        let mut link = seq_remote::dial(&ep, b.host.clone(), &hello).await.unwrap();
        approve(&b.phones, &mut link).await.unwrap();
        let window = b.joined.recv().await.unwrap();
        let (dir, api) = crate::engine::test_api();
        let start = |name: &str| {
            crate::actions::start(
                dir.path(),
                &Action {
                    name: name.into(),
                    command: if cfg!(windows) {
                        "ping -n 60 127.0.0.1"
                    } else {
                        "sleep 60"
                    }
                    .into(),
                    kind: Kind::Other,
                    icon: None,
                    source: "test",
                    run_on_worktree_create: false,
                },
                api.events.clone(),
            )
        };
        let local = start("local").unwrap()["id"].as_u64().unwrap();
        let remote = window
            .line
            .session
            .run(&api, "actions.run", json!({}), |_| start("remote"))
            .unwrap()["id"]
            .as_u64()
            .unwrap();
        b.phones.forget(&device_key(&ep)).unwrap();
        let remote_running = crate::actions::stop(remote, &*api.events);
        assert!(crate::actions::stop(local, &*api.events));
        assert!(!remote_running);
    }

    fn device_key(ep: &Endpoint) -> String {
        hex(ep.id().as_bytes())
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn a_code_pairs_one_phone_which_then_needs_no_code() {
        let mut b = bench().await;
        let phone = local(2, false).await;
        assert!(b.dial(&phone, None).await.is_err(), "a stranger");
        let code = b.code();
        let mut link = b.dial(&phone, Some(code.clone())).await.unwrap();
        assert_eq!(link.welcome.host, "studio");

        // Requests and replies cross.
        let mut window = b.joined.recv().await.unwrap();
        write(&mut link.send, b"ask").await.unwrap();
        assert_eq!(window.rx.recv().await.unwrap(), "ask");
        assert!(window.line.send("reply".into()).await);
        assert_eq!(read(&mut link.recv, 100).await.unwrap().unwrap(), b"reply");

        let other = local(3, false).await;
        assert!(
            b.dial(&other, Some(code)).await.is_err(),
            "the code is spent"
        );
        link.conn.close(0u32.into(), b"");
        assert!(window.rx.recv().await.is_none(), "its window ends with it");
        b.dial(&phone, None).await.unwrap();

        // And after the computer restarts.
        let (again, _rx) = phones(b.dir.path(), local(1, true).await);
        let devices = &again.status()["devices"];
        assert_eq!(devices[0]["key"], json!(device_key(&phone)));
        assert_eq!(devices[0]["name"], "Pocket");
        assert_eq!(again.status()["on"], true);
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn forgetting_a_phone_cuts_it_off_and_keeps_it_out() {
        let mut b = bench().await;
        let phone = local(2, false).await;
        let link = b.dial(&phone, Some(b.code())).await.unwrap();
        let mut window = b.joined.recv().await.unwrap();
        b.phones
            .call("phone.forget", &json!({"key": device_key(&phone)}))
            .await
            .unwrap();
        assert!(
            window.line.session.ended(),
            "what it asked for no longer runs"
        );
        link.conn.closed().await;
        assert!(window.rx.recv().await.is_none());
        let why = b.dial(&phone, None).await.err().unwrap();
        assert!(why.contains("not paired"), "{why}");
    }

    /// A phone on a bad network connects again and again before the computer has missed its old connections. It always
    /// gets back in, and never takes the place of another phone.
    #[tokio::test(flavor = "multi_thread")]
    async fn a_phone_that_keeps_reconnecting_replaces_its_own_oldest_connection() {
        let mut b = bench().await;
        assert!(!b.phones.paired());
        let other = local(3, false).await;
        let _other = b.dial(&other, Some(b.code())).await.unwrap();
        let theirs = b.joined.recv().await.unwrap();
        assert!(b.phones.paired(), "a question can wait for it");
        let phone = local(2, false).await;
        let mut links = vec![b.dial(&phone, Some(b.code())).await.unwrap()];
        let mut windows = vec![b.joined.recv().await.unwrap()];
        for _ in 0..MAX_LIVE + 2 {
            links.push(b.dial(&phone, None).await.unwrap());
            windows.push(b.joined.recv().await.unwrap());
        }
        assert!(windows[0].line.session.ended(), "the oldest made room");
        assert!(!windows.last().unwrap().line.session.ended());
        assert!(
            !theirs.line.session.ended(),
            "another phone keeps its place"
        );
        let third = local(4, false).await;
        let why = b.dial(&third, Some(b.code())).await.err().unwrap();
        assert!(why.contains("Too many phones"), "{why}");
        b.phones
            .call("phone.set", &json!({"on": false}))
            .await
            .unwrap();
        assert!(!b.phones.paired(), "with access off no phone comes back");
    }

    /// One code accepts either role. Only the approved role works after pairing.
    #[tokio::test(flavor = "multi_thread")]
    async fn a_phone_never_becomes_a_computer() {
        let mut b = bench().await;
        let says = |role, pair| Hello {
            v: VERSION,
            role,
            name: "Pocket".into(),
            pair,
            ..Default::default()
        };
        let phone = local(2, false).await;
        let code = |status: Value| {
            let link = status["code"]["link"].as_str().unwrap().to_owned();
            hex(&link.parse::<Ticket>().unwrap().secret)
        };
        let host = b.host.clone();
        let dial = |hello: Hello| {
            let (phone, host) = (&phone, host.clone());
            async move { seq_remote::dial(phone, host, &hello).await }
        };

        let made = b.phones.call("phone.code", &Value::Null).await.unwrap();
        assert!(made["code"]["role"].is_null(), "one link for any device");
        let for_phone = code(made);
        let mut requested = dial(says(Role::Phone, Some(for_phone))).await.unwrap();
        approve(&b.phones, &mut requested).await.unwrap();
        let window = b.joined.recv().await.unwrap();
        assert!(!window.line.session.may("terminal.open", &json!({})));
        assert!(!window.line.session.may("settings", &json!({})));

        // Known as a phone, it says it is a computer, alone and with a code for one.
        assert!(dial(says(Role::Computer, None)).await.is_err());
        let made = b.phones.call("phone.code", &Value::Null).await.unwrap();
        let link = made["code"]["link"].as_str().unwrap();
        assert!(link.starts_with(PAGE));
        let for_computer = code(made);
        assert!(dial(says(Role::Computer, Some(for_computer.clone())))
            .await
            .is_err());
        assert_eq!(b.phones.status()["devices"][0]["role"], "phone");
        assert_eq!(b.phones.status()["devices"].as_array().unwrap().len(), 1);

        // Another device can request computer access even from the QR link.
        let other = local(3, false).await;
        let made = b.phones.call("phone.code", &Value::Null).await.unwrap();
        let mut hello = says(Role::Computer, Some(code(made)));
        hello.back = Some(seq_remote::wire::Back { relay: None });
        let mut link = seq_remote::dial(&other, b.host.clone(), &hello)
            .await
            .unwrap();
        assert!(link.welcome.waiting && b.joined.try_recv().is_err());
        approve(&b.phones, &mut link).await.unwrap();
        assert_eq!(link.welcome.role, Role::Computer);
        let window = b.joined.recv().await.unwrap();
        assert!(window.line.session.may("terminal.open", &json!({})));
        // And after a restart, from the file.
        let (again, _rx) = phones(b.dir.path(), local(1, true).await);
        assert_eq!(again.status()["devices"][0]["role"], "phone");
        assert_eq!(again.status()["devices"][1]["role"], "computer");
    }

    #[test]
    fn a_device_saved_before_there_were_roles_is_a_phone() {
        let old = r#"{"on":true,"devices":[{"key":"k","name":"Pocket","added_ms":1,"seen_ms":1}]}"#;
        let saved: Saved = serde_json::from_str(old).unwrap();
        assert_eq!(saved.devices[0].role, Role::Phone);
        // Changed on purpose: one unknown device used to refuse the whole list, so a later version's file lost them all.
        // It still pairs nobody itself.
        let grand = old.replace(r#""key""#, r#""role":"owner","key""#);
        let saved: Saved = serde_json::from_str(&grand).unwrap();
        assert!(saved.devices.is_empty(), "pairs nobody");
    }

    /// A computer that is removed while its calls and keystrokes wait: none of them runs.
    #[test]
    fn a_removed_computers_waiting_calls_do_not_run() {
        let (_dir, api) = crate::engine::test_api();
        let computer = Session::new(Role::Computer);
        let run = || computer.run(&api, "settings", Value::Null, |_| Ok(json!(1)));
        assert_eq!(run().unwrap(), 1);
        computer.end();
        assert_eq!(run().unwrap_err(), ELSEWHERE);

        let (prints, _output) = mpsc::channel(8);
        let terminals = crate::terminal::Terminals::start(api.clone(), prints).unwrap();
        let (tx, mut rx) = mpsc::channel(8);
        let mut ask = |device| {
            let p = json!({"id":"t"});
            (terminals.submit(1, "terminal.close".into(), p, tx.clone(), device)).unwrap();
            rx.blocking_recv().unwrap()
        };
        assert_eq!(ask(Some(computer))["error"]["message"], ELSEWHERE);
        assert_eq!(
            ask(Some(Session::new(Role::Computer)))["result"],
            Value::Null
        );
        assert!(ask(None)["error"].is_null(), "control");
    }

    // Ask as a computer for a new engine operation, a local listener or a second admission route.
    #[test]
    fn remote_policy_denies_undecided_and_local_operations() {
        let computer = Session::new(Role::Computer);
        assert!(computer.may("files", &Value::Null));
        for name in [
            "future_operation",
            "terminal.future",
            "connect.port_forward",
            "connect.allow",
            "devices_pair",
            "env_call",
            "account_signin_start",
            "provider_code_login",
        ] {
            assert!(!computer.may(name, &Value::Null), "{name}");
        }
        let grants = engine_methods()
            .into_iter()
            .filter(|name| {
                name.contains("invite")
                    || name.starts_with("members_accept")
                    || name.ends_with("set_role")
                    || name.ends_with("set_access")
                    || matches!(
                        *name,
                        "chat_add_member"
                            | "chat_add_teammate"
                            | "group_add_teammate"
                            | "team_start"
                            | "relay_add_contact"
                            | "relay_set_url"
                            | "room.join.answer"
                            | "session.share"
                            | "session.workspace.set"
                            | "devices_answer"
                            | "account_admit"
                            | "connect.admit"
                            | "devices_confirm"
                            | "devices_link"
                            | "devices_rejoin"
                    )
            })
            .collect::<Vec<_>>();
        assert!(grants.contains(&"session.share") && !grants.contains(&"home"));
        for name in grants {
            assert!(
                !computer.may(name, &json!({"consent":true,"yes":true})),
                "{name}"
            );
        }
        computer.end();
        assert!(!computer.may("watch_threads", &json!({"threads":[]})));
    }

    #[test]
    fn remote_policy_never_resumes_a_local_terminal() {
        let (dir, api) = crate::engine::test_api();
        let path = dir.path().to_str().unwrap();
        api.store
            .lock()
            .unwrap()
            .add_project("p", "Site", path)
            .unwrap();
        let (prints, _output) = mpsc::channel(64);
        let terminals = crate::terminal::Terminals::start(api, prints).unwrap();
        let open = |id, device| {
            let (tx, mut answers) = mpsc::channel(8);
            let p = json!({"id":id,"project":path,"cols":80,"rows":24,"resume":true});
            terminals
                .submit(1, "terminal.open".into(), p, tx, device)
                .unwrap();
            answers.blocking_recv().unwrap()["result"].clone()
        };
        // The local window closes. Only another local window may take over its shell.
        assert!(open("local", None).is_null());
        let (tx, mut answers) = mpsc::channel(8);
        terminals
            .submit(
                2,
                "terminal.write".into(),
                json!({"id":"local","data":"x"}),
                tx,
                Some(Session::new(Role::Computer)),
            )
            .unwrap();
        assert_eq!(
            answers.blocking_recv().unwrap()["error"]["message"],
            "Terminal belongs to another window"
        );
        assert!(open("remote", Some(Session::new(Role::Computer))).is_null());
        assert_eq!(open("again", None), "local");
    }

    // Send a malformed subscription. The host used to change its event filter before rejecting it.
    #[test]
    fn remote_policy_rejects_invalid_phone_arguments_before_dispatch() {
        assert!(may("watch_threads", &json!({"threads":["1"]})));
        assert!(!may("watch_threads", &json!({"threads":["1","2","3"]})));
        assert!(!may("watch_threads", &json!({"threads":["1","-1"]})));
        assert!(!may("home", &json!({"extra":null})));
    }

    // Re-pair a known key with a fresh link, then try the same link from a different key.
    #[tokio::test(flavor = "multi_thread")]
    async fn remote_policy_repair_spends_the_code() {
        let b = bench().await;
        let phone = local(2, false).await;
        let _first = b.dial(&phone, Some(b.code())).await.unwrap();
        let code = b.code();
        let _again = b.dial(&phone, Some(code.clone())).await.unwrap();
        let other = local(3, false).await;
        assert!(b.dial(&other, Some(code)).await.is_err());
        b.dial(&phone, None).await.unwrap();
    }

    // Copy an outstanding link, remove the device, then try to pair right back with it.
    #[tokio::test(flavor = "multi_thread")]
    async fn remote_policy_removal_cancels_outstanding_links() {
        let b = bench().await;
        let phone = local(2, false).await;
        let _link = b.dial(&phone, Some(b.code())).await.unwrap();
        let copy = b.code();
        b.phones.forget(&device_key(&phone)).unwrap();
        assert!(b.dial(&phone, Some(copy)).await.is_err());
        b.dial(&phone, Some(b.code())).await.unwrap();
    }

    // Block persistence, then remove a connected device. A save error must not keep it online.
    #[tokio::test(flavor = "multi_thread")]
    async fn remote_policy_failed_removal_still_cuts_access() {
        let mut b = bench().await;
        let phone = local(2, false).await;
        let _link = b.dial(&phone, Some(b.code())).await.unwrap();
        let window = b.joined.recv().await.unwrap();
        let tmp = b.phones.file.with_extension("tmp");
        std::fs::create_dir(&tmp).unwrap();
        assert!(b.phones.forget(&device_key(&phone)).is_err());
        assert!(window.line.session.ended());
        assert_eq!(b.phones.status()["devices"][0]["unsaved"], true);
        let (restart, _rx) = phones(b.dir.path(), local(1, true).await);
        assert_eq!(restart.status()["devices"], json!([]));
        std::fs::remove_dir(tmp).unwrap();
        timeout(Duration::from_secs(5), async {
            while !b.phones.status()["devices"].as_array().unwrap().is_empty() {
                tokio::time::sleep(Duration::from_millis(20)).await;
            }
        })
        .await
        .unwrap();
        let (again, _rx) = phones(b.dir.path(), local(1, true).await);
        assert_eq!(again.status()["devices"], json!([]));
        assert!(b.dial(&phone, None).await.is_err());
    }

    // Open a shell, end the link and try to keep typing from another window.
    #[test]
    fn remote_policy_shell_dies_with_the_link() {
        let (dir, api) = crate::engine::test_api();
        let path = dir.path().to_str().unwrap();
        api.store
            .lock()
            .unwrap()
            .add_project("p", "Site", path)
            .unwrap();
        let (prints, _output) = mpsc::channel(64);
        let terminals = crate::terminal::Terminals::start(api, prints).unwrap();
        let device = Session::new(Role::Computer);
        let (tx, mut answers) = mpsc::channel(8);
        let ask = |id, method: &str, from| {
            let p = json!({"id":id,"project":path,"cols":80,"rows":24,"data":"x"});
            terminals
                .submit(1, method.into(), p, tx.clone(), from)
                .unwrap();
        };
        ask("local", "terminal.open", None);
        assert_eq!(answers.blocking_recv().unwrap()["result"], Value::Null);
        ask("far", "terminal.open", Some(device.clone()));
        assert!(answers.blocking_recv().unwrap().get("result").is_some());
        device.end();
        ask("far", "terminal.resize", None);
        assert_eq!(
            answers.blocking_recv().unwrap()["error"]["message"],
            "Terminal closed"
        );
        ask("local", "terminal.resize", None);
        assert!(answers.blocking_recv().unwrap().get("result").is_some());
    }

    /// Read the arms of each method match, including alternatives and guarded arms.
    fn dispatched(source: &str) -> std::collections::BTreeSet<&str> {
        let mut names = std::collections::BTreeSet::new();
        let mut indent = None;
        for line in source.lines() {
            let text = line.trim_start();
            let depth = line.len() - text.len();
            if text.starts_with("//") {
                continue;
            }
            if let Some((_, tail)) = text.split_once("method == \"") {
                names.insert(tail.split('"').next().unwrap());
            }
            if indent.is_none()
                && (text.ends_with("match method {") || text.ends_with("match method.as_str() {"))
            {
                indent = Some(depth + 4);
            } else if let Some(arm) = indent {
                if depth < arm && !text.is_empty() {
                    indent = None;
                } else if depth == arm && (text.starts_with('"') || text.starts_with('|')) {
                    for part in text
                        .split("=>")
                        .next()
                        .unwrap()
                        .split(" if ")
                        .next()
                        .unwrap()
                        .split('|')
                    {
                        if let Some(name) = part.trim().strip_prefix('"') {
                            names.insert(name.split('"').next().unwrap());
                        }
                    }
                }
            }
        }
        names
    }

    fn engine_methods() -> std::collections::BTreeSet<&'static str> {
        [
            include_str!("rpc.rs"),
            include_str!("engine.rs"),
            include_str!("actions.rs"),
            include_str!("preview.rs"),
            include_str!("terminal.rs"),
            include_str!("connect.rs"),
            include_str!("computers.rs"),
            include_str!("host.rs"),
            include_str!("main.rs"),
            include_str!("phone.rs"),
        ]
        .into_iter()
        .flat_map(dispatched)
        .collect()
    }

    #[test]
    fn remote_policy_decides_every_engine_method() {
        use std::collections::BTreeSet;
        let methods = engine_methods();
        assert!(COMPUTER_CALLS.is_sorted());
        let phone = CALLS.iter().map(|(name, _)| *name);
        let decisions: BTreeSet<_> = phone
            .chain(COMPUTER_CALLS.iter().copied())
            .chain(HERE_ONLY.iter().copied())
            .collect();
        assert_eq!(
            decisions.len(),
            CALLS.len() + COMPUTER_CALLS.len() + HERE_ONLY.len(),
            "conflicting decisions"
        );
        let missing =
            |names: BTreeSet<_>| names.difference(&decisions).copied().collect::<Vec<_>>();
        let sample = dispatched(
            r#"match method {
    "home" | "future_operation" if ready => {}
    _ => {}
}"#,
        );
        assert_eq!(missing(sample), ["future_operation"]);
        assert!(methods.contains("home") && methods.contains("terminal.write"));
        assert_eq!(missing(methods.clone()), Vec::<&str>::new());
        assert_eq!(decisions, methods);
    }

    /// Local operations are all names the bridge answers.
    #[test]
    fn what_a_computer_may_not_call_exists() {
        let methods = engine_methods();
        let answered = |name: &str| methods.contains(name);
        assert!(!answered("accounts_connect_somehow"), "control");
        for name in HERE_ONLY {
            assert!(answered(name), "{name}");
        }
        let computer = Session::new(Role::Computer);
        for open in [
            "home",
            "terminal.write",
            "settings.save",
            "answer",
            "preview.run",
            "files",
        ] {
            assert!(computer.may(open, &Value::Null), "{open}");
        }
        assert!(!computer.may("host.anything", &Value::Null));
    }

    /// The phone says hello again at the moment it is removed: whichever comes first, it is not left connected.
    #[tokio::test(flavor = "multi_thread")]
    async fn a_phone_removed_while_it_says_hello_is_not_left_connected() {
        let mut b = bench().await;
        let phone = local(2, false).await;
        let key = device_key(&phone);
        for _ in 0..20 {
            let first = b.dial(&phone, Some(b.code())).await.unwrap();
            first.conn.close(0u32.into(), b"");
            let mut old = b.joined.recv().await.unwrap();
            assert!(old.rx.recv().await.is_none());
            let forget = json!({ "key": key });
            let (_, forgot) =
                tokio::join!(b.dial(&phone, None), b.phones.call("phone.forget", &forget));
            forgot.unwrap();
            assert!(!b.phones.with(|s| s.live.contains_key(&key)));
            while let Ok(w) = b.joined.try_recv() {
                assert!(w.line.session.ended());
            }
        }
    }

    /// Turned off while the app is still starting to listen after a restart: it does not listen.
    #[tokio::test(flavor = "multi_thread")]
    async fn off_wins_over_a_start_still_under_way() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("phone.json");
        std::fs::write(&file, r#"{"format":1,"on":true}"#).unwrap();
        let ep = local(1, true).await;
        let (began, go) = (
            Arc::new(tokio::sync::Notify::new()),
            Arc::new(tokio::sync::Notify::new()),
        );
        let (b, g) = (began.clone(), go.clone());
        let (phones, _rx) = Phones::new(
            file,
            Box::new(String::new),
            Box::new(move || {
                let (ep, b, g) = (ep.clone(), b.clone(), g.clone());
                Box::pin(async move {
                    b.notify_one();
                    g.notified().await;
                    Ok(ep)
                })
            }),
            Box::new(|| {}),
        );
        let start = tokio::spawn({
            let phones = phones.clone();
            async move { phones.resume().await }
        });
        began.notified().await;
        let off = tokio::spawn(phones.call("phone.set", &json!({"on": false})));
        tokio::time::sleep(Duration::from_millis(50)).await;
        go.notify_one();
        start.await.unwrap();
        let status = off.await.unwrap().unwrap();
        assert_eq!(
            (&status["on"], &status["listening"]),
            (&json!(false), &json!(false))
        );
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn an_on_that_cannot_be_kept_does_not_listen() {
        let dir = tempfile::tempdir().unwrap();
        let (phones, _rx) = phones(&dir.path().join("gone"), local(1, true).await);
        assert!(phones
            .call("phone.set", &json!({"on": true}))
            .await
            .is_err());
        assert_eq!(phones.status()["listening"], false);
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn a_code_closed_while_it_is_made_never_opens() {
        let b = bench().await;
        let making = b.phones.call("phone.code", &Value::Null);
        let closed = b.phones.call("phone.code_close", &Value::Null).await;
        assert_eq!(closed.unwrap()["code"], Value::Null);
        assert_eq!(making.await.unwrap()["code"], Value::Null);
        assert!(!b.phones.with(|s| s.codes.is_open(now_ms())));
        // Control: one nobody closes is shown.
        let shown = b.phones.call("phone.code", &Value::Null).await.unwrap();
        assert!(shown["code"]["link"].as_str().unwrap().starts_with(PAGE));
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn a_code_goes_with_the_window_that_asked_for_it() {
        let b = bench().await;
        b.phones.call("phone.code", &Value::Null).await.unwrap();
        let first = b.phones.turn();
        b.phones.call("phone.code", &Value::Null).await.unwrap();
        b.phones.close_turn(first);
        assert!(b.phones.status()["code"].is_object(), "another window's");
        b.phones.close_turn(b.phones.turn());
        assert_eq!(b.phones.status()["code"], Value::Null);
    }

    /// A phone that dropped and is then removed: what it asked for while connected does not run any more.
    #[tokio::test(flavor = "multi_thread")]
    async fn a_dropped_phone_leaves_no_right_behind() {
        let mut b = bench().await;
        let phone = local(2, false).await;
        let link = b.dial(&phone, Some(b.code())).await.unwrap();
        let mut window = b.joined.recv().await.unwrap();
        link.conn.close(0u32.into(), b"");
        assert!(window.rx.recv().await.is_none());
        for _ in 0..100 {
            if window.line.session.ended() {
                break;
            }
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
        assert!(window.line.session.ended());
        assert!(b.phones.with(|s| s.live.is_empty()));
    }

    /// The host lets go of a phone that missed events while a call of its is under way and the phone says nothing.
    #[tokio::test(flavor = "multi_thread")]
    async fn a_window_the_host_ends_ends_the_connection_and_its_calls() {
        let mut b = bench().await;
        let phone = local(2, false).await;
        let link = b.dial(&phone, Some(b.code())).await.unwrap();
        let window = b.joined.recv().await.unwrap();
        let under_way = window.line.clone();
        drop(window);
        assert!(under_way.session.ended());
        timeout(Duration::from_secs(5), link.conn.closed())
            .await
            .unwrap();
        assert!(b.phones.with(|s| s.live.is_empty()));
    }

    /// A greeting cut short after the phone was let in gives its place back.
    #[tokio::test(flavor = "multi_thread")]
    async fn a_greeting_cut_short_gives_its_place_back() {
        let b = bench().await;
        let phone = local(2, false).await;
        let link = b.dial(&phone, Some(b.code())).await.unwrap();
        let hello = Hello {
            v: VERSION,
            ..Hello::default()
        };
        let before = b
            .phones
            .with(|s| s.live.values().map(Vec::len).sum::<usize>());
        let live = b
            .phones
            .admit(&device_key(&phone), &hello, &link.conn, None);
        assert!(live.is_ok());
        drop(live);
        let after = b
            .phones
            .with(|s| s.live.values().map(Vec::len).sum::<usize>());
        assert_eq!(after, before);
    }

    /// The code on screen is the code that works: a phone that knows its way in does not hide it, and its use does.
    #[tokio::test(flavor = "multi_thread")]
    async fn the_code_on_screen_is_the_code_that_works() {
        let b = bench().await;
        let (one, two) = (local(2, false).await, local(3, false).await);
        let first = b.dial(&one, Some(b.code())).await.unwrap();
        first.conn.close(0u32.into(), b"");
        let shown = b.phones.call("phone.code", &Value::Null).await.unwrap();
        let link = shown["code"]["link"].as_str().unwrap().to_owned();
        b.dial(&one, None).await.unwrap();
        assert_eq!(b.phones.status()["code"]["link"], json!(link));
        let ticket: Ticket = link.split('#').nth(1).unwrap().parse().unwrap();
        b.dial(&two, Some(hex(&ticket.secret))).await.unwrap();
        assert_eq!(b.phones.status()["code"], Value::Null);
    }

    /// A phone that stops taking frames holds a bounded number of bytes, and letting go of one makes room again.
    #[tokio::test]
    async fn a_slow_phone_holds_a_bounded_number_of_bytes() {
        let (phone, mut taken) = Line::new(Session::default());
        assert!(!phone.send("x".repeat(REPLY + 1)).await, "over the limit");
        assert!(phone.send("x".repeat(REPLY)).await);
        let soon = Duration::from_millis(50);
        assert!(timeout(soon, phone.send("y".into())).await.is_err());
        drop(taken.recv().await);
        assert!(timeout(soon, phone.send("y".into())).await.unwrap());
        let waits = phone.send("z".repeat(REPLY));
        let (sent, ()) = tokio::join!(waits, async { drop(taken) });
        assert!(!sent, "a phone that left ends the wait");
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn turning_it_off_ends_every_phone_and_stops_listening() {
        let mut b = bench().await;
        let phone = local(2, false).await;
        let link = b.dial(&phone, Some(b.code())).await.unwrap();
        let mut window = b.joined.recv().await.unwrap();
        let status = b
            .phones
            .call("phone.set", &json!({"on": false}))
            .await
            .unwrap();
        assert_eq!(
            (&status["on"], &status["listening"]),
            (&json!(false), &json!(false))
        );
        assert_eq!(
            status["devices"].as_array().unwrap().len(),
            1,
            "still known"
        );
        link.conn.closed().await;
        assert!(window.rx.recv().await.is_none());
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn another_wire_version_is_told_what_to_do() {
        let b = bench().await;
        let hello = Hello {
            v: VERSION + 1,
            pair: Some(b.code()),
            ..Hello::default()
        };
        let phone = local(2, false).await;
        let why = seq_remote::dial(&phone, b.host.clone(), &hello)
            .await
            .err()
            .unwrap();
        assert!(why.contains("Update Nova"), "{why}");
        assert!(b.phones.status()["devices"].as_array().unwrap().is_empty());
    }

    #[test]
    fn a_damaged_file_pairs_nobody() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("phone.json"), "{\"on\":true,\"devices\":[{").unwrap();
        let (p, _rx) = Phones::new(
            dir.path().join("phone.json"),
            Box::new(String::new),
            Box::new(|| Box::pin(async { Err("unused".into()) })),
            Box::new(|| {}),
        );
        assert_eq!(
            (&p.status()["on"], &p.status()["devices"]),
            (&json!(false), &json!([]))
        );
    }

    /// The list a phone may call holds nothing that reads a secret, changes an account, a setting or a connector, pairs
    /// a device, opens a terminal or stops the host.
    #[test]
    fn a_phone_cannot_reach_settings_accounts_or_pairing() {
        for word in [
            "account", "sign", "setting", "connect", "mcp", "plugin", "skill", "terminal", "phone",
            "device", "host.", "pair", "provider", "env", "key", "install", "update", "file",
            "mode",
        ] {
            let hit = (CALLS.iter()).find(|(c, _)| c.contains(word) && *c != "models");
            assert_eq!(hit, None, "{word}");
        }
        assert!(may("home", &Value::Null), "control");
        assert!(!may("settings", &Value::Null));
    }

    #[test]
    fn a_phone_names_a_thread_and_gives_only_what_the_call_takes() {
        let yes = |m: &str, p: Value| assert!(may(m, &p), "{m} {p}");
        let no = |m: &str, p: Value| assert!(!may(m, &p), "{m} {p}");
        yes("changes", json!({"thread":"4"}));
        no("changes", json!({}));
        no("changes", json!({"thread":""}));
        no("changes", json!({"thread":"4","project":"C:/secret"}));
        no("changes", json!(["4"]));
        no("artifact", json!({"id":3}));

        let old = json!({"thread_id":"4","text":"go","model":"m","effort":"","worktree":false});
        let new = json!({"project":"/p","machine":"local","text":"go","model":"m","effort":"","worktree":true});
        yes("send", old.clone());
        yes("send", new.clone());
        let with = |base: &Value, k: &str, v: Value| {
            let mut p = base.clone();
            p[k] = v;
            p
        };
        for base in [&old, &new] {
            no(
                "send",
                with(base, "permission_mode", json!("bypassPermissions")),
            );
            no("send", with(base, "project_remote", json!("host/path")));
            no("send", with(base, "mentions", json!([{"id": 1}])));
            no("send", with(base, "machine", json!("another")));
        }
        no("send", with(&old, "project", json!("/p")));
        no("send", with(&old, "worktree", json!(true)));
        no("send", with(&old, "thread_id", json!("nonsense")));
        no("send", with(&old, "thread_id", Value::Null));
    }

    #[test]
    fn a_phone_starts_threads_only_in_a_project_of_this_computer() {
        let (_dir, api) = crate::engine::test_api();
        (api.store.lock().unwrap())
            .add_project("p", "Site", "/site")
            .unwrap();
        let session = Session::default();
        let send = |path: &str| {
            session.run(&api, "send", json!({"project":path,"text":"go"}), |_| {
                Ok(json!("5"))
            })
        };
        assert!(send("/etc").unwrap_err().contains("Add that project"));
        assert_eq!(send("/site").unwrap(), "5");
        session.end();
        assert_eq!(
            send("/site").unwrap_err(),
            ELSEWHERE,
            "removed while it waited"
        );
    }

    #[test]
    fn a_phone_reads_a_thread_in_pages_the_link_can_carry() {
        let (_dir, api) = crate::engine::test_api();
        let read = |sizes: &[usize], limit: i64| {
            let messages: Vec<_> = (sizes.iter().enumerate())
                .map(|(id, n)| json!({"id":id,"body":"x".repeat(*n)}))
                .collect();
            let out = Session::default()
                .run(&api, "detail", json!({"thread":"1","limit":limit}), |p| {
                    assert!(p["limit"].as_i64().unwrap() <= PAGE_ROWS + 1);
                    Ok(json!({ "messages": messages }))
                })
                .unwrap();
            let ids: Vec<_> = (out["messages"].as_array().unwrap().iter())
                .map(|m| m["id"].as_u64().unwrap())
                .collect();
            (ids, out["earlier"] == true)
        };
        assert_eq!(read(&[5, 5, 5], 60), (vec![0, 1, 2], false));
        assert_eq!(
            read(&[5, 5, 5], 3),
            (vec![0, 1, 2], false),
            "exactly a page"
        );
        assert_eq!(read(&[5, 5, 5], 2), (vec![1, 2], true));
        let mb = 1024 * 1024;
        assert_eq!(read(&[mb, 3 * mb, mb / 2], 9000), (vec![1, 2], true));
        assert_eq!(
            read(&[5, 5 * mb], 60),
            (vec![1], true),
            "never an empty page"
        );
        assert_eq!(read(&[], 60), (vec![], false));
    }

    #[test]
    fn a_reply_too_long_for_the_link_is_that_calls_error() {
        let phone = Session::default();
        let big = phone.frame(json!({"jsonrpc":"2.0","id":7,"result":"x".repeat(REPLY)}));
        let big: Value = serde_json::from_str(&big).unwrap();
        assert_eq!(big["id"], 7);
        assert!(big["error"]["message"]
            .as_str()
            .unwrap()
            .contains("too long"));
        assert_eq!(phone.frame(json!({"id":7})), r#"{"id":7}"#);
    }

    #[test]
    fn a_phone_is_not_told_the_accounts() {
        let (_dir, api) = crate::engine::test_api();
        let all = json!({"providers":[],"configured":["claude"],"defaults":{},"accounts":[{"label":"work"}]});
        let out = Session::default().run(&api, "models", json!({}), |_| Ok(all));
        assert_eq!(
            out.unwrap(),
            json!({"providers":[],"configured":["claude"],"defaults":{}})
        );
        let limit = |provider: &str, label: &str| {
            json!({"provider":provider,"account_id":"9f","account_label":label,
            "plan":"Pro","windows":[{"id":"w"}],"email":label})
        };
        let all = json!({"summary":{"d7":{"tokens":4},"accounts":[{"label":"me@example.invalid"}]},
            "meters":[{"label":"me@example.invalid"}],
            "limits":[limit("claude", "me@example.invalid"), limit("codex", "me@example.invalid"), limit("claude", "work@example.invalid")]});
        let out = Session::default().run(&api, "usage", json!({}), |_| Ok(all));
        let out = out.unwrap();
        assert!(!out.to_string().contains("example.invalid"), "{out}");
        assert_eq!(out["summary"]["d7"]["tokens"], 4);
        let labels: Vec<_> = (out["limits"].as_array().unwrap().iter())
            .map(|l| l["account_label"].as_str().unwrap())
            .collect();
        assert_eq!(labels, ["Account 1", "", "Account 2"]);
        assert_eq!(out["limits"][1]["windows"][0]["id"], "w");
    }

    #[test]
    fn a_phone_hears_the_open_thread_and_no_terminal_code_or_other_stream() {
        assert!(hears("thread://event", Some(4), &[4]));
        assert!(!hears("thread://event", Some(5), &[4]));
        assert!(!hears("thread://event", None, &[4]));
        assert!(hears("thread://done", None, &[]));
        for topic in [
            "terminal://data",
            "connect://invite",
            "phone://changed",
            "settings://changed",
        ] {
            assert!(!hears(topic, None, &[4]), "{topic}");
        }
    }
}
