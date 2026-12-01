//! A run with fake agent CLIs on PATH is refused unless it has a data folder of its own: their replies would otherwise
//! land as chats in the person's real store. Every call here sets HOME and USERPROFILE to a temp folder, so even a
//! build without the guard can only write there.
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

struct Tmp(PathBuf);
impl Tmp {
    fn new(tag: &str) -> Tmp {
        let p = std::env::temp_dir().join(format!("seqd-fakeguard-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&p);
        std::fs::create_dir_all(&p).unwrap();
        Tmp(p)
    }
}
impl Drop for Tmp {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn fake_bins() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/fixtures/fake-bins")
}

/// `seqd ticket list` as a person's shell would start it: no data folder, no store path, a throwaway home.
fn seqd(home: &Path, fakes_on_path: bool, extra: &[(&str, &Path)]) -> Output {
    let mut c = Command::new(env!("CARGO_BIN_EXE_seqd"));
    sequence_core::process::hide_console(&mut c);
    for k in [
        "SEQUENCE_DB",
        "SEQUENCE_DATA",
        "SEQ_FAKES",
        "SEQUENCE_FAKE_AGENT",
    ] {
        c.env_remove(k);
    }
    c.env("HOME", home).env("USERPROFILE", home);
    if fakes_on_path {
        let old = std::env::var_os("PATH").unwrap_or_default();
        let mut dirs = vec![fake_bins()];
        dirs.extend(std::env::split_paths(&old));
        c.env("PATH", std::env::join_paths(dirs).unwrap());
    }
    for (k, v) in extra {
        c.env(k, v);
    }
    c.args(["ticket", "list", "--json"]);
    c.output().unwrap()
}

fn said(o: &Output) -> String {
    format!(
        "{}{}",
        String::from_utf8_lossy(&o.stdout),
        String::from_utf8_lossy(&o.stderr)
    )
}

#[test]
fn fakes_on_path_without_a_data_folder_are_refused_before_anything_is_written() {
    let t = Tmp::new("refuse");
    let o = seqd(&t.0, true, &[]);
    assert!(!o.status.success(), "{}", said(&o));
    let text = said(&o);
    assert!(
        text.contains("Refusing to start")
            && text.contains("SEQUENCE_DATA")
            && text.contains("fake"),
        "a plain error that names the fix: {text}"
    );
    assert!(
        !t.0.join(".sequence").exists(),
        "the default data folder was created"
    );
}

#[test]
fn the_fake_switch_alone_is_refused_too() {
    let t = Tmp::new("switch");
    let o = seqd(&t.0, false, &[("SEQ_FAKES", Path::new("1"))]);
    assert!(!o.status.success(), "{}", said(&o));
    assert!(!t.0.join(".sequence").exists());
}

#[test]
fn fakes_with_a_data_folder_of_their_own_run() {
    let t = Tmp::new("own");
    let data = t.0.join("own-data");
    let o = seqd(&t.0, true, &[("SEQUENCE_DATA", &data)]);
    assert!(o.status.success(), "{}", said(&o));
    assert!(
        data.join("sequence.db").exists(),
        "the store is in the folder it was given"
    );
    assert!(!t.0.join(".sequence").exists());
}

#[test]
fn without_fakes_the_default_folder_is_still_the_default() {
    let t = Tmp::new("plain");
    let o = seqd(&t.0, false, &[]);
    assert!(o.status.success(), "{}", said(&o));
    assert!(t.0.join(".sequence").join("sequence.db").exists());
}
