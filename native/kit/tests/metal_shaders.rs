//! The app ships its Metal shaders as source (`runtime_shaders`: no Xcode Metal toolchain on the build machines) and
//! compiles them when the first window opens. The build script minifies that source (vendor/gpui-pre-apple
//! `minify_metal.rs`): no comments, no indentation, no blank lines, so the binary carries less text. These tests hold
//! the minified source to that and compile it on this Mac's real Metal device, as the app does.
#![cfg(target_os = "macos")]

// The minifier's own cases (it is the build script's, so its tests run from here).
#[path = "../../vendor/gpui-pre-apple/minify_metal.rs"]
mod minify_metal;

#[test]
fn the_embedded_shader_source_is_minified() {
    let src = gpui_apple::metal_renderer::shader_source();
    assert!(src.contains("vertex") && src.contains("fragment"), "the shader source is embedded");
    for (n, line) in src.lines().enumerate() {
        assert!(!line.contains("//") && !line.contains("/*"), "line {} keeps a comment: {line}", n + 1);
        assert!(!line.trim().is_empty(), "line {} is blank", n + 1);
        assert_eq!(line, line.trim(), "line {} keeps its indentation: {line:?}", n + 1);
    }
}

#[test]
fn the_minified_shaders_compile_on_this_macs_metal_device() {
    // Builds the Metal library from the embedded source and every pipeline from its functions, as a window's
    // first frame does.
    let renderer = gpui_apple::metal_renderer::new_renderer(Default::default(), false, false);
    assert!(renderer.is_ok(), "the shaders compile: {:?}", renderer.err());
}
