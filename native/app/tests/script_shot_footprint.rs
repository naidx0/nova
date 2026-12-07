//! A scripted run's `shot` leaves at most one frame of pixels behind. The window's RGBA (19.4 MB at 1404 x 864, 2x)
//! and an RGB copy of it (14.6 MB) were both freed when the step returned, and macOS malloc keeps freed large blocks
//! resident in its cache for 20 to 60 s; `malloc_zone_pressure_relief` does not return them. A run that reads idle
//! memory soon after a shot read both: perfbase's 5,000-row thread showed 32.4 MB of "MALLOC_LARGE (empty)" in `vmmap`
//! in before and after builds alike. The RGB is now made in the RGBA's own buffer (script.rs `rgb_in_place`), so one
//! block is left, not two. Reads macOS `footprint` on the real app, in a throwaway profile, before the shot and after.
#![cfg(all(target_os = "macos", feature = "shot"))]

use std::io::{BufRead, BufReader};
use std::process::{Command, Stdio};
use std::time::Duration;

/// The app's MALLOC_LARGE in KB (dirty, which a freed block in malloc's cache still is), from `footprint`'s table.
fn malloc_large_kb(pid: u32) -> u64 {
    let out = Command::new("footprint").arg(pid.to_string()).output().expect("run footprint");
    let text = String::from_utf8_lossy(&out.stdout);
    let Some(line) = text.lines().find(|l| l.trim_end().ends_with(" MALLOC_LARGE")) else {
        return 0;
    };
    let mut it = line.split_whitespace();
    let (n, unit) = (it.next().unwrap(), it.next().unwrap());
    let n: f64 = n.parse().unwrap();
    (match unit {
        "B" => n / 1024.0,
        "KB" => n,
        "MB" => n * 1024.0,
        "GB" => n * 1024.0 * 1024.0,
        u => panic!("unit {u} in {line}"),
    }) as u64
}

#[test]
fn a_script_shot_leaves_at_most_one_frame_of_pixels() {
    let dir = std::env::temp_dir().join(format!("seq-shot-footprint-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    for d in ["profile/data", "profile/crash", "home", "shots"] {
        std::fs::create_dir_all(dir.join(d)).unwrap();
    }
    std::fs::write(dir.join("profile/data/ui-settings.json"), r#"{"onboarded":true}"#).unwrap();
    std::fs::write(dir.join("script.txt"), "wait 1500\nshot a\nwait 6000\nquit\n").unwrap();
    let mut app = Command::new(env!("CARGO_BIN_EXE_sequence"))
        .env_clear()
        .env("HOME", dir.join("home"))
        .env("PATH", "/usr/bin:/bin")
        .env("SEQUENCE_DEBUG_PROFILE", dir.join("profile"))
        .env("SEQUENCE_DATA", dir.join("profile/data"))
        .env("NOVA_CRASH_DIR", dir.join("profile/crash"))
        .env("SEQUENCE_SCRIPT", dir.join("script.txt"))
        .env("SEQUENCE_SCRIPT_OUT", dir.join("shots"))
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .spawn()
        .expect("start sequence");
    // The runner prints `script <n>: <step>` as each step ends.
    let (mut before, mut after) = (None, None);
    for line in BufReader::new(app.stderr.take().unwrap()).lines().map_while(Result::ok) {
        if line.starts_with("script 1: WaitMs") {
            before = Some(malloc_large_kb(app.id()));
        } else if line.starts_with("script 2: Shot") {
            std::thread::sleep(Duration::from_secs(2));
            after = Some(malloc_large_kb(app.id()));
            break;
        } else if line.contains("failed") {
            break;
        }
    }
    let _ = app.kill();
    let _ = app.wait();
    let wrote = dir.join("shots/a.png").exists();
    let _ = std::fs::remove_dir_all(&dir);
    let (Some(before), Some(after)) = (before, after) else { panic!("the script did not run to its shot") };
    assert!(wrote, "the shot wrote its PNG");
    // One RGBA frame is 18.5 MiB; with its RGB copy beside it the shot left 32 MiB.
    let grew = after.saturating_sub(before);
    assert!(grew < 24 * 1024, "MALLOC_LARGE grew {grew} KB over a shot ({before} to {after} KB): more than one frame of pixels stayed");
}
