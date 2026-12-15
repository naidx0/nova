//! Verify the production code path used to measure this desktop.
use super::desktop::{compact, read, reject};
#[test]
fn the_guards_build_their_tests_optimised() {
    let s = read("Cargo.toml");
    assert!(s.contains("[profile.dev.package.seq-guards]\nopt-level = 1"));
}
#[test]
fn the_probe_uses_the_real_application() {
    let probe = read("desktop/test/capture.mjs");
    assert!(compact(&probe).contains("spawn(exe,") && probe.contains("chromium.connectOverCDP("));
    assert!(
        probe.contains("--remote-debugging-address=127.0.0.1")
            && probe.contains("--remote-debugging-port=0")
    );
    assert!(probe.contains("app.contexts()") && probe.contains("exited"));
    assert!(!probe.contains("page.setContent("));
}
#[test]
fn the_app_batches_stream_updates() {
    let src = compact(&read("desktop/src/main.tsx"));
    assert!(src.contains("requestAnimationFrame(") && src.contains("cancelAnimationFrame("));
}
#[test]
fn no_eager_window_repaints() {
    reject(&["flushSync(", "forceUpdate(", "location.reload("]);
}
#[test]
fn native_text_selection() {
    let css = compact(&read("desktop/src/theme.css"));
    assert!(css.contains("user-select:text"));
    assert!(!css.contains("body{user-select:none"));
}
#[test]
fn local_fonts() {
    let css = read("desktop/src/theme.css");
    assert!(!css.contains("https://") && !css.contains("http://"));
}
#[test]
fn respect_reduced_motion() {
    let css = read("desktop/src/theme.css");
    assert!(css.contains("prefers-reduced-motion") && !css.contains(" ease-in;"));
}
#[test]
fn no_repeated_markdown_rebuild() {
    assert!(compact(&read("desktop/src/message.tsx")).contains("Message=memo("));
}
#[test]
fn no_forced_background_paint() {
    assert!(!compact(&read("desktop/main.cjs")).contains("backgroundThrottling:false"));
}
#[test]
fn no_synchronous_traffic() {
    reject(&["sendSync(", "XMLHttpRequest(", "execSync("]);
}
#[test]
fn no_unbounded_git_output() {
    let src = read("crates/seq-bridge/src/files.rs");
    assert!(src.contains("run_bounded(") && !src.contains(".output()"));
}
#[test]
fn bridge_limits_concurrent_work() {
    assert!(read("crates/seq-bridge/src/main.rs").contains("Semaphore::new("));
}
#[test]
fn changes_use_the_real_editor() {
    let src = read("desktop/src/editor.tsx");
    assert!(compact(&read("desktop/src/workbench.tsx")).contains("lazy(()=>import(\"./editor\"))"));
    assert!(src.contains("unifiedMergeView(") && src.contains("new MergeView("));
}
