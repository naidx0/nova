//! 616w, 616e and 616o: a thread another of the person's computers runs, open here on a back end the shot boots for
//! them (throwaway folders, whatever `SEQUENCE_SHOT_FAKES` says): its reply arriving as that computer's run writes it
//! (616w); the run ended, the reply read from the store the device sync filled (616e); and the link to that computer
//! dropped while it worked (616o, Off): what the run showed stays, and the thread says Studio is off. The shot puts a second computer, Studio, in this computer's circle, copies
//! Studio's thread in as the device sync does, and hands the window the run's events on the bus as the channel to
//! Studio does (`thread://event`); the channel itself is proven in-process (`seq_shell::peers::env` tests). Read as
//! routes alone (no shot), the scenes show the sample thread.

use std::cell::RefCell;

use gpui::App;
use nova_data::serde_json::{json, Value};
use nova_shell::Route;

/// The reply arriving.
pub const WORDS: &str = "616w";
/// The run ended.
pub const ENDED: &str = "616e";
/// The link to the computer dropped while it worked.
pub const OFF: &str = "616o";

thread_local! {
    static ROUTE: RefCell<Option<Route>> = const { RefCell::new(None) };
    /// The second computer's store, kept for the life of the shot.
    static STUDIO: RefCell<Option<nova_data::testing::Studio>> = const { RefCell::new(None) };
}

const ASK: &str = "The signup form clears the email when the password is wrong. Keep what was typed and add a test.";
const FILE: &str = "src/signup/form.tsx";
const SAID: &str = "The form resets every field when the server refuses the password. I changed the reset to clear only the password, so the email stays, and added a test that sends a wrong password and checks the email is still there.";
/// How far the reply has got in 616w: its first words, cut after a word.
const SO_FAR: &str = "The form resets every field when the server refuses the password. I changed the reset to clear only the";

fn step(status: &str) -> Value {
    json!({ "type": "step", "kind": "read", "label": "Read", "target": FILE, "status": status, "id": "read-1" })
}

/// Boots the shot's back end and seeds it and the open thread for scene `id`, when it is one of these.
pub fn prepare(id: &str, cx: &mut App) {
    if ![WORDS, ENDED, OFF].contains(&id) {
        return;
    }
    let Ok((booted, studio)) = nova_data::testing::boot_with_studio("shot-live") else { return };
    nova_data::install(booted, cx);
    let (Some(api), Ok(_)) = (nova_data::api(cx), nova_data::accept_peers(cx)) else { return };
    let Ok(t) = studio.store.create_thread("Fix the signup form", "claude", None) else { return };
    let _ = studio.store.add_message(t, "user", "text", ASK);
    if id == ENDED {
        let _ = studio.store.add_message(t, "agent", "step", &step("done").to_string());
        let _ = studio.store.add_message(t, "agent", "text", &json!({ "type": "text", "delta": SAID }).to_string());
        // The run's end, stored as a run stores it: the reply is finished, so the device sync carries it.
        let _ = studio.store.add_message(t, "agent", "done", &json!({ "type": "done", "summary": "" }).to_string());
    }
    let Ok(uid) = studio.store.sync_uid("thread", &t.to_string()) else { return };
    let copy = {
        let Ok(s) = api.store.lock() else { return };
        if studio.sync_to(&s).is_err() {
            return;
        }
        let Some(copy) = s.thread_with_uid(&uid).ok().flatten() else { return };
        // The status Studio says it has now (`EnvHandle::live_status`): working, done, or off once the link dropped.
        let _ = s.set_status(copy, if id == WORDS { "running" } else if id == ENDED { "done" } else { "off" });
        copy
    };
    STUDIO.with(|s| *s.borrow_mut() = Some(studio));
    let key = crate::real::thread_key(copy);
    ROUTE.with(|r| *r.borrow_mut() = Some(Route::Channel(key.clone().into())));
    let _ = super::thread(&key, cx);
    let Some(bus) = nova_data::bus(cx) else { return };
    let words: Vec<String> = SO_FAR.split_inclusive(' ').map(String::from).collect();
    let mut run = vec![step("running"), step("done")];
    run.extend(words.chunks(4).map(|w| json!({ "type": "text", "delta": w.concat() })));
    if id == ENDED {
        run.push(json!({ "type": "done", "summary": "" }));
    }
    for ev in run {
        bus.update(cx, |_, cx| cx.emit(nova_data::AppEvent { topic: "thread://event".into(), payload: json!({ "thread_id": copy, "event": ev }) }));
    }
    // The link dropped mid-run: the channel says a status moved, and the copy reads off.
    if id == OFF {
        bus.update(cx, |_, cx| cx.emit(nova_data::AppEvent { topic: nova_data::seq_shell::peers::env::LIVE_EVENT.into(), payload: json!({}) }));
    }
}

/// The route these scenes open: the copy of Studio's thread, else the sample thread.
pub fn route() -> Route {
    ROUTE.with(|r| r.borrow().clone()).unwrap_or_else(|| Route::Channel("site-launch".into()))
}
