//! Reviewer tests for PR 1173 (issue 1170), adopted unchanged: the cases that pin `Paths::under`'s short data folder
//! (never temp itself, one per root, never shared between roots). Compiled into the lib's tests from `boot.rs` (they
//! read private items); this folder has no `main.rs`, so cargo does not build it as a test target of its own.
use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use super::*;
use crate::testing::TestDir;

fn euid() -> u32 {
    unsafe { libc::geteuid() }
}

fn canon(p: &Path) -> PathBuf {
    std::fs::canonicalize(p).unwrap_or_else(|_| p.to_path_buf())
}

/// A root under the private guard `base` whose `<root>/app/approvals.sock` is exactly `n` bytes.
fn root_with_beside(base: &Path, n: usize) -> PathBuf {
    let want = n - "/app/approvals.sock".len();
    let have = base.as_os_str().len() + 1;
    assert!(want > have, "the temp root {} is too long to place a {n}-byte socket", base.display());
    let root = base.join("r".repeat(want - have));
    assert_eq!(root.join("app").join("approvals.sock").as_os_str().len(), n);
    root
}

/// Private to this user (0700, ours, a real dir, not a symlink).
fn assert_private(d: &Path) {
    let m = std::fs::symlink_metadata(d).unwrap_or_else(|e| panic!("{} is there: {e}", d.display()));
    assert!(m.file_type().is_dir(), "{} is a real folder", d.display());
    assert_eq!(m.uid(), euid(), "{} is ours", d.display());
    assert_eq!(m.mode() & 0o077, 0, "{} is closed to group and others: {:o}", d.display(), m.mode());
}

/// Not the shared temp folder itself, and not a folder directly in it that another root also gets.
fn assert_not_shared_temp(socket: &Path) {
    let temp = canon(&std::env::temp_dir());
    for a in socket.ancestors().skip(1).take(2) {
        assert_ne!(canon(a), temp, "the socket {} sits in its own folder, never directly in temp", socket.display());
    }
}

#[test]
fn rev1173_boundary_103_keeps_root_data_and_the_socket_beside_the_store() {
    let base = TestDir::new("b");
    let root = root_with_beside(&base, 103);
    let p = Paths::under(&root);
    assert_eq!(p.data, root.join("data"), "at 103 bytes the data folder stays under the root");
    assert_eq!(approvals_socket(&p.store, &p.data), p.store.join("approvals.sock"));
}

#[test]
fn rev1173_boundary_104_gives_a_short_private_data_folder() {
    let base = TestDir::new("b");
    let root = root_with_beside(&base, 104);
    let p = Paths::under(&root);
    assert_ne!(p.data, root.join("data"), "at 104 bytes the boot gets a short data folder of its own");
    assert_private(&p.data);
    let s = approvals_socket(&p.store, &p.data);
    assert!(s.as_os_str().len() < 104, "{} fits", s.display());
    assert!(s.starts_with(&p.data), "{} is inside the boot's data folder {}", s.display(), p.data.display());
    assert_private(s.parent().unwrap());
    assert_not_shared_temp(&s);
}

#[test]
fn rev1173_one_short_folder_per_root_across_threads_and_none_shared_between_roots() {
    let base = TestDir::new("c");
    let root = base.join("l".repeat(100));
    let other = base.join("m".repeat(100));
    let gate = Arc::new(std::sync::Barrier::new(8));
    let got: Vec<PathBuf> = (0..8)
        .map(|_| {
            let (root, gate) = (root.clone(), gate.clone());
            std::thread::spawn(move || {
                gate.wait();
                Paths::under(&root).data
            })
        })
        .collect::<Vec<_>>()
        .into_iter()
        .map(|h| h.join().unwrap())
        .collect();
    assert!(got.iter().all(|d| d == &got[0]), "one root, one data folder: {got:?}");
    assert_ne!(got[0], root.join("data"));
    let o = Paths::under(&other).data;
    assert_ne!(o, got[0], "two roots never share a data folder");
    assert_private(&got[0]);
    assert_private(&o);
}
