//! Person-started managed provider installs. The operation runs off the UI thread, publishes
//! byte progress on `clis://install_progress`, and can be cancelled by operation id.
use crate::{e, Api, R};
pub use seq_clis::managed::InstallPhase;
use seq_clis::managed::InstallProgress;
use sequence_core::sync::Mutex;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::Arc;

pub const INSTALL_PROGRESS_TOPIC: &str = "clis://install_progress";

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProviderInstallState {
    pub provider: String,
    pub operation_id: Option<String>,
    pub phase: InstallPhase,
    pub downloaded_bytes: u64,
    pub total_bytes: Option<u64>,
    pub message: Option<String>,
}

impl ProviderInstallState {
    fn idle(provider: &str) -> Self {
        Self {
            provider: provider.into(),
            operation_id: None,
            phase: InstallPhase::Idle,
            downloaded_bytes: 0,
            total_bytes: None,
            message: None,
        }
    }
}

#[derive(Default)]
struct Operations {
    states: BTreeMap<String, ProviderInstallState>,
    cancels: BTreeMap<String, Arc<AtomicBool>>,
}

static OPERATIONS: std::sync::LazyLock<Mutex<Operations>> =
    std::sync::LazyLock::new(Mutex::default);
static NEXT_OPERATION: AtomicU64 = AtomicU64::new(1);
static SIGN_INS: std::sync::LazyLock<Mutex<BTreeMap<String, usize>>> =
    std::sync::LazyLock::new(Mutex::default);

/// A non-turn sign-in occupying one provider. Dropping it releases the lease, including on panic or cancellation.
pub(crate) struct SignInLease {
    provider: String,
}

impl Drop for SignInLease {
    fn drop(&mut self) {
        if let Ok(mut leases) = SIGN_INS.lock() {
            if let Some(n) = leases.get_mut(&self.provider) {
                *n -= 1;
                if *n == 0 {
                    leases.remove(&self.provider);
                }
            }
        }
    }
}

pub(crate) fn sign_in_lease(provider: &str) -> SignInLease {
    if let Ok(mut leases) = SIGN_INS.lock() {
        *leases.entry(provider.into()).or_insert(0) += 1;
    }
    SignInLease {
        provider: provider.into(),
    }
}

pub(crate) fn signing_in(provider: &str) -> bool {
    SIGN_INS
        .lock()
        .ok()
        .is_some_and(|leases| leases.get(provider).is_some_and(|n| *n > 0))
}

/// Nova can install and update this CLI itself.
pub fn supported(provider: &str) -> bool {
    matches!(provider, "antigravity" | "codex")
}

fn set_state(state: ProviderInstallState, events: &Arc<dyn crate::Events>) {
    if let Ok(mut ops) = OPERATIONS.lock() {
        ops.states.insert(state.provider.clone(), state.clone());
    }
    let _ = events.send(INSTALL_PROGRESS_TOPIC, &state);
}

/// The operation is over: a cancel finds it no longer running. Done before its last state is published, so whoever
/// sees that state never cancels a finished operation.
fn forget_cancel(operation: &str) {
    if let Ok(mut ops) = OPERATIONS.lock() {
        ops.cancels.remove(operation);
    }
}

fn validator() -> impl Fn(&seq_clis::managed::ManagedExecutable, &str) -> Result<(), String> {
    |managed, expected| {
        let timeout = if managed.executable_path.to_string_lossy().contains("codex") {
            seq_clis::codex_managed::CODEX_VALIDATION_TIMEOUT
        } else {
            seq_clis::antigravity::ANTIGRAVITY_VALIDATION_TIMEOUT
        };
        let got = seq_clis::read_version_within(&managed.executable_path, &[], timeout)
            .ok_or_else(|| "the downloaded runtime did not answer --version".to_string())?;
        if got == expected {
            Ok(())
        } else {
            Err("the downloaded runtime did not identify as the expected release".into())
        }
    }
}

fn perform_install(
    provider: &str,
    data: &std::path::Path,
    cancel: &Arc<AtomicBool>,
    emit_progress: &mut dyn FnMut(InstallProgress),
) -> R<()> {
    #[cfg(test)]
    if let Some(behavior) = test_behavior() {
        emit_progress(InstallProgress {
            phase: InstallPhase::Downloading,
            downloaded_bytes: 1,
            total_bytes: Some(2),
            message: None,
        });
        match behavior {
            TestInstallBehavior::Succeed => {
                emit_progress(InstallProgress {
                    phase: InstallPhase::Succeeded,
                    downloaded_bytes: 2,
                    total_bytes: Some(2),
                    message: None,
                });
                return Ok(());
            }
            TestInstallBehavior::Fail => return Err("the test install failed".into()),
            TestInstallBehavior::WaitForCancel => {
                let (lock, wake) = &*TEST_INSTALL_WAKE;
                let mut waiting = lock.lock().unwrap();
                while !cancel.load(Ordering::Relaxed) {
                    waiting = wake.wait(waiting).unwrap();
                }
                drop(waiting);
                return Err("cancelled".into());
            }
        }
    }

    match provider {
        "antigravity" => {
            let asset = seq_clis::antigravity::latest(&seq_clis::CurlHttp).map_err(e)?;
            seq_clis::antigravity::install_antigravity(
                &seq_clis::CurlHttp,
                data,
                &asset,
                cancel,
                &validator(),
                emit_progress,
            )
            .map(|_| ())
            .map_err(e)
        }
        "codex" => {
            let Some(release) =
                seq_clis::codex_managed::resolve_release(&seq_clis::CurlHttp).map_err(e)?
            else {
                return Err("this computer has no supported Codex runtime".into());
            };
            seq_clis::codex_managed::install_codex(
                &seq_clis::CurlHttp,
                data,
                &release,
                cancel,
                &validator(),
                emit_progress,
            )
            .map(|_| ())
            .map_err(e)
        }
        _ => Err("unsupported managed provider".into()),
    }
}

#[cfg(test)]
#[derive(Clone, Copy, PartialEq, Eq)]
enum TestInstallBehavior {
    Succeed,
    Fail,
    WaitForCancel,
}

#[cfg(test)]
static TEST_INSTALL_BEHAVIOR: std::sync::LazyLock<Mutex<Option<TestInstallBehavior>>> =
    std::sync::LazyLock::new(Mutex::default);
#[cfg(test)]
static TEST_INSTALL_WAKE: std::sync::LazyLock<(Mutex<()>, sequence_core::sync::Condvar)> =
    std::sync::LazyLock::new(|| (Mutex::new(()), sequence_core::sync::Condvar::new()));

#[cfg(test)]
fn test_behavior() -> Option<TestInstallBehavior> {
    *TEST_INSTALL_BEHAVIOR.lock().unwrap()
}

/// While set, an install's worker stops once it has published its last state, so a test acts in that window.
#[cfg(test)]
static TEST_HOLD_FINISHED: std::sync::LazyLock<(Mutex<bool>, sequence_core::sync::Condvar)> =
    std::sync::LazyLock::new(|| (Mutex::new(false), sequence_core::sync::Condvar::new()));

#[cfg(test)]
fn test_hold_finished() {
    let (lock, wake) = &*TEST_HOLD_FINISHED;
    let mut hold = lock.lock().unwrap();
    while *hold {
        hold = wake.wait(hold).unwrap();
    }
}

#[cfg(test)]
fn set_test_hold_finished(on: bool) {
    *TEST_HOLD_FINISHED.0.lock().unwrap() = on;
    TEST_HOLD_FINISHED.1.notify_all();
}

fn protect_explicit_path(provider: &str, managed_root: &PathBuf) -> R<()> {
    if let Some(chosen) = sequence_core::detect::program(provider) {
        if chosen.starts_with(managed_root) {
            return Err(format!(
                "the custom {provider} program is inside the managed install; choose another program before removing it"
            ));
        }
    }
    Ok(())
}

impl Api {
    fn install_lease_error(&self, provider: &str) -> Option<String> {
        if signing_in(provider) {
            return Some(format!(
                "{provider} is signing in; wait for the sign-in to finish"
            ));
        }
        let Ok(store) = self.store.lock() else {
            return Some("the run state is unavailable; the managed install waits".into());
        };
        let Ok(threads) = store.threads() else {
            return Some("the run state is unavailable; the managed install waits".into());
        };
        let running = threads.into_iter().any(|thread| {
            thread.agent == provider
                && sequence_core::store::ThreadStatus::Running.is(&thread.status)
        });
        running.then(|| format!("managed installs wait while {provider} is running"))
    }

    /// Current managed-install state for `provider`; idle when it has never run here.
    pub fn provider_install_state(&self, provider: &str) -> ProviderInstallState {
        OPERATIONS
            .lock()
            .ok()
            .and_then(|ops| ops.states.get(provider).cloned())
            .unwrap_or_else(|| ProviderInstallState::idle(provider))
    }

    /// Start a managed install or update. The returned id is what cancellation and progress carry.
    pub fn provider_install_start(&self, provider: &str) -> R<String> {
        if !supported(provider) {
            return Err(format!("{provider} has no managed install"));
        }
        if provider == "antigravity" && seq_clis::antigravity::current_target().is_none() {
            return Err("this computer has no supported Antigravity runtime".into());
        }
        if provider == "codex" && seq_clis::codex_managed::current_target().is_none() {
            return Err("this computer has no supported Codex runtime".into());
        }
        if let Some(error) = self.install_lease_error(provider) {
            return Err(error);
        }
        let operation = format!(
            "install-{}-{}",
            seq_clis::now_ms(),
            NEXT_OPERATION.fetch_add(1, Ordering::Relaxed)
        );
        let cancel = Arc::new(AtomicBool::new(false));
        {
            let mut ops = OPERATIONS
                .lock()
                .map_err(|_| "the installer state is poisoned")?;
            if ops.states.get(provider).is_some_and(|s| {
                matches!(
                    s.phase,
                    InstallPhase::Downloading | InstallPhase::Extracting | InstallPhase::Verifying
                )
            }) {
                return Err(format!("{provider} is already installing"));
            }
            ops.cancels.insert(operation.clone(), cancel.clone());
        }
        let data = self.here().data;
        let events = self.events.clone();
        let provider_owned = provider.to_string();
        let operation_for_thread = operation.clone();
        crate::rt::spawn_blocking(move || {
            let provider = provider_owned;
            let operation = operation_for_thread;
            let mut emit_progress = |p: InstallProgress| {
                if matches!(
                    p.phase,
                    InstallPhase::Succeeded | InstallPhase::Failed | InstallPhase::Cancelled
                ) {
                    forget_cancel(&operation);
                }
                set_state(
                    ProviderInstallState {
                        provider: provider.clone(),
                        operation_id: Some(operation.clone()),
                        phase: p.phase,
                        downloaded_bytes: p.downloaded_bytes,
                        total_bytes: p.total_bytes,
                        message: p.message,
                    },
                    &events,
                );
            };
            let result = perform_install(&provider, &data, &cancel, &mut emit_progress);
            if let Err(message) = result {
                let phase = if cancel.load(Ordering::Relaxed) {
                    InstallPhase::Cancelled
                } else {
                    InstallPhase::Failed
                };
                forget_cancel(&operation);
                set_state(
                    ProviderInstallState {
                        provider: provider.clone(),
                        operation_id: Some(operation.clone()),
                        phase,
                        downloaded_bytes: 0,
                        total_bytes: None,
                        message: Some(message),
                    },
                    &events,
                );
            }
            #[cfg(test)]
            test_hold_finished();
            forget_cancel(&operation);
            crate::flows::READS.forget(crate::flows::invalidated_by(INSTALL_PROGRESS_TOPIC));
        });
        Ok(operation)
    }

    /// Cancel one running managed install. Already verified bytes may remain in staging, never published.
    pub fn provider_install_cancel(&self, operation_id: &str) -> R<()> {
        let ops = OPERATIONS
            .lock()
            .map_err(|_| "the installer state is poisoned")?;
        let Some(cancel) = ops.cancels.get(operation_id) else {
            return Err("that install is not running".into());
        };
        cancel.store(true, Ordering::Relaxed);
        #[cfg(test)]
        TEST_INSTALL_WAKE.1.notify_all();
        Ok(())
    }

    /// Remove Sequence's managed runtime for a provider. Explicitly chosen programs inside that
    /// tree are protected rather than silently deleted.
    pub fn provider_install_remove(&self, provider: &str) -> R<()> {
        if let Some(error) = self.install_lease_error(provider) {
            return Err(error);
        }
        if matches!(
            self.provider_install_state(provider).phase,
            InstallPhase::Downloading | InstallPhase::Extracting | InstallPhase::Verifying
        ) {
            return Err(format!("{provider} is already installing"));
        }
        let data = self.here().data;
        match provider {
            "codex" => {
                let root = seq_clis::codex_managed::managed_directory(&data);
                protect_explicit_path(provider, &root)?;
                seq_clis::codex_managed::remove_managed_codex(&data).map_err(e)
            }
            "antigravity" => {
                let Some(root) = seq_clis::antigravity::managed_directory(&data) else {
                    return Ok(());
                };
                protect_explicit_path(provider, &root)?;
                seq_clis::managed::remove_tree_windows_retry(&root).map_err(e)
            }
            _ => Err(format!("{provider} has no managed install")),
        }?;
        if let Ok(mut ops) = OPERATIONS.lock() {
            ops.states
                .insert(provider.into(), ProviderInstallState::idle(provider));
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{channel_events, Api, ApprovalHub};
    use sequence_core::{approval::Mode, Store};
    use std::time::{Duration, Instant};

    fn api() -> (Api, async_channel::Receiver<crate::Event>) {
        let (events, rx) = channel_events();
        let (hub, _) = ApprovalHub::new(Mode::Ask);
        (
            Api {
                store: Arc::new(Mutex::new(Store::memory_db().unwrap())),
                trace_db_path: None,
                hub,
                socket: PathBuf::new(),
                runs: Arc::default(),
                events,
                live: Default::default(),
            },
            rx,
        )
    }

    fn state_from(
        rx: &async_channel::Receiver<crate::Event>,
        phase: InstallPhase,
    ) -> ProviderInstallState {
        let until = Instant::now() + Duration::from_secs(3);
        loop {
            let left = until.saturating_duration_since(Instant::now());
            assert!(!left.is_zero(), "timed out waiting for {phase:?}");
            let (topic, payload) =
                crate::rt::block_on(async { tokio::time::timeout(left, rx.recv()).await })
                    .unwrap()
                    .unwrap();
            assert_eq!(topic, INSTALL_PROGRESS_TOPIC);
            let state: ProviderInstallState = serde_json::from_value(payload).unwrap();
            if state.phase == phase {
                return state;
            }
        }
    }

    fn reset() {
        let mut ops = OPERATIONS.lock().unwrap();
        ops.states.remove("codex");
        ops.cancels.clear();
        *TEST_INSTALL_BEHAVIOR.lock().unwrap() = None;
        set_test_hold_finished(false);
    }

    #[test]
    fn managed_install_operations_report_progress_cancel_and_never_overlap() {
        reset();
        let (api, rx) = api();
        assert!(api
            .provider_install_start("gemini")
            .unwrap_err()
            .contains("no managed install"));
        let idle = api.provider_install_state("codex");
        assert_eq!((idle.phase, idle.operation_id), (InstallPhase::Idle, None));
        // Each worker stops right after its last state: an operation that announced its end must already be over,
        // however late its thread runs on.
        set_test_hold_finished(true);

        *TEST_INSTALL_BEHAVIOR.lock().unwrap() = Some(TestInstallBehavior::WaitForCancel);
        let first = api.provider_install_start("codex").unwrap();
        let downloading = state_from(&rx, InstallPhase::Downloading);
        assert_eq!(downloading.operation_id.as_deref(), Some(first.as_str()));
        assert!(api
            .provider_install_start("codex")
            .unwrap_err()
            .contains("already installing"));
        assert!(api
            .provider_install_remove("codex")
            .unwrap_err()
            .contains("already installing"));
        api.provider_install_cancel(&first).unwrap();
        let cancelled = state_from(&rx, InstallPhase::Cancelled);
        assert_eq!(cancelled.operation_id.as_deref(), Some(first.as_str()));
        assert!(
            api.provider_install_cancel(&first).is_err(),
            "a finished operation is not running"
        );

        *TEST_INSTALL_BEHAVIOR.lock().unwrap() = Some(TestInstallBehavior::Succeed);
        let second = api.provider_install_start("codex").unwrap();
        let done = state_from(&rx, InstallPhase::Succeeded);
        assert_eq!(done.operation_id.as_deref(), Some(second.as_str()));
        assert_eq!((done.downloaded_bytes, done.total_bytes), (2, Some(2)));
        assert!(
            api.provider_install_cancel(&second).is_err(),
            "a finished operation is not running"
        );

        *TEST_INSTALL_BEHAVIOR.lock().unwrap() = Some(TestInstallBehavior::Fail);
        let third = api.provider_install_start("codex").unwrap();
        let failed = state_from(&rx, InstallPhase::Failed);
        assert_eq!(failed.operation_id.as_deref(), Some(third.as_str()));
        assert_eq!(failed.message.as_deref(), Some("the test install failed"));
        reset();
    }

    #[test]
    fn managed_install_and_removal_refuse_a_sign_in_or_turn_lease() {
        reset();
        let (api, _rx) = api();
        let sign_in = sign_in_lease("codex");
        assert!(api
            .provider_install_start("codex")
            .unwrap_err()
            .contains("sign-in"));
        assert!(api
            .provider_install_remove("codex")
            .unwrap_err()
            .contains("sign-in"));
        drop(sign_in);

        let thread = api
            .store
            .lock()
            .unwrap()
            .create_thread("managed install lease", "codex", None)
            .unwrap();
        api.store
            .lock()
            .unwrap()
            .set_thread_status(thread, sequence_core::store::ThreadStatus::Running, 1)
            .unwrap();
        assert!(api
            .provider_install_start("codex")
            .unwrap_err()
            .contains("while codex is running"));
        assert!(api
            .provider_install_remove("codex")
            .unwrap_err()
            .contains("while codex is running"));
        reset();
    }
}
