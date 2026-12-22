//! Drives one turn on a provider session and, when the project allows it, moves the thread to a
//! different agent if the current one runs out of plan usage. A limit is the CLI's own limit
//! error (`sequence_core::failover::is_limit_message`). Usage thresholds do not interrupt an active
//! turn. The next agent gets a fresh session of its own provider carrying the packed context.
//! No account is ever switched: [`Host::open`] resolves the next provider's own account, and a
//! candidate of the provider that just hit its limit is never picked.
//! The turn guard: a turn that ends while tasks it delegated are still open is held until they
//! settle ([`Host::settle_open_tasks`]) and continued with their results ([`MAX_CONTINUE`] times at most).
use crate::{AgentEvent, Decision, ExitTermination, Session};
use async_trait::async_trait;
use futures::StreamExt;
use sequence_core::failover::{
    agent_label, is_limit_message, is_quota_notice, is_rate_limit_message, note_why, pick_next,
    reset_at, Candidate, Why,
};
use sequence_core::proof::Completion;
use sequence_core::runs::still_running;
use sequence_core::runs::{continuation, Settled, CHECK_GATE};
use serde_json::Value;
use std::collections::VecDeque;
use std::path::Path;
use std::time::{Duration, Instant};
use tokio::sync::{broadcast, mpsc, oneshot};

/// What the driver needs from its embedder (the app, or a test).
#[async_trait]
pub trait Host: Send + Sync {
    /// Open a session on `agent`'s CLI for this thread, on that provider's own account.
    async fn open(&self, agent: &str, program: &Path) -> Result<Box<dyn Session>, String>;
    /// Recheck the host's provider choice immediately before sending a prompt.
    fn require_provider(&self, _agent: &str) -> Result<(), String> {
        Ok(())
    }
    /// Decide an approval request from the running session (mode and rules apply).
    async fn approve(&self, tool: &str, input: Value) -> Decision;
    /// [`approve`](Self::approve), with what the agent is told on a denial nobody could answer (a walk-away run's question
    /// that waited out its hold: [`sequence_core::approval::NOBODY_TO_ASK`]). `None` keeps the driver's own text.
    async fn approve_why(&self, tool: &str, input: Value) -> (Decision, Option<String>) {
        (self.approve(tool, input).await, None)
    }
    /// The account `agent` runs on, to match `usage://threshold` events to the running session.
    fn account_id(&self, agent: &str) -> String;
    /// Maximum time without an event from a running agent session before it is reported as quiet/stalled.
    fn quiet_deadline(&self) -> Duration {
        Duration::from_secs(15 * 60)
    }
    /// Whether the run waits on a person's answer to a question its tools asked. The agent's stream says nothing of it.
    fn asking(&self) -> bool {
        false
    }
    /// How long an event may wait for room in the output queue before its consumer counts as stalled ([`DELIVERY_GRACE`]).
    fn delivery_grace(&self) -> Duration {
        DELIVERY_GRACE
    }
    /// Other agents the thread could continue on, in preference order: detected, signed in and not
    /// out of usage themselves. Asked only when a limit is hit, so it may run CLI status commands.
    async fn candidates(&self, current: &str) -> Vec<Candidate>;
    /// The service (Gmail, Google Drive, Google Calendar) a step's label says it used, by the name the person reads.
    /// Such a step says which agent it went through, and a failed one moves the turn to the next agent that has the
    /// service ([`service_agents`](Self::service_agents)). `None` (the default) for every other step.
    fn service_of(&self, _label: &str) -> Option<String> {
        None
    }
    /// The agents other than `current` that have `service`, in the person's order for it. Asked when a call to it
    /// failed through `current`, so it may run CLI status commands. Empty by default.
    async fn service_agents(&self, _service: &str, _current: &str) -> Vec<Candidate> {
        Vec::new()
    }
    /// Before the first prompt: why `agent` cannot do what the person asked ("Codex does not have Gmail.") and the
    /// agents that can, in the person's order for that service, so the turn starts on the first of them. `None` (the
    /// default) starts on `agent`.
    async fn service_start(&self, _agent: &str) -> Option<(String, Vec<Candidate>)> {
        None
    }
    /// Delegated tasks of this run still running or queued: resolves once all of them have settled, with their
    /// results. `None` when nothing was open (the default, so a host without delegation is unchanged).
    /// How long the turn guard waits for the open tasks before it tells the lead they are still running (default 30 minutes).
    fn settle_deadline(&self) -> std::time::Duration {
        std::time::Duration::from_secs(30 * 60)
    }
    async fn settle_open_tasks(&self) -> Option<Vec<Settled>> {
        None
    }
    /// Whether a turn that finds every agent out of usage (with a known reset time) pauses until the reset instead of
    /// ending with the limit error. Off by default: today's error.
    fn pauses(&self) -> bool {
        false
    }
    /// Now, as epoch seconds. A test's fake clock overrides it; the wait itself runs on tokio's clock.
    fn now(&self) -> i64 {
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| d.as_secs() as i64)
    }
    /// Told how a run that finished stands against the completion gate: `verified` false (with its `reason`) when it
    /// edited files after its last test or build run. Ignored by default.
    fn completed(&self, _record: &Completion) {}
    /// Resolves when the person presses "Switch now" on a paused thread. Never, by default.
    async fn switch_now(&self) {
        std::future::pending().await
    }
}

/// How many times one turn is continued with the results of delegated tasks it ended with still open.
pub const MAX_CONTINUE: usize = 3;

/// Builds the next agent's prompt from the previous agent's kind and the reply it gave so far.
pub type Handoff = Box<dyn Fn(&str, &str) -> String + Send + Sync>;

/// Told `(from, to, message)` once a successor has taken the prompt: `message` is the error that ended the turn.
pub type SwitchHook = Box<dyn Fn(&str, &str, &str) + Send + Sync>;

/// Failover for one turn. Absent means the project has not enabled it.
pub struct Failover {
    /// Account ids whose usage window just crossed 100 % (`usage://threshold`).
    pub limits: broadcast::Receiver<String>,
    /// Prompt for the next agent.
    pub handoff: Handoff,
    /// Records the switch for retrieval; `None` keeps the plain handoff.
    pub on_switch: Option<SwitchHook>,
}

enum End {
    /// The host withdrew the provider while a continuation was being prepared.
    Refused(String),
    /// The turn finished (done, stopped, or the session ended).
    Finished,
    /// The agent ran out of usage and `candidates` are the agents to try next (empty only when the host pauses).
    Limit {
        message: String,
        why: Why,
        candidates: Vec<Candidate>,
    },
}

/// Outcome of looking for a candidate that starts.
enum Next {
    Opened(String, Box<dyn Session>),
    /// Nothing left that opens.
    None,
    /// Stop was pressed while the search ran; nothing was opened after it.
    Stopped,
}

/// Consecutive identical failed tool calls, or a high-confidence alternating command cycle,
/// without agent progress indicate a loop. Keep the threshold high so ordinary recovery is allowed.
const REPEATED_FAILURES: usize = 12;

/// How long one event may wait for room in the run's output queue before its consumer counts as stalled. From then on
/// the driver keeps the events in order itself and, when the drive ends, hands them (the final Done and Exit included)
/// to a task that delivers them once the consumer reads again, so a consumer that stops reading never holds the drive.
pub const DELIVERY_GRACE: Duration = Duration::from_secs(2);

/// How long the turn waits for an agent to take its interrupt before it ends anyway; ending closes the session, which
/// kills its process tree. A CLI stuck in a command can stop reading its input, and an app-server can stop answering.
pub const INTERRUPT_GRACE: Duration = Duration::from_secs(2);

/// Events kept for a stalled consumer before further non-terminal ones are dropped; Done, Error and Exit are always kept.
const DEFERRED_CAP: usize = 4096;
const INCOMPLETE: &str = "The output queue filled up. This transcript is incomplete.";
const APPROVAL_QUEUE_BYTES: usize = 8 * 1024 * 1024;

/// The drive's output: the run's bounded event queue, plus the events held back in order while its consumer is stalled.
struct Out<'a> {
    tx: &'a mpsc::Sender<AgentEvent>,
    grace: Duration,
    deferred: std::collections::VecDeque<AgentEvent>,
    incomplete: bool,
    /// The last `Session` event (vendor session id and model) passed on, for a later turn on a kept session to repeat.
    last_session: Option<AgentEvent>,
}

impl<'a> Out<'a> {
    fn new(tx: &'a mpsc::Sender<AgentEvent>, grace: Duration) -> Self {
        Out {
            tx,
            grace,
            deferred: Default::default(),
            incomplete: false,
            last_session: None,
        }
    }

    /// Move held-back events into the queue while it has room. True when none are left (or the consumer is gone).
    fn flush(&mut self) -> bool {
        while let Some(ev) = self.deferred.pop_front() {
            match self.tx.try_reserve() {
                Ok(permit) => permit.send(ev),
                Err(mpsc::error::TrySendError::Full(())) => {
                    self.deferred.push_front(ev);
                    return false;
                }
                Err(mpsc::error::TrySendError::Closed(())) => {
                    self.deferred.clear();
                    return true;
                }
            }
        }
        true
    }

    fn hold(&mut self, ev: AgentEvent) {
        if let (
            Some(AgentEvent::Text { delta, phase }),
            AgentEvent::Text {
                delta: next,
                phase: next_phase,
            },
        ) = (self.deferred.back_mut(), &ev)
        {
            // Bound each merged chunk and never cross a commentary/final answer boundary.
            if phase == next_phase && delta.len() + next.len() <= 64 * 1024 {
                delta.push_str(next);
                return;
            }
        }
        let terminal = matches!(
            ev,
            AgentEvent::Done { .. } | AgentEvent::Error { .. } | AgentEvent::Exit { .. }
        );
        if terminal || self.deferred.len() < DEFERRED_CAP {
            self.deferred.push_back(ev);
        } else if !self.incomplete {
            self.incomplete = true;
            self.deferred.push_back(AgentEvent::Error {
                message: INCOMPLETE.into(),
            });
        }
    }

    /// Deliver `ev` after everything held back, waiting at most the grace for room. False when the consumer is gone.
    async fn send(&mut self, ev: AgentEvent) -> bool {
        if matches!(ev, AgentEvent::Session { .. }) {
            self.last_session = Some(ev.clone());
        }
        if self.tx.is_closed() {
            return false;
        }
        if !self.flush() {
            self.hold(ev);
            return true;
        }
        match tokio::time::timeout(self.grace, self.tx.reserve()).await {
            Ok(Ok(permit)) => {
                permit.send(ev);
                true
            }
            Ok(Err(_)) => false,
            Err(_) => {
                self.hold(ev);
                true
            }
        }
    }

    /// Hand what is still held back to a task that delivers it in order once the consumer reads again.
    fn hand_off(&mut self) {
        if self.flush() {
            return;
        }
        let tx = self.tx.clone();
        let rest = std::mem::take(&mut self.deferred);
        tokio::spawn(async move {
            for ev in rest {
                if tx.send(ev).await.is_err() {
                    break;
                }
            }
        });
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct FailedToolSignature {
    kind: sequence_core::StepKind,
    label: String,
    target: String,
    detail: Option<String>,
    exit_code: Option<i32>,
    output_hash: Option<String>,
}

/// The last failed tool calls, bounded to the detection threshold. Tool call ids are omitted:
/// providers assign a fresh id to every retry of the same operation.
#[derive(Default)]
struct RepeatedToolFailures(VecDeque<(FailedToolSignature, Option<String>)>);

impl RepeatedToolFailures {
    fn observe(&mut self, ev: &AgentEvent) -> Option<String> {
        match ev {
            AgentEvent::Step {
                kind,
                label,
                target,
                status: sequence_core::StepStatus::Failed,
                id,
                detail,
                exit_code,
                output_hash,
                ..
            } => {
                let signature = FailedToolSignature {
                    kind: *kind,
                    label: label.clone(),
                    target: target.clone(),
                    detail: detail.clone(),
                    exit_code: *exit_code,
                    output_hash: output_hash.clone(),
                };
                // Providers can repeat a terminal event while replaying their stream. Count
                // distinct calls when the provider supplies ids; the signature itself excludes
                // ids so changing ids on real retries still reveals a loop.
                if id
                    .as_ref()
                    .is_some_and(|id| self.0.iter().any(|(_, seen)| seen.as_ref() == Some(id)))
                {
                    return None;
                }
                self.0.push_back((signature, id.clone()));
                if self.0.len() > REPEATED_FAILURES {
                    self.0.pop_front();
                }
                if self.0.len() != REPEATED_FAILURES {
                    return None;
                }
                let latest = &self.0.back().expect("threshold keeps a latest failure").0;
                let all_same = self.0.iter().all(|(seen, _)| seen == latest);
                if all_same {
                    return Some(format!(
                        "The same tool call failed {REPEATED_FAILURES} times without progress; the turn was stopped."
                    ));
                }
                let first = &self.0[0].0;
                let second = &self.0[1].0;
                let evidence_is_strong = |s: &FailedToolSignature| {
                    matches!(
                        s.kind,
                        sequence_core::StepKind::Term | sequence_core::StepKind::Tool
                    ) && s.exit_code.is_some_and(|code| code != 0)
                        && s.output_hash.is_some()
                };
                let alternating = first != second
                    && evidence_is_strong(first)
                    && evidence_is_strong(second)
                    && self.0.iter().enumerate().all(|(index, (seen, _))| {
                        seen == if index % 2 == 0 { first } else { second }
                    });
                alternating.then(|| {
                    format!(
                        "Two failed tool calls alternated for {REPEATED_FAILURES} calls without progress; the turn was stopped."
                    )
                })
            }
            // A running update belongs to the failed call that follows it, so it does not break
            // the streak. Any completed tool work or user-visible progress does.
            AgentEvent::Step {
                status: sequence_core::StepStatus::Running,
                ..
            } => None,
            _ => {
                self.0.clear();
                None
            }
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum DoneSend {
    Sent,
    Stopped,
    Closed,
}

/// Send the final Done event unless Stop wins, including while a full output queue applies backpressure.
async fn send_done_or_stop(
    out: &mut Out<'_>,
    done: AgentEvent,
    stop: &mut oneshot::Receiver<()>,
) -> DoneSend {
    tokio::select! {
        biased;
        _ = &mut *stop => DoneSend::Stopped,
        sent = out.send(done) => {
            if sent { DoneSend::Sent } else { DoneSend::Closed }
        },
    }
}

/// Stop was pressed (or its sender is gone). Safe to call after the receiver already fired.
fn stop_requested(stop: &mut oneshot::Receiver<()>) -> bool {
    !matches!(stop.try_recv(), Err(oneshot::error::TryRecvError::Empty))
}

/// Run `prompt` on `session` (an `agent` session). Events go to `out`; the reply text is returned.
/// The final event is `Exit`. With `failover`, a limit moves the turn to the next candidate and
/// emits `AgentEvent::Failover` instead of the limit error.
/// How a drive ended, for whoever supervises it (a lead reading a child's result, a brief's report). The exit event tags
/// an intentional Stop; this outcome retains the provider-level failure or limit detail for the supervisor.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Outcome {
    /// The turn ended with its answer.
    Finished,
    /// It ended without one: a crash, a prompt the CLI could not take, a session that went away.
    Failed(String),
    /// The plan's usage limit (or a rate limit) ended it and nothing took over.
    Limit(String),
    /// The person pressed Stop.
    Stopped,
}

/// [`drive_outcome`] for callers that only want the reply text.
pub async fn drive(
    host: &dyn Host,
    session: Box<dyn Session>,
    agent: &str,
    prompt: &str,
    failover: Option<Failover>,
    out: &mpsc::Sender<AgentEvent>,
    stop: &mut oneshot::Receiver<()>,
) -> String {
    drive_outcome(host, session, agent, prompt, failover, out, stop)
        .await
        .0
}

pub async fn drive_outcome(
    host: &dyn Host,
    session: Box<dyn Session>,
    agent: &str,
    prompt: &str,
    failover: Option<Failover>,
    out: &mpsc::Sender<AgentEvent>,
    stop: &mut oneshot::Receiver<()>,
) -> (String, Outcome) {
    let mut outcome = Outcome::Finished;
    let text = drive_inner(
        host,
        session,
        agent,
        prompt,
        failover,
        out,
        stop,
        &mut outcome,
        None,
    )
    .await;
    (text, outcome)
}

/// What [`drive_keep`] hands back from a turn that finished on the agent it started on: the session, still open, and
/// the last `Session` event the turn passed on (vendor session id and model; a later turn on the same CLI process sees
/// none of its own, so it repeats this one for the run's records).
pub struct Kept {
    pub session: Box<dyn Session>,
    pub session_event: Option<AgentEvent>,
}

/// [`drive_outcome`] that hands the session back instead of closing it when the turn finished on the agent it started
/// on, so the next turn can take the same CLI process (decision D1). A turn that failed, hit a limit, was stopped,
/// moved to another agent, or whose process exited closes its session as [`drive_outcome`] does.
pub async fn drive_keep(
    host: &dyn Host,
    session: Box<dyn Session>,
    agent: &str,
    prompt: &str,
    failover: Option<Failover>,
    out: &mpsc::Sender<AgentEvent>,
    stop: &mut oneshot::Receiver<()>,
) -> (String, Outcome, Option<Kept>) {
    let mut outcome = Outcome::Finished;
    let mut kept = None;
    let text = drive_inner(
        host,
        session,
        agent,
        prompt,
        failover,
        out,
        stop,
        &mut outcome,
        Some(&mut kept),
    )
    .await;
    (text, outcome, kept)
}

#[allow(clippy::too_many_arguments)]
async fn drive_inner(
    host: &dyn Host,
    mut session: Box<dyn Session>,
    agent: &str,
    prompt: &str,
    failover: Option<Failover>,
    tx: &mpsc::Sender<AgentEvent>,
    stop: &mut oneshot::Receiver<()>,
    outcome: &mut Outcome,
    keep: Option<&mut Option<Kept>>,
) -> String {
    let enabled = failover.is_some();
    let (mut limits, handoff, on_switch) = match failover {
        Some(f) => (Some(f.limits), Some(f.handoff), f.on_switch),
        None => (None, None, None),
    };
    let started = Instant::now();
    let out = &mut Out::new(tx, host.delivery_grace());
    let mut text = String::new();
    let mut agent = agent.to_string();
    let mut tried = vec![agent.clone()];
    // Agents that ran out of usage in this turn, and the resets they named (epoch seconds), for a pause.
    let mut limited: Vec<String> = Vec::new();
    let mut resets: Vec<i64> = Vec::new();
    // Times this turn was continued with the results of delegated tasks it ended with still open.
    let mut continued = 0;
    // A timed-out open-task wait may remind the lead once. Later child results remain visible
    // through their parent report, but this live turn does not wait through another full deadline.
    let mut timeout_reminded = false;
    // Edits and checks of the whole run, and whether it was already sent back once to check them.
    let mut gate = (Completion::default(), false);
    // Stop before the turn began (a side thread stopped while it waited for its slot or its CLI opened): the CLI is
    // never given the prompt (security review of ux-w17, H2).
    if stop_requested(stop) {
        *outcome = Outcome::Stopped;
        session.close().await;
        emit_exit(out, started, 0, true).await;
        return text;
    }
    // An agent without a service the person asked for never gets the prompt: the turn starts on the next agent in
    // their order for it, failover opt-in or not (one connector can fail, so a person can set up
    // several to stay ready).
    let service = tokio::select! {
        biased;
        _ = &mut *stop => {
            *outcome = Outcome::Stopped;
            session.close().await;
            emit_exit(out, started, 0, true).await;
            return text;
        }
        s = host.service_start(&agent) => s,
    };
    let mut first = service
        .filter(|(_, candidates)| pick_next(&agent, &tried, candidates).is_some())
        .map(|(message, candidates)| End::Limit {
            message,
            why: Why::Service,
            candidates,
        });
    // Said once, on the switch that moves the start: "Starting on Claude" rather than "Continuing".
    let mut starting = first.is_some();
    // Consent can change while the host checks connected services. A refusal is not a crash.
    if let Err(message) = host.require_provider(&agent) {
        *outcome = prompt_failed(&mut *session, message, stop, out, started).await;
        return text;
    }
    // A CLI that cannot take the prompt is a crash like any other: the thread moves on when it may.
    let initial_prompt = match first {
        Some(_) => Some(Ok(())),
        None => tokio::select! {
            biased;
            _ = &mut *stop => None,
            result = session.prompt(prompt) => Some(result),
        },
    };
    let Some(initial_prompt) = initial_prompt else {
        *outcome = Outcome::Stopped;
        session.close().await;
        emit_exit(out, started, 0, true).await;
        return text;
    };
    if let Err(e) = initial_prompt {
        eprintln!("[live] {agent} prompt failed: {e}");
        if stop_requested(stop) {
            *outcome = Outcome::Stopped;
            session.close().await;
            emit_exit(out, started, 0, true).await;
            return text;
        }
        *outcome = Outcome::Failed(e.to_string());
        if enabled {
            let candidates = tokio::select! {
                _ = &mut *stop => vec![],
                c = host.candidates(&agent) => c,
            };
            if stop_requested(stop) {
                *outcome = Outcome::Stopped;
                session.close().await;
                emit_exit(out, started, 0, true).await;
                return text;
            }
            if pick_next(&agent, &tried, &candidates).is_some() {
                first = Some(End::Limit {
                    message: e.to_string(),
                    why: Why::Crash,
                    candidates,
                });
            }
        }
        if first.is_none() {
            *outcome = prompt_failed(&mut *session, e.to_string(), stop, out, started).await;
            return text;
        }
    }
    // The agent that takes over says its words in a paragraph of their own, never glued onto the half sentence said
    // before the move.
    let mut took_over = false;
    loop {
        let end = match first.take() {
            Some(end) => end,
            None => {
                turn(
                    host,
                    &mut *session,
                    &agent,
                    (enabled, &tried),
                    &mut limits,
                    out,
                    stop,
                    (&mut text, took_over),
                    &mut continued,
                    &mut timeout_reminded,
                    &mut gate,
                    outcome,
                )
                .await
            }
        };
        let mut resumed = false;
        let (message, why, candidates) = match end {
            End::Refused(message) => {
                *outcome = prompt_failed(&mut *session, message, stop, out, started).await;
                return text;
            }
            End::Finished => break,
            End::Limit {
                message,
                why,
                candidates,
            } => (message, why, candidates),
        };
        session.close().await;
        if stop_requested(stop) {
            *outcome = Outcome::Stopped;
            emit_exit(out, started, 0, true).await;
            return text;
        }
        if !matches!(why, Why::Crash | Why::Service) {
            limited.push(agent.clone());
            resets.extend(reset_at(&message));
        }
        // One notice per pause: a retry that opens nothing does not announce it again.
        let mut paused = false;
        let mut opened = None;
        // The first candidate that opens and accepts the handoff takes over.
        let moved = loop {
            let (to, mut s) = match opened.take() {
                Some(o) => o,
                None => match open_next(host, &agent, &mut tried, &candidates, stop).await {
                    Next::Opened(to, s) => (to, s),
                    Next::None => {
                        let resume = resets.iter().copied().min().filter(|t| *t > host.now());
                        let Some(resume_at) = resume.filter(|_| host.pauses() && !paused) else {
                            break None;
                        };
                        paused = true;
                        match pause(host, out, &agent, &limited, resume_at, stop).await {
                            Pause::Stopped => {
                                *outcome = Outcome::Stopped;
                                emit_exit(out, started, 0, true).await;
                                return text;
                            }
                            Pause::None => break None,
                            Pause::Open(c) => {
                                let opened_now = tokio::select! {
                                    _ = &mut *stop => None,
                                    r = host.open(&c.agent, &c.program) => Some(r),
                                };
                                match opened_now {
                                    None => {
                                        *outcome = Outcome::Stopped;
                                        emit_exit(out, started, 0, true).await;
                                        return text;
                                    }
                                    Some(Ok(s)) => {
                                        opened = Some((c.agent.clone(), s));
                                        resumed = true;
                                        continue;
                                    }
                                    Some(Err(e)) => {
                                        eprintln!("[live] resume on {} failed: {e}", c.agent);
                                        break None;
                                    }
                                }
                            }
                        }
                    }
                    Next::Stopped => {
                        *outcome = Outcome::Stopped;
                        emit_exit(out, started, 0, true).await;
                        return text;
                    }
                },
            };
            if stop_requested(stop) {
                *outcome = Outcome::Stopped;
                s.close().await;
                emit_exit(out, started, 0, true).await;
                return text;
            }
            let next_prompt = match &handoff {
                Some(h) => h(&agent, &text),
                None => prompt.to_string(),
            };
            if let Err(message) = host.require_provider(&to) {
                *outcome = prompt_failed(&mut *s, message, stop, out, started).await;
                return text;
            }
            let prompted = tokio::select! {
                biased;
                _ = &mut *stop => None,
                result = s.prompt(&next_prompt) => Some(result),
            };
            match prompted {
                None => {
                    *outcome = Outcome::Stopped;
                    s.close().await;
                    emit_exit(out, started, 0, true).await;
                    return text;
                }
                Some(Ok(())) => break Some((to, s)),
                Some(Err(e)) => {
                    eprintln!("[live] failover to {to} failed: prompt: {e}");
                    s.close().await;
                    if stop_requested(stop) {
                        *outcome = Outcome::Stopped;
                        emit_exit(out, started, 0, true).await;
                        return text;
                    }
                }
            }
        };
        let Some((to, s)) = moved else {
            if stop_requested(stop) {
                *outcome = Outcome::Stopped;
                emit_exit(out, started, 0, true).await;
                return text;
            }
            // Nothing could take over: the user sees the limit as it was.
            *outcome = if matches!(why, Why::Crash | Why::Service) {
                Outcome::Failed(message.clone())
            } else {
                Outcome::Limit(message.clone())
            };
            tokio::select! {
                _ = &mut *stop => *outcome = Outcome::Stopped,
                _ = out.send(AgentEvent::Error { message }) => {}
            }
            if stop_requested(stop) {
                *outcome = Outcome::Stopped;
            }
            let stopped = matches!(outcome, Outcome::Stopped);
            emit_exit(out, started, 0, stopped).await;
            return text;
        };
        // A pause that ends on the agent it started on is no switch: nothing to log.
        if to != agent {
            if let Some(hook) = &on_switch {
                hook(&agent, &to, &message);
            }
            let _ = out
                .send(AgentEvent::Failover {
                    from: agent.clone(),
                    to: to.clone(),
                    // A service move names the service and both agents: "Gmail failed through Codex. Continuing on
                    // Claude."
                    note: match why {
                        Why::Service => format!(
                            "{message} {} on {}.",
                            if starting { "Starting" } else { "Continuing" },
                            agent_label(&to)
                        ),
                        _ => note_why(&agent, &to, why),
                    },
                })
                .await;
            let _ = out
                .send(AgentEvent::ProviderSwitch {
                    from: agent.clone(),
                    to: to.clone(),
                    reason: reason_of(why).into(),
                })
                .await;
        }
        if resumed {
            // The wait is over: a later limit is a new pause with its own tries.
            tried = vec![to.clone()];
            limited.clear();
            resets.clear();
        }
        session = s;
        agent = to;
        starting = false;
        took_over = true;
    }
    // A turn that finished on the agent it started on may hand its session back (`drive_keep`); any other end closes it.
    let mut open = None;
    if keep.is_some()
        && matches!(outcome, Outcome::Finished)
        // Resuming after a pause resets the candidate list, not the original session key.
        && !took_over
        && !stop_requested(stop)
    {
        open = Some(session);
    } else {
        session.close().await;
    }
    if stop_requested(stop) {
        *outcome = Outcome::Stopped;
    }
    if let Some(mut session) = open {
        match keep {
            Some(slot) if matches!(outcome, Outcome::Finished) => {
                *slot = Some(Kept {
                    session,
                    session_event: out.last_session.take(),
                });
            }
            _ => session.close().await,
        }
    }
    if matches!(outcome, Outcome::Finished) {
        host.completed(&gate.0);
    }
    let stopped = matches!(outcome, Outcome::Stopped);
    emit_exit(out, started, 0, stopped).await;
    text
}

/// How a pause ended.
enum Pause {
    /// Time to go on (the reset came, or "Switch now"): open this agent.
    Open(Candidate),
    /// Nothing to resume on.
    None,
    Stopped,
}

/// Announce the pause once (`AgentEvent::Paused`) and wait for the reset, "Switch now" or Stop. At the reset the turn
/// resumes on the first agent in the person's order; "Switch now" takes an agent that is signed in and has not hit
/// its limit in this turn. Both go through the normal switch path in the caller.
async fn pause(
    host: &dyn Host,
    out: &mut Out<'_>,
    agent: &str,
    limited: &[String],
    resume_at: i64,
    stop: &mut oneshot::Receiver<()>,
) -> Pause {
    let fresh = tokio::select! {
        _ = &mut *stop => return Pause::Stopped,
        c = host.candidates(agent) => c,
    };
    let switch = fresh
        .into_iter()
        .find(|c| c.agent != agent && !limited.contains(&c.agent));
    let _ = out
        .send(AgentEvent::Paused {
            resume_at,
            switch_to: switch.as_ref().map(|c| c.agent.clone()),
        })
        .await;
    let wait = Duration::from_secs((resume_at - host.now()).max(0) as u64);
    let now_switch = async {
        match &switch {
            Some(_) => host.switch_now().await,
            None => std::future::pending().await,
        }
    };
    tokio::select! {
        biased;
        _ = &mut *stop => return Pause::Stopped,
        _ = now_switch => return Pause::Open(switch.expect("only with a target")),
        _ = tokio::time::sleep(wait) => {}
    }
    let order = tokio::select! {
        _ = &mut *stop => return Pause::Stopped,
        c = host.candidates("") => c,
    };
    order.into_iter().next().map_or(Pause::None, Pause::Open)
}

/// The `reason` a stored provider switch carries.
fn reason_of(why: Why) -> &'static str {
    match why {
        Why::Limit => "limit",
        Why::RateLimit => "rate_limit",
        Why::Crash => "crash",
        Why::Preempt => "preempt",
        Why::Service => "service",
    }
}

/// Open the first of `candidates` that starts, in preference order, recording each try in `tried`.
/// Stop wins over the search: nothing is opened once it is pressed.
async fn open_next(
    host: &dyn Host,
    agent: &str,
    tried: &mut Vec<String>,
    candidates: &[Candidate],
    stop: &mut oneshot::Receiver<()>,
) -> Next {
    while let Some(c) = pick_next(agent, tried, candidates) {
        if stop_requested(stop) {
            return Next::Stopped;
        }
        tried.push(c.agent.clone());
        let opened = tokio::select! {
            _ = &mut *stop => return Next::Stopped,
            r = host.open(&c.agent, &c.program) => r,
        };
        match opened {
            Ok(s) => return Next::Opened(c.agent.clone(), s),
            Err(e) => eprintln!("[live] failover to {} failed: {e}", c.agent),
        }
    }
    Next::None
}

/// Finish a failed prompt without a handoff. Stop still wins during shutdown.
async fn prompt_failed(
    session: &mut dyn Session,
    message: String,
    stop: &mut oneshot::Receiver<()>,
    out: &mut Out<'_>,
    started: Instant,
) -> Outcome {
    session.close().await;
    if !stop_requested(stop) {
        tokio::select! {
            biased;
            _ = &mut *stop => {}
            _ = out.send(AgentEvent::Error { message: message.clone() }) => {}
        }
    }
    if stop_requested(stop) {
        emit_exit(out, started, 0, true).await;
        Outcome::Stopped
    } else {
        emit_exit(out, started, 1, false).await;
        Outcome::Failed(message)
    }
}

/// Ask the agent to stop its turn, waiting at most [`INTERRUPT_GRACE`]: the caller ends the turn either way.
async fn interrupt(s: &mut dyn Session) {
    let _ = tokio::time::timeout(INTERRUPT_GRACE, s.interrupt()).await;
}

/// Send the final Exit, then hand anything a stalled consumer has not taken yet (the Exit included) to the delivery task.
async fn emit_exit(out: &mut Out<'_>, started: Instant, code: i32, stopped: bool) {
    let _ = out
        .send(AgentEvent::Exit {
            code: Some(code),
            duration_ms: started.elapsed().as_millis() as u64,
            stderr_tail: String::new(),
            termination: stopped.then_some(ExitTermination::Stopped),
        })
        .await;
    out.hand_off();
}

/// What a turn reports when its CLI died: "Claude stopped unexpectedly", with the first line the CLI left on
/// stderr when it wrote one (a sign-in it lost, a flag it refuses), which is the reason the user reads.
fn crash_message(agent: &str, stderr_tail: &str) -> String {
    let base = format!("{} stopped unexpectedly", agent_label(agent));
    let Some(line) = stderr_tail.lines().map(str::trim).find(|l| !l.is_empty()) else {
        return base;
    };
    let line: String = line.chars().take(200).collect();
    format!("{base}: {line}")
}

/// Pump one session's events until the turn ends. With failover `enabled` and an agent to take
/// over, a limit stops the turn and is returned instead of being forwarded; otherwise the limit is
/// forwarded and ends the turn. A turn that ends while tasks it delegated are still open is held
/// until they settle and then continued on the same session with their results, at most
/// [`MAX_CONTINUE`] times per drive (`continued` counts them); Stop wins over the wait. A turn that ends with files edited
/// after its last check is sent back once with [`CHECK_GATE`], from the same count.
#[allow(clippy::too_many_arguments)]
async fn turn(
    host: &dyn Host,
    s: &mut dyn Session,
    agent: &str,
    (enabled, tried): (bool, &[String]),
    limits: &mut Option<broadcast::Receiver<String>>,
    out: &mut Out<'_>,
    stop: &mut oneshot::Receiver<()>,
    (text, took_over): (&mut String, bool),
    continued: &mut usize,
    timeout_reminded: &mut bool,
    (completion, gated): &mut (Completion, bool),
    outcome: &mut Outcome,
) -> End {
    let quiet_deadline = host.quiet_deadline();
    let mut repeated_failures = RepeatedToolFailures::default();
    // The first error this turn reported that is no limit (an API 500, a failed sign-in). The driver's Done after it
    // ends the turn as failed, and the turn guard does not continue it.
    let mut failed: Option<String> = None;
    // Words after a step start a paragraph of their own in the reply's text (never "the page.Built").
    let mut after_step = false;
    // A continuation's answer (the completion gate's, a delegated task's) starts a paragraph of its own too: it is a new
    // reply in the same text, never glued onto the last word of the one before. So does the first answer of an agent
    // that took the turn over.
    let mut new_turn = took_over;
    let mut queued = VecDeque::new();
    let mut queued_bytes = 0usize;
    let mut turn_ended = false;
    loop {
        if out.incomplete {
            *outcome = Outcome::Failed(INCOMPLETE.into());
            interrupt(s).await;
            return End::Finished;
        }
        let ev = tokio::select! {
            biased;
            _ = &mut *stop => { *outcome = Outcome::Stopped; interrupt(s).await; return End::Finished; }
            _ = tokio::time::sleep(quiet_deadline) => {
                if host.asking() {
                    continue;
                }
                let message = format!("{} produced no activity for {} seconds; the turn was stopped.", agent_label(agent), quiet_deadline.as_secs());
                *outcome = Outcome::Failed(message.clone());
                let _ = out.send(AgentEvent::Error { message }).await;
                interrupt(s).await;
                return End::Finished;
            }
            _ = next_limit(limits) => continue,
            ev = async {
                match queued.pop_front() {
                    Some((ev, size)) => {
                        queued_bytes -= size;
                        Some(ev)
                    }
                    None if turn_ended => None,
                    None => s.events().recv().await,
                }
            } => ev,
        };
        let Some(ev) = ev else {
            *outcome = Outcome::Failed("the agent's session ended".into());
            return End::Finished;
        };
        if matches!(
            &ev,
            AgentEvent::Exit {
                termination: Some(ExitTermination::Stopped),
                ..
            }
        ) {
            *outcome = Outcome::Stopped;
            return End::Finished;
        }
        // The process ended without finishing the turn (a crash, a kill from outside): no `done` will come.
        if let AgentEvent::Exit { stderr_tail, .. } = &ev {
            let message = crash_message(agent, stderr_tail);
            if enabled {
                let next = tokio::select! {
                    _ = &mut *stop => { *outcome = Outcome::Stopped; return End::Finished; },
                    next = host.candidates(agent) => next,
                };
                if stop_requested(stop) {
                    *outcome = Outcome::Stopped;
                    return End::Finished;
                }
                if pick_next(agent, tried, &next).is_some() {
                    return End::Limit {
                        message,
                        why: Why::Crash,
                        candidates: next,
                    };
                }
            }
            *outcome = Outcome::Failed(format!("{message}."));
            let _ = out
                .send(AgentEvent::Error {
                    message: format!("{message}."),
                })
                .await;
            return End::Finished;
        }
        if std::env::var_os("SEQ_DEBUG").is_some() {
            eprintln!("[live] {agent} {ev:?}");
        }
        if let Some(message) = repeated_failures.observe(&ev) {
            *outcome = Outcome::Failed(message.clone());
            let _ = out.send(AgentEvent::Error { message }).await;
            interrupt(s).await;
            return End::Finished;
        }
        completion.observe(&ev);
        after_step |= matches!(ev, AgentEvent::Step { .. });
        // A step that used a service says which agent it went through ("Searched threads in Gmail through Claude").
        // When that call failed and another agent has the service, the step stays as it failed and the turn moves to
        // the next of them in the person's order, failover opt-in or not.
        let mut ev = ev;
        let mut service_failed = None;
        if let AgentEvent::Step {
            label,
            target,
            status,
            ..
        } = &mut ev
        {
            if let Some(service) = host.service_of(label) {
                let failed = matches!(status, sequence_core::StepStatus::Failed);
                *label = service_words(label, target, failed, &service, &agent_label(agent));
                target.clear();
                if failed {
                    service_failed = Some(service);
                }
            }
        }
        if let Some(service) = service_failed {
            let _ = out.send(ev).await;
            let next = tokio::select! {
                _ = &mut *stop => { *outcome = Outcome::Stopped; interrupt(s).await; return End::Finished; }
                next = host.service_agents(&service, agent) => next,
            };
            if pick_next(agent, tried, &next).is_some() {
                interrupt(s).await;
                return End::Limit {
                    message: format!("{service} failed through {}.", agent_label(agent)),
                    why: Why::Service,
                    candidates: next,
                };
            }
            // No other agent has it: the agent reads its failed call and carries on, as before.
            continue;
        }
        // An agent that says its quota is used up as the turn's only message and then ends the turn normally
        // (Antigravity): that end is the limit it names, so the turn fails over or pauses like any other limit.
        let ev = match ev {
            AgentEvent::Done { .. } if is_quota_notice(text) => AgentEvent::Error {
                message: text.trim().to_string(),
            },
            ev => ev,
        };
        match ev {
            AgentEvent::Approval {
                id, tool, input, ..
            } => {
                if turn_ended {
                    continue;
                }
                // Drivers enqueue the resolution while responding. Keep reading even after the person
                // answers or a full event queue can block that very reply.
                let mut events = std::mem::replace(s.events(), mpsc::channel(1).1);
                let mut overflow = false;
                let mut write_error = None;
                // Only the handoff to the writer waits. Keep polling every ask so an abort
                // drops its hub registration even while another reply is blocked.
                let writer = &tokio::sync::Mutex::new(());
                let ask = |id: String, tool: String, input| {
                    futures::future::abortable(async move {
                        let (decision, why) = host.approve_why(&tool, input).await;
                        (id, decision, why, writer.lock().await)
                    })
                };
                let mut answers = futures::stream::FuturesUnordered::new();
                let (answer, cancel) = ask(id.clone(), tool, input);
                answers.push(answer);
                let mut waiting = std::collections::HashMap::from([(id, cancel)]);
                let mut bytes = queued_bytes;
                let mut reply: Option<(String, Decision, Option<String>, _)> = None;
                // The session has one writer. Keep draining events during each write, and let
                // each outstanding question finish or be withdrawn by its own provider id.
                'batch: while !waiting.is_empty() || reply.is_some() {
                    let writing = reply.is_some();
                    let current = reply.take();
                    let send = async {
                        if let Some((id, decision, why, _guard)) = current {
                            return s.respond_with(&id, decision, why.as_deref()).await;
                        }
                        Ok(())
                    };
                    tokio::pin!(send);
                    loop {
                        tokio::select! {
                            biased;
                            _ = &mut *stop => break 'batch,
                            result = &mut send, if writing => {
                                if let Err(err) = result {
                                    write_error = Some(err);
                                    break 'batch;
                                }
                                break;
                            }
                            Some(answer) = answers.next() => {
                                let Ok(ready) = answer else { continue };
                                waiting.remove(&ready.0);
                                reply = Some(ready);
                                break;
                            }
                            event = events.recv() => {
                                turn_ended = matches!(event, None | Some(AgentEvent::Exit { .. } | AgentEvent::Done { .. }));
                                if let Some(ev) = event {
                                    let size = crate::json_to_string(&ev).map_or(usize::MAX, |s| s.len());
                                    if queued.len() + answers.len() >= DEFERRED_CAP || size > APPROVAL_QUEUE_BYTES - bytes {
                                        overflow = true;
                                        break 'batch;
                                    }
                                    bytes += size;
                                    if let AgentEvent::Approval { id, tool, input, .. } = ev {
                                        let (answer, cancel) = ask(id.clone(), tool, input);
                                        if let Some(previous) = waiting.insert(id, cancel) {
                                            previous.abort();
                                        }
                                        answers.push(answer);
                                        continue;
                                    }
                                    if let AgentEvent::ApprovalResolved { id, .. } = &ev {
                                        if let Some(cancel) = waiting.remove(id) {
                                            cancel.abort();
                                            if waiting.is_empty() && !writing {
                                                break 'batch;
                                            }
                                            continue;
                                        }
                                    }
                                    queued_bytes += size;
                                    queued.push_back((ev, size));
                                }
                                if turn_ended {
                                    break 'batch;
                                }
                            }
                        }
                    }
                }
                drop(answers);
                *s.events() = events;
                let stopped = stop_requested(stop);
                if stopped || write_error.is_some() {
                    if let Some(err) = write_error.filter(|_| !stopped) {
                        let message = format!("Could not send the approval response to {}: {err}. Start a new turn to retry.", agent_label(agent));
                        *outcome = Outcome::Failed(message.clone());
                        let _ = out.send(AgentEvent::Error { message }).await;
                    } else {
                        *outcome = Outcome::Stopped;
                    }
                    let _ = tokio::time::timeout(INTERRUPT_GRACE, async {
                        for (id, _) in waiting {
                            let _ = s.respond(&id, Decision::Deny).await;
                        }
                    })
                    .await;
                    interrupt(s).await;
                    return End::Finished;
                }
                if overflow {
                    let message =
                        "The agent sent too much output while waiting for approval.".to_string();
                    *outcome = Outcome::Failed(message.clone());
                    interrupt(s).await;
                    let _ = out.send(AgentEvent::Error { message }).await;
                    return End::Finished;
                }
            }
            AgentEvent::Done { summary } => {
                // The agent ended the turn on the error it already reported: the turn failed, nothing continues it,
                // and no Done is forwarded (as for every failed end).
                if let Some(message) = failed.take() {
                    *outcome = Outcome::Failed(message);
                    return End::Finished;
                }
                let mut next = None;
                if *continued < MAX_CONTINUE && !*timeout_reminded {
                    let deadline = host.settle_deadline();
                    let settled = tokio::select! {
                        biased;
                        _ = &mut *stop => { *outcome = Outcome::Stopped; interrupt(s).await; return End::Finished; }
                        done = tokio::time::timeout(deadline, host.settle_open_tasks()) => done,
                    };
                    next = match settled {
                        Ok(done) => done.map(|done| continuation(&done)),
                        // A lead gets one reminder after the first timeout. If it ends again, let it
                        // finish promptly; children continue under their existing parent report.
                        Err(_) => {
                            *timeout_reminded = true;
                            Some(still_running(deadline))
                        }
                    }
                    .filter(|p| !p.is_empty());
                }
                // The completion gate: edits after the last check send the run back once, from the same count.
                if next.is_none() && *continued < MAX_CONTINUE && !*gated && !completion.verified {
                    *gated = true;
                    next = Some(CHECK_GATE.to_string());
                }
                if let Some(next) = next {
                    *continued += 1;
                    if let Err(message) = host.require_provider(agent) {
                        return End::Refused(message);
                    }
                    let prompted = tokio::select! {
                        biased;
                        _ = &mut *stop => {
                            *outcome = Outcome::Stopped;
                            interrupt(s).await;
                            return End::Finished;
                        }
                        result = s.prompt(&next) => result,
                    };
                    match prompted {
                        Ok(()) => {
                            turn_ended = false;
                            new_turn = true;
                            continue;
                        }
                        // The session cannot take it: the turn ends as it would have without the guard.
                        Err(e) => eprintln!("[live] {agent} continuation failed: {e}"),
                    }
                }
                let done = AgentEvent::Done { summary };
                // Keep Stop effective even while a full event queue is back-pressuring finalization.
                match send_done_or_stop(out, done, stop).await {
                    DoneSend::Sent | DoneSend::Closed => {}
                    DoneSend::Stopped => {
                        *outcome = Outcome::Stopped;
                        interrupt(s).await;
                        return End::Finished;
                    }
                }
                return End::Finished;
            }
            AgentEvent::Text { delta, phase } => {
                if new_turn && !delta.trim().is_empty() {
                    new_turn = false;
                    if !after_step && !text.trim().is_empty() {
                        // The run sent the words as they came, so it sends only the breaks they still lack.
                        let had = text[text.trim_end().len()..].matches('\n').count();
                        text.truncate(text.trim_end().len());
                        text.push_str("\n\n");
                        if had < 2 {
                            let _ = out
                                .send(AgentEvent::Text {
                                    delta: "\n".repeat(2 - had),
                                    phase: None,
                                })
                                .await;
                        }
                    }
                }
                if after_step && !delta.trim().is_empty() {
                    after_step = false;
                    if !text.trim().is_empty() {
                        text.truncate(text.trim_end().len());
                        text.push_str("\n\n");
                    }
                }
                text.push_str(&delta);
                let _ = out.send(AgentEvent::Text { delta, phase }).await;
            }
            AgentEvent::Error { message }
                if is_limit_message(&message) || is_rate_limit_message(&message) =>
            {
                let why = if is_limit_message(&message) {
                    Why::Limit
                } else {
                    Why::RateLimit
                };
                if enabled {
                    let next = tokio::select! {
                        _ = &mut *stop => { *outcome = Outcome::Stopped; interrupt(s).await; return End::Finished; }
                        next = host.candidates(agent) => next,
                    };
                    if pick_next(agent, tried, &next).is_some() || host.pauses() {
                        return End::Limit {
                            message,
                            why,
                            candidates: next,
                        };
                    }
                }
                // Nowhere to go: the user sees the limit, and the turn is over (the CLI sends no
                // `done` after it).
                *outcome = Outcome::Limit(message.clone());
                let _ = out.send(AgentEvent::Error { message }).await;
                return End::Finished;
            }
            AgentEvent::Error { message } => {
                failed.get_or_insert_with(|| message.clone());
                let _ = out.send(AgentEvent::Error { message }).await;
            }
            ev => {
                let _ = out.send(ev).await;
            }
        }
    }
}

/// A service step in one grammar whichever agent made it (review of the shots, Nov 29: "Gmail search through Codex
/// failed", "Searched Gmail for "March invoice" through Claude"): the act, the service by its name, what it looked for
/// in quotes and the agent it went through; a failed one ends in "failed". `label` is the agent's own phrase, Codex's
/// "Used search in gmail" or Claude Code's "Searched threads in Gmail".
fn service_words(label: &str, target: &str, failed: bool, service: &str, agent: &str) -> String {
    let head = label.rsplit_once(" in ").map_or(label, |(h, _)| h);
    let verbs = sequence_core::event::MCP_VERBS;
    let (verb, rest): (Option<&str>, String) = match head.strip_prefix("Used ") {
        Some(tool) => {
            let words: Vec<String> = tool
                .split(['_', '-', ' '])
                .filter(|w| !w.is_empty())
                .map(str::to_lowercase)
                .collect();
            let first = words.first().cloned().unwrap_or_default();
            match verbs.iter().find(|(v, _)| *v == first) {
                Some((v, _)) => (Some(*v), words[1..].join(" ")),
                None => (None, words.join(" ")),
            }
        }
        None => match verbs
            .iter()
            .filter(|(_, past)| head == *past || head.starts_with(&format!("{past} ")))
            .max_by_key(|(_, past)| past.len())
        {
            Some((v, past)) => (Some(*v), head[past.len()..].trim().to_string()),
            None => (None, head.to_string()),
        },
    };
    let object = if target.is_empty() {
        String::new()
    } else {
        format!(" for \"{target}\"")
    };
    let rest = if verb == Some("search") || rest.is_empty() {
        String::new()
    } else {
        format!(" {rest}")
    };
    let past = verb.and_then(|v| verbs.iter().find(|(w, _)| *w == v).map(|(_, p)| *p));
    match (failed, verb, past) {
        (true, Some(v), _) => format!("{service} {v}{rest}{object} through {agent} failed"),
        (true, None, _) => format!("{service}{rest} call{object} through {agent} failed"),
        (false, Some("search"), _) => format!("Searched {service}{object} through {agent}"),
        (false, _, Some(p)) => format!("{p}{rest} in {service}{object} through {agent}"),
        (false, _, None) => format!("Used{rest} in {service}{object} through {agent}"),
    }
}

/// The next account id that crossed 100 %; never resolves without a receiver or once it closes.
async fn next_limit(limits: &mut Option<broadcast::Receiver<String>>) -> String {
    loop {
        let Some(rx) = limits.as_mut() else {
            return std::future::pending().await;
        };
        match rx.recv().await {
            Ok(id) => return id,
            Err(broadcast::error::RecvError::Lagged(_)) => continue,
            Err(broadcast::error::RecvError::Closed) => *limits = None,
        }
    }
}

#[cfg(test)]
mod service_words_tests {
    use super::service_words;

    /// One grammar for a service step from Codex's phrase and Claude Code's, with the service's name, the query in
    /// quotes and the agent; a failure says so in words. Claude's object stays when the act is not a search.
    #[test]
    fn a_service_step_reads_the_same_from_every_agent() {
        let w = |label: &str, target: &str, failed: bool, agent: &str| {
            service_words(label, target, failed, "Gmail", agent)
        };
        assert_eq!(
            w("Used search in gmail", "", true, "Codex"),
            "Gmail search through Codex failed"
        );
        assert_eq!(
            w("Used search in gmail", "", false, "Codex"),
            "Searched Gmail through Codex"
        );
        assert_eq!(
            w(
                "Searched threads in Gmail",
                "March invoice",
                false,
                "Claude"
            ),
            "Searched Gmail for \"March invoice\" through Claude"
        );
        assert_eq!(
            w("Searched threads in Gmail", "March invoice", true, "Claude"),
            "Gmail search for \"March invoice\" through Claude failed"
        );
        assert_eq!(
            w("Got thread in Gmail", "", false, "Claude"),
            "Got thread in Gmail through Claude"
        );
        assert_eq!(
            w("Used list_labels in gmail", "", false, "Codex"),
            "Listed labels in Gmail through Codex"
        );
        assert_eq!(
            w("Used frobnicate in gmail", "", true, "Codex"),
            "Gmail frobnicate call through Codex failed"
        );
        assert_eq!(
            w("Used frobnicate in gmail", "", false, "Codex"),
            "Used frobnicate in Gmail through Codex"
        );
    }
}

#[cfg(test)]
mod timeout_send_tests {
    use super::*;
    use std::task::Poll;

    #[tokio::test]
    async fn stop_wins_while_final_done_is_blocked_by_a_full_output_queue() {
        let (out, mut events) = mpsc::channel(1);
        out.send(AgentEvent::Text {
            delta: "occupy output queue".into(),
            phase: None,
        })
        .await
        .unwrap();
        let (stop_tx, mut stop) = oneshot::channel();
        let mut sink = Out::new(&out, DELIVERY_GRACE);
        let mut sending = Box::pin(send_done_or_stop(
            &mut sink,
            AgentEvent::Done {
                summary: "finished".into(),
            },
            &mut stop,
        ));

        assert!(futures::poll!(&mut sending).is_pending());
        stop_tx.send(()).unwrap();
        assert!(matches!(
            futures::poll!(&mut sending),
            Poll::Ready(DoneSend::Stopped)
        ));
        assert!(matches!(events.try_recv(), Ok(AgentEvent::Text { .. })));
        assert!(
            events.try_recv().is_err(),
            "Done was suppressed: queue stayed empty"
        );
    }

    #[tokio::test]
    async fn closed_output_is_not_reported_as_stop() {
        let (out, events) = mpsc::channel(1);
        drop(events);
        let (_stop_tx, mut stop) = oneshot::channel();
        let result = send_done_or_stop(
            &mut Out::new(&out, DELIVERY_GRACE),
            AgentEvent::Done {
                summary: "finished".into(),
            },
            &mut stop,
        )
        .await;
        assert_eq!(result, DoneSend::Closed);
    }
}

#[cfg(test)]
mod continuation_stop_tests {
    use super::*;
    use crate::AgentEvent;
    use sequence_core::approval::{ApprovalHub, Mode};
    use sequence_core::runs::TaskStatus;
    use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
    use tokio::sync::Notify;

    type Write = (String, Decision, Option<String>, oneshot::Sender<()>);

    struct BlockingContinuation {
        writes: Option<mpsc::Sender<Write>>,
        events: mpsc::Receiver<AgentEvent>,
        continuation_started: std::sync::Arc<Notify>,
        prompts: AtomicUsize,
        interrupted: std::sync::Arc<AtomicBool>,
    }

    #[async_trait]
    impl Session for BlockingContinuation {
        fn id(&self) -> Option<String> {
            None
        }
        fn events(&mut self) -> &mut mpsc::Receiver<AgentEvent> {
            &mut self.events
        }
        async fn prompt(&mut self, _text: &str) -> crate::Result<()> {
            if self.prompts.fetch_add(1, Ordering::SeqCst) == 1 {
                self.continuation_started.notify_one();
                std::future::pending().await
            }
            Ok(())
        }
        async fn steer(&mut self, _text: &str) -> crate::Result<()> {
            Ok(())
        }
        async fn interrupt(&mut self) -> crate::Result<()> {
            self.interrupted.store(true, Ordering::SeqCst);
            Ok(())
        }
        async fn respond(&mut self, _id: &str, _decision: Decision) -> crate::Result<()> {
            Ok(())
        }
        async fn respond_with(
            &mut self,
            id: &str,
            decision: Decision,
            why: Option<&str>,
        ) -> crate::Result<()> {
            if let Some(writes) = &self.writes {
                let (release, blocked) = oneshot::channel();
                writes
                    .send((id.into(), decision, why.map(str::to_owned), release))
                    .await
                    .unwrap();
                blocked.await.map_err(|_| crate::Error::Closed)?;
            }
            Ok(())
        }
        async fn fork(&mut self) -> crate::Result<String> {
            Ok("unused".into())
        }
        async fn close(&mut self) {}
    }

    struct SettlingHost;

    #[async_trait]
    impl Host for SettlingHost {
        async fn open(&self, _agent: &str, _program: &Path) -> Result<Box<dyn Session>, String> {
            Err("unexpected open".into())
        }
        async fn approve(&self, _tool: &str, _input: Value) -> Decision {
            Decision::Deny
        }
        fn account_id(&self, agent: &str) -> String {
            agent.into()
        }
        async fn candidates(&self, _current: &str) -> Vec<Candidate> {
            vec![]
        }
        async fn settle_open_tasks(&self) -> Option<Vec<Settled>> {
            Some(vec![Settled {
                task_id: "child".into(),
                status: TaskStatus::Done,
                result: "child result".into(),
                receipt: None,
            }])
        }
    }

    #[tokio::test]
    async fn stop_interrupts_a_blocked_delegated_task_continuation_without_done() {
        let (session_events, event_rx) = mpsc::channel(4);
        session_events
            .send(AgentEvent::Done {
                summary: "initial turn".into(),
            })
            .await
            .unwrap();
        let continuation_started = std::sync::Arc::new(Notify::new());
        let interrupted = std::sync::Arc::new(AtomicBool::new(false));
        let session = Box::new(BlockingContinuation {
            writes: None,
            events: event_rx,
            continuation_started: continuation_started.clone(),
            prompts: AtomicUsize::new(0),
            interrupted: interrupted.clone(),
        });
        let (out, mut events) = mpsc::channel(16);
        let (stop_tx, mut stop) = oneshot::channel();
        let run = tokio::spawn(async move {
            drive_outcome(
                &SettlingHost,
                session,
                "agent",
                "initial",
                None,
                &out,
                &mut stop,
            )
            .await
        });

        tokio::time::timeout(Duration::from_secs(1), continuation_started.notified())
            .await
            .expect("continuation prompt started");
        stop_tx.send(()).unwrap();
        let (_text, outcome) = tokio::time::timeout(Duration::from_secs(1), run)
            .await
            .expect("Stop interrupts blocked continuation")
            .unwrap();
        assert_eq!(outcome, Outcome::Stopped);
        assert!(
            interrupted.load(Ordering::SeqCst),
            "session was interrupted"
        );

        let mut done_count = 0;
        let mut exits = vec![];
        while let Ok(event) = events.try_recv() {
            match event {
                AgentEvent::Done { .. } => done_count += 1,
                AgentEvent::Exit { termination, .. } => exits.push(termination),
                _ => {}
            }
        }
        assert_eq!(done_count, 0, "stopped continuation must suppress Done");
        assert_eq!(exits, vec![Some(ExitTermination::Stopped)]);
    }

    struct ApprovalHost {
        asked: Notify,
    }

    #[async_trait]
    impl Host for ApprovalHost {
        async fn open(&self, agent: &str, program: &Path) -> Result<Box<dyn Session>, String> {
            SettlingHost.open(agent, program).await
        }
        async fn approve(&self, _tool: &str, _input: Value) -> Decision {
            self.asked.notify_one();
            std::future::pending().await
        }
        fn account_id(&self, agent: &str) -> String {
            agent.into()
        }
        async fn candidates(&self, _current: &str) -> Vec<Candidate> {
            vec![]
        }
    }

    #[async_trait]
    impl Host for ApprovalHub {
        async fn open(&self, agent: &str, program: &Path) -> Result<Box<dyn Session>, String> {
            SettlingHost.open(agent, program).await
        }
        async fn approve(&self, tool: &str, input: Value) -> Decision {
            self.request("run", tool, input).await
        }
        async fn approve_why(&self, tool: &str, input: Value) -> (Decision, Option<String>) {
            self.request_driver("run", tool, input).await
        }
        fn account_id(&self, agent: &str) -> String {
            agent.into()
        }
        async fn candidates(&self, _current: &str) -> Vec<Candidate> {
            vec![]
        }
    }

    #[tokio::test]
    async fn failed_approval_write_ends_the_turn_and_withdraws_other_questions() {
        let (hub, mut asks) = ApprovalHub::new(Mode::Ask);
        hub.set_run_mode("run", Mode::Ask);
        let (tx, events) = mpsc::channel(4);
        let (writes, mut replies) = mpsc::channel(4);
        let session = Box::new(BlockingContinuation {
            writes: Some(writes),
            events,
            continuation_started: Default::default(),
            prompts: AtomicUsize::new(0),
            interrupted: Default::default(),
        });
        let (out, mut rows) = mpsc::channel(16);
        let (_stop, mut stop) = oneshot::channel();
        let run = drive_outcome(&*hub, session, "agent", "initial", None, &out, &mut stop);
        tokio::pin!(run);
        for id in ["a", "b"] {
            tx.try_send(AgentEvent::Approval {
                id: id.into(),
                label: "Which folder?".into(),
                tool: "AskUserQuestion".into(),
                input: serde_json::json!({"questions":[{"question":"Which folder?"}]}),
            })
            .unwrap();
        }
        assert!(futures::poll!(&mut run).is_pending());
        let first = asks.try_recv().unwrap();
        let other = asks.try_recv().unwrap();
        assert!(hub.respond(&first.id, Decision::Allow));
        assert!(futures::poll!(&mut run).is_pending());
        drop(replies.try_recv().unwrap().3);
        assert!(matches!(
            futures::poll!(&mut run),
            std::task::Poll::Ready((_, Outcome::Failed(_)))
        ));
        assert!(!hub.respond(&other.id, Decision::Allow));
        assert!(hub.pending_ids().is_empty());
        assert!(
            matches!(rows.try_recv(), Ok(AgentEvent::Error { message }) if message.contains("approval"))
        );
        assert!(matches!(rows.try_recv(), Ok(AgentEvent::Exit { .. })));
    }

    #[tokio::test]
    async fn withdrawal_during_a_blocked_reply_rejects_late_answers() {
        let (hub, mut asks) = ApprovalHub::new(Mode::Ask);
        hub.set_run_mode("run", Mode::Ask);
        let (tx, events) = mpsc::channel(4);
        let (writes, mut replies) = mpsc::channel(4);
        let session = Box::new(BlockingContinuation {
            writes: Some(writes),
            events,
            continuation_started: Default::default(),
            prompts: AtomicUsize::new(0),
            interrupted: Default::default(),
        });
        let (out, _rows) = mpsc::channel(16);
        let (_stop, mut stop) = oneshot::channel();
        let run = drive_outcome(&*hub, session, "agent", "initial", None, &out, &mut stop);
        tokio::pin!(run);
        let question = |id: &str| AgentEvent::Approval {
            id: id.into(),
            label: "Which folder?".into(),
            tool: "AskUserQuestion".into(),
            input: serde_json::json!({"questions":[{"question":"Which folder?"}]}),
        };
        tx.try_send(question("a")).unwrap();
        tx.try_send(question("b")).unwrap();
        assert!(futures::poll!(&mut run).is_pending());
        let a = asks.try_recv().unwrap();
        let b = asks.try_recv().unwrap();
        assert!(hub.decline_with_reason(&a.id, "skip a"));
        assert!(futures::poll!(&mut run).is_pending());
        let (id, decision, why, release) = replies.try_recv().unwrap();
        assert_eq!(
            (id.as_str(), decision, why.as_deref()),
            ("a", Decision::Deny, Some("skip a"))
        );

        tx.try_send(AgentEvent::ApprovalResolved {
            id: "b".into(),
            decision: Decision::Deny,
        })
        .unwrap();
        assert!(futures::poll!(&mut run).is_pending());
        assert_eq!(tx.capacity(), tx.max_capacity());
        let pending = hub.pending_ids();
        let late = hub.decline_with_reason(&b.id, "too late");
        assert_eq!((pending, late), (vec![], false));

        // Even an answered question can be withdrawn before its write starts.
        tx.try_send(question("withdrawn")).unwrap();
        tx.try_send(question("c")).unwrap();
        assert!(futures::poll!(&mut run).is_pending());
        let withdrawn = asks.try_recv().unwrap();
        let c = asks.try_recv().unwrap();
        assert!(hub.respond(&withdrawn.id, Decision::Allow));
        assert!(futures::poll!(&mut run).is_pending());
        tx.try_send(AgentEvent::ApprovalResolved {
            id: "withdrawn".into(),
            decision: Decision::Deny,
        })
        .unwrap();
        assert!(hub.decline_with_reason(&c.id, "skip c"));
        assert!(futures::poll!(&mut run).is_pending());
        assert!(replies.is_empty());
        release.send(()).unwrap();
        assert!(futures::poll!(&mut run).is_pending());
        let (id, decision, why, release) = replies.try_recv().unwrap();
        assert_eq!(
            (id.as_str(), decision, why.as_deref()),
            ("c", Decision::Deny, Some("skip c"))
        );
        release.send(()).unwrap();
        tx.try_send(AgentEvent::Done {
            summary: String::new(),
        })
        .unwrap();
        assert_eq!(
            futures::poll!(&mut run),
            std::task::Poll::Ready((String::new(), Outcome::Finished))
        );
        assert!(replies.is_empty());
    }

    enum ApprovalEnd {
        Exit,
        FailedTurn,
        Flood,
        Disconnect,
        Stop,
    }

    async fn ended_during_approval(end: ApprovalEnd) {
        let (tx, events) = mpsc::channel(4);
        let session = Box::new(BlockingContinuation {
            writes: None,
            events,
            continuation_started: Default::default(),
            prompts: AtomicUsize::new(0),
            interrupted: Default::default(),
        });
        let host = std::sync::Arc::new(ApprovalHost {
            asked: Notify::new(),
        });
        let driver_host = host.clone();
        let (out, mut rows) = mpsc::channel(16);
        let (stop_tx, mut stop) = oneshot::channel();
        let run = tokio::spawn(async move {
            drive_outcome(
                &*driver_host,
                session,
                "agent",
                "initial",
                None,
                &out,
                &mut stop,
            )
            .await
        });
        tx.send(AgentEvent::Approval {
            id: "test-approval".into(),
            label: "Test action".into(),
            tool: "test-action".into(),
            input: Value::Null,
        })
        .await
        .unwrap();
        tokio::time::timeout(Duration::from_secs(1), host.asked.notified())
            .await
            .unwrap();
        for delta in ["first", "second"] {
            tx.send(AgentEvent::Text {
                delta: delta.into(),
                phase: None,
            })
            .await
            .unwrap();
        }
        let keep = match end {
            ApprovalEnd::FailedTurn => {
                tx.send(AgentEvent::Error {
                    message: "turn failed".into(),
                })
                .await
                .unwrap();
                tx.send(AgentEvent::Done {
                    summary: String::new(),
                })
                .await
                .unwrap();
                Some(tx)
            }
            ApprovalEnd::Flood => {
                for _ in 0..=DEFERRED_CAP {
                    if tx
                        .send(AgentEvent::Text {
                            delta: String::new(),
                            phase: None,
                        })
                        .await
                        .is_err()
                    {
                        break;
                    }
                }
                Some(tx)
            }
            ApprovalEnd::Exit => {
                tx.send(AgentEvent::Exit {
                    code: Some(1),
                    duration_ms: 0,
                    stderr_tail: "fake provider exited".into(),
                    termination: None,
                })
                .await
                .unwrap();
                Some(tx)
            }
            ApprovalEnd::Disconnect => {
                drop(tx);
                None
            }
            ApprovalEnd::Stop => {
                stop_tx.send(()).unwrap();
                Some(tx)
            }
        };

        let (text, outcome) = tokio::time::timeout(Duration::from_secs(1), run)
            .await
            .expect("provider termination ends the pending approval")
            .unwrap();
        drop(keep);
        if matches!(end, ApprovalEnd::Stop) {
            assert_eq!(outcome, Outcome::Stopped);
            return;
        }
        if matches!(end, ApprovalEnd::Flood) {
            assert!(matches!(outcome, Outcome::Failed(why) if why.contains("approval")));
            return;
        }
        assert!(matches!(outcome, Outcome::Failed(_)));
        assert_eq!(text, "firstsecond");
        let mut deltas = Vec::new();
        while let Ok(event) = rows.try_recv() {
            if let AgentEvent::Text { delta, .. } = event {
                deltas.push(delta);
            }
        }
        assert_eq!(deltas, ["first", "second"]);
    }

    #[tokio::test]
    async fn provider_error_then_done_ends_pending_approval() {
        ended_during_approval(ApprovalEnd::FailedTurn).await;
    }

    #[tokio::test]
    async fn provider_flood_ends_pending_approval() {
        ended_during_approval(ApprovalEnd::Flood).await;
    }

    #[tokio::test]
    async fn provider_exit_ends_pending_approval() {
        ended_during_approval(ApprovalEnd::Exit).await;
    }

    #[tokio::test]
    async fn provider_disconnect_ends_pending_approval() {
        ended_during_approval(ApprovalEnd::Disconnect).await;
    }

    #[tokio::test]
    async fn stop_ends_pending_approval() {
        ended_during_approval(ApprovalEnd::Stop).await;
    }

    /// A CLI that stopped reading its input (stuck in a command): the interrupt is never taken.
    struct DeafSession {
        events: mpsc::Receiver<AgentEvent>,
        _keep: mpsc::Sender<AgentEvent>,
        prompted: std::sync::Arc<Notify>,
        closed: std::sync::Arc<AtomicBool>,
    }

    #[async_trait]
    impl Session for DeafSession {
        fn id(&self) -> Option<String> {
            None
        }
        fn events(&mut self) -> &mut mpsc::Receiver<AgentEvent> {
            &mut self.events
        }
        async fn prompt(&mut self, _text: &str) -> crate::Result<()> {
            self.prompted.notify_one();
            Ok(())
        }
        async fn steer(&mut self, _text: &str) -> crate::Result<()> {
            Ok(())
        }
        async fn interrupt(&mut self) -> crate::Result<()> {
            std::future::pending().await
        }
        async fn respond(&mut self, _id: &str, _decision: Decision) -> crate::Result<()> {
            Ok(())
        }
        async fn fork(&mut self) -> crate::Result<String> {
            Ok("unused".into())
        }
        async fn close(&mut self) {
            self.closed.store(true, Ordering::SeqCst);
        }
    }

    #[tokio::test]
    async fn stop_ends_the_turn_and_closes_the_session_when_the_interrupt_is_never_taken() {
        let (keep, events) = mpsc::channel(4);
        let prompted = std::sync::Arc::new(Notify::new());
        let closed = std::sync::Arc::new(AtomicBool::new(false));
        let session = Box::new(DeafSession {
            events,
            _keep: keep,
            prompted: prompted.clone(),
            closed: closed.clone(),
        });
        let (out, mut events) = mpsc::channel(16);
        let (stop_tx, mut stop) = oneshot::channel();
        let run = tokio::spawn(async move {
            drive_outcome(&SettlingHost, session, "agent", "go", None, &out, &mut stop).await
        });
        tokio::time::timeout(Duration::from_secs(1), prompted.notified())
            .await
            .expect("the turn was prompted");
        stop_tx.send(()).unwrap();
        let (_text, outcome) = tokio::time::timeout(INTERRUPT_GRACE + Duration::from_secs(3), run)
            .await
            .expect("Stop ends the turn though the interrupt is never taken")
            .unwrap();
        assert_eq!(outcome, Outcome::Stopped);
        assert!(closed.load(Ordering::SeqCst), "the session was closed");
        let mut last = None;
        while let Ok(event) = events.try_recv() {
            last = Some(event);
        }
        assert!(
            matches!(
                last,
                Some(AgentEvent::Exit {
                    termination: Some(ExitTermination::Stopped),
                    ..
                })
            ),
            "{last:?}"
        );
    }
}

/// Decision D1: a finished turn hands its session back open ([`drive_keep`]); every other end closes it, and
/// [`drive_outcome`] still closes it after a finished turn.
#[cfg(test)]
mod keep_tests {
    use super::*;
    use sequence_core::sync::Mutex;
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::sync::Arc;
    use tokio::sync::Notify;

    /// Each prompt plays the next scripted turn into the event queue. Records its prompts and whether it was closed.
    struct Scripted {
        tx: mpsc::Sender<AgentEvent>,
        events: mpsc::Receiver<AgentEvent>,
        turns: VecDeque<Vec<AgentEvent>>,
        prompts: Arc<Mutex<Vec<String>>>,
        closed: Arc<AtomicBool>,
        prompted: Arc<Notify>,
    }

    struct Probe {
        prompts: Arc<Mutex<Vec<String>>>,
        closed: Arc<AtomicBool>,
        prompted: Arc<Notify>,
    }

    fn scripted(turns: Vec<Vec<AgentEvent>>) -> (Box<dyn Session>, Probe) {
        scripted_with_capacity(turns, 64)
    }

    fn scripted_with_capacity(
        turns: Vec<Vec<AgentEvent>>,
        capacity: usize,
    ) -> (Box<dyn Session>, Probe) {
        let (tx, events) = mpsc::channel(capacity);
        let probe = Probe {
            prompts: Arc::default(),
            closed: Arc::default(),
            prompted: Arc::default(),
        };
        let s = Scripted {
            tx,
            events,
            turns: turns.into(),
            prompts: probe.prompts.clone(),
            closed: probe.closed.clone(),
            prompted: probe.prompted.clone(),
        };
        (Box::new(s), probe)
    }

    #[async_trait]
    impl Session for Scripted {
        fn id(&self) -> Option<String> {
            Some("sess-1".into())
        }
        fn events(&mut self) -> &mut mpsc::Receiver<AgentEvent> {
            &mut self.events
        }
        async fn prompt(&mut self, text: &str) -> crate::Result<()> {
            self.prompts.lock().unwrap().push(text.into());
            for ev in self.turns.pop_front().unwrap_or_default() {
                self.tx.send(ev).await.unwrap();
            }
            self.prompted.notify_one();
            Ok(())
        }
        async fn steer(&mut self, _text: &str) -> crate::Result<()> {
            Ok(())
        }
        async fn interrupt(&mut self) -> crate::Result<()> {
            Ok(())
        }
        async fn respond(&mut self, id: &str, decision: Decision) -> crate::Result<()> {
            if id == "blocked" {
                self.tx.send(text("replying")).await.unwrap();
                return std::future::pending().await;
            }
            self.tx.send(text("before")).await.unwrap();
            self.tx
                .send(AgentEvent::ApprovalResolved {
                    id: id.into(),
                    decision,
                })
                .await
                .unwrap();
            self.tx.send(done()).await.unwrap();
            Ok(())
        }
        async fn fork(&mut self) -> crate::Result<String> {
            Ok("unused".into())
        }
        async fn close(&mut self) {
            self.closed.store(true, Ordering::SeqCst);
        }
    }

    /// A host whose only other agent is `next` (when given), opened as `opened`.
    struct OneOther {
        next: Mutex<Option<Box<dyn Session>>>,
    }

    #[async_trait]
    impl Host for OneOther {
        async fn open(&self, _agent: &str, _program: &Path) -> Result<Box<dyn Session>, String> {
            self.next
                .lock()
                .unwrap()
                .take()
                .ok_or_else(|| "nothing else opens".to_string())
        }
        async fn approve(&self, _tool: &str, _input: Value) -> Decision {
            Decision::Allow
        }
        fn account_id(&self, agent: &str) -> String {
            format!("acc_{agent}")
        }
        async fn candidates(&self, _current: &str) -> Vec<Candidate> {
            if self.next.lock().unwrap().is_some() {
                vec![Candidate {
                    agent: "codex".into(),
                    program: "fake-codex".into(),
                }]
            } else {
                vec![]
            }
        }
    }

    fn plain() -> OneOther {
        OneOther {
            next: Mutex::new(None),
        }
    }

    fn text(t: &str) -> AgentEvent {
        AgentEvent::Text {
            delta: t.into(),
            phase: None,
        }
    }

    fn done() -> AgentEvent {
        AgentEvent::Done {
            summary: String::new(),
        }
    }

    async fn keep_turn(
        host: &dyn Host,
        s: Box<dyn Session>,
        prompt: &str,
        failover: Option<Failover>,
        stop: oneshot::Receiver<()>,
    ) -> (String, Outcome, Option<Kept>, Vec<AgentEvent>) {
        let (tx, mut rx) = mpsc::channel(64);
        let mut stop = stop;
        let (text, outcome, kept) = tokio::time::timeout(
            Duration::from_secs(10),
            drive_keep(host, s, "claude", prompt, failover, &tx, &mut stop),
        )
        .await
        .expect("the turn ended");
        drop(tx);
        let mut evs = vec![];
        while let Some(e) = rx.recv().await {
            evs.push(e);
        }
        (text, outcome, kept, evs)
    }

    fn no_stop() -> oneshot::Receiver<()> {
        let (tx, rx) = oneshot::channel();
        std::mem::forget(tx);
        rx
    }

    #[tokio::test]
    async fn stalled_output_keeps_every_delta_in_order() {
        let chunks: Vec<_> = (0..5000).map(|i| format!("{i}\n")).collect();
        let events: Vec<_> = chunks.iter().map(|s| text(s)).chain([done()]).collect();
        let (s, _) = scripted_with_capacity(vec![events], chunks.len() + 1);
        let (said, outcome, _, events) = keep_turn(&plain(), s, "go", None, no_stop()).await;
        assert_eq!(outcome, Outcome::Finished);
        assert_eq!(said, chunks.concat());
        let delivered: String = events
            .iter()
            .filter_map(|e| match e {
                AgentEvent::Text { delta, .. } => Some(delta.as_str()),
                _ => None,
            })
            .collect();
        assert_eq!(delivered.len(), said.len());
        assert_eq!(delivered, said);

        let dir = tempfile::tempdir().unwrap();
        let db = dir.path().join("stream.db");
        let store = sequence_core::Store::open(&db).unwrap();
        let thread = store.create_thread("stream", "claude", None).unwrap();
        for event in &events {
            store.record_event(thread, "claude", "d0", event).unwrap();
        }
        drop(store);
        let reopened = sequence_core::Store::open(&db).unwrap();
        let stored: String = reopened
            .messages(thread, 0, 5002)
            .unwrap()
            .iter()
            .filter_map(|row| match AgentEvent::parse_line(&row.body) {
                AgentEvent::Text { delta, .. } => Some(delta),
                _ => None,
            })
            .collect();
        assert_eq!(stored, said);
        assert!(matches!(
            events.as_slice(),
            [.., AgentEvent::Done { .. }, AgentEvent::Exit { .. }]
        ));
    }

    #[tokio::test]
    async fn stalled_output_reports_non_coalescible_overflow() {
        let mut events = vec![
            AgentEvent::Thinking {
                text: "thinking".into()
            };
            5000
        ];
        events.push(done());
        let (s, _) = scripted_with_capacity(vec![events], 5001);
        let (_, outcome, kept, events) = keep_turn(&plain(), s, "go", None, no_stop()).await;
        assert!(matches!(outcome, Outcome::Failed(_)));
        assert!(kept.is_none());
        assert!(events.iter().any(
            |ev| matches!(ev, AgentEvent::Error { message } if message.contains("incomplete"))
        ));
        assert!(!events
            .iter()
            .any(|ev| matches!(ev, AgentEvent::Done { .. })));
    }

    #[tokio::test]
    async fn stop_interrupts_a_blocked_approval_reply() {
        let (session, probe) = scripted(vec![vec![AgentEvent::Approval {
            id: "blocked".into(),
            tool: "example".into(),
            label: "A question".into(),
            input: Value::Null,
        }]]);
        let (stop, stopped) = oneshot::channel();
        let host = plain();
        let run = keep_turn(&host, session, "first", None, stopped);
        tokio::pin!(run);
        assert!(futures::poll!(&mut run).is_pending());
        assert_eq!(*probe.prompts.lock().unwrap(), ["first"]);
        stop.send(()).unwrap();
        let (_, outcome, kept, _) = tokio::time::timeout(Duration::from_secs(1), run)
            .await
            .expect("Stop cancels the reply");
        assert_eq!(outcome, Outcome::Stopped);
        assert!(kept.is_none());
    }

    #[tokio::test]
    async fn full_provider_queue_during_an_approval_reply_keeps_event_order_and_the_session() {
        let approval = AgentEvent::Approval {
            id: "request".into(),
            tool: "example".into(),
            label: "A question".into(),
            input: Value::Null,
        };
        let (session, _) = scripted_with_capacity(vec![vec![approval], vec![done()]], 1);
        let (said, outcome, kept, events) =
            keep_turn(&plain(), session, "first", None, no_stop()).await;
        assert_eq!((said.as_str(), outcome), ("before", Outcome::Finished));
        assert!(
            matches!(events.as_slice(), [
            AgentEvent::Text { .. },
            AgentEvent::ApprovalResolved { id, decision: Decision::Allow },
            AgentEvent::Done { .. },
            AgentEvent::Exit { .. }
        ] if id == "request"),
            "{events:?}"
        );
        let (_, outcome, _, _) =
            keep_turn(&plain(), kept.unwrap().session, "next", None, no_stop()).await;
        assert_eq!(outcome, Outcome::Finished);
    }

    #[tokio::test]
    async fn a_finished_turn_hands_its_session_back_open_and_the_next_turn_runs_on_it() {
        let session = AgentEvent::Session {
            session_id: "sess-1".into(),
            model: "fake-sonnet".into(),
        };
        let (s, probe) = scripted(vec![
            vec![session.clone(), text("one"), done()],
            vec![text("two"), done()],
        ]);
        let host = plain();
        let (said, outcome, kept, evs) = keep_turn(&host, s, "first", None, no_stop()).await;
        assert_eq!((said.as_str(), &outcome), ("one", &Outcome::Finished));
        assert!(
            evs.iter().any(|e| matches!(
                e,
                AgentEvent::Exit {
                    code: Some(0),
                    termination: None,
                    ..
                }
            )),
            "the turn still ends with its Exit: {evs:?}"
        );
        let kept = kept.expect("a finished turn hands its session back");
        assert!(
            !probe.closed.load(Ordering::SeqCst),
            "the session was closed"
        );
        assert_eq!(kept.session_event, Some(session));
        let (said, outcome, kept, _) =
            keep_turn(&host, kept.session, "second", None, no_stop()).await;
        assert_eq!((said.as_str(), &outcome), ("two", &Outcome::Finished));
        assert!(kept.is_some());
        assert_eq!(*probe.prompts.lock().unwrap(), ["first", "second"]);
        assert!(!probe.closed.load(Ordering::SeqCst));
    }

    /// A reply's words before a tool call and after it must not be stored glued
    /// ("then build the page.Built a one-page brief"). Words after a step start a paragraph of their own.
    #[tokio::test]
    async fn words_after_a_step_start_a_new_paragraph_of_the_reply() {
        let step: AgentEvent = serde_json::from_value(serde_json::json!({ "type": "step", "kind": "read", "label": "Read", "target": "README.md", "status": "done" })).unwrap();
        let (s, _probe) = scripted(vec![vec![
            text("I'll read the README, then build the page."),
            step,
            text("Built a one-page brief."),
            done(),
        ]]);
        let (said, outcome, _, _) = keep_turn(&plain(), s, "first", None, no_stop()).await;
        assert_eq!(outcome, Outcome::Finished);
        assert_eq!(
            said,
            "I'll read the README, then build the page.\n\nBuilt a one-page brief."
        );
    }

    #[tokio::test]
    async fn drive_outcome_still_closes_a_finished_session() {
        let (s, probe) = scripted(vec![vec![text("one"), done()]]);
        let (tx, _rx) = mpsc::channel(64);
        let (_, outcome) =
            drive_outcome(&plain(), s, "claude", "first", None, &tx, &mut no_stop()).await;
        assert_eq!(outcome, Outcome::Finished);
        assert!(probe.closed.load(Ordering::SeqCst));
    }

    #[tokio::test]
    async fn a_failed_limited_or_crashed_turn_closes_its_session() {
        let exit = AgentEvent::Exit {
            code: None,
            duration_ms: 0,
            stderr_tail: String::new(),
            termination: Some(ExitTermination::Unexpected),
        };
        for (turn, want) in [
            (
                vec![
                    AgentEvent::Error {
                        message: "API Error: 500 Internal server error".into(),
                    },
                    done(),
                ],
                "failed",
            ),
            (
                vec![AgentEvent::Error {
                    message: "Claude AI usage limit reached|1893456000".into(),
                }],
                "limit",
            ),
            (vec![text("partial"), exit.clone()], "failed"),
        ] {
            let (s, probe) = scripted(vec![turn]);
            let (_, outcome, kept, _) = keep_turn(&plain(), s, "first", None, no_stop()).await;
            let got = match outcome {
                Outcome::Failed(_) => "failed",
                Outcome::Limit(_) => "limit",
                _ => "other",
            };
            assert_eq!(got, want, "{outcome:?}");
            assert!(kept.is_none(), "{want}: the session was handed back");
            assert!(probe.closed.load(Ordering::SeqCst), "{want}: not closed");
        }
    }

    #[tokio::test]
    async fn a_stopped_turn_closes_its_session() {
        let (s, probe) = scripted(vec![vec![text("partial")]]);
        let (stop_tx, stop) = oneshot::channel();
        let prompted = probe.prompted.clone();
        tokio::spawn(async move {
            prompted.notified().await;
            let _ = stop_tx.send(());
        });
        let (_, outcome, kept, _) = keep_turn(&plain(), s, "first", None, stop).await;
        assert_eq!(outcome, Outcome::Stopped);
        assert!(kept.is_none());
        assert!(probe.closed.load(Ordering::SeqCst));
    }

    /// Claude had said half a sentence when its limit moved the turn to Codex. Codex's words start a
    /// paragraph of their own in the text the drive returns and in what it sends, never glued on ("...the configSure").
    #[tokio::test]
    async fn the_next_agents_words_after_a_failover_start_a_paragraph_of_their_own() {
        let (s, _) = scripted(vec![vec![
            text("I'll start by checking the config"),
            AgentEvent::Error {
                message: "Claude AI usage limit reached|1893456000".into(),
            },
        ]]);
        let (next, _) = scripted(vec![vec![text("Sure, I'll look at it."), done()]]);
        let host = OneOther {
            next: Mutex::new(Some(next)),
        };
        let (_tx, limits) = broadcast::channel(1);
        let failover = Failover {
            limits,
            handoff: Box::new(|_, _| "continue".into()),
            on_switch: None,
        };
        let (said, outcome, _, evs) = keep_turn(&host, s, "first", Some(failover), no_stop()).await;
        assert_eq!(outcome, Outcome::Finished);
        assert_eq!(
            said,
            "I'll start by checking the config\n\nSure, I'll look at it."
        );
        let sent: String = evs
            .iter()
            .filter_map(|e| match e {
                AgentEvent::Text { delta, .. } => Some(delta.as_str()),
                _ => None,
            })
            .collect();
        assert_eq!(sent, said, "what the run sends reads the same");
    }

    /// The first agent's words already ended in a line break: the run sends only the breaks they still lack, so
    /// anything that joins what it sends reads as the drive's own text, never with blank lines between.
    #[tokio::test]
    async fn a_takeover_after_words_that_end_a_line_sends_only_the_breaks_they_lack() {
        for ended in ["Done.\n", "Done.\n\n"] {
            let (s, _) = scripted(vec![vec![
                text(ended),
                AgentEvent::Error {
                    message: "Claude AI usage limit reached|1893456000".into(),
                },
            ]]);
            let (next, _) = scripted(vec![vec![text("Next."), done()]]);
            let host = OneOther {
                next: Mutex::new(Some(next)),
            };
            let (_tx, limits) = broadcast::channel(1);
            let failover = Failover {
                limits,
                handoff: Box::new(|_, _| "continue".into()),
                on_switch: None,
            };
            let (said, outcome, _, evs) =
                keep_turn(&host, s, "first", Some(failover), no_stop()).await;
            assert_eq!(outcome, Outcome::Finished);
            assert_eq!(said, "Done.\n\nNext.", "{ended:?}");
            let sent: String = evs
                .iter()
                .filter_map(|e| match e {
                    AgentEvent::Text { delta, .. } => Some(delta.as_str()),
                    _ => None,
                })
                .collect();
            assert_eq!(sent, said, "{ended:?}");
        }
    }

    struct Withdrawing {
        other: OneOther,
        removed: Mutex<Option<String>>,
        stop: Mutex<Option<oneshot::Sender<()>>>,
    }

    #[async_trait]
    impl Host for Withdrawing {
        async fn service_start(&self, _agent: &str) -> Option<(String, Vec<Candidate>)> {
            let stop = self.stop.lock().unwrap().take();
            if let Some(stop) = stop {
                stop.send(()).unwrap();
                return std::future::pending().await;
            }
            None
        }
        fn require_provider(&self, agent: &str) -> Result<(), String> {
            if self.removed.lock().unwrap().as_deref() == Some(agent) {
                return Err(format!("removed {agent}"));
            }
            Ok(())
        }
        async fn open(&self, agent: &str, program: &Path) -> Result<Box<dyn Session>, String> {
            let session = self.other.open(agent, program).await?;
            *self.removed.lock().unwrap() = Some(agent.into());
            Ok(session)
        }
        async fn approve(&self, _tool: &str, _input: Value) -> Decision {
            Decision::Deny
        }
        fn account_id(&self, agent: &str) -> String {
            self.other.account_id(agent)
        }
        async fn candidates(&self, current: &str) -> Vec<Candidate> {
            self.other.candidates(current).await
        }
        async fn settle_open_tasks(&self) -> Option<Vec<Settled>> {
            let mut removed = self.removed.lock().unwrap();
            if removed.is_some() {
                return None;
            }
            *removed = Some("claude".into());
            Some(vec![Settled {
                task_id: "child".into(),
                status: sequence_core::runs::TaskStatus::Done,
                result: "child result".into(),
                receipt: None,
            }])
        }
    }

    #[tokio::test]
    async fn stop_during_service_lookup_ends_without_a_prompt() {
        let (s, probe) = scripted(vec![vec![done()]]);
        let (tx, stop) = oneshot::channel();
        let host = Withdrawing {
            other: plain(),
            removed: Mutex::new(None),
            stop: Mutex::new(Some(tx)),
        };
        let (_, outcome, kept, _) = keep_turn(&host, s, "first", None, stop).await;
        assert_eq!(outcome, Outcome::Stopped);
        assert!(probe.prompts.lock().unwrap().is_empty());
        assert!(probe.closed.load(Ordering::SeqCst));
        assert!(kept.is_none());
    }

    #[tokio::test]
    async fn withdrawn_successor_never_receives_the_handoff() {
        let (s, _) = scripted(vec![vec![AgentEvent::Error {
            message: "Claude AI usage limit reached|1893456000".into(),
        }]]);
        let (next, probe) = scripted(vec![vec![done()]]);
        let host = Withdrawing {
            other: OneOther {
                next: Mutex::new(Some(next)),
            },
            removed: Mutex::new(None),
            stop: Mutex::new(None),
        };
        let (_tx, limits) = broadcast::channel(1);
        let failover = Failover {
            limits,
            handoff: Box::new(|_, _| "private handoff".into()),
            on_switch: None,
        };
        let (_, outcome, kept, events) =
            keep_turn(&host, s, "first", Some(failover), no_stop()).await;
        assert!(probe.prompts.lock().unwrap().is_empty());
        assert!(probe.closed.load(Ordering::SeqCst));
        assert!(kept.is_none());
        assert_eq!(outcome, Outcome::Failed("removed codex".into()));
        assert!(!events
            .iter()
            .any(|e| matches!(e, AgentEvent::ProviderSwitch { .. })));
    }

    #[tokio::test]
    async fn withdrawn_lead_never_receives_the_child_result() {
        let (s, probe) = scripted(vec![vec![done()], vec![done()]]);
        let host = Withdrawing {
            other: plain(),
            removed: Mutex::new(None),
            stop: Mutex::new(None),
        };
        let (_, outcome, kept, events) = keep_turn(&host, s, "first", None, no_stop()).await;
        assert_eq!(*probe.prompts.lock().unwrap(), ["first"]);
        assert!(probe.closed.load(Ordering::SeqCst));
        assert!(kept.is_none());
        assert_eq!(outcome, Outcome::Failed("removed claude".into()));
        assert!(!events.iter().any(|e| matches!(e, AgentEvent::Done { .. })));
        assert!(matches!(
            events.last(),
            Some(AgentEvent::Exit { code: Some(1), .. })
        ));
    }

    #[tokio::test]
    async fn a_turn_that_moved_to_another_agent_hands_back_nothing() {
        let (s, first) = scripted(vec![vec![AgentEvent::Error {
            message: "Claude AI usage limit reached|1893456000".into(),
        }]]);
        let (next, second) = scripted(vec![vec![text("took over"), done()]]);
        let host = OneOther {
            next: Mutex::new(Some(next)),
        };
        let (_tx, limits) = broadcast::channel(1);
        let failover = Failover {
            limits,
            handoff: Box::new(|_, _| "continue".into()),
            on_switch: None,
        };
        let (said, outcome, kept, _) =
            keep_turn(&host, s, "first", Some(failover), no_stop()).await;
        assert_eq!((said.as_str(), &outcome), ("took over", &Outcome::Finished));
        assert!(
            kept.is_none(),
            "the successor's session must not be kept as Claude's"
        );
        assert!(first.closed.load(Ordering::SeqCst));
        assert!(second.closed.load(Ordering::SeqCst));
    }
}

/// T-198: every agent out of usage pauses the thread once, resumes at the earliest reset on the first agent in the
/// person's order, and offers "Switch now" only when an agent could take over. Scripted sessions on a paused clock.
#[cfg(test)]
mod pause_tests {
    use super::*;
    use sequence_core::sync::Mutex;
    use std::collections::HashMap;
    use std::sync::atomic::{AtomicBool, Ordering};

    /// The host's clock: epoch second 1000. The limits below reset at 4600 (an hour later) and 5200.
    const NOW: i64 = 1000;

    struct Script {
        events: mpsc::Receiver<AgentEvent>,
    }

    #[async_trait]
    impl Session for Script {
        fn id(&self) -> Option<String> {
            None
        }
        fn events(&mut self) -> &mut mpsc::Receiver<AgentEvent> {
            &mut self.events
        }
        async fn prompt(&mut self, _text: &str) -> crate::Result<()> {
            Ok(())
        }
        async fn steer(&mut self, _text: &str) -> crate::Result<()> {
            Ok(())
        }
        async fn interrupt(&mut self) -> crate::Result<()> {
            Ok(())
        }
        async fn respond(&mut self, _id: &str, _decision: Decision) -> crate::Result<()> {
            Ok(())
        }
        async fn fork(&mut self) -> crate::Result<String> {
            Ok("unused".into())
        }
        async fn close(&mut self) {}
    }

    fn session(events: Vec<AgentEvent>) -> Box<dyn Session> {
        let (tx, rx) = mpsc::channel(16);
        for ev in events {
            tx.try_send(ev).unwrap();
        }
        Box::new(Script { events: rx })
    }

    fn limit(reset: i64) -> Vec<AgentEvent> {
        vec![AgentEvent::Error {
            message: format!("Claude AI usage limit reached|{reset}"),
        }]
    }

    fn finished(text: &str) -> Vec<AgentEvent> {
        vec![
            AgentEvent::Text {
                delta: text.into(),
                phase: None,
            },
            AgentEvent::Done {
                summary: String::new(),
            },
        ]
    }

    fn cand(agent: &str) -> Candidate {
        Candidate {
            agent: agent.into(),
            program: format!("/bin/{agent}").into(),
        }
    }

    /// `order` is the person's order. `scripts` are what each agent's next opens do: a session, or a failed open (`None`).
    struct PauseHost {
        order: Vec<&'static str>,
        pauses: bool,
        press: AtomicBool,
        scripts: Mutex<HashMap<String, Vec<Option<Vec<AgentEvent>>>>>,
        opened: Mutex<Vec<String>>,
    }

    impl PauseHost {
        fn new(
            order: &[&'static str],
            pauses: bool,
            scripts: Vec<(&str, Vec<Option<Vec<AgentEvent>>>)>,
        ) -> PauseHost {
            PauseHost {
                order: order.to_vec(),
                pauses,
                press: AtomicBool::new(false),
                scripts: Mutex::new(
                    scripts
                        .into_iter()
                        .map(|(a, s)| (a.to_string(), s))
                        .collect(),
                ),
                opened: Mutex::default(),
            }
        }
    }

    #[async_trait]
    impl Host for PauseHost {
        async fn open(&self, agent: &str, _program: &Path) -> Result<Box<dyn Session>, String> {
            self.opened.lock().unwrap().push(agent.into());
            let mut scripts = self.scripts.lock().unwrap();
            let next = scripts.get_mut(agent).filter(|s| !s.is_empty());
            match next.and_then(|s| s.remove(0)) {
                Some(events) => Ok(session(events)),
                None => Err("cooling down".into()),
            }
        }
        async fn approve(&self, _tool: &str, _input: Value) -> Decision {
            Decision::Allow
        }
        fn account_id(&self, agent: &str) -> String {
            agent.into()
        }
        async fn candidates(&self, current: &str) -> Vec<Candidate> {
            self.order
                .iter()
                .filter(|a| **a != current)
                .map(|a| cand(a))
                .collect()
        }
        fn pauses(&self) -> bool {
            self.pauses
        }
        fn now(&self) -> i64 {
            NOW
        }
        async fn switch_now(&self) {
            if self.press.load(Ordering::SeqCst) {
                return;
            }
            std::future::pending().await
        }
    }

    fn failover() -> (Failover, broadcast::Sender<String>) {
        let (tx, rx) = broadcast::channel(4);
        let f = Failover {
            limits: rx,
            handoff: Box::new(|_, partial| format!("continue after: {partial}")),
            on_switch: None,
        };
        (f, tx)
    }

    struct Ran {
        events: Vec<AgentEvent>,
        outcome: Outcome,
        waited: Duration,
    }

    /// Drive a turn that starts on claude (whose session says `first`); `stop_on_pause` presses Stop once the notice is out.
    async fn run(host: &PauseHost, first: Vec<AgentEvent>, stop_on_pause: bool) -> Ran {
        let (fo, _limits) = failover();
        let (tx, mut rx) = mpsc::channel(64);
        let (stop_tx, mut stop) = oneshot::channel::<()>();
        let started = tokio::time::Instant::now();
        let driving = async move {
            let r = drive_outcome(
                host,
                session(first),
                "claude",
                "go",
                Some(fo),
                &tx,
                &mut stop,
            )
            .await;
            drop(tx);
            r
        };
        let watch = async {
            let mut events = Vec::new();
            let mut stop_tx = Some(stop_tx);
            while let Some(ev) = rx.recv().await {
                if stop_on_pause && matches!(ev, AgentEvent::Paused { .. }) {
                    if let Some(s) = stop_tx.take() {
                        let _ = s.send(());
                    }
                }
                events.push(ev);
            }
            events
        };
        let ((_, outcome), events) = tokio::join!(driving, watch);
        Ran {
            events,
            outcome,
            waited: started.elapsed(),
        }
    }

    fn paused(evs: &[AgentEvent]) -> Vec<(i64, Option<String>)> {
        evs.iter()
            .filter_map(|e| match e {
                AgentEvent::Paused {
                    resume_at,
                    switch_to,
                } => Some((*resume_at, switch_to.clone())),
                _ => None,
            })
            .collect()
    }

    fn errors(evs: &[AgentEvent]) -> usize {
        evs.iter()
            .filter(|e| matches!(e, AgentEvent::Error { .. }))
            .count()
    }

    fn switches(evs: &[AgentEvent]) -> Vec<(String, String)> {
        evs.iter()
            .filter_map(|e| match e {
                AgentEvent::ProviderSwitch { from, to, .. } => Some((from.clone(), to.clone())),
                _ => None,
            })
            .collect()
    }

    /// Fake clock: the paused tokio clock jumps the hour the notice names, and the turn goes on by itself.
    #[tokio::test(start_paused = true)]
    async fn every_agent_out_of_usage_pauses_once_and_resumes_at_the_earliest_reset_on_the_first_in_order(
    ) {
        let host = PauseHost::new(
            &["claude", "codex"],
            true,
            vec![
                ("codex", vec![Some(limit(5200))]),
                ("claude", vec![Some(finished("back on claude"))]),
            ],
        );
        let ran = run(&host, limit(4600), false).await;
        // Claude hit its limit and moved to Codex; Codex hit its too: one notice, no fallback left.
        assert_eq!(paused(&ran.events), [(4600, None)], "{:?}", ran.events);
        // The reset brings it back to Claude, a second logged hop.
        assert_eq!(
            switches(&ran.events),
            [
                ("claude".to_string(), "codex".to_string()),
                ("codex".to_string(), "claude".to_string())
            ]
        );
        // Resumed by itself after the 3,600 seconds, on the first agent of the person's order, with no error shown.
        assert_eq!(*host.opened.lock().unwrap(), ["codex", "claude"]);
        assert!(ran.waited >= Duration::from_secs(3600), "{:?}", ran.waited);
        assert_eq!(errors(&ran.events), 0, "{:?}", ran.events);
        assert!(ran
            .events
            .iter()
            .any(|e| matches!(e, AgentEvent::Text { delta, .. } if delta == "back on claude")));
        assert_eq!(ran.outcome, Outcome::Finished);
    }

    /// "Switch now" is offered when an agent that has not hit its limit exists (here one that was cooling down when the
    /// turn first looked) and goes through the normal switch path; with the reset an hour away, nothing waits.
    #[tokio::test(start_paused = true)]
    async fn switch_now_is_offered_with_a_fallback_and_continues_on_it_through_the_logged_switch() {
        let host = PauseHost::new(
            &["claude", "gemini"],
            true,
            vec![("gemini", vec![None, Some(finished("on gemini"))])],
        );
        host.press.store(true, Ordering::SeqCst);
        let ran = run(&host, limit(4600), false).await;
        assert_eq!(
            paused(&ran.events),
            [(4600, Some("gemini".to_string()))],
            "{:?}",
            ran.events
        );
        assert_eq!(
            switches(&ran.events),
            [("claude".to_string(), "gemini".to_string())]
        );
        assert!(ran.waited < Duration::from_secs(60), "{:?}", ran.waited);
        assert_eq!(errors(&ran.events), 0, "{:?}", ran.events);
        assert_eq!(ran.outcome, Outcome::Finished);
    }

    #[tokio::test(start_paused = true)]
    async fn a_paused_turn_cannot_park_its_successor_under_the_original_provider() {
        let host = PauseHost::new(
            &["claude", "gemini"],
            true,
            vec![("gemini", vec![None, Some(finished("on gemini"))])],
        );
        host.press.store(true, Ordering::SeqCst);
        let (fo, _limits) = failover();
        let (tx, _rx) = mpsc::channel(64);
        let (_stop_tx, mut stop) = oneshot::channel();
        let (reply, outcome, kept) = drive_keep(
            &host,
            session(limit(4600)),
            "claude",
            "go",
            Some(fo),
            &tx,
            &mut stop,
        )
        .await;
        assert_eq!(outcome, Outcome::Finished);
        assert_eq!(reply, "on gemini");
        assert!(kept.is_none(), "Gemini would be reused as Claude");
    }

    /// No fallback, no action: the notice carries no switch target when every other agent already hit its limit or there
    /// is none. A retry that opens nothing does not announce the pause again, and the limit is then shown as it was.
    #[tokio::test(start_paused = true)]
    async fn no_fallback_hides_switch_now_and_a_failed_resume_does_not_repeat_the_notice() {
        let host = PauseHost::new(&["claude"], true, vec![]);
        let ran = run(&host, limit(4600), false).await;
        assert_eq!(paused(&ran.events), [(4600, None)], "{:?}", ran.events);
        // The reset came, claude could not be opened: the limit error, once, and the thread is over.
        assert_eq!(errors(&ran.events), 1, "{:?}", ran.events);
        assert!(
            matches!(ran.outcome, Outcome::Limit(_)),
            "{:?}",
            ran.outcome
        );
    }

    /// Cancel: Stop during the pause ends the turn stopped, and nothing is opened at the reset.
    #[tokio::test(start_paused = true)]
    async fn stop_cancels_the_pause() {
        let host = PauseHost::new(
            &["claude"],
            true,
            vec![("claude", vec![Some(finished("never"))])],
        );
        let ran = run(&host, limit(4600), true).await;
        assert_eq!(paused(&ran.events).len(), 1);
        assert_eq!(ran.outcome, Outcome::Stopped);
        assert!(host.opened.lock().unwrap().is_empty());
        assert!(ran.events.iter().any(|e| matches!(
            e,
            AgentEvent::Exit {
                termination: Some(ExitTermination::Stopped),
                ..
            }
        )));
    }

    /// The flag off (a host that does not pause), a reset already past and a limit that names no reset all keep
    /// today's error and never announce a pause.
    #[tokio::test(start_paused = true)]
    async fn without_the_flag_or_a_future_reset_the_limit_error_is_shown_as_before() {
        for (pauses, first) in [
            (false, limit(4600)),
            (true, limit(NOW - 1)),
            (
                true,
                vec![AgentEvent::Error {
                    message: "You've hit your usage limit.".into(),
                }],
            ),
        ] {
            let host = PauseHost::new(&["claude"], pauses, vec![]);
            let ran = run(&host, first, false).await;
            assert!(paused(&ran.events).is_empty(), "{:?}", ran.events);
            assert_eq!(errors(&ran.events), 1, "{:?}", ran.events);
            assert!(
                matches!(ran.outcome, Outcome::Limit(_)),
                "{:?}",
                ran.outcome
            );
        }
    }

    fn block<T>(f: impl std::future::Future<Output = T>) -> T {
        tokio::runtime::Builder::new_current_thread()
            .enable_time()
            .build()
            .unwrap()
            .block_on(f)
    }

    fn agents(max: usize) -> impl proptest::strategy::Strategy<Value = Vec<&'static str>> {
        proptest::collection::vec(
            proptest::sample::select(vec!["claude", "codex", "gemini"]),
            0..max,
        )
    }

    async fn search(candidates: &[&str], works: bool) -> (Option<String>, Vec<String>) {
        let order: Vec<&'static str> = vec!["claude", "codex", "gemini"];
        let scripts = order
            .iter()
            .map(|a| (*a, if works { vec![Some(vec![])] } else { vec![] }))
            .collect();
        let host = PauseHost::new(&order, false, scripts);
        let cands: Vec<Candidate> = candidates.iter().map(|a| cand(a)).collect();
        let (_keep, mut stop) = oneshot::channel::<()>();
        let next = open_next(
            &host,
            "claude",
            &mut vec!["claude".into()],
            &cands,
            &mut stop,
        )
        .await;
        let to = match next {
            Next::Opened(to, _) => Some(to),
            _ => None,
        };
        let opened = host.opened.lock().unwrap().clone();
        (to, opened)
    }

    proptest::proptest! {
        #[test]
        fn provider_switch_waits_until_current_turn_ends(n in 0usize..6) {
            let mut first: Vec<AgentEvent> = (0..n)
                .map(|i| AgentEvent::Text { delta: format!("t{i}"), phase: None })
                .collect();
            first.extend(limit(5200));
            let host = PauseHost::new(
                &["claude", "codex"],
                false,
                vec![("codex", vec![Some(finished("later"))])],
            );
            let ran = block(run(&host, first, false));
            let at = ran
                .events
                .iter()
                .position(|e| matches!(e, AgentEvent::ProviderSwitch { .. }))
                .expect("the limit moved the turn");
            proptest::prop_assert_eq!(at, n + 1, "{:?}", ran.events);
            proptest::prop_assert_eq!(switches(&ran.events).len(), 1);
            let only_text = ran.events[..n]
                .iter()
                .all(|e| matches!(e, AgentEvent::Text { .. }));
            proptest::prop_assert!(only_text);
        }

        #[test]
        fn fallback_never_selects_another_account_of_same_provider(candidates in agents(8)) {
            let (to, opened) = block(search(&candidates, true));
            proptest::prop_assert!(to.as_deref() != Some("claude"));
            proptest::prop_assert!(!opened.iter().any(|a| a == "claude"));
        }

        #[test]
        fn failed_provider_is_not_revisited_within_one_turn(candidates in agents(10)) {
            let (to, opened) = block(search(&candidates, false));
            let mut once = opened.clone();
            once.sort();
            once.dedup();
            proptest::prop_assert!(to.is_none());
            proptest::prop_assert_eq!(once.len(), opened.len());
        }

        #[test]
        fn empty_eligible_graph_emits_error_without_open_or_switch(n in 0usize..4, same in 0usize..3) {
            let mut first: Vec<AgentEvent> = (0..n)
                .map(|_| AgentEvent::Text { delta: "t".into(), phase: None })
                .collect();
            first.extend(limit(5200));
            let order = vec!["claude"; same + 1];
            let host = PauseHost::new(&order, false, vec![]);
            let ran = block(run(&host, first, false));
            proptest::prop_assert_eq!(errors(&ran.events), 1);
            proptest::prop_assert!(switches(&ran.events).is_empty());
            proptest::prop_assert!(host.opened.lock().unwrap().is_empty());
            let finished = ran.events.iter().any(|e| matches!(e, AgentEvent::Done { .. }));
            proptest::prop_assert!(!finished);
        }
    }
}
