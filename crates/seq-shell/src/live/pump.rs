//! The event pump: every event of a run stored, tapped and shown, its usage kept, and the failover host.
use super::*;
use sequence_core::{StepKind, StepStatus, TextPhase};

impl Live {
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
        app_key: Option<&str>,
    ) -> crate::settlement::SettlementNotice {
        let mut notice =
            crate::settlement::settle(self.store.clone(), thread_id, run_id, project, outcome)
                .await;
        // The room may have been removed while settlement was in progress.
        if let (Some(key), Some(url)) = (app_key, seq_providers::brief::app_url(reply)) {
            let store = self.store.guard();
            if app_url_key(&store, thread_id).as_deref() == Some(key) {
                let _ = store.set_kv(key, &url);
                notice.app_url = Some(url);
            }
        }
        let _ = self.events.send("thread://settlement", &notice);
        // A team check that failed goes back to the agent as its next turn (check_fix.rs).
        self.check_fix(thread_id, &notice.summary);
        notice
    }

    /// One turn: prompt, forward events to `out`, route approvals through the hub (the UI
    /// answers with `respond_approval`). With `failover`, an agent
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
    pub(super) async fn drive_with(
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
        // Item 10: a Pilot that lacks a connector it declared it needs shows a Setup Card in its chat first.
        crate::connectors::post_setup_cards(&self.hub, &self.store, &run_id, thread_id).await;
        // Handoffs other agents of this chat left for this thread start its turn, recorded as delivered (marker and
        // record in one transaction) before the prompt goes out: once, in order, also across a crash.
        let prompt = match sequence_core::inbox::deliver_turn(&self.store.guard(), thread_id) {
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
                .guard()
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
    pub(super) fn proof_scrubber(&self, thread_id: i64) -> crate::peers::sanitize::Hide {
        crate::peers::sanitize::Hide::for_thread(&self.store.guard(), thread_id, &self.home)
    }
}

/// The "Switch now" presses of paused threads, by thread id.
pub(super) static SWITCH_NOW: std::sync::LazyLock<Mutex<HashMap<i64, Arc<Notify>>>> =
    std::sync::LazyLock::new(Mutex::default);

pub(super) fn switch_now_signal(thread_id: i64) -> Arc<Notify> {
    SWITCH_NOW.guard().entry(thread_id).or_default().clone()
}

/// The person pressed "Switch now" on a paused thread. Only a thread already waiting hears it (no stored press).
pub fn request_switch_now(thread_id: i64) {
    switch_now_signal(thread_id).notify_waiters();
}

/// What the failover driver needs from the app: sessions, approvals and accounts of one thread.
pub(super) struct LiveHost {
    pub(super) live: Arc<Live>,
    pub(super) thread_id: i64,
    pub(super) run_id: String,
}

#[async_trait]
impl fo::Host for LiveHost {
    fn require_provider(&self, agent: &str) -> Result<(), String> {
        self.live.require_provider(agent)
    }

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
        self.approve_why(tool, input).await.0
    }

    /// A held run's question that waited out its hold (an automation, a routine) is denied with how to carry on.
    /// A question declined by typing (#1243) is denied with the person's text: it only ever rides a Deny.
    async fn approve_why(&self, tool: &str, input: Value) -> (Decision, Option<String>) {
        crate::commands::ask_as_driver(&self.live.hub, &self.run_id, tool, input).await
    }

    fn asking(&self) -> bool {
        self.live.hub.waiting_for(&self.run_id).is_some()
    }

    fn account_id(&self, agent: &str) -> String {
        self.live.account_for(self.thread_id, agent).account_id
    }

    /// T-198: every agent out of usage pauses the thread until the reset (rollback: `SEQ_NO_PAUSE` set, today's error),
    /// unless the person turned "Auto-resume paused turns after usage resets" off: then the limit ends the turn.
    fn pauses(&self) -> bool {
        std::env::var_os("SEQ_NO_PAUSE").is_none()
            && self.live.store.guard().auto_resume().unwrap_or(true)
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

    /// Each candidate's checked account is kept with the turn's start, so its take-over opens on that account.
    async fn candidates(&self, current: &str) -> Vec<Candidate> {
        let live = self.live.clone();
        let (current, thread_id) = (current.to_string(), self.thread_id);
        let found =
            crate::rt::spawn_blocking(move || live.failover_candidates(&current, thread_id))
                .await
                .unwrap_or_default();
        if let Some(start) = self.live.starts.guard().get_mut(&self.run_id) {
            start.checked = (found.iter())
                .map(|(c, account)| (c.agent.clone(), account.clone()))
                .collect();
        }
        found.into_iter().map(|(c, _)| c).collect()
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
            let mut watched = WAKE_WATCHED.guard();
            self.open_tasks()
                .into_iter()
                .filter(|(id, _)| watched.insert(id.clone()))
                .collect()
        };
        if open.is_empty() {
            return None;
        }
        // The wake runs as this turn did: a Full access lead is never asked again there, and a friend's lead stays a
        // friend's, in its folder, as a lead that only read still only reads.
        let (live, lead, mode, origin) = (
            self.live.clone(),
            self.thread_id,
            self.live.hub.run_mode(&self.run_id),
            self.live.hub.origin(&self.run_id),
        );
        crate::rt::spawn(async move {
            let ids: Vec<String> = open.iter().map(|(id, _)| id.clone()).collect();
            let done = settled(&live, open).await;
            {
                let mut watched = WAKE_WATCHED.guard();
                for id in &ids {
                    watched.remove(id);
                }
            }
            let text = sequence_core::runs::continuation(&done);
            if !text.is_empty() {
                live.send_turn_as(lead, text, LEAD_WAKE_WHO.into(), Some(mode), Some(origin));
            }
        });
        None
    }
}

impl LiveHost {
    /// The tasks this thread delegated that are still running.
    pub(super) fn open_tasks(&self) -> Vec<(String, watch::Receiver<TaskResult>)> {
        let tasks = self.live.tasks.guard();
        let store = self.live.store.guard();
        tasks
            .iter()
            .filter(|(_, task)| {
                let r = task.rx.borrow();
                r.status == TaskStatus::Running
                    && r.thread_id.is_some_and(|child| {
                        store
                            .thread(child)
                            .ok()
                            .flatten()
                            .is_some_and(|t| t.parent_id == Some(self.thread_id))
                    })
            })
            .map(|(id, task)| (id.clone(), task.rx.clone()))
            .collect()
    }
}

#[allow(clippy::too_many_arguments)]
#[cfg(test)]
pub(super) async fn pump_events(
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
pub(super) async fn pump_events_hiding(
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
pub(super) async fn pump_events_hiding_for_run(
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
pub(super) async fn pump_events_hiding_inner(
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
    let mut held = Held {
        store: &store,
        thread_id,
        run_id: run_id.as_deref(),
        day: &day,
        taps: taps.as_ref(),
        batch: None,
        shut_until: None,
        last: None,
    };
    let mut pending = None;
    let mut before_compact = None;
    let mut awaiting_reading = false;
    // Whether the last event was words: a mark of what they were (a text event with a phase and no words) marks
    // nothing after any other event.
    let mut said = false;
    let mut printed = Printed::default();
    loop {
        let next = match (pending.take(), held.due()) {
            (Some(ev), _) => Some(ev),
            (None, Some(due)) => match tokio::time::timeout_at(due, rx.recv()).await {
                Ok(next) => next,
                Err(_) => {
                    held.keep().map_err(|err| unsaved(&emit, err))?;
                    continue;
                }
            },
            (None, None) => rx.recv().await,
        };
        let Some(mut ev) = next else {
            break;
        };
        if let Some(more) = printed.more(&ev) {
            viewer = viewer && emit(more);
        }
        if matches!(ev, AgentEvent::Output { .. }) {
            continue;
        }
        match &mut ev {
            AgentEvent::Compaction {
                running,
                before,
                after,
            } => {
                let current = store
                    .guard()
                    .thread_context(thread_id)
                    .map(|(used, _)| used);
                if *running {
                    before_compact = current;
                } else {
                    *before = before.or(before_compact.take()).or(current);
                    if let Some(tokens) = *after {
                        pending = Some(AgentEvent::Context {
                            context_tokens: tokens,
                            context_window: 0,
                        });
                    }
                }
                awaiting_reading = !*running && after.is_none();
            }
            AgentEvent::Context { context_tokens, .. }
            | AgentEvent::Usage { context_tokens, .. }
                if awaiting_reading && *context_tokens > 0 =>
            {
                awaiting_reading = false;
                pending = Some(AgentEvent::CompactionReading {
                    tokens: *context_tokens,
                });
            }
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
        // A piece of a reply is shown at once. It is stored at once with the pieces already queued behind it, unless
        // the last write's window is still open: then it waits with the others for that window's end.
        if let AgentEvent::Text { delta, phase } = ev {
            let open = held
                .shut_until
                .is_none_or(|at| tokio::time::Instant::now() >= at);
            let mut hold = |piece: String, phase: Option<TextPhase>| -> Result<bool, String> {
                let mark = piece.is_empty() && phase.is_some();
                if mark && !said {
                    return Ok(false);
                }
                let Some(full) = held
                    .push(&piece, phase, &agent)
                    .map_err(|err| unsaved(&emit, err))?
                else {
                    said = false;
                    return Ok(false);
                };
                said = !mark && (said || !piece.is_empty());
                if viewer
                    && !emit(AgentEvent::Text {
                        delta: piece,
                        phase,
                    })
                {
                    viewer = false;
                }
                Ok(full)
            };
            let mut full = hold(delta, phase)?;
            while open && !full {
                match rx.try_recv() {
                    Ok(AgentEvent::Text { delta, phase }) => full = hold(delta, phase)?,
                    other => {
                        pending = other.ok();
                        break;
                    }
                }
            }
            if open || full {
                held.keep().map_err(|err| unsaved(&emit, err))?;
            }
            continue;
        }
        // Any other event ends the window: the words before it are stored before it is.
        // Meter snapshots leave no transcript row, so the next phase can still mark those words.
        if !matches!(ev, AgentEvent::Context { .. }) {
            said = false;
        }
        held.keep().map_err(|err| unsaved(&emit, err))?;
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
        .map_err(|err| unsaved(&emit, err))?;
    }
    held.keep().map_err(|err| unsaved(&emit, err))?;
    if finished && successful_exit && !terminal_failed && !session_id.is_empty() {
        if let Some(identity) = resume.filter(|r| r.agent == agent && r.account_id == account_id) {
            let record = sequence_core::resume::Resumable {
                agent: identity.agent.clone(),
                account_id: identity.account_id.clone(),
                cwd: identity.cwd.clone(),
                config_id: identity.config_id.clone(),
                session_id,
            };
            if let Err(error) = store.guard().record_resume(thread_id, &record) {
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

/// How much of each running command's output was told of.
#[derive(Default)]
struct Printed(std::collections::HashMap<String, u64>);

impl Printed {
    /// What `ev` says of a command's output that was not said yet: how much more it is, while the command runs or as it
    /// ends. An agent that says nothing while it runs still says it all at the end.
    fn more(&mut self, ev: &AgentEvent) -> Option<AgentEvent> {
        let (id, size) = match ev {
            AgentEvent::Output { id, size } => {
                if let Some(id) = id {
                    *self.0.entry(id.clone()).or_default() += size;
                }
                (id, *size)
            }
            AgentEvent::Step {
                kind: StepKind::Term,
                id,
                status,
                output_bytes: Some(all),
                ..
            } => {
                let known = id.as_ref().and_then(|id| self.0.remove(id)).unwrap_or(0);
                if let (Some(id), StepStatus::Running) = (id, status) {
                    self.0.insert(id.clone(), known.max(*all));
                }
                (id, all.saturating_sub(known))
            }
            _ => return None,
        };
        (size > 0).then(|| AgentEvent::Output {
            id: id.clone(),
            size,
        })
    }
}

/// How long after a write of a streamed reply's words the pieces behind them wait, to be stored together. Each is shown
/// as it arrives; stored one by one, each was a write of its own (a commit, a run log line, and at the reply's end a row
/// its fold deletes), which a fast stream pays tens of times a second. A crash loses at most this much of a reply.
const TEXT_WINDOW: std::time::Duration = std::time::Duration::from_millis(100);

/// Held words this long are stored at once, however young their window.
const TEXT_HELD_MAX: usize = 16 * 1024;
/// Even an empty delta occupies a slot and is handed to each watcher.
const TEXT_PIECES_MAX: usize = 256;

struct Held<'a> {
    store: &'a Mutex<Store>,
    thread_id: i64,
    run_id: Option<&'a str>,
    day: &'a str,
    taps: Option<&'a Arc<Taps>>,
    batch: Option<Arc<TextBatch>>,
    shut_until: Option<tokio::time::Instant>,
    /// The row the words kept last were written to.
    last: Option<i64>,
}

impl Held<'_> {
    fn due(&self) -> Option<tokio::time::Instant> {
        self.shut_until.filter(|_| self.batch.is_some())
    }

    /// Only the first piece needs the store lock. A competing writer seals the batch under the same
    /// lock as its own write. The next piece then starts a new reply, as does one that declares another phase than the
    /// batch's (stored as a reply of its own).
    fn push(
        &mut self,
        delta: &str,
        phase: Option<TextPhase>,
        agent: &str,
    ) -> Result<Option<bool>, String> {
        // Keep the mark in a row of its own until the fold, so the next piece starts a reply.
        let mark = delta.is_empty() && phase.is_some();
        if let Some(batch) = self.batch.as_ref().filter(|_| !mark) {
            let mut parts = batch.parts.guard();
            if parts.saved.is_none() && TextPhase::continues(parts.phase, phase) {
                return Ok(Some(parts.push(delta, phase)));
            }
        }
        self.keep()?;
        let batch = Arc::new(TextBatch {
            run_id: self.run_id.map(str::to_owned),
            agent: agent.to_owned(),
            day: self.day.to_owned(),
            taps: self.taps.cloned(),
            parts: Mutex::default(),
        });
        let full = batch.parts.guard().push(delta, phase);
        let store = self.store.guard();
        if mark {
            // Flush competing batches before checking, then register under the same lock.
            store
                .flush_text(self.thread_id)
                .map_err(|e| e.to_string())?;
            if self.last.is_none()
                || store
                    .newest_message_id(self.thread_id)
                    .map_err(|e| e.to_string())?
                    != self.last
            {
                return Ok(None);
            }
        }
        store
            .defer_text(self.thread_id, &batch)
            .map_err(|e| e.to_string())?;
        self.batch = Some(batch);
        Ok(Some(mark || full))
    }

    /// Only the pump calls watchers, and only after releasing the store lock. A watcher may itself write.
    fn keep(&mut self) -> Result<(), String> {
        let Some(batch) = self.batch.take() else {
            return Ok(());
        };
        {
            let store = self.store.guard();
            if batch.parts.guard().saved.is_none() {
                store
                    .flush_text(self.thread_id)
                    .map_err(|e| e.to_string())?;
            }
        }
        let mut parts = std::mem::take(&mut *batch.parts.guard());
        self.last = parts.row;
        let uid = parts.saved.take().ok_or("missing streamed text write")??;
        self.shut_until = Some(tokio::time::Instant::now() + TEXT_WINDOW);
        for (delta, phase) in parts.pieces {
            tap_out(
                &parts.watchers,
                self.thread_id,
                &AgentEvent::Text { delta, phase },
                uid.clone(),
                self.run_id,
            );
        }
        Ok(())
    }
}

struct TextBatch {
    run_id: Option<String>,
    agent: String,
    day: String,
    taps: Option<Arc<Taps>>,
    parts: Mutex<Parts>,
}

#[derive(Default)]
struct Parts {
    /// Each piece as it was shown: its words and the phase it declared.
    pieces: Vec<(String, Option<TextPhase>)>,
    /// The phase the batch's pieces declare, stored with their words.
    phase: Option<TextPhase>,
    bytes: usize,
    watchers: Vec<Tap>,
    saved: Option<Result<Option<String>, String>>,
    /// The row the batch was written to.
    row: Option<i64>,
}

impl Parts {
    fn push(&mut self, delta: &str, phase: Option<TextPhase>) -> bool {
        self.bytes += delta.len();
        self.phase = self.phase.or(phase);
        self.pieces.push((delta.to_owned(), phase));
        self.bytes >= TEXT_HELD_MAX || self.pieces.len() >= TEXT_PIECES_MAX
    }
}

impl sequence_core::store::PendingText for TextBatch {
    fn write(&self, s: &Store, thread_id: i64) -> sequence_core::store::Result<()> {
        let mut parts = self.parts.guard();
        let joined = AgentEvent::Text {
            delta: parts.pieces.iter().map(|(d, _)| d.as_str()).collect(),
            phase: parts.phase,
        };
        parts.watchers = self
            .taps
            .as_ref()
            .map(|t| t.of(thread_id))
            .unwrap_or_default();
        let row = match &self.run_id {
            Some(run) => s.record_run_event_id(run, thread_id, &self.agent, &self.day, &joined),
            None => s.record_event_id(thread_id, &self.agent, &self.day, &joined),
        };
        parts.row = row.as_ref().ok().copied().flatten();
        // Remember failures too, so a write attempted by a child still stops the parent's pump.
        parts.saved = Some(
            row.as_ref()
                .map(|&id| {
                    self.taps
                        .as_ref()
                        .and_then(|t| t.stamp(&parts.watchers, || stamp_of(s, &joined, id)))
                })
                .map_err(|e| e.to_string()),
        );
        row.map(|_| ())
    }
}

/// A write the store refused ends the run: the page is told why, and that the run exited.
fn unsaved(emit: &impl Fn(AgentEvent) -> bool, err: String) -> String {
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
}

#[allow(clippy::too_many_arguments)]
pub(super) fn process_live_event(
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
            .guard()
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
        let s = store.guard();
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
        let _ = store.guard().drop_resume(thread_id);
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
pub(super) fn run_usage_ts() -> i64 {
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
pub(super) fn store_run_usage(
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
        calls,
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
        let s = store.guard();
        crate::dm::teammate_of(&s, thread_id).or_else(|| s.session_pilot(thread_id))
    });
    if let (Some(c), false) = (pilot, session_id.is_empty()) {
        if let Err(err) = usage.guard().set_session_pilot(session_id, &c) {
            eprintln!("[live] failed to stamp the run's pilot: {err}");
        }
    }
    let project = store
        .guard()
        .thread(thread_id)
        .ok()
        .flatten()
        .and_then(|t| t.project)
        .unwrap_or_default();
    crate::usage_people::stamp_speaker(store, usage, thread_id, session_id);
    let result = usage.guard().insert_turn(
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
        calls,
    );
    if let Err(err) = result {
        eprintln!("[live] failed to store run usage: {err}");
    }
}
