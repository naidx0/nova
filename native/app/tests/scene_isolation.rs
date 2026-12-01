//! Every scene renders from a clean state (layout review blocker 1): 013 leaves the composer's
//! model menu open in the App-wide overlay layer, and before scenes ran in their own processes that
//! popover was painted over every later render. A scene rendered after 013 must be byte-identical to
//! the same scene rendered alone.
#![cfg(feature = "shot")]

use std::path::{Path, PathBuf};
use std::process::Command;

fn scratch(name: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("seq-scene-isolation-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

fn run(args: &[&str]) {
    let out = Command::new(env!("CARGO_BIN_EXE_sequence")).args(args).output().expect("start sequence");
    assert!(
        out.status.success(),
        "sequence {args:?} failed: {:?}\n{}\n{}",
        out.status.code(),
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
}

fn read(p: &Path) -> Vec<u8> {
    std::fs::read(p).unwrap_or_else(|e| panic!("{}: {e}", p.display()))
}

#[test]
fn a_scene_after_013_renders_as_it_does_alone() {
    let both = scratch("both");
    let alone = scratch("alone");
    run(&["--scenes", "013,101", "--theme", "light", "--chrome", "mac", "--out", both.to_str().unwrap()]);
    run(&["--scene", "101", "--theme", "light", "--chrome", "mac", "--shot", alone.join("101.png").to_str().unwrap()]);
    let (a, b) = (read(&both.join("101.png")), read(&alone.join("101.png")));
    assert!(a == b, "101 rendered after 013 differs from 101 alone: state leaked between scenes");
    // Positive control: 013 itself shows its menu, so the two scenes really differ.
    assert_ne!(read(&both.join("013.png")), b, "013 and 101 must not render the same");
    let _ = (std::fs::remove_dir_all(&both), std::fs::remove_dir_all(&alone));
}
