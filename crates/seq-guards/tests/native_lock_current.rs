//! native/Cargo.lock matches the native manifests, so `--locked` builds (native-macos.yml, release.yml) do
//! not refuse it. On Nov 12 the lock lacked seq-peer's `zeroize`: every local build added the line, every
//! lane reverted it, and the `--locked` release builds were red on main.
//!
//! `cargo update --workspace --locked` resolves the workspace members against the lock without writing it
//! and fails with "cannot update the lock file" when the lock would change. It reads only the package index,
//! never crate sources, so it also works on a runner that has not fetched native/ (the CI security job).
//! It is tried offline first; only when that fails for another reason (an empty cargo home) does it go online.
use std::path::Path;
use std::process::{Command, Output};

const STALE: &str = "cannot update the lock file";

fn update(offline: bool) -> Output {
    let native = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../native");
    let cargo = std::env::var("CARGO").unwrap_or_else(|_| "cargo".into());
    let mut cmd = Command::new(cargo);
    cmd.current_dir(&native).args([
        "update",
        "--manifest-path",
        "Cargo.toml",
        "--workspace",
        "--locked",
    ]);
    if offline {
        cmd.arg("--offline");
    }
    // No console window flashes on Windows (CREATE_NO_WINDOW; seq-guards takes no dependencies).
    #[cfg(windows)]
    std::os::windows::process::CommandExt::creation_flags(&mut cmd, 0x0800_0000);
    cmd.output().expect("run cargo update")
}

#[test]
fn the_native_lock_matches_its_manifests() {
    let mut out = update(true);
    let err = |o: &Output| String::from_utf8_lossy(&o.stderr).into_owned();
    if !out.status.success() && !err(&out).contains(STALE) {
        out = update(false);
    }
    let stderr = err(&out);
    assert!(
        !stderr.contains(STALE),
        "native/Cargo.lock is stale: run `cargo update --workspace` in native/ and commit the lock.\n{stderr}"
    );
    assert!(
        out.status.success(),
        "could not check native/Cargo.lock (registry or network, not the lock):\n{stderr}"
    );
}
