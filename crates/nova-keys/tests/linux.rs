//! The store of Linux, from outside. Nobody sits at a server to open a store of the desktop, and after a start of the
//! machine there is none: what was kept has to be there all the same, for this user alone.
#![cfg(target_os = "linux")]
#![allow(clippy::unwrap_used)]

use std::fs::{self, Permissions};
use std::os::unix::fs::PermissionsExt;

use nova_keys::{Keys, SystemKeys};

const NAME: &str = "nova.test.v1";

fn mode(of: &std::path::Path) -> u32 {
    fs::metadata(of).unwrap().permissions().mode() & 0o777
}

#[test]
fn what_is_kept_is_there_after_a_new_start_and_only_this_user_can_read_it() {
    let data = tempfile::tempdir().unwrap();
    let folder = data.path().join("road");
    let keys = || SystemKeys::new(NAME, &folder);
    assert_eq!(keys().read("one").unwrap(), None);
    keys().write("one", b"\0first").unwrap();
    keys().put_words("two", "second").unwrap();
    assert_eq!(keys().read("one").unwrap().unwrap()[..], b"\0first"[..]);
    assert_eq!(keys().words("two").unwrap().as_deref(), Some("second"));
    let files: Vec<_> = fs::read_dir(&folder).unwrap().map(|it| it.unwrap().path()).collect();
    assert_eq!(files, [folder.join("test.keys")], "one file, and nothing half beside it");
    assert_eq!((mode(&files[0]), mode(&folder)), (0o600, 0o700));
    keys().remove("one").unwrap();
    keys().remove("one").unwrap();
    assert_eq!((keys().read("one").unwrap(), keys().words("two").unwrap().as_deref()), (None, Some("second")));
}

/// Two names in one folder, and two that write at once, never cost each other anything.
#[test]
fn nobody_writes_over_what_another_one_has_just_kept() {
    let data = tempfile::tempdir().unwrap();
    std::thread::scope(|all| {
        for n in 0..8 {
            let data = data.path();
            all.spawn(move || SystemKeys::new(NAME, data).put_words(&n.to_string(), "here").unwrap());
        }
    });
    let keys = SystemKeys::new(NAME, data.path());
    assert!((0..8).all(|n| keys.words(&n.to_string()).unwrap().is_some()));
    assert_eq!(SystemKeys::new("nova.other.v1", data.path()).words("1").unwrap(), None);
}

/// Whoever could read it may be this computer now. It is not used, and never taken for an empty one: that would be a new
/// computer, which nobody knows.
#[test]
fn one_that_others_can_read_or_that_is_damaged_is_said_and_never_replaced() {
    let data = tempfile::tempdir().unwrap();
    let keys = SystemKeys::new(NAME, data.path());
    keys.put_words("one", "first").unwrap();
    let file = data.path().join("test.keys");
    let was = fs::read(&file).unwrap();
    fs::set_permissions(&file, Permissions::from_mode(0o644)).unwrap();
    let why = keys.words("one").unwrap_err();
    assert!(why.contains(&file.display().to_string()) && why.contains("chmod 600"), "{why}");
    keys.put_words("two", "second").unwrap_err();
    fs::set_permissions(&file, Permissions::from_mode(0o600)).unwrap();
    assert_eq!(keys.words("one").unwrap().as_deref(), Some("first"));
    fs::write(&file, &was[..was.len() / 2]).unwrap();
    keys.words("one").unwrap_err();
    keys.put_words("two", "second").unwrap_err();
    assert_eq!(fs::read(&file).unwrap(), was[..was.len() / 2]);
}
