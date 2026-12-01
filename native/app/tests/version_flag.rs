//! `sequence --version` prints one line naming the build commit and exits at once, with no window: scripts/install-local.sh
//! reads it from the installed Nova.app to say which build macOS will open.
use std::process::Command;
use std::time::{Duration, Instant};

#[test]
fn the_version_flag_prints_the_build_and_exits_without_a_window() {
    let t = Instant::now();
    let run = Command::new(env!("CARGO_BIN_EXE_sequence")).arg("--version").output().expect("start sequence");
    assert!(run.status.success(), "{run:?}");
    let out = String::from_utf8_lossy(&run.stdout);
    let want = format!("Nova {} (", env!("CARGO_PKG_VERSION"));
    assert!(out.starts_with(&want) && out.trim_end().ends_with(')') && out.lines().count() == 1, "{out:?}");
    assert!(t.elapsed() < Duration::from_secs(10), "it exits at once, it does not open the app");
}
