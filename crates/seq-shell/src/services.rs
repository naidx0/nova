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
        let (_stop_tx, stop_rx) = watch::channel(false);
        async move {
            let _keep = _stop_tx;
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
    let mut every = tokio::time::interval(std::time::Duration::from_secs(30));
    loop {
        tokio::select! {
            _ = every.tick() => {
                passes.fetch_add(1, Ordering::SeqCst);
                if let Some(api) = live.api() {
                    let _ = api.resume_due(crate::routines::now_ms()).await;
                }
            }
            changed = stop.changed() => {
                if changed.is_err() || *stop.borrow() {
                    return;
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

        // Let startup passes settle (including teammates' 20 s startup delay).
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
        let _ = stop_tx.send(true);
        let _ = tokio::join!(t1, t2, t3, t4, t5, t6);
        assert_eq!(
            after,
            (0, 0, 0, 0, 0, 0),
            "idle service wakeups over 10 min (resume, pr, events, auto, mate, archive): {after:?}"
        );
    }
}
