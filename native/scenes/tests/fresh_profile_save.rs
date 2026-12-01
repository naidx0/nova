//! 1033: on a fresh profile, opened as the app opens it (`Paths::app` under SEQUENCE_DEBUG_PROFILE, Setup's Pilot
//! made first), finishing onboarding makes the first Pilot and New Pilot saves one, with no error.

use gpui::TestAppContext;
use nova_data::Api;
use nova_scenes::pages::foundations::onboarding;
use nova_scenes::pages::settings::state::Hire;
use nova_scenes::pages::settings::{pilots, setup};
use std::sync::Arc;

/// A throwaway profile laid out as the app's debug hook lays it (`<profile>/app`, `<profile>/data`), booted through the
/// app's own entry point; peers on an in-memory network and key, never the OS credential store.
fn boot_fresh_profile(cx: &mut TestAppContext, profile: &std::path::Path) -> Arc<Api> {
    cx.executor().allow_parking();
    std::env::set_var("SEQUENCE_DEBUG_PROFILE", profile);
    std::env::set_var("SEQUENCE_DATA", profile.join("data"));
    let paths = nova_data::Paths::app().unwrap();
    assert!(paths.store.starts_with(profile) && paths.data.starts_with(profile), "the store stays in the profile: {:?}", paths.store);
    let peers = nova_data::testing::mem_peers(&Default::default(), Arc::default(), Arc::default());
    let booted = nova_data::boot_with(paths, Some(Box::new(Vec::new)), peers, false).unwrap();
    cx.update(|cx| {
        nova_kit::theme::init(cx);
        nova_data::install(booted, cx);
    });
    cx.update(|cx| nova_data::api(cx).unwrap())
}

#[gpui::test]
fn a_fresh_profile_finishes_onboarding_and_saves_a_pilot(cx: &mut TestAppContext) {
    let profile = nova_data::testing::TestDir::new(format!("1033-fresh-profile-{}", std::process::id()));
    let api = boot_fresh_profile(cx, profile.path());
    assert!(!profile.path().join("data/ui-settings.json").exists(), "a fresh profile has no onboarded flag: onboarding shows");
    setup::open(&api, &profile.path().join("home")).expect("Setup opens, as on first launch");
    let mark = nova_kit::marks::MarkSpec::from_seed(7);
    let presets = api.pilot_defaults_get().unwrap().presets;

    // Finishing onboarding on Anthropic makes the first Pilot (the first preset).
    let first = onboarding::first_pilot(&api, "Anthropic").expect("onboarding makes the first Pilot");
    // Onboarding again (a re-run on the same store) on a provider that takes no effort level still makes one.
    let again = onboarding::first_pilot(&api, "Google").expect("a second onboarding makes another Pilot");
    assert_ne!(first, again);

    // New Pilot from each preset saves, though onboarding already made the first preset's Pilot.
    let mut made = vec![first, again];
    for p in &presets {
        let id = pilots::hire_with(&api, Some(p), &mark, &Hire::default()).unwrap_or_else(|e| panic!("New Pilot from {}: {e}", p.name));
        made.push(id);
    }
    // And blank on an agent, as the Runs on step picks it.
    let blank = Hire { agent: Some("claude".into()), effort: Some("High".into()), ..Hire::default() };
    made.push(pilots::hire_with(&api, None, &mark, &blank).expect("a blank New Pilot saves"));
    let mates = api.store.lock().unwrap().teammates().unwrap();
    for id in &made {
        assert!(mates.iter().any(|t| &t.id == id), "{id} is stored");
    }
    made.sort();
    made.dedup();
    assert_eq!(made.len(), presets.len() + 3, "each save made its own Pilot");

    // A save that can still fail says why in plain words: a name a Pilot holds.
    let taken = Hire { name: "Setup".into(), agent: Some("claude".into()), ..Hire::default() };
    let e = pilots::hire_with(&api, None, &mark, &taken).unwrap_err();
    assert_eq!(nova_data::plain_error(&e).0, "A teammate is already called @setup.");
}
