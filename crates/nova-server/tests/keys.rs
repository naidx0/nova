//! Where the keys of a Nova without a window lie, as the person hears it: in the key store of the system when it is open, in
//! a file only when there is none, and never in a file in silence when it is shut.
#![cfg(target_os = "linux")]
#![allow(clippy::unwrap_used)]

#[path = "helpers/one.rs"]
mod one;
#[path = "../../nova-keys/tests/pretend_store/mod.rs"]
mod pretend_store;

use one::Try;
use pretend_store::Store;
use std::{fs, os::unix::fs::PermissionsExt};

const NONE: &str = "There is no key store for this user here, so the keys lie in a file";

#[test]
fn without_a_key_store_they_lie_in_a_file_and_start_says_so_once_and_status_always() {
    let it = Try::new();
    let said = it.well("start");
    assert_eq!(said.lines().filter(|line| line.contains(NONE)).count(), 1, "{said}");
    assert!(said.contains(&it.file().display().to_string()), "{said}");
    assert_eq!(fs::metadata(it.file()).unwrap().permissions().mode() & 0o777, 0o600);
    it.well("stop");
    let said = it.well("start");
    assert!(!said.contains(NONE), "{said}");
    for _ in 0..2 {
        let said = it.well("status");
        assert!(said.contains(&format!("a file that only this user can read: {}", it.file().display())), "{said}");
    }
}

#[test]
fn in_a_key_store_that_is_open_they_lie_there_and_in_no_file() {
    let it = Try::new();
    let store = Store::new(&it.bus, false);
    let said = it.well("start");
    assert!(!said.contains("file"), "{said}");
    it.makes_a_key();
    assert_eq!(store.kept().len(), 1, "the key of this computer");
    assert!(!it.file().exists());
    let said = it.well("status");
    assert!(said.contains("in the key store of this computer"), "{said}");
    it.well("off --work --quiet");
    assert_eq!(store.kept().len(), 0, "nothing of it stays");
}

#[test]
fn a_key_store_that_is_shut_is_said_and_the_person_chooses() {
    let it = Try::new();
    let store = Store::new(&it.bus, true);
    let (code, said) = it.nova("start");
    assert_eq!(code, 1, "{said}");
    assert!(said.contains("The key store of this computer is shut") && said.contains("start --keys-in-file"), "{said}");
    assert!(!it.file().exists(), "nothing falls back in silence");
    let (code, said) = it.nova("status");
    assert_eq!(code, 3, "{said}");
    assert!(said.contains("which is shut"), "{said}");
    // Open, it goes there. Shut again, it is no reason to begin with new keys.
    store.shuts(false);
    it.well("start");
    it.makes_a_key();
    it.well("stop");
    store.shuts(true);
    let (code, said) = it.nova("start");
    assert!(code == 1 && said.contains("have to be connected again"), "{said}");
    assert!(!it.file().exists());
    // The person says so.
    let said = it.well("start --keys-in-file");
    assert!(said.contains(&it.file().display().to_string()), "{said}");
    it.makes_a_key();
    assert!(it.file().exists());
}
