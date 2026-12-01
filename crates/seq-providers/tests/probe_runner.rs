//! Slice B of docs/provider-probe-plan.md: the probe runner keeps T3 Code's common rules (`snapshotProbe.ts`, MIT,
//! T3 Tools Inc.). Every program here is a fake shell script this test writes into its own folder; no provider CLI runs.
#![cfg(unix)]

use seq_providers::probe::{
    self, AuthStatus, ProbeError, ProbeResult, Status, FORCE_KILL_AFTER, MAX_OUTPUT,
};
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

/// A folder of fakes this test owns, removed when it ends.
struct Fakes(PathBuf);

impl Fakes {
    fn new(name: &str) -> Self {
        let d = std::env::temp_dir().join(format!("seq-probe-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        Fakes(d)
    }

    /// A `/bin/sh` script named `name` with `body`, executable.
    fn script(&self, name: &str, body: &str) -> PathBuf {
        let p = self.0.join(name);
        std::fs::write(&p, format!("#!/bin/sh\n{body}\n")).unwrap();
        std::fs::set_permissions(&p, std::fs::Permissions::from_mode(0o755)).unwrap();
        p
    }

    fn path(&self, name: &str) -> PathBuf {
        self.0.join(name)
    }
}

impl Drop for Fakes {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// Polls `cond` every 20 ms until it holds or `limit` has passed; whether it held.
fn within(limit: Duration, mut cond: impl FnMut() -> bool) -> bool {
    let start = Instant::now();
    loop {
        if cond() {
            return true;
        }
        if start.elapsed() > limit {
            return false;
        }
        std::thread::sleep(Duration::from_millis(20));
    }
}

/// Whether the process whose pid the fake wrote to `file` has ended. The pid file is waited for (a loaded machine can
/// start the script late), then the process: both bounded, so neither a slow start nor a slow reap is a race.
fn gone(file: &Path) -> bool {
    let read = || {
        std::fs::read_to_string(file)
            .ok()
            .and_then(|s| s.trim().parse::<i32>().ok())
    };
    assert!(
        within(Duration::from_secs(5), || read().is_some()),
        "the fake never wrote its pid to {}",
        file.display()
    );
    let pid = read().unwrap();
    // SAFETY: signal 0 checks for the process and sends nothing.
    within(Duration::from_secs(2), || unsafe {
        libc::kill(pid, 0) != 0
    })
}

const NO_ARGS: &[&str] = &[];

/// One timed-out run of a fake that sets `trap` before anything else, then writes its pid and loops. Why this shape
/// (flaky Nov 24 under a load of 15 on 10 cores): a fresh script can take longer than any fixed limit to reach its first
/// line, and a SIGTERM that comes before its trap is set kills it outright, which says nothing about the runner. So the
/// trap writes `term` when SIGTERM reaches it, and only a run whose `term` exists is a measurement; a run that ended
/// before the trap was up is tried again with twice the limit (bounded). Returns the limit, how long the run took, and
/// the pid file.
async fn timed_out_after_its_trap(
    f: &Fakes,
    name: &str,
    trap: &str,
) -> (Duration, Duration, PathBuf) {
    let mut t = Duration::from_millis(500);
    for attempt in 0..6 {
        let (pid, term) = (
            f.path(&format!("{name}-{attempt}.pid")),
            f.path(&format!("{name}-{attempt}.term")),
        );
        let trap = trap.replace("TERMFILE", &term.display().to_string());
        let p = f.script(
            &format!("{name}-{attempt}"),
            &format!(
                "{trap}\necho $$ > {}\nwhile :; do sleep 0.05; done",
                pid.display()
            ),
        );
        let started = Instant::now();
        let r = probe::run(&p, NO_ARGS, &[], t).await;
        let took = started.elapsed();
        assert_eq!(
            r,
            Err(ProbeError::Timeout(t)),
            "a fake that never ends runs over"
        );
        if term.exists() {
            return (t, took, pid);
        }
        t *= 2;
    }
    panic!("SIGTERM never reached a fake that had set its trap in 6 tries");
}

#[tokio::test]
async fn a_check_that_ignores_sigterm_is_killed_a_second_after_its_timeout() {
    let f = Fakes::new("stubborn");
    // The trap notes SIGTERM and carries on: the loop goes round, so only the kill ends it.
    let (t, took, pid) =
        timed_out_after_its_trap(&f, "stubborn", "trap 'echo term >> TERMFILE' TERM").await;
    assert!(
        took >= t + FORCE_KILL_AFTER - Duration::from_millis(50),
        "SIGTERM is given its second: {took:?} for a {t:?} limit"
    );
    // The fake never ends by itself, so the run returning at all is the kill; the bound only catches a hang.
    assert!(
        took < t + FORCE_KILL_AFTER + Duration::from_secs(10),
        "then it is killed: {took:?}"
    );
    assert!(gone(&pid), "the stubborn check is gone");
}

#[tokio::test]
async fn a_check_that_honours_sigterm_ends_at_its_timeout_without_the_kill_wait() {
    let f = Fakes::new("polite");
    let (t, took, pid) =
        timed_out_after_its_trap(&f, "polite", "trap 'echo term >> TERMFILE; exit 0' TERM").await;
    assert!(
        took < t + FORCE_KILL_AFTER - Duration::from_millis(200),
        "SIGTERM ended it: {took:?} for a {t:?} limit"
    );
    assert!(gone(&pid), "the check is gone");
}

/// Long enough that a loaded machine's slow start of a fresh script is never a timeout: the tests that use it are about
/// what a run reads, not how long it may take (that is the two tests above).
const UNHURRIED: Duration = Duration::from_secs(60);

#[tokio::test]
async fn output_past_8_mib_on_either_stream_fails_the_check_and_up_to_it_passes() {
    let f = Fakes::new("flood");
    let over = MAX_OUTPUT + 1;
    let out = f.script("out", &format!("head -c {over} /dev/zero"));
    let err = f.script("err", &format!("head -c {over} /dev/zero >&2"));
    let at = f.script("at", &format!("head -c {MAX_OUTPUT} /dev/zero"));
    let t = Duration::from_secs(20);
    assert_eq!(
        probe::run(&out, NO_ARGS, &[], t).await,
        Err(ProbeError::OutputLimit {
            stream: "stdout",
            max: MAX_OUTPUT
        })
    );
    assert_eq!(
        probe::run(&err, NO_ARGS, &[], t).await,
        Err(ProbeError::OutputLimit {
            stream: "stderr",
            max: MAX_OUTPUT
        })
    );
    let ok = probe::run(&at, NO_ARGS, &[], t)
        .await
        .expect("exactly 8 MiB is allowed");
    assert_eq!(ok.stdout.len(), MAX_OUTPUT);
}

#[tokio::test]
async fn a_version_is_read_only_from_a_run_that_exited_zero() {
    let f = Fakes::new("version");
    let good = f.script("good", "echo 'claude 2.1.300 (Claude Code)'");
    let bad = f.script(
        "bad",
        "echo 'mise WARN tool v9.9.9 not installed' >&2\nexit 1",
    );
    let r = probe::run(&good, NO_ARGS, &[], UNHURRIED).await.unwrap();
    assert_eq!(probe::version_of(&r).as_deref(), Some("2.1.300"));
    let r = probe::run(&bad, NO_ARGS, &[], UNHURRIED).await.unwrap();
    assert_eq!(r.code, Some(1));
    assert_eq!(
        probe::version_of(&r),
        None,
        "a failed run's version is a wrapper's: {r:?}"
    );
    // `installed_version` keeps its own 4 s limit; `good` has run once above, so its start is no longer cold.
    assert_eq!(
        probe::installed_version(&good).await,
        Ok(Some("2.1.300".into()))
    );
}

#[tokio::test]
async fn every_check_runs_with_mise_offline_and_the_callers_env() {
    let f = Fakes::new("env");
    let p = f.script("env", "echo \"$MISE_OFFLINE $SEQ_PROBE_X\"");
    let r = probe::run(&p, NO_ARGS, &[("SEQ_PROBE_X", "y")], UNHURRIED)
        .await
        .unwrap();
    assert_eq!(r.stdout.trim(), "1 y");
}

#[tokio::test]
async fn a_missing_program_is_not_found() {
    let f = Fakes::new("missing");
    let p = f.path("nope");
    assert_eq!(
        probe::run(&p, NO_ARGS, &[], probe::DEFAULT_TIMEOUT).await,
        Err(ProbeError::NotFound(p.display().to_string()))
    );
    let r = ProbeResult::not_installed("Claude Code");
    assert_eq!(
        (r.installed, r.status, r.auth.status),
        (false, Status::Error, AuthStatus::Unknown)
    );
}

#[test]
fn the_version_parser_matches_t3s_pattern() {
    for (s, want) in [
        ("claude 2.1.300 (Claude Code)", Some("2.1.300")),
        ("codex-cli 0.71.0", Some("0.71.0")),
        ("v0.4.1", Some("0.4.1")),
        ("grok version v10.20.30-beta", Some("10.20.30")),
        ("1.2", None),
        ("x1.2.3", None),
        ("1.2.3a then 4.5.6", Some("4.5.6")),
        ("", None),
    ] {
        assert_eq!(probe::parse_version(s).as_deref(), want, "{s:?}");
    }
}

#[test]
fn a_result_serializes_with_t3s_field_names() {
    let r = ProbeResult {
        installed: true,
        version: Some("0.71.0".into()),
        status: Status::Ready,
        auth: probe::Auth {
            status: AuthStatus::Authenticated,
            kind: Some("chatgpt".into()),
            label: Some("ChatGPT plan".into()),
            email: None,
        },
        message: None,
        usage_limits: None,
        models: Vec::new(),
    };
    let v = serde_json::to_value(&r).unwrap();
    assert_eq!(
        v,
        serde_json::json!({"installed": true, "version": "0.71.0", "status": "ready", "auth": {"status": "authenticated", "type": "chatgpt", "label": "ChatGPT plan"}})
    );
}
