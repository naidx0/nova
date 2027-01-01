//! Which threads of the window are woken while nobody does anything.

use std::time::{Duration, Instant};

/// How often the thread of this name slept and was woken again.
fn woken(name: &str) -> Option<u64> {
    let all = std::fs::read_dir("/proc/self/task").unwrap().flatten();
    let it = all
        .map(|it| it.path())
        .find(|it| std::fs::read_to_string(it.join("comm")).is_ok_and(|it| it.trim() == name))?;
    let said = std::fs::read_to_string(it.join("status")).unwrap();
    said.lines().find_map(|it| it.strip_prefix("voluntary_ctxt_switches:")?.trim().parse().ok())
}

/// It looked once a second whether there was something to write, 3,600 times an hour, also while the window was put away.
#[test]
fn what_writes_the_log_sleeps_until_somebody_says_something() {
    let at = tempfile::tempdir().unwrap();
    stencil_trace::init(stencil_trace::Config::new("Nova", "sleeps").with_log_dir(at.path()).without_stderr());
    let log = || std::fs::read_to_string(at.path().join("sleeps.log")).unwrap_or_default();
    let until = |words: &str| {
        let end = Instant::now() + Duration::from_secs(20);
        while !log().contains(words) {
            assert!(Instant::now() < end, "never written: {words}\n{}", log());
            std::thread::sleep(Duration::from_millis(20));
        }
    };
    until("started");
    // What it does after the last words.
    std::thread::sleep(Duration::from_millis(300));
    let before = woken("stencil-log").expect("the log has a thread");
    std::thread::sleep(Duration::from_millis(4200));
    let times = woken("stencil-log").unwrap() - before;
    assert!(times <= 1, "woken {times} times in four seconds in which nobody said anything");
    tracing::info!(target: "stencil_sleeps", "the kettle is on");
    until("the kettle is on");
}
