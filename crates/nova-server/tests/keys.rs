//! Where the keys of a Nova without a window lie, as the person hears it: in the key store of the system when it is open, in
//! a file only when there is none, and never in a file in silence when it is shut.
#![cfg(target_os = "linux")]
#![allow(clippy::unwrap_used)]

#[path = "helpers/one.rs"]
mod one;
#[path = "../../nova-keys/tests/pretend_store/mod.rs"]
mod pretend_store;

use base64::{Engine as _, engine::general_purpose::STANDARD as BASE64};
use one::Try;
use pretend_store::Store;
use std::{
    fs,
    os::unix::fs::PermissionsExt,
    thread::sleep,
    time::{Duration, Instant},
};

fn until(what: &str, there: impl Fn() -> bool) {
    let end = Instant::now() + Duration::from_secs(40);
    while !there() {
        assert!(Instant::now() < end, "this did not come: {what}");
        sleep(Duration::from_millis(50));
    }
}

const NONE: &str = "This user has no credential store, so the keys are in a file";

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
    assert!(said.contains("in this computer's credential store"), "{said}");
    it.well("off --work --quiet");
    assert_eq!(store.kept().len(), 0, "nothing of it stays");
}

#[test]
fn a_key_store_that_is_shut_is_said_and_the_person_chooses() {
    let it = Try::new();
    let store = Store::new(&it.bus, true);
    let (code, said) = it.nova("start");
    assert_eq!(code, 1, "{said}");
    assert!(
        said.contains("This computer's credential store is locked") && said.contains("start --keys-in-file"),
        "{said}"
    );
    assert!(!it.file().exists(), "nothing falls back in silence");
    let (code, said) = it.nova("status");
    assert_eq!(code, 3, "{said}");
    assert!(said.contains("which is locked"), "{said}");
    // Open, it goes there. Shut again, it is no reason to begin with new keys.
    store.shuts(false);
    it.well("start");
    it.makes_a_key();
    it.well("stop");
    store.shuts(true);
    let (code, said) = it.nova("start");
    assert!(code == 1 && said.contains("must be connected again"), "{said}");
    assert!(!it.file().exists());
    // The person says so.
    let said = it.well("start --keys-in-file");
    assert!(said.contains(&it.file().display().to_string()), "{said}");
    it.makes_a_key();
    assert!(it.file().exists());
}

/// Those of servers lie in a file, and those by which other computers know this one are gone. The key store is shut, and that
/// is what the person has to hear, not that there is none.
#[test]
fn a_shut_key_store_is_said_also_when_the_other_keys_lie_in_a_file() {
    let it = Try::new();
    let _store = Store::new(&it.bus, true);
    it.well("start --keys-in-file");
    it.well("stop");
    assert!(it.data().join("servers.keys").exists());
    fs::remove_file(it.file()).unwrap();
    let (code, said) = it.nova("start");
    assert!(code == 1 && said.contains("This computer's credential store is locked"), "{said}");
    assert!(!it.file().exists(), "nothing falls back in silence");
}

/// The store is open at `nova start`, and nothing was kept yet. After a new start of the computer nobody is signed in, so its
/// key store is not on the bus.
#[test]
fn a_store_that_is_gone_before_the_first_key_is_no_reason_for_a_file_in_silence() {
    let it = Try::new();
    let store = Store::new(&it.bus, false);
    let said = it.well("start");
    assert!(!said.contains("file"), "{said}");
    assert!(it.well("status").contains("in this computer's credential store"));
    it.well("stop");
    fs::remove_file(it.data().join("stopped")).unwrap();
    drop(store);
    // What the service manager does after a start of the computer.
    let mut serves = it.run("serve").spawn().unwrap();
    until("a word of it, or an engine", || it.log().contains("waits until it's unlocked") || it.nova("status").0 == 0);
    let (_, said) = it.nova("pair");
    assert!(
        !it.file().exists(),
        "the key of this computer lies in a file. pair said: {said:?}, and the log: {}",
        it.log()
    );
    let (code, said) = it.nova("status");
    assert!(code == 3 && said.contains("which is locked"), "{said}");
    // Somebody signs in.
    let store = Store::new(&it.bus, false);
    until("the engine", || it.nova("status").0 == 0);
    it.makes_a_key();
    assert_eq!((store.kept().len(), it.file().exists()), (1, false));
    it.well("stop");
    serves.wait().unwrap();
}

/// New keys make a computer that nobody knows, so with an open store they go along.
#[test]
fn from_an_open_store_the_keys_go_along_into_the_file_and_none_stays_behind() {
    let it = Try::new();
    let store = Store::new(&it.bus, false);
    it.well("start");
    it.makes_a_key();
    it.well("stop");
    let was = store.kept();
    let said = it.well("start --keys-in-file");
    assert!(said.contains(&it.file().display().to_string()) && !said.contains("connected again"), "{said}");
    let kept: std::collections::HashMap<String, String> =
        serde_json::from_slice(&fs::read(it.file()).unwrap()).unwrap();
    let kept: Vec<_> = kept.values().map(|it| BASE64.decode(it).unwrap()).collect();
    assert_eq!((kept, store.kept().len()), (was, 0), "the same keys, and only there");
    it.makes_a_key();
    it.well("off --work --quiet");
    assert_eq!(store.kept().len(), 0);
}

#[test]
fn what_stays_in_a_store_that_was_shut_is_said_and_goes_when_nova_goes() {
    let it = Try::new();
    let store = Store::new(&it.bus, false);
    it.well("start");
    it.makes_a_key();
    it.well("stop");
    store.shuts(true);
    let said = it.well("start --keys-in-file");
    assert!(said.contains("connected again") && said.contains("stay in the credential store"), "{said}");
    store.shuts(false);
    it.well("off --work --quiet");
    assert_eq!(store.kept().len(), 0, "a private key of a Nova that is gone");
}

/// Such a file is not used. Whoever asks hears that, and what to do about it.
#[test]
fn a_key_file_that_others_can_read_or_that_is_damaged_is_said_by_every_command() {
    let it = Try::new();
    it.well("start");
    it.makes_a_key();
    let was = fs::read(it.file()).unwrap();
    let mode = |mode| fs::set_permissions(it.file(), fs::Permissions::from_mode(mode)).unwrap();
    let says = |words: &str, code: i32, what: &str| {
        let (is, said) = it.nova(words);
        assert!(is == code && said.contains(what), "nova {words}: {is}, {said}");
        assert!(
            !said.contains("that only this user can read") && !said.contains("Nova 0.0.9 is running.\nTo use"),
            "{said}"
        );
    };
    let close = format!("chmod 600 {}", it.file().display());
    mode(0o644);
    says("status", 0, &close);
    says("pair", 1, &close);
    it.well("stop");
    says("start", 1, &close);
    says("status", 3, &close);
    // After a start of the computer nobody hears what it says, so it stands in the log, and it goes on once that is mended.
    let _ = fs::remove_file(it.data().join("stopped"));
    let mut serves = it.run("serve").spawn().unwrap();
    until("a word in the log", || it.log().contains(&close));
    mode(0o600);
    until("the engine", || it.nova("status").0 == 0);
    it.well("stop");
    serves.wait().unwrap();
    for damaged in [&b""[..], &was[..was.len() / 2]] {
        fs::write(it.file(), damaged).unwrap();
        says("start", 1, "is damaged");
        says("status", 3, "is damaged");
        assert_eq!(fs::read(it.file()).unwrap(), damaged, "it is never replaced in silence");
    }
}
