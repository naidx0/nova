//! What Nova asks of the service manager, and what it leaves alone. The manager only pretends, see `helpers/one.rs`.
#![cfg(target_os = "linux")]
#![allow(clippy::unwrap_used)]

#[path = "helpers/one.rs"]
mod one;
#[path = "../../nova-keys/tests/pretend_store/mod.rs"]
mod pretend_store;

use one::Try;
use std::fs;

const STARTS: &str = "It starts automatically with this computer.";
/// OpenStack has a program of this name too.
const THEIRS: &str = "[Service]\nExecStart=/opt/openstack/nova-compute\n";

#[test]
fn it_starts_with_the_computer_and_taking_it_off_leaves_nothing_there() {
    let it = Try::at_home();
    let said = it.well("start");
    assert!(said.contains(STARTS), "{said}");
    let service = fs::read_to_string(it.service()).unwrap();
    assert!(service.contains(&format!("ExecStart=\"{}\" serve", it.door().display())), "{service}");
    assert!(it.asked().contains("loginctl enable-linger"), "nobody is signed in on a server:\n{}", it.asked());
    assert!(it.well("status").contains("Starts with this computer:  yes"));
    it.well("stop");
    assert!(it.nova("status").1.contains("Starts with this computer:  no"), "it stays as the person left it");
    it.well("start");
    it.well("off --quiet");
    let left = ["enabled", "lingers"].map(|name| it.at.path().join(name).exists());
    assert_eq!((left, it.service().exists(), it.door().exists()), ([false; 2], false, false), "{}", it.asked());
}

/// Somebody else on this computer may need it.
#[test]
fn what_already_stayed_without_nova_stays_after_it() {
    let it = Try::at_home();
    fs::write(it.at.path().join("lingers"), "yes\n").unwrap();
    assert!(it.well("start").contains(STARTS));
    it.well("off --quiet");
    assert!(it.at.path().join("lingers").exists() && !it.asked().contains("enable-linger"), "{}", it.asked());
}

#[test]
fn where_this_user_may_not_say_that_it_stays_it_says_who_can() {
    let it = Try::at_home();
    fs::write(it.at.path().join("barred"), "").unwrap();
    let said = it.well("start");
    assert!(!said.contains(STARTS) && said.contains("sudo loginctl enable-linger"), "{said}");
    assert!(it.well("status").contains(" is running."));
}

#[test]
fn a_service_of_that_name_that_is_somebody_elses_is_not_touched_and_said() {
    let it = Try::at_home();
    fs::create_dir_all(it.service().parent().unwrap()).unwrap();
    fs::write(it.service(), THEIRS).unwrap();
    let is_as_it_was = |after: &str| {
        assert_eq!(fs::read_to_string(it.service()).unwrap_or_default(), THEIRS, "after {after}");
        let asked = it.asked();
        assert!(!["enable ", "disable ", "restart "].iter().any(|word| asked.contains(word)), "{after}:\n{asked}");
    };
    // Where Nova never was.
    let said = it.well("off --quiet");
    assert!(said.contains("Nova isn't installed on this computer."), "{said}");
    is_as_it_was("taking off what is not there");
    let said = it.well("start");
    assert!(!said.contains(STARTS) && said.contains(&it.service().display().to_string()), "{said}");
    assert!(it.well("status").contains("Starts with this computer:  no"));
    is_as_it_was("a start");
    it.well("off --quiet");
    is_as_it_was("taking it off");
    // The work can go later too.
    assert!(it.data().exists());
    it.well("off --work --quiet");
    assert!(!it.data().exists());
}
