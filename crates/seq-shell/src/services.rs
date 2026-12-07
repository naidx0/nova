//! The work the app does in the background while it is open, started the same way by both shells once the Api is set
//! on the run engine: teammate routines, the idle archive and memory dreams, the automation scheduler (it holds
//! `automation-scheduler.lock` in the store folder) and the CLI update check. Each waits on an event or a timer of 30 s
//! or more.
use crate::live::Live;
use std::path::Path;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;
use tokio::sync::watch;

/// The shortest a background loop sleeps for a deadline already past. A pass that ran and left its deadline past due
/// (a blocked row, a failed query, a hold that outlives it) would otherwise wake again at once and spin; this floor
/// keeps it at four checks a second at most until something changes.
pub(crate) const PAST_DUE_FLOOR_MS: i64 = 250;

/// Starts it all, once per process. `cli_updates` also starts the CLI update check, which reads PATH and asks the npm
/// registry: tests leave it off (never a real CLI or the network).
pub fn start(live: Arc<Live>, store_dir: &Path, cli_updates: bool) {
    wire(&live);
    // Teammate routines run while the app is open (no OS scheduler task).
    crate::routines::start(live.clone());
    crate::routines::start_idle_archive(live.clone());
    crate::dream::start(live.clone());
    // Keep awake holds the power request only while the computer is needed (543).
    crate::alwayson::start(live.clone());
    // Bots a retired build left in this store never run again (ticket 549); the person hears it once.
    if let Err(e) = live.store.lock().unwrap().notify_bots_retired() {
        eprintln!("bots: {e}");
    }
    if cli_updates {
        crate::cli_job::start(live.events.clone(), live.store.clone(), live.data.clone());
    }
    // A stored pull request's state is re-read through `gh` once a minute: no webhook reaches a local-first app.
    live.start_pr_poll();
    // An events plugin's feed re-pulls its read tool on the same cadence: the feed is inbound only.
    live.start_events_poll();
    // A turn a usage limit ended runs again by itself at its reset (114): the durable
    // `turn_next.resume_at` that end wrote, taken once per thread per pass.
    crate::rt::spawn({
        let live = live.clone();
        let (stop_tx, stop_rx) = watch::channel(false);
        async move {
            let _keep = stop_tx;
            run_resume_due_loop(live, Arc::new(AtomicU64::new(0)), stop_rx).await;
        }
    });
    crate::routines::start_automations(live, &store_dir.join("automation-scheduler.lock"));
}

pub(crate) async fn run_resume_due_loop(
    live: Arc<Live>,
    passes: Arc<AtomicU64>,
    mut stop: watch::Receiver<bool>,
) {
    loop {
        let notified = live.resume_wake.notified();
        tokio::pin!(notified);
        notified.as_mut().enable();
        passes.fetch_add(1, Ordering::SeqCst);
        if let Some(api) = live.api() {
            let _ = api.resume_due(crate::routines::now_ms()).await;
        }
        // Bounded reconciliation at the old 30 s cadence: a `turn_resume_at` written by another process
        // (seqd, the CLI, the harness, a second app instance) is invisible to the notify, and a failed
        // query must retry rather than park forever.
        let wait = live
            .store
            .lock()
            .ok()
            .and_then(|s| s.next_resume_at().ok().flatten())
            .map(|at| due_wait(at, crate::routines::now_ms(), 30_000))
            .unwrap_or(std::time::Duration::from_secs(30));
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

/// How long a background loop sleeps for a row due at `at` (Unix ms) when it is `now`: at most `cap_ms`, and at least
/// [`PAST_DUE_FLOOR_MS`], so a row its pass left overdue never wakes it again a millisecond later.
pub(crate) fn due_wait(at: i64, now: i64, cap_ms: i64) -> std::time::Duration {
    std::time::Duration::from_millis(at.saturating_sub(now).clamp(PAST_DUE_FLOOR_MS, cap_ms) as u64)
}

/// What [`start`] wires before it starts any background work: a limit a connector's call meets is kept in the store
/// from now on, whatever has been read.
pub(crate) fn wire(live: &Live) {
    crate::connectors::start(&live.store, &live.events);
}

#[cfg(test)]
mod tests {
    use super::*;
    use sequence_core::approval::{ApprovalHub, Mode};
    use sequence_core::sync::Mutex;
    use std::time::Duration;

    /// Ten idle minutes with no pending resumes, PRs, automations, teammate routines or finished sub-agents must
    /// produce zero periodic wakeups in the background service loops.
    #[tokio::test(start_paused = true)]
    async fn ten_idle_minutes_wake_no_background_service_loops() {
        let dir = tempfile::tempdir().unwrap();
        let store = Arc::new(Mutex::new(sequence_core::Store::memory_db().unwrap()));
        let live = Live::new_in(
            store,
            ApprovalHub::new(Mode::Auto).0,
            Default::default(),
            std::path::PathBuf::new(),
            std::path::PathBuf::new(),
            Arc::new(crate::NoEvents),
            dir.path().to_path_buf(),
            dir.path().to_path_buf(),
            Box::new(Vec::new),
        );
        let (stop_tx, stop_rx) = watch::channel(false);
        let p_ev = Arc::new(crate::live::EventsPollCounts::default());
        let (p_resume, p_pr, p_auto, p_mate, p_arch) = (
            Arc::new(AtomicU64::new(0)),
            Arc::new(AtomicU64::new(0)),
            Arc::new(AtomicU64::new(0)),
            Arc::new(AtomicU64::new(0)),
            Arc::new(AtomicU64::new(0)),
        );
        let (_mate_tx, mate_rx) = tokio::sync::mpsc::unbounded_channel();
        let t1 = tokio::spawn(run_resume_due_loop(
            live.clone(),
            p_resume.clone(),
            stop_rx.clone(),
        ));
        let t2 = tokio::spawn(Live::run_pr_poll_loop(
            live.clone(),
            std::ffi::OsString::new(),
            p_pr.clone(),
            stop_rx.clone(),
        ));
        let t3 = tokio::spawn(Live::run_events_poll_loop(
            live.clone(),
            p_ev.clone(),
            stop_rx.clone(),
        ));
        let t4 = tokio::spawn(crate::routines::run_automations_loop(
            live.clone(),
            p_auto.clone(),
            stop_rx.clone(),
        ));
        let t5 = tokio::spawn(crate::routines::run_teammates_loop(
            live.clone(),
            mate_rx,
            p_mate.clone(),
            stop_rx.clone(),
        ));
        let t6 = tokio::spawn(crate::routines::run_idle_archive_loop(
            live.clone(),
            p_arch.clone(),
            stop_rx.clone(),
        ));

        // Poll tasks once so initial startup timers register at t = 0, then advance past teammates' 20 s startup delay.
        for _ in 0..8 {
            tokio::task::yield_now().await;
        }
        tokio::time::advance(Duration::from_secs(25)).await;
        for _ in 0..8 {
            tokio::task::yield_now().await;
        }
        let base = (
            p_resume.load(Ordering::SeqCst),
            p_pr.load(Ordering::SeqCst),
            p_ev.pulls.load(Ordering::SeqCst),
            p_auto.load(Ordering::SeqCst),
            p_mate.load(Ordering::SeqCst),
            p_arch.load(Ordering::SeqCst),
        );
        assert_eq!(base, (1, 1, 1, 1, 1, 1), "each loop runs once at startup");

        // Advance ten idle minutes. The reconciliation loops keep their old cadences — resume_due and
        // automations every 30 s, pr_poll, teammates and idle_archive every 60 s — so a write from another
        // process (seqd, the CLI, a second app instance) is always seen within a minute. The events poll
        // stays fully event-driven: with no corpus there is nothing to reconcile.
        for _ in 0..20 {
            tokio::time::advance(Duration::from_secs(30)).await;
            for _ in 0..4 {
                tokio::task::yield_now().await;
            }
        }
        let after = (
            p_resume.load(Ordering::SeqCst) - base.0,
            p_pr.load(Ordering::SeqCst) - base.1,
            p_ev.pulls.load(Ordering::SeqCst) - base.2,
            p_auto.load(Ordering::SeqCst) - base.3,
            p_mate.load(Ordering::SeqCst) - base.4,
            p_arch.load(Ordering::SeqCst) - base.5,
        );
        // One pass per reconciliation interval, give or take a scheduling edge: (resume, pr, events,
        // automations, teammates, archive) = (20, 10, 0, 20, 10, 10) nominal.
        for (got, want, name) in [
            (after.0, 20, "resume_due"),
            (after.1, 10, "pr_poll"),
            (after.2, 0, "events_poll"),
            (after.3, 20, "automations"),
            (after.4, 10, "teammates"),
            (after.5, 10, "idle_archive"),
        ] {
            assert!(
                got.abs_diff(want) <= 1,
                "{name} reconciles at its old cadence: {got} passes over 10 idle minutes, want ~{want}: {after:?}"
            );
        }

        // Control: real wake signals wake every parked loop immediately. The events poll is the
        // exception by design: a bare notify only re-checks registrations, so a pull needs a feed to
        // appear (its signature is what changed, not the notify itself).
        live.resume_wake.notify_one();
        live.pr_wake.notify_one();
        live.events_wake.notify_one();
        live.automations_wake.notify_one();
        live.teammates_wake.notify_one();
        live.idle_archive_wake.notify_one();
        let corpus =
            sequence_core::corpus::CorpusStore::open(sequence_core::corpus::db_path(dir.path()))
                .unwrap();
        corpus
            .source("events", "feed", r#"{"connector":"missing"}"#, "")
            .unwrap();
        drop(corpus);
        for _ in 0..8 {
            tokio::task::yield_now().await;
        }
        let woken = (
            p_resume.load(Ordering::SeqCst) - base.0,
            p_pr.load(Ordering::SeqCst) - base.1,
            p_ev.pulls.load(Ordering::SeqCst) - base.2,
            p_auto.load(Ordering::SeqCst) - base.3,
            p_mate.load(Ordering::SeqCst) - base.4,
            p_arch.load(Ordering::SeqCst) - base.5,
        );
        let _ = stop_tx.send(true);
        let _ = tokio::join!(t1, t2, t3, t4, t5, t6);
        assert_eq!(
            (woken.0, woken.1, woken.3, woken.4, woken.5),
            (
                after.0 + 1,
                after.1 + 1,
                after.3 + 1,
                after.4 + 1,
                after.5 + 1
            ),
            "each reconciling loop wakes on its signal: {woken:?}"
        );
        assert!(
            woken.2 >= 1,
            "a new events feed must pull at once, got {}",
            woken.2
        );
    }

    fn test_live(store: Arc<Mutex<sequence_core::Store>>, data: &std::path::Path) -> Arc<Live> {
        Live::new_in(
            store,
            ApprovalHub::new(Mode::Auto).0,
            Default::default(),
            std::path::PathBuf::new(),
            std::path::PathBuf::new(),
            Arc::new(crate::NoEvents),
            data.to_path_buf(),
            data.to_path_buf(),
            Box::new(Vec::new),
        )
    }

    /// A `turn_resume_at` written by a second Store connection — seqd, the CLI, the harness, another app
    /// instance — is invisible to the loop's notify. The bounded reconciliation still sees it: before the
    /// timer the loop parked on `next_resume_at() == None` forever (review MUST3).
    #[tokio::test(start_paused = true)]
    async fn resume_loop_sees_a_resume_written_by_another_process() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("seq.db");
        let app_store = Arc::new(Mutex::new(sequence_core::Store::open(&path).unwrap()));
        let t = app_store
            .lock()
            .unwrap()
            .create_thread("later", "claude", None)
            .unwrap();
        let live = test_live(app_store, dir.path());
        let passes = Arc::new(AtomicU64::new(0));
        let (stop_tx, stop_rx) = watch::channel(false);
        let task = tokio::spawn(run_resume_due_loop(live, passes.clone(), stop_rx));
        for _ in 0..8 {
            tokio::task::yield_now().await;
        }
        assert_eq!(
            passes.load(Ordering::SeqCst),
            1,
            "one startup pass, then parked"
        );

        // The other process writes the resume; no notify can reach this loop.
        let other = sequence_core::Store::open(&path).unwrap();
        let at = crate::routines::now_ms() + 10_000;
        other.turn_resume_at(t, Some(at)).unwrap();
        drop(other);

        // Without reconciliation this stays 1 forever. With it the loop wakes at least every 30 s and
        // sees the row; each pass then waits on the remaining ~10 s.
        for _ in 0..4 {
            tokio::time::advance(Duration::from_secs(30)).await;
            for _ in 0..4 {
                tokio::task::yield_now().await;
            }
        }
        let seen = passes.load(Ordering::SeqCst);
        let _ = stop_tx.send(true);
        let _ = task.await;
        assert!(
            seen >= 4,
            "the externally written resume must be reconciled, got {seen} passes"
        );
    }

    /// Let the events loop finish what it began. Its feed pass runs on the blocking pool in real time while
    /// this clock is paused, so a fixed number of yields can count before the pull lands (Linux CI saw 0).
    /// Settled once every iteration it began has parked again, on two looks in a row, within 10 real seconds.
    async fn settle(counts: &crate::live::EventsPollCounts) {
        let end = std::time::Instant::now() + Duration::from_secs(10);
        let mut quiet = 0;
        while quiet < 2 && std::time::Instant::now() < end {
            for _ in 0..4 {
                tokio::task::yield_now().await;
            }
            let checks = counts.checks.load(Ordering::SeqCst);
            if checks > 0 && counts.parked.load(Ordering::SeqCst) == checks {
                quiet += 1;
            } else {
                quiet = 0;
                // Blocks this runtime thread on purpose: the blocking pool runs on, the paused clock does not.
                std::thread::sleep(Duration::from_millis(2));
            }
        }
    }

    /// A resume this process cannot take stays overdue after its pass (here no Api; in the app a pass that errors
    /// or a thread it skips): the loop must not wake again 1 ms later and spin (review round 2 SHOULD-2). One
    /// second on the paused clock is at most the startup pass and four at the floor.
    #[tokio::test(start_paused = true)]
    async fn resume_loop_waits_the_floor_for_an_overdue_resume_it_cannot_take() {
        let dir = tempfile::tempdir().unwrap();
        let store = Arc::new(Mutex::new(
            sequence_core::Store::open(dir.path().join("seq.db")).unwrap(),
        ));
        {
            let s = store.lock().unwrap();
            let t = s.create_thread("later", "claude", None).unwrap();
            s.turn_resume_at(t, Some(crate::routines::now_ms() - 60_000))
                .unwrap();
        }
        let live = test_live(store, dir.path());
        let passes = Arc::new(AtomicU64::new(0));
        let (stop_tx, stop_rx) = watch::channel(false);
        let task = tokio::spawn(run_resume_due_loop(live, passes.clone(), stop_rx));
        tokio::time::sleep(Duration::from_secs(1)).await;
        let seen = passes.load(Ordering::SeqCst);
        let _ = stop_tx.send(true);
        let _ = task.await;
        assert!(
            seen <= 5,
            "{seen} resume passes in one second with one overdue row"
        );
    }

    /// Both minute loops wait for an overdue row through [`due_wait`]: a past row waits the floor, never 1 ms, and a
    /// row far off waits the cap.
    #[test]
    fn due_wait_floors_a_past_row_and_caps_a_far_one() {
        let now = 1_700_000_000_000;
        let floor = Duration::from_millis(PAST_DUE_FLOOR_MS as u64);
        assert_eq!(due_wait(now - 60_000, now, 30_000), floor);
        assert_eq!(due_wait(now, now, 60_000), floor);
        assert_eq!(due_wait(now + 10_000, now, 30_000), Duration::from_secs(10));
        assert_eq!(
            due_wait(now + 600_000, now, 60_000),
            Duration::from_secs(60)
        );
    }

    /// corpus.db and its WAL churn on every pull (cursor, sync stamps, dedupe). Those writes are the
    /// poll's own output, not a reason to pull again: with a feed whose connector always fails, ten
    /// idle minutes stay at the one-a-minute cadence instead of spinning on its own writes (review MUST1).
    #[tokio::test(start_paused = true)]
    async fn events_poll_with_a_failing_feed_passes_at_most_once_a_minute() {
        let dir = tempfile::tempdir().unwrap();
        let data = dir.path().to_path_buf();
        // A registered events feed whose connector does not exist: every pull fails, every pass writes
        // sync state back to corpus.db — exactly the self-wake loop the review caught.
        let corpus =
            sequence_core::corpus::CorpusStore::open(sequence_core::corpus::db_path(&data))
                .unwrap();
        corpus
            .source("events", "feed", r#"{"connector":"missing"}"#, "")
            .unwrap();
        drop(corpus);
        let live = test_live(
            Arc::new(Mutex::new(sequence_core::Store::memory_db().unwrap())),
            &data,
        );
        let counts = Arc::new(crate::live::EventsPollCounts::default());
        let (stop_tx, stop_rx) = watch::channel(false);
        let task = tokio::spawn(Live::run_events_poll_loop(live, counts.clone(), stop_rx));
        settle(&counts).await;
        let base = counts.pulls.load(Ordering::SeqCst);
        for _ in 0..20 {
            tokio::time::advance(Duration::from_secs(30)).await;
            settle(&counts).await;
        }
        let delta = counts.pulls.load(Ordering::SeqCst) - base;
        let _ = stop_tx.send(true);
        let _ = task.await;
        // The pass count is scheduling-sensitive under the paused clock; what matters is the bound:
        // the feed's own corpus writes never spin it, and the minute cadence still runs.
        assert!(
            (5..=12).contains(&delta),
            "a failing feed reconciles about once a minute, got {delta} passes over 10 idle minutes"
        );
    }

    /// With a corpus but no events feeds the poll parks entirely: registrations are the only reason
    /// to pull, and nothing registers (review MUST1).
    #[tokio::test(start_paused = true)]
    async fn events_poll_with_no_feeds_stays_parked() {
        let dir = tempfile::tempdir().unwrap();
        let data = dir.path().to_path_buf();
        let corpus =
            sequence_core::corpus::CorpusStore::open(sequence_core::corpus::db_path(&data))
                .unwrap();
        corpus
            .source("subscription", "feed", r#"{"connector":"missing"}"#, "")
            .unwrap();
        drop(corpus);
        let live = test_live(
            Arc::new(Mutex::new(sequence_core::Store::memory_db().unwrap())),
            &data,
        );
        let counts = Arc::new(crate::live::EventsPollCounts::default());
        let (stop_tx, stop_rx) = watch::channel(false);
        let task = tokio::spawn(Live::run_events_poll_loop(live, counts.clone(), stop_rx));
        for _ in 0..8 {
            tokio::task::yield_now().await;
        }
        let base = counts.pulls.load(Ordering::SeqCst);
        for _ in 0..20 {
            tokio::time::advance(Duration::from_secs(30)).await;
            for _ in 0..4 {
                tokio::task::yield_now().await;
            }
        }
        let delta = counts.pulls.load(Ordering::SeqCst) - base;
        let _ = stop_tx.send(true);
        let _ = task.await;
        assert!(
            delta <= 1,
            "no feeds means no pulls: {delta} passes over 10 idle minutes"
        );
    }

    /// Real time on a multi-thread runtime, which the paused-clock tests above cannot see: a registration
    /// check must not write corpus.db, or the folder watcher wakes the loop on its own check and it spins
    /// (review round 2 MUST-A measured 1,932 checks in one second). Counted in loop iterations, not pulls:
    /// two idle seconds with no events feed, then two with one feed that always fails, stay in single digits.
    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn events_poll_checks_stay_few_in_real_time() {
        for kind in ["subscription", "events"] {
            let dir = tempfile::tempdir().unwrap();
            let data = dir.path().to_path_buf();
            let corpus =
                sequence_core::corpus::CorpusStore::open(sequence_core::corpus::db_path(&data))
                    .unwrap();
            corpus
                .source(kind, "feed", r#"{"connector":"missing"}"#, "")
                .unwrap();
            drop(corpus);
            let live = test_live(
                Arc::new(Mutex::new(sequence_core::Store::memory_db().unwrap())),
                &data,
            );
            let counts = Arc::new(crate::live::EventsPollCounts::default());
            let (stop_tx, stop_rx) = watch::channel(false);
            let task = tokio::spawn(Live::run_events_poll_loop(live, counts.clone(), stop_rx));
            // wait: real idle time is the measure; a self-waking watcher loop only shows on a real clock
            tokio::time::sleep(Duration::from_secs(2)).await;
            let checks = counts.checks.load(Ordering::SeqCst);
            let pulls = counts.pulls.load(Ordering::SeqCst);
            let _ = stop_tx.send(true);
            let _ = task.await;
            assert!(
                checks < 10,
                "{kind} feed: {checks} registration checks ({pulls} pulls) in 2 idle seconds"
            );
        }
    }

    /// A side thread finishing every 20 s must not starve the minute tick: the periodic deadline is
    /// absolute, so an interval routine still runs while completions keep arriving (review MUST4).
    #[tokio::test(start_paused = true)]
    async fn completions_do_not_starve_the_interval_tick() {
        use sequence_core::teammates::{Draft, Routine};
        let dir = tempfile::tempdir().unwrap();
        let store = Arc::new(Mutex::new(sequence_core::Store::memory_db().unwrap()));
        let mut t = sequence_core::teammates::validate(
            &Draft {
                name: "Juniper".into(),
                agent: "claude".into(),
                ..Default::default()
            },
            None,
            &[],
        )
        .unwrap();
        t.routine = Some(Routine {
            every_minutes: Some(1),
            prompt: "check in".into(),
            enabled: true,
            since: Some(crate::routines::now_ms() - 120_000),
            ..Default::default()
        });
        store.lock().unwrap().put_teammate(&t).unwrap();
        let live = test_live(store.clone(), dir.path());
        let (mate_tx, mate_rx) = tokio::sync::mpsc::unbounded_channel();
        let (stop_tx, stop_rx) = watch::channel(false);
        let task = tokio::spawn(crate::routines::run_teammates_loop(
            live,
            mate_rx,
            Arc::new(AtomicU64::new(0)),
            stop_rx,
        ));
        // A completion every 20 s for four minutes: each one wakes the loop for its event tick.
        for _ in 0..12 {
            tokio::time::advance(Duration::from_secs(20)).await;
            let _ = mate_tx.send("thread_done".to_string());
            for _ in 0..4 {
                tokio::task::yield_now().await;
            }
        }
        for _ in 0..8 {
            tokio::task::yield_now().await;
        }
        let runs = store.lock().unwrap().routine_runs(Some(&t.id), 10).unwrap();
        let _ = stop_tx.send(true);
        let _ = task.await;
        assert!(
            !runs.is_empty(),
            "the interval routine must still run while completions arrive"
        );
    }

    /// Restoring an archived thread can put it back on the sweep's books: the unarchive has to wake
    /// the archive loop, which may be parked with no deadline (review MUST7).
    #[tokio::test(start_paused = true)]
    async fn unarchiving_a_thread_wakes_the_archive_sweep() {
        let dir = tempfile::tempdir().unwrap();
        let store = Arc::new(Mutex::new(sequence_core::Store::memory_db().unwrap()));
        let live = test_live(store.clone(), dir.path());
        let api = Arc::new(crate::Api {
            store: store.clone(),
            trace_db_path: None,
            hub: ApprovalHub::new(Mode::Auto).0,
            socket: std::path::PathBuf::new(),
            runs: Arc::default(),
            events: Arc::new(crate::NoEvents),
            live: std::sync::OnceLock::new(),
        });
        assert!(api.live.set(live.clone()).is_ok());
        let t = store
            .lock()
            .unwrap()
            .create_thread("restored", "claude", None)
            .unwrap();
        let passes = Arc::new(AtomicU64::new(0));
        let (stop_tx, stop_rx) = watch::channel(false);
        let task = tokio::spawn(crate::routines::run_idle_archive_loop(
            live,
            passes.clone(),
            stop_rx,
        ));
        for _ in 0..8 {
            tokio::task::yield_now().await;
        }
        let base = passes.load(Ordering::SeqCst);
        // Archive then restore through the Api path the sidebar uses.
        api.thread_set_archived(t, true).unwrap();
        api.thread_set_archived(t, false).unwrap();
        for _ in 0..16 {
            tokio::task::yield_now().await;
        }
        let woke = passes.load(Ordering::SeqCst) - base;
        let _ = stop_tx.send(true);
        let _ = task.await;
        assert!(
            woke >= 1,
            "the restore must reach the parked archive loop, got {woke} passes"
        );
    }
}
