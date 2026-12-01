//! No native test takes the whole nextest runner (Nov 24 2026). A `threads-required = "num-cpus"` override makes nextest
//! drain every running test before it starts and hold the other lanes idle while it runs; nine of them sat in each native
//! gate. The native budget tests assert counts or thread CPU time instead, which a loaded neighbour does not move.

use seq_guards::repo_root;

/// The `threads-required` values set in a nextest config's overrides, comments skipped.
fn run_alone(config: &str) -> Vec<String> {
    config
        .lines()
        .map(|l| l.split('#').next().unwrap_or("").trim())
        .filter(|l| l.starts_with("threads-required"))
        .map(str::to_string)
        .collect()
}

#[test]
fn native_tests_never_run_alone() {
    // Positive control: a planted override is found; a comment that names the key is not.
    let planted = "# threads-required = \"num-cpus\" in a comment\n[[profile.default.overrides]]\nfilter = 'test(x)'\nthreads-required = \"num-cpus\"\n";
    assert_eq!(run_alone(planted), ["threads-required = \"num-cpus\""]);
    let root = repo_root();
    let config = std::fs::read_to_string(root.join("native/.config/nextest.toml")).unwrap();
    assert!(
        config.contains("[profile.default]"),
        "read the real native nextest config"
    );
    assert!(
        run_alone(&config).is_empty(),
        "native/.config/nextest.toml makes a test run alone: {:?}. Assert counts or thread CPU time (settings_fps::thread_cpu) instead",
        run_alone(&config)
    );
    // The one wall-clock budget left in the set moved to thread CPU time with it.
    let toggle = std::fs::read_to_string(root.join("native/scenes/tests/toggle_speed.rs")).unwrap();
    assert!(
        toggle.contains("super::settings_fps::thread_cpu()")
            || toggle.contains("CLOCK_THREAD_CPUTIME_ID"),
        "toggle_speed times the press in thread CPU time"
    );
}
