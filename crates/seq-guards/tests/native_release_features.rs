//! Release boundary for both processes.
use super::desktop::{compact, read, reject};
#[test]
fn fixtures_stay_in_tests() {
    reject(&[
        "test/capture",
        "fake-bins",
        "FAKE_",
        "process.env",
        "playwright",
    ]);
}
#[test]
fn the_release_app_turns_no_testing_feature_on() {
    let s = read("crates/seq-bridge/Cargo.toml");
    let prod = s.split("[dev-dependencies]").next().unwrap();
    assert!(!prod.contains("testing") && !prod.contains("insecure-relay-tls"));
    assert!(s.contains("testing"));
}
#[test]
fn the_shipped_builds_leave_the_relay_root_option_out() {
    let s = read("crates/seq-bridge/src/main.rs");
    assert!(s.contains("!seq_shell::LOCAL_RELAY_CA") && s.contains("!seq_vault::TEST_SWITCH"));
}
#[test]
fn the_app_loads_built_assets_only() {
    let s = compact(&read("desktop/main.cjs"));
    assert!(
        s.contains("win.loadURL(entry)")
            && s.contains("pathToFileURL(")
            && s.contains("index.html")
    );
    assert!(!s.contains("VITE_DEV_SERVER"));
}
#[test]
fn no_debug_ports_in_the_launcher() {
    for path in ["Nova-Electron.cmd", "desktop/main.cjs"] {
        let s = read(path);
        assert!(!s.contains("remote-debugging") && !s.contains("--no-sandbox"));
    }
}
#[test]
fn no_credential_or_script_in_the_page() {
    let s = read("desktop/index.html");
    assert!(
        s.contains("default-src 'none'")
            && s.contains("script-src 'self'")
            && !s.contains("unsafe-eval")
    );
}
#[test]
fn no_debug_logger_in_the_renderer() {
    reject(&["console.log(", "console.debug(", "console.trace("]);
}
#[test]
fn never_log_rpc_payloads() {
    let s = read("desktop/main.cjs");
    assert!(
        !s.contains("console.log(")
            && !s.contains("console.debug(")
            && !s.contains("console.error(msg")
    );
}
