//! Reviewer's cases for #1052 (written before reading the builder's test): paths from the core with home as ~,
//! one row per pilot with the core's own count, notes with no pilot counted nowhere, no note text shown.

use gpui::TestAppContext;
use nova_data::sequence_core::memlayers::{Layer, MemOpts, Place, Who};
use nova_data::sequence_core::teammates::Draft;
use nova_data::Api;
use nova_scenes::pages::settings::memory::{stored, tilde};
use nova_scenes::pages::settings::real;
use nova_scenes::pages::settings::state;
use serde_json::json;
use std::path::{Path, PathBuf};
use std::sync::Arc;

fn boot(cx: &mut TestAppContext, tag: &str) -> Arc<Api> {
    cx.executor().allow_parking();
    let booted = nova_data::testing::boot_temp(tag);
    cx.update(|cx| {
        nova_kit::theme::init(cx);
        nova_data::install(booted, cx);
    });
    cx.update(|cx| nova_data::api(cx).unwrap())
}

fn settle(cx: &mut TestAppContext, done: impl Fn(&mut gpui::App) -> bool) {
    for _ in 0..500 {
        cx.run_until_parked();
        if cx.update(|cx| done(cx)) {
            return;
        }
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    panic!("the event never came");
}

fn bot_note(api: &Api, ws: &str, id: &str, text: &str) {
    let _ = api.store.lock().unwrap().mem_set_home(&Who::Bot(id.into()), Some(ws));
    api.store.lock().unwrap().mem_remember(&Who::Bot(id.into()), &Place::default(), Layer::Bot, text, &MemOpts::default()).unwrap();
}

#[test]
fn tilde_only_strips_a_whole_home_component() {
    // The platform's own separator: Windows shows "~\Sequence\sequence.db".
    let p = |parts: &[&str]| parts.iter().collect::<PathBuf>();
    let sep = std::path::MAIN_SEPARATOR;
    let home = p(&["/", "Users", "max"]);
    assert_eq!(tilde(&p(&["/", "Users", "max", "Sequence", "sequence.db"]), &home), format!("~{sep}Sequence{sep}sequence.db"));
    let theirs = p(&["/", "Users", "devuser", "Sequence", "sequence.db"]);
    assert_eq!(tilde(&theirs, &home), theirs.display().to_string());
    assert_eq!(tilde(Path::new("/var/x.db"), Path::new("")), "/var/x.db", "no home known: the path as it is");
}

#[gpui::test]
fn the_explainer_reads_paths_and_counts_from_the_core(cx: &mut TestAppContext) {
    let api = boot(cx, "rev1086-stored");
    let ada = api.pilot_create(&Draft { name: "Ada".into(), agent: "claude".into(), ..Default::default() }).unwrap().id;
    let bo = api.pilot_create(&Draft { name: "Bo".into(), agent: "claude".into(), ..Default::default() }).unwrap().id;
    let cy = api.pilot_create(&Draft { name: "Cy".into(), agent: "claude".into(), ..Default::default() }).unwrap().id;
    settle(cx, |cx| [&ada, &bo, &cy].iter().all(|c| state::ui(cx).pilot(c).is_some()));

    let ws = cx.update(|cx| state::ui(cx).workspaces()[0].id.to_string());
    bot_note(&api, &ws, &ada, "SECRET-ADA-ONE");
    bot_note(&api, &ws, &ada, "SECRET-ADA-TWO");
    bot_note(&api, &ws, &bo, "SECRET-BO-ONE");
    // A note with no pilot (the person's own) is counted for nobody.
    nova_data::sequence_core::memapi::call(&api.store.lock().unwrap(), "memory_remember", &json!({ "by": real::ME, "layer": "person", "text": "SECRET-PERSON" })).unwrap();

    let (db, logs) = {
        let s = api.store.lock().unwrap();
        (PathBuf::from(s.db_path().expect("an on-disk store")), s.runlog_root().map(Path::to_path_buf))
    };
    let home = db.parent().unwrap().parent().unwrap().to_path_buf();
    let pilots = cx.update(|cx| state::ui(cx).real.as_ref().unwrap().lists.pilots.clone());
    let s = stored(&api, &pilots, &home);

    // Paths: the core's, home as ~.
    assert_eq!(s.places[0], tilde(&db, &home));
    assert!(s.places[0].starts_with(&format!("~{}", std::path::MAIN_SEPARATOR)), "{:?}", s.places);
    if let Some(l) = &logs {
        assert_eq!(s.places[1], tilde(l, &home));
    }
    assert_eq!(s.folder.as_deref(), db.parent(), "Show in Finder opens the store's own folder");

    // One row per pilot, the core's count.
    let row = |n: &str| s.pilots.iter().find(|(name, _)| name.as_ref() == n).map(|(_, c)| c.clone()).unwrap();
    assert_eq!(s.pilots.len(), pilots.len());
    assert_eq!(row("Ada"), "2 notes");
    assert_eq!(row("Bo"), "1 note");
    // Contract change (owner: "People aren't stupid"): a Pilot with none says "No notes", with no filler "yet".
    assert_eq!(row("Cy"), "No notes");
    // Same as the page's own pilot filter.
    assert_eq!(real::memory(&api, Some(ada.as_str())).notes.len(), 2);

    // Privacy: no note text anywhere in what the explainer says.
    let said = format!("{s:?}");
    assert!(!said.contains("SECRET"), "{said}");
}
