//! A debug run's relay root (seq-peer's `local-relay-ca`): a paired real-app proof starts a relay on this machine
//! (crates/seq-peer/examples/local_relay) and names the file holding its root in [`VAR`]. Only a debug build with the
//! feature reads the variable (`iroh_net`), and only with a debug profile set; seq-peer then trusts that root alone,
//! and only for relays on a loopback address. No release build has this module.
use sequence_core::fsx::{read_capped, Capped};
use std::ffi::OsStr;
use std::path::Path;

pub const VAR: &str = "SEQUENCE_TEST_RELAY_CA";
/// A root certificate is a few hundred bytes: a larger file is not one.
const MAX: usize = 16 * 1024;

/// The root a run names (`path`, read from [`VAR`]), only while a debug profile is set (`profile`). `None`: the run
/// names none. The path is never repeated in an error.
pub fn read(path: Option<&OsStr>, profile: Option<&OsStr>) -> Result<Option<Vec<u8>>, String> {
    let Some(path) = path.filter(|p| !p.is_empty()) else {
        return Ok(None);
    };
    if profile.is_none_or(OsStr::is_empty) {
        return Err(format!(
            "{VAR} is read only in a debug profile ({} set)",
            seq_vault::DEBUG_PROFILE_VAR
        ));
    }
    match read_capped(Path::new(path), MAX) {
        Capped::Bytes(b) if !b.is_empty() => Ok(Some(b)),
        Capped::TooLarge => Err(format!(
            "{VAR} names something that is not a relay root (a folder, a device, or over {MAX} bytes)"
        )),
        _ => Err(format!("{VAR} names no readable relay root")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_root_is_read_only_when_named_and_only_in_a_debug_profile() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join("relay-ca.der");
        std::fs::write(&root, [0x30, 0x82, 0x01, 0x0a]).unwrap();
        let profile = Some(dir.path().as_os_str());
        assert_eq!(
            read(None, profile),
            Ok(None),
            "no root named: nothing changes"
        );
        assert_eq!(read(Some(OsStr::new("")), None), Ok(None));
        for no_profile in [None, Some(OsStr::new(""))] {
            let e = read(Some(root.as_os_str()), no_profile).unwrap_err();
            assert!(e.contains("debug profile"), "{e}");
        }
        assert_eq!(
            read(Some(root.as_os_str()), profile),
            Ok(Some(vec![0x30, 0x82, 0x01, 0x0a]))
        );
    }

    #[test]
    fn what_is_not_a_root_is_refused_without_repeating_its_path() {
        let dir = tempfile::tempdir().unwrap();
        let profile = Some(dir.path().as_os_str());
        let big = dir.path().join("big-root.der");
        std::fs::write(&big, vec![1u8; MAX + 1]).unwrap();
        let empty = dir.path().join("empty-root.der");
        std::fs::write(&empty, []).unwrap();
        let missing = dir.path().join("missing-root.der");
        for (named, says) in [
            (dir.path().to_path_buf(), "not a relay root"),
            (big, "not a relay root"),
            (empty, "no readable relay root"),
            (missing, "no readable relay root"),
        ] {
            let e = read(Some(named.as_os_str()), profile).unwrap_err();
            assert!(e.contains(says), "{e}");
            assert!(
                !e.contains("-root.der") && !e.contains(&*dir.path().to_string_lossy()),
                "{e}"
            );
        }
    }
}
