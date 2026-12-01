//! Real-data scenes of Pilots messaging Pilots (a shot run with `SEQUENCE_SHOT_FAKES`): a Pilot's DM where it messaged two
//! Pilots and one answered. 330r: the "Messaged" and "Message from" lines. 330w: the two Pilots' talk open beside it.
//! 330d and 330l: its Details pane on each tab. 330e: a Pilot whose Library is empty. 330c: a channel post with its
//! files and an image. 330p: a people DM where each person sends a file after a line of theirs. The shot seeds the
//! throwaway store before the first frame; without a store the scenes show the sample DM.

use std::cell::RefCell;

use gpui::App;
use nova_data::serde_json::json;
use nova_data::sequence_core::threadtools::{Scope, Spawned};
use nova_shell::Route;

/// The scenes' ids.
pub const RECEIPT: &str = "330r";
pub const WATCH: &str = "330w";
pub const DETAILS: &str = "330d";
pub const LIBRARY: &str = "330l";
pub const EMPTY: &str = "330e";
pub const CHANNEL: &str = "330c";
pub const PEOPLE: &str = "330p";

thread_local! {
    static ROUTE: RefCell<Option<Route>> = const { RefCell::new(None) };
}

fn pilot(api: &nova_data::Api, name: &str) -> Option<String> {
    api.pilot_create(&nova_data::sequence_core::teammates::Draft { name: name.into(), agent: "claude".into(), ..Default::default() }).ok().map(|m| m.id)
}

/// Seeds the store for scene `id` when it is one of these and a back end is installed, and opens what the scene shows.
pub fn prepare(id: &str, cx: &mut App) {
    if ![RECEIPT, WATCH, DETAILS, LIBRARY, EMPTY, CHANNEL].contains(&id) {
        return;
    }
    let Some(api) = nova_data::api(cx) else { return };
    if id == CHANNEL {
        let s = api.store.lock().unwrap();
        let Ok(room) = s.create_thread_as("Launch", "claude", None, "project", None) else { return };
        let _ = s.add_message(room, "user", "text", "Draft the launch note and its checklist.");
        let _ = s.add_artifact(room, "launch-note", "Launch note", "", "doc", "markdown", "# Launch note\n\nWhat ships on Monday.");
        let _ = s.add_artifact(room, "checklist", "Checklist", "", "csv", "csv", "step,owner\nCopy,Priya");
        // An image on disk draws as its thumbnail.
        let sky = format!("{}/../../docs/brand/concepts/good-company/backgrounds/sky-day.jpg", env!("CARGO_MANIFEST_DIR"));
        let _ = s.add_artifact(room, "hero", "Hero image", &sky, "image", "", "");
        let _ = s.add_message(room, "agent", "text", "Both are ready: the note for Monday and the checklist with owners.");
        drop(s);
        let key = crate::real::thread_key(room);
        ROUTE.with(|r| *r.borrow_mut() = Some(Route::Channel(key.clone().into())));
        // Read before the first frame, as the DM scenes are.
        let _ = super::thread(&key, cx);
        return;
    }
    if id == EMPTY {
        let Some(scout) = pilot(&api, "Scout") else { return };
        let key = format!("dm:{scout}");
        ROUTE.with(|r| *r.borrow_mut() = Some(Route::Dm(scout.clone().into())));
        let view = super::thread(&key, cx);
        view.update(cx, |v, cx| {
            v.toggle_details(cx);
            v.details_show(1, cx);
        });
        return;
    }
    let (Some(planner), Some(ada), Some(bo)) = (pilot(&api, "Planner"), pilot(&api, "X Assistant"), pilot(&api, "Jobs")) else { return };
    let Some(dm) = api.teammate_dm(planner.clone(), None).ok().and_then(|v| v["thread_id"].as_i64()) else { return };
    {
        let s = api.store.lock().unwrap();
        let by = format!("mate:{planner}");
        let scope = Scope { thread_id: dm, pilot: by.clone(), read_only: false, on_its_own: false };
        let _ = s.add_message(dm, "user", "text", "Collect what is still open and make a two to three week sprint plan.");
        let _ = s.add_message(dm, "agent", "text", "I'll ask X Assistant and Jobs what they know, then build the plan.");
        let ask = "Please send me everything you know that is still open: deadlines, follow-ups and people waiting. Bullet points with dates are perfect.";
        let mut asked = vec![];
        for (mate, name, answer) in [
            (&ada, "X Assistant", "X Assistant here. These are the open items I know of.\n\n- Landing page concepts wait for a rating, since Nov 21.\n- The measuring app needs a retest before feedback goes out.\n- No hard deadlines on my side."),
            (&bo, "Jobs", ""),
        ] {
            let Some(t) = s.teammate(mate).ok().flatten() else { return };
            let Ok(sub) = s.create_thread_as("Open items", "claude", Some(dm), "chat", None) else { return };
            let _ = s.add_message_by(sub, "user", "text", ask, Some(&by));
            let _ = s.add_message(sub, "agent", "teammate", &nova_data::sequence_core::teammates::marker(&t));
            if !answer.is_empty() {
                let _ = s.add_message(sub, "agent", "text", answer);
            }
            let _ = s.set_status(sub, if answer.is_empty() { "running" } else { "done" });
            let _ = s.note_spawned(&scope, &Spawned { pilot: format!("mate:{mate}"), name: name.into(), agent: "claude".into(), task: "Open items".into(), thread_id: sub, handle: format!("task-{mate}") });
            asked.push((sub, answer));
        }
        let step = json!({"type": "step", "kind": "tool", "label": "Messaged a thread", "target": "Anything else?", "status": "done"});
        let _ = s.add_message(dm, "agent", "step", &step.to_string());
        let _ = s.add_message(dm, "agent", "text", "I've messaged both and started on your calendar. I'll put the plan together once their replies are in.");
        let Some(&(first, said)) = asked.first() else { return };
        let _ = nova_data::sequence_core::runs::report_to_parent_with_settlement_error(&s, first, dm, "claude", "Open items", said, None, None);
        let _ = s.add_message(dm, "agent", "text", "X Assistant answered. The plan is ready: [Sprint plan](https://docs.example/plan).");
        // What Planner made in that turn: under its last words, whichever row came first.
        let _ = s.add_artifact(dm, "sprint-plan", "Sprint plan", "", "doc", "markdown", "# Sprint plan\n\nWeek one: rate the landing pages.");
        let _ = s.add_artifact(dm, "open-items", "Open items", "", "csv", "csv", "item,since\nLanding pages,Nov 21");
    }
    ROUTE.with(|r| *r.borrow_mut() = Some(Route::Dm(planner.clone().into())));
    let view = super::thread(&format!("dm:{planner}"), cx);
    view.update(cx, |v, cx| match id {
        WATCH => {
            if let Some(ix) = v.model.items.iter().position(|i| matches!(i, super::data::Item::Relay { out: true, .. })) {
                v.open_pair(ix, 0, cx);
            }
        }
        DETAILS => v.toggle_details(cx),
        LIBRARY => {
            v.toggle_details(cx);
            v.details_show(1, cx);
        }
        _ => {}
    });
}

/// 330p: a people DM where each person sends a file right after a line of theirs (staged, no store).
pub fn people() -> Route {
    use nova_data::peers::Entry;
    let mut f = super::peer::dm_fixture();
    let file = |seq: i64, from: &str, name: &str, size: i64| Entry::Artifact { host_seq: seq, from: from.into(), hash: format!("h{seq}"), name: name.into(), mime: "application/pdf".into(), size };
    // After Priya's "Alex wants it on staging before lunch." and after the person's last "Thanks!".
    f.entries.push(file(8, "jordan", "staging-notes.pdf", 48_000));
    f.entries.insert(2, file(7, "priya", "signup-copy.pdf", 21_000));
    super::peer::stage(f);
    Route::Channel("peer:c2".into())
}

/// The route these scenes open: the seeded DM, else the sample Pilot DM.
pub fn route() -> Route {
    ROUTE.with(|r| r.borrow().clone()).unwrap_or_else(|| Route::Dm("Lead".into()))
}
