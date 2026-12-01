//! The menu bar is set after the first frame, not on the way to it. AppKit fills a new main menu with its own text
//! items (Writing Tools, AutoFill, Dictation) and loads their frameworks: 10 to 16 ms on the first-frame path of every
//! launch (Nov 24 2026). Read from the real app's `--startup-report`, in a throwaway profile: the phases line is printed
//! on the first frame, so a menu bar set before it shows there as `menus`.
#![cfg(target_os = "macos")]

use std::io::{BufRead, BufReader};
use std::process::{Command, Stdio};

fn number(line: &str, key: &str) -> Option<f64> {
    line.split_whitespace().find_map(|w| w.strip_prefix(key)?.strip_prefix('=')?.parse().ok())
}

#[test]
fn the_menu_bar_is_set_after_the_first_frame() {
    let dir = std::env::temp_dir().join(format!("seq-startup-menus-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    for d in ["profile/data", "profile/crash", "home"] {
        std::fs::create_dir_all(dir.join(d)).unwrap();
    }
    std::fs::write(dir.join("profile/data/ui-settings.json"), r#"{"onboarded":true}"#).unwrap();
    let mut app = Command::new(env!("CARGO_BIN_EXE_sequence"))
        .args(["--quiet-window", "--startup-report", "--exit-after", "5"])
        .env_clear()
        .env("HOME", dir.join("home"))
        .env("PATH", "/usr/bin:/bin")
        .env("SEQUENCE_DEBUG_PROFILE", dir.join("profile"))
        .env("NOVA_CRASH_DIR", dir.join("profile/crash"))
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .expect("start sequence");
    let mut lines = Vec::new();
    for l in BufReader::new(app.stdout.take().unwrap()).lines().map_while(Result::ok) {
        let done = l.starts_with("menus_ms_since_main");
        lines.push(l);
        if done {
            break;
        }
    }
    let _ = app.kill();
    let _ = app.wait();
    let _ = std::fs::remove_dir_all(&dir);
    let all = lines.join("\n");
    let frame = lines.iter().find_map(|l| number(l, "first_frame_ms_since_main")).unwrap_or_else(|| panic!("no first frame:\n{all}"));
    let phases = lines.iter().find(|l| l.starts_with("startup_phases_ms_since_main")).unwrap_or_else(|| panic!("no phases:\n{all}"));
    assert!(number(phases, "window").is_some(), "the phases name the window: {phases}");
    assert!(!phases.contains("menus="), "the menu bar was set on the way to the first frame: {phases}");
    let menus = lines.iter().find_map(|l| number(l, "menus_ms_since_main")).unwrap_or_else(|| panic!("the menu bar was never set:\n{all}"));
    assert!(menus >= frame, "menus at {menus} ms, first frame at {frame} ms");
}
