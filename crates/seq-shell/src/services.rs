//! The work the app does in the background while it is open, started the same way by both shells once the Api is set
//! on the run engine: teammate routines, the idle archive and memory dreams, the automation scheduler (it holds
//! `automation-scheduler.lock` in the store folder) and the CLI update check. Each waits on an event or a timer of 30 s
//! or more.
use crate::live::Live;
use std::path::Path;
use std::sync::Arc;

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
        async move {
            let mut every = tokio::time::interval(std::time::Duration::from_secs(30));
            loop {
                every.tick().await;
                if let Some(api) = live.api() {
                    let _ = api.resume_due(crate::routines::now_ms()).await;
                }
            }
        }
    });
    crate::routines::start_automations(live, &store_dir.join("automation-scheduler.lock"));
}

/// What [`start`] wires before it starts any background work: a limit a connector's call meets is kept in the store
/// from now on, whatever has been read.
pub(crate) fn wire(live: &Live) {
    crate::connectors::start(&live.store, &live.events);
}
