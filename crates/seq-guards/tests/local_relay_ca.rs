//! seq-peer's `local-relay-ca` (a debug run trusts its own relay root in place of the public ones) never reaches a
//! release build. Its module refuses to compile without debug assertions: rustc compiles that very file with the
//! feature on, both ways, so the refusal is seen to fire and the control is seen to pass.
use std::path::{Path, PathBuf};
use std::process::Command;

const GATE: &str = "crates/seq-peer/src/local_relay_ca.rs";

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

/// rustc on `file` as a library with `args`, writing only metadata into a folder removed after: whether it compiled,
/// and what it said.
fn rustc(file: &Path, tag: &str, args: &[&str]) -> (bool, String) {
    let mut cmd = Command::new(std::env::var_os("RUSTC").unwrap_or_else(|| "rustc".into()));
    // No console window flashes on Windows (CREATE_NO_WINDOW; seq-guards takes no dependencies).
    #[cfg(windows)]
    std::os::windows::process::CommandExt::creation_flags(&mut cmd, 0x0800_0000);
    let out =
        std::env::temp_dir().join(format!("seq-guards-relay-ca-{tag}-{}", std::process::id()));
    cmd.args([
        "--crate-type",
        "lib",
        "--edition",
        "2021",
        "--emit",
        "metadata",
        "--out-dir",
    ]);
    let done = cmd
        .arg(&out)
        .args(args)
        .arg(file)
        .output()
        .expect("run rustc");
    let _ = std::fs::remove_dir_all(&out);
    (
        done.status.success(),
        String::from_utf8_lossy(&done.stderr).into_owned(),
    )
}

#[test]
fn the_relay_root_option_does_not_compile_without_debug_assertions() {
    let file = root().join(GATE);
    let on = ["--cfg", "feature=\"local-relay-ca\""];
    let (built, said) = rustc(
        &file,
        "release",
        &[&on[..], &["-C", "debug-assertions=off"]].concat(),
    );
    assert!(
        !built && said.contains("for debug builds only"),
        "RULE local-relay-ca: a build without debug assertions compiled seq-peer's `local-relay-ca`, so a release \
         build could trust a run's own relay root. FIX: keep the compile_error! in {GATE}.\n{said}"
    );
    let (built, said) = rustc(
        &file,
        "debug",
        &[&on[..], &["-C", "debug-assertions=on"]].concat(),
    );
    assert!(
        built,
        "with debug assertions the feature compiles (the control):\n{said}"
    );
    let (built, said) = rustc(&file, "plain", &["-C", "debug-assertions=off"]);
    assert!(
        built,
        "a release build without the feature compiles:\n{said}"
    );
}
