//! #1052: Memory (Home's view) says what Nova stores and where, on a throwaway back end (`boot_temp`, whose home is a temp
//! folder): every file the core's store reports through its own path functions, home shown as `~`, and one row per
//! pilot with its count or "No notes" (#1597 merged the pilot list into the reader rows). Never the person's own
//! folders; Show in Finder is never pressed. The memory dream runs here too, on the fake Claude.

use gpui::{Modifiers, TestAppContext, VisualTestContext};
use nova_data::sequence_core::memlayers::{Layer, MemOpts, Place, Who};
use nova_data::sequence_core::teammates::Draft;
use nova_scenes::pages::settings::memory;
use nova_scenes::pages::settings::real;
use nova_scenes::pages::settings::state;
use nova_scenes::Nova;
use nova_shell::{Chrome, Route};
use serde_json::json;
use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

#[gpui::test]
fn the_explainer_lists_every_store_path_and_one_row_per_pilot(cx: &mut TestAppContext) {
    cx.executor().allow_parking();
    let booted = nova_data::testing::boot_temp("memory-stored");
    cx.update(|cx| {
        nova_kit::theme::init(cx);
        nova_data::install(booted, cx);
        state::ensure(cx);
    });
    let api = cx.update(|cx| nova_data::api(cx).unwrap());
    let home = cx.update(|cx| cx.global::<nova_data::Data>().paths.home.clone());

    // The set, from the core's own path functions on the store the app opened (not a list written here).
    let want: BTreeSet<String> = {
        let s = api.store.lock().unwrap();
        s.db_path().map(PathBuf::from).into_iter().chain(s.runlog_root().map(Path::to_path_buf)).map(|p| memory::tilde(&p, &home)).collect()
    };
    assert_eq!(want.len(), 2, "the store has a database file and a run-log folder: {want:?}");

    for name in ["Mira", "Odo"] {
        api.pilot_create(&Draft { name: name.into(), agent: "claude".into(), ..Default::default() }).unwrap();
    }
    cx.update(|cx| cx.global_mut::<state::Ui>().reload());
    let pilots = cx.update(|cx| state::ui(cx).pilots());
    assert!(pilots.len() >= 2, "the two pilots hired here are listed: {pilots:?}");
    // The first pilot keeps one note of its own; the others keep nothing.
    let bot = Who::Bot(pilots[0].slug.to_string());
    // Homed in the person's own workspace, so the person's Memory page sees its notes.
    let ws = cx.update(|cx| state::ui(cx).workspaces()[0].id.to_string());
    api.store.lock().unwrap().mem_set_home(&bot, Some(&ws)).unwrap();
    api.store.lock().unwrap().mem_remember(&bot, &Place::default(), Layer::Bot, "Checks prices at nine", &MemOpts::default()).unwrap();

    let told = memory::stored(&api, &pilots, &home);
    let shown: BTreeSet<String> = told.places.iter().cloned().collect();
    assert_eq!(shown, want, "the explainer shows every store path, no more");
    let names: Vec<String> = told.pilots.iter().map(|(n, _)| n.to_string()).collect();
    assert_eq!(names, pilots.iter().map(|c| c.name.to_string()).collect::<Vec<_>>(), "one row per pilot, in order");
    assert_eq!(told.pilots[0].1, "1 note");
    // Contract change (owner: "People aren't stupid"): a Pilot with none says "No notes", with no filler "yet".
    assert!(told.pilots[1..].iter().all(|(_, c)| c == "No notes"), "{:?}", told.pilots);
    assert_eq!(told.folder.as_deref(), api.store.lock().unwrap().db_path().as_deref().map(Path::new).and_then(Path::parent));

    // Home reads as ~; a path outside it is shown whole.
    assert_eq!(memory::tilde(&home.join("app").join("sequence.db"), &home), format!("~{}app{}sequence.db", std::path::MAIN_SEPARATOR, std::path::MAIN_SEPARATOR));
    assert_eq!(memory::tilde(Path::new("/elsewhere/x"), &home), "/elsewhere/x");

    // The page draws it: the store's files on one row, one row per pilot, and the one action.
    let (_nova, vcx) = cx.add_window_view(|_, _| Nova::new(nova_shell::sidebar::memory(), Chrome::Mac));
    vcx.simulate_resize(gpui::size(gpui::px(1404.), gpui::px(1600.)));
    draw(vcx);
    // Contract change (walk r6, Max: Storage and Show in Finder kept, at the foot of the Overview; access set once, in
    // the sheet the Access line opens).
    assert!(vcx.debug_bounds("memory-show-in-finder").is_some(), "Show in Finder is drawn");
    assert!(vcx.debug_bounds("memory-store").is_some(), "the one store row");
    assert!(vcx.debug_bounds("memory-store-0").is_none(), "no second store row");
    assert!(vcx.debug_bounds("memory-readers").is_none(), "the switches are not on the page");
    press(vcx, "memory-access-change");
    assert!(vcx.debug_bounds("memory-readers").is_some(), "who reads the notes is in the access sheet");
    for c in &pilots {
        assert!(vcx.debug_bounds(format!("memory-reader-{}", c.slug).leak()).is_some(), "a row for {}", c.name);
    }
}

/// The explainer reads the store once and keeps what it read: a second draw does not lock the store again, and a
/// note written meanwhile shows once the page hears the notes changed. Counts are not capped at the core's 500.
#[gpui::test]
fn the_explainer_reads_the_store_once_and_counts_every_note(cx: &mut TestAppContext) {
    cx.executor().allow_parking();
    let booted = nova_data::testing::boot_temp("memory-stored-once");
    cx.update(|cx| {
        nova_kit::theme::init(cx);
        nova_data::install(booted, cx);
        state::ensure(cx);
    });
    let api = cx.update(|cx| nova_data::api(cx).unwrap());
    api.pilot_create(&Draft { name: "Mira".into(), agent: "claude".into(), ..Default::default() }).unwrap();
    cx.update(|cx| cx.global_mut::<state::Ui>().reload());
    let mira = cx.update(|cx| state::ui(cx).pilots()[0].clone());
    let bot = Who::Bot(mira.slug.to_string());
    let ws = cx.update(|cx| state::ui(cx).workspaces()[0].id.to_string());
    api.store.lock().unwrap().mem_set_home(&bot, Some(&ws)).unwrap();
    for i in 0..501 {
        api.store.lock().unwrap().mem_remember(&bot, &Place::default(), Layer::Bot, &format!("Remember fact number {i}"), &MemOpts::default()).unwrap();
    }

    let (nova, vcx) = cx.add_window_view(|_, _| Nova::new(nova_shell::sidebar::memory(), Chrome::Mac));
    vcx.run_until_parked();
    let first = memory::store_reads();
    assert!(vcx.debug_bounds("memory-storage").is_some());
    let told = vcx.update(|_, cx| state::ui(cx).stored.clone()).expect("the page keeps what it read");
    assert_eq!(told.pilots[0].1, "501 notes", "every note counted, past the core's default 500");

    // Draw again: the kept answer, no new read.
    vcx.update(|_, cx| nova.update(cx, |_, cx| cx.notify()));
    vcx.run_until_parked();
    assert_eq!(memory::store_reads(), first, "a second draw reads the store again");
    assert_eq!(vcx.update(|_, cx| state::ui(cx).stored.clone()), Some(told));

    // A change to the notes: the next draw reads again.
    vcx.update(|_, cx| cx.global_mut::<state::Ui>().memory_stale());
    vcx.update(|_, cx| nova.update(cx, |_, cx| cx.notify()));
    vcx.run_until_parked();
    assert_eq!(memory::store_reads(), first + 1, "stale notes are read once more");
}

/// #1557: the explainer's "Who can read your notes" — each Pilot a toggle backed by a person-layer grant,
/// every other grant its own Revoke row; a corrected note's chain lists its versions; Export writes
/// memory-export.json next to the store.
#[gpui::test]
fn grants_draw_as_toggles_and_revoke_rows_and_export_writes(cx: &mut TestAppContext) {
    cx.executor().allow_parking();
    let booted = nova_data::testing::boot_temp("memory-gov");
    cx.update(|cx| {
        nova_kit::theme::init(cx);
        nova_data::install(booted, cx);
        state::ensure(cx);
    });
    let api = cx.update(|cx| nova_data::api(cx).unwrap());
    let home = cx.update(|cx| cx.global::<nova_data::Data>().paths.home.clone());
    api.pilot_create(&Draft {
        name: "Mira".into(),
        agent: "claude".into(),
        ..Default::default()
    })
    .unwrap();
    cx.update(|cx| cx.global_mut::<state::Ui>().reload());
    let pilots = cx.update(|cx| state::ui(cx).pilots());
    let slug = pilots[0].slug.to_string();

    let call = |cmd: &str, args: serde_json::Value| {
        nova_data::sequence_core::memapi::call(&api.store.lock().unwrap(), cmd, &args)
    };
    // The pilot may read the person's own notes; a bot reads one workspace layer.
    let ws = cx.update(|cx| state::ui(cx).workspaces()[0].id.to_string());
    call(
        "memory_grant",
        json!({ "by": "me", "bot": slug, "layer": "person" }),
    )
    .unwrap();
    call(
        "memory_grant",
        json!({ "by": "me", "bot": "helper", "layer": "workspace", "place": { "workspace": ws } }),
    )
    .unwrap();

    let s = memory::stored(&api, &pilots, &home);
    assert_eq!(
        s.readers,
        vec![(slug.clone().into(), pilots[0].name.clone(), true)],
        "the pilot's toggle is on"
    );
    assert_eq!(
        s.grants.len(),
        1,
        "the workspace grant is its own row, not a toggle"
    );
    assert_eq!(
        (s.grants[0].bot.as_ref(), s.grants[0].layer.as_ref()),
        ("helper", "workspace")
    );

    let (_nova, vcx) = cx.add_window_view(|_, _| Nova::new(nova_shell::sidebar::memory(), Chrome::Mac));
    vcx.simulate_resize(gpui::size(gpui::px(1404.), gpui::px(1600.)));
    draw(vcx);
    assert!(
        vcx.debug_bounds("memory-export").is_some(),
        "Export is drawn beside Show in Finder"
    );
    press(vcx, "memory-access-change");
    assert!(
        vcx.debug_bounds(format!("memory-reader-{slug}").leak())
            .is_some(),
        "the pilot's reader toggle row"
    );
    assert!(
        vcx.debug_bounds("memory-grant-0").is_some(),
        "the non-pilot grant's Revoke row"
    );

    // The same calls the toggle and the Revoke button make.
    real::set_grant(&api, &slug, false).unwrap();
    assert_eq!(
        memory::stored(&api, &pilots, &home).readers[0].2,
        false,
        "the toggle is off again"
    );
    // Revoke cannot be undone on the page, so it asks first; the confirm's Revoke takes the grant back by its own key.
    draw(vcx);
    press(vcx, "memory-revoke-0");
    assert!(vcx.debug_bounds("memory-revoke-dialog").is_some(), "Revoke asks first");
    assert_eq!(memory::stored(&api, &pilots, &home).grants.len(), 1, "nothing revoked before the confirm");
    press(vcx, "memory-revoke-ok");
    assert!(
        memory::stored(&api, &pilots, &home).grants.is_empty(),
        "the row's own key took it back"
    );

    // A corrected note keeps every version: the chain the panel lists under the picked note.
    let n = call(
        "memory_remember",
        json!({ "by": "me", "layer": "person", "text": "v1" }),
    )
    .unwrap();
    let uid = n["uid"].as_str().unwrap().to_string();
    let id = api
        .store
        .lock()
        .unwrap()
        .mem_by_uid(&uid)
        .unwrap()
        .unwrap()
        .id;
    api.store
        .lock()
        .unwrap()
        .mem_supersede(&Who::Person("me".into()), &Place::default(), id, "v2")
        .unwrap();
    let chain = real::chain(&api, &uid);
    assert_eq!(
        chain
            .iter()
            .map(|(t, _, _)| t.to_string())
            .collect::<Vec<_>>(),
        ["v1", "v2"],
        "oldest first, live tip last"
    );

    // Export writes the whole store as JSON next to the database.
    let folder = PathBuf::from(api.store.lock().unwrap().db_path().unwrap())
        .parent()
        .unwrap()
        .to_path_buf();
    let p = real::export_memory(&api, &folder).unwrap();
    let x: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(&p).unwrap()).unwrap();
    assert!(
        x["entries"].as_array().is_some_and(|e| !e.is_empty()),
        "{x}"
    );
    let _ = std::fs::remove_file(&p);
}

/// Verify pass r1: Forget's Undo brings the note straight back (the store keeps forgotten notes 30 days).
#[gpui::test]
fn a_forgotten_note_comes_back_with_undo(cx: &mut TestAppContext) {
    cx.executor().allow_parking();
    let booted = nova_data::testing::boot_temp("memory-undo");
    cx.update(|cx| {
        nova_kit::theme::init(cx);
        nova_data::install(booted, cx);
        state::ensure(cx);
    });
    let api = cx.update(|cx| nova_data::api(cx).unwrap());
    api.pilot_create(&Draft { name: "Mira".into(), agent: "claude".into(), ..Default::default() }).unwrap();
    cx.update(|cx| cx.global_mut::<state::Ui>().reload());
    let pilots = cx.update(|cx| state::ui(cx).pilots());
    let bot = Who::Bot(pilots[0].slug.to_string());
    let ws = cx.update(|cx| state::ui(cx).workspaces()[0].id.to_string());
    api.store.lock().unwrap().mem_set_home(&bot, Some(&ws)).unwrap();
    api.store.lock().unwrap().mem_remember(&bot, &Place::default(), Layer::Bot, "Checks prices at nine", &MemOpts::default()).unwrap();
    let texts = |api: &nova_data::Api| real::memory(api, None).notes.iter().map(|n| n.text.to_string()).collect::<Vec<_>>();
    let uid = real::memory(&api, None).notes.iter().find(|n| n.text.as_ref() == "Checks prices at nine").expect("the note is listed").uid.clone();
    real::forget(&api, &uid).unwrap();
    assert!(!texts(&api).iter().any(|t| t == "Checks prices at nine"), "forgotten");
    real::restore(&api, &uid).unwrap();
    assert!(texts(&api).iter().any(|t| t == "Checks prices at nine"), "Undo brought it back");
}

const DAY: i64 = 86_400_000;

/// Waits out the frame and any motion a change started.
fn draw(vcx: &mut VisualTestContext) {
    vcx.run_until_parked();
    nova_kit::motion::run_out();
    vcx.update(|w, cx| {
        w.simulate_next_frame(cx);
    });
    vcx.run_until_parked();
}

fn press(vcx: &mut VisualTestContext, s: &'static str) {
    let at = vcx.debug_bounds(s).unwrap_or_else(|| panic!("{s} is drawn")).center();
    vcx.simulate_click(at, Modifiers::none());
    draw(vcx);
}

fn go(nova: &gpui::Entity<Nova>, vcx: &mut VisualTestContext, slug: &str) {
    let route = Route::SettingsPage(slug.to_string().into());
    vcx.update(|_, cx| {
        nova.update(cx, |n, cx| {
            n.route = route;
            cx.notify();
        })
    });
    draw(vcx);
}

/// The dream on the real back end, end to end (owner, Nov 29: "I remember bringing memory at some point where we had
/// like a dreaming thing built out... I didn't really see it in play anywhere"). A throwaway store with copies and two
/// notes about finished work, and the fake Claude as the cheap model: the schedule's own check dreams; the Routines row
/// says what it did, when and on which model; Memory's one line opens the notes it merged or removed, and Undo brings
/// them back; the row's switch stops the next dream, however long it has been, until it is on again.
#[gpui::test]
fn the_dream_runs_on_the_real_back_end_and_shows_in_routines_and_memory(cx: &mut TestAppContext) {
    cx.executor().allow_parking();
    let booted = nova_data::testing::boot_fakes_signed_in("memory-dream-real");
    // Only Claude is the person's, so the dream's cheap model is the fake Claude's.
    booted.api.accounts_use_default("claude", "Claude Code", "default").expect("the person added Claude");
    cx.update(|cx| {
        nova_kit::theme::init(cx);
        nova_data::install(booted, cx);
        state::ensure(cx);
    });
    let api = cx.update(|cx| nova_data::api(cx).unwrap());
    let live = api.live.get().cloned().expect("the run engine");
    let me = Who::Person(real::ME.into());
    let typed = MemOpts::default();
    let run = MemOpts { source: "run:r1".into(), ..MemOpts::default() };
    for (text, o) in [
        ("Reviews need two approvals", &typed),
        ("Reviews need two approvals.", &typed),
        ("Deploys go out on Friday from the release branch", &typed),
        ("From the release branch, deploys go out on Friday", &typed),
        ("One-off: renamed the login test for ticket 12", &run),
        ("One-off: cleared the import cache for ticket 14", &run),
        ("Ann drinks tea", &typed),
        ("The staging database is reset every night", &run),
        ("The office is closed on Mondays", &typed),
        ("Invoices are sent on the first of the month", &typed),
        ("The team meets on Tuesdays at ten", &typed),
        ("Builds run on the big machine", &typed),
        ("Release notes go in the changelog", &typed),
        ("The design files live in the shared drive", &typed),
        ("Support answers within a day", &typed),
        ("The logo is blue on white", &typed),
    ] {
        api.store.lock().unwrap().mem_remember(&me, &Place::default(), Layer::Person, text, o).unwrap();
    }
    let notes = || real::memory(&api, None).notes.len();
    let dreams = || api.store.lock().unwrap().mem_dreams(real::ME, 50).unwrap().len();
    assert_eq!(notes(), 16);

    let (nova, vcx) = cx.add_window_view(|_, _| Nova::new(Route::SettingsPage("routines".into()), Chrome::Mac));
    vcx.simulate_resize(gpui::size(gpui::px(1404.), gpui::px(864.)));
    draw(vcx);
    assert!(vcx.debug_bounds("routine-dream").is_some(), "the dream is a routine before it ever ran");
    assert!(vcx.debug_bounds("routine-dream-line").is_none(), "with nothing to say yet");
    let before = vcx.update(|_, cx| memory::dream(cx));
    assert_eq!((before.on, before.every.as_str(), before.did.as_str()), (true, "Daily", ""), "on and daily by itself");

    // The check the app runs every ten minutes: on a new store the first dream is due at once.
    let now = nova_data::seq_shell::routines::now_ms();
    let d = nova_data::seq_shell::rt::block_on(nova_data::seq_shell::dream::due(&live, now)).unwrap().expect("a dream is due");
    assert_eq!((d.duplicates, d.same_meaning, d.finished), (1, 1, 2), "{d:?}");
    let model = d.model.clone().expect("the cheap model read the notes");
    assert_eq!(notes(), 12, "two merged into others, two about finished work removed");
    draw(vcx);
    // The dream told the app (memory://changed): the row reads the store again by itself.
    let after = vcx.update(|_, cx| memory::dream(cx));
    assert_eq!(after.did, "Merged 2 notes, removed 2 about finished work");
    assert_eq!(after.model.as_deref(), Some(model.as_str()), "the model it used");
    assert!(after.line().starts_with("Merged 2 notes, removed 2 about finished work, "), "{}", after.line());
    assert!(vcx.debug_bounds("routine-dream-line").is_some(), "what it did and when, under its name");
    assert!(vcx.debug_bounds("routine-dream-row-col-1").is_some(), "the model in the owner column");

    // Memory: one quiet line, and the notes behind a press (the Overview's Setup lines, under its counts and chart:
    // a taller window so the open notes are in view).
    vcx.simulate_resize(gpui::size(gpui::px(1404.), gpui::px(1800.)));
    go(&nova, vcx, "memory");
    assert!(vcx.debug_bounds("memory-dream-line").is_some(), "the last dream's line on Memory");
    assert!(vcx.debug_bounds("memory-dream-notes").is_none(), "the notes wait for a press");
    press(vcx, "memory-dream-see");
    assert!(vcx.debug_bounds("memory-dream-notes").is_some(), "See notes opens them");
    let shown = (0..).take_while(|i| vcx.debug_bounds(format!("memory-dream-note-{i}").leak()).is_some()).count();
    assert_eq!(shown, 4, "each note it merged or removed");
    let why: Vec<(String, String)> = after.notes.clone();
    assert_eq!(why.iter().filter(|(_, w)| w == "Merged").count(), 2, "{why:?}");
    assert!(why.contains(&("One-off: renamed the login test for ticket 12".into(), "About finished work".into())), "{why:?}");
    press(vcx, "memory-dream-undo");
    assert_eq!(notes(), 16, "Undo brings every note back");
    assert_eq!(vcx.update(|_, cx| memory::dream(cx)).did, "Undone");
    assert!(vcx.debug_bounds("memory-dream-notes").is_none(), "and folds the notes away");

    // Routines: the switch stops the dreams that run by themselves.
    go(&nova, vcx, "routines");
    press(vcx, "routine-dream-switch");
    assert!(!vcx.update(|_, cx| memory::dream(cx)).on, "the switch is off");
    assert!(!api.store.lock().unwrap().mem_dream_settings().unwrap().enabled, "in the store");
    let ran = dreams();
    let off = nova_data::seq_shell::rt::block_on(nova_data::seq_shell::dream::due(&live, now + 3 * DAY)).unwrap();
    assert!(off.is_none(), "off: no dream, three days on");
    assert_eq!((dreams(), notes()), (ran, 16), "nothing ran and no note changed");
    press(vcx, "routine-dream-switch");
    assert!(vcx.update(|_, cx| memory::dream(cx)).on, "on again");
    let on = nova_data::seq_shell::rt::block_on(nova_data::seq_shell::dream::due(&live, now + 3 * DAY)).unwrap();
    assert!(on.is_some(), "on again: the next dream is due");
    assert_eq!(dreams(), ran + 1);
}

/// A note a run wrote reads as unverified on the page until the person accepts it; a typed note never does.
#[gpui::test]
fn a_note_a_run_wrote_is_unverified_until_the_person_accepts_it(cx: &mut TestAppContext) {
    cx.executor().allow_parking();
    let booted = nova_data::testing::boot_temp("memory-accept");
    cx.update(|cx| {
        nova_kit::theme::init(cx);
        nova_data::install(booted, cx);
        state::ensure(cx);
    });
    let api = cx.update(|cx| nova_data::api(cx).unwrap());
    api.pilot_create(&Draft { name: "Mira".into(), agent: "claude".into(), ..Default::default() }).unwrap();
    cx.update(|cx| cx.global_mut::<state::Ui>().reload());
    let mira = cx.update(|cx| state::ui(cx).pilots()[0].clone());
    let bot = Who::Bot(mira.slug.to_string());
    let ws = cx.update(|cx| state::ui(cx).workspaces()[0].id.to_string());
    let run = MemOpts { source: "run:r1".into(), ..MemOpts::default() };
    {
        let s = api.store.lock().unwrap();
        s.mem_set_home(&bot, Some(&ws)).unwrap();
        s.mem_remember(&bot, &Place::default(), Layer::Bot, "The build needs node 22", &run).unwrap();
        s.mem_remember(&Who::Person(real::ME.into()), &Place::default(), Layer::Person, "Ann drinks tea", &MemOpts::default()).unwrap();
    }
    let rows = real::memory(&api, None).notes;
    let by_text = |rows: &[real::NoteRow], t: &str| rows.iter().find(|n| n.text.as_ref() == t).cloned().unwrap();
    let wrote = by_text(&rows, "The build needs node 22");
    assert!(wrote.unverified && !by_text(&rows, "Ann drinks tea").unverified);

    // Its side, as the page splits them: Personal unless it lives in a team workspace.
    if wrote.workspace.is_some() {
        cx.update(|cx| cx.global_mut::<state::Ui>().memory_scope = 1);
    }
    // The notes are the Notes part (walk r6: the page in four parts).
    cx.update(|cx| nova_scenes::pages::memory::show_part(1, cx));
    let (_nova, vcx) = cx.add_window_view(|_, _| Nova::new(nova_shell::sidebar::memory(), Chrome::Mac));
    draw(vcx);
    assert!(vcx.debug_bounds(format!("status-memory-unverified-{}", wrote.uid).leak()).is_some(), "the run's note wears the mark");
    assert!(vcx.debug_bounds(format!("status-memory-unverified-{}", by_text(&rows, "Ann drinks tea").uid).leak()).is_none(), "a typed note does not");
    press(vcx, format!("memory-row-{}", wrote.uid).leak());
    press(vcx, "memory-item-accept");
    assert!(!by_text(&real::memory(&api, None).notes, "The build needs node 22").unverified, "Accept on the open note");
}
