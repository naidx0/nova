//! Memory at rest (AGENTS.md "Budgets", 70 MB): GPUI rasterized paths into a texture the size of the whole window,
//! 2808 x 1728 BGRA at 2x (19.4 MB), held from the first frame for the life of the window. It now covers only the
//! paths' area (vendor/gpui-pre-apple metal_renderer.rs `ensure_path_textures`). Measured Nov 24 2026, onboarded,
//! release: physical footprint 83.4 to 63.8 MB, "Owned physical footprint (unmapped) (graphics)" 22 MB to 2.2 MB.
//! Reads macOS `footprint` on the real app at rest, in a throwaway profile.
//!
//! Windows did the same, at twice the window on each axis (supersampled paths): 132.7 MB at 4K, held until the window
//! resized, and cleared whole for every batch of paths. Its texture now covers the largest batch drawn, and a batch
//! clears only its own texels (vendor/gpui-pre-windows path_texture.rs). That module has no Direct3D in it, so its
//! sizes and coordinates are checked here on every platform, against the shader that draws with them.

#[path = "../../vendor/gpui-pre-windows/src/path_texture.rs"]
mod path_texture;

use path_texture::*;

/// The app's GPU memory that no window drawable holds, in KB, from `footprint`'s category table.
#[cfg(target_os = "macos")]
fn unmapped_graphics_kb(pid: u32) -> u64 {
    let out = std::process::Command::new("footprint").arg(pid.to_string()).output().expect("run footprint");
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

#[cfg(target_os = "macos")]
#[test]
fn path_textures_at_rest_cover_the_paths_not_the_window() {
    use std::io::{BufRead, BufReader};
    use std::process::{Command, Stdio};
    use std::time::{Duration, Instant};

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

const UHD: (u32, u32) = (3840, 2160);
/// D3D11_REQ_TEXTURE2D_U_OR_V_DIMENSION, feature level 11.
const MAX_TEXTURE: u32 = 16384;

fn rect(x: u32, y: u32, width: u32, height: u32) -> PixelRect {
    PixelRect { x, y, width, height }
}

/// The texture a batch of paths with these clipped bounds draws into on a fresh window, and the batch.
fn first_batch(bounds: &[[f32; 4]], drawable: (u32, u32)) -> Option<((u32, u32), PixelRect, u32)> {
    let batch = batch_rect(bounds.iter().copied(), drawable)?;
    let ss = supersample(batch, MAX_TEXTURE);
    Some((texture_size(None, batch_texels(batch, ss), drawable, MAX_TEXTURE), batch, ss))
}

#[test]
fn a_small_mark_on_a_4k_window_takes_a_small_texture() {
    let full_window = texture_bytes((UHD.0 * PATH_SUPERSAMPLE, UHD.1 * PATH_SUPERSAMPLE));
    assert_eq!(full_window, 132_710_400, "the full-window texture this replaces");
    let (texture, batch, ss) = first_batch(&[[100.25, 80.5, 24.0, 24.0]], UHD).unwrap();
    assert_eq!(batch, rect(100, 80, 25, 25), "out to whole pixels");
    assert_eq!(ss, PATH_SUPERSAMPLE, "still supersampled");
    assert_eq!(texture, (256, 256), "one step a side");
    assert!(texture_bytes(texture) < 1024 * 1024, "{} bytes for a 24 px mark at 4K", texture_bytes(texture));
}

#[test]
fn the_texture_grows_in_steps_never_shrinks_and_stops_at_the_supersampled_window() {
    let drawable = (1920, 1080);
    let t = texture_size(None, (50, 50), drawable, MAX_TEXTURE);
    assert_eq!(t, (256, 256));
    assert_eq!(texture_size(Some(t), (200, 256), drawable, MAX_TEXTURE), t, "a batch that fits keeps it");
    assert_eq!(texture_size(Some(t), (300, 100), drawable, MAX_TEXTURE), (512, 256), "one axis grows one step");
    assert_eq!(texture_size(Some((512, 256)), (10, 600), drawable, MAX_TEXTURE), (512, 768), "never smaller");
    assert_eq!(texture_size(Some((512, 768)), (3840, 2160), drawable, MAX_TEXTURE), (3840, 2160), "capped at 2x the window");
    let odd = (1001, 333);
    assert_eq!(texture_size(None, (2002, 666), odd, MAX_TEXTURE), (2002, 666), "the cap is exact, not a step");
    // A window too big to supersample draws at 1x, and its texture fits the device.
    let huge = rect(0, 0, 9000, 100);
    assert_eq!(supersample(huge, MAX_TEXTURE), 1);
    let need = batch_texels(huge, 1);
    let t = texture_size(None, need, (9000, 5000), MAX_TEXTURE);
    assert!(t.0 >= need.0 && t.0 <= MAX_TEXTURE && t.1 >= need.1, "{t:?}");
}

#[test]
fn a_smaller_window_drops_a_texture_it_no_longer_fits() {
    assert!(keeps_texture((512, 256), (1920, 1080), MAX_TEXTURE));
    assert!(keeps_texture((3840, 2160), (1920, 1080), MAX_TEXTURE), "the whole window, supersampled");
    assert!(!keeps_texture((3840, 2160), (1280, 720), MAX_TEXTURE));
    assert!(!keeps_texture((512, 256), (200, 600), MAX_TEXTURE), "either axis");
}

#[test]
fn empty_and_off_screen_batches_take_nothing() {
    assert_eq!(batch_rect([], UHD), None);
    assert_eq!(first_batch(&[], UHD), None);
    assert_eq!(batch_rect([[-50.0, 10.0, 40.0, 40.0]], UHD), None, "left of the window");
    assert_eq!(batch_rect([[3840.0, 10.0, 40.0, 40.0]], UHD), None, "right of it");
    assert_eq!(batch_rect([[10.0, 2200.0, 40.0, 40.0]], UHD), None, "below it");
    assert_eq!(batch_rect([[10.0, 10.0, 0.0, 40.0]], UHD), None, "no width");
    assert_eq!(batch_rect([[-10.0, -10.0, 30.0, 20.0]], UHD), Some(rect(0, 0, 20, 10)), "clipped to the window");
    assert_eq!(
        batch_rect([[10.0, 10.0, 5.0, 5.0], [100.0, 50.0, 10.0, 10.0]], UHD),
        Some(rect(10, 10, 100, 50)),
        "the union of the batch"
    );
}

#[test]
fn a_batch_clears_only_its_own_texels() {
    assert_eq!(clear_rect((256, 256), (50, 50)), Some([0, 0, 50, 50]));
    assert_eq!(clear_rect((512, 256), (512, 100)), Some([0, 0, 512, 100]));
    assert_eq!(clear_rect((300, 200), (300, 200)), None, "a tight texture clears whole");
}

/// Every drawable point of a batch rasterizes at the texel its copy samples, at 1x, 1.5x and 2x display scale, and
/// that texel differs from the full-window texture's by whole texels, so the 2x2 filter and the edges are unchanged.
#[test]
fn rasterized_and_sampled_coordinates_agree() {
    for scale in [1.0f32, 1.5, 2.0] {
        let drawable = ((1280.0 * scale) as u32, (800.0 * scale) as u32);
        // A mark in logical pixels, its bounds scaled to device pixels as GPUI does.
        let logical = [[37.3f32, 81.7, 19.0, 11.5], [60.0, 90.25, 7.5, 30.0]];
        let bounds: Vec<[f32; 4]> = logical.iter().map(|b| b.map(|v| v * scale)).collect();
        let (texture, batch, ss) = first_batch(&bounds, drawable).unwrap();
        let texels = batch_texels(batch, ss);
        let params = path_params(batch, ss, texture);
        assert!(texels.0 <= texture.0 && texels.1 <= texture.1, "the batch fits its texture at {scale}x");
        for b in &bounds {
            for p in [[b[0], b[1]], [b[0] + b[2], b[1] + b[3]], [b[0] + b[2] * 0.3, b[1] + b[3] * 0.7]] {
                let at = raster_texel(p, &params, texels);
                let uv = sample_uv(p, &params);
                let sampled = [uv[0] * texture.0 as f32, uv[1] * texture.1 as f32];
                for (axis, lim) in [(0, texels.0 as f32), (1, texels.1 as f32)] {
                    assert!((at[axis] - sampled[axis]).abs() < 1e-3, "{scale}x {p:?}: drawn at {at:?}, sampled at {sampled:?}");
                    assert!(at[axis] >= -1e-3 && at[axis] <= lim + 1e-3, "{scale}x {p:?} inside the cleared texels");
                    let full_window = p[axis] * ss as f32;
                    let shift = full_window - at[axis];
                    assert!((shift - shift.round()).abs() < 1e-3, "{scale}x {p:?}: a whole-texel shift, not {shift}");
                }
            }
        }
        // A drawable pixel's centre samples between the four texels of its 2x2 block.
        let centre = [batch.x as f32 + 0.5, batch.y as f32 + 0.5];
        let uv = sample_uv(centre, &params);
        assert_eq!([uv[0] * texture.0 as f32, uv[1] * texture.1 as f32], [ss as f32 * 0.5; 2], "{scale}x");
    }
}

#[test]
fn the_shaders_draw_with_these_constants() {
    let src = std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/../vendor/gpui-pre-windows/src/shaders.hlsl"))
        .expect("the vendored shader");
    let cbuffer = "cbuffer PathParams: register(b2) {\n    float2 path_origin;\n    float2 path_target_size;\n    float2 path_uv_scale;\n    float2 path_pad;\n};";
    assert!(src.contains(cbuffer), "PathParams in shaders.hlsl matches path_texture.rs, field for field");
    assert!(
        src.contains("(sprite.xy_position - path_origin) / path_target_size * float2(2.0, -2.0) + float2(-1.0, 1.0)"),
        "the rasterizer draws the batch from its top left (raster_texel)"
    );
    assert!(
        src.contains("(screen_position - path_origin) * path_uv_scale"),
        "the copy samples from the batch's top left (sample_uv)"
    );
    assert!(!src.contains("screen_position / global_viewport_size"), "no full-window sampling left");
}
