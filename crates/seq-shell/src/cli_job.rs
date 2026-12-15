use crate::Events;
use seq_clis::{
    CliEvent, CliInstall, Clis, CurlHttp, RegistryGate, RunRegistry, Sources, UpdateOptions, TOOLS,
};
use sequence_core::store::ThreadStatus;
use sequence_core::sync::Mutex;
use std::sync::Arc;
use std::time::Duration;

struct StoreRuns(Arc<Mutex<sequence_core::Store>>);

impl RunRegistry for StoreRuns {
    fn live_runs(&self) -> Vec<String> {
        self.0
            .lock()
            .unwrap()
            .threads()
            .unwrap_or_default()
            .into_iter()
            .filter(|thread| ThreadStatus::Running.is(&thread.status))
            .map(|thread| thread.agent)
            .collect()
    }
}

/// One pass: `scan` (it starts each CLI on PATH once, for its version) runs only when the check is due.
fn tick_once(
    clis: &Clis,
    scan: impl FnOnce() -> Vec<CliInstall>,
    http: &dyn seq_clis::Http,
    gate: &dyn seq_clis::TurnGate,
    now: i64,
    mut emit: impl FnMut(CliEvent),
) -> Result<bool, String> {
    if !clis.due(now).map_err(|e| e.to_string())? {
        return Ok(false);
    }
    let installs = scan();
    let sources = Sources {
        http,
        registry: "https://registry.npmjs.org",
        github: "https://api.github.com",
    };
    clis.tick(
        &installs,
        &sources,
        gate,
        &[],
        &UpdateOptions::default(),
        now,
        &mut emit,
    )
    .map_err(|e| e.to_string())
}

/// How long `cli_job` sleeps before looking again: until the next 6 h check is due, capped at 1 h so a
/// deferred pass or a clock jump cannot strand it, or 60 s when deferred.
fn next_sleep_ms(clis: &Clis, now: i64) -> u64 {
    const MIN_MS: i64 = 60_000;
    const MAX_MS: i64 = 60 * 60 * 1000;
    clis.next_due_ms(now)
        .map(|ms| ms.clamp(MIN_MS, MAX_MS) as u64)
        .unwrap_or(MIN_MS as u64)
}

pub fn start(
    events: Arc<dyn Events>,
    store: Arc<Mutex<sequence_core::Store>>,
    data_dir: std::path::PathBuf,
) {
    std::thread::spawn(move || {
        let Ok(clis) = Clis::open(data_dir.join("clis.db")) else {
            return;
        };
        let http = CurlHttp;
        let gate = RegistryGate(StoreRuns(store));
        let scan = || seq_clis::scan_path(&seq_clis::app_path(), TOOLS);
        loop {
            let now = seq_clis::now_ms();
            let _ = tick_once(&clis, scan, &http, &gate, now, |event| {
                // An automatic update changes what is installed: the cached scan goes before the pages hear it.
                crate::flows::READS.forget(crate::flows::invalidated_by(event.name()));
                let _ = events.send(event.name(), &event);
            });
            let wait = next_sleep_ms(&clis, seq_clis::now_ms());
            std::thread::sleep(Duration::from_millis(wait));
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use seq_clis::{Http, Method, Result};
    use std::{cell::RefCell, path::PathBuf};

    struct FakeHttp;
    impl Http for FakeHttp {
        fn get(&self, url: &str) -> Result<String> {
            if url.ends_with("/@anthropic-ai/claude-code/latest") {
                Ok(r#"{"version":"2.1.300"}"#.into())
            } else if url.ends_with("/@openai/codex/latest") {
                Ok(r#"{"version":"0.200.0"}"#.into())
            } else {
                Err(seq_clis::Error::Http(format!("unexpected URL {url}")))
            }
        }
    }

    struct Idle;
    impl seq_clis::TurnGate for Idle {
        fn busy(&self, _: &str) -> bool {
            false
        }
    }

    fn install(tool: &str, version: &str) -> CliInstall {
        CliInstall {
            tool: tool.into(),
            path: PathBuf::from(format!("/fake/{tool}")),
            real_path: PathBuf::from(format!("/fake/{tool}")),
            version: Some(version.into()),
            method: Method::Native,
            shadowed_by: None,
            pinned: None,
        }
    }

    #[test]
    fn app_tick_emits_update_available_once_for_unpinned_tool() {
        // Electron starts the CLI job through the bridge. Isolated captures must keep it off.
        let source = |p: &str| {
            std::fs::read_to_string(PathBuf::from(env!("CARGO_MANIFEST_DIR")).join(p)).unwrap()
        };
        assert!(
            source("../seq-bridge/src/main.rs").contains("boot::start_services(&b, real)")
                && source("../seq-bridge/src/boot.rs").contains("seq_shell::services::start(")
                && source("src/services.rs").contains("crate::cli_job::start("),
            "app startup must start the CLI job"
        );

        let clis = Clis::memory().unwrap();
        clis.pin("codex", "0.150.0", "test").unwrap();
        let seen = RefCell::new(vec![]);
        let installs = [install("claude", "2.1.290"), install("codex", "0.150.0")];
        let ran = tick_once(
            &clis,
            || installs.to_vec(),
            &FakeHttp,
            &Idle,
            1_800_000_000_000,
            |e| seen.borrow_mut().push(e),
        )
        .unwrap();
        assert!(ran);
        let seen = seen.into_inner();
        assert_eq!(seen.len(), 1);
        assert_eq!(seen[0].name(), "clis://update_available");
        assert!(matches!(&seen[0], CliEvent::UpdateAvailable(c) if c.tool == "claude"));
    }

    #[test]
    fn the_path_scan_runs_only_when_the_check_is_due() {
        let clis = Clis::memory().unwrap();
        let t = 1_800_000_000_000;
        let scans = std::cell::Cell::new(0);
        let scan = || {
            scans.set(scans.get() + 1);
            vec![install("claude", "2.1.300")]
        };
        assert!(tick_once(&clis, scan, &FakeHttp, &Idle, t, |_| {}).unwrap());
        assert_eq!(scans.get(), 1, "the first pass scans");
        // A minute later the check is not due: no CLI is started for its version.
        assert!(!tick_once(&clis, scan, &FakeHttp, &Idle, t + 60_000, |_| {}).unwrap());
        assert_eq!(scans.get(), 1);
        let due = t + seq_clis::CHECK_EVERY_MS;
        assert!(tick_once(&clis, scan, &FakeHttp, &Idle, due, |_| {}).unwrap());
        assert_eq!(scans.get(), 2, "six hours on it scans again");
    }

    /// After a completed check, the CLI update thread sleeps at most 1 h rather than the full 6 h until
    /// the next check is due, so a deferred pass or clock jump cannot strand it.
    #[test]
    fn cli_job_sleeps_at_most_one_hour_after_completed_pass() {
        let clis = Clis::memory().unwrap();
        let t = 1_800_000_000_000;
        let scan = || vec![install("claude", "2.1.300")];
        assert!(tick_once(&clis, scan, &FakeHttp, &Idle, t, |_| {}).unwrap());
        let wait = next_sleep_ms(&clis, t + 1_000);
        assert!(
            wait >= (60 * 60 * 1000 - 60_000) as u64 && wait <= 60 * 60 * 1000,
            "expected sleep capped at 1 h after a completed pass, got {wait} ms"
        );
    }
}
