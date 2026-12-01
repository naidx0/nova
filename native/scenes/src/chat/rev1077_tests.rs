//! Review of PR 1077 (ticket 1044), written from the done-when before reading the builder's tests.
#![cfg(test)]
use super::view::{flip_cloud, run_places, sandboxes};
use crate::pages::home::data::{Fixtures as HomeFixtures, HomeSource};

/// Every run-location list the PR claims to gate, read through its public entry point, by surface.
fn lists() -> Vec<(&'static str, Vec<String>)> {
    let this = nova_kit::platform::this_device();
    vec![
        ("composer places", run_places().into_iter().map(|l| l.split(':').next().unwrap_or_default().to_string()).collect()),
        ("dm sandboxes", sandboxes().into_iter().map(String::from).collect()),
        ("dm options for a pilot on this device", super::dm::sandbox_options(this).into_iter().map(|s| s.to_string()).collect()),
        ("routines sandboxes", crate::pages::automations::data::sandboxes().into_iter().map(String::from).collect()),
        ("home sample sandboxes", HomeFixtures.sandboxes().into_iter().map(|s| s.name.to_string()).collect()),
    ]
}

/// Lists the builder did not gate: the settings sample sandbox selects (Default sandbox, New pilot, a pilot's
/// Sandbox) and the Where page's sample rows.
fn settings_sample_lists() -> Vec<(&'static str, Vec<String>)> {
    use crate::pages::settings::data;
    vec![
        ("settings sandbox select (sandbox_names)", data::sandbox_names().into_iter().map(|s| s.to_string()).collect()),
        ("settings options(main_space)", data::options("main_space").into_iter().map(|s| s.to_string()).collect()),
        ("settings Where sample rows", data::sandboxes().into_iter().map(|s| s.kind.to_string()).collect()),
    ]
}

fn names_cloud(l: &[String]) -> bool {
    l.iter().any(|s| s == "Cloud" || s == "cloud")
}

#[test]
fn r1077_no_list_offers_cloud_while_the_core_says_coming_soon() {
    use nova_data::sequence_core::location::{check, Location};
    flip_cloud(None);
    assert_eq!(check(Location::Cloud).unwrap_err().code, "coming_soon", "precondition: the core refuses cloud");
    for (surface, l) in lists() {
        assert!(!names_cloud(&l), "{surface} offers Cloud while the core says coming_soon: {l:?}");
        assert!(!l.is_empty(), "{surface} still offers somewhere to run");
    }
}

#[test]
fn r1077_every_list_offers_cloud_once_the_core_does() {
    flip_cloud(Some(true));
    let got = lists();
    flip_cloud(None);
    for (surface, l) in got {
        assert!(names_cloud(&l), "{surface} does not offer Cloud though the core does: {l:?}");
    }
}

/// Planted-surface check: the settings sample selects are the same class as the home sample sandboxes.
#[test]
fn r1077_settings_sample_selects_follow_the_core() {
    flip_cloud(None);
    for (surface, l) in settings_sample_lists() {
        assert!(!names_cloud(&l), "{surface} offers Cloud while the core says coming_soon: {l:?}");
    }
}

#[test]
fn r1077_each_composer_place_has_one_plain_line() {
    for on in [None, Some(true)] {
        flip_cloud(on);
        let places = run_places();
        flip_cloud(None);
        for p in &places {
            let (name, line) = p.split_once(": ").unwrap_or_else(|| panic!("{p:?} has a name and a line"));
            assert!(!name.is_empty() && !line.trim().is_empty() && !line.contains('\n'), "{p:?}");
        }
    }
}
