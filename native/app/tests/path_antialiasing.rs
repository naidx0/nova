//! Pilot marks have soft edges (owner, Nov 5: "huge render issues, it doesn't look crisp whatsoever").
//! GPUI drew paths through 4x MSAA, which this PC's RTX 2060 SUPER resolved to one sample per pixel, so a
//! mark's edge was a staircase of ink and surface. Paths now rasterize at 2x and sample down
//! (native/vendor/README.md). Renders scene 102 offscreen through the real DirectX renderer.
#![cfg(feature = "shot")]

use std::collections::HashSet;
use std::process::Command;

#[test]
fn a_pilot_marks_edge_blends_into_the_surface() {
    let dir = std::env::temp_dir().join(format!("seq-path-aa-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let out = dir.join("102.png");
    let run = Command::new(env!("CARGO_BIN_EXE_sequence"))
        .args(["--scene", "102", "--theme", "light", "--chrome", "mac", "--shot", out.to_str().unwrap()])
        .output()
        .expect("start sequence");
    assert!(run.status.success(), "render failed: {}", String::from_utf8_lossy(&run.stderr));
    let img = image::open(&out).expect("read the render").to_rgb8();

    // Scout's ink in the light theme: only its marks use it.
    let ink = gpui::Rgba::from(nova_kit::Theme::for_mode(nova_kit::Mode::Light).scout);
    let ink = [ink.r, ink.g, ink.b].map(|c| (c * 255.0).round() as i32);
    let solid = |x: u32, y: u32| img.get_pixel(x, y).0.iter().zip(ink).all(|(&a, b)| (a as i32 - b).abs() <= 3);
    let (w, h) = img.dimensions();
    let (mut inked, mut edge) = (0, HashSet::new());
    for y in 1..h - 1 {
        for x in 1..w - 1 {
            if !solid(x, y) {
                continue;
            }
            inked += 1;
            for (nx, ny) in [(x - 1, y), (x + 1, y), (x, y - 1), (x, y + 1)] {
                if !solid(nx, ny) {
                    edge.insert(img.get_pixel(nx, ny).0);
                }
            }
        }
    }
    assert!(inked > 400, "positive control: 102 draws Scout's marks ({inked} ink pixels)");
    // An aliased edge steps straight to the surface: about 5 colours (two surfaces, the eye, the row fills).
    assert!(edge.len() >= 12, "Scout's mark edges should blend into the surface; {} distinct edge colours", edge.len());
    let _ = std::fs::remove_dir_all(&dir);
}
