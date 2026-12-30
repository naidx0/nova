//! The store of a Mac, from outside: across two builds of Nova, and with a keychain that an older one left. That keychain
//! is made for the test in a home folder of its own, so the person's is neither read nor listed nor asked for.
#![cfg(target_os = "macos")]

use std::path::Path;
use std::process::Command;

use nova_keys::{OLDER, SystemKeys};
use objc2_core_foundation::*;
use objc2_security::*;

const NAME: &str = "nova.servers.v1";
/// No Nova ever kept anything below it.
const OWN: &str = "nova.test.v1";
const DATA: &str = "NOVA_TEST_DATA";

/// This test once more, in a program and a home of its own.
fn again(program: &Path, test: &str, data: &Path) {
    let mut it = Command::new(program);
    it.args(["--exact", test, "--nocapture"]).env(DATA, data).env("HOME", data);
    let said = it.output().expect("its words");
    let words = String::from_utf8_lossy(&said.stdout).into_owned() + &String::from_utf8_lossy(&said.stderr);
    assert!(said.status.success() && words.contains("1 passed"), "{words}");
}

/// Another program for the system: with another signature, as Nova has one after an update.
#[test]
fn the_next_nova_reads_what_this_one_kept() {
    if let Some(data) = std::env::var_os(DATA) {
        let keys = SystemKeys::new(OWN, data.as_ref());
        assert_eq!(keys.words("one").expect("nobody has to be asked").as_deref(), Some("first"));
        return keys.put_words("one", "second").expect("kept");
    }
    let data = tempfile::tempdir().expect("a folder");
    let next = data.path().join("next");
    std::fs::copy(std::env::current_exe().expect("this program"), &next).expect("a copy");
    let signed = Command::new("codesign").args(["-f", "-s", "-", "-i", "next"]).arg(&next).output();
    assert!(signed.is_ok_and(|it| it.status.success()), "a signature");
    let keys = SystemKeys::new(OWN, data.path());
    keys.put_words("one", "first").expect("kept");
    again(&next, "the_next_nova_reads_what_this_one_kept", data.path());
    assert_eq!(keys.words("one").expect("read").as_deref(), Some("second"));
}

/// `security`, the system's own tool, in the home of the test.
fn security(args: &[&str]) -> (bool, String) {
    let said = Command::new("/usr/bin/security").args(args).output().expect("the system's tool");
    (said.status.success(), String::from_utf8_lossy(&said.stdout).into_owned())
}

/// As an older Nova of this very build did it.
fn keeps(of: &str, words: &str) {
    let (name, of, words) = (CFString::from_str(NAME), CFString::from_str(of), CFData::from_bytes(words.as_bytes()));
    // SAFETY: names of the system's, and what it wants for each.
    unsafe {
        let all: [(&CFString, &CFType); 4] = [
            (kSecClass, kSecClassGenericPassword),
            (kSecAttrService, &name),
            (kSecAttrAccount, &of),
            (kSecValueData, &words),
        ];
        let (names, what): (Vec<_>, Vec<_>) = all.into_iter().unzip();
        let all = CFDictionary::<CFString, CFType>::from_slices(&names, &what);
        assert_eq!(SecItemAdd(all.as_opaque(), std::ptr::null_mut()), 0);
    }
}

#[test]
fn what_an_older_nova_left_is_taken_over_once_and_nobody_is_asked() {
    const TEST: &str = "what_an_older_nova_left_is_taken_over_once_and_nobody_is_asked";
    let Some(data) = std::env::var_os(DATA) else {
        let data = tempfile::tempdir().expect("a folder");
        std::fs::create_dir_all(data.path().join("Library/Preferences")).expect("a folder");
        return again(&std::env::current_exe().expect("this program"), TEST, data.path());
    };
    let data = Path::new(&data);
    assert!(data.starts_with(std::env::temp_dir()) || data.starts_with("/private/var"), "never the person's home");
    assert!(!security(&["default-keychain"]).0, "the person's keychain can be seen from here");
    assert!(!security(&["list-keychains", "-d", "user"]).1.contains("keychain"), "and so can the others");
    let chain = data.join("own.keychain-db").display().to_string();
    for args in [
        &["create-keychain", "-p", "made up", &chain][..],
        &["list-keychains", "-d", "user", "-s", &chain],
        &["default-keychain", "-d", "user", "-s", &chain],
        &["unlock-keychain", "-p", "made up", &chain],
    ] {
        assert!(security(args).0, "{args:?}");
    }
    assert!(security(&["default-keychain"]).1.contains("own.keychain-db"), "nothing below is the person's");
    keeps("a/TOKEN", "of this build");
    keeps("b/TOKEN", "of this build too");
    // Another program wrote this one, so the system would ask.
    assert!(security(&["add-generic-password", "-s", NAME, "-a", "c/TOKEN", "-w", "of another", &chain]).0);
    let there = |of: &str| security(&["find-generic-password", "-s", NAME, "-a", of, &chain]).0;
    assert!(there("a/TOKEN") && there("b/TOKEN") && there("c/TOKEN"));

    let keys = SystemKeys::new(NAME, data);
    assert_eq!(keys.words("a/TOKEN").expect("taken over").as_deref(), Some("of this build"));
    assert_eq!(keys.words("c/TOKEN"), Err(OLDER.into()));
    assert!(!there("a/TOKEN") && !there("b/TOKEN"), "they are gone there");
    assert!(there("c/TOKEN"), "nobody lost anything");
    // It is done once: what comes there later is not ours.
    keeps("d/TOKEN", "later");
    for keys in [keys, SystemKeys::new(NAME, data)] {
        assert_eq!(keys.words("b/TOKEN").expect("read").as_deref(), Some("of this build too"));
        assert_eq!((keys.words("c/TOKEN"), keys.words("d/TOKEN")), (Err(OLDER.into()), Ok(None)));
    }
    // Added anew it is like any other.
    let keys = SystemKeys::new(NAME, data);
    keys.put_words("c/TOKEN", "typed again").expect("kept");
    assert_eq!(keys.words("c/TOKEN").expect("read").as_deref(), Some("typed again"));
}

/// The question itself is the system's window, which no test may open. Everything beside it is here.
#[test]
fn the_key_of_another_browser_opens_or_says_why_not() {
    const TEST: &str = "the_key_of_another_browser_opens_or_says_why_not";
    const THEIRS: &str = "Made Up Safe Storage";
    let Some(data) = std::env::var_os(DATA) else {
        let data = tempfile::tempdir().expect("a folder");
        std::fs::create_dir_all(data.path().join("Library/Preferences")).expect("a folder");
        return again(&std::env::current_exe().expect("this program"), TEST, data.path());
    };
    let data = Path::new(&data);
    assert!(data.starts_with(std::env::temp_dir()) || data.starts_with("/private/var"), "never the person's home");
    assert!(!security(&["default-keychain"]).0, "the person's keychain can be seen from here");
    assert!(!security(&["list-keychains", "-d", "user"]).1.contains("keychain"), "and so can the others");
    let chain = data.join("own.keychain-db").display().to_string();
    for args in [
        &["create-keychain", "-p", "made up", &chain][..],
        &["list-keychains", "-d", "user", "-s", &chain],
        &["default-keychain", "-d", "user", "-s", &chain],
        &["unlock-keychain", "-p", "made up", &chain],
    ] {
        assert!(security(args).0, "{args:?}");
    }
    let this = std::env::current_exe().expect("this program").display().to_string();
    let adds = |of: &str, more: &[&str]| {
        let args = [&["add-generic-password", "-s", THEIRS, "-a", of, "-w", "made up key"], more, &[&chain]].concat();
        assert!(security(&args).0, "{of}");
    };
    // As after "Always Allow": the browser wrote it, and this program may read it.
    adds("Allowed", &["-T", &this]);
    adds("Theirs", &[]);
    let opens = |of: &str| nova_keys::opens_theirs(THEIRS, of, false);
    assert_eq!(opens("Allowed").as_deref().map(Vec::as_slice), Ok(&b"made up key"[..]));
    assert_eq!(opens("Nobody"), Err(nova_keys::No::Missing));
    // The system would have to ask, and may not.
    assert_eq!(opens("Theirs"), Err(nova_keys::No::Shut));
    assert!(security(&["lock-keychain", &chain]).0);
    assert_eq!(opens("Allowed"), Err(nova_keys::No::Shut));
}
