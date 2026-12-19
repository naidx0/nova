//! Teammate routines while the app is open (no OS scheduler task; the app stays open on an always-on computer).
//! Every minute each enabled interval routine that is due runs; "app_start" fires once at start, "thread_done" when a side
//! thread that is not a routine's own finishes. A run is a side thread of the teammate's own chat, judged unattended (an ask
//! is declined: nobody is there), with a run record. The inactivity brake pauses them all once nobody has looked at the app
//! for the set hours; one "skipped" record says so, not one a minute.
use crate::live::{Judge, Live, SideSpawn};
use rusqlite::params;
use sequence_core::approval::{Decision, HeldEvent};
use sequence_core::store::{set_thread_status_tx, ThreadStatus};
use sequence_core::teammates::{self as tm, Teammate};
use std::fs::{File, OpenOptions};
use std::path::Path;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::OnceLock as FileLockCell;
use std::sync::{Arc, OnceLock};
use tokio::sync::mpsc;

#[derive(Debug, Clone, serde::Serialize)]
pub struct RoutineApprovalStatus {
    pub waiting: usize,
    pub waiting_count_stale: bool,
    pub error: Option<String>,
    pub startup_recovery_pending: bool,
}

#[derive(Debug)]
struct RoutineApprovalStatusState {
    waiting: usize,
    startup_recovery_pending: bool,
    startup_error: Option<String>,
    write_error: Option<String>,
    pending_error: Option<String>,
    expiry_error: Option<String>,
}

impl Default for RoutineApprovalStatusState {
    fn default() -> Self {
        Self {
            waiting: 0,
            // Until startup recovery completes, newly raised routine questions are denied rather
            // than being persisted as live alongside unresolved questions from the prior process.
            startup_recovery_pending: true,
            startup_error: None,
            write_error: None,
            pending_error: None,
            expiry_error: None,
        }
    }
}

impl RoutineApprovalStatusState {
    fn snapshot(&self) -> RoutineApprovalStatus {
        RoutineApprovalStatus {
            waiting: self.waiting,
            waiting_count_stale: self.pending_error.is_some(),
            error: self
                .startup_error
                .clone()
                .or_else(|| self.write_error.clone())
                .or_else(|| self.pending_error.clone())
                .or_else(|| self.expiry_error.clone()),
            startup_recovery_pending: self.startup_recovery_pending,
        }
    }

    fn accepts_new_questions(&self) -> bool {
        !self.startup_recovery_pending
    }
}

static ROUTINE_APPROVAL_STATUS: sequence_core::sync::Mutex<RoutineApprovalStatusState> =
    sequence_core::sync::Mutex::new(RoutineApprovalStatusState {
        waiting: 0,
        startup_recovery_pending: true,
        startup_error: None,
        write_error: None,
        pending_error: None,
        expiry_error: None,
    });

static EVENTS: OnceLock<mpsc::UnboundedSender<String>> = OnceLock::new();
static AUTOMATION_HOST: AtomicBool = AtomicBool::new(false);
static ROUTINE_APPROVAL_LIST_REVISION: AtomicU64 = AtomicU64::new(0);

fn next_routine_approval_list_revision(revision: &AtomicU64) -> u64 {
    revision.fetch_add(1, Ordering::Relaxed).wrapping_add(1)
}
#[derive(Default)]
struct SchedulerStatus {
    error: Option<String>,
    revision: u64,
    sticky: bool,
}

impl SchedulerStatus {
    fn fail(&mut self, error: String, sticky: bool) {
        if !self.sticky || sticky {
            self.error = Some(error);
        }
        self.sticky |= sticky;
        self.revision = self.revision.wrapping_add(1);
    }

    fn clear_if_unchanged(&mut self, revision: u64) -> bool {
        if self.revision == revision && self.error.is_some() && !self.sticky {
            self.error = None;
            true
        } else {
            false
        }
    }
}

static AUTOMATION_STATUS: sequence_core::sync::Mutex<SchedulerStatus> =
    sequence_core::sync::Mutex::new(SchedulerStatus {
        error: None,
        revision: 0,
        sticky: false,
    });
static AUTOMATION_OWNER_LOCK: FileLockCell<File> = FileLockCell::new();

fn worker_fence(
    store: &sequence_core::sync::Mutex<sequence_core::Store>,
) -> std::sync::Arc<sequence_core::sync::Mutex<std::collections::HashSet<i64>>> {
    store.lock().unwrap().automation_worker_fence()
}

/// Process-local ownership keeps a still-running worker from being mistaken for an orphan when its
/// durable lease expires. The fence is the store's own, so two stores never share run-id space. Only
/// [`finish`](Self::finish) releases the fence; dropping the token leaves it in place so an aborted or
/// panicked task fails closed until the store drops and startup recovery runs.
pub struct ActiveAutomationWorker {
    run: i64,
    fence: std::sync::Arc<sequence_core::sync::Mutex<std::collections::HashSet<i64>>>,
}

impl ActiveAutomationWorker {
    /// Release only after the automation task has settled. If the task is aborted or panics, Drop
    /// deliberately leaves the run fenced until this app process exits and startup recovery runs.
    pub fn finish(self) {
        self.fence.lock().unwrap().remove(&self.run);
    }
}

/// Claim a due occurrence and publish its process-local ownership under the same mutex used by lease
/// recovery. This closes the interval where a newly claimed run could be recovered before dispatch.
pub fn claim_automation_with_worker(
    store: &sequence_core::sync::Mutex<sequence_core::Store>,
    project: &str,
    item: &sequence_core::control::ControlItem,
    occurrence: &sequence_core::scheduler::Occurrence,
    now_ms: i64,
) -> Result<
    (
        sequence_core::scheduler::ClaimOutcome,
        Option<ActiveAutomationWorker>,
    ),
    String,
> {
    let fence = worker_fence(store);
    let mut active = fence.lock().unwrap();
    let store = store.lock().unwrap();
    let outcome = store.claim_automation(project, item, occurrence, now_ms)?;
    let worker = match &outcome {
        sequence_core::scheduler::ClaimOutcome::Started(run) => {
            if !active.insert(run.id) {
                let _ = store.finish_automation_run(
                    run.id,
                    "failed",
                    None,
                    "The automation run already has a local owner",
                    now_ms,
                );
                return Err(format!(
                    "Automation worker {} already has a local owner",
                    run.id
                ));
            }
            Some(ActiveAutomationWorker {
                run: run.id,
                fence: fence.clone(),
            })
        }
        _ => None,
    };
    Ok((outcome, worker))
}

fn promote_queued_with_worker(
    store: &sequence_core::sync::Mutex<sequence_core::Store>,
    run_id: i64,
    now_ms: i64,
) -> Result<(bool, Option<ActiveAutomationWorker>), String> {
    let fence = worker_fence(store);
    let mut active = fence.lock().unwrap();
    let store = store.lock().unwrap();
    if !store.promote_queued_automation(run_id, now_ms)? {
        return Ok((false, None));
    }
    if !active.insert(run_id) {
        let _ = store.finish_automation_run(
            run_id,
            "failed",
            None,
            "The automation run already has a local owner",
            now_ms,
        );
        return Err(format!(
            "Automation worker {run_id} already has a local owner"
        ));
    }
    Ok((
        true,
        Some(ActiveAutomationWorker {
            run: run_id,
            fence: fence.clone(),
        }),
    ))
}

fn recover_idle_automation_runs(
    store: &sequence_core::sync::Mutex<sequence_core::Store>,
    now_ms: i64,
) -> Result<usize, String> {
    // Keep the mutex through the database operation. A new worker cannot become locally owned between
    // the empty-set check and recovery; a fresh claim is also protected before any async work begins.
    let fence = worker_fence(store);
    let active = fence.lock().unwrap();
    if !active.is_empty() {
        return Ok(0);
    }
    store.lock().unwrap().recover_automation_runs(now_ms)
}

fn recover_owned_automation_runs(
    store: &sequence_core::sync::Mutex<sequence_core::Store>,
    now_ms: i64,
) -> Result<usize, String> {
    let fence = worker_fence(store);
    let active = fence.lock().unwrap();
    if !active.is_empty() {
        return Err(
            "Cannot recover scheduler ownership while a local automation worker is active".into(),
        );
    }
    store.lock().unwrap().recover_owned_automation_runs(now_ms)
}

pub fn automation_host_status() -> serde_json::Value {
    let state = if AUTOMATION_HOST.load(Ordering::Acquire) {
        "active"
    } else {
        "unavailable"
    };
    serde_json::json!({"state":state,"error":AUTOMATION_STATUS.lock().unwrap().error.clone()})
}

pub fn automation_host_active() -> bool {
    AUTOMATION_HOST.load(Ordering::Acquire)
}

fn acquire_automation_owner_lock(path: &Path) -> Result<File, String> {
    let owner = OpenOptions::new()
        .create(true)
        .read(true)
        .write(true)
        .truncate(false)
        .open(path)
        .map_err(|error| format!("Could not open scheduler owner lock: {error}"))?;
    use fs2::FileExt;
    owner.try_lock_exclusive().map_err(|error| {
        // Windows reports a held lock as ERROR_LOCK_VIOLATION, not WouldBlock.
        let contended = error.kind() == std::io::ErrorKind::WouldBlock
            || error.raw_os_error() == fs2::lock_contended_error().raw_os_error();
        if contended {
            "Another app process owns automation scheduling".to_string()
        } else {
            format!("Could not acquire scheduler owner lock: {error}")
        }
    })?;
    Ok(owner)
}

/// Start the durable automation scheduler after the app's managed direct-turn state exists. The default app data
/// directory is protected by Tauri's single-instance plugin; SEQUENCE_DATA gives each instance its own database.
pub fn start_automations(live: Arc<Live>, lock_path: &Path) {
    if AUTOMATION_HOST.load(Ordering::Acquire) {
        return;
    }
    let owner = match acquire_automation_owner_lock(lock_path) {
        Ok(owner) => owner,
        Err(error) => {
            AUTOMATION_STATUS.lock().unwrap().fail(error, true);
            return;
        }
    };
    let now = now_ms();
    let recovered = recover_owned_automation_runs(&live.store, now);
    if let Err(error) = recovered {
        AUTOMATION_STATUS.lock().unwrap().fail(
            format!("Could not recover automation claims: {error}"),
            true,
        );
        let _ = live.events.send(
            "automation://scheduler",
            serde_json::json!({"active":false,"error":error}),
        );
        return;
    }
    if AUTOMATION_OWNER_LOCK.set(owner).is_err() {
        AUTOMATION_STATUS.lock().unwrap().fail(
            "The automation owner lock is already held in this process".into(),
            true,
        );
        return;
    }
    *AUTOMATION_STATUS.lock().unwrap() = SchedulerStatus::default();
    AUTOMATION_HOST.store(true, Ordering::Release);
    let _ = live
        .events
        .send("automation://scheduler", serde_json::json!({"active":true}));
    crate::gitwatch::start(live.clone(), lock_path.with_file_name("git-triggers.json"));
    let (stop_tx, stop_rx) = tokio::sync::watch::channel(false);
    crate::rt::spawn(async move {
        let _keep = stop_tx;
        run_automations_loop(
            live,
            Arc::new(std::sync::atomic::AtomicU64::new(0)),
            stop_rx,
        )
        .await;
    });
}

pub(crate) async fn run_automations_loop(
    live: Arc<Live>,
    passes: Arc<std::sync::atomic::AtomicU64>,
    mut stop: tokio::sync::watch::Receiver<bool>,
) {
    loop {
        let notified = live.automations_wake.notified();
        tokio::pin!(notified);
        notified.as_mut().enable();
        passes.fetch_add(1, Ordering::SeqCst);
        tick_automations(&live);
        // Bounded reconciliation at the old 30 s cadence: a schedule written by another process (seqd, the
        // CLI, a second app instance) is invisible to the notify.
        tokio::select! {
            _ = &mut notified => {}
            _ = tokio::time::sleep(std::time::Duration::from_secs(30)) => {}
            changed = stop.changed() => {
                if changed.is_err() || *stop.borrow() {
                    return;
                }
            }
        }
    }
}

pub fn scheduler_error(live: &Live, error: String) {
    scheduler_error_with_recovery(live, error, true);
}

fn scheduler_error_with_recovery(live: &Live, error: String, sticky: bool) {
    AUTOMATION_STATUS
        .lock()
        .unwrap()
        .fail(error.clone(), sticky);
    let _ = live.events.send(
        "automation://scheduler",
        serde_json::json!({"active": automation_host_active(), "error": error}),
    );
}

pub fn report_automation_settlement(live: &Live, result: Result<bool, String>) -> bool {
    match result {
        Ok(true) => true,
        Ok(false) => {
            scheduler_error(
                live,
                "Automation run could not be settled: its claim is no longer active".into(),
            );
            false
        }
        Err(error) => {
            scheduler_error(
                live,
                format!("Could not save automation run result: {error}"),
            );
            false
        }
    }
}

fn report_scheduler_error(live: &Live, result: Result<bool, String>) {
    if let Err(error) = result {
        scheduler_error(live, error);
    }
}

fn tick_automations(live: &Arc<Live>) {
    tick_automations_at(live, now_ms());
}

/// One scheduler pass at `now`. The clock is a parameter so a test can play the machine waking after
/// a sleep: the missed occurrences since then are caught up here, one late run each (ticket 311).
fn tick_automations_at(live: &Arc<Live>, now: i64) {
    let revision = AUTOMATION_STATUS.lock().unwrap().revision;
    let timezone = jiff::tz::TimeZone::system();
    let recovered = recover_idle_automation_runs(&live.store, now);
    if let Err(error) = recovered {
        scheduler_error_with_recovery(live, error, false);
        return;
    }
    let due = match live.store.lock().unwrap().scheduled_automations() {
        Ok(due) => due,
        Err(error) => {
            scheduler_error_with_recovery(live, error, false);
            return;
        }
    };
    for (project, item) in due {
        let Some(trigger) = item.data.get("trigger") else {
            continue;
        };
        let last = item
            .data
            .get("last_run_at")
            .and_then(serde_json::Value::as_i64);
        let Some(occurrence) = sequence_core::scheduler::latest_occurrence(
            trigger,
            item.created_at,
            last,
            now,
            &timezone,
        ) else {
            continue;
        };
        fire(live, &project, &item, &occurrence, now);
    }
    crate::gitwatch::poke();
    let queued = match live
        .store
        .lock()
        .unwrap()
        .queued_automation_runs(sequence_core::scheduler::MAX_QUEUED)
    {
        Ok(queued) => queued,
        Err(error) => {
            scheduler_error_with_recovery(live, error, false);
            return;
        }
    };
    for run in queued {
        let item = match live
            .store
            .lock()
            .unwrap()
            .control_items(&run.project, "automation")
        {
            Ok(items) => items.into_iter().find(|item| item.id == run.automation_id),
            Err(error) => {
                scheduler_error(live, error);
                continue;
            }
        };
        let Some(item) = item.filter(|item| item.enabled) else {
            report_scheduler_error(
                live,
                live.store.lock().unwrap().skip_queued_automation(
                    run.id,
                    "Automation was disabled or deleted while queued",
                    now,
                ),
            );
            continue;
        };
        let (promoted, worker) = match promote_queued_with_worker(&live.store, run.id, now) {
            Ok(promoted) => promoted,
            Err(error) => {
                report_scheduler_error(live, Err(error));
                continue;
            }
        };
        if promoted {
            let project = run.project.clone();
            match worker {
                Some(worker) => launch_automation(
                    live,
                    &item,
                    &project,
                    sequence_core::scheduler::AutomationRun {
                        status: "running".into(),
                        started_at: now,
                        note: String::new(),
                        ..run
                    },
                    now,
                    worker,
                ),
                None => {
                    let error = "Promoted automation had no local owner";
                    report_scheduler_error(
                        live,
                        live.store
                            .lock()
                            .unwrap()
                            .finish_automation_run(run.id, "failed", None, error, now),
                    );
                    scheduler_error(live, error.into());
                }
            }
        }
    }
    if AUTOMATION_STATUS
        .lock()
        .unwrap()
        .clear_if_unchanged(revision)
    {
        let _ = live
            .events
            .send("automation://scheduler", serde_json::json!({"active":true}));
    }
}

/// Claim `occurrence` of `item` and start it when it may run now (else the claim waits queued or is recorded as
/// skipped). False when no claim could be made.
pub(crate) fn fire(
    live: &Arc<Live>,
    project: &str,
    item: &sequence_core::control::ControlItem,
    occurrence: &sequence_core::scheduler::Occurrence,
    now: i64,
) -> bool {
    let (outcome, worker) =
        match claim_automation_with_worker(&live.store, project, item, occurrence, now) {
            Ok(claimed) => claimed,
            Err(error) => {
                scheduler_error(live, error);
                return false;
            }
        };
    if let sequence_core::scheduler::ClaimOutcome::Started(run) = outcome {
        if let Some(worker) = worker {
            launch_automation(live, item, project, run, now, worker);
        } else {
            let error = "Started automation had no local owner";
            report_scheduler_error(
                live,
                live.store
                    .lock()
                    .unwrap()
                    .finish_automation_run(run.id, "failed", None, error, now),
            );
            scheduler_error(live, error.into());
        }
    }
    true
}

fn launch_automation(
    live: &Arc<Live>,
    item: &sequence_core::control::ControlItem,
    project: &str,
    run: sequence_core::scheduler::AutomationRun,
    now: i64,
    worker: ActiveAutomationWorker,
) {
    let Some(prompt) = item
        .data
        .get("prompt")
        .and_then(serde_json::Value::as_str)
        .filter(|p| !p.trim().is_empty())
    else {
        report_scheduler_error(
            live,
            live.store.lock().unwrap().finish_automation_run(
                run.id,
                "failed",
                None,
                "Automation prompt is empty",
                now,
            ),
        );
        worker.finish();
        return;
    };
    // A git automation works in the repository it watches.
    let trigger = &item.data["trigger"];
    let folder = match trigger["repo"].as_str() {
        Some(repo) if trigger["kind"] == "git" => repo,
        _ => project,
    };
    // A pilot runs as itself, in the mode its owner set; a plain agent is held in Ask (ticket 311).
    let mate = crate::automation_mate(&live.store, &item.data);
    if let Err(error) = crate::start_automation_turn(
        live.clone(),
        run.id,
        &item.name,
        &item.agent,
        prompt,
        folder,
        worker,
        mate,
    ) {
        report_scheduler_error(
            live,
            live.store
                .lock()
                .unwrap()
                .finish_automation_run(run.id, "failed", None, &error, now),
        );
    }
}

pub fn now_ms() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}

/// An event a routine may wake on (`tm::ROUTINE_EVENTS`). Nothing happens before [`start`].
pub fn event(name: &str) {
    if let Some(tx) = EVENTS.get() {
        let _ = tx.send(name.to_string());
    }
}

/// The routine triggers something outside the app's own run engine tells ([`crate::Api::routine_trigger`]): the app
/// itself fires `app_start` and `thread_done`.
pub const TOLD_EVENTS: [&str; 4] = ["pr_opened", "ci_failed", "error_spike", "new_email"];

/// The failing-check count each thread's last pull request read saw, this process (`ci_failed`'s edge).
type FailedChecks = sequence_core::sync::Mutex<std::collections::HashMap<i64, usize>>;
static CHECKS_FAILED: std::sync::LazyLock<FailedChecks> =
    std::sync::LazyLock::new(Default::default);

/// Item 11: a read of thread `tid`'s pull request saw `failed` failing checks. `ci_failed` fires on the edge from none
/// failing (or no read yet) to some, once per edge, so a poll that keeps reading the same red checks wakes nothing
/// again. Whether it fired.
pub fn note_checks(tid: i64, failed: usize) -> bool {
    let before = CHECKS_FAILED
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .insert(tid, failed)
        .unwrap_or(0);
    let fired = before == 0 && failed > 0;
    if fired {
        event("ci_failed");
    }
    fired
}

impl crate::Api {
    /// Start only the selected Pilot's enabled routine, through the ordinary held runner.
    pub fn routine_run_now(&self, id: &str) -> crate::R<()> {
        let live = self.live.get().ok_or("The run engine is not ready.")?;
        let t = {
            let s = self.store.lock().map_err(|e| e.to_string())?;
            let t = s
                .teammate(id)
                .map_err(crate::e)?
                .ok_or("That Pilot is gone.")?;
            if !t
                .routine
                .as_ref()
                .is_some_and(|r| r.enabled && !r.prompt.trim().is_empty())
            {
                return Err("That routine is missing or disabled.".into());
            }
            s.sandbox_allows(id).map_err(|e| e.message)?;
            if t.device.is_some()
                || s.pilot_place(&t).map_err(|e| e.message)? != sequence_core::sandboxes::LOCAL
            {
                return Err("Run now requires a local Pilot.".into());
            }
            t
        };
        run_with(live, &t, "manual", Ask::Now)
    }

    /// A routine trigger told from outside the run engine (a connector's new email or error spike, a pull request
    /// seen elsewhere): one of [`TOLD_EVENTS`], else refused, never passed on (fail closed). The routines that wake on
    /// it run on the next pass, braked and spaced as every event is.
    pub fn routine_trigger(&self, event_name: String) -> crate::R<()> {
        let name = event_name.trim();
        if !TOLD_EVENTS.contains(&name) {
            return Err(format!("A routine cannot be woken by {name}."));
        }
        event(name);
        Ok(())
    }
}

/// What a routine's question is kept as, for its "Waits for you" line and its run's note: an agent's own question is what
/// it asks (the hub's label for one is the tool's name); every other call keeps the hub's label.
fn held_label(tool: &str, input: &serde_json::Value, label: &str) -> String {
    if !sequence_core::asks::VENDOR_ASK_TOOLS.contains(&tool) {
        return label.to_string();
    }
    ["/questions/0/question", "/message"]
        .into_iter()
        .find_map(|at| input.pointer(at).and_then(serde_json::Value::as_str))
        .map(str::trim)
        .filter(|q| !q.is_empty())
        .map_or_else(|| label.to_string(), |q| q.chars().take(200).collect())
}

/// The thread id encoded in a legacy or registry-generated run id.
fn thread_of(run_id: &str) -> Option<i64> {
    sequence_core::runs::thread_id_from_run_id(run_id)
}

/// What a routine's question says about how it ended, for its run record and its thread.
pub fn ended_note(state: &str, label: &str, hold_ms: i64) -> String {
    match state {
        "expired" => format!(
            "No answer in {}, so it was declined: {label}",
            hold_phrase(hold_ms)
        ),
        "denied" => format!("You declined: {label}"),
        _ => format!("You allowed: {label}"),
    }
}

/// [`ended_note`] for a stored question: the hold it names is the one that applied to it. A routine's question is held
/// for the routine hold (4 hours by default), another unattended run's for the unattended hold (10 minutes; a bot's chat is
/// no longer held, it is refused at once), so the hold is read from the row (asked at to its deadline), never from the
/// routine setting.
pub fn held_ended_note(state: &str, h: &sequence_core::teammates::HeldAsk) -> String {
    ended_note(state, &h.label, h.deadline - h.asked_at)
}

/// A hold in words: "4 hours", "1 hour", "10 minutes", "30 seconds". The stored deadline falls a few milliseconds short of
/// the hold the hub gave, so it is rounded to the nearest whole unit.
fn hold_phrase(ms: i64) -> String {
    let unit = |n: i64, one: &str| format!("{n} {one}{}", if n == 1 { "" } else { "s" });
    let minutes = (ms + 30_000) / 60_000;
    if ms < 59_500 {
        unit(((ms + 500) / 1000).max(1), "second")
    } else if minutes >= 60 && minutes % 60 == 0 {
        unit(minutes / 60, "hour")
    } else {
        unit(minutes, "minute")
    }
}

/// A recorded deadline begins when the question is asked, before the hub's timeout task is necessarily armed.
/// Rejecting an overdue IPC answer must actively deny live questions too.
fn reject_overdue_answer(deadline: i64, now: i64, reject: impl FnOnce()) -> bool {
    if deadline <= now {
        reject();
        true
    } else {
        false
    }
}

fn emit_routine_approval_status(live: &Live) {
    let status = ROUTINE_APPROVAL_STATUS.lock().unwrap().snapshot();
    let _ = live.events.send(
        "routines://approval",
        serde_json::json!({ "waiting": status.waiting }),
    );
    let _ = live.events.send("routines://status", &status);
}

/// Invalidate the bounded routine inbox only after a persisted list mutation. The existing status
/// event remains a count/error snapshot and may still be emitted on unchanged periodic ticks.
pub(crate) fn emit_routine_approval_list_changed(live: &Live) {
    let revision = next_routine_approval_list_revision(&ROUTINE_APPROVAL_LIST_REVISION);
    let _ = live.events.send(
        "routines://inbox",
        serde_json::json!({ "revision": revision }),
    );
}

fn retry_startup_orphaning_with(
    state: &sequence_core::sync::Mutex<RoutineApprovalStatusState>,
    orphan: impl FnOnce() -> Result<usize, String>,
) -> Result<bool, String> {
    let mut state = state.lock().unwrap();
    if !state.startup_recovery_pending {
        return Ok(false);
    }
    match orphan() {
        Ok(_) => {
            state.startup_recovery_pending = false;
            state.startup_error = None;
            Ok(true)
        }
        Err(error) => {
            state.startup_error = Some(format!(
                "Could not recover earlier routine approvals: {error}"
            ));
            Err(error)
        }
    }
}

fn retry_startup_orphaning(live: &Live) {
    let mut orphaned = 0;
    let result = retry_startup_orphaning_with(&ROUTINE_APPROVAL_STATUS, || {
        orphaned = live
            .store
            .lock()
            .unwrap()
            .orphan_held()
            .map_err(|error| error.to_string())?;
        Ok(orphaned)
    });
    if let Err(error) = result {
        let _ = error;
        publish_routine_approval_error(live);
    } else {
        if orphaned > 0 {
            emit_routine_approval_list_changed(live);
        }
        emit_routine_approval_status(live);
    }
}

fn publish_routine_approval_error(live: &Live) {
    // This is deliberately a separate lifecycle from AUTOMATION_STATUS: automation ticks may
    // clear their own transient errors, while a routine approval failure must survive those ticks.
    emit_routine_approval_status(live);
}

fn update_waiting_with(
    state: &sequence_core::sync::Mutex<RoutineApprovalStatusState>,
    read: impl FnOnce() -> Result<usize, String>,
) -> Result<usize, String> {
    let mut state = state.lock().unwrap();
    match read() {
        Ok(waiting) => {
            state.waiting = waiting;
            state.pending_error = None;
            Ok(waiting)
        }
        Err(error) => {
            state.pending_error =
                Some(format!("Could not read waiting routine approvals: {error}"));
            Err(error)
        }
    }
}

fn record_held_write(
    state: &sequence_core::sync::Mutex<RoutineApprovalStatusState>,
    result: Result<(), String>,
) -> Result<(), String> {
    let mut state = state.lock().unwrap();
    match result {
        // A successful later write does not prove that an earlier denied or lost question was
        // recovered. Keep such errors visible for the rest of this process lifetime.
        Ok(()) => Ok(()),
        Err(error) => {
            state.write_error = Some(error.clone());
            Err(error)
        }
    }
}

fn persist_live_question_with<T>(
    state: &sequence_core::sync::Mutex<RoutineApprovalStatusState>,
    persist: impl FnOnce() -> Result<T, String>,
) -> Result<Option<T>, String> {
    if !state.lock().unwrap().accepts_new_questions() {
        return Ok(None);
    }
    persist().map(Some)
}

fn refresh_waiting(live: &Live) {
    let result = update_waiting_with(&ROUTINE_APPROVAL_STATUS, || {
        live.store
            .lock()
            .unwrap()
            .held_pending_count()
            .map_err(|error| error.to_string())
    });
    if let Err(error) = result {
        let _ = error;
        publish_routine_approval_error(live);
    } else {
        emit_routine_approval_status(live);
    }
}

/// Routine questions wait for the owner (wave 35): the hub's held runs are stored as they ask and settled as they end, so
/// "Waiting on you" lists them, and one an earlier run of the app asked is still listed after a restart.
fn hold_questions(live: &Arc<Live>) {
    retry_startup_orphaning(live);
    refresh_waiting(live);
    let weak = Arc::downgrade(live);
    live.hub.on_held(move |e| {
        let Some(live) = weak.upgrade() else { return };
        match e {
            HeldEvent::Asked {
                request,
                deadline_ms,
            } => {
                let tid = thread_of(&request.run_id);
                let stored = persist_live_question_with(&ROUTINE_APPROVAL_STATUS, || {
                    let s = live.store.lock().unwrap();
                    let mate = tid
                        .and_then(|t| s.thread_teammate(t))
                        .map(|t| t.id)
                        .unwrap_or_default();
                    let stored = s.put_held(
                        &request.id,
                        &request.run_id,
                        tid,
                        &mate,
                        &request.tool,
                        &held_label(&request.tool, &request.input, &request.label),
                        &request.input,
                        *deadline_ms,
                    );
                    if stored.is_ok() {
                        if let Some(t) = tid {
                            let _ = s.set_status(t, "waiting");
                        }
                    }
                    stored.map_err(|error| error.to_string())
                });
                match stored {
                    Ok(None) => {
                        live.hub.respond(&request.id, Decision::Deny);
                        emit_routine_approval_status(&live);
                    }
                    Err(error) => {
                        let _ = record_held_write(
                            &ROUTINE_APPROVAL_STATUS,
                            Err(format!(
                                "Could not store routine approval question: {error}"
                            )),
                        );
                        live.hub.respond(&request.id, Decision::Deny);
                        publish_routine_approval_error(&live);
                    }
                    Ok(Some(_)) => {
                        let _ = record_held_write(&ROUTINE_APPROVAL_STATUS, Ok(()));
                        live.teammates_wake.notify_one();
                        emit_routine_approval_list_changed(&live);
                    }
                }
                refresh_waiting(&live);
            }
            HeldEvent::Resolved {
                id,
                decision,
                timed_out,
            } => {
                let state = if *timed_out {
                    tm::HeldState::Expired
                } else if decision.allowed() {
                    tm::HeldState::Allowed
                } else {
                    tm::HeldState::Denied
                };
                let settled = {
                    let s = live.store.lock().unwrap();
                    s.settle_live_held(id, state)
                        .map_err(|error| error.to_string())
                };
                match settled {
                    Ok(Some(h)) => {
                        let _ = record_held_write(&ROUTINE_APPROVAL_STATUS, Ok(()));
                        if let Some(t) = h.thread_id {
                            let s = live.store.lock().unwrap();
                            let _ = s.set_status(t, "running");
                            if *timed_out {
                                let _ = s.add_message(
                                    t,
                                    "agent",
                                    "text",
                                    &held_ended_note(state.as_str(), &h),
                                );
                            }
                        }
                        emit_routine_approval_list_changed(&live);
                    }
                    Ok(None) => {}
                    Err(error) => {
                        let _ = record_held_write(
                            &ROUTINE_APPROVAL_STATUS,
                            Err(format!("Could not save routine approval result: {error}")),
                        );
                        publish_routine_approval_error(&live);
                    }
                }
                refresh_waiting(&live);
            }
        }
    });
}

/// Questions an earlier run of the app asked whose hold ran out: declined, and their routine run ends failed.
fn expire_questions_with(
    state: &sequence_core::sync::Mutex<RoutineApprovalStatusState>,
    expire: impl FnOnce() -> Result<usize, String>,
) -> Result<bool, String> {
    let mut state = state.lock().unwrap();
    match expire() {
        Ok(expired) => {
            state.expiry_error = None;
            Ok(expired > 0)
        }
        Err(error) => {
            state.expiry_error = Some(format!(
                "Could not expire earlier routine approvals: {error}"
            ));
            Err(error)
        }
    }
}

fn expire_questions(live: &Live, now: i64) {
    let ended = {
        let s = live.store.lock().unwrap();
        s.expire_held_with(now, |tx, h| {
            if let Some(t) = h.thread_id {
                let note = held_ended_note("expired", h);
                tx.execute(
                    "UPDATE routine_runs SET status='failed', note=?2, ended_at=?3 WHERE thread_id=?1 AND ended_at IS NULL",
                    params![t, note.chars().take(400).collect::<String>(), now],
                )?;
                let thread_exists = tx.query_row("SELECT EXISTS(SELECT 1 FROM threads WHERE id=?1)", [t], |row| row.get::<_, bool>(0))?;
                if !thread_exists {
                    return Ok(());
                }
                set_thread_status_tx(tx, t, ThreadStatus::Failed, now)?;
                tx.execute(
                    "INSERT INTO messages(thread_id,role,kind,body,created_at) VALUES(?1,'agent','text',?2,?3)",
                    params![t, note, now],
                )?;
            }
            Ok(())
        })
        .map(|gone| gone.len())
        .map_err(|error| error.to_string())
    };
    let changed = expire_questions_with(&ROUTINE_APPROVAL_STATUS, || ended);
    match changed {
        Err(_error) => publish_routine_approval_error(live),
        Ok(true) => {
            emit_routine_approval_list_changed(live);
            refresh_waiting(live)
        }
        Ok(false) => emit_routine_approval_status(live),
    }
}

/// The owner answered a routine's question from the "Waiting on you" list. A live one goes to the hub (its run is still
/// waiting); one an earlier run of the app asked is settled here: a no ends that run, a yes runs the routine again with that
/// one call allowed (its first CLI is gone). Returns the new state.
pub fn answer(live: &Arc<Live>, id: i64, allow: bool) -> Result<String, String> {
    if !ROUTINE_APPROVAL_STATUS
        .lock()
        .unwrap()
        .accepts_new_questions()
    {
        return Err("Earlier routine approvals are still being recovered.".into());
    }
    let h = live
        .store
        .lock()
        .unwrap()
        .held(id)
        .map_err(|e| e.to_string())?
        .filter(|h| h.state == "pending")
        .ok_or("That question was already answered.")?;
    if allow && sequence_core::asks::vendor_fields(&h.tool, &h.input).is_some() {
        return Err(tm::ANSWER_IN_THREAD.into());
    }
    if h.live {
        // Keep edits out until the hub has committed the answer.
        let s = live.store.lock().expect("core locks do not poison");
        if allow {
            if let Some(reason) = s
                .routine_allow_problem(&h.teammate, h.thread_id, true)
                .map_err(crate::e)?
            {
                return Err(reason.into());
            }
        }
        let d = if allow {
            Decision::Allow
        } else {
            Decision::Deny
        };
        if !live.hub.respond(&h.ask_id, d) {
            return Err("That question was already answered.".into());
        }
        return Ok(if allow { "allowed" } else { "denied" }.into());
    }
    let overdue = reject_overdue_answer(h.deadline, now_ms(), || {
        if h.live {
            let _ = live.hub.respond(&h.ask_id, Decision::Deny);
        }
    });
    if overdue {
        if h.live {
            refresh_waiting(live);
        } else {
            expire_questions(live, now_ms());
        }
        return Err("That question expired before it was answered.".into());
    }
    let state = if allow { "allowed" } else { "denied" };
    let (answer, mate) = {
        let s = live.store.lock().unwrap();
        let now = now_ms();
        // Keep the Store lock through validation and claim so a concurrent teammate edit/remove
        // cannot make us launch a stale routine snapshot after the approval is committed.
        let mate = if allow {
            let t = s
                .teammate(&h.teammate)
                .map_err(|error| error.to_string())?
                .filter(|t| t.routine.is_some() && t.device.is_none())
                .ok_or("That teammate's local routine is gone or remote, so nothing ran.")?;
            if !t.routine.as_ref().is_some_and(|r| r.enabled) {
                return Err(OFF_OR_GONE.into());
            }
            // The version of the run that asked: the routine must still be exactly that.
            let asked = h
                .thread_id
                .and_then(|thread| s.routine_run_rev_of_thread(thread));
            if asked.is_none() {
                return Err(tm::ALLOW_UNVERSIONED.into());
            }
            if !tm::may_resume(&t, asked.as_deref()) {
                return Err(CHANGED_SINCE_ASKED.into());
            }
            Some((t, asked))
        } else {
            None
        };
        let rev = mate.as_ref().and_then(|(_, rev)| rev.as_deref());
        let answer = s.answer_held_with(id, if allow { tm::HeldState::Allowed } else { tm::HeldState::Denied }, now, |tx, h| {
            if let Some(t) = h.thread_id {
                let thread_exists = tx.query_row("SELECT EXISTS(SELECT 1 FROM threads WHERE id=?1)", [t], |r| r.get::<_, bool>(0))?;
                if !thread_exists { return Err(rusqlite::Error::QueryReturnedNoRows); }
                let note = held_ended_note(state, h);
                let (status, run_status) = if allow { (ThreadStatus::Done, "done") } else { (ThreadStatus::Failed, "failed") };
                let run_changed = tx.execute("UPDATE routine_runs SET status=?2,note=?3,ended_at=?4 WHERE thread_id=?1 AND ended_at IS NULL", rusqlite::params![t,run_status,note.chars().take(400).collect::<String>(),now])?;
                if run_changed != 1 { return Err(rusqlite::Error::QueryReturnedNoRows); }
                let changed = set_thread_status_tx(tx, t, status, now)?;
                if changed != 1 { return Err(rusqlite::Error::QueryReturnedNoRows); }
                tx.execute("INSERT INTO messages(thread_id,role,kind,body,created_at) VALUES(?1,'agent','text',?2,?3)", rusqlite::params![t,note,now])?;
            }
            // The replacement run is owed from the moment the Allow is saved: a stop before it starts is replayed at startup.
            if allow {
                tm::record_resume_intent(tx, h, rev)?;
            }
            Ok(())
        }).map_err(|error| error.to_string())?;
        (answer, mate)
    };
    let Some(h) = answer else {
        expire_questions(live, now_ms());
        return Err("That question was answered or expired.".into());
    };
    emit_routine_approval_list_changed(live);
    refresh_waiting(live);
    if allow {
        let (t, _) = mate.expect("validated above");
        run_with(
            live,
            &t,
            "resume",
            Ask::Resume(&format!("{}{:020}", tm::RESUME_INTENT_PREFIX, h.id)),
        )
        .map_err(|error| {
            format!("Approval was saved, but routine launch did not complete cleanly: {error}")
        })?;
    }
    Ok(state.into())
}

/// Replacement runs a stopped app owed for prior-session approvals it had already saved as allowed: start each once, or
/// say why it cannot run any more.
fn resume_approved(live: &Arc<Live>) {
    let intents = match live.store.lock().unwrap().resume_intents() {
        Ok(intents) => intents,
        Err(error) => {
            eprintln!("[routines] approved relaunches could not be read: {error}");
            return;
        }
    };
    for intent in intents {
        let mate = live
            .store
            .lock()
            .unwrap()
            .teammate(&intent.teammate)
            .ok()
            .flatten()
            .filter(|t| t.routine.is_some() && t.device.is_none());
        match mate {
            Some(t) => {
                if let Err(error) = run_with(live, &t, "resume", Ask::Resume(&intent.key)) {
                    eprintln!("[routines] approved relaunch of {} failed: {error}", t.id);
                }
            }
            None => {
                let _ = live.store.lock().unwrap().drop_resume_intent(&intent.key);
                let _ = live.events.send(
                    "routines://run",
                    serde_json::json!({ "teammate": intent.teammate, "status": "failed", "note": "An approved run could not start after the app restarted: the teammate's local routine is gone." }),
                );
            }
        }
    }
}

/// Start the scheduler on the app's runtime.
pub fn start(live: Arc<Live>) {
    let (tx, rx) = mpsc::unbounded_channel();
    if EVENTS.set(tx).is_err() {
        return;
    }
    hold_questions(&live);
    if let Err(error) = live
        .store
        .lock()
        .expect("core locks do not poison")
        .end_interrupted_routine_runs()
    {
        eprintln!("[routines] runs a stop cut short could not be closed: {error}");
    }
    resume_approved(&live);
    let (stop_tx, stop_rx) = tokio::sync::watch::channel(false);
    crate::rt::spawn(async move {
        let _keep = stop_tx;
        run_teammates_loop(
            live,
            rx,
            Arc::new(std::sync::atomic::AtomicU64::new(0)),
            stop_rx,
        )
        .await;
    });
}

pub(crate) async fn run_teammates_loop(
    live: Arc<Live>,
    mut rx: mpsc::UnboundedReceiver<String>,
    passes: Arc<std::sync::atomic::AtomicU64>,
    mut stop: tokio::sync::watch::Receiver<bool>,
) {
    // The window and its listeners first, so the first run shows in the rail.
    tokio::select! {
        _ = tokio::time::sleep(std::time::Duration::from_secs(20)) => {}
        changed = stop.changed() => {
            if changed.is_err() || *stop.borrow() {
                return;
            }
        }
    }
    tick(&live, Some("app_start"));
    passes.fetch_add(1, Ordering::SeqCst);
    // The periodic tick keeps an absolute deadline: event wakes must not push it out, or routines starve
    // while completions keep arriving. It is also the bounded reconciliation at the old 60 s cadence — a
    // routine or held question written by another process is invisible to the notify.
    let mut tick_at = tokio::time::Instant::now() + std::time::Duration::from_secs(60);
    loop {
        let notified = live.teammates_wake.notified();
        tokio::pin!(notified);
        notified.as_mut().enable();
        tokio::select! {
            _ = tokio::time::sleep_until(tick_at) => {
                passes.fetch_add(1, Ordering::SeqCst);
                tick(&live, None);
                tick_at = tokio::time::Instant::now() + std::time::Duration::from_secs(60);
            }
            _ = &mut notified => {
                passes.fetch_add(1, Ordering::SeqCst);
                tick(&live, None);
            }
            Some(ev) = rx.recv() => {
                passes.fetch_add(1, Ordering::SeqCst);
                tick(&live, Some(&ev));
            }
            changed = stop.changed() => {
                if changed.is_err() || *stop.borrow() {
                    return;
                }
            }
        }
    }
}

/// Finished sub-agent threads archive themselves once idle for the saved minutes (Settings, Agents; 0 is off). Checked once a
/// minute; the UI hears `thread://archived` for each.
pub fn start_idle_archive(live: Arc<Live>) {
    let (stop_tx, stop_rx) = tokio::sync::watch::channel(false);
    crate::rt::spawn(async move {
        let _keep = stop_tx;
        run_idle_archive_loop(
            live,
            Arc::new(std::sync::atomic::AtomicU64::new(0)),
            stop_rx,
        )
        .await;
    });
}

pub(crate) async fn run_idle_archive_loop(
    live: Arc<Live>,
    passes: Arc<std::sync::atomic::AtomicU64>,
    mut stop: tokio::sync::watch::Receiver<bool>,
) {
    loop {
        let notified = live.idle_archive_wake.notified();
        tokio::pin!(notified);
        notified.as_mut().enable();
        passes.fetch_add(1, Ordering::SeqCst);
        let minutes =
            sequence_core::router::load(&crate::agents::settings_path()).archive_idle_minutes;
        for id in idle_sweep(&live.store, minutes) {
            let _ = live.events.send(
                "thread://archived",
                crate::archived_event(id, true, sequence_core::store::ArchiveSource::Sweep),
            );
        }
        // Bounded reconciliation at the old 60 s cadence: a thread finishing in another process, or an
        // unarchive the notify missed, is invisible until the next pass. `next` still wakes it sooner when
        // an archive falls due.
        let wait = if minutes == 0 {
            std::time::Duration::from_secs(60)
        } else {
            live.store
                .lock()
                .ok()
                .and_then(|s| {
                    s.next_idle_archive_at(i64::from(minutes) * 60_000)
                        .ok()
                        .flatten()
                })
                .map(|at| crate::services::due_wait(at, now_ms(), 60_000))
                .unwrap_or(std::time::Duration::from_secs(60))
        };
        tokio::select! {
            _ = &mut notified => {}
            _ = tokio::time::sleep(wait) => {}
            changed = stop.changed() => {
                if changed.is_err() || *stop.borrow() {
                    return;
                }
            }
        }
    }
}

/// One idle-archive pass: the threads it archived. Off (`minutes == 0`) never takes the store lock, so the minute
/// ticker costs nothing for a person who turned it off (audit 2026-11-18 item 4).
fn idle_sweep(store: &sequence_core::sync::Mutex<sequence_core::Store>, minutes: u32) -> Vec<i64> {
    if minutes == 0 {
        return vec![];
    }
    sequence_core::team::sweep_idle(&store.lock().unwrap(), now_ms(), minutes).unwrap_or_default()
}

/// What one pass decided for one teammate.
#[derive(Debug, PartialEq, Eq)]
pub enum Wake {
    Run(&'static str),
    Skip,
    /// A slot missed while the computer slept or the app was closed, under a routine set to skip it: one "missed" record.
    Missed,
    No,
}

pub const MISSED_NOTE: &str =
    "Missed while this computer was asleep or the app was closed. Skipped, as this routine is set to.";

/// Whether `t`'s routine runs now: on `event`, or (no event) when its interval or time of day is due; `braked` or `running`
/// (its last run has not ended) turn a run into a skip unless the newest record already says so. A run owed for a slot
/// that passed while the computer slept ([`tm::owed_late`]) is "late", or [`Wake::Missed`] when the routine skips missed
/// slots. A time-of-day routine reads its own zone, else the machine's.
pub fn wake(
    t: &Teammate,
    event: Option<&str>,
    last: Option<i64>,
    now: i64,
    braked: bool,
    last_was_skip: bool,
    running: bool,
) -> Wake {
    wake_in(
        t,
        event,
        last,
        now,
        braked,
        last_was_skip,
        running,
        &jiff::tz::TimeZone::system(),
    )
}

#[allow(clippy::too_many_arguments)]
fn wake_in(
    t: &Teammate,
    event: Option<&str>,
    last: Option<i64>,
    now: i64,
    braked: bool,
    last_was_skip: bool,
    running: bool,
    tz: &jiff::tz::TimeZone,
) -> Wake {
    let Some(r) = t.routine.as_ref().filter(|r| r.enabled) else {
        return Wake::No;
    };
    let why = match event {
        Some(ev) => tm::ROUTINE_EVENTS
            .iter()
            .find(|e| **e == ev)
            .filter(|_| tm::fires_on(r, ev, last, now))
            .copied(),
        None => (tm::due(r, last, now) || tm::due_at(r, last, now, tz)).then(|| {
            if tm::owed_late(r, last, now, tz) {
                "late"
            } else {
                "every"
            }
        }),
    };
    match why {
        None => Wake::No,
        // The braked, and a routine whose last run is still going (or waiting on a question), are not started again: one
        // skipped record says so, then nothing until it ends.
        Some(_) if (braked || running) && last_was_skip => Wake::No,
        Some(_) if braked || running => Wake::Skip,
        Some("late") if r.missed == Some(tm::Missed::Skip) => Wake::Missed,
        Some(w) => Wake::Run(w),
    }
}

fn tick(live: &Arc<Live>, event: Option<&str>) {
    let now = now_ms();
    // Retry startup recovery only on the periodic tick, not on every event. While recovery is
    // pending, HeldEvent::Asked denies without persisting, so this broad update cannot orphan a
    // newly admitted live question.
    if event.is_none() || event == Some("app_start") {
        retry_startup_orphaning(live);
    }
    expire_questions(live, now);
    if event.is_none() || event == Some("app_start") {
        refresh_waiting(live);
    }
    let plan: Vec<(Teammate, Wake, Option<i64>)> = {
        let s = live.store.lock().unwrap();
        let braked = tm::braked(s.seen_at(), now, s.brake_hours());
        s.teammates()
            .unwrap_or_default()
            .into_iter()
            .map(|t| {
                let newest = s
                    .routine_runs(Some(&t.id), 1)
                    .ok()
                    .and_then(|v| v.into_iter().next());
                let last_skip = newest.as_ref().is_some_and(|r| r.status == "skipped");
                let running = s.routine_running(&t.id);
                let last = s.last_routine_start(&t.id);
                let w = wake(&t, event, last, now, braked, last_skip, running);
                (t, w, last)
            })
            .collect()
    };
    for (t, w, last) in plan {
        apply_wake(live, &t, w, last, event);
    }
}

fn apply_wake(live: &Arc<Live>, t: &Teammate, w: Wake, last: Option<i64>, event: Option<&str>) {
    match w {
        Wake::No => {}
        Wake::Skip => {
            let hours = live.store.lock().unwrap().brake_hours();
            let still = live.store.lock().unwrap().routine_running(&t.id);
            let _ = live.store.lock().unwrap().begin_routine_run(
                &t.id,
                event.unwrap_or("every"),
                "skipped",
                &if still {
                    "Skipped: the last run is still going".to_string()
                } else {
                    format!("Paused: nobody has looked in {hours} hours")
                },
            );
            let _ = live.events.send(
                "routines://run",
                serde_json::json!({ "teammate": t.id, "status": "skipped" }),
            );
        }
        Wake::Missed | Wake::Run(_) => {
            let plan = Plan {
                rev: tm::routine_rev(t),
                last,
            };
            let (why, ask) = if let Wake::Run(why) = w {
                (why, Ask::Planned(plan))
            } else {
                ("late", Ask::Missed(plan))
            };
            let _ = run_with(live, t, why, ask);
        }
    }
}

fn run_mate(t: &Teammate) -> Teammate {
    let mut t = t.clone();
    if t.routine.as_ref().is_some_and(|r| tm::only_looks(&t, r)) {
        t.pilot.permission = Some(sequence_core::pilots::Permission::ReadOnly);
    }
    t
}

/// Why a routine that only looks cannot run on another computer: the wire cannot carry a read-only seat.
pub const READ_ONLY_HERE: &str =
    "This Pilot runs elsewhere. Move it to this computer to run a routine that only looks.";

/// The teammate's own chat (made on its first run, in the routine's folder), where its routine threads live.
fn home(live: &Live, t: &Teammate, project: Option<&str>) -> Result<i64, String> {
    let s = live.store.lock().unwrap();
    let key = format!("teammate.{}.home", t.id);
    if let Some(id) = s
        .kv(&key)
        .ok()
        .flatten()
        .and_then(|v| v.parse::<i64>().ok())
    {
        // A run works in the routine's folder: a home made for another one is left to its runs, and a new one made.
        if s.thread(id)
            .ok()
            .flatten()
            .is_some_and(|th| th.project.as_deref() == project)
        {
            return Ok(id);
        }
    }
    let id = s
        .create_thread_as(&t.name, &t.agent, None, "chat", project)
        .map_err(|e| e.to_string())?;
    s.set_kv(&key, &id.to_string()).map_err(|e| e.to_string())?;
    Ok(id)
}

/// Why nothing ran for a routine that is off or gone.
const OFF_OR_GONE: &str = "That routine is off or gone, so nothing ran.";
/// Why an answer to a question asked by an earlier version of a routine starts nothing.
const CHANGED_SINCE_ASKED: &str = "That routine changed after it asked, so nothing ran.";

/// How a start was asked for. [`claim`] reads the routine again under the store lock for each.
#[derive(Debug, Clone)]
enum Ask<'a> {
    /// The person's Run now.
    Now,
    /// A scheduler pass (the routine's slot came, or an event it wakes on), with what the pass saw.
    Planned(Plan),
    /// A skipped late slot consumes the same claim as a start.
    Missed(Plan),
    /// An approved relaunch, saved under this key.
    Resume(&'a str),
}

/// What a scheduler pass saw of a routine when it decided to start it: the version of what a run does
/// ([`tm::routine_rev`]) and its last start.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Plan {
    rev: Option<String>,
    last: Option<i64>,
}

/// The run `why` claims for teammate `id`, read again from the store under the caller's lock: its profile as it runs
/// (read only when its routine only looks), the routine, and the run record. `None` for a missed slot, stale plan or consumed
/// relaunch. A routine that is off, gone, already running, or changed since an approved relaunch was saved claims nothing.
fn claim(
    s: &sequence_core::Store,
    events: &dyn crate::Events,
    id: &str,
    why: &str,
    ask: &Ask,
) -> Result<Option<(Teammate, tm::Routine, i64)>, String> {
    let t = s
        .teammate(id)
        .map_err(|e| e.to_string())?
        .ok_or(OFF_OR_GONE)?;
    let r = t.routine.clone().filter(|r| r.enabled).ok_or(OFF_OR_GONE)?;
    let rev = tm::routine_rev(&t);
    if let Ask::Planned(plan) | Ask::Missed(plan) = ask {
        // An edit or another start won the race, even if that run has already finished.
        if rev.is_none() || rev != plan.rev || s.last_routine_start(id) != plan.last {
            return Ok(None);
        }
        // A missed-slot preference can change without invalidating an approval.
        if why == "late" && matches!(ask, Ask::Missed(_)) != (r.missed == Some(tm::Missed::Skip)) {
            return Ok(None);
        }
    }
    if s.routine_running(id) {
        return Err("That routine is already running.".into());
    }
    if !matches!(ask, Ask::Missed(_)) && tm::only_looks(&t, &r) && t.device.is_some() {
        // A migration or a later Pilot edit can make a saved routine local-only. Consume the slot once.
        if matches!(ask, Ask::Planned(_)) {
            s.begin_routine_run(id, why, "failed", READ_ONLY_HERE)
                .map_err(|e| e.to_string())?;
            events.emit(
                "routines://run",
                serde_json::json!({ "teammate": id, "status": "failed", "note": READ_ONLY_HERE }),
            );
        }
        return Err(READ_ONLY_HERE.into());
    }
    let run = match ask {
        Ask::Resume(key) => {
            let Some(saved) = s
                .resume_intents()
                .map_err(|e| e.to_string())?
                .into_iter()
                .find(|i| i.key == *key)
            else {
                return Ok(None);
            };
            if saved.rev.is_none() {
                return Err(tm::ALLOW_UNVERSIONED.into());
            }
            if !tm::may_resume(&t, saved.rev.as_deref()) {
                return Err(CHANGED_SINCE_ASKED.into());
            }
            match s
                .begin_routine_run_for_intent(key, id, why, rev.as_deref())
                .map_err(|e| e.to_string())?
            {
                Some(run) => run,
                None => return Ok(None),
            }
        }
        Ask::Missed(_) => {
            s.begin_routine_run(id, why, "missed", MISSED_NOTE)
                .map_err(|e| e.to_string())?;
            events.emit(
                "routines://run",
                serde_json::json!({ "teammate": id, "status": "missed", "note": MISSED_NOTE }),
            );
            return Ok(None);
        }
        Ask::Now | Ask::Planned(_) => s
            .start_routine_run(id, why, rev.as_deref())
            .map_err(|e| e.to_string())?,
    };
    Ok(Some((run_mate(&t), r, run)))
}

/// Check the same snapshot as the claim. Only legacy device Pilots and Auto have a remote routine path.
fn routine_place(s: &sequence_core::Store, t: &Teammate, why: &str) -> Result<String, String> {
    use sequence_core::sandboxes::{SandboxKind, AUTO, LOCAL};
    s.sandbox_allows(&t.id).map_err(|e| e.message)?;
    let place = s.pilot_place(t).map_err(|e| e.message)?;
    if why == "manual" && place != LOCAL {
        return Err("Run now requires a local Pilot.".into());
    }
    if t.device.is_none() && place != LOCAL && place != AUTO {
        let local = s
            .sandboxes_list()
            .map_err(|e| e.message)?
            .iter()
            .any(|b| b.id == place && b.kind == SandboxKind::Local);
        if !local {
            return Err("This Pilot's sandbox is on another computer. Move the Pilot to this computer to run its routine.".into());
        }
    }
    Ok(place)
}

/// Start `t`'s routine on every path (its schedule, an event, Run now, an approved relaunch). The routine is read again,
/// checked and its run recorded under one store lock ([`claim`]), so a switch turned off, an edit or another start
/// between the plan and here wins. With `Ask::Resume`, the record consumes the relaunch, so one approval starts at most one
/// run; a relaunch that can no longer run is dropped.
fn run_with(live: &Arc<Live>, t: &Teammate, why: &str, ask: Ask) -> Result<(), String> {
    let (t, r, id, place) = {
        let s = live.store.lock().expect("core locks do not poison");
        match claim(&s, live.events.as_ref(), &t.id, why, &ask) {
            Ok(Some((t, r, id))) => {
                let place = routine_place(&s, &t, why);
                (t, r, id, place)
            }
            Ok(None) => return Ok(()),
            Err(error) => {
                if let Ask::Resume(key) = ask {
                    let _ = s.drop_resume_intent(key);
                }
                return Err(error);
            }
        }
    };
    let t = &t;
    let read_only = tm::only_looks(t, &r);
    // Read before the spawn, which takes the store itself.
    let hold_ms = u64::from(
        live.store
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .hold_hours(),
    ) * 3_600_000;
    let started = place.and_then(|place| {
        let auto = if place == sequence_core::sandboxes::AUTO {
            let target = crate::peers::commands::auto_place(live, t, r.project.as_deref())?;
            live.store
                .lock()
                .map_err(|e| e.to_string())?
                .sandbox_allows_at(&t.id, &target)
                .map_err(|e| e.message)?;
            Some(target)
        } else {
            None
        };
        let parent = home(live, t, r.project.as_deref())?;
        // A teammate on another computer: its routine's prompt runs there in the mode its owner set (ticket 311), and
        // its approvals come back here (docs/PEER-CHATS-PLAN.md 17d). Recorded above first, so a send that fails or
        // never answers is not sent again every pass.
        if t.device.is_some() {
            let (tid, _) = crate::peers::commands::ask_device(
                live,
                parent,
                t,
                &r.prompt,
                crate::pilot_run_mode(t),
            )?;
            return Ok((parent, tid));
        }
        if let Some(k) = auto.as_deref().and_then(|p| p.strip_prefix("device:")) {
            if read_only {
                return Err(READ_ONLY_HERE.to_string());
            }
            return Ok((parent, on_computer(live, parent, t, k, &r.prompt)?));
        }
        let reg = crate::Api::run_models_for(Some(live));
        let run = {
            let s = live.store.lock().map_err(|e| e.to_string())?;
            sequence_core::groupchat::spawn_run_in(&reg, &s, parent, &t.agent, Some(t))?
        };
        let (tid, _) = live.spawn_side(SideSpawn {
            parent,
            agent: t.agent.clone(),
            run,
            prompt: r.prompt.clone(),
            title: None,
            depth: 1,
            judge: Judge::Held {
                hold_ms,
                mode: crate::pilot_run_mode(t),
            },
            teammate: Some(t.clone()),
            capped: false,
        })?;
        Ok((parent, tid))
    });
    let s = live.store.lock().unwrap();
    match started {
        Ok((parent, tid)) => {
            if let Err(error) = s.set_routine_thread(id, tid) {
                let error = format!("The agent may already be running in thread {tid}, but its routine record could not be linked to the thread: {error}");
                let _ = live.events.send(
                    "routines://run",
                    serde_json::json!({ "teammate": t.id, "status": "running", "note": error }),
                );
                return Err(error);
            }
            let _ = live.events.send("routines://run", serde_json::json!({ "teammate": t.id, "status": "running", "home": parent, "thread_id": tid, "title": t.name, "agent": t.agent }));
            Ok(())
        }
        Err(why) => {
            let _ = s.end_routine_run(id, "failed", &why);
            let _ = live.events.send(
                "routines://run",
                serde_json::json!({ "teammate": t.id, "status": "failed", "note": why }),
            );
            Err(why)
        }
    }
}

/// Send a run of `t`'s routine to the linked computer `key` the router picked, as `parent`'s side thread there. It goes
/// as its own Pilot, as a chat's delegation placed there does (`ask_pilot_on`), so the Pilot's restrictions go with it,
/// and one the wire cannot carry (Read only, custom approval words) refuses the send.
fn on_computer(
    live: &Arc<Live>,
    parent: i64,
    t: &Teammate,
    key: &str,
    prompt: &str,
) -> Result<i64, String> {
    let device = crate::peers::devices::placement(
        &live.store.lock().unwrap_or_else(|e| e.into_inner()),
        key,
    )
    .ok_or("That computer is unlinked.")?;
    let mode = crate::pilot_run_mode(t);
    let (tid, _) =
        crate::peers::commands::ask_pilot_on(live, parent, &device, t, prompt, mode, None, None)?;
    Ok(tid)
}

#[cfg(test)]
mod tests {
    /// Audit 2026-11-18 item 4: with idle archiving off a pass returns without waiting on the store lock another
    /// thread holds; on, it waits for it (the control: the lock is really taken).
    #[test]
    fn an_idle_sweep_that_is_off_never_takes_the_store_lock() {
        use sequence_core::sync::Mutex;
        use std::sync::{mpsc, Arc};
        use std::time::Duration;
        let store = Arc::new(Mutex::new(sequence_core::Store::memory_db().unwrap()));
        let held = store.lock().unwrap();
        let pass = |minutes: u32| {
            let (tx, rx) = mpsc::channel();
            let s = store.clone();
            std::thread::spawn(move || tx.send(super::idle_sweep(&s, minutes)).unwrap());
            rx
        };
        assert_eq!(pass(0).recv_timeout(Duration::from_secs(5)), Ok(vec![]));
        let on = pass(30);
        assert!(
            on.recv_timeout(Duration::from_millis(200)).is_err(),
            "on waits for the lock"
        );
        drop(held);
        assert_eq!(on.recv_timeout(Duration::from_secs(5)), Ok(vec![]));
    }

    use super::*;
    use sequence_core::teammates::{Draft, Routine};

    fn mate(r: Routine) -> Teammate {
        let mut t = tm::validate(
            &Draft {
                name: "Juniper".into(),
                agent: "claude".into(),
                ..Default::default()
            },
            None,
            &[],
        )
        .unwrap();
        t.routine = Some(r);
        t
    }

    #[test]
    fn a_routine_questions_end_is_said_in_a_sentence_and_run_ids_name_their_thread() {
        assert_eq!(thread_of("t42"), Some(42));
        let id = sequence_core::runs::RunRegistry::default().run_id(42, "claude");
        assert_eq!(thread_of(&id), Some(42));
        assert_eq!(thread_of("t42-codex-3"), Some(42));
        assert_eq!(thread_of("chat-1"), None);
        assert_eq!(thread_of("t42-not-a-run"), None);
        assert_eq!(
            // Ticket 37: the hold is passed in milliseconds (it was a count of routine hours).
            ended_note("expired", "Bash: git push", 4 * 3_600_000),
            "No answer in 4 hours, so it was declined: Bash: git push"
        );
        assert_eq!(
            ended_note("denied", "Bash: rm", 4 * 3_600_000),
            "You declined: Bash: rm"
        );
        assert_eq!(
            ended_note("allowed", "Bash: ls", 4 * 3_600_000),
            "You allowed: Bash: ls"
        );
    }

    /// Ticket 37: the note names the hold that applied to that question. An unattended run's question is held ten minutes
    /// (`UNATTENDED_HOLD_MS`; ticket 51 took the approved bot chat off it), a routine's for the routine hold (4 hours by
    /// default); the note used to say the routine hold for both.
    #[test]
    fn a_timeout_note_says_the_hold_that_applied_to_that_question() {
        let ask = |hold_ms: i64| sequence_core::teammates::HeldAsk {
            id: 1,
            ask_id: "q".into(),
            run_id: "t7".into(),
            thread_id: Some(7),
            teammate: String::new(),
            tool: "Edit".into(),
            label: "Edit src/lib.rs".into(),
            input: serde_json::Value::Null,
            asked_at: 1_000_000,
            // The hub fixes the deadline a few milliseconds before the row is stored.
            deadline: 1_000_000 + hold_ms - 3,
            live: true,
            state: "pending".into(),
        };
        let bot = held_ended_note("expired", &ask(crate::UNATTENDED_HOLD_MS as i64));
        assert_eq!(
            bot,
            "No answer in 10 minutes, so it was declined: Edit src/lib.rs"
        );
        assert_eq!(
            held_ended_note("expired", &ask(4 * 3_600_000)),
            "No answer in 4 hours, so it was declined: Edit src/lib.rs"
        );
        assert_eq!(
            held_ended_note("expired", &ask(3_600_000)),
            "No answer in 1 hour, so it was declined: Edit src/lib.rs"
        );
        assert_eq!(
            held_ended_note("expired", &ask(90 * 60_000)),
            "No answer in 90 minutes, so it was declined: Edit src/lib.rs"
        );
        assert_eq!(
            held_ended_note("expired", &ask(60_000)),
            "No answer in 1 minute, so it was declined: Edit src/lib.rs"
        );
        assert_eq!(
            held_ended_note("expired", &ask(30_000)),
            "No answer in 30 seconds, so it was declined: Edit src/lib.rs"
        );
        assert_eq!(
            held_ended_note("denied", &ask(4 * 3_600_000)),
            "You declined: Edit src/lib.rs"
        );
    }

    #[test]
    fn an_overdue_live_answer_invokes_deny_and_an_unexpired_one_does_not() {
        let mut denied = false;
        assert!(reject_overdue_answer(10, 10, || denied = true));
        assert!(denied, "the expired live path must respond with Deny");
        assert!(!reject_overdue_answer(11, 10, || panic!(
            "a live question before deadline stays answerable"
        )));
    }

    #[test]
    fn routine_inbox_revision_changes_only_when_a_caller_reports_a_list_mutation() {
        let revision = std::sync::atomic::AtomicU64::new(0);
        assert_eq!(next_routine_approval_list_revision(&revision), 1);
        // A status-only tick does not call the revision helper.
        assert_eq!(revision.load(Ordering::Relaxed), 1);
        assert_eq!(next_routine_approval_list_revision(&revision), 2);
    }

    #[test]
    fn scheduler_status_clears_only_after_a_tick_without_new_errors() {
        let mut status = SchedulerStatus::default();
        status.fail("database unavailable".into(), false);
        let prior_tick = status.revision;
        status.fail("write failed".into(), false);
        assert!(!status.clear_if_unchanged(prior_tick));
        assert_eq!(status.error.as_deref(), Some("write failed"));
        assert!(status.clear_if_unchanged(status.revision));
        assert_eq!(status.error, None);
        assert!(!status.clear_if_unchanged(status.revision));
        status.fail("a run could not be saved".into(), true);
        status.fail("temporary query error".into(), false);
        assert!(!status.clear_if_unchanged(status.revision));
        assert_eq!(status.error.as_deref(), Some("a run could not be saved"));
    }

    #[test]
    fn routine_startup_recovery_failure_denies_new_questions_then_retries_without_reorphaning_them()
    {
        use sequence_core::sync::Mutex;
        use sequence_core::Store;

        let status = Mutex::new(RoutineApprovalStatusState::default());
        let failed = retry_startup_orphaning_with(&status, || Err("database busy".into()));
        assert_eq!(failed.unwrap_err(), "database busy");
        assert!(!status.lock().unwrap().accepts_new_questions());
        assert_eq!(
            status.lock().unwrap().snapshot().error.as_deref(),
            Some("Could not recover earlier routine approvals: database busy")
        );
        let mut persisted_while_recovery_pending = false;
        assert!(persist_live_question_with(&status, || {
            persisted_while_recovery_pending = true;
            Ok(())
        })
        .unwrap()
        .is_none());
        assert!(
            !persisted_while_recovery_pending,
            "the ask is denied before storage"
        );

        // While the one-time broad orphan operation is unresolved, the live handler's admission
        // gate denies asks before persisting them. Thus a later retry cannot mark a new live row
        // from this process as an orphan.
        let store = Store::memory_db().unwrap();
        store
            .put_held(
                "prior",
                "t7-codex-1",
                Some(7),
                "mate",
                "Bash",
                "old ask",
                &serde_json::json!({}),
                100,
            )
            .unwrap();
        assert!(retry_startup_orphaning_with(&status, || {
            store.orphan_held().map_err(|error| error.to_string())
        })
        .unwrap());
        assert!(status.lock().unwrap().accepts_new_questions());
        let old = store.held_pending().unwrap();
        assert_eq!(old.len(), 1);
        assert!(!old[0].live);
        store
            .put_held(
                "current",
                "t8-codex-2",
                Some(8),
                "mate",
                "Bash",
                "new ask",
                &serde_json::json!({}),
                200,
            )
            .unwrap();
        assert!(!retry_startup_orphaning_with(&status, || panic!(
            "successful bootstrap is not repeated"
        ))
        .unwrap());
        assert!(store.held_pending().unwrap().iter().any(|row| row.live));
        assert_eq!(
            persist_live_question_with(&status, || Ok("persisted")).unwrap(),
            Some("persisted")
        );
    }

    #[test]
    fn routine_status_keeps_last_waiting_count_on_read_or_expiry_errors_and_clears_each_error_on_recovery(
    ) {
        use sequence_core::sync::Mutex;

        let status = Mutex::new(RoutineApprovalStatusState::default());
        update_waiting_with(&status, || Ok(3)).unwrap();
        assert_eq!(status.lock().unwrap().snapshot().waiting, 3);

        assert_eq!(
            update_waiting_with(&status, || Err("read failed".into())).unwrap_err(),
            "read failed"
        );
        let view = status.lock().unwrap().snapshot();
        assert_eq!(
            view.waiting, 3,
            "a failed read must retain the last known tray/UI count"
        );
        assert!(view.waiting_count_stale);
        assert_eq!(
            view.error.as_deref(),
            Some("Could not read waiting routine approvals: read failed")
        );
        update_waiting_with(&status, || Ok(2)).unwrap();
        assert_eq!(status.lock().unwrap().snapshot().waiting, 2);
        assert_eq!(status.lock().unwrap().snapshot().error, None);

        assert_eq!(
            expire_questions_with(&status, || Err("write failed".into())).unwrap_err(),
            "write failed"
        );
        let view = status.lock().unwrap().snapshot();
        assert_eq!(view.waiting, 2);
        assert_eq!(
            view.error.as_deref(),
            Some("Could not expire earlier routine approvals: write failed")
        );
        assert!(!expire_questions_with(&status, || Ok(0)).unwrap());
        assert_eq!(status.lock().unwrap().snapshot().error, None);

        record_held_write(
            &status,
            Err("Could not store routine approval question: disk full".into()),
        )
        .unwrap_err();
        update_waiting_with(&status, || Ok(2)).unwrap();
        assert!(!status.lock().unwrap().snapshot().waiting_count_stale);
        assert_eq!(
            status.lock().unwrap().snapshot().error.as_deref(),
            Some("Could not store routine approval question: disk full"),
            "a successful count read does not erase a failed approval write"
        );
        record_held_write(&status, Ok(())).unwrap();
        assert_eq!(
            status.lock().unwrap().snapshot().error.as_deref(),
            Some("Could not store routine approval question: disk full"),
            "an unrelated successful write does not prove recovery"
        );
    }

    /// Item 11: `ci_failed` fires on the edge from no failing checks to some, once; a trigger told from outside is one
    /// of the four the spec names, and nothing else (the app's own two included) passes.
    #[test]
    fn ci_failed_fires_on_its_edge_and_only_the_told_triggers_pass() {
        assert!(!note_checks(9_101, 0), "green");
        assert!(note_checks(9_101, 2), "first red");
        assert!(!note_checks(9_101, 3), "still red");
        assert!(!note_checks(9_101, 0), "green again");
        assert!(note_checks(9_101, 1), "red again");
        assert!(note_checks(9_102, 1), "a first read already red");
        let api = crate::Api {
            store: Arc::new(sequence_core::sync::Mutex::new(
                sequence_core::Store::memory_db().unwrap(),
            )),
            trace_db_path: None,
            hub: sequence_core::approval::ApprovalHub::new(sequence_core::approval::Mode::Auto).0,
            socket: std::path::PathBuf::from("unused.sock"),
            runs: Arc::new(sequence_core::runs::RunRegistry::default()),
            events: Arc::new(crate::NoEvents),
            live: std::sync::OnceLock::new(),
        };
        for ev in TOLD_EVENTS {
            assert!(tm::ROUTINE_EVENTS.contains(&ev));
            api.routine_trigger(ev.into()).unwrap();
        }
        for bad in ["app_start", "thread_done", "deploy_done", ""] {
            assert!(api.routine_trigger(bad.into()).is_err(), "{bad}");
        }
    }

    /// Item 4, the routine door: a routine of a Pilot placed Auto asks the router; when no computer qualifies the run
    /// is recorded failed with the router's reason and nothing is spawned here. Red before: the routine ran here.
    #[test]
    fn an_auto_pilots_routine_with_no_qualifying_computer_fails_closed() {
        use sequence_core::sync::Mutex;
        use sequence_core::Store;
        let (hub, _asks) =
            sequence_core::approval::ApprovalHub::new(sequence_core::approval::Mode::Auto);
        let dir = tempfile::Builder::new()
            .prefix("seq-auto-routine-")
            .tempdir()
            .unwrap();
        let store = Arc::new(Mutex::new(Store::memory_db().unwrap()));
        let live = Live::new_in(
            store.clone(),
            hub,
            Arc::new(sequence_core::runs::RunRegistry::default()),
            dir.path().join("socket"),
            dir.path().join("seqd"),
            Arc::new(crate::NoEvents),
            dir.path().join("data"),
            dir.path().join("home"),
            Box::new(Vec::new),
        );
        // Changed contract: a start reads the routine again and refuses one that is off, and one with no access only
        // looks (an auto Pilot may not send it elsewhere), so the routine here is on and makes changes.
        let t: Teammate = serde_json::from_value(serde_json::json!({
            "id": "ada", "name": "Ada", "agent": "claude", "sandbox": "auto",
            "routine": { "every_minutes": 60, "prompt": "check the inbox", "enabled": true, "access": "work" }
        }))
        .unwrap();
        store.lock().unwrap().put_teammate(&t).unwrap();
        let e = run_with(&live, &t, "every", Ask::Now).unwrap_err();
        assert!(e.contains("(claude)"), "{e}");
        let runs = store.lock().unwrap().routine_runs(Some("ada"), 5).unwrap();
        assert_eq!(runs.len(), 1, "{runs:?}");
        assert_eq!(runs[0].status, "failed");
        assert!(runs[0].note.contains("(claude)"), "{}", runs[0].note);
        assert_eq!(runs[0].thread_id, None, "nothing was spawned");
    }

    #[test]
    fn research_queue_scan_does_not_starve_other_automations() {
        use sequence_core::scheduler::{ClaimOutcome, Occurrence};
        use sequence_core::sync::Mutex;
        use sequence_core::{control::ControlItem, Store};
        use serde_json::json;

        let (hub, _asks) =
            sequence_core::approval::ApprovalHub::new(sequence_core::approval::Mode::Auto);
        let _dir = tempfile::Builder::new()
            .prefix("seq-research-queue-")
            .tempdir()
            .unwrap();
        let dir = _dir.path().to_path_buf();
        let store = Arc::new(Mutex::new(Store::memory_db().unwrap()));
        let live = Live::new_in(
            store.clone(),
            hub,
            Arc::new(sequence_core::runs::RunRegistry::default()),
            dir.join("socket"),
            dir.join("seqd"),
            Arc::new(crate::NoEvents),
            dir.join("data"),
            dir.join("home"),
            Box::new(Vec::new),
        );
        let item = store
            .lock()
            .unwrap()
            .control_put(
                "/project",
                &ControlItem {
                    id: "research".into(),
                    kind: "automation".into(),
                    name: "Research".into(),
                    detail: String::new(),
                    agent: "fake-agent".into(),
                    enabled: true,
                    data: json!({"trigger":{"kind":"manual"},"research":{"concurrency":1}}),
                    created_at: 0,
                    updated_at: 0,
                },
            )
            .unwrap();
        let now = now_ms();
        for n in 0..6 {
            let occurrence = Occurrence {
                id: n.to_string(),
                scheduled_at: now,
                late: false,
            };
            let claim = store
                .lock()
                .unwrap()
                .claim_automation("/project", &item, &occurrence, now)
                .unwrap();
            assert!(if n == 0 {
                matches!(claim, ClaimOutcome::Started(_))
            } else {
                matches!(claim, ClaimOutcome::Queued(_))
            });
        }
        let other = store
            .lock()
            .unwrap()
            .control_put(
                "/project",
                &ControlItem {
                    id: "other".into(),
                    data: json!({"trigger":{"kind":"manual"}}),
                    ..item.clone()
                },
            )
            .unwrap();
        let mut fillers = Vec::new();
        for n in 0..3 {
            let filler = store
                .lock()
                .unwrap()
                .control_put(
                    "/project",
                    &ControlItem {
                        id: format!("filler-{n}"),
                        ..other.clone()
                    },
                )
                .unwrap();
            let ClaimOutcome::Started(run) = store
                .lock()
                .unwrap()
                .claim_automation(
                    "/project",
                    &filler,
                    &Occurrence {
                        id: "one".into(),
                        scheduled_at: now,
                        late: false,
                    },
                    now,
                )
                .unwrap()
            else {
                panic!("filler must start")
            };
            fillers.push(run);
        }
        let ClaimOutcome::Queued(queued) = store
            .lock()
            .unwrap()
            .claim_automation(
                "/project",
                &other,
                &Occurrence {
                    id: "one".into(),
                    scheduled_at: now,
                    late: false,
                },
                now,
            )
            .unwrap()
        else {
            panic!("other must queue")
        };
        store
            .lock()
            .unwrap()
            .finish_automation_run(fillers[0].id, "completed", None, "", now)
            .unwrap();
        tick_automations(&live);
        let rows = store
            .lock()
            .unwrap()
            .automation_runs("/project", None, 20)
            .unwrap();
        assert_eq!(
            rows.iter().find(|run| run.id == queued.id).unwrap().status,
            "failed"
        );
        assert_eq!(
            rows.iter()
                .filter(|run| run.automation_id == "research" && run.status == "queued")
                .count(),
            5
        );
        assert_eq!(
            rows.iter()
                .filter(|run| run.status == "running" || run.status == "late")
                .count(),
            3
        );
    }

    /// Ticket 311: the machine slept through the slot. The first pass after it wakes claims the
    /// missed occurrences once, coalesced into one late run; ticking again at the same instant
    /// claims nothing more.
    #[test]
    fn a_missed_automation_is_claimed_late_once_when_the_machine_wakes() {
        use sequence_core::scheduler::latest_occurrence;
        use sequence_core::sync::Mutex;
        use sequence_core::{control::ControlItem, Store};
        use serde_json::json;

        let (hub, _asks) =
            sequence_core::approval::ApprovalHub::new(sequence_core::approval::Mode::Auto);
        let dir = std::env::temp_dir().join(format!("seq-wake-{}", std::process::id()));
        let store = Arc::new(Mutex::new(Store::memory_db().unwrap()));
        let live = Live::new_in(
            store.clone(),
            hub,
            Arc::new(sequence_core::runs::RunRegistry::default()),
            dir.join("socket"),
            dir.join("seqd"),
            Arc::new(crate::NoEvents),
            dir.join("data"),
            dir.join("home"),
            Box::new(Vec::new),
        );
        let item = store
            .lock()
            .unwrap()
            .control_put(
                "/project",
                &ControlItem {
                    id: "hourly".into(),
                    kind: "automation".into(),
                    name: "Hourly".into(),
                    detail: String::new(),
                    agent: "fake-agent".into(),
                    enabled: true,
                    data: json!({"trigger":{"kind":"schedule","freq":"hourly","time":"00:15"},"prompt":"report"}),
                    created_at: 0,
                    updated_at: 0,
                },
            )
            .unwrap();
        // The fake clock: the machine wakes three hours after the item was made, at :45 (every zone
        // offset is a whole minute, so :45 local is late for that hour's :15 slot however the zone sits).
        let created = now_ms().max(item.created_at);
        let wake = created - (created % 3_600_000) + 3 * 3_600_000 + 45 * 60_000;
        let owed = latest_occurrence(
            &item.data["trigger"],
            item.created_at,
            None,
            wake,
            &jiff::tz::TimeZone::system(),
        )
        .expect("a missed slot is owed");
        assert!(owed.late, "three missed hours read as one late occurrence");
        tick_automations_at(&live, wake);
        let rows = store
            .lock()
            .unwrap()
            .automation_runs("/project", None, 20)
            .unwrap();
        assert_eq!(
            rows.iter()
                .map(|r| r.occurrence_id.as_str())
                .collect::<Vec<_>>(),
            [owed.id.as_str()],
            "the missed slots are caught up as one claim, not one per missed hour"
        );
        assert_eq!(rows[0].scheduled_at, owed.scheduled_at);
        tick_automations_at(&live, wake);
        assert_eq!(
            store
                .lock()
                .unwrap()
                .automation_runs("/project", None, 20)
                .unwrap()
                .len(),
            1,
            "a second pass at the same instant claims nothing more"
        );
    }

    #[test]
    fn scheduler_owner_lock_excludes_another_host_and_releases_on_shutdown() {
        let path =
            std::env::temp_dir().join(format!("seq-scheduler-owner-{}.lock", std::process::id()));
        let _ = std::fs::remove_file(&path);
        let owner = acquire_automation_owner_lock(&path).unwrap();
        let blocked = acquire_automation_owner_lock(&path).unwrap_err();
        assert!(blocked.contains("Another app process"));
        drop(owner);
        let next = acquire_automation_owner_lock(&path).unwrap();
        fs2::FileExt::unlock(&next).unwrap();
        let _ = std::fs::remove_file(path);
    }

    #[test]
    fn an_expired_claim_stays_owned_while_its_local_worker_is_alive() {
        use sequence_core::scheduler::{ClaimOutcome, Occurrence, RUN_LEASE_MS};
        use sequence_core::sync::Mutex;
        use sequence_core::{control::ControlItem, Store};
        use serde_json::json;

        let store = Mutex::new(Store::memory_db().unwrap());
        let item = store
            .lock()
            .unwrap()
            .control_put(
                "/project",
                &ControlItem {
                    id: "worker-guard".into(),
                    kind: "automation".into(),
                    name: "Worker guard".into(),
                    detail: String::new(),
                    agent: "fake-agent".into(),
                    enabled: true,
                    data: json!({"trigger":{"kind":"manual"},"prompt":"hold"}),
                    created_at: 0,
                    updated_at: 0,
                },
            )
            .unwrap();
        let first = Occurrence {
            id: "worker-first".into(),
            scheduled_at: 1_000,
            late: false,
        };
        let (claim, worker) =
            claim_automation_with_worker(&store, "/project", &item, &first, 1_000).unwrap();
        let run = match claim {
            ClaimOutcome::Started(run) => run,
            other => panic!("expected a running claim, got {other:?}"),
        };
        let worker = worker.expect("claim registers its local owner before returning");

        let expired_at = 1_000 + RUN_LEASE_MS;
        assert_eq!(recover_idle_automation_runs(&store, expired_at).unwrap(), 0);
        let second = Occurrence {
            id: "worker-second".into(),
            scheduled_at: expired_at,
            late: false,
        };
        let (second_claim, second_worker) =
            claim_automation_with_worker(&store, "/project", &item, &second, expired_at).unwrap();
        assert!(matches!(second_claim, ClaimOutcome::Skipped(_)));
        assert!(second_worker.is_none());
        assert_eq!(
            store
                .lock()
                .unwrap()
                .automation_runs("/project", Some(&item.id), 10)
                .unwrap()
                .into_iter()
                .find(|candidate| candidate.id == run.id)
                .unwrap()
                .status,
            "running",
            "an expired lease does not erase a live local worker's claim"
        );

        worker.finish();
        assert_eq!(recover_idle_automation_runs(&store, expired_at).unwrap(), 1);
        let third = Occurrence {
            id: "worker-third".into(),
            scheduled_at: expired_at + 1,
            late: false,
        };
        let (third_claim, third_worker) =
            claim_automation_with_worker(&store, "/project", &item, &third, expired_at + 1)
                .unwrap();
        let ClaimOutcome::Started(third_run) = third_claim else {
            panic!("expected a new running claim");
        };
        assert!(store
            .lock()
            .unwrap()
            .finish_automation_run(third_run.id, "completed", None, "done", expired_at + 1)
            .unwrap());
        third_worker
            .expect("new claim registers its worker before returning")
            .finish();

        let fourth = Occurrence {
            id: "worker-fourth".into(),
            scheduled_at: expired_at + 2,
            late: false,
        };
        let fourth_run = {
            let (fourth_claim, fourth_worker) =
                claim_automation_with_worker(&store, "/project", &item, &fourth, expired_at + 2)
                    .unwrap();
            let ClaimOutcome::Started(fourth_run) = fourth_claim else {
                panic!("expected a running claim after recovery");
            };
            let _worker = fourth_worker.expect("fourth claim owns its local worker");
            fourth_run
        };
        assert_eq!(
            recover_idle_automation_runs(&store, expired_at + RUN_LEASE_MS + 2).unwrap(),
            0,
            "dropping an aborted supervisor token keeps its run fenced"
        );
        // A real process restart clears the store's fence before startup recovery.
        store
            .lock()
            .unwrap()
            .automation_worker_fence()
            .lock()
            .unwrap()
            .remove(&fourth_run.id);
        assert_eq!(
            recover_idle_automation_runs(&store, expired_at + RUN_LEASE_MS + 2).unwrap(),
            1
        );
    }

    #[test]
    fn the_worker_fence_is_scoped_to_its_store_not_the_process() {
        use sequence_core::scheduler::{ClaimOutcome, Occurrence};
        use sequence_core::sync::Mutex;
        use sequence_core::{control::ControlItem, Store};
        use serde_json::json;

        // Two stores each number automation runs from 1; a live worker in one must not fence the other.
        let item = |store: &Mutex<Store>| {
            store
                .lock()
                .unwrap()
                .control_put(
                    "/project",
                    &ControlItem {
                        id: "watched".into(),
                        kind: "automation".into(),
                        name: "Watched".into(),
                        detail: String::new(),
                        agent: "fake-agent".into(),
                        enabled: true,
                        data: json!({"trigger":{"kind":"manual"},"prompt":"run"}),
                        created_at: 0,
                        updated_at: 0,
                    },
                )
                .unwrap()
        };
        let store_a = Mutex::new(Store::memory_db().unwrap());
        let store_b = Mutex::new(Store::memory_db().unwrap());
        let item_a = item(&store_a);
        let item_b = item(&store_b);
        let occurrence = || Occurrence {
            id: "one".into(),
            scheduled_at: 1_000,
            late: false,
        };

        let (first, worker_a) =
            claim_automation_with_worker(&store_a, "/project", &item_a, &occurrence(), 1_000)
                .unwrap();
        let run_a = match first {
            ClaimOutcome::Started(run) => run,
            other => panic!("expected a running claim, got {other:?}"),
        };
        let worker_a = worker_a.expect("claim registers its local owner");

        let (second, worker_b) =
            claim_automation_with_worker(&store_b, "/project", &item_b, &occurrence(), 1_000)
                .unwrap();
        let run_b = match second {
            ClaimOutcome::Started(run) => run,
            other => panic!("the second store's run must not collide on run id, got {other:?}"),
        };
        assert_eq!(
            run_a.id, run_b.id,
            "each store numbers its first run from 1"
        );
        let worker_b = worker_b.expect("the second store's claim registers its own owner");
        assert_eq!(
            store_b
                .lock()
                .unwrap()
                .automation_runs("/project", Some(&item_b.id), 10)
                .unwrap()
                .iter()
                .find(|run| run.id == run_b.id)
                .unwrap()
                .status,
            "running"
        );
        worker_a.finish();
        worker_b.finish();
    }

    #[test]
    fn automation_error_remains_failed_after_a_later_zero_exit() {
        let error = sequence_core::AgentEvent::Error {
            message: "store failed".into(),
        };
        let exit = sequence_core::AgentEvent::Exit {
            code: Some(0),
            duration_ms: 1,
            stderr_tail: String::new(),
            termination: None,
        };
        let result = crate::automation_result_after(None, &error);
        assert_eq!(result.as_ref().map(|r| r.0), Some("failed"));
        assert_eq!(
            crate::automation_result_after(result, &exit)
                .as_ref()
                .map(|r| r.0),
            Some("failed")
        );
    }

    #[test]
    fn a_time_of_day_routine_runs_once_when_owed_and_an_interval_one_is_as_before() {
        let utc = jiff::tz::TimeZone::UTC;
        let ms = |t: &str| t.parse::<jiff::Timestamp>().unwrap().as_millisecond();
        let daily = mate(Routine {
            at: Some(tm::At {
                time: "09:00".into(),
                weekdays: vec![1, 2, 3, 4, 5],
                since: Some(ms("2026-10-26T08:00:00Z")),
                tz: None,
            }),
            enabled: true,
            prompt: "Morning brief".into(),
            ..Default::default()
        });
        let last = Some(ms("2026-10-26T09:00:10Z"));
        // Before Tuesday's slot: nothing. Woken on Friday after sleeping through the week: one run. Changed contract: that
        // run is "late", not "every", so its history says it ran for a slot missed while the computer slept.
        assert_eq!(
            wake_in(
                &daily,
                None,
                last,
                ms("2026-10-26T12:00:00Z"),
                false,
                false,
                false,
                &utc
            ),
            Wake::No
        );
        assert_eq!(
            wake_in(
                &daily,
                None,
                last,
                ms("2026-10-30T14:00:00Z"),
                false,
                false,
                false,
                &utc
            ),
            Wake::Run("late")
        );
        // Started, so the next tick owes nothing.
        assert_eq!(
            wake_in(
                &daily,
                None,
                Some(ms("2026-10-30T14:00:05Z")),
                ms("2026-10-30T14:01:00Z"),
                false,
                false,
                false,
                &utc
            ),
            Wake::No
        );
        // Braked: skipped once, as an interval routine is.
        assert_eq!(
            wake_in(
                &daily,
                None,
                last,
                ms("2026-10-30T14:00:00Z"),
                true,
                false,
                false,
                &utc
            ),
            Wake::Skip
        );
        // A time-of-day routine does not wake on events.
        assert_eq!(
            wake_in(
                &daily,
                Some("app_start"),
                last,
                ms("2026-10-30T14:00:00Z"),
                false,
                false,
                false,
                &utc
            ),
            Wake::No
        );
    }

    #[test]
    fn a_due_routine_runs_a_braked_one_is_skipped_once_and_an_event_wakes_only_its_own() {
        let every = mate(Routine {
            every_minutes: Some(30),
            enabled: true,
            prompt: "Check CI".into(),
            ..Default::default()
        });
        assert_eq!(
            wake(&every, None, None, 0, false, false, false),
            Wake::Run("every")
        );
        assert_eq!(
            wake(&every, None, Some(0), 60_000, false, false, false),
            Wake::No
        );
        assert_eq!(wake(&every, None, None, 0, true, false, false), Wake::Skip);
        assert_eq!(wake(&every, None, None, 0, true, true, false), Wake::No);
        // An interval routine does not wake on events.
        assert_eq!(
            wake(&every, Some("app_start"), None, 0, false, false, false),
            Wake::No
        );
        let on = mate(Routine {
            on: Some("thread_done".into()),
            enabled: true,
            prompt: "Review it".into(),
            ..Default::default()
        });
        assert_eq!(
            wake(&on, Some("thread_done"), None, 0, false, false, false),
            Wake::Run("thread_done")
        );
        assert_eq!(
            wake(&on, Some("thread_done"), None, 0, false, false, true),
            Wake::Skip,
            "a running routine cannot overlap itself"
        );
        assert_eq!(
            wake(&on, Some("thread_done"), None, 0, false, true, true),
            Wake::No,
            "the same running run is recorded as skipped only once"
        );
        assert_eq!(
            wake(&on, Some("app_start"), None, 0, false, false, false),
            Wake::No
        );
        assert_eq!(wake(&on, None, None, 0, false, false, false), Wake::No);
        let off = mate(Routine {
            enabled: false,
            ..Routine::default()
        });
        assert_eq!(wake(&off, None, None, 0, false, false, false), Wake::No);
    }

    #[test]
    fn a_missed_slot_runs_late_or_is_recorded_as_missed_by_the_routines_policy() {
        let utc = jiff::tz::TimeZone::UTC;
        let hourly = |missed| {
            mate(Routine {
                every_minutes: Some(60),
                since: Some(0),
                missed,
                enabled: true,
                prompt: "Check CI".into(),
                ..Default::default()
            })
        };
        let on_time = 3_600_000 + 60_000;
        let asleep = 5 * 3_600_000;
        let at = |t: &Teammate, now, braked, running| {
            wake_in(t, None, Some(0), now, braked, false, running, &utc)
        };
        for missed in [None, Some(tm::Missed::Run)] {
            assert_eq!(
                at(&hourly(missed), on_time, false, false),
                Wake::Run("every")
            );
            assert_eq!(at(&hourly(missed), asleep, false, false), Wake::Run("late"));
        }
        let skip = hourly(Some(tm::Missed::Skip));
        assert_eq!(at(&skip, on_time, false, false), Wake::Run("every"));
        assert_eq!(at(&skip, asleep, false, false), Wake::Missed);
        assert_eq!(at(&skip, asleep, true, false), Wake::Skip, "the brake wins");
        assert_eq!(
            at(&skip, asleep, false, true),
            Wake::Skip,
            "a run still going wins"
        );
        let event = mate(Routine {
            on: Some("ci_failed".into()),
            missed: Some(tm::Missed::Skip),
            enabled: true,
            prompt: "Fix it".into(),
            ..Default::default()
        });
        assert_eq!(
            wake_in(
                &event,
                Some("ci_failed"),
                None,
                asleep,
                false,
                false,
                false,
                &utc
            ),
            Wake::Run("ci_failed")
        );
    }

    #[test]
    fn a_routines_question_is_kept_by_what_it_asks() {
        let ask = serde_json::json!({"questions": [{"question": " Which runtime? "}, {"question": "Which folder?"}]});
        assert_eq!(
            held_label("AskUserQuestion", &ask, "AskUserQuestion"),
            "Which runtime?"
        );
        assert_eq!(
            held_label("request_user_input", &ask, "request_user_input"),
            "Which runtime?"
        );
        assert_eq!(
            held_label(
                "elicitation",
                &serde_json::json!({"message": "Pick a repository"}),
                "elicitation"
            ),
            "Pick a repository"
        );
        let long = serde_json::json!({"questions": [{"question": "x".repeat(300)}]});
        assert_eq!(
            held_label("AskUserQuestion", &long, "").chars().count(),
            200
        );
        assert_eq!(
            held_label("AskUserQuestion", &serde_json::json!({}), "AskUserQuestion"),
            "AskUserQuestion"
        );
        assert_eq!(held_label("Bash", &ask, "Bash: git push"), "Bash: git push");
    }

    #[test]
    fn a_routine_that_only_looks_runs_its_pilot_read_only() {
        use sequence_core::pilots::Permission;
        let mut t = mate(Routine {
            access: Some(tm::Access::Read),
            ..Default::default()
        });
        t.pilot.permission = Some(Permission::FullAutonomy);
        let read = run_mate(&t);
        assert_eq!(read.pilot.permission, Some(Permission::ReadOnly));
        assert_eq!(
            crate::pilot_run_mode(&read),
            sequence_core::approval::Mode::Ask
        );
        // Changed contract: a routine with no access only looks (fail closed); before, it ran with its Pilot's access.
        let mut none = mate(Routine::default());
        none.pilot.permission = Some(Permission::FullAutonomy);
        assert_eq!(run_mate(&none).pilot.permission, Some(Permission::ReadOnly));
        let mut work = mate(Routine {
            access: Some(tm::Access::Work),
            ..Default::default()
        });
        work.pilot.permission = Some(Permission::FullAutonomy);
        assert_eq!(run_mate(&work), work);
    }

    fn live_on() -> (
        Arc<Live>,
        Arc<sequence_core::sync::Mutex<sequence_core::Store>>,
        tempfile::TempDir,
        impl Sized,
    ) {
        live_with(Vec::new())
    }

    fn live_with(
        clis: Vec<sequence_core::detect::DetectedCli>,
    ) -> (
        Arc<Live>,
        Arc<sequence_core::sync::Mutex<sequence_core::Store>>,
        tempfile::TempDir,
        impl Sized,
    ) {
        let (hub, asks) =
            sequence_core::approval::ApprovalHub::new(sequence_core::approval::Mode::Auto);
        let dir = tempfile::Builder::new()
            .prefix("seq-routine-")
            .tempdir()
            .unwrap();
        let store = Arc::new(sequence_core::sync::Mutex::new(
            sequence_core::Store::memory_db().unwrap(),
        ));
        let live = Live::new_in(
            store.clone(),
            hub,
            Arc::new(sequence_core::runs::RunRegistry::default()),
            dir.path().join("socket"),
            dir.path().join("seqd"),
            Arc::new(crate::NoEvents),
            dir.path().join("data"),
            dir.path().join("home"),
            Box::new(move || clis.clone()),
        );
        (live, store, dir, asks)
    }

    fn hourly(access: tm::Access) -> Teammate {
        mate(Routine {
            every_minutes: Some(60),
            enabled: true,
            prompt: "Check CI".into(),
            access: Some(access),
            ..Default::default()
        })
    }

    #[tokio::test]
    async fn scheduled_routines_start_a_child_only_in_an_allowed_local_sandbox() {
        let bin = tempfile::tempdir().unwrap();
        let cli = sequence_core::detect::DetectedCli {
            kind: "claude".into(),
            name: "Claude".into(),
            path: crate::live::fake_with_env(bin.path(), "fake-claude", &[]),
        };
        let key = "ab".repeat(32);
        let device = format!("device:{key}");
        for (place, allowed, refusal) in [
            ("local", "juniper", None),
            ("Workshop", "juniper", None),
            ("auto", "juniper", None),
            ("auto", "other", Some("is not allowed")),
            ("Cloud", "juniper", Some("another computer")),
            (&device, "juniper", Some("another computer")),
            ("gone", "juniper", Some("gone, which is not connected")),
            ("local", "other", Some("is not allowed")),
        ] {
            let (live, store, _dir, _asks) = live_with(vec![cli.clone()]);
            let mut t = hourly(tm::Access::Work);
            t.routine.as_mut().unwrap().since = Some(0);
            t.pilot.sandbox = Some(place.into());
            {
                let s = store.lock().unwrap();
                s.record_known_device(&key, "Desk").unwrap();
                s.sandbox_add(&serde_json::json!({"name": "Workshop"}))
                    .unwrap();
                s.sandbox_add(&serde_json::json!({"name": "Cloud", "kind": "cloud"}))
                    .unwrap();
                s.put_teammate(&t).unwrap();
                s.sandbox_set(&serde_json::json!({"id": "local", "allowed": [allowed]}))
                    .unwrap();
            }
            let parent = home(&live, &t, None).unwrap();
            tick(&live, None);
            let s = store.lock().unwrap();
            let runs = s.routine_runs(Some(&t.id), 5).unwrap();
            assert_eq!(runs.len(), 1, "{place}: {runs:?}");
            let run = &runs[0];
            let children = s.child_threads(parent).unwrap();
            if let Some(reason) = refusal {
                assert!(children.is_empty(), "{place}: {run:?}");
                assert_eq!(run.thread_id, None);
                assert_eq!(run.status, "failed");
                assert!(run.note.contains(reason), "{place}: {run:?}");
                assert!(run.ended_at.is_some());
            } else {
                assert_eq!(children.len(), 1, "{place}: {run:?}");
                assert_eq!(run.thread_id, Some(children[0].id));
            }
        }
    }

    #[test]
    fn a_start_reads_the_routine_again_and_claims_it_under_one_lock() {
        let (live, store, _dir, _asks) = live_on();
        let t = hourly(tm::Access::Work);
        let mut off = t.clone();
        off.routine.as_mut().unwrap().enabled = false;
        store.lock().unwrap().put_teammate(&off).unwrap();
        let e = run_with(&live, &t, "every", Ask::Now).unwrap_err();
        assert!(e.contains("is off"), "{e}");
        assert!(store
            .lock()
            .unwrap()
            .routine_runs(Some(&t.id), 5)
            .unwrap()
            .is_empty());
        store.lock().unwrap().put_teammate(&t).unwrap();
        {
            let s = store.lock().unwrap();
            let waiting = s.begin_routine_run(&t.id, "every", "running", "").unwrap();
            let thread = s.create_thread("Routine", "claude", None).unwrap();
            s.set_routine_thread(waiting, thread).unwrap();
            s.set_thread_status(thread, sequence_core::store::ThreadStatus::Waiting, 1)
                .unwrap();
            s.begin_routine_run(&t.id, "every", "skipped", "Skipped")
                .unwrap();
        }
        for why in ["every", "manual", "late"] {
            let e = run_with(&live, &t, why, Ask::Now).unwrap_err();
            assert!(e.contains("already running"), "{why}: {e}");
        }
        assert_eq!(
            store
                .lock()
                .unwrap()
                .routine_runs(Some(&t.id), 5)
                .unwrap()
                .len(),
            2
        );
    }

    #[test]
    fn a_routine_sent_to_another_computer_is_recorded_before_it_is_sent() {
        let (live, store, _dir, _asks) = live_on();
        let mut t = hourly(tm::Access::Work);
        t.device = Some(tm::Device {
            key: "a".repeat(64),
            name: "Desk".into(),
        });
        store.lock().unwrap().put_teammate(&t).unwrap();
        let _ = run_with(&live, &t, "every", Ask::Now);
        let s = store.lock().unwrap();
        let runs = s.routine_runs(Some(&t.id), 5).unwrap();
        assert_eq!(runs.len(), 1, "{runs:?}");
        let last = s.last_routine_start(&t.id);
        assert!(!tm::due(t.routine.as_ref().unwrap(), last, now_ms()));
    }

    #[test]
    fn a_routine_works_in_its_own_folder_after_the_folder_changes() {
        let (live, _store, dir, _asks) = live_on();
        let folder = |name: &str| {
            let p = dir.path().join(name);
            std::fs::create_dir_all(&p).unwrap();
            p.to_string_lossy().into_owned()
        };
        let (a_dir, b_dir) = (folder("a"), folder("b"));
        let t = hourly(tm::Access::Work);
        let a = home(&live, &t, Some(&a_dir)).unwrap();
        assert_eq!(home(&live, &t, Some(&a_dir)).unwrap(), a);
        let b = home(&live, &t, Some(&b_dir)).unwrap();
        assert_ne!(a, b);
        let thread = live.store.lock().unwrap().thread(b).unwrap().unwrap();
        assert_eq!(thread.project.as_deref(), Some(b_dir.as_str()));
    }

    #[test]
    fn an_answer_to_an_old_question_starts_nothing_once_the_routine_changed_or_went_off() {
        let (live, store, _dir, _asks) = live_on();
        retry_startup_orphaning(&live);
        let mut t = hourly(tm::Access::Work);
        t.routine = Some(tm::check_routine_at(None, t.routine.as_ref().unwrap(), 0).unwrap());
        let ask = |t: &Teammate| {
            let s = store.lock().unwrap();
            s.put_teammate(t).unwrap();
            let run = s
                .start_routine_run(&t.id, "every", tm::routine_rev(t).as_deref())
                .unwrap();
            let thread = s.create_thread("Routine", "claude", None).unwrap();
            s.set_routine_thread(run, thread).unwrap();
            let id = s
                .put_held(
                    &format!("a{run}"),
                    "r",
                    Some(thread),
                    &t.id,
                    "Bash",
                    "npm test",
                    &serde_json::Value::Null,
                    i64::MAX,
                )
                .unwrap();
            s.orphan_held().unwrap();
            id
        };
        let first = ask(&t);
        let mut edited = t.clone();
        edited.routine = Some(
            tm::check_routine_at(
                t.routine.as_ref(),
                &Routine {
                    prompt: "Check CI and fix it".into(),
                    ..t.routine.clone().unwrap()
                },
                now_ms() + 60_000,
            )
            .unwrap(),
        );
        store.lock().unwrap().put_teammate(&edited).unwrap();
        let e = answer(&live, first, true).unwrap_err();
        assert!(e.contains("changed after it asked"), "{e}");
        let mut off = edited.clone();
        off.routine.as_mut().unwrap().enabled = false;
        let second = ask(&off);
        let e = answer(&live, second, true).unwrap_err();
        assert!(e.contains("is off"), "{e}");
        store.lock().unwrap().put_teammate(&edited).unwrap();
        let key = format!("{}{:020}", tm::RESUME_INTENT_PREFIX, 999);
        store
            .lock()
            .unwrap()
            .set_kv(
                &key,
                &serde_json::json!({ "teammate": t.id, "rev": "an earlier version" }).to_string(),
            )
            .unwrap();
        let e = run_with(&live, &edited, "resume", Ask::Resume(&key)).unwrap_err();
        assert!(e.contains("changed after it asked"), "{e}");
        let s = store.lock().unwrap();
        assert!(s.resume_intents().unwrap().is_empty(), "dropped, not kept");
        assert!(s
            .routine_runs(Some(&t.id), 10)
            .unwrap()
            .iter()
            .all(|r| r.trigger != "resume"));
    }

    #[test]
    fn a_yes_cannot_answer_a_question_that_asks_for_a_choice() {
        let (live, store, _dir, _asks) = live_on();
        retry_startup_orphaning(&live);
        let choice = serde_json::json!({ "questions": [{
            "question": "Which runtime should the brief assume?",
            "options": [{ "label": "Node" }, { "label": "Bun" }]
        }] });
        let id = store
            .lock()
            .unwrap()
            .put_held(
                "a1",
                "r1",
                None,
                "juniper",
                "AskUserQuestion",
                "Which runtime?",
                &choice,
                i64::MAX,
            )
            .unwrap();
        assert_eq!(answer(&live, id, true).unwrap_err(), tm::ANSWER_IN_THREAD);
        assert_eq!(
            store.lock().unwrap().held(id).unwrap().unwrap().state,
            "pending"
        );
    }

    /// A pass plans to start a routine; then a Run now starts and ends, or the routine is switched to wake only on an
    /// event, before the pass claims it. The planned start starts nothing: the slot is not run twice, or run as it was.
    #[test]
    fn a_planned_start_starts_nothing_once_a_run_or_an_edit_came_between() {
        let (_live, store, _dir, _asks) = live_on();
        let t = hourly(tm::Access::Work);
        store.lock().unwrap().put_teammate(&t).unwrap();
        let plan = |t: &Teammate| Plan {
            rev: tm::routine_rev(t),
            last: store.lock().unwrap().last_routine_start(&t.id),
        };
        let p = plan(&t);
        {
            let s = store.lock().unwrap();
            let (_, _, run) = claim(&s, &crate::NoEvents, &t.id, "manual", &Ask::Now)
                .unwrap()
                .unwrap();
            s.end_routine_run(run, "done", "").unwrap();
            let planned = claim(&s, &crate::NoEvents, &t.id, "every", &Ask::Planned(p)).unwrap();
            assert!(planned.is_none(), "a run came between");
        }
        let p = plan(&t);
        let mut event = t.clone();
        let r = event.routine.as_mut().unwrap();
        r.every_minutes = None;
        r.on = Some("app_start".into());
        store.lock().unwrap().put_teammate(&event).unwrap();
        let s = store.lock().unwrap();
        let planned = claim(&s, &crate::NoEvents, &t.id, "every", &Ask::Planned(p)).unwrap();
        assert!(planned.is_none(), "its trigger changed");
        drop(s);
        let p = plan(&event);
        let s = store.lock().unwrap();
        assert!(
            claim(&s, &crate::NoEvents, &t.id, "app_start", &Ask::Planned(p))
                .unwrap()
                .is_some(),
            "a plan that still holds starts it"
        );
        assert_eq!(s.routine_runs(Some(&t.id), 10).unwrap().len(), 2);
    }

    /// A routine edited on another computer before its run started, and synced in after the run asked, has changed all
    /// the same: an answer to that question starts nothing. Unchanged, the answer starts it again.
    #[test]
    fn an_edit_synced_in_after_a_question_stops_its_answer_whenever_it_was_made() {
        let (live, store, _dir, _asks) = live_on();
        retry_startup_orphaning(&live);
        let ask = |t: &Teammate| {
            let s = store.lock().unwrap();
            s.put_teammate(t).unwrap();
            let (_, _, run) = claim(&s, &crate::NoEvents, &t.id, "every", &Ask::Now)
                .unwrap()
                .unwrap();
            let thread = s.create_thread("Routine", "claude", None).unwrap();
            s.set_routine_thread(run, thread).unwrap();
            let id = s
                .put_held(
                    &format!("a{run}"),
                    "r",
                    Some(thread),
                    &t.id,
                    "Bash",
                    "npm test",
                    &serde_json::Value::Null,
                    i64::MAX,
                )
                .unwrap();
            s.orphan_held().unwrap();
            id
        };
        let mut t = hourly(tm::Access::Work);
        t.routine = Some(tm::check_routine_at(None, t.routine.as_ref().unwrap(), 0).unwrap());
        let asked = ask(&t);
        let mut synced = t.clone();
        synced.routine = Some(
            tm::check_routine_at(
                t.routine.as_ref(),
                &Routine {
                    prompt: "Check CI and deploy".into(),
                    ..t.routine.clone().unwrap()
                },
                1,
            )
            .unwrap(),
        );
        store.lock().unwrap().put_teammate(&synced).unwrap();
        let e = answer(&live, asked, true).unwrap_err();
        assert!(e.contains("changed after it asked"), "{e}");
        let again = ask(&synced);
        if let Err(e) = answer(&live, again, true) {
            assert!(!e.contains("changed after it asked"), "unchanged: {e}");
        }
        let runs = store.lock().unwrap().routine_runs(Some(&t.id), 10).unwrap();
        assert!(runs.iter().any(|r| r.trigger == "resume"), "{runs:?}");
    }

    /// A Read only Pilot's routine only looks whatever access it was saved with, so it is never sent to the computer its
    /// Pilot works on (the wire cannot carry a read-only seat), and nothing is recorded.
    #[test]
    fn a_read_only_pilots_routine_is_not_sent_to_another_computer() {
        let (live, store, _dir, _asks) = live_on();
        let mut t = hourly(tm::Access::Work);
        t.pilot.permission = Some(sequence_core::pilots::Permission::ReadOnly);
        t.device = Some(tm::Device {
            key: "a".repeat(64),
            name: "Desk".into(),
        });
        store.lock().unwrap().put_teammate(&t).unwrap();
        let e = run_with(&live, &t, "manual", Ask::Now).unwrap_err();
        assert_eq!(e, READ_ONLY_HERE);
        assert!(store
            .lock()
            .unwrap()
            .routine_runs(Some(&t.id), 5)
            .unwrap()
            .is_empty());
    }

    /// A routine the router sends to another computer goes as its own Pilot, with that Pilot's restrictions: one with
    /// custom approval words, which the wire cannot carry, is refused before anything is sent.
    #[test]
    fn a_routine_the_router_sends_elsewhere_keeps_its_pilots_restrictions() {
        let (live, store, _dir, _asks) = live_on();
        let key = "b".repeat(64);
        let desk: Teammate = serde_json::from_value(serde_json::json!({
            "id": "desk", "name": "Desk", "agent": "claude", "device": { "key": key, "name": "Desk" }
        }))
        .unwrap();
        let mut t = hourly(tm::Access::Work);
        t.pilot.permission = Some(sequence_core::pilots::Permission::AskFirst);
        t.pilot.ask_before = vec!["git push".into()];
        let parent = {
            let s = store.lock().unwrap();
            s.put_teammate(&desk).unwrap();
            s.put_teammate(&t).unwrap();
            s.create_thread("Home", "claude", None).unwrap()
        };
        let before = store.lock().unwrap().threads().unwrap().len();
        let e = on_computer(&live, parent, &run_mate(&t), &key, "Check CI").unwrap_err();
        assert!(e.contains("restrictions require a local run"), "{e}");
        assert_eq!(
            store.lock().unwrap().threads().unwrap().len(),
            before,
            "nothing was sent"
        );
    }

    #[test]
    fn a_slot_skipped_after_sleep_is_recorded_as_late_and_missed() {
        let (live, store, _dir, _asks) = live_on();
        let mut t = hourly(tm::Access::Work);
        let r = t.routine.as_mut().unwrap();
        r.since = Some(0);
        r.missed = Some(tm::Missed::Skip);
        store.lock().unwrap().put_teammate(&t).unwrap();
        tick(&live, None);
        let runs = store.lock().unwrap().routine_runs(Some(&t.id), 5).unwrap();
        assert_eq!(runs.len(), 1, "{runs:?}");
        assert_eq!(
            (runs[0].trigger.as_str(), runs[0].status.as_str()),
            ("late", "missed")
        );
    }
    #[test]
    fn a_pilot_assigned_to_a_device_keeps_its_approval_words() {
        let (live, store, _dir, _asks) = live_on();
        let mut t = hourly(tm::Access::Work);
        t.device = Some(tm::Device {
            key: "b".repeat(64),
            name: String::new(),
        });
        t.pilot.permission = Some(sequence_core::pilots::Permission::AskFirst);
        t.pilot.ask_before = vec!["push".into()];
        store.lock().unwrap().put_teammate(&t).unwrap();
        // Run now is local-only. Exercise the remote approval guard through a scheduled start.
        assert_eq!(
            run_with(&live, &t, "manual", Ask::Now).unwrap_err(),
            "Run now requires a local Pilot."
        );
        let plan = Plan {
            rev: tm::routine_rev(&t),
            last: store.lock().unwrap().last_routine_start(&t.id),
        };
        let error = run_with(&live, &t, "every", Ask::Planned(plan)).unwrap_err();
        assert!(
            error.contains("restrictions require a local run"),
            "{error}"
        );
        let runs = store.lock().unwrap().routine_runs(Some(&t.id), 1).unwrap();
        assert_eq!(runs[0].status, "failed");
        assert_eq!(runs[0].note, error);
        assert_eq!(runs[0].thread_id, None);
    }
    #[test]
    fn a_remote_routine_that_only_looks_records_one_failed_attempt() {
        for access in [tm::Access::Read, tm::Access::Work] {
            let (live, store, _dir, _asks) = live_on();
            let mut t = hourly(access);
            t.routine.as_mut().unwrap().since = Some(0);
            t.device = Some(tm::Device {
                key: "a".repeat(64),
                name: String::new(),
            });
            if access == tm::Access::Work {
                t.pilot.permission = Some(sequence_core::pilots::Permission::ReadOnly);
            }
            store.lock().unwrap().put_teammate(&t).unwrap();
            tick(&live, None);
            tick(&live, None);
            let s = store.lock().unwrap();
            let runs = s.routine_runs(Some(&t.id), 5).unwrap();
            assert_eq!(runs.len(), 1);
            assert_eq!(runs[0].status, "failed");
            assert_eq!(runs[0].note, READ_ONLY_HERE);
            assert!(runs[0].ended_at.is_some());
            assert!(!s.routine_running(&t.id));
        }
    }
    #[test]
    fn a_missed_slot_rechecks_the_plan_before_recording_it() {
        let (live, store, _dir, _asks) = live_on();
        let mut t = hourly(tm::Access::Read);
        t.routine.as_mut().unwrap().missed = Some(tm::Missed::Skip);
        let apply = |current: &Teammate| {
            store.lock().unwrap().put_teammate(current).unwrap();
            apply_wake(&live, &t, Wake::Missed, None, None);
            store.lock().unwrap().routine_runs(Some(&t.id), 10).unwrap()
        };
        let mut off = t.clone();
        off.routine.as_mut().unwrap().enabled = false;
        assert!(apply(&off).is_empty());
        let mut edited = t.clone();
        edited.routine.as_mut().unwrap().prompt = "Different job".into();
        assert!(apply(&edited).is_empty());
        let mut catch_up = t.clone();
        catch_up.routine.as_mut().unwrap().missed = None;
        assert!(apply(&catch_up).is_empty());
        assert_eq!(apply(&t)[0].status, "missed");
        assert_eq!(apply(&t).len(), 1);
    }
    #[test]
    fn a_live_question_rechecks_access_before_allowing() {
        let (live, store, _dir, _asks) = live_on();
        retry_startup_orphaning(&live);
        let mut t = hourly(tm::Access::Work);
        let id = {
            let s = store.lock().unwrap();
            s.put_teammate(&t).unwrap();
            let (_, _, run) = claim(&s, &crate::NoEvents, &t.id, "every", &Ask::Now)
                .unwrap()
                .unwrap();
            let thread = s.create_thread("Routine", "claude", None).unwrap();
            s.set_routine_thread(run, thread).unwrap();
            s.put_held(
                "a1",
                "r",
                Some(thread),
                &t.id,
                "Bash",
                "npm test",
                &serde_json::Value::Null,
                i64::MAX,
            )
            .unwrap()
        };
        t.routine.as_mut().unwrap().access = Some(tm::Access::Read);
        store.lock().unwrap().put_teammate(&t).unwrap();
        assert!(answer(&live, id, true)
            .unwrap_err()
            .contains("changed after it asked"));
        t.routine.as_mut().unwrap().enabled = false;
        store.lock().unwrap().put_teammate(&t).unwrap();
        assert!(answer(&live, id, true).unwrap_err().contains("is off"));
        assert_eq!(
            store.lock().unwrap().held(id).unwrap().unwrap().state,
            "pending"
        );
    }
}
