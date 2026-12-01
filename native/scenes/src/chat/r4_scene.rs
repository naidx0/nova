//! 230s (walk r4 lane RA): a sub-thread a Pilot started, open on the back end's own data (a shot run with
//! `SEQUENCE_SHOT_FAKES`): its whole chat, its renamable title and "Working" at its top right. The shot seeds a Pilot,
//! its DM and the sub-thread in the throwaway store before the first frame; without a store the scene shows the sample
//! coding thread.

use std::cell::RefCell;

use gpui::App;
use nova_shell::Route;

/// The scene's id.
pub const SUBTHREAD: &str = "230s";

thread_local! {
    static ROUTE: RefCell<Option<Route>> = const { RefCell::new(None) };
}

/// Seeds the store for scene `id` when it is 230s and a back end is installed.
pub fn prepare(id: &str, cx: &mut App) {
    if id != SUBTHREAD {
        return;
    }
    let Some(api) = nova_data::api(cx) else { return };
    let Ok(made) = api.pilot_create(&nova_data::sequence_core::teammates::Draft { name: "Ada".into(), agent: "claude".into(), ..Default::default() }) else { return };
    let Some(dm) = api.teammate_dm(made.id.clone(), None).ok().and_then(|v| v["thread_id"].as_i64()) else { return };
    let kid = {
        let s = api.store.lock().unwrap();
        let Ok(kid) = s.create_thread("Map the big docs", "claude", Some(dm)) else { return };
        let _ = s.add_message(kid, "user", "text", "Map the big docs of this project and come back with a short graph.");
        let _ = s.add_message(kid, "agent", "text", "The big docs fall in three groups. `AGENTS.md` and `docs/WORKFLOW.md` say how work lands; `docs/CORE-API.md` is the contract the app codes against; the brand book under `docs/brand/` sets the look.\n\nNext I'll read the core API's command list and draw how the groups point at each other.");
        let _ = s.set_status(kid, "running");
        kid
    };
    ROUTE.with(|r| *r.borrow_mut() = Some(Route::Thread(crate::real::thread_key(dm).into(), crate::real::thread_key(kid).into())));
}

/// The route 230s opens: the seeded sub-thread, else the sample coding thread.
pub fn route() -> Route {
    ROUTE.with(|r| r.borrow().clone()).unwrap_or_else(|| Route::Thread("site-launch".into(), crate::pages::surfaces::SAMPLE_THREAD.into()))
}
