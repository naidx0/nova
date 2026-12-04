//! A debug build of the app opens only a throwaway profile: started without SEQUENCE_DEBUG_PROFILE it says so in one
//! sentence and exits before it opens any store, folder or keychain. A bare run of a dev build had opened the person's
//! real profile and upgraded its store. Control: with SEQUENCE_DEBUG_PROFILE set to a folder it starts.
//!
//! Each run here keeps SEQUENCE_DEBUG_PORT set: without a profile the vault then refuses every call (it never falls back
//! to the OS credential store), so even a build without the guard cannot reach the keychain from this test.
#![cfg(debug_assertions)]

use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};
use std::time::{Duration, Instant};

fn world(tag: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("seq-debug-guard-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    for d in ["home", "crash"] {
        std::fs::create_dir_all(dir.join(d)).unwrap();
    }
    dir
}

/// The app with only a throwaway home (every variable a platform reads it from), bounded by --exit-after.
fn run(dir: &Path, profile: Option<&Path>) -> (Output, Duration) {
    let home = dir.join("home");
    let mut c = Command::new(env!("CARGO_BIN_EXE_sequence"));
    c.args(["--quiet-window", "--exit-after", "4"])
        .env_clear()
        .env("PATH", std::env::var_os("PATH").unwrap_or_default())
        .env("HOME", &home)
        .env("USERPROFILE", &home)
        .env("APPDATA", home.join("AppData/Roaming"))
        .env("LOCALAPPDATA", home.join("AppData/Local"))
        .env("XDG_DATA_HOME", home.join(".local/share"))
        .env("XDG_CONFIG_HOME", home.join(".config"))
        .env("SEQUENCE_DEBUG_PORT", "1")
        .env("NOVA_CRASH_DIR", dir.join("crash"))
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    if let Some(root) = std::env::var_os("SystemRoot") {
        c.env("SystemRoot", root);
    }
    if let Some(p) = profile {
        c.env("SEQUENCE_DEBUG_PROFILE", p);
    }
    let t = Instant::now();
    let out = c.output().expect("start sequence");
    (out, t.elapsed())
}

fn files_under(dir: &Path) -> Vec<PathBuf> {
    let mut out = vec![];
    let mut stack = vec![dir.to_path_buf()];
    while let Some(d) = stack.pop() {
        for e in std::fs::read_dir(&d).into_iter().flatten().flatten() {
            let p = e.path();
            if p.is_dir() {
                stack.push(p.clone());
            }
            out.push(p);
        }
    }
    out
}

#[test]
fn a_debug_build_without_a_debug_profile_refuses_before_it_opens_anything() {
    let dir = world("refused");
    let (out, took) = run(&dir, None);
    let err = String::from_utf8_lossy(&out.stderr);
    let made = files_under(&dir.join("home"));
    let _ = std::fs::remove_dir_all(&dir);
    assert_eq!(out.status.code(), Some(2), "it refuses: {err}");
    assert!(err.contains("SEQUENCE_DEBUG_PROFILE"), "it says how to run it: {err}");
    assert_eq!(err.trim().lines().count(), 1, "one sentence: {err}");
    assert!(made.is_empty(), "nothing was opened or made in the home: {made:?}");
    assert!(took < Duration::from_secs(3), "it exits at once, before the window: {took:?}");
}

#[test]
fn control_a_debug_build_with_a_debug_profile_starts() {
    let dir = world("profile");
    let profile = dir.join("profile");
    std::fs::create_dir_all(profile.join("data")).unwrap();
    std::fs::write(profile.join("data/ui-settings.json"), r#"{"onboarded":true}"#).unwrap();
    let (out, _) = run(&dir, Some(&profile));
    let err = String::from_utf8_lossy(&out.stderr).to_string();
    let made = files_under(&profile);
    let _ = std::fs::remove_dir_all(&dir);
    assert!(!err.contains("debug build"), "not refused: {err}");
    assert!(made.len() > 2, "the app opened its throwaway profile: {made:?}; {err}");
}
