//! Memory at rest (AGENTS.md "Budgets", 70 MB): GPUI rasterized paths into a texture the size of the whole window,
//! 2808 x 1728 BGRA at 2x (19.4 MB), held from the first frame for the life of the window. It now covers only the
//! paths' area (vendor/gpui-pre-apple metal_renderer.rs `ensure_path_textures`). Measured Nov 24 2026, onboarded,
//! release: physical footprint 83.4 to 63.8 MB, "Owned physical footprint (unmapped) (graphics)" 22 MB to 2.2 MB.
//! Reads macOS `footprint` on the real app at rest, in a throwaway profile.
#![cfg(target_os = "macos")]

use std::io::{BufRead, BufReader};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

/// The app's GPU memory that no window drawable holds, in KB, from `footprint`'s category table.
fn unmapped_graphics_kb(pid: u32) -> u64 {
    let out = Command::new("footprint").arg(pid.to_string()).output().expect("run footprint");
    let text = String::from_utf8_lossy(&out.stdout);
    let line = text
        .lines()
        .find(|l| l.trim_end().ends_with("Owned physical footprint (unmapped) (graphics)"))
        .unwrap_or_else(|| panic!("no unmapped graphics row in footprint output:\n{text}"));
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
fn path_textures_at_rest_cover_the_paths_not_the_window() {
    let dir = std::env::temp_dir().join(format!("seq-path-footprint-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    for d in ["profile/data", "profile/crash", "home"] {
        std::fs::create_dir_all(dir.join(d)).unwrap();
    }
    std::fs::write(dir.join("profile/data/ui-settings.json"), r#"{"onboarded":true}"#).unwrap();
    let mut app = Command::new(env!("CARGO_BIN_EXE_sequence"))
        .args(["--quiet-window", "--startup-report"])
        .env_clear()
        .env("HOME", dir.join("home"))
        .env("PATH", "/usr/bin:/bin")
        .env("SEQUENCE_DEBUG_PROFILE", dir.join("profile"))
        .env("NOVA_CRASH_DIR", dir.join("profile/crash"))
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .expect("start sequence");
    // The startup report prints once the first frame is presented: the home page, with its paths, is on screen.
    let mut lines = BufReader::new(app.stdout.take().unwrap()).lines();
    let start = Instant::now();
    let presented = lines.by_ref().map_while(Result::ok).any(|l| l.contains("first_frame_ms_since_process_start"));
    std::thread::sleep(Duration::from_secs(3)); // let the frames after the first settle
    let kb = unmapped_graphics_kb(app.id());
    let _ = app.kill();
    let _ = app.wait();
    let _ = std::fs::remove_dir_all(&dir);
    assert!(presented, "the app presented a frame ({:?})", start.elapsed());
    // The atlases alone are about 2 MB; one full-window path texture added 19.4 MB.
    assert!(kb < 8 * 1024, "GPU memory outside the drawables at rest is {kb} KB; a full-window path texture is back");
}
