//! Test builds only: the `testing` feature, which every crate that links seq-vault switches on in its dev-dependencies
//! (`crates/seq-guards/tests/vault_isolation.rs` checks that), and seq-vault's own tests. Where [`crate::backend`]
//! would answer the OS credential store, a test process keeps its secrets in a throwaway store of its own instead, so a
//! local test run never reads, writes or deletes anything in the person's keychain. A fresh unsigned test binary is a
//! new program to the macOS Keychain: a test that reached it raised a dialog, stalled an unattended run, and could
//! touch the person's own items. Nothing is written to the environment: the folder is chosen once per process.
//!
//! [`OS_KEYRING_VAR`] set to `1` keeps the OS store (CI's macOS job, for the tests it runs against the real keyring).
//! A shipped build never has this module: the packaged binaries are checked for [`MARKER`] (scripts/test-switch-check.mjs)
//! and refuse to compile in release with it (`seq_vault::TEST_SWITCH`).
use super::{Backend, PROFILE_DIR};
use std::ffi::OsStr;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::OnceLock;

/// Set to `1`, a test build keeps the OS credential store.
pub const OS_KEYRING_VAR: &str = "SEQUENCE_TEST_OS_KEYRING";
/// The throwaway folder's name prefix, and the string the release check looks for in a packaged binary.
pub const MARKER: &str = "seq-vault-test-store";

/// The backend a test build uses: `b`, except where `b` is the OS store and `os_keyring` is not `1`, where it is the
/// test-only store in `profile()` (or a refusal, never the OS store, when that folder could not be made).
pub fn choose(
    b: Backend,
    os_keyring: Option<&OsStr>,
    profile: impl FnOnce() -> Result<PathBuf, String>,
) -> Backend {
    match b {
        Backend::Os if os_keyring != Some(OsStr::new("1")) => match profile() {
            Ok(dir) => Backend::Profile(dir.join(PROFILE_DIR)),
            Err(why) => Backend::Refused(why),
        },
        b => b,
    }
}

static PROFILE: OnceLock<Result<PathBuf, String>> = OnceLock::new();

extern "C" {
    fn atexit(f: extern "C" fn()) -> std::os::raw::c_int;
}

extern "C" fn sweep() {
    if let Some(Ok(dir)) = PROFILE.get() {
        let _ = std::fs::remove_dir_all(dir);
    }
}

/// This process's throwaway profile, made on first use and removed when the process exits.
pub fn profile() -> Result<PathBuf, String> {
    PROFILE
        .get_or_init(|| {
            let dir = make_in(&std::env::temp_dir()).map_err(|e| {
                format!("the test build's throwaway secret store could not be made: {e}")
            })?;
            // SAFETY: registers a plain function that only removes this folder; it runs once, at exit.
            unsafe { atexit(sweep) };
            Ok(dir)
        })
        .clone()
}

/// A new private folder in `root`: an unguessable name, made by one `mkdir` that fails rather than reuse or follow
/// anything already there, owner-only (0700) on Unix.
pub fn make_in(root: &Path) -> std::io::Result<PathBuf> {
    static NEXT: AtomicU64 = AtomicU64::new(0);
    let mut last = None;
    for _ in 0..16 {
        let d = root.join(format!(
            "{MARKER}-{}-{}-{:016x}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed),
            unguessable()
        ));
        #[cfg(unix)]
        let b = {
            let mut b = std::fs::DirBuilder::new();
            std::os::unix::fs::DirBuilderExt::mode(&mut b, 0o700);
            b
        };
        #[cfg(not(unix))]
        let b = std::fs::DirBuilder::new();
        match b.create(&d) {
            Ok(()) => return Ok(d),
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => last = Some(e),
            Err(e) => return Err(e),
        }
    }
    Err(last.unwrap_or_else(|| std::io::Error::other("no free name")))
}

/// 64 bits from the standard library's randomly keyed hasher, so no one can make the folder's name first.
fn unguessable() -> u64 {
    use std::hash::{BuildHasher, Hasher};
    std::collections::hash_map::RandomState::new()
        .build_hasher()
        .finish()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tmp(tag: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("seq-vault-switch-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn only_the_os_store_is_swapped_and_only_without_the_ask_for_the_real_keyring() {
        let dir = std::env::temp_dir().join("seq-vault-switch-profile");
        let p = || Ok(dir.clone());
        let mine = Backend::Profile(dir.join(PROFILE_DIR));
        assert_eq!(choose(Backend::Os, None, p), mine);
        assert_eq!(
            choose(Backend::Os, Some(OsStr::new("0")), p),
            mine,
            "only 1 keeps the OS store"
        );
        assert_eq!(
            choose(Backend::Os, Some(OsStr::new("1")), p),
            Backend::Os,
            "the real keyring, asked for"
        );
        let set = Backend::Profile(PathBuf::from("/set/test-only-vault"));
        assert_eq!(
            choose(set.clone(), None, p),
            set,
            "a profile the run set is kept"
        );
        let refused = Backend::Refused("port alone".into());
        assert_eq!(
            choose(refused.clone(), None, p),
            refused,
            "a refusal stays a refusal"
        );
        assert!(
            matches!(choose(Backend::Os, None, || Err("no temp folder".into())), Backend::Refused(w) if w.contains("no temp folder")),
            "no folder: refused, never the OS store"
        );
    }

    #[test]
    fn the_folder_is_new_private_and_never_one_someone_left() {
        let root = tmp("make");
        let a = make_in(&root).unwrap();
        let b = make_in(&root).unwrap();
        assert_ne!(a, b, "a new name each time");
        let name = a.file_name().unwrap().to_string_lossy().into_owned();
        assert!(
            name.starts_with(MARKER) && name.len() > MARKER.len() + 16,
            "{name}"
        );
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = std::fs::metadata(&a).unwrap().permissions().mode() & 0o777;
            assert_eq!(mode, 0o700, "{mode:o}");
        }
        let _ = std::fs::remove_dir_all(&root);
    }

    /// Nothing in a test-only store is readable by other users: the folder, its README and each item (Unix modes).
    #[cfg(unix)]
    #[test]
    fn a_test_only_store_is_owner_only() {
        use crate::Store;
        use std::os::unix::fs::PermissionsExt;
        let root = tmp("modes");
        let store = crate::ProfileStore::new(root.join(PROFILE_DIR));
        let n = crate::connector_name("modes-test", "TOKEN").unwrap();
        store.put(&n, b"v").unwrap();
        let mode = |p: &Path| std::fs::metadata(p).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode(&root.join(PROFILE_DIR)), 0o700);
        assert_eq!(
            mode(&root.join(PROFILE_DIR).join(crate::profile::README)),
            0o600,
            "the README"
        );
        assert_eq!(mode(&store.file(&n)), 0o600, "an item");
        let _ = std::fs::remove_dir_all(&root);
    }

    /// This test build's own store: a store built with no engine and no debug variable is the throwaway one, in a folder
    /// this process made. Only the backend value is read; the OS store is never called.
    #[test]
    fn a_store_built_in_a_test_build_is_the_throwaway_one() {
        let var = |k| std::env::var_os(k);
        let plain = var(crate::DEBUG_PROFILE_VAR).is_none() && var(crate::DEBUG_PORT_VAR).is_none();
        if var(OS_KEYRING_VAR).as_deref() == Some(OsStr::new("1")) {
            assert_eq!(crate::backend(), Backend::Os, "the real keyring, asked for");
            return;
        }
        assert_ne!(crate::backend(), Backend::Os);
        if !plain {
            eprintln!(
                "a debug variable is set: the run's own profile is used, as in any debug run"
            );
            return;
        }
        let dir = profile().expect("the throwaway profile");
        assert_eq!(crate::backend(), Backend::Profile(dir.join(PROFILE_DIR)));
        assert_eq!(profile().unwrap(), dir, "one folder per process");
        let store = crate::default_store();
        crate::connector_store_in(&*store, "switch-test", "TOKEN", "kept-here").unwrap();
        assert!(
            dir.join(PROFILE_DIR).is_dir(),
            "the secret went to the throwaway folder"
        );
        assert_eq!(
            crate::connector_load_from(&*store, "switch-test", "TOKEN"),
            Ok(Some("kept-here".into()))
        );
    }
}
