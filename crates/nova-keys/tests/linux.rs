//! The store of Linux, from outside. Nobody sits at a server to open a key store of the desktop, and most have none: what
//! was kept has to be there all the same, for this user alone. Where there is one, the keys are in it.
#![cfg(target_os = "linux")]
#![allow(clippy::unwrap_used)]

use std::fs::{self, Permissions};
use std::os::unix::fs::PermissionsExt;

mod pretend_store;

use nova_keys::{Keys, Lies, SHUT, SystemKeys};
use pretend_store::{Bus, Store};

const NAME: &str = "nova.test.v1";
/// Never the one of whoever runs this.
const NO_BUS: &str = "unix:path=/there/is/none";

fn mode(of: &std::path::Path) -> u32 {
    fs::metadata(of).unwrap().permissions().mode() & 0o777
}

#[test]
fn what_is_kept_is_there_after_a_new_start_and_only_this_user_can_read_it() {
    let data = tempfile::tempdir().unwrap();
    let folder = data.path().join("road");
    let keys = || SystemKeys::new(NAME, &folder).on(NO_BUS);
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
            all.spawn(move || SystemKeys::new(NAME, data).on(NO_BUS).put_words(&n.to_string(), "here").unwrap());
        }
    });
    let keys = SystemKeys::new(NAME, data.path()).on(NO_BUS);
    assert!((0..8).all(|n| keys.words(&n.to_string()).unwrap().is_some()));
    assert_eq!(SystemKeys::new("nova.other.v1", data.path()).on(NO_BUS).words("1").unwrap(), None);
}

/// Whoever could read it may be this computer now. It is not used, and never taken for an empty one: that would be a new
/// computer, which nobody knows.
#[test]
fn one_that_others_can_read_or_that_is_damaged_is_said_and_never_replaced() {
    let data = tempfile::tempdir().unwrap();
    let keys = SystemKeys::new(NAME, data.path()).on(NO_BUS);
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

/// A bus alone is no key store.
#[test]
fn without_a_key_store_on_the_bus_it_is_the_file_and_one_that_comes_later_changes_nothing() {
    let data = tempfile::tempdir().unwrap();
    let bus = Bus::new(data.path());
    let keys = SystemKeys::new(NAME, data.path()).on(&bus.address);
    let at = data.path().join("test.keys");
    assert_eq!(keys.lies().unwrap(), Lies::File { at: at.clone(), new: true });
    keys.put_words("one", "first").unwrap();
    let store = Store::new(&bus, false);
    assert_eq!(keys.lies().unwrap(), Lies::File { at, new: false });
    keys.put_words("two", "second").unwrap();
    assert_eq!((keys.words("one").unwrap().as_deref(), store.kept().len()), (Some("first"), 0));
}

#[test]
fn an_open_key_store_has_them_each_nova_finds_its_own_and_no_file_holds_one() {
    let data = tempfile::tempdir().unwrap();
    let bus = Bus::new(data.path());
    let store = Store::new(&bus, false);
    let of = |folder: &str| SystemKeys::new(NAME, &data.path().join(folder)).on(&bus.address);
    let (a, b) = (of("a"), of("b"));
    assert_eq!((a.lies().unwrap(), a.words("one").unwrap()), (Lies::Store, None));
    a.write("one", b"\0first").unwrap();
    a.write("one", b"\0again").unwrap();
    b.put_words("one", "of b").unwrap();
    assert_eq!(of("a").read("one").unwrap().unwrap()[..], b"\0again"[..]);
    assert_eq!((b.words("one").unwrap().as_deref(), store.kept().len()), (Some("of b"), 2));
    a.put_words("two", "second").unwrap();
    a.remove("one").unwrap();
    a.remove("one").unwrap();
    assert_eq!((a.words("one").unwrap(), a.words("two").unwrap().as_deref()), (None, Some("second")));
    for it in fs::read_dir(data.path().join("a")).unwrap().map(|it| it.unwrap().path()) {
        assert!(!fs::read_to_string(&it).unwrap().contains("second"), "{}", it.display());
    }
    a.clear().unwrap();
    assert_eq!((store.kept(), fs::read_dir(data.path().join("a")).unwrap().count()), (vec![b"of b".to_vec()], 0));
}

/// Shut, or gone with the keys in it: never new keys and never a file, until the person says so.
#[test]
fn a_shut_key_store_is_said_and_nothing_goes_elsewhere_until_the_person_wants_it() {
    let data = tempfile::tempdir().unwrap();
    let bus = Bus::new(data.path());
    let store = Store::new(&bus, true);
    let keys = SystemKeys::new(NAME, &data.path().join("a")).on(&bus.address);
    let shut = |ours| {
        assert_eq!(keys.lies().unwrap(), Lies::Shut { ours });
        assert_eq!(keys.words("one").unwrap_err(), SHUT);
        assert_eq!(keys.put_words("one", "new").unwrap_err(), SHUT);
        assert!(!data.path().join("a/test.keys").exists());
    };
    shut(false);
    store.shuts(false);
    keys.put_words("one", "first").unwrap();
    store.shuts(true);
    shut(true);
    drop(store);
    shut(true);
    keys.in_a_file().unwrap();
    assert_eq!(keys.words("one").unwrap(), None);
    keys.put_words("one", "new").unwrap();
    assert_eq!((keys.words("one").unwrap().as_deref(), mode(&data.path().join("a/test.keys"))), (Some("new"), 0o600));
}
