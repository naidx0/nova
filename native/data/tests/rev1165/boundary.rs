//! Reviewer test for PR 1165 (issue 1162), adopted for 1170: the 104-byte check on the short socket path holds at its
//! boundary. Compiled into the lib's tests from `boot.rs` (it reads crate-private paths); this folder has no
//! `main.rs`, so cargo does not build it as a test target of its own.
//! Changes from the reviewer's file, the 103/104 assertions untouched: the private-scratch-temp check runs when
//! `REV1157_TMP` is set (the reviewer's run), so the test also runs in the crate's plain `cargo test`; and each data
//! folder is inside a fresh TestDir instead of a fixed name in the shared temp folder, so two runs never race.
use std::path::PathBuf;

/// The 104-byte rule on the short path, at its boundary: a data folder whose `s/<hash>.sock` is 103 bytes is used (and
/// its folder made 0700); at 104 it is refused, the long store path is kept and NOTHING is created under the data
/// folder.
#[test]
fn rev1165_the_short_path_is_used_at_103_bytes_and_refused_at_104() {
    use std::os::unix::fs::MetadataExt;
    // Normalized: macOS's `TMPDIR` ends in `/`, which `join` does not repeat.
    let tmp: PathBuf = std::env::temp_dir().components().collect();
    if let Some(scratch) = std::env::var_os("REV1157_TMP").map(PathBuf::from) {
        assert_eq!(scratch.components().collect::<PathBuf>(), tmp, "private scratch temp");
    }
    let store = tmp.join("l".repeat(90)).join("app");
    let tail = "/s/0123456789abcdef.sock".len();
    for (total, used) in [(103usize, true), (104, false)] {
        // A fresh private folder per run (TestDir), so two runs at once never share the data folder.
        let base = crate::testing::TestDir::new(format!("d{total}"));
        let data = base.join("d".repeat(total - tail - base.as_os_str().len() - 1));
        crate::testing::create_private(&data).unwrap();
        assert_eq!(crate::boot::short_socket_path(&store, &data).as_os_str().len(), total);
        let got = crate::boot::approvals_socket(&store, &data);
        if used {
            assert_eq!(got, crate::boot::short_socket_path(&store, &data), "{total}: the short path is used");
            let m = std::fs::symlink_metadata(data.join("s")).unwrap();
            assert_eq!(m.mode() & 0o777, 0o700, "{total}: its folder is private");
        } else {
            assert_eq!(got, store.join("approvals.sock"), "{total}: refused, the long path is kept");
            assert!(std::fs::symlink_metadata(data.join("s")).is_err(), "{total}: nothing is made in the data folder");
        }
        std::fs::remove_dir_all(&data).unwrap();
    }
}
