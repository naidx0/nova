//! One agent turn in a thread, the way every caller starts one (the chat's `run_agent`, automations, bots, peer
//! prompts): its folder, role and recorded message, the session it runs on, failover, the settle at its end, and the
//! automation runs and worktree calls built on it. Moved from the Tauri shell's lib.rs unchanged but for the shell
//! bits: events go to the Api's `Events`, the provider-switch notice to `Events::provider_switched`.
use crate::{
    context_handoff, control, dm, e, live, project_key, routines, savelog, settlement, teammates,
    Api, R,
};
use seq_clis::detect;
use sequence_core::approval::Mode;
use sequence_core::context_handoff as handoff;
use sequence_core::failover::agent_label;
use sequence_core::store::PromptOrigin;
use sequence_core::store::RunCheckpoint;
use sequence_core::sync::Mutex;
use sequence_core::{AgentEvent, AgentRun, AgentSpec, Store};
use std::path::PathBuf;
use std::sync::Arc;
use tokio::sync::oneshot;

/// Whether Sequence can run this agent in a chat: the predicate the refusal below enforces, shared
/// so a surface that offers a provider reads the same answer (`nova_data::seq_shell::chat_runnable`).
pub use seq_providers::chat_runnable;

/// The mode a pilot's unattended run is judged in: the one the owner set on its profile (full
/// autonomy is Skip), else Ask. An Ask still queues each question for the owner (the hold); it never
/// hangs on a prompt nobody can answer.
pub fn pilot_run_mode(t: &sequence_core::teammates::Teammate) -> Mode {
    if t.pilot.permission == Some(sequence_core::pilots::Permission::FullAutonomy) {
        Mode::Skip
    } else {
        t.approval.unwrap_or(Mode::Ask)
    }
}

/// The mode a direct turn with a Pilot (its DM, or a turn the composer started as it) runs in: full autonomy is Skip,
/// as its team and automation runs are (ticket 1042); any other Pilot keeps the mode the chat gave the turn.
pub fn direct_turn_mode(mode: Mode, mate: Option<&sequence_core::teammates::Teammate>) -> Mode {
    match mate {
        Some(t) if t.pilot.permission == Some(sequence_core::pilots::Permission::FullAutonomy) => {
            Mode::Skip
        }
        _ => mode,
    }
}

/// The mode a chat turn on `agent` runs in: the one picked for that agent on Settings > Agents, else the chat's `mode`;
/// a Pilot on full autonomy is Skip either way ([`direct_turn_mode`]).
pub fn chat_turn_mode(
    store: &Store,
    agent: &str,
    mode: Mode,
    mate: Option<&sequence_core::teammates::Teammate>,
) -> Mode {
    direct_turn_mode(
        crate::agents::saved_mode(store, agent).unwrap_or(mode),
        mate,
    )
}

/// [`chat_turn_mode`] for a turn in `thread_id`, after the access the person gave that thread as they began typing
/// (access is requested when the person starts typing in the chat box): full access runs its
/// turns in Skip, except a read-only Pilot's.
pub fn thread_turn_mode(
    store: &Store,
    thread_id: i64,
    agent: &str,
    mode: Mode,
    mate: Option<&sequence_core::teammates::Teammate>,
) -> Mode {
    let read_only = mate
        .is_some_and(|t| t.pilot.permission == Some(sequence_core::pilots::Permission::ReadOnly));
    if !read_only && store.thread_access(thread_id) == Some(true) {
        return Mode::Skip;
    }
    chat_turn_mode(store, agent, mode, mate)
}

/// The pilot an automation names (`data.pilot`), while it is still one of the person's.
pub fn automation_mate(
    store: &Mutex<Store>,
    data: &serde_json::Value,
) -> Option<sequence_core::teammates::Teammate> {
    let id = sequence_core::legacy::pilot_key(data).as_str()?.trim();
    if id.is_empty() {
        return None;
    }
    store
        .lock()
        .unwrap()
        .teammate(&id.to_lowercase())
        .ok()
        .flatten()
}

/// The turn an automation's run is: unattended, held in the mode its pilot's owner set (Ask for a
/// plain agent runner), recorded as an automation. A pilot runs as itself: its own agent, model
/// and persona, its profile's setup applied like a chat turn's.
pub fn automation_turn(
    thread_id: i64,
    prompt: String,
    agent: String,
    project: Option<String>,
    mate: Option<&sequence_core::teammates::Teammate>,
) -> Turn {
    Turn {
        thread_id,
        prompt,
        agent,
        mode: mate.map_or(Mode::Ask, pilot_run_mode),
        model: None,
        effort: None,
        project,
        unattended: true,
        role: None,
        peer: false,
        device: false,
        teammate: mate.map(|t| t.id.clone()),
        class: seq_usage::RunClass::Automation,
    }
}

/// Start one claimed automation through the normal direct-thread run path. `on_end` and the stored Exit/Error events
/// settle the durable row; heartbeats keep the claim live while approvals or a long agent turn are in progress.
#[allow(clippy::too_many_arguments)]
pub fn start_automation_turn(
    live: Arc<live::Live>,
    run_id: i64,
    title: &str,
    agent: &str,
    prompt: &str,
    project: &str,
    active_worker: routines::ActiveAutomationWorker,
    mate: Option<sequence_core::teammates::Teammate>,
) -> R<()> {
    if prompt.trim().is_empty() {
        active_worker.finish();
        return Err("Automation prompt is empty".into());
    }
    let created_thread = {
        live.store
            .lock()
            .unwrap()
            .create_thread_as(title, agent, None, "automation", Some(project))
    };
    let thread_id = match created_thread {
        Ok(thread_id) => thread_id,
        Err(error) => {
            active_worker.finish();
            return Err(e(error));
        }
    };
    let attached_thread = {
        live.store
            .lock()
            .unwrap()
            .set_automation_thread(run_id, thread_id)
    };
    let attached = match attached_thread {
        Ok(attached) => attached,
        Err(error) => {
            active_worker.finish();
            return Err(error);
        }
    };
    if !attached {
        active_worker.finish();
        return Err("The automation claim expired before its thread was created".into());
    }
    let _ = live.events.send("automation://run", serde_json::json!({"id":run_id,"thread_id":thread_id,"status":"running","title":title,"agent":agent}));
    let live_task = live.clone();
    let title = title.to_string();
    let agent = agent.to_string();
    let prompt = prompt.to_string();
    let project = (!project.is_empty()).then(|| project.to_string());
    crate::rt::spawn(async move {
        let Some(app) = live_task.api() else {
            let result = live_task.store.lock().unwrap().finish_automation_run(
                run_id,
                "failed",
                Some(thread_id),
                "Application state is unavailable",
                routines::now_ms(),
            );
            routines::report_automation_settlement(&live_task, result);
            active_worker.finish();
            return;
        };
        let run_key = app.runs.run_id(thread_id, &agent);
        let exit = Arc::new(Mutex::new(None::<(&'static str, String)>));
        let event_exit = exit.clone();
        let event_live = live_task.clone();
        let emit: Emit = Arc::new(move |event| {
            let mut result = event_exit.lock().unwrap();
            *result = automation_result_after(result.clone(), &event);
            drop(result);
            let _ = event_live.events.send(
                "thread://event",
                serde_json::json!({"thread_id":thread_id,"event":event}),
            );
            true
        });
        let (done_tx, mut done_rx) = tokio::sync::oneshot::channel();
        let end = Box::new(move |_| {
            let _ = done_tx.send(());
        });
        let turn = automation_turn(thread_id, prompt, agent.clone(), project, mate.as_ref());
        let start = start_turn_with_run_id(&app, turn, emit, Some(end), run_key.clone()).await;
        if let Err(error) = start {
            let _ = live_task
                .store
                .lock()
                .unwrap()
                .set_status(thread_id, "failed");
            let result = live_task.store.lock().unwrap().finish_automation_run(
                run_id,
                "failed",
                Some(thread_id),
                &error,
                routines::now_ms(),
            );
            routines::report_automation_settlement(&live_task, result);
            active_worker.finish();
            return;
        }
        let mut heartbeat = tokio::time::interval(std::time::Duration::from_secs(60));
        heartbeat.tick().await;
        let mut heartbeat_failure = None;
        loop {
            tokio::select! {
                _ = heartbeat.tick() => {
                    let heartbeat_result = {
                        live_task.store.lock().unwrap().heartbeat_automation_run(run_id, routines::now_ms())
                    };
                    match heartbeat_result {
                        Ok(true) => {},
                        result => {
                            let error = match result {
                                Ok(false) => "Automation claim is no longer active".to_string(),
                                Err(error) => format!("Could not renew automation claim: {error}"),
                                Ok(true) => unreachable!(),
                            };
                            heartbeat_failure = Some(error.clone());
                            routines::scheduler_error(&live_task, error);
                            let app = live_task.api().expect("the app's state is set before automations start");
                            stop_automation_run_and_wait(&app.runs, &run_key, &mut done_rx).await;
                            break;
                        }
                    }
                }
                _ = &mut done_rx => break,
            }
        }
        let (status, note) =
            automation_terminal_result(heartbeat_failure, exit.lock().unwrap().clone());
        let thread_status = match status {
            "completed" => "done",
            "stopped" => "stopped",
            _ => "failed",
        };
        let _ = live_task
            .store
            .lock()
            .unwrap()
            .set_status(thread_id, thread_status);
        let result = live_task.store.lock().unwrap().finish_automation_run(
            run_id,
            status,
            Some(thread_id),
            &note,
            routines::now_ms(),
        );
        if routines::report_automation_settlement(&live_task, result) {
            let _ = live_task.events.send("automation://run", serde_json::json!({"id":run_id,"thread_id":thread_id,"status":status,"note":note,"title":title,"agent":agent}));
        }
        active_worker.finish();
    });
    Ok(())
}

/// Stop this automation and retain its durable ownership until the turn confirms it has ended.
pub async fn stop_automation_run_and_wait(
    runs: &sequence_core::runs::RunRegistry,
    run_id: &str,
    done: &mut oneshot::Receiver<()>,
) {
    runs.stop_run(run_id);
    let _ = done.await;
}

pub fn automation_terminal_result(
    heartbeat_failure: Option<String>,
    exit: Option<(&'static str, String)>,
) -> (&'static str, String) {
    heartbeat_failure
        .map(|error| ("failed", error))
        .or(exit)
        .unwrap_or((
            "failed",
            "The automation ended without a terminal result".into(),
        ))
}

pub fn automation_result_after(
    current: Option<(&'static str, String)>,
    event: &AgentEvent,
) -> Option<(&'static str, String)> {
    match event {
        AgentEvent::Error { message } => Some(("failed", message.clone())),
        AgentEvent::Exit {
            termination: Some(sequence_core::ExitTermination::Stopped),
            ..
        } => Some(("stopped", "The automation was stopped".into())),
        AgentEvent::Exit { code: Some(0), .. } => {
            if current
                .as_ref()
                .is_some_and(|(status, _)| *status == "failed")
            {
                current
            } else {
                Some(("completed", String::new()))
            }
        }
        AgentEvent::Exit { code: Some(_), .. } => {
            Some(("failed", "The agent exited with an error".into()))
        }
        AgentEvent::Exit {
            code: None,
            termination: Some(sequence_core::ExitTermination::Unexpected),
            ..
        } => Some(("failed", "The agent ended unexpectedly".into())),
        AgentEvent::Exit {
            code: None,
            termination: None,
            ..
        } => {
            if current
                .as_ref()
                .is_some_and(|(status, _)| *status == "failed")
            {
                current
            } else {
                Some(("stopped", "The automation was stopped".into()))
            }
        }
        _ => current,
    }
}

/// Who a turn reads memory as (UI wave 2 slice 15): the folder it runs in (else its thread's) and its chat, so it gets
/// that project's notes, that chat's and the person's global notes, never another workspace's. A thread the store cannot
/// read reads as the folder alone, which gives fewer notes, never more.
pub fn turn_reader(
    s: &sequence_core::Store,
    thread_id: i64,
    folder: Option<&str>,
) -> sequence_core::store::MemoryTags {
    let mut reader = s.memory_tags_for_thread(thread_id).unwrap_or_default();
    if let Some(f) = folder.filter(|f| !f.is_empty()) {
        reader.project = Some(f.to_string());
    }
    reader
}

/// Remember which notes a turn was given. A failure is logged and the turn goes on: the user message is already
/// stored, and aborting here would leave the thread "running" with nothing started. Returns whether it was stored.
pub fn record_recall_best_effort(
    s: &sequence_core::Store,
    thread_id: i64,
    rows: &[(i64, &str, bool)],
) -> bool {
    match s.record_mem_recall(thread_id, rows) {
        Ok(()) => true,
        Err(err) => {
            eprintln!("[run] could not record the notes given to thread {thread_id}: {err}");
            false
        }
    }
}

/// `seqd` ships next to this binary; it serves the MCP approval tool for Claude.
pub fn seqd_path() -> String {
    let exe = std::env::current_exe().unwrap_or_default();
    exe.with_file_name(format!("seqd{}", std::env::consts::EXE_SUFFIX))
        .to_string_lossy()
        .into_owned()
}

/// The fake agent (tests/fixtures/fake-agent), for development and tests without accounts. It is reachable only in a
/// debug build, or when SEQUENCE_FAKE_AGENT is set on purpose: `1` for the fixture, any other non-empty value other
/// than `0` is the path of a fake to run. A release build with no CLI gets `None` and tells the person to install or
/// sign in; it must never run a file from the build machine's source tree and show its canned chat as an agent.
pub fn fake_agent_for(env: Option<&str>, debug_build: bool) -> Option<PathBuf> {
    let fixture = || {
        PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../../tests/fixtures/fake-agent")
            .with_extension(if cfg!(windows) { "cmd" } else { "" })
    };
    match env.map(str::trim) {
        Some("0") => None,
        Some("1") => Some(fixture()),
        Some(path) if !path.is_empty() => Some(PathBuf::from(path)),
        _ => debug_build.then(fixture),
    }
}

/// The line a turn ends with when its vendor CLI is not on this computer: "Claude Code is not connected: connect it in
/// Settings > Providers". `None` for an agent the registry does not know (an ACP agent, a test fake).
pub fn not_connected(agent: &str) -> Option<String> {
    sequence_core::providers::registry()
        .provider(agent)
        .map(|p| {
            format!(
                "{} is not connected: connect it in Settings > Providers",
                p.name
            )
        })
}

pub fn fake_agent() -> Option<PathBuf> {
    fake_agent_for(
        std::env::var("SEQUENCE_FAKE_AGENT").ok().as_deref(),
        cfg!(debug_assertions),
    )
}

/// What the chat says when a turn has no project folder: the UI asks the person to pick one before it sends.
pub const NO_PROJECT: &str =
    "This chat has no project folder. Pick the folder the agent should work in, then send again.";

/// The folder a turn runs in: the one the chat names, else the one its thread was created in. A chat with neither is
/// refused: the agent never starts in the app's own folder (in a release build, the install folder), where Codex had no
/// project to write to. An unattended run (an automation) keeps the working directory, as before.
pub fn turn_folder(
    given: Option<String>,
    stored: Option<String>,
    unattended: bool,
) -> R<Option<String>> {
    let folder = given
        .filter(|p| !p.trim().is_empty())
        .or_else(|| stored.filter(|p| !p.trim().is_empty()));
    if folder.is_none() && !unattended {
        return Err(NO_PROJECT.into());
    }
    Ok(folder)
}

/// The brief of the role the agent has in this chat (`sequence_core::group::ROLES`); none for no role or "Auto". A name
/// that is not a preset is refused, so a typo never runs an agent without the role it was given.
pub fn turn_role(role: Option<&str>) -> R<Option<&'static str>> {
    match role
        .map(str::trim)
        .filter(|r| !r.is_empty() && !r.eq_ignore_ascii_case("auto"))
    {
        Some(r) => sequence_core::group::role_brief(r)
            .map(Some)
            .ok_or_else(|| format!("Unknown role {r}")),
        None => Ok(None),
    }
}

/// Store the person's message of a turn. A turn that runs on another agent than the thread's own (the person named it with
/// "@" in the chat) is followed by a `who` marker (`{"type":"who","agent":...}`), so a reopened chat shows which agent
/// answered each turn instead of guessing from the text.
#[cfg(test)]
pub fn record_turn(
    s: &Store,
    thread_id: i64,
    agent: &str,
    prompt: &str,
) -> sequence_core::store::Result<()> {
    record_turn_inner(s, thread_id, agent, prompt, None, PromptOrigin::Other(None)).map(|_| ())
}

pub fn record_turn_for_run(
    s: &Store,
    thread_id: i64,
    agent: &str,
    prompt: &str,
    run_id: &str,
) -> sequence_core::store::Result<()> {
    record_turn_inner(
        s,
        thread_id,
        agent,
        prompt,
        Some(run_id),
        PromptOrigin::Other(None),
    )
    .map(|_| ())
}

fn record_turn_inner(
    s: &Store,
    thread_id: i64,
    agent: &str,
    prompt: &str,
    run_id: Option<&str>,
    source: PromptOrigin<'_>,
) -> sequence_core::store::Result<i64> {
    let lead = s.thread(thread_id)?.map(|t| t.agent);
    let id = match run_id {
        Some(run_id) => s.add_run_message_from(run_id, thread_id, "user", "text", prompt, source),
        None => s.add_message_by(thread_id, "user", "text", prompt, source.author()),
    }?;
    // A new turn supersedes a resume the last one scheduled: its prompt, not that one's, would be
    // what a late tick would send (114).
    let _ = s.turn_resume_at(thread_id, None);
    if lead.is_some_and(|l| l != agent) {
        let who = serde_json::json!({ "type": "who", "agent": agent }).to_string();
        s.add_message(thread_id, "agent", "who", &who)?;
    }
    Ok(id)
}

/// One agent turn in a thread: the UI's (`run_agent`, its events to the page's Channel) or a peer prompt's (its
/// events to the peer glue, which streams them to the chat's other machines). Same checks, same harness context,
/// same approvals hub and usage recording either way.
pub struct Turn {
    pub thread_id: i64,
    pub prompt: String,
    pub agent: String,
    pub mode: Mode,
    pub model: Option<String>,
    pub effort: Option<String>,
    pub project: Option<String>,
    pub unattended: bool,
    pub role: Option<String>,
    /// Someone else's prompt in a peer chat, on this person's plan: judged by `mode` only (the chat's mode switch and
    /// "Always allow" rules never answer for this person; `ApprovalHub::set_run_peer`).
    pub peer: bool,
    /// With `peer`: the prompt came from the person's own paired computer in the link's chat, so the run gets the
    /// Device seat — a peer's limits, but computer use asks that computer instead of being refused
    /// (`ApprovalHub::set_run_device`).
    pub device: bool,
    /// An AI teammate the person talks to directly ("@juniper ..." in the chat, wave 43): the turn is that teammate's, in
    /// this chat (not a side thread), on its own agent, model and effort, with its persona and its own memory, and the lead
    /// is not involved. `None`: the chat's agent (or the one named with "@").
    pub teammate: Option<String>,
    /// What kind of run this is, recorded with its usage (ticket 32): a person's chat turn, a bot's one chat, an
    /// automation. Whoever builds the turn says; there is no default, so a new kind of turn cannot go unclassified.
    pub class: seq_usage::RunClass,
}

/// How an unattended turn is judged. A bot's run is on the permission ladder: `mode` Ask reads, Auto edits inside the run's
/// folder (its worktree), and whatever it would still ask is refused at once and named on its result card. A walk-away
/// brief (Leave this) is held in its own mode. Any other unattended run (an automation) is held in the mode its starter
/// gave the turn: what that mode still asks waits for the owner up to the hold, then is denied, so it never hangs.
pub fn judge_unattended(
    hub: &sequence_core::approval::ApprovalHub,
    run_id: &str,
    class: seq_usage::RunClass,
    mode: Mode,
    hold_ms: u64,
) {
    match class {
        seq_usage::RunClass::Bot => hub.set_run_declining(run_id, mode),
        _ => hub.set_run_held_with_mode(run_id, hold_ms, mode),
    }
}

/// Where a turn's events go; `false` stops sending them (the page went away).
pub type Emit = Arc<dyn Fn(AgentEvent) -> bool + Send + Sync>;

/// The reason reads as a lost sign-in, by the words a provider's own error uses for it.
fn auth_reason(lower: &str) -> bool {
    [
        "401",
        "unauthorized",
        "authentication",
        "not logged in",
        "invalid api key",
        "sign in",
    ]
    .iter()
    .any(|w| lower.contains(w))
}

/// The plain sentence of a lost sign-in: "Codex is signed out." The error card shows it beside its Sign in; the chat's
/// worded failure adds where to fix it.
pub fn signed_out_line(agent: &str) -> String {
    format!("{} is signed out.", agent_label(agent))
}

/// The agent a turn's failure says is signed out: the one its worded line names ([`start_failure`], [`auth_error`]),
/// else `agent` when the provider's own words read as a lost sign-in. `None` for every other failure. The one place a
/// chat, a side thread and the error card tell a lost sign-in.
pub fn signed_out(agent: &str, message: &str) -> Option<String> {
    if !auth_reason(&message.to_lowercase()) {
        return None;
    }
    let first = message.lines().next().unwrap_or_default();
    let named = sequence_core::detect::KNOWN
        .iter()
        .map(|(k, _, _)| k.to_string())
        .chain(
            sequence_core::providers::registry()
                .providers
                .iter()
                .map(|p| p.id.clone()),
        )
        .find(|k| first.starts_with(&signed_out_line(k)));
    named.or_else(|| (!agent.is_empty()).then(|| agent.to_string()))
}

/// A turn's mid-run error that is really a lost sign-in, worded exactly like the same failure at start
/// ([`start_failure`]'s first line, the provider's text kept underneath). `None` for every other error,
/// and for one already worded (a re-delivered event is not wrapped twice).
pub(crate) fn auth_error(agent: &str, message: &str) -> Option<String> {
    if !auth_reason(&message.to_lowercase()) || message.contains("Connect it in Settings") {
        return None;
    }
    Some(start_failure(agent, message))
}

/// A run's start failure, worded for the chat: the first line is the plain one the error card shows;
/// the raw provider error stays on the second line, in the tooltip and the run's evidence (no
/// extra copy in the error).
pub fn start_failure(agent: &str, reason: &str) -> String {
    // A refused folder (issue 1169) is not the agent's failure: its one sentence is the whole message.
    if reason == sequence_core::runfolder::REFUSED {
        return reason.into();
    }
    let signed_out = signed_out_line(agent);
    let agent = agent_label(agent);
    let lower = reason.to_lowercase();
    let plain = if auth_reason(&lower) {
        format!("{signed_out} Connect it in Settings.")
    } else if lower.starts_with("spawn failed")
        && (lower.contains("os error 2") || lower.contains("no such file"))
    {
        format!("{agent} is not installed.")
    } else if lower.starts_with("timed out waiting for") {
        format!("{agent} did not answer in time.")
    } else if lower.starts_with("spawn failed")
        || lower.starts_with("protocol")
        || lower == "session closed"
    {
        format!("{agent} stopped before it could answer.")
    } else {
        format!("{agent} could not start.")
    };
    format!("{plain}\n{reason}")
}

/// `emit`, plus the shell's notice of a provider switch (an OS notice while its window is not focused).
pub fn switch_notice(emit: Emit, events: Arc<dyn crate::Events>, thread_id: i64) -> Emit {
    Arc::new(move |ev| {
        if let AgentEvent::ProviderSwitch { from, to, reason } = &ev {
            events.provider_switched(thread_id, from, to, reason);
        }
        emit(ev)
    })
}

fn local_checkpoint(s: &Store, id: i64) -> R<Option<(RunCheckpoint, bool)>> {
    let Some(t) = s.thread(id).map_err(e)? else {
        return Ok(None);
    };
    if t.archived
        || t.parent_id.is_some()
        || !matches!(t.kind.as_str(), "chat" | "project")
        || s.thread_owner(id)?.is_some()
        || s.kv(&crate::peers::devices::run_on_key(id))
            .map_err(e)?
            .is_some_and(|k| !k.trim().is_empty())
        || !sequence_core::settings::local_runs(s)
        || !s.queue_list(id).map_err(|e| e.message)?.is_empty()
    {
        return Ok(None);
    }
    let live = match t.status.as_str() {
        "running" | "waiting" | "queued" => true,
        "failed" | "stopped" => false,
        _ => return Ok(None),
    };
    Ok(s.run_checkpoint(id).map_err(e)?.map(|c| (c, live)))
}

fn handoff_budget(
    side: &handoff::Side,
    recall: &sequence_core::recall::TurnRecall,
    goal: Option<&str>,
    prompt: &str,
) -> usize {
    let message = handoff::with_message(&format!("{}{prompt}", goal.unwrap_or_default()));
    let needs = sequence_core::context::estimate_tokens(&recall.block(None).0)
        + sequence_core::context::estimate_tokens(&message);
    handoff::budget(handoff::window_for(&side.agent, Some(&side.model)), needs)
}

pub(crate) struct Continuation {
    checkpoint: RunCheckpoint,
    account: String,
    stop: oneshot::Receiver<()>,
}

impl Api {
    fn check_continuation(&self, s: &Store, id: i64, run: &str, agent: &str) -> R<()> {
        if sequence_core::asks::waiting(s, &self.hub)
            .map_err(e)?
            .iter()
            .any(|q| q.thread == Some(id))
            || s.held_pending()
                .map_err(e)?
                .iter()
                .any(|q| q.thread_id == Some(id))
        {
            return Err("Answer the pending question or approval before continuing.".into());
        }
        let mode = live::thread_mode(s, id, agent)?;
        if self.hub.run_read_only(run) && !matches!(mode.as_deref(), Some("plan" | "read-only")) {
            return Err("Choose a read-only mode before continuing.".into());
        }
        Ok(())
    }

    /// Only the selection and an optimistic concurrency check leave the engine.
    pub fn continuation_pick(&self, id: i64) -> R<Option<serde_json::Value>> {
        let s = self.store.lock().map_err(e)?;
        Ok(local_checkpoint(&s, id)?.map(|(c, _)| {
            serde_json::json!({
                "prompt": c.prompt, "agent": c.side.agent,
                "model": c.side.model, "effort": c.side.effort
            })
        }))
    }

    pub async fn thread_hotswap(&self, id: i64, prompt: i64, to: handoff::Side) -> R<()> {
        let live = live_of(self)?;
        let mut reservation = self.runs.reserve_start(id)?;
        let run_id = self.runs.run_id(id, &to.agent);
        let stop = reservation.watch(&run_id);
        let (c, running) = {
            let s = self.store.lock().map_err(e)?;
            let pair = local_checkpoint(&s, id)?
                .filter(|(c, _)| c.prompt == prompt)
                .ok_or("This run is no longer available to continue here.")?;
            self.check_continuation(&s, id, &pair.0.run, &to.agent)?;
            if let Some(why) = sequence_core::workspace_rules::agent_barred(&s, id, &to.agent) {
                return Err(why);
            }
            pair
        };
        let models = Api::models_for(Some(&live));
        let model = models
            .provider(&to.agent)
            .and_then(|p| p.model(&to.model))
            .ok_or("Choose an available model for this provider.")?;
        if to
            .effort
            .as_ref()
            .is_some_and(|effort| !model.efforts.contains(effort))
            || sequence_core::providers::agent_for(&to.agent, Some(&to.model)) != to.agent
        {
            return Err("Choose an available model and effort.".into());
        }
        let (project, work) = {
            let s = self.store.lock().map_err(e)?;
            let project = s
                .thread(id)
                .map_err(e)?
                .and_then(|t| t.project)
                .ok_or(NO_PROJECT)?;
            let work = s
                .thread_worktree(id)
                .map_err(e)?
                .map_or_else(|| project.clone(), |v| v.0);
            (project, work)
        };
        if std::fs::canonicalize(project).map_err(e)? != std::path::Path::new(&c.project)
            || std::fs::canonicalize(work).map_err(e)? != std::path::Path::new(&c.work)
        {
            return Err("The original workspace is no longer available.".into());
        }
        let account = live.continuation_account(id, &to.agent)?;
        let preview = self.handoff_preview(id, &to.agent, Some(&to.model), to.effort.as_deref())?;
        if running {
            let drain = {
                // Account probes may take time. Recheck the pin and queue before signalling the run.
                let s = self.store.lock().map_err(e)?;
                if !local_checkpoint(&s, id)?
                    .is_some_and(|(saved, busy)| busy && saved.run == c.run)
                {
                    return Err("The run changed before it could stop.".into());
                }
                let from = match preview {
                    context_handoff::Preview::Handoff { from, .. } => from,
                    _ => vec![c.side.clone()],
                };
                let recall = s.mem_recall_turn(handoff::CONTINUE, 24_000, id, Some(&c.project))?;
                let budget =
                    handoff_budget(&to, &recall, s.goal_note(id).as_deref(), handoff::CONTINUE);
                let turns = s.handoff_turns(id, 0, i64::MAX).map_err(e)?;
                handoff::build_checkpoint(&turns, &from, budget)
                    .ok_or_else(|| context_handoff::too_small(&to.agent))?;
                self.check_continuation(&s, id, &c.run, &to.agent)?;
                self.runs
                    .stop_and_drain(&c.run)
                    .ok_or("This run is already stopping.")?
            };
            live.stop_delegated(id, false)?;
            tokio::time::timeout(std::time::Duration::from_secs(30), drain)
                .await
                .map_err(|_| "The previous run is still stopping.")?
                .map_err(e)?;
        }
        let (c, retry) = {
            let s = self.store.lock().map_err(e)?;
            let (saved, _) = local_checkpoint(&s, id)?
                .filter(|(saved, busy)| !busy && saved.run == c.run)
                .ok_or("The run has changed. Check the thread before continuing.")?;
            (saved, s.turn_retry(id).map_err(|e| e.message)?)
        };
        let events = self.events.clone();
        let emit: Emit = Arc::new(move |event| {
            let _ = events.send(
                "thread://event",
                serde_json::json!({"thread_id":id,"event":event}),
            );
            true
        });
        let turn = Turn {
            thread_id: id,
            prompt: handoff::CONTINUE.into(),
            agent: to.agent,
            mode: Mode::Ask,
            model: Some(to.model),
            effort: to.effort,
            project: Some(c.project.clone()),
            unattended: false,
            role: None,
            peer: false,
            device: false,
            teammate: None,
            class: seq_usage::RunClass::ChatTurn,
        };
        start_checked_turn(
            self,
            turn,
            emit,
            None,
            Some(run_id),
            PromptOrigin::Composer(&retry.mentions),
            None,
            None,
            None,
            Some(Continuation {
                checkpoint: c,
                account,
                stop,
            }),
            false,
            None,
            None,
        )
        .await?;
        reservation.launched();
        Ok(())
    }
}

pub async fn start_turn(
    app: &Api,
    t: Turn,
    emit: Emit,
    on_end: Option<Box<dyn FnOnce(Option<seq_providers::failover::Outcome>) + Send>>,
) -> R<()> {
    start_turn_inner(app, t, emit, on_end, None, None, None).await
}

/// `start_turn` that stamps `who` on the stored prompt message (J1: a session prompt keeps who asked).
pub async fn start_turn_by(
    app: &Api,
    t: Turn,
    who: &str,
    emit: Emit,
    on_end: Option<Box<dyn FnOnce(Option<seq_providers::failover::Outcome>) + Send>>,
) -> R<()> {
    start_turn_inner(app, t, emit, on_end, None, Some(who), None).await
}

/// [`start_turn_by`] for a turn the app sends on a run's behalf (a lead's wake): it keeps `origin`, that run's seat and
/// limits ([`sequence_core::approval::Origin`]), carried with the turn itself.
pub async fn start_turn_from(
    app: &Api,
    t: Turn,
    who: &str,
    emit: Emit,
    origin: Option<sequence_core::approval::Origin>,
) -> R<()> {
    start_turn_inner(app, t, emit, None, None, Some(who), origin).await
}

pub async fn finalize_open_failure(
    store: Arc<Mutex<Store>>,
    thread_id: i64,
    run_id: &str,
    agent: &str,
    project: Option<String>,
    reason: &str,
    emit: &Emit,
) -> (String, settlement::SettlementNotice) {
    let mut failure = start_failure(agent, reason);
    let day = format!(
        "d{}",
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_secs() / 86_400)
            .unwrap_or(0)
    );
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
        if let Err(error) = store
            .lock()
            .unwrap()
            .record_run_event_id(run_id, thread_id, agent, &day, &event)
        {
            failure.push_str(&format!("; failure evidence could not be saved: {error}"));
        }
        let _ = emit(event);
    }
    if let Err(error) = store.lock().unwrap().set_status(thread_id, "failed") {
        failure.push_str(&format!("; failed status could not be saved: {error}"));
    }
    let outcome = seq_providers::failover::Outcome::Failed(failure.clone());
    let notice = settlement::settle(store, thread_id, run_id, project, &outcome).await;
    if let Some(error) = &notice.persistence_error {
        failure.push_str(&format!("; failure settlement could not be saved: {error}"));
    }
    (failure, notice)
}

/// Start a turn with an identity allocated by its caller. Automations use this so their heartbeat
/// monitor and the process registry refer to the same run.
pub async fn start_turn_with_run_id(
    app: &Api,
    t: Turn,
    emit: Emit,
    on_end: Option<Box<dyn FnOnce(Option<seq_providers::failover::Outcome>) + Send>>,
    run_id: String,
) -> R<()> {
    start_turn_inner(app, t, emit, on_end, Some(run_id), None, None).await
}

/// Why a friend's lead's wake turn whose folder is not known does not run.
pub const FRIEND_FOLDER_UNKNOWN: &str =
    "A friend's thread could not go on: its folder is not known.";

/// Why a friend's prompt in a thread pinned to one of the person's linked computers does not run.
pub const FRIEND_STAYS_HERE: &str =
    "This thread runs on another of its owner's computers, which takes no friend's messages.";

pub async fn start_turn_inner(
    app: &Api,
    t: Turn,
    emit: Emit,
    on_end: Option<Box<dyn FnOnce(Option<seq_providers::failover::Outcome>) + Send>>,
    supplied_run_id: Option<String>,
    who: Option<&str>,
    origin: Option<sequence_core::approval::Origin>,
) -> R<()> {
    start_bound_turn(
        app,
        t,
        emit,
        on_end,
        supplied_run_id,
        PromptOrigin::Other(who),
        origin,
        None,
        None,
    )
    .await
}

#[allow(clippy::too_many_arguments)]
pub(crate) async fn start_bound_turn(
    app: &Api,
    t: Turn,
    emit: Emit,
    on_end: Option<Box<dyn FnOnce(Option<seq_providers::failover::Outcome>) + Send>>,
    supplied_run_id: Option<String>,
    source: PromptOrigin<'_>,
    origin: Option<sequence_core::approval::Origin>,
    remote: Option<&crate::peers::machine::RunRequest>,
    picked: Option<dm::Picked>,
) -> R<()> {
    start_checked_turn(
        app,
        t,
        emit,
        on_end,
        supplied_run_id,
        source,
        origin,
        remote,
        picked,
        None,
        false,
        None,
        None,
    )
    .await
}

/// A desktop queue claim owns its stop handle until the turn takes it over.
pub(crate) struct ClaimedTurn<'a> {
    pub run_id: String,
    pub stop: oneshot::Receiver<()>,
    pub reservation: &'a mut sequence_core::runs::StartReservation,
}

#[allow(clippy::too_many_arguments)]
pub(crate) async fn start_checked_turn(
    app: &Api,
    t: Turn,
    emit: Emit,
    on_end: Option<Box<dyn FnOnce(Option<seq_providers::failover::Outcome>) + Send>>,
    supplied_run_id: Option<String>,
    source: PromptOrigin<'_>,
    origin: Option<sequence_core::approval::Origin>,
    remote: Option<&crate::peers::machine::RunRequest>,
    picked: Option<dm::Picked>,
    mut launch: Option<Continuation>,
    direct: bool,
    claim: Option<ClaimedTurn<'_>>,
    timed_reply: Option<String>,
) -> R<()> {
    let turn_started = seq_accounts::now_ms();
    let who = source.author();
    let resume = launch.as_ref().map(|c| &c.checkpoint);
    let Turn {
        thread_id,
        prompt,
        agent,
        mode,
        model,
        effort,
        project,
        unattended,
        role,
        peer,
        device,
        teammate,
        class,
    } = t;
    // Keep the original room across provider and settlement waits, even if its number is reused.
    let app_key = live::app_url_key(&*app.store.lock().map_err(e)?, thread_id);
    // A turn of this thread that already reads as ended may still be writing what this one reads: the seat a failover
    // moved the thread to, the warm session it parks.
    if let Some(lv) = app.live.get() {
        lv.after_ended_turns(thread_id).await;
    }
    // A turn the app sends on a run's behalf (a lead's wake) keeps that run ([`sequence_core::approval::Origin`]), carried
    // with the turn: a friend's is a friend's run in the friend's folder, never the owner's held seat. A wake with no
    // record of its run is held to the floor.
    let origin = origin.or_else(|| {
        (who == Some(live::LEAD_WAKE_WHO)).then(sequence_core::approval::Origin::unknown)
    });
    let (peer, device, unattended, project) = match &origin {
        Some(o) if o.friend => {
            let Some(root) = &o.root else {
                return Err(FRIEND_FOLDER_UNKNOWN.into());
            };
            (
                true,
                false,
                false,
                Some(root.to_string_lossy().into_owned()),
            )
        }
        _ => (peer, device, unattended, project),
    };
    // Any turn but a team-checks fix turn starts the run of fix turns again (check_fix.rs).
    if who != Some(crate::check_fix::WHO) {
        let s = app.store.lock().unwrap();
        let k = crate::check_fix::key(thread_id);
        if s.kv(&k).ok().flatten().is_some_and(|v| v != "0") {
            let _ = s.set_kv(&k, "0");
        }
    }
    // Run here (679): a turn on a chat the sidebar lists honors the chat's pin whichever door started it —
    // a linked computer's Pilot takes it, a pin that outlived its Pilot refuses — never a quiet local
    // run. `run_agent` resolves the route first; this is the same door for every other path (the Leave this
    // plan and build turns, and any door to come). Threads a pin cannot reach (member, automation, side and
    // child threads) are not listed, so this never touches them.
    let listed = {
        let s = app.store.lock().unwrap();
        let thread = s.thread(thread_id).map_err(e)?;
        if let Some(t) = &thread {
            sequence_core::sessions::check_local_resume(&s, t).map_err(|e| e.message)?;
        }
        thread.is_some_and(|t| {
            t.parent_id.is_none() && !t.archived && matches!(t.kind.as_str(), "chat" | "project")
        })
    };
    if listed {
        match app.run_route(thread_id) {
            route
                if (resume.is_some()
                    || timed_reply.is_some()
                    || remote.and_then(|r| r.continuation()).is_some())
                    && !matches!(route, crate::peers::devices::RunRoute::Local) =>
            {
                return Err("Continue this run on its own computer.".into());
            }
            // A linked computer takes what it is sent as the person's own (the Device seat, full auto), and an older one
            // cannot be told otherwise: a friend's prompt never goes there.
            crate::peers::devices::RunRoute::Machine(_)
            | crate::peers::devices::RunRoute::Device(_)
                if peer && !device =>
            {
                let _ = (app.store.lock().unwrap_or_else(|e| e.into_inner())).add_message(
                    thread_id,
                    "agent",
                    "error",
                    FRIEND_STAYS_HERE,
                );
                return Err(FRIEND_STAYS_HERE.into());
            }
            crate::peers::devices::RunRoute::Machine(d) => {
                let live = app
                    .live
                    .get()
                    .ok_or("Peer chats are not running on this computer.")?;
                let pick = crate::peers::devices::DevicePick {
                    provider: agent,
                    model,
                    effort,
                };
                crate::peers::commands::ask_machine(
                    live,
                    thread_id,
                    &d,
                    &dm::with_picks(&prompt, picked.as_ref()),
                    mode,
                    pick,
                    None,
                )?;
                return Ok(());
            }
            crate::peers::devices::RunRoute::Device(t) => {
                let live = app
                    .live
                    .get()
                    .cloned()
                    .ok_or("Peer chats are not running on this computer.")?;
                let mode = crate::live::setup_mode(mode, t.approval);
                crate::peers::commands::ask_device(
                    &live,
                    thread_id,
                    &t,
                    &dm::with_picks(&prompt, picked.as_ref()),
                    mode,
                )?;
                return Ok(());
            }
            crate::peers::devices::RunRoute::Unlinked => {
                return Err("That computer is unlinked.".into());
            }
            crate::peers::devices::RunRoute::Elsewhere(name) => {
                return Err(crate::peers::devices::runs_elsewhere(&name));
            }
            crate::peers::devices::RunRoute::Local => {}
        }
    }
    // Settings, Devices, "This computer" off (T3 Code's local environment switch): nothing runs on this machine. A chat
    // pinned to a linked computer went there above, so only the turns that would start here are refused.
    {
        let s = app.store.lock().unwrap();
        if !sequence_core::settings::local_runs(&s) {
            let why = sequence_core::settings::LOCAL_RUNS_OFF.to_string();
            let _ = s.add_message(thread_id, "agent", "error", &why);
            return Err(why);
        }
    }
    // A teammate's direct message (UI wave 2 slice 10): every turn there is that teammate's own and read-only (judged in Ask,
    // and its harness lists only `workspace`), whatever the composer sent.
    let dm_mate = dm::teammate_of(&app.store.lock().unwrap(), thread_id);
    if picked.is_some() && (dm_mate.is_none() || dm_mate != teammate) {
        // The one other destination for a snapshot is the first run bound to this Pilot's DM.
        let s = app.store.lock().map_err(e)?;
        let bound = teammate
            .as_ref()
            .zip(supplied_run_id.as_ref())
            .is_some_and(|(id, run)| {
                let Some(dm) = dm::dm_thread(&s, id) else {
                    return false;
                };
                dm_mate.is_none()
                    && dm::teammate_of(&s, dm).as_ref() == Some(id)
                    && s.thread_teammate(thread_id)
                        .is_some_and(|mate| mate.id == *id)
                    && s.kv(&format!("pilot_task.pending.{thread_id}"))
                        .ok()
                        .flatten()
                        == Some(format!("{dm}:{run}"))
            });
        if !bound {
            return Err("Choose the Pilot's own conversation.".into());
        }
    }
    let (teammate, mode) = match &dm_mate {
        Some(m) => (Some(m.clone()), Mode::Ask),
        None => (teammate, mode),
    };
    // Resolve a linked reply after the previous turn settles. The controller's catalogue and
    // the model field of an older signed envelope have no say over the owner's session.
    let reply = remote.and_then(|req| req.continuation());
    let (model, effort) = if let Some(env) = reply {
        let reg = Api::models_for(app.live.get().map(Arc::as_ref));
        let s = app.store.lock().map_err(e)?;
        let requested = env
            .model
            .strip_prefix("@thread:")
            .map(|m| (m, env.effort.clone()));
        let pick = crate::v2_bridge::defaults::reply_pick(&s, &reg, thread_id, &agent, requested)?;
        (Some(pick.model), pick.effort)
    } else {
        (model, effort)
    };
    // A direct teammate turn runs on the teammate's own agent, model and effort, whatever the composer showed.
    let mate = match teammate.as_deref().map(str::trim).filter(|m| !m.is_empty()) {
        Some(id) => {
            let reg = Api::run_models_for(app.live.get().map(Arc::as_ref));
            Some(teammates::direct_turn_with(
                &app.store.lock().unwrap(),
                id,
                Some(thread_id),
                &reg,
            )?)
        }
        None => None,
    };
    let (agent, model, effort, role) = match &mate {
        Some((t, run)) => (t.agent.clone(), run.model.clone(), run.effort.clone(), None),
        None => (
            sequence_core::providers::agent_for(&agent, model.as_deref()),
            model,
            effort,
            role,
        ),
    };
    // A reply typed in a side thread runs on the model the lead started it on, not the composer's default (wave 61).
    let (model, effort) = if mate.is_none() {
        sequence_core::team::reply_model(&app.store.lock().unwrap(), thread_id, model, effort)
    } else {
        (model, effort)
    };
    // A turn nobody passed a model to (an automation, PR watch, Leave, a resume) runs the thread's default-model order,
    // the model its label names. A Pilot's has its own order, a side thread its lead's (above), a peer's its runner's.
    let (model, effort) = match model {
        None if mate.is_none() && !peer => {
            let s = app.store.lock().map_err(|e| e.to_string())?;
            let top = (s.thread(thread_id).ok().flatten()).is_some_and(|t| t.parent_id.is_none());
            match top.then(|| sequence_core::groupchat::thread_default(&s, thread_id, &agent)) {
                Some(Some(m)) => (Some(m.model), effort.or(m.effort)),
                _ => (None, effort),
            }
        }
        model => (model, effort),
    };
    let mate = mate.map(|(t, _)| t);
    // #1042: a Pilot's run (DM, @-mention, aside, Home ticket, automation) at or over its spend limit starts nothing; the
    // thread says why and the caller gets the same line. A reply typed in a Pilot's side thread runs as that Pilot
    // (`apply_thread_setup` below finds it by the thread's marker), so it is checked too.
    let pilot_thread = {
        let data = app.live.get().map(|l| l.data.clone());
        let s = app.store.lock().unwrap();
        let pilot = match &mate {
            Some(t) => Some(t.id.clone()),
            None => teammates::of_thread(&s, thread_id).map(|t| t.id),
        };
        if let Some(Err(why)) = pilot
            .as_deref()
            .map(|id| crate::home::pilot_cap(&s, data.as_deref(), id))
        {
            let _ = s.add_message(thread_id, "agent", "error", &why);
            return Err(why);
        }
        dm_mate.is_some() || (mate.is_none() && pilot.is_some())
    };
    // A workspace policy that bars this agent, or a workspace or policy that cannot be read, refuses the turn before
    // anything is stored or started (lane p7); the same record pins the run's ceiling once it has a run id.
    let barred =
        sequence_core::workspace_rules::agent_barred(&app.store.lock().unwrap(), thread_id, &agent);
    if let Some(why) = barred {
        let _ = app
            .store
            .lock()
            .unwrap()
            .add_message(thread_id, "agent", "error", &why);
        return Err(why);
    }
    // Routing and the Pilot's own pick have now resolved the provider that would run here.
    if let Some(live) = app.live.get() {
        live.require_provider(&agent)?;
    }
    // A queued turn that carries its own mode (a lead's wake) runs in it, whatever the queue was sent with.
    let mode = {
        let s = app.store.lock().unwrap();
        s.take_next_mode(thread_id)
            .unwrap_or_else(|| thread_turn_mode(&s, thread_id, &agent, mode, mate.as_ref()))
    };
    let brief = turn_role(role.as_deref())?;
    // The CLIs the live app was told about (tests name fakes there), else the ones on this computer.
    let found = app.live.get().map_or_else(detect, |lv| lv.detected());
    // The selected model's CLI that is not on this computer stops the turn with one plain line before anything is
    // stored or started (T50): never another CLI, never the development fake in the live app.
    if app.live.get().is_some() && !found.iter().any(|d| d.kind == agent) {
        if let Some(line) = not_connected(&agent) {
            return Err(line);
        }
    }
    // An agent whose CLI is here but that Sequence cannot start in a chat is refused, never run as something else.
    if found.iter().any(|d| d.kind == agent) && !seq_providers::chat_runnable(&agent) {
        return Err(format!(
            "{} cannot run {agent} in a chat yet.",
            sequence_core::brand::PRODUCT
        ));
    }
    let stored = app
        .store
        .lock()
        .unwrap()
        .thread(thread_id)
        .map_err(e)?
        .and_then(|t| t.project);
    // Explicit Pilot folders win over the active project. The home directory itself holds
    // protected settings, so general conversations share a separate, unbound workspace.
    let mut project = if pilot_thread && !peer && !device && !unattended {
        match turn_folder(stored, project, true)? {
            Some(folder) => Some(folder),
            None => {
                let live = app.live.get().ok_or("The run engine is not ready.")?;
                let root = live.home.join("Nova Workspace");
                sequence_core::runfolder::check(&root)?;
                std::fs::create_dir_all(&root).map_err(e)?;
                Some(root.to_string_lossy().into_owned())
            }
        }
    } else {
        turn_folder(project, stored, unattended)?
    };
    // A project folder that is gone stops the turn before anything is stored or started.
    if project.is_some() {
        control::project_dir(&project)?;
        let supplied = project.as_deref().unwrap_or_default();
        project = Some(
            std::fs::canonicalize(supplied)
                .map_err(|error| format!("Could not resolve the active project root: {error}"))?
                .to_string_lossy()
                .into_owned(),
        );
    }
    let run_id = claim
        .as_ref()
        .map(|c| c.run_id.clone())
        .or(supplied_run_id)
        .unwrap_or_else(|| app.runs.run_id(thread_id, &agent));
    let depth = remote
        .and_then(|r| r.envelope.as_ref())
        .map_or(0, |e| e.route.depth());
    let bind_stop = |id: &str| {
        if let Some(req) = remote {
            if let Some(peers) = app.live.get().and_then(|lv| lv.peers.get()) {
                let _ = peers.with_quiet(|m| {
                    m.bind_device_stop(req, app.runs.clone(), id);
                    Ok(())
                });
            }
        }
    };
    // A thread shared as a chat streams the owner's own turn to its members (share-thread S2); a peer's run streams
    // through `start_run` already.
    let emit = if peer {
        emit
    } else {
        crate::peers::commands::share_tap(app, thread_id, &agent, &run_id, &prompt, emit)
    };
    // Each run is judged by its own mode. `run_agent` never touches the hub's shared mode, so an automation
    // cannot flip the user's chat to auto-allow. An unattended run (automation, swarm) is judged as Ask.
    if unattended {
        // Nobody is watching: a question waits for the owner up to the hold, then is denied (core fails closed), instead of
        // blocking the run for ever.
        let hold = app
            .live
            .get()
            .map_or(UNATTENDED_HOLD_MS, |lv| lv.unattended_hold_ms());
        judge_unattended(&app.hub, &run_id, class, mode, hold);
    } else if peer {
        if device {
            // The person's own computer asked: its questions go there and hold for its answer (the same hold an
            // unattended run gives the owner), and its computer-use card names this computer as they know it.
            let hold = app
                .live
                .get()
                .map_or(UNATTENDED_HOLD_MS, |lv| lv.unattended_hold_ms());
            let host = app
                .live
                .get()
                .and_then(|lv| lv.peers.get().cloned())
                .and_then(|p| p.with_quiet(|m| Ok(m.device_name())).ok());
            app.hub.set_run_device(&run_id, mode, hold, host.as_deref());
        } else {
            app.hub.set_run_peer(&run_id, mode);
        }
    } else {
        app.hub.set_run_mode(&run_id, mode);
    }
    if let Some(o) = &origin {
        app.hub.keep_origin(&run_id, o);
    }
    live::apply_guardrails(&app.hub, &app.store.lock().unwrap(), &run_id);
    // A teammate's direct turn is held to its setup too.
    // A reply typed in a teammate's side thread is its teammate's turn too.
    match &mate {
        Some(m) => live::apply_setup(&app.hub, &app.store.lock().unwrap(), &run_id, m),
        None => live::apply_thread_setup(&app.hub, &app.store.lock().unwrap(), &run_id, thread_id),
    }
    // A writer's side thread with its own git worktree (polish 3.1) runs there, whoever writes to it; the project stays
    // the key for memory and failover.
    let mut work = project.clone();
    if !peer {
        if let Some(lv) = app.live.get().cloned() {
            if let Some(dir) = lv.turn_worktree(thread_id).await? {
                let dir = std::fs::canonicalize(&dir).unwrap_or(dir);
                work = Some(dir.to_string_lossy().into_owned());
            }
        }
    }
    if let Some(c) = resume {
        if project.as_ref() != Some(&c.project) || work.as_ref() != Some(&c.work) {
            return Err("The original workspace is no longer available.".into());
        }
    }
    // The owner's own turn on a shared thread waits its turn in the folder like a member's run (share-thread S2); the
    // turn is held until the run ends.
    let on_end = match (peer, work.as_deref().filter(|p| !p.is_empty())) {
        (false, Some(dir)) if crate::peers::commands::shared_chat(app, thread_id).is_some() => {
            let held = crate::peers::commands::folder_turn(std::path::Path::new(dir)).await;
            let then = on_end;
            Some(Box::new(move |outcome| {
                drop(held);
                if let Some(end) = then {
                    end(outcome);
                }
            })
                as Box<
                    dyn FnOnce(Option<seq_providers::failover::Outcome>) + Send,
                >)
        }
        _ => on_end,
    };
    // The folder's files as they stand before this turn touches them, so the person can put them back (`checkpoint`).
    // Its git commands run while the turn gets ready and the CLI starts; the prompt waits for it, since only the
    // prompt sets the agent to work. A folder outside git has none; a slow or failed snapshot never holds the turn.
    let checkpoint = work.clone().filter(|p| !peer && !p.is_empty()).map(|dir| {
        let (key, label) = (thread_id.to_string(), prompt.clone());
        tokio::time::timeout(
            live::CHECKPOINT_WAIT,
            crate::rt::spawn_blocking(move || {
                sequence_core::checkpoint::take(std::path::Path::new(&dir), &key, &label)
            }),
        )
    });
    // The run's (canonical) project folder: in Auto an edit runs without a question only inside it, and a peer reads
    // without a question only there. Anything else it asks the owner about.
    if let Some(dir) = work.as_deref().filter(|p| !p.is_empty()) {
        app.hub.set_run_root(&run_id, PathBuf::from(dir));
        // Claude Code keeps its own scratch files in a folder of its own: inside bounds for Auto like the run's folder.
        // A peer's prompt keeps to the chat's folder.
        if !peer {
            live::set_run_scratch_for(&app.hub, &run_id, &agent, std::path::Path::new(dir));
        }
    }
    // Harness-owned context (memory layer): the turn's memory, budgeted and deterministic, and the thread's history
    // compacted for a fresh session (`sequence_core::recall`, `sequence_core::compact`). A full context window or a
    // model switch continues by retrieval instead of that digest.
    // The memory sources (connectors that declare memory, such as Supermemory) are asked before the store is locked;
    // a peer's prompt asks nothing, as it gets none of the owner's notes.
    let remote = if peer {
        vec![]
    } else {
        crate::memsources::for_turn(
            &app.store,
            &crate::connectors::Vault,
            &prompt,
            &agent,
            mate.as_ref().map(|t| t.id.as_str()),
        )
        .await
    };
    // An agent's own command (one it reported here, `agent_commands`) goes in bare, the way the agent runs it: only the
    // person's own message in a thread with one agent on this computer. A room, a Pilot, a peer's, a device's or another
    // session's prompt and an unattended run go in as any message does.
    let command = !peer
        && !device
        && !unattended
        && who.is_none()
        && brief.is_none()
        && mate.is_none()
        && dm_mate.is_none()
        && app.store.lock().unwrap().agent_command_in(
            Some(thread_id),
            &agent,
            project.as_deref(),
            &prompt,
        );
    // Context handoff: a chat turn of the thread's own agent decides at send whether the seat (agent and account) that
    // holds the thread's context can take it. The CLI's own compaction and an agent's command go in bare and move
    // nothing: the handoff waits for the next ordinary message.
    let seat = match app.live.get() {
        Some(lv)
            if (!peer || (device && reply.is_some()))
                && !command
                && mate.is_none()
                && dm_mate.is_none()
                && brief.is_none()
                && context_handoff::hands_off(&found, &agent, Some(&prompt)) =>
        {
            Some(context_handoff::seat_of(lv, &app.store, thread_id, &agent))
        }
        _ => None,
    };
    let side = handoff::Side {
        agent: agent.clone(),
        model: model.clone().unwrap_or_default(),
        effort: effort.clone(),
    };
    let mut continuation = None;
    let path_of = |k: &str| found.iter().find(|d| d.kind == k).map(|d| d.path.clone());
    let chat = app.live.get().cloned().zip(path_of(&agent));
    let mut starting = None;
    let reply_mark;
    let (recall, history, since, mem, hist, failover_on, cont, continue_log, goal, handing, mark) = {
        let s = app.store.lock().unwrap();
        reply_mark = if resume.is_some() {
            s.kv(&sequence_core::store::placed_run_key(thread_id))
                .map_err(e)?
                .filter(|v| v.starts_with(crate::peers::commands::REPLY_MARK))
        } else {
            reply
                .map(crate::peers::commands::reply_mark)
                .transpose()?
                .or(timed_reply)
        };
        if reply_mark
            .as_deref()
            .is_some_and(|mark| !crate::peers::commands::same_reply(&s, thread_id, mark))
        {
            return Err("The original thread is unavailable.".into());
        }
        if let Some(c) = resume {
            app.check_continuation(&s, thread_id, &c.run, &agent)?;
            if seat.is_none()
                || !local_checkpoint(&s, thread_id)?
                    .is_some_and(|(saved, busy)| !busy && &saved == c)
            {
                return Err("The run changed before it could continue.".into());
            }
        }
        // Pinned notes first, then the ones the prompt's words rank, then the 5 newest, held to 4 KB; the turn
        // remembers what it was given so the workbench can show it.
        // Notes another project remembered stay out of this turn (W13-34), and so does every other workspace's: the turn
        // reads as its folder and its chat, and gets their notes and the person's global ones (slice 15).
        // A prompt from another person's computer gets none of the owner's notes: the reply streams back to that person.
        let recall = if peer {
            sequence_core::recall::TurnRecall::default()
        } else {
            s.mem_recall_turn_with(
                &prompt,
                24_000,
                thread_id,
                project.as_deref(),
                mate.as_ref().map(|m| m.id.as_str()),
                &remote,
            )
            .map_err(e)?
        };
        let mem = recall.items();
        // Read before the request is stored: the last 2 turns nearly verbatim, one stored line for each turn before.
        let history = s.compact_history(thread_id, &prompt, 24_000).map_err(e)?;
        // What this thread's vendor session was already told from memory, if it continues.
        let since = s.recall_cursor(thread_id).map_err(e)?;
        // The thread's active goal goes in front of the request every turn (a peer's prompt, like its notes, gets none).
        let goal = if peer { None } else { s.goal_note(thread_id) };
        // Another seat gets a `context_handoff` row before the person's message, once its text is known to fit beside
        // the message and the memory; when it cannot, the message is kept, the row says why and the send fails.
        let checkpoint_folders = project.as_deref().zip(work.as_deref()).filter(|_| {
            !peer && listed && seat.is_some() && !unattended && !pilot_thread && who.is_none()
        });
        let handing = match &seat {
            Some(seat) => {
                s.settle_orphan_context_handoffs(thread_id).map_err(e)?;
                let next = context_handoff::next(&s, thread_id, seat, &side).map_err(e)?;
                // A stopped CLI may have lost its session even on the same seat.
                let next = match resume {
                    Some(c) => handoff::Next::Handoff(handoff::Plan {
                        from: match next {
                            handoff::Next::Handoff(plan) => plan.from,
                            _ => vec![c.side.clone()],
                        },
                        to: side.clone(),
                        since: 0,
                    }),
                    None => next,
                };
                match next {
                    handoff::Next::Same => None,
                    handoff::Next::ModelChanged { from, to } => {
                        s.record_model_change(thread_id, &from, &to).map_err(e)?;
                        None
                    }
                    handoff::Next::Handoff(plan) => {
                        let budget = handoff_budget(&side, &recall, goal.as_deref(), &prompt);
                        let turns = s
                            .handoff_turns(
                                thread_id,
                                plan.since,
                                resume.map_or(i64::MAX, |c| c.last.saturating_add(1)),
                            )
                            .map_err(e)?;
                        if resume.is_some() {
                            continuation = Some(
                                handoff::build_checkpoint(&turns, &plan.from, budget)
                                    .ok_or_else(|| context_handoff::too_small(&agent))?,
                            );
                        } else if handoff::build(&turns, &plan.from, plan.since > 0, budget)
                            .is_none()
                        {
                            let why = context_handoff::too_small(&agent);
                            s.record_context_handoff(thread_id, &plan, &run_id, Some(&why))
                                .map_err(e)?;
                            record_turn_inner(
                                &s,
                                thread_id,
                                &agent,
                                &prompt,
                                Some(&run_id),
                                source,
                            )
                            .map_err(e)?;
                            drop(s);
                            if let Some(end) = on_end {
                                end(Some(seq_providers::failover::Outcome::Failed(why.clone())));
                            }
                            return Err(why);
                        }
                        if checkpoint_folders.is_none() {
                            s.record_context_handoff(thread_id, &plan, &run_id, None)
                                .map_err(e)?;
                        }
                        Some((plan, budget))
                    }
                }
            }
            None => None,
        };
        // A checkpoint handoff supplies its own history. Its identity is published only on commit.
        let cont = if checkpoint_folders.is_some() && handing.is_some() {
            None
        } else {
            s.prepare_continue(thread_id, &agent, model.as_deref().unwrap_or(""))
        };
        let hist = if cont.is_some() || peer {
            s.text_messages(thread_id, 4000).map_err(e)?
        } else {
            vec![]
        };
        let continue_log = s.runlog_root().map(|r| {
            r.join(format!("{thread_id}.jsonl"))
                .to_string_lossy()
                .replace('\\', "/")
        });
        if let Some(c) = &mut launch {
            if !matches!(c.stop.try_recv(), Err(oneshot::error::TryRecvError::Empty)) {
                return Err("Continuation stopped.".into());
            }
        }
        if let Some(folders) = checkpoint_folders {
            s.start_checkpoint_turn(
                thread_id,
                &run_id,
                &prompt,
                source,
                &side,
                folders,
                handing.as_ref().map(|(plan, _)| plan),
            )
            .map_err(e)?;
        } else {
            let prompt_id = match &mate {
                Some(t) => teammates::record_direct_turn_by(
                    &s,
                    thread_id,
                    t,
                    picked.as_ref().map_or(&prompt, |p| &p.display),
                    &run_id,
                    who,
                )
                .map_err(e)?,
                None => match who
                    .filter(|_| peer)
                    .and_then(|w| crate::peers::commands::take_kept_line(&s, thread_id, w))
                {
                    Some(line) => {
                        s.associate_run_message(&run_id, thread_id, line)
                            .map_err(e)?;
                        line
                    }
                    None => {
                        record_turn_inner(&s, thread_id, &agent, &prompt, Some(&run_id), source)
                            .map_err(e)?
                    }
                },
            };
            // The owner's own turn vouches for the prompt it recorded (that row, by its id), so Retry and the timed resume
            // may send it again on their seat; a friend's never does.
            if (!peer || device) && !matches!(source, PromptOrigin::Guest(_)) {
                s.mark_own_prompt(thread_id, prompt_id)
                    .map_err(|x| x.message)?;
            }
            s.set_status(thread_id, "running").map_err(e)?;
        }
        // The seat's session holds the thread up to this message once it has it: when its CLI opened, or when a handed
        // prompt lands.
        let mark = s.handoff_mark(thread_id).map_err(e)?;
        // Whose turn this is goes in its log, after its prompt: the receipt says your run or a friend's.
        if let (Some(root), Some(w)) = (s.runlog_root(), app.hub.whose_run(&run_id)) {
            let rec = sequence_core::runlog::policy_record(&agent, w);
            let _ = sequence_core::runlog::RunLog::at(root).append(thread_id, rec);
        }
        // A continuation authorizes exactly the selected provider, including at the plan limit.
        let on = launch.is_none()
            && s.failover_enabled(&project_key(project.clone()))
                .unwrap_or(false);
        // Publish the stop handle with the running status, before the version probe can yield.
        if let Some((lv, _)) = chat
            .as_ref()
            .filter(|_| seq_providers::chat_runnable(&agent))
        {
            let stop = match (launch, claim) {
                (Some(c), _) => (c.stop, Some(c.account)),
                (_, Some(c)) => {
                    c.reservation.launched();
                    (c.stop, None)
                }
                (None, None) => {
                    let (tx, rx) = oneshot::channel();
                    app.runs.register(&run_id, thread_id, tx);
                    (rx, None)
                }
            };
            starting = Some((stop, lv.turn_tail(thread_id, &run_id)));
        }
        // The workbench's "what this turn was given" is a convenience: if it cannot be stored the turn still runs.
        record_recall_best_effort(&s, thread_id, &recall.rows());
        // A memory source with "Also save" on gets the notes written since the last turn, in the background.
        if s.memory_sources()
            .is_ok_and(|all| all.iter().any(|m| m.decl.save))
        {
            crate::memsources::save_soon(app.store.clone());
        }
        (
            recall,
            history,
            since,
            mem,
            hist,
            on,
            cont,
            continue_log,
            goal,
            handing,
            mark,
        )
    };
    let request = format!("{}{prompt}", goal.as_deref().unwrap_or_default());
    // A CLI below the supported version still runs; the run starts with one row saying so and how to update.
    let below = match found.iter().find(|d| d.kind == agent) {
        Some(d) => crate::commands::below_minimum_step(&agent, &d.path).await,
        None => None,
    };
    if let Some(step) = below {
        let day = format!("d{}", seq_clis::now_ms() / 86_400_000);
        let _ = app
            .store
            .lock()
            .unwrap()
            .record_run_event_id(&run_id, thread_id, &agent, &day, &step);
        let _ = emit(step);
    }
    // A fresh session (and every run that is not live) reads the compacted history, the whole memory block, then the
    // request. After a full context window or a model switch it continues from the run log instead.
    let (fresh_memory, fresh_cursor) = recall.block(None);
    let mut fresh_prompt = if let Some((from, why)) = &cont {
        sequence_core::context::pack_continue_at(
            &mem,
            &hist,
            &request,
            from,
            *why,
            24_000,
            continue_log.as_deref(),
        )
        .prompt
    } else {
        // A thread that started side threads is told the ones it has not put away: a Retry after the app closed under
        // its turn is a fresh session that never saw those `delegate` calls, and started the same work again (Dec 2).
        let open = sequence_core::team::open_note(&app.store.lock().unwrap(), thread_id);
        let request = format!("{}{request}", open.unwrap_or_default());
        sequence_core::context::pack_turn(&history, &fresh_memory, &request)
    };
    // Keep the snapshot outside the history budget, including on a model switch.
    if let Some(p) = &picked {
        fresh_prompt.push_str(&p.block);
    }
    let settlement_project = if peer { None } else { work.clone() };
    // Use the same advertised effort IDs as the picker.
    let extra = model.as_deref().map_or_else(Vec::new, |m| {
        let reg = Api::run_models_for(app.live.get().map(Arc::as_ref));
        reg.provider(&agent)
            .map(|p| p.args(m, effort.as_deref()))
            .unwrap_or_default()
    });
    // Real CLIs (Claude, Codex, and the ACP agents Sequence can start): provider sessions + harness MCP.
    if let Some((lv, prog)) = chat {
        if let Some(((mut krx, expected), tail)) = starting {
            let mut extra = extra;
            // A DM can resolve to a Pilot even when the sender supplied no teammate.
            if let Some(m) = model
                .as_deref()
                .filter(|_| direct && listed && mate.is_none() && !pilot_thread)
            {
                use crate::v2_bridge::defaults;
                let reg = crate::Api::models_for(Some(&lv));
                let key = defaults::local_key(Some(&lv));
                let s = app.store.lock().unwrap_or_else(|e| e.into_inner());
                if defaults::local_coding_thread(&s, thread_id, key.as_deref()).unwrap_or(false) {
                    extra.extend(defaults::speed_args(&s, &reg, &agent, m));
                }
            }
            let folder = work.clone().filter(|p| !p.is_empty()).map(PathBuf::from);
            // A new turn on a thread that was stopped may delegate again.
            lv.children.restart(thread_id);
            // Counted from before the CLI starts until the turn ends: `clis_update` and `clis_resolve` wait for it.
            let active = live::ACTIVE.begin(&agent);
            // The thread's warm session when nothing that shaped it changed, else a native resume,
            // else a fresh session.
            bind_stop(&run_id);
            if let Some(mark) = &reply_mark {
                lv.bind_reply(&run_id, mark.clone());
            }
            let opened = match lv
                .open_chat_stoppable(
                    &agent,
                    prog,
                    thread_id,
                    &run_id,
                    depth,
                    extra,
                    folder,
                    mate.as_ref().map(|t| t.id.as_str()),
                    &mut krx,
                    expected.as_deref(),
                )
                .await
            {
                Ok(opened) => opened,
                Err(error)
                    if reply_mark.as_deref().is_some_and(|mark| {
                        !app.store
                            .lock()
                            .is_ok_and(|s| crate::peers::commands::same_reply(&s, thread_id, mark))
                    }) =>
                {
                    // Do not settle the deleted turn into a new thread with the same number.
                    app.runs.finish(&run_id);
                    return Err(error);
                }
                Err(error) if error == live::OPEN_STOPPED => {
                    if handing.is_some() {
                        context_handoff::unsent(
                            &app.store,
                            thread_id,
                            &run_id,
                            &agent,
                            context_handoff::Unsent::Stopped,
                        );
                    }
                    let day = format!(
                        "d{}",
                        std::time::SystemTime::now()
                            .duration_since(std::time::UNIX_EPOCH)
                            .map(|d| d.as_secs() / 86_400)
                            .unwrap_or(0)
                    );
                    let exit = AgentEvent::Exit {
                        code: Some(0),
                        duration_ms: 0,
                        stderr_tail: String::new(),
                        termination: Some(sequence_core::event::ExitTermination::Stopped),
                    };
                    let _ = app
                        .store
                        .lock()
                        .unwrap()
                        .record_run_event_id(&run_id, thread_id, &agent, &day, &exit);
                    let _ = emit(exit);
                    let outcome = seq_providers::failover::Outcome::Stopped;
                    let notice = settlement::settle(
                        app.store.clone(),
                        thread_id,
                        &run_id,
                        settlement_project.clone(),
                        &outcome,
                    )
                    .await;
                    let _ = lv.events.send("thread://settlement", &notice);
                    app.runs.finish(&run_id);
                    if let Some(end) = on_end {
                        end(Some(outcome));
                    }
                    return Ok(());
                }
                Err(error) => {
                    app.runs.finish(&run_id);
                    if handing.is_some() {
                        context_handoff::unsent(
                            &app.store,
                            thread_id,
                            &run_id,
                            &agent,
                            context_handoff::Unsent::NoStart(&error),
                        );
                    }
                    let (failure, notice) = finalize_open_failure(
                        app.store.clone(),
                        thread_id,
                        &run_id,
                        &agent,
                        settlement_project.clone(),
                        &error,
                        &emit,
                    )
                    .await;
                    let _ = lv.events.send("thread://settlement", &notice);
                    if let Some(end) = on_end {
                        end(Some(seq_providers::failover::Outcome::Failed(
                            failure.clone(),
                        )));
                    }
                    return Err(failure);
                }
            };
            if let Some(taken) = checkpoint {
                let _ = taken.await;
            }
            let run_guard = lv.run_guard(&run_id);
            // A resumed or warm session already holds the conversation.
            let resumed = opened.resumed || opened.warm;
            let resume_context = opened.resume.clone();
            let keep = opened.keep;
            let session = opened.session;
            let (tx, rx) = tokio::sync::mpsc::channel(256);
            let sink = switch_notice(emit.clone(), lv.events.clone(), thread_id);
            let stop_runs = app.runs.clone();
            let stop_id = run_id.clone();
            let pumped = lv.pump_with_resume(
                live::PumpRun {
                    run_id: run_id.clone(),
                    thread_id,
                    agent: agent.clone(),
                    class,
                },
                rx,
                move |ev| sink(ev),
                move |_| {
                    stop_runs.stop_run(&stop_id);
                },
                resume_context,
            );
            let lv2 = lv.clone();
            // The handoff packs memory and history around the RAW request; the packed prompt
            // (which already carries both) is only what the first agent receives.
            let user = dm::with_picks(&prompt, picked.as_ref()).into_owned();
            // A live turn's role brief for this chat: the first turn of a session of an agent that cannot
            // read the `seq` server's MCP instructions also gets the tools note (polish 1.2).
            // A lead also reads who its AI teammates are and when to hand them work (wave 28).
            // A teammate's turn (named directly, or its own side thread) reads its persona and its own memory instead.
            // What this run reaches here, as its harness lists its tools (read before the store is locked below).
            let host = live::host_of(&lv, &run_id, thread_id);
            let (lead, turn_mate) = {
                let s = app.store.lock().unwrap();
                let turn_mate = teammates::turn_mate(&s, mate.as_ref(), thread_id);
                (
                    teammates::turn_brief(
                        &s,
                        turn_mate.as_ref(),
                        thread_id,
                        brief,
                        project.as_deref(),
                        peer,
                        Some(host),
                    ),
                    turn_mate,
                )
            };
            let lead = match (&dm_mate, lead) {
                (Some(_), Some(l)) => Some(format!(
                    "{l}
{}",
                    dm::DM_NOTE
                )),
                (_, l) => l,
            };
            let setting = if brief.is_some() || peer {
                sequence_core::context::Setting::Group
            } else if project.is_some() {
                sequence_core::context::Setting::Project
            } else {
                sequence_core::context::Setting::Chat
            };
            // The CLI's own compaction goes in bare, so the CLI reads it as its command: nothing packed around it, and
            // the notes it has not read wait for the next turn. An agent's own command (`command` above) goes in bare too.
            let compact = seq_providers::compacts(&agent) && user.trim() == seq_providers::COMPACT;
            // A warm turn's vendor session already holds the persona: it pays the setting line and a
            // Pilot's own @id line only, until every PERSONA_RESEND_EVERY-th warm turn — or a fresh or
            // natively resumed session — carries the full brief again. A bare turn sends no brief, so it counts none.
            let lead = if compact || command {
                None
            } else {
                teammates::turn_persona(
                    thread_id,
                    if opened.warm {
                        teammates::TurnSession::Warm
                    } else if opened.resumed {
                        teammates::TurnSession::Resumed
                    } else {
                        teammates::TurnSession::Fresh
                    },
                    turn_mate.as_ref(),
                    lead.as_deref(),
                )
            };
            let lead = sequence_core::context::brief_in(setting, lead);
            // A thread that continues its own vendor session carries its history there: only the notes it has not read
            // yet and the new request go in. The cursor is what the session now holds.
            let command = command && !compact;
            // A handed turn: the turns this session has not seen (all of them for a fresh one), then the memory it has not
            // read, then the person's message, marked.
            let handed = continuation.or_else(|| {
                handing.as_ref().and_then(|(plan, budget)| {
                    let after = if resumed { plan.since } else { 0 };
                    let turns = app
                        .store
                        .lock()
                        .unwrap()
                        .handoff_turns(thread_id, after, mark)
                        .ok()?;
                    handoff::build(&turns, &plan.from, after > 0, *budget)
                })
            });
            if handing.is_some() && handed.is_none() {
                context_handoff::unsent(
                    &app.store,
                    thread_id,
                    &run_id,
                    &agent,
                    context_handoff::Unsent::TooSmall,
                );
            }
            // Its CLI is open and takes this message as it is: the seat holds the thread up to it. A planned handoff that
            // could not be built moves nothing, so the next send plans it again.
            if let (Some((seat, _)), None) = (&seat, &handing) {
                let _ = app
                    .store
                    .lock()
                    .unwrap()
                    .handoff_begin(thread_id, seat, &side, mark);
            }
            let (body, cursor) = if let Some(built) = &handed {
                let (memory, cursor) = recall.block(since.as_ref().filter(|_| resumed));
                let open = if resumed {
                    None
                } else {
                    sequence_core::team::open_note(&app.store.lock().unwrap(), thread_id)
                };
                let message = format!(
                    "{}{}",
                    open.unwrap_or_default(),
                    handoff::with_message(&request)
                );
                (
                    sequence_core::context::pack_turn(&built.text, &memory, &message),
                    cursor,
                )
            } else if resumed {
                let (memory, cursor) = recall.block(since.as_ref());
                (
                    sequence_core::context::pack_turn(
                        "",
                        &memory,
                        &dm::with_picks(&request, picked.as_ref()),
                    ),
                    cursor,
                )
            } else {
                (fresh_prompt.clone(), fresh_cursor.clone())
            };
            if !compact && !command {
                let _ = app
                    .store
                    .lock()
                    .unwrap()
                    .set_recall_cursor(thread_id, &cursor);
            }
            // A message that asks for a new app also gets the app rule, as a brief does (docs/repo-to-app-plan.md).
            let prompt = if compact {
                seq_providers::COMPACT.to_string()
            } else if command {
                user.trim().to_string()
            } else {
                live::chat_turn_prompt(&agent, resumed, Some(&lead), &body, &user)
            };
            // Its harness calls (teammate_memory) know whose memory they reach.
            if let Some(t) = &mate {
                teammates::bind_run(
                    &run_id,
                    teammates::MateRun {
                        teammate: t.id.clone(),
                        project: project.clone(),
                        chat: Some(thread_id),
                    },
                );
            }
            let failover =
                failover_on.then(|| lv.turn_failover(thread_id, mem, peer.then_some(hist), user));
            let started_on = seat.as_ref().map(|(s, _)| s.clone());
            let session = match (seat, handed) {
                (Some((seat, _)), Some(built)) => Box::new(context_handoff::Handing {
                    inner: session,
                    store: app.store.clone(),
                    thread_id,
                    run: run_id.clone(),
                    seat,
                    side,
                    mark,
                    built: Some(built),
                })
                    as Box<dyn seq_providers::Session>,
                _ => session,
            };
            // The command reaches the agent with nothing in front of it, even as a session's first prompt.
            let session = if command {
                Box::new(AsWritten {
                    inner: session,
                    once: true,
                }) as Box<dyn seq_providers::Session>
            } else {
                session
            };
            let agent2 = agent.clone();
            // Peer turns do not own the remote project's filesystem. Their claims can be
            // summarized, but local settle commands must never run against this machine's root.
            let runs = app.runs.clone();
            crate::rt::spawn(async move {
                let run_guard = run_guard;
                let id = run_id.clone();
                let (reply, outcome, parked) = lv2
                    .drive_chat(
                        session, keep, &agent2, thread_id, run_id, prompt, failover, tx, krx,
                    )
                    .await;
                // Every event the run sent is stored before the thread's status is settled (the pump ends when the run's
                // channel closes), so a late `Exit { code: 0 }` cannot turn a failed run back into a done one.
                let pump_result = pumped.await.unwrap_or_else(|e| Err(e.to_string()));
                // The agent failover last moved this chat turn to, from the run's stored rows: it finished the turn.
                let moved = started_on.as_ref().and_then(|_| {
                    lv2.store
                        .lock()
                        .unwrap()
                        .handoff_run_moved_to(thread_id, &id)
                        .ok()
                        .flatten()
                });
                if handing.is_some() {
                    let why = match &moved {
                        Some(to) => context_handoff::Unsent::Moved(to),
                        None => context_handoff::Unsent::Stopped,
                    };
                    context_handoff::unsent(&lv2.store, thread_id, &id, &agent2, why);
                }
                // That seat holds the thread now; the model its session ran is not known here.
                if let (Some(from), Some(to)) = (&started_on, moved) {
                    let seat = handoff::Seat {
                        account: lv2.account_for(thread_id, &to).account_id,
                        agent: to.clone(),
                    };
                    let side = handoff::Side {
                        agent: to,
                        ..handoff::Side::default()
                    };
                    let _ = lv2
                        .store
                        .lock()
                        .unwrap()
                        .handoff_moved(thread_id, from, &seat, &side, mark);
                }
                if pump_result.is_err() {
                    runs.stop_run(&id);
                }
                let final_outcome = if let Err(err) = &pump_result {
                    seq_providers::failover::Outcome::Failed(err.clone())
                } else {
                    outcome
                };
                if matches!(
                    &final_outcome,
                    seq_providers::failover::Outcome::Failed(_)
                        | seq_providers::failover::Outcome::Limit(_)
                ) {
                    let _ = lv2.store.lock().unwrap().set_status(thread_id, "failed");
                }
                // A turn the usage limit ended (failover and the in-turn pause had their say first)
                // runs again by itself at the reset the limit named (114; `resume_at` is epoch ms), while the person
                // keeps "Auto-resume" on. A friend's does not: the resume is the owner's own held turn, so the friend
                // sends it again.
                let friend = peer && !device;
                let auto = (lv2.store.lock()).map_or(true, |s| s.auto_resume().unwrap_or(true));
                if let (seq_providers::failover::Outcome::Limit(message), false, true) =
                    (&final_outcome, friend, auto)
                {
                    if let Some(at) = sequence_core::failover::reset_at(message)
                        .map(|s| s * 1_000)
                        .filter(|ms| *ms > routines::now_ms())
                    {
                        if lv2
                            .store
                            .lock()
                            .unwrap()
                            .turn_resume_at(thread_id, Some(at))
                            .is_ok()
                        {
                            lv2.resume_wake.notify_one();
                        }
                    }
                }
                // Warm for the thread's next turn only when the turn finished and its records are stored.
                let finished = matches!(&final_outcome, seq_providers::failover::Outcome::Finished);
                lv2.park(parked, finished).await;
                drop(tail);
                run_guard.finish().await;
                drop(active);
                teammates::unbind_run(&id);
                runs.finish(&id);
                // `thread://settlement`, with the reply's App line as `app_url` when it has one.
                lv2.settle_turn(
                    thread_id,
                    &id,
                    settlement_project,
                    &final_outcome,
                    &reply,
                    app_key.as_deref(),
                )
                .await;
                // A request the agent opened itself and named in its reply lands on the thread (the PR panel).
                if finished && !peer && reply.contains("/pull/") {
                    let turn = turn_started..=seq_accounts::now_ms();
                    let (lv3, reply) = (lv2.clone(), reply.clone());
                    crate::rt::spawn(async move {
                        let path = std::env::var_os("PATH").unwrap_or_default();
                        lv3.find_pr_after_turn(thread_id, &reply, turn, path).await;
                    });
                }
                if finished && !peer {
                    crate::dream::compact_after_turn(&lv2.store, thread_id);
                }
                if let Some(end) = on_end {
                    end(Some(final_outcome));
                }
            });
            return Ok(());
        }
    }
    let spec = match (agent.as_str(), path_of(&agent)) {
        ("claude", Some(p)) => AgentSpec::claude(
            p,
            &fresh_prompt,
            &seqd_path(),
            app.socket.to_str().unwrap_or_default(),
            &run_id,
        )
        .with_approvals(app.hub.clone(), &run_id),
        ("codex", Some(p)) => {
            AgentSpec::codex_app_server(p, &fresh_prompt, app.hub.clone(), &run_id)
        }
        _ => {
            let Some(fake) = fake_agent() else {
                return Err(format!(
                    "{agent} is not installed or not signed in on this computer. Install it or sign in, then send again."
                ));
            };
            // The stand-in gets the packed prompt a real CLI gets. Windows rejects multi-line args to a `.cmd`
            // launcher, and `rpc_stdio` keeps stdin for approval JSON-RPC, so run the Python fixture directly there.
            let batch = fake
                .extension()
                .and_then(|e| e.to_str())
                .is_some_and(|e| e.eq_ignore_ascii_case("cmd") || e.eq_ignore_ascii_case("bat"));
            let py_script = (cfg!(windows) && batch && fresh_prompt.contains(['\n', '\r']))
                .then(|| fake.with_extension(""))
                .filter(|p| p.is_file());
            let mut s = match py_script {
                Some(script) => AgentSpec::new("python").arg(script.to_string_lossy()),
                None => AgentSpec::new(fake),
            }
            .arg("-p")
            .arg(&fresh_prompt)
            .arg("--approval")
            .arg("stdio")
            .with_approvals(app.hub.clone(), &run_id);
            s.rpc_stdio = true;
            s
        }
    };
    let mut spec = spec;
    // Model and effort flags go before the prompt-specific args the builders added.
    if !extra.is_empty() && path_of(&agent).is_some() {
        let insert_at = usize::from(agent == "codex"); // after `app-server` for codex
        spec.args.splice(insert_at..insert_at, extra);
    }
    let cwd = spec
        .cwd
        .clone()
        .unwrap_or_else(|| std::env::current_dir().unwrap_or_default());
    let active = live::ACTIVE.begin(&agent);
    // The machine-wide agent slot (ticket 1054), held until the CLI has exited.
    let slot = sequence_core::agent_slots::global()
        .acquire(thread_id, 0)
        .await;
    if let Some(taken) = checkpoint {
        let _ = taken.await;
    }
    let mut h = AgentRun::spawn(&spec).map_err(e)?;
    if let Some(k) = h.take_kill() {
        app.runs.register(&run_id, thread_id, k);
        bind_stop(&run_id);
    }
    let store = app.store.clone();
    let runs = app.runs.clone();
    crate::rt::spawn(async move {
        let day = format!(
            "d{}",
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_secs() / 86_400)
                .unwrap_or(0)
        );
        let mut writer = savelog::EventWriter::default();
        while let Some(mut ev) = h.events.recv().await {
            // On-disk file writes may arrive without content: load them (bounded) for the pane.
            if let AgentEvent::Artifact { path, content, .. } = &mut ev {
                if content.is_empty() && !path.is_empty() {
                    *content = sequence_core::artifacts::load(path, &cwd).unwrap_or_default();
                }
            }
            // A store that cannot write is said once in the chat; the run's events are held until it can.
            if let Some(failed) =
                writer.record_for_run(&store, &run_id, thread_id, &agent, &day, &ev)
            {
                if !emit(failed) {
                    break;
                }
            }
            if !emit(ev) {
                break;
            }
        }
        drop((active, slot));
        runs.finish(&run_id);
        if let Some(end) = on_end {
            end(None);
        }
    });
    Ok(())
}

/// How much of a worktree's patch `worktree_diff` returns.
pub const WORKTREE_UI_PATCH_MAX: usize = 256 * 1024;

pub fn live_of(app: &Api) -> R<Arc<live::Live>> {
    app.live
        .get()
        .cloned()
        .ok_or_else(|| "The agents are not ready yet".to_string())
}

pub async fn worktree_call(
    app: &Api,
    thread_id: i64,
    action: &'static str,
    force: bool,
) -> R<serde_json::Value> {
    let lv = live_of(app)?;
    // A warm session still has the worktree as its folder, and Windows will not remove a folder a process is in.
    if matches!(action, "merge" | "discard") {
        lv.close_thread_session(thread_id).await;
    }
    crate::rt::spawn_blocking(move || {
        lv.worktree_action(thread_id, action, None, force, WORKTREE_UI_PATCH_MAX)
    })
    .await
    .map_err(e)?
}

/// How long an unattended chat run (an automation, a swarm) waits for the owner to answer a question before it is denied.
pub const UNATTENDED_HOLD_MS: u64 = 10 * 60_000;

#[cfg(test)]
mod open_failure_tests {
    use super::*;

    #[tokio::test]
    async fn provider_open_failure_persists_error_exit_and_failed_settlement() {
        let store = Arc::new(Mutex::new(Store::memory_db().unwrap()));
        let (thread, run_id) = {
            let s = store.lock().unwrap();
            let thread = s.create_thread("open failure", "claude", None).unwrap();
            let run_id = sequence_core::runs::RunRegistry::default().run_id(thread, "claude");
            s.add_run_message(&run_id, thread, "user", "text", "do the work")
                .unwrap();
            s.set_status(thread, "running").unwrap();
            (thread, run_id)
        };
        let events = Arc::new(Mutex::new(Vec::new()));
        let sink = events.clone();
        let emit: Emit = Arc::new(move |event| {
            sink.lock().unwrap().push(event);
            true
        });
        let (failure, notice) = finalize_open_failure(
            store.clone(),
            thread,
            &run_id,
            "claude",
            None,
            "provider refused startup",
            &emit,
        )
        .await;
        assert!(failure.contains("provider refused startup"));
        assert_eq!(
            notice.summary.run_status,
            sequence_core::settle::RunStatus::Failed
        );
        assert_ne!(
            notice.summary.verdict,
            sequence_core::settle::SettleVerdict::Verified
        );
        assert!(events
            .lock()
            .unwrap()
            .iter()
            .any(|event| matches!(event, AgentEvent::Error { .. })));
        assert!(events
            .lock()
            .unwrap()
            .iter()
            .any(|event| matches!(event, AgentEvent::Exit { code: Some(1), .. })));
        let s = store.lock().unwrap();
        assert_eq!(s.thread(thread).unwrap().unwrap().status, "failed");
        let snapshot = s.run_proof_snapshot(&run_id, thread).unwrap();
        assert!(snapshot.messages.iter().any(|m| m.kind == "error"));
        assert!(snapshot.messages.iter().any(|m| m.kind == "exit"));
    }

    /// A start failure's first line is the plain one the card shows; the raw provider error stays on
    /// the second line for the tooltip and the run's evidence.
    /// Every provider's lost sign-in is told in one place. The worded line names its agent (the error
    /// card's Sign in goes there), the provider's raw words fall back to the turn's agent, and no other failure counts.
    #[test]
    fn signed_out_names_the_agent_for_every_provider() {
        let raw = "unexpected status 401 Unauthorized: Missing bearer or basic authentication in header, request id: req_1";
        let kinds: Vec<String> = sequence_core::detect::KNOWN
            .iter()
            .map(|(k, _, _)| k.to_string())
            .collect();
        assert!(kinds.len() > 3, "{kinds:?}");
        for k in &kinds {
            let worded = start_failure(k, raw);
            let got = signed_out("", &worded).expect(k);
            assert_eq!(signed_out_line(&got), signed_out_line(k), "{k}: {worded}");
            assert!(worded.starts_with(&signed_out_line(k)), "{worded}");
        }
        assert_eq!(
            signed_out("codex", raw).as_deref(),
            Some("codex"),
            "raw words: the turn's own agent"
        );
        assert_eq!(
            signed_out("codex", &start_failure("codex", "protocol error")),
            None,
            "control: no sign-in"
        );
        assert_eq!(
            signed_out("", raw),
            None,
            "raw words and no agent: nobody to name"
        );
    }

    #[test]
    fn a_start_failure_says_it_plainly_and_keeps_the_why() {
        for (reason, first) in [
            (
                "protocol: the agent exited before it started: Error 401: authentication_error",
                "Claude is signed out. Connect it in Settings.",
            ),
            (
                "spawn failed: No such file or directory (os error 2)",
                "Claude is not installed.",
            ),
            (
                "timed out waiting for ACP initialize",
                "Claude did not answer in time.",
            ),
            ("session closed", "Claude stopped before it could answer."),
            ("something odd", "Claude could not start."),
        ] {
            let f = start_failure("Claude", reason);
            assert_eq!(f.lines().next().unwrap(), first, "{reason}");
            assert!(f.contains(reason), "the why stays: {f}");
        }
        // 1169: a refused folder is said in its one sentence, never as the agent's failure.
        let refused = sequence_core::runfolder::REFUSED;
        assert_eq!(start_failure("Codex", refused), refused);
    }

    #[tokio::test]
    async fn open_failure_reports_evidence_persistence_errors_and_never_claims_success() {
        let store = Arc::new(Mutex::new(Store::memory_db().unwrap()));
        let events = Arc::new(Mutex::new(Vec::new()));
        let sink = events.clone();
        let emit: Emit = Arc::new(move |event| {
            sink.lock().unwrap().push(event);
            true
        });
        let (failure, notice) = finalize_open_failure(
            store,
            i64::MAX,
            "missing-thread-run",
            "codex",
            None,
            "provider refused startup",
            &emit,
        )
        .await;
        assert!(
            failure.contains("failure evidence could not be saved"),
            "{failure}"
        );
        assert_eq!(
            notice.summary.run_status,
            sequence_core::settle::RunStatus::Failed
        );
        assert_ne!(
            notice.summary.verdict,
            sequence_core::settle::SettleVerdict::Verified
        );
    }
}

#[cfg(test)]
mod turn_tests {
    use super::{
        record_recall_best_effort, record_turn, turn_folder, turn_reader, turn_role, NO_PROJECT,
    };
    use sequence_core::Store;

    /// UI wave 2 slice 15: a turn reads memory as its own folder (in the form the turn resolved it to) and its own chat.
    #[test]
    fn a_turn_gets_its_own_folder_s_and_chat_s_notes_and_nothing_of_another_workspace() {
        let s = Store::memory_db().unwrap();
        let (a, b) = (r"C:\w\acme\app", r"C:\w\globex\site");
        let ta = s
            .create_thread_as("Acme", "claude", None, "chat", Some(a))
            .unwrap();
        let tb = s
            .create_thread_as("Globex", "claude", None, "chat", Some(b))
            .unwrap();
        // Two runs with no folder (automations), each a chat of its own.
        let n1 = s
            .create_thread_as("Nightly", "claude", None, "automation", None)
            .unwrap();
        let n2 = s
            .create_thread_as("Weekly", "claude", None, "automation", None)
            .unwrap();
        for (t, key) in [
            (ta, "acme"),
            (tb, "globex"),
            (n1, "nightly"),
            (n2, "weekly"),
        ] {
            let tags = s.memory_tags_for_thread(t).unwrap();
            s.remember_tagged("workspace", key, "deploy notes", "claude", &tags)
                .unwrap();
        }
        s.remember_tagged(
            "workspace",
            "tone",
            "short answers",
            "you",
            &Default::default(),
        )
        .unwrap();
        let given = |t: i64, folder: Option<&str>| -> Vec<String> {
            let r = s
                .recall_turn_for("deploy", 24_000, &turn_reader(&s, t, folder))
                .unwrap();
            let mut k: Vec<String> = r.items().into_iter().map(|m| m.key).collect();
            k.sort();
            k
        };
        // The folder as `start_turn` resolves it (`canonicalize`: `\\?\` on Windows).
        assert_eq!(given(ta, Some(r"\\?\C:\w\acme\app")), ["acme", "tone"]);
        assert_eq!(given(tb, Some(b)), ["globex", "tone"]);
        assert_eq!(given(n1, None), ["nightly", "tone"]);
        assert_eq!(given(n2, None), ["tone", "weekly"]);
        // A thread the store does not know reads as the folder alone.
        assert_eq!(given(9999, Some(a)), ["acme", "tone"]);
        assert_eq!(given(9999, None), ["tone"]);
    }

    #[test]
    fn a_turn_on_a_mentioned_agent_is_marked_with_who_answered_it() {
        let s = Store::memory_db().unwrap();
        let t = s.create_thread("Landing page", "claude", None).unwrap();
        record_turn(&s, t, "claude", "draft the copy").unwrap();
        record_turn(&s, t, "codex", "@codex build the page").unwrap();
        let rows: Vec<(String, String, serde_json::Value)> = s
            .messages(t, 0, 10)
            .unwrap()
            .into_iter()
            .map(|m| {
                let body =
                    crate::json_from_str(&m.body).unwrap_or(serde_json::Value::String(m.body));
                (m.role, m.kind, body)
            })
            .collect();
        let row = |r: &str, k: &str, b: serde_json::Value| (r.to_string(), k.to_string(), b);
        assert_eq!(
            rows,
            [
                row("user", "text", "draft the copy".into()),
                row("user", "text", "@codex build the page".into()),
                row(
                    "agent",
                    "who",
                    serde_json::json!({"type": "who", "agent": "codex"})
                ),
            ]
        );
        // The marker is workbench data: the next prompt carries the conversation only.
        assert_eq!(s.text_messages(t, 10).unwrap().len(), 2);
    }

    #[test]
    fn a_chat_turn_runs_in_its_project_folder_and_never_in_the_apps_own() {
        let some = |s: &str| Some(s.to_string());
        assert_eq!(
            turn_folder(some("C:/p/app"), None, false),
            Ok(some("C:/p/app"))
        );
        // The thread's stored folder when the UI names none (a chat restored from the store).
        assert_eq!(
            turn_folder(None, some("C:/p/site"), false),
            Ok(some("C:/p/site"))
        );
        assert_eq!(
            turn_folder(some(" "), some("C:/p/site"), false),
            Ok(some("C:/p/site"))
        );
        // Neither: the person is asked to pick one; the run does not fall back to the app's folder.
        assert_eq!(turn_folder(None, None, false), Err(NO_PROJECT.to_string()));
        assert_eq!(
            turn_folder(some(""), some(""), false),
            Err(NO_PROJECT.to_string())
        );
        // An automation keeps the working directory it always had.
        assert_eq!(turn_folder(None, None, true), Ok(None));
    }

    #[test]
    fn a_turns_role_is_a_preset_brief_or_none() {
        assert!(turn_role(Some("Coding"))
            .unwrap()
            .unwrap()
            .contains("coding"));
        assert!(turn_role(Some("image"))
            .unwrap()
            .unwrap()
            .contains("image generation"));
        for none in [None, Some(""), Some("Auto"), Some("auto")] {
            assert_eq!(turn_role(none), Ok(None), "{none:?}");
        }
        assert!(turn_role(Some("pirate")).is_err());
    }

    #[test]
    fn a_recall_that_cannot_be_stored_does_not_abort_the_turn() {
        let s = Store::memory_db().unwrap();
        // Changed contract (ticket 1556): turn recalls record `mem_entries` ids, so the note is a layered one.
        let note = s
            .mem_remember(
                &sequence_core::memlayers::Who::Person("me".into()),
                &sequence_core::memlayers::Place::default(),
                sequence_core::memlayers::Layer::Person,
                "body",
                &sequence_core::memlayers::MemOpts::default(),
            )
            .unwrap()
            .id;
        let t = s.create_thread("t", "claude", None).unwrap();
        assert!(record_recall_best_effort(&s, t, &[(note, "match", true)]));
        assert_eq!(s.last_recall(t).unwrap().len(), 1, "positive control");
        // A thread that does not exist violates the foreign key: the error is logged, not returned.
        assert!(!record_recall_best_effort(
            &s,
            9999,
            &[(note, "match", true)]
        ));
    }
}

#[cfg(test)]
mod peer_run_tests {
    use super::{start_turn, Api, Turn};
    use sequence_core::approval::{ApprovalHub, Decision, Mode};
    use sequence_core::sync::Mutex;
    use sequence_core::{AgentEvent, Store};
    use serde_json::{json, Value};
    use std::sync::Arc;
    use std::time::{Duration, Instant};

    type Page = Arc<Mutex<Vec<(String, Value)>>>;

    /// The goal is wired in the back end: the thread's active goal is in front of
    /// the turn's request in the prompt the agent gets; a thread without one gets the request alone.
    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn the_threads_goal_goes_into_its_turns_prompt() {
        use sequence_core::goals::{GoalStep, StepState};
        let (hub, _asks) = ApprovalHub::new(Mode::Skip);
        let dir = std::env::temp_dir().join(format!("seq-goal-prompt-{}", std::process::id()));
        std::fs::create_dir_all(dir.join("project")).unwrap();
        let folder = dir.join("project").to_string_lossy().into_owned();
        let store = Arc::new(Mutex::new(Store::memory_db().unwrap()));
        let app = Api {
            store: store.clone(),
            trace_db_path: None,
            hub: hub.clone(),
            socket: dir.join("approvals.sock"),
            runs: Arc::default(),
            events: Arc::new(crate::NoEvents),
            live: std::sync::OnceLock::new(),
        };
        let run = |thread: i64| {
            let done: Arc<Mutex<Option<String>>> = Arc::default();
            let d = done.clone();
            let emit: crate::turn::Emit = Arc::new(move |e| {
                if let AgentEvent::Done { summary } = e {
                    *d.lock().unwrap() = Some(summary);
                }
                true
            });
            let turn = Turn {
                thread_id: thread,
                prompt: "ship it".into(),
                agent: "fakegoal".into(),
                mode: Mode::Skip,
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
            (done, start_turn(&app, turn, emit, None))
        };
        let (with, plain) = {
            let s = store.lock().unwrap();
            let with = s
                .create_thread_as("Launch", "fakegoal", None, "chat", Some(&folder))
                .unwrap();
            let step = GoalStep {
                id: String::new(),
                text: "Build the form".into(),
                owner: None,
                state: StepState::Running,
            };
            s.goal_set(with, "Signup form live", vec![step]).unwrap();
            let plain = s
                .create_thread_as("Other", "fakegoal", None, "chat", Some(&folder))
                .unwrap();
            (with, plain)
        };
        for (thread, starts) in [
            (
                with,
                "Prompt was: The goal of this thread: Signup form live\nIts steps:",
            ),
            (plain, "Prompt was: ship it"),
        ] {
            let (done, started) = run(thread);
            started.await.unwrap();
            until("the turn ends", || done.lock().unwrap().is_some()).await;
            let said = done.lock().unwrap().clone().unwrap();
            assert!(said.starts_with(starts), "{said:?}");
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Nova closed under a Pilot's turn after it had delegated (Dec 2). The person's Retry is a fresh session that never
    /// saw that `delegate`, and it started the same work again in a new thread. A fresh session of a thread with side
    /// threads it has not put away is told them first; a thread with none gets its request alone.
    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn a_fresh_turn_is_told_the_side_threads_it_already_started() {
        let (hub, _asks) = ApprovalHub::new(Mode::Skip);
        let dir = std::env::temp_dir().join(format!("seq-open-sides-{}", std::process::id()));
        std::fs::create_dir_all(dir.join("project")).unwrap();
        let folder = dir.join("project").to_string_lossy().into_owned();
        let store = Arc::new(Mutex::new(Store::memory_db().unwrap()));
        let app = Api {
            store: store.clone(),
            trace_db_path: None,
            hub: hub.clone(),
            socket: dir.join("approvals.sock"),
            runs: Arc::default(),
            events: Arc::new(crate::NoEvents),
            live: std::sync::OnceLock::new(),
        };
        let (lead, plain) = {
            let s = store.lock().unwrap();
            let lead = s
                .create_thread_as("Donny", "fakelead", None, "chat", Some(&folder))
                .unwrap();
            let child = s
                .create_thread_as("viewer page", "claude", Some(lead), "chat", Some(&folder))
                .unwrap();
            s.set_status(child, "failed").unwrap();
            let plain = s
                .create_thread_as("Other", "fakelead", None, "chat", Some(&folder))
                .unwrap();
            (lead, plain)
        };
        for (thread, starts) in [
            (lead, "Prompt was: Sub-threads you started earlier"),
            (plain, "Prompt was: ship it"),
        ] {
            let done: Arc<Mutex<Option<String>>> = Arc::default();
            let d = done.clone();
            let emit: crate::turn::Emit = Arc::new(move |e| {
                if let AgentEvent::Done { summary } = e {
                    *d.lock().unwrap() = Some(summary);
                }
                true
            });
            let turn = Turn {
                thread_id: thread,
                prompt: "ship it".into(),
                agent: "fakelead".into(),
                mode: Mode::Skip,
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
            start_turn(&app, turn, emit, None).await.unwrap();
            until("the turn ends", || done.lock().unwrap().is_some()).await;
            let said = done.lock().unwrap().clone().unwrap();
            assert!(said.starts_with(starts), "{said:?}");
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// SURFACES (Nov 23): a guest's prompt on a shared coding thread runs in the owner's thread as one conversation.
    /// The guest's line, kept in the thread when it arrived, is the turn's prompt: it is bound to the run and the
    /// framed prompt the agent reads is not stored beside it. Control: a peer with no kept line stores its prompt.
    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn a_guests_prompt_in_a_shared_thread_is_their_kept_line() {
        let (hub, mut asks) = ApprovalHub::new(Mode::Skip);
        // A guest's run asks the owner for each call (full auto, Dec 4): the owner allows them all.
        let owner = hub.clone();
        tokio::spawn(async move {
            while let Some(q) = asks.recv().await {
                owner.respond(&q.id, sequence_core::approval::Decision::Allow);
            }
        });
        let dir = std::env::temp_dir().join(format!("seq-guest-line-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let folder = dir.to_string_lossy().into_owned();
        let store = Arc::new(Mutex::new(Store::memory_db().unwrap()));
        let app = Api {
            store: store.clone(),
            trace_db_path: None,
            hub: hub.clone(),
            socket: dir.join("approvals.sock"),
            runs: Arc::default(),
            events: Arc::new(crate::NoEvents),
            live: std::sync::OnceLock::new(),
        };
        let thread = {
            let s = store.lock().unwrap();
            let t = s
                .create_thread_as("Signup", "fakeguest", None, "chat", Some(&folder))
                .unwrap();
            let chat = s.ensure_thread_chat(t).unwrap();
            assert_eq!(crate::peers::commands::guest_thread(&s, &chat), Some(t));
            crate::peers::commands::keep_shared_line(&s, &chat, 1, "bo", "Bo", "fix the typo")
                .unwrap();
            t
        };
        for who in ["bo", "ana"] {
            let done: Arc<Mutex<bool>> = Arc::default();
            let d = done.clone();
            let emit: crate::turn::Emit = Arc::new(move |e| {
                if matches!(e, AgentEvent::Done { .. }) {
                    *d.lock().unwrap() = true;
                }
                true
            });
            let turn = Turn {
                thread_id: thread,
                prompt: format!("<peer-message from={who}>fix the typo</peer-message>"),
                agent: "fakeguest".into(),
                mode: Mode::Skip,
                model: None,
                effort: None,
                project: Some(folder.clone()),
                unattended: false,
                role: None,
                peer: true,
                device: false,
                teammate: None,
                class: seq_usage::RunClass::ChatTurn,
            };
            super::start_turn_by(&app, turn, who, emit, None)
                .await
                .unwrap();
            until("the turn ends", || *done.lock().unwrap()).await;
        }
        let users: Vec<String> = store
            .lock()
            .unwrap()
            .messages(thread, 0, 200)
            .unwrap()
            .into_iter()
            .filter(|m| m.role == "user")
            .map(|m| m.body)
            .collect();
        assert_eq!(
            users,
            [
                "fix the typo",
                "<peer-message from=ana>fix the typo</peer-message>"
            ],
            "Bo's turn is their kept line; Ana, with none kept, stores her prompt"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Contract change: every guest prompt in a shared coding thread runs in the owner's thread,
    /// whichever agent or Pilot it calls (#2209 kept a Pilot and another agent on a member thread, so their asks went
    /// where the owner never looks). Controls: a member thread, and a chat that is no thread, keep their own.
    #[test]
    fn every_guest_prompt_in_a_coding_thread_runs_in_the_owners_thread() {
        use crate::peers::commands::guest_thread;
        let s = Store::memory_db().unwrap();
        let t = s
            .create_thread_as("Signup", "claude", None, "chat", None)
            .unwrap();
        let member = s
            .create_thread_as("Signup (peer chat)", "claude", None, "member", None)
            .unwrap();
        assert_eq!(guest_thread(&s, &format!("n{t}")), Some(t));
        assert_eq!(
            guest_thread(&s, &format!("n{member}")),
            None,
            "a member thread"
        );
        assert_eq!(guest_thread(&s, "c1"), None, "a chat that is no thread");
        assert_eq!(
            guest_thread(&s, "n999"),
            None,
            "a thread the store does not know"
        );
    }

    /// A turn in a workspace whose admins' policy cannot be read does not start: the thread says why and who can mend
    /// it. Control: a turn in a thread in no workspace starts and ends.
    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn a_turn_in_a_workspace_whose_policy_cannot_be_read_does_not_start() {
        let (hub, _asks) = ApprovalHub::new(Mode::Skip);
        let dir = std::env::temp_dir().join(format!("seq-ws-unreadable-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let db = dir.join("sequence.db");
        let folder = dir.to_string_lossy().into_owned();
        let store = Arc::new(Mutex::new(Store::open(&db).unwrap()));
        let (studio, home) = {
            let s = store.lock().unwrap();
            let ws = s.create_workspace("Studio", "me").unwrap().id;
            let thread = |name| {
                s.create_thread_as(name, "fakepeer", None, "chat", Some(&folder))
                    .unwrap()
            };
            let studio = thread("Studio");
            s.set_thread_workspace(studio, &ws).unwrap();
            rusqlite::Connection::open(&db)
                .unwrap()
                .execute(
                    "INSERT INTO workspace_policies(workspace, policy, updated_at) VALUES(?1, '{not json', 0)",
                    [&ws],
                )
                .unwrap();
            (studio, thread("Home"))
        };
        let app = Api {
            store: store.clone(),
            trace_db_path: None,
            hub: hub.clone(),
            socket: dir.join("approvals.sock"),
            runs: Arc::default(),
            events: Arc::new(crate::NoEvents),
            live: std::sync::OnceLock::new(),
        };
        let turn = |thread_id| Turn {
            thread_id,
            prompt: "tidy up".into(),
            agent: "fakepeer".into(),
            mode: Mode::Skip,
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
        let unreadable = sequence_core::workspace_rules::UNREADABLE;
        let err = start_turn(&app, turn(studio), Arc::new(|_| true), None)
            .await
            .unwrap_err();
        assert_eq!(err, unreadable);
        let said = store.lock().unwrap().messages(studio, 0, 50).unwrap();
        assert!(
            said.iter().any(|m| m.body == unreadable),
            "the thread says why: {said:?}"
        );
        let (done, ended) = tokio::sync::oneshot::channel();
        start_turn(
            &app,
            turn(home),
            Arc::new(|_| true),
            Some(Box::new(move |_| {
                let _ = done.send(());
            })),
        )
        .await
        .expect("control: a thread in no workspace starts");
        tokio::time::timeout(Duration::from_secs(30), ended)
            .await
            .expect("the turn ends")
            .unwrap();
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// A guest's Pilot asks in a shared coding thread, and the ask is the owner's normal card there: the
    /// approval reaches the owner's thread page and is stored on the owner's thread, never on a member thread. (The
    /// fake asks for a command; where an ask lands does not depend on the tool.)
    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn a_guests_pilot_asks_on_the_owners_thread_as_the_owners_card() {
        let (hub, mut asks) = ApprovalHub::new(Mode::Auto);
        let dir = std::env::temp_dir().join(format!("seq-guest-pilot-ask-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let folder = dir.to_string_lossy().into_owned();
        let store = Arc::new(Mutex::new(Store::memory_db().unwrap()));
        let (owner, chat) = {
            let s = store.lock().unwrap();
            let t = s
                .create_thread_as("Signup", "fakepeer", None, "chat", Some(&folder))
                .unwrap();
            let wren: sequence_core::teammates::Teammate = serde_json::from_value(
                json!({ "id": "wren", "name": "Wren", "agent": "fakepeer" }),
            )
            .unwrap();
            s.put_teammate(&wren).unwrap();
            (t, s.ensure_thread_chat(t).unwrap())
        };
        let thread = crate::peers::commands::guest_thread(&store.lock().unwrap(), &chat)
            .expect("the guest's Pilot runs in the owner's thread");
        assert_eq!(thread, owner);
        let app = Api {
            store: store.clone(),
            trace_db_path: None,
            hub: hub.clone(),
            socket: dir.join("approvals.sock"),
            runs: Arc::default(),
            events: Arc::new(crate::NoEvents),
            live: std::sync::OnceLock::new(),
        };
        let page: Page = Arc::default();
        let p = page.clone();
        let emit = crate::peers::commands::peer_emit(
            thread,
            move |n, v| p.lock().unwrap().push((n.to_string(), v)),
            |_| {},
        );
        let turn = Turn {
            thread_id: thread,
            prompt: "<peer-message from=bo>@Wren make the page</peer-message>".into(),
            agent: "fakepeer".into(),
            mode: Mode::Ask,
            model: None,
            effort: None,
            project: Some(folder),
            unattended: false,
            role: None,
            peer: true,
            device: false,
            teammate: Some("wren".into()),
            class: seq_usage::RunClass::ChatTurn,
        };
        start_turn(&app, turn, emit, None).await.unwrap();
        let q = tokio::time::timeout(Duration::from_secs(30), asks.recv())
            .await
            .expect("the guest's Pilot asks instead of being refused")
            .unwrap();
        until("the card reaches the owner's thread", || {
            page_event(&page, "approval").is_some()
        })
        .await;
        let ev = page_event(&page, "approval").unwrap();
        assert_eq!(ev["thread_id"], owner, "the card is on the owner's thread");
        assert_eq!(ev["event"]["id"], json!(q.id));
        let on = |t: i64| {
            store
                .lock()
                .unwrap()
                .messages(t, 0, 200)
                .unwrap()
                .into_iter()
                .any(|m| m.kind == "approval" && m.body.contains(&q.id))
        };
        assert!(on(owner), "stored on the owner's thread");
        hub.respond(&q.id, Decision::Allow);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_kept_line_is_taken_once_and_only_by_its_speaker() {
        use crate::peers::commands::{keep_shared_line, take_kept_line};
        let s = Store::memory_db().unwrap();
        let t = s
            .create_thread_as("Signup", "claude", None, "chat", None)
            .unwrap();
        let chat = s.ensure_thread_chat(t).unwrap();
        let (_, _, line) = keep_shared_line(&s, &chat, 1, "bo", "Bo", "fix the typo").unwrap();
        assert_eq!(take_kept_line(&s, t, "ana"), None, "not Ana's");
        assert_eq!(take_kept_line(&s, t, "bo"), Some(line));
        assert_eq!(take_kept_line(&s, t, "bo"), None, "once");
    }

    /// A peer's person id is never stored as "me" (the store's word for this computer's own person), whatever case or
    /// spaces it came with: a received line from "Me " is kept as "me-2", its member is "me-2", the friend's turn on it
    /// takes it, and the memory pass never files it as the owner's words.
    #[test]
    fn a_peer_line_from_me_is_kept_as_me_2_and_never_the_owners() {
        use crate::peers::commands::{keep_shared_line, take_kept_line};
        let s = Store::memory_db().unwrap();
        let t = s
            .create_thread_as("Signup", "claude", None, "chat", None)
            .unwrap();
        let chat = s.ensure_thread_chat(t).unwrap();
        keep_shared_line(&s, &chat, 1, " Me ", "Me", "I prefer tabs everywhere").unwrap();
        assert_eq!(
            s.last_prompt_author(t)
                .unwrap()
                .and_then(|(a, _)| a)
                .as_deref(),
            Some("me-2")
        );
        let members: Vec<String> = s
            .chat_members(&chat)
            .unwrap()
            .into_iter()
            .map(|m| m.id)
            .collect();
        assert!(
            members.contains(&"me-2".to_string())
                && !members.iter().any(|m| m.trim().eq_ignore_ascii_case("me")),
            "{members:?}"
        );
        assert!(
            take_kept_line(&s, t, &seq_peer::peer_person_id(" Me ")).is_some(),
            "the friend's turn takes its line"
        );
        let ask = s
            .mem_facts_ask(t)
            .unwrap()
            .expect("the memory pass reads the line");
        assert!(
            ask.lines.iter().all(|l| l.who != "me"),
            "filed as the owner's"
        );
    }

    async fn until(what: &str, mut done: impl FnMut() -> bool) {
        let t = Instant::now();
        while !done() {
            assert!(
                t.elapsed() < Duration::from_secs(30),
                "never happened: {what}"
            );
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    }

    fn page_event(page: &Page, kind: &str) -> Option<Value> {
        page.lock()
            .unwrap()
            .iter()
            .find(|(n, v)| n == "thread://event" && v["event"]["type"] == kind)
            .map(|(_, v)| v.clone())
    }

    /// A peer prompt in Ask mode (the fake agent asks to run `git fetch`, the app's run path with its approvals hub):
    /// the question is stored on the agent's member thread here and reaches this machine's page as the same
    /// `thread://event` approval a side thread's run sends, which the chat renders as its approval card. Nothing
    /// answers it but this person: not the chat's mode switch (control: their own run is allowed at once). Their answer
    /// resolves it.
    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn a_peer_runs_tool_call_waits_on_the_member_thread_for_this_persons_answer() {
        let (hub, mut asks) = ApprovalHub::new(Mode::Auto);
        hub.set_run_mode("own-run", Mode::Auto);
        let fetch = json!({ "command": "git fetch" });
        assert_eq!(
            hub.request("own-run", "Bash", fetch.clone()).await,
            Decision::Allow,
            "control: this person's own run runs it"
        );
        let dir = std::env::temp_dir().join(format!("seq-w16-peer-run-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let folder = dir.to_string_lossy().into_owned();
        let store = Arc::new(Mutex::new(Store::memory_db().unwrap()));
        let thread = store
            .lock()
            .unwrap()
            .create_thread_as(
                "Docs (peer chat)",
                "fakepeer",
                None,
                "member",
                Some(&folder),
            )
            .unwrap();
        let app = Api {
            store: store.clone(),
            trace_db_path: None,
            hub: hub.clone(),
            socket: dir.join("approvals.sock"),
            runs: Arc::default(),
            events: Arc::new(crate::NoEvents),
            live: std::sync::OnceLock::new(),
        };
        let page: Page = Arc::default();
        let glue: Arc<Mutex<Vec<AgentEvent>>> = Arc::default();
        let (p, g) = (page.clone(), glue.clone());
        let emit = crate::peers::commands::peer_emit(
            thread,
            move |n, v| p.lock().unwrap().push((n.to_string(), v)),
            move |e| g.lock().unwrap().push(e),
        );
        let turn = Turn {
            thread_id: thread,
            prompt: "check the remote".into(),
            agent: "fakepeer".into(),
            mode: Mode::Ask,
            model: None,
            effort: None,
            project: Some(folder),
            unattended: false,
            role: None,
            peer: true,
            device: false,
            teammate: None,
            class: seq_usage::RunClass::ChatTurn,
        };
        start_turn(&app, turn, emit, None).await.unwrap();
        let q = tokio::time::timeout(Duration::from_secs(30), asks.recv())
            .await
            .expect("the run asks")
            .unwrap();
        assert_eq!((q.tool.as_str(), &q.input), ("Bash", &fetch));
        assert!(hub.is_peer(&q.run_id));
        until("the approval reaches the page", || {
            page_event(&page, "approval").is_some()
        })
        .await;
        let ev = page_event(&page, "approval").unwrap();
        assert_eq!(ev["thread_id"], thread);
        assert_eq!(ev["event"]["id"], json!(q.id));
        assert_eq!(
            ev["event"]["input"], fetch,
            "this person sees what they approve"
        );
        let stored: Vec<(String, String)> = store
            .lock()
            .unwrap()
            .messages(thread, 0, 200)
            .unwrap()
            .into_iter()
            .map(|m| (m.kind, m.body))
            .collect();
        assert!(
            stored
                .iter()
                .any(|(k, b)| k == "approval" && b.contains(&q.id)),
            "stored on the member thread: {stored:?}"
        );
        // peer_emit publishes to the page before calling the chat glue.
        until("the same approval reaches the chat glue", || {
            glue.lock()
                .unwrap()
                .iter()
                .any(|e| matches!(e, AgentEvent::Approval { id, .. } if *id == q.id))
        })
        .await;
        // Nothing answers for this person.
        hub.set_mode(Mode::Skip);
        assert_eq!(hub.run_mode(&q.run_id), Mode::Ask);
        tokio::time::sleep(Duration::from_millis(300)).await;
        assert!(
            hub.pending_ids().contains(&q.id),
            "never approved by itself"
        );
        assert!(page_event(&page, "approval_resolved").is_none());
        // Their answer.
        assert!(hub.respond(&q.id, Decision::Deny));
        until("the answer reaches the page", || {
            page_event(&page, "approval_resolved").is_some()
        })
        .await;
        let r = page_event(&page, "approval_resolved").unwrap();
        assert_eq!(r["event"]["decision"], "deny");
        until("the run ends", || page_event(&page, "done").is_some()).await;
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// The person's own linked computer is the person: its prompt runs in full auto here whatever mode it carries (a link
    /// is admitted on Ask), so the agent's `git fetch` runs with no question. Control: the same prompt from a friend
    /// asks (`a_peer_runs_tool_call_waits_on_the_member_thread_for_this_persons_answer`).
    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn a_linked_computers_prompt_runs_in_full_auto_whatever_its_mode() {
        let (hub, mut asks) = ApprovalHub::new(Mode::Ask);
        let dir = std::env::temp_dir().join(format!("seq-linked-full-auto-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let folder = dir.to_string_lossy().into_owned();
        let store = Arc::new(Mutex::new(Store::memory_db().unwrap()));
        let thread = store
            .lock()
            .unwrap()
            .create_thread_as("Docs (laptop)", "fakepeer", None, "member", Some(&folder))
            .unwrap();
        let app = Api {
            store: store.clone(),
            trace_db_path: None,
            hub: hub.clone(),
            socket: dir.join("approvals.sock"),
            runs: Arc::default(),
            events: Arc::new(crate::NoEvents),
            live: std::sync::OnceLock::new(),
        };
        let page: Page = Arc::default();
        let p = page.clone();
        let emit = crate::peers::commands::peer_emit(
            thread,
            move |n, v| p.lock().unwrap().push((n.to_string(), v)),
            |_| {},
        );
        let turn = Turn {
            thread_id: thread,
            prompt: "check the remote".into(),
            agent: "fakepeer".into(),
            mode: Mode::Ask,
            model: None,
            effort: None,
            project: Some(folder),
            unattended: false,
            role: None,
            peer: true,
            device: true,
            teammate: None,
            class: seq_usage::RunClass::ChatTurn,
        };
        start_turn(&app, turn, emit, None).await.unwrap();
        until("the run ends", || page_event(&page, "done").is_some()).await;
        assert!(asks.try_recv().is_err(), "nothing was asked");
        assert!(
            page_event(&page, "approval").is_none(),
            "no card reached the page"
        );
        let events: Vec<Value> = page
            .lock()
            .unwrap()
            .iter()
            .map(|(_, v)| v.clone())
            .collect();
        assert!(
            events.iter().any(|v| v["event"]["type"] == "step"
                && v.to_string().contains("git fetch")
                && v["event"]["status"] == "done"),
            "the agent's git fetch ran: {events:?}"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }
}

#[cfg(test)]
mod fake_agent_tests {
    use super::fake_agent_for;
    use std::path::PathBuf;

    // Changed contract (wave 25): with no CLI found, a release build used to run tests/fixtures/fake-agent from the path
    // baked in at build time and show a canned conversation as if an agent had answered. It is now reachable only in a
    // debug build or with SEQUENCE_FAKE_AGENT set explicitly ("1" for the fixture, or a path to another fake).
    #[test]
    fn a_release_build_with_no_cli_has_no_fake_agent() {
        assert_eq!(fake_agent_for(None, false), None, "release, no env: refuse");
        assert_eq!(
            fake_agent_for(Some(""), false),
            None,
            "an empty value is not an opt-in"
        );
        assert_eq!(fake_agent_for(Some("0"), false), None, "0 is off");
        // Positive controls: each way in still works.
        assert!(
            fake_agent_for(None, true).is_some(),
            "a debug build keeps the fixture"
        );
        let one = fake_agent_for(Some("1"), false).expect("=1 opts in");
        assert!(one.to_string_lossy().contains("fake-agent"), "{one:?}");
        assert_eq!(
            fake_agent_for(Some("C:/x/other-fake.cmd"), false),
            Some(PathBuf::from("C:/x/other-fake.cmd")),
            "a path opts in with that fake"
        );
        assert_eq!(
            fake_agent_for(Some("0"), true),
            None,
            "0 turns a debug build's fake off too"
        );
    }
}

#[cfg(test)]
mod automation_run_tests {
    use super::{automation_terminal_result, automation_turn, stop_automation_run_and_wait};

    /// Ticket 32: an automation's turn is recorded as an automation (not a chat turn), and stays unattended and in Ask.
    #[test]
    fn an_automations_turn_is_recorded_as_an_automation() {
        let t = automation_turn(
            7,
            "weekly review".into(),
            "claude".into(),
            Some("C:/p".into()),
            None,
        );
        assert_eq!(t.class, seq_usage::RunClass::Automation);
        assert!(t.unattended && !t.peer);
        assert_eq!(t.mode, sequence_core::approval::Mode::Ask);
        assert_eq!((t.thread_id, t.agent.as_str()), (7, "claude"));
    }

    /// Ticket 1042: a Pilot on full autonomy is judged in Skip in its DM (which hands the turn Ask), so an ordinary tool
    /// call raises no card; any other Pilot keeps the turn's mode.
    #[test]
    fn a_full_autonomy_pilots_direct_turn_runs_in_skip_with_no_prompt() {
        use super::direct_turn_mode;
        use sequence_core::approval::Mode;
        let mate = |profile: serde_json::Value| {
            serde_json::from_value::<sequence_core::teammates::Teammate>(profile).unwrap()
        };
        let free = mate(
            serde_json::json!({"id":"free","name":"Free","agent":"claude","permission":"full_autonomy"}),
        );
        let mode = direct_turn_mode(Mode::Ask, Some(&free));
        assert_eq!(mode, Mode::Skip);
        let actor = mate(
            serde_json::json!({"id":"actor","name":"Actor","agent":"claude","permission":"act_then_tell","approval":"auto"}),
        );
        assert_eq!(
            super::pilot_run_mode(&actor),
            Mode::Auto,
            "the profile's Auto mode is the DM's mode"
        );
        let asks = mate(
            serde_json::json!({"id":"a","name":"A","agent":"claude","permission":"ask_first"}),
        );
        assert_eq!(direct_turn_mode(Mode::Ask, Some(&asks)), Mode::Ask);
        assert_eq!(direct_turn_mode(Mode::Auto, None), Mode::Auto);
    }

    #[test]
    fn the_mode_picked_for_an_agent_wins_over_the_chats_and_full_autonomy_stays_skip() {
        use super::chat_turn_mode;
        use sequence_core::approval::Mode;
        let s = sequence_core::Store::memory_db().unwrap();
        assert_eq!(
            chat_turn_mode(&s, "claude", Mode::Auto, None),
            Mode::Auto,
            "none picked"
        );
        let key = crate::agents::mode_key("claude");
        for (picked, runs) in [
            ("edits", Mode::Edits),
            ("skip", Mode::Skip),
            ("auto", Mode::Auto),
        ] {
            s.set_kv(&key, picked).unwrap();
            assert_eq!(
                chat_turn_mode(&s, "claude", Mode::Ask, None),
                runs,
                "{picked}"
            );
            assert_eq!(
                chat_turn_mode(&s, "codex", Mode::Ask, None),
                Mode::Ask,
                "another agent's pick"
            );
        }
        // Contract change (a level routes to that agent's own permission system): Plan is Claude
        // Code's own level, and its turns ask.
        s.set_kv(&key, "plan").unwrap();
        assert_eq!(chat_turn_mode(&s, "claude", Mode::Auto, None), Mode::Ask);
        // A value from before (a CLI's own spelling) or one written past the setter follows the chat.
        for old in ["acceptEdits", "bypassPermissions", "ask", ""] {
            s.set_kv(&key, old).unwrap();
            assert_eq!(
                chat_turn_mode(&s, "claude", Mode::Auto, None),
                Mode::Auto,
                "{old}"
            );
        }
        s.set_kv(&key, "edits").unwrap();
        let free = serde_json::from_value::<sequence_core::teammates::Teammate>(
            serde_json::json!({"id":"free","name":"Free","agent":"claude","permission":"full_autonomy"}),
        )
        .unwrap();
        assert_eq!(
            chat_turn_mode(&s, "claude", Mode::Ask, Some(&free)),
            Mode::Skip
        );
    }

    /// Access is requested when the person starts typing in the chat box. Full access given
    /// up front runs the thread's turns in Skip, so nothing asks mid-turn; "keep asking" and an unasked thread keep the
    /// chat's mode, another thread is untouched, and a read-only Pilot stays read-only.
    #[test]
    fn full_access_given_while_typing_runs_that_threads_turns_in_skip() {
        use super::thread_turn_mode;
        use sequence_core::approval::Mode;
        let s = sequence_core::Store::memory_db().unwrap();
        let (t, other) = (
            s.create_thread("a", "claude", None).unwrap(),
            s.create_thread("b", "claude", None).unwrap(),
        );
        assert_eq!(
            thread_turn_mode(&s, t, "claude", Mode::Auto, None),
            Mode::Auto,
            "unasked"
        );
        s.set_thread_access(t, false).unwrap();
        assert_eq!(
            thread_turn_mode(&s, t, "claude", Mode::Auto, None),
            Mode::Auto,
            "keep asking"
        );
        s.set_thread_access(t, true).unwrap();
        assert_eq!(
            thread_turn_mode(&s, t, "claude", Mode::Auto, None),
            Mode::Skip,
            "full access"
        );
        assert_eq!(
            thread_turn_mode(&s, other, "claude", Mode::Ask, None),
            Mode::Ask,
            "another thread"
        );
        let reader = serde_json::from_value::<sequence_core::teammates::Teammate>(
            serde_json::json!({"id":"r","name":"R","agent":"claude","permission":"read_only"}),
        )
        .unwrap();
        assert_eq!(
            thread_turn_mode(&s, t, "claude", Mode::Ask, Some(&reader)),
            Mode::Ask,
            "read only stays"
        );
    }

    /// Ticket 311: an automation that names a pilot is that pilot's run, held in the mode the
    /// owner set on its profile; one with no pilot keeps Ask.
    #[test]
    fn an_automation_runs_as_its_pilot_in_the_pilots_mode() {
        use super::{judge_unattended, pilot_run_mode};
        use sequence_core::approval::{ApprovalHub, Mode};
        let mate = |profile: serde_json::Value| {
            serde_json::from_value::<sequence_core::teammates::Teammate>(profile).unwrap()
        };
        let auto = mate(
            serde_json::json!({"id":"atlas","name":"Atlas","agent":"claude","permission":"act_then_tell","approval":"auto"}),
        );
        assert_eq!(pilot_run_mode(&auto), Mode::Auto);
        let free = mate(
            serde_json::json!({"id":"free","name":"Free","agent":"claude","permission":"full_autonomy","approval":"skip"}),
        );
        assert_eq!(pilot_run_mode(&free), Mode::Skip);
        let plain = mate(serde_json::json!({"id":"p","name":"P","agent":"claude"}));
        assert_eq!(pilot_run_mode(&plain), Mode::Ask);
        let t = automation_turn(
            7,
            "weekly review".into(),
            "claude".into(),
            Some("C:/p".into()),
            Some(&auto),
        );
        assert_eq!((t.mode, t.teammate.as_deref()), (Mode::Auto, Some("atlas")));
        // Held, not declined: what Auto still asks waits for the owner instead of hanging the run.
        let (hub, _asks) = ApprovalHub::new(Mode::Ask);
        judge_unattended(&hub, "a", t.class, t.mode, 1_000);
        assert!(hub.is_held("a") && hub.is_unattended("a"));
        assert_eq!(hub.run_mode("a"), Mode::Auto);
        judge_unattended(&hub, "q", seq_usage::RunClass::Automation, Mode::Ask, 1_000);
        assert_eq!(hub.run_mode("q"), Mode::Ask);
    }

    /// Ticket 311: `data.pilot` names a teammate of the person's; a missing or stale one runs as a
    /// plain agent (Ask), never as the pilot it cannot find.
    #[test]
    fn an_automation_mate_is_the_named_teammate_or_none() {
        use super::automation_mate;
        let store = sequence_core::sync::Mutex::new(sequence_core::Store::memory_db().unwrap());
        store
            .lock()
            .unwrap()
            .put_teammate(
                &serde_json::from_value(
                    serde_json::json!({"id":"atlas","name":"Atlas","agent":"claude"}),
                )
                .unwrap(),
            )
            .unwrap();
        let mate = |data: serde_json::Value| automation_mate(&store, &data).map(|t| t.id);
        assert_eq!(
            mate(serde_json::json!({"pilot":"atlas"})).as_deref(),
            Some("atlas")
        );
        assert_eq!(
            mate(serde_json::json!({"pilot":"Atlas"})).as_deref(),
            Some("atlas")
        );
        assert!(mate(serde_json::json!({"pilot":"gone"})).is_none());
        assert!(mate(serde_json::json!({"pilot":null})).is_none());
        assert!(mate(serde_json::json!({})).is_none());
    }
    use sequence_core::runs::RunRegistry;
    use std::sync::{
        atomic::{AtomicUsize, Ordering},
        Arc,
    };
    use std::time::Duration;

    #[tokio::test]
    async fn a_lost_heartbeat_stops_the_registered_fake_process_before_the_next_run() {
        let runs = RunRegistry::default();
        let active = Arc::new(AtomicUsize::new(0));
        let thread_id = 41;
        let actual_run_id = runs.run_id(thread_id, "fake-agent");
        let (stop, stopped) = tokio::sync::oneshot::channel();
        let (started, is_started) = tokio::sync::oneshot::channel();
        let (done, mut process_done) = tokio::sync::oneshot::channel();
        runs.register(&actual_run_id, thread_id, stop);
        let process_active = active.clone();
        let process = tokio::spawn(async move {
            process_active.fetch_add(1, Ordering::SeqCst);
            let _ = started.send(());
            let _ = stopped.await;
            process_active.fetch_sub(1, Ordering::SeqCst);
            let _ = done.send(());
        });
        is_started.await.unwrap();

        // This is the regression: a second allocation used to be handed to stop_run, leaving the
        // registered child alive after its durable lease had already been lost.
        let stale_run_id = runs.run_id(thread_id, "fake-agent");
        runs.stop_run(&stale_run_id);
        assert_eq!(active.load(Ordering::SeqCst), 1, "wrong ID cannot stop it");

        stop_automation_run_and_wait(&runs, &actual_run_id, &mut process_done).await;
        tokio::time::timeout(Duration::from_secs(2), process)
            .await
            .expect("heartbeat failure stops the registered fake process")
            .unwrap();
        assert_eq!(active.load(Ordering::SeqCst), 0);
        assert_eq!(
            automation_terminal_result(
                Some("Automation claim is no longer active".into()),
                Some(("completed", "late success Exit".into())),
            ),
            ("failed", "Automation claim is no longer active".into()),
            "a late successful exit cannot override lease loss"
        );

        // The scheduler may now promote another occurrence; the old process is gone before it starts.
        let (next_stop, next_stopped) = tokio::sync::oneshot::channel();
        let (next_started, is_next_started) = tokio::sync::oneshot::channel();
        let (next_done, mut next_done_rx) = tokio::sync::oneshot::channel();
        let next_id = runs.run_id(thread_id, "fake-agent");
        runs.register(&next_id, thread_id, next_stop);
        let next_active = active.clone();
        let next_process = tokio::spawn(async move {
            next_active.fetch_add(1, Ordering::SeqCst);
            let _ = next_started.send(());
            let _ = next_stopped.await;
            next_active.fetch_sub(1, Ordering::SeqCst);
            let _ = next_done.send(());
        });
        is_next_started.await.unwrap();
        assert_eq!(active.load(Ordering::SeqCst), 1, "no overlapping process");
        stop_automation_run_and_wait(&runs, &next_id, &mut next_done_rx).await;
        next_process.await.unwrap();
        assert_eq!(active.load(Ordering::SeqCst), 0);
    }
}

/// A session whose next prompt goes as written ([`seq_providers::Session::prompt_as_written`]): an agent's own command.
/// Once; every later prompt is an ordinary one.
struct AsWritten {
    inner: Box<dyn seq_providers::Session>,
    once: bool,
}

#[async_trait::async_trait]
impl seq_providers::Session for AsWritten {
    fn id(&self) -> Option<String> {
        self.inner.id()
    }
    fn events(&mut self) -> &mut tokio::sync::mpsc::Receiver<AgentEvent> {
        self.inner.events()
    }
    async fn prompt(&mut self, text: &str) -> seq_providers::Result<()> {
        if std::mem::take(&mut self.once) {
            return self.inner.prompt_as_written(text).await;
        }
        self.inner.prompt(text).await
    }
    async fn prompt_as_written(&mut self, text: &str) -> seq_providers::Result<()> {
        self.once = false;
        self.inner.prompt_as_written(text).await
    }
    async fn steer(&mut self, text: &str) -> seq_providers::Result<()> {
        self.inner.steer(text).await
    }
    async fn interrupt(&mut self) -> seq_providers::Result<()> {
        self.inner.interrupt().await
    }
    async fn respond(
        &mut self,
        approval_id: &str,
        decision: seq_providers::Decision,
    ) -> seq_providers::Result<()> {
        self.inner.respond(approval_id, decision).await
    }
    async fn respond_with(
        &mut self,
        approval_id: &str,
        decision: seq_providers::Decision,
        message: Option<&str>,
    ) -> seq_providers::Result<()> {
        self.inner
            .respond_with(approval_id, decision, message)
            .await
    }
    async fn fork(&mut self) -> seq_providers::Result<String> {
        self.inner.fork().await
    }
    async fn close(&mut self) {
        self.inner.close().await
    }
}
