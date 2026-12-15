use super::desktop::read;
#[test]
fn renderer_uses_chromium_image_decoders() {
    let package = read("desktop/package.json");
    for codec in ["sharp", "jimp", "canvas", "image-js"] {
        assert!(!package.contains(&format!("\"{codec}\"")));
    }
}
#[test]
fn engine_only_enables_png() {
    let s = read("crates/seq-shell/Cargo.toml");
    let img = s.lines().find(|l| l.starts_with("image =")).unwrap();
    assert!(img.contains("default-features = false") && img.contains("features = [\"png\"]"));
}
