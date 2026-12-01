//! Issue 779: the shot runner is the `sequence` binary itself. Asked for a shot on a build without
//! `--features shot` it must fail loudly — a non-zero exit and one line naming the build flag —
//! instead of exiting 0 with no PNG, which let a lane believe it had evidence.
use std::path::PathBuf;
use std::process::Command;

fn scratch(name: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("seq-shot-feature-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

/// No `shot` feature: every render request exits non-zero, names `--features shot`, writes no PNG.
#[cfg(not(feature = "shot"))]
#[test]
fn a_shot_request_without_the_feature_fails_loudly() {
    let dir = scratch("gate");
    let png = dir.join("101.png");
    let shots = dir.join("shots");
    for args in [
        vec!["--scene".to_string(), "101".into(), "--shot".into(), png.to_string_lossy().into_owned()],
        vec!["--scenes".into(), "101".into(), "--out".into(), shots.to_string_lossy().into_owned()],
    ] {
        let run = Command::new(env!("CARGO_BIN_EXE_sequence")).args(&args).output().expect("start sequence");
        assert!(!run.status.success(), "sequence {args:?} exited 0 without the shot feature");
        let err = String::from_utf8_lossy(&run.stderr);
        assert!(err.contains("--features shot"), "the failure must name the build flag: {err}");
    }
    assert!(!png.exists(), "a shot request must not write a PNG without the feature");
    let stray: Vec<_> = std::fs::read_dir(&shots).map(|rd| rd.filter_map(|e| e.ok()).collect()).unwrap_or_default();
    assert!(stray.is_empty(), "--scenes must not write renders without the feature: {stray:?}");
    let _ = std::fs::remove_dir_all(&dir);
}

/// With `shot`: the same request writes a non-empty PNG.
#[cfg(feature = "shot")]
#[test]
fn a_shot_request_with_the_feature_writes_a_png() {
    let dir = scratch("render");
    let png = dir.join("101.png");
    let run = Command::new(env!("CARGO_BIN_EXE_sequence"))
        .args(["--scene", "101", "--theme", "light", "--chrome", "mac", "--shot"])
        .arg(&png)
        .output()
        .expect("start sequence");
    assert!(run.status.success(), "sequence --shot failed: {}", String::from_utf8_lossy(&run.stderr));
    let len = std::fs::metadata(&png).map(|m| m.len()).unwrap_or_else(|e| panic!("{}: {e}", png.display()));
    assert!(len > 0, "the PNG must be non-empty");
    let _ = std::fs::remove_dir_all(&dir);
}
