//! The work the app does in the background while it is open, started the same way by both shells once the Api is set
//! on the run engine: teammate routines, the idle archive and memory dreams, the automation scheduler (it holds
//! `automation-scheduler.lock` in the store folder) and the CLI update check. Each waits on an event or a timer of 30 s
//! or more.
use crate::live::Live;
use std::path::Path;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;
use tokio::sync::watch;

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
        let next = live
            .store
            .lock()
            .ok()
            .and_then(|s| s.next_resume_at().ok().flatten());
        if let Some(at) = next {
            let wait = std::time::Duration::from_millis(
                at.saturating_sub(crate::routines::now_ms())
                    .clamp(1, 30_000) as u64,
            );
            tokio::select! {
                _ = &mut notified => {}
                _ = tokio::time::sleep(wait) => {}
                changed = stop.changed() => {
                    if changed.is_err() || *stop.borrow() {
                        return;
                    }
                }
            }
        } else {
            tokio::select! {
                _ = &mut notified => {}
                changed = stop.changed() => {
                    if changed.is_err() || *stop.borrow() {
                        return;
                    }
                }
            }
        }
    }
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
        let (p_resume, p_pr, p_ev, p_auto, p_mate, p_arch) = (
            Arc::new(AtomicU64::new(0)),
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
            p_ev.load(Ordering::SeqCst),
            p_auto.load(Ordering::SeqCst),
            p_mate.load(Ordering::SeqCst),
            p_arch.load(Ordering::SeqCst),
        );
        assert_eq!(base, (1, 1, 1, 1, 1, 1), "each loop runs once at startup");

        // Advance ten idle minutes.
        for _ in 0..20 {
            tokio::time::advance(Duration::from_secs(30)).await;
            for _ in 0..4 {
                tokio::task::yield_now().await;
            }
        }
        let after = (
            p_resume.load(Ordering::SeqCst) - base.0,
            p_pr.load(Ordering::SeqCst) - base.1,
            p_ev.load(Ordering::SeqCst) - base.2,
            p_auto.load(Ordering::SeqCst) - base.3,
            p_mate.load(Ordering::SeqCst) - base.4,
            p_arch.load(Ordering::SeqCst) - base.5,
        );
        assert_eq!(
            after,
            (0, 0, 0, 0, 0, 0),
            "idle service wakeups over 10 min (resume, pr, events, auto, mate, archive): {after:?}"
        );

        // Control: real wake signals wake every parked loop immediately.
        live.resume_wake.notify_one();
        live.pr_wake.notify_one();
        live.events_wake.notify_one();
        live.automations_wake.notify_one();
        live.teammates_wake.notify_one();
        live.idle_archive_wake.notify_one();
        for _ in 0..8 {
            tokio::task::yield_now().await;
        }
        let woken = (
            p_resume.load(Ordering::SeqCst) - base.0,
            p_pr.load(Ordering::SeqCst) - base.1,
            p_ev.load(Ordering::SeqCst) - base.2,
            p_auto.load(Ordering::SeqCst) - base.3,
            p_mate.load(Ordering::SeqCst) - base.4,
            p_arch.load(Ordering::SeqCst) - base.5,
        );
        let _ = stop_tx.send(true);
        let _ = tokio::join!(t1, t2, t3, t4, t5, t6);
        assert_eq!(
            woken,
            (1, 1, 1, 1, 1, 1),
            "each parked loop must wake immediately on its signal: {woken:?}"
        );
    }
}
