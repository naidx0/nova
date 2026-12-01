//! Provider status checks the person asks for, one provider at a time. A pick in Add provider, its Retry and an added
//! row's Check again run the free probe (`seq_providers::probe::check`, after T3 Code's provider snapshot, MIT, T3
//! Tools Inc.): installed and version, signed in or out with the fix, how it is signed in, and its models. No check
//! spends a token, scans every CLI, starts at boot or polls at idle.

use crate::Api;
use seq_providers::probe::ProbeResult;
use seq_providers::status::{Book, ProviderStatus};
use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::{LazyLock, Mutex};

/// The rows by data folder: one app has one set of providers, and test apps never share theirs.
static BOOKS: LazyLock<Mutex<BTreeMap<PathBuf, Book>>> = LazyLock::new(Mutex::default);
/// One check at a time: two presses never spawn the same CLI together.
static CHECKING: Mutex<()> = Mutex::new(());

fn now_ms() -> i64 {
    jiff::Timestamp::now().as_millisecond()
}

fn row(kind: &str, name: String, result: ProbeResult) -> ProviderStatus {
    ProviderStatus {
        provider: kind.into(),
        name,
        checked_at: now_ms(),
        result,
    }
}

impl Api {
    /// What each provider's last person-asked check found (empty before the first).
    pub fn provider_status(&self) -> Vec<ProviderStatus> {
        BOOKS
            .lock()
            .unwrap()
            .get(&self.status_book_key())
            .map_or_else(Vec::new, Book::rows)
    }

    /// The models a check just read are the models the pickers list: Add provider's Default model and the model menu
    /// read one list (Max's walk, Nov 25: the menu said "No models" for a signed-in Antigravity whose dialog had listed
    /// them). The check wrote only its own row before; the menu reads the models cache.
    fn remember_models(&self, kind: &str, models: &[sequence_core::providers::Model]) {
        if models.is_empty() {
            return;
        }
        let data = match self.live.get() {
            Some(l) => l.data.clone(),
            None => crate::live::data_dir(),
        };
        let path = seq_providers::models::cache_path(&data);
        let mut cache = seq_providers::models::Cache::load(&path);
        if cache
            .providers
            .get(kind)
            .is_some_and(|e| e.models == models)
        {
            return;
        }
        cache.providers.insert(
            kind.to_string(),
            seq_providers::models::CacheEntry {
                at_ms: now_ms(),
                version: None,
                models: models.to_vec(),
            },
        );
        let _ = cache.save(&path);
    }

    /// Checks only the provider the person picked or asked about. A missing CLI files a "not installed" row without
    /// touching any other provider's row; calling it again is the Retry after its install.
    pub fn provider_status_check_one(&self, kind: &str) -> ProviderStatus {
        self.provider_status_check_one_within(kind, seq_providers::probe::ACP_AUTH_TIMEOUT)
    }

    fn provider_status_check_one_within(
        &self,
        kind: &str,
        acp_timeout: std::time::Duration,
    ) -> ProviderStatus {
        let registry = sequence_core::providers::registry();
        let name = registry
            .provider(kind)
            .map(|p| p.name.clone())
            .unwrap_or_else(|| kind.to_string());
        // A hidden provider (Gemini CLI) is never checked for a list the person sees.
        if !sequence_core::providers::shown(kind) {
            let missing = ProbeResult::not_installed(&name);
            return row(kind, name, missing);
        }
        let _one = CHECKING.lock().unwrap_or_else(|e| e.into_inner());
        let found = self.detected().into_iter().find(|d| d.kind == kind);
        let result = match found {
            None => ProbeResult::not_installed(&name),
            Some(d) => {
                let p = registry.providers.iter().find(|p| p.id == d.kind);
                let acp = p
                    .filter(|p| !p.acp.is_empty() || p.local)
                    .map(|p| p.acp.clone());
                let account = self.status_account(&d.kind);
                let cwd = account
                    .config_dir
                    .parent()
                    .filter(|h| h.is_dir())
                    .map(std::path::Path::to_path_buf)
                    .unwrap_or_else(std::env::temp_dir);
                crate::rt::block_on(async move {
                    seq_providers::probe::check_within(
                        &d.kind,
                        &d.name,
                        &d.path,
                        acp.as_deref(),
                        &account,
                        &cwd,
                        acp_timeout,
                    )
                    .await
                })
            }
        };
        self.remember_models(kind, &result.models);
        let row = BOOKS
            .lock()
            .unwrap()
            .entry(self.status_book_key())
            .or_default()
            .apply_one(kind.to_string(), name, result, now_ms());
        self.events.emit(
            "providers://status",
            serde_json::json!({ "checked": 1, "provider": kind }),
        );
        row
    }

    fn status_book_key(&self) -> PathBuf {
        self.live
            .get()
            .map_or_else(crate::live::data_dir, |live| live.data.clone())
    }

    /// The environment a CLI's check runs with: the account a new chat runs on (its default home without one).
    fn status_account(&self, kind: &str) -> seq_providers::AccountEnv {
        match self.live.get() {
            Some(live) => live.account_for(0, kind),
            None => seq_providers::AccountEnv {
                provider: kind.into(),
                ..Default::default()
            },
        }
    }
}

#[cfg(test)]
mod tests {
    #[cfg(unix)]
    use super::*;
    #[cfg(unix)]
    use seq_providers::probe::AuthStatus;
    #[cfg(unix)]
    use sequence_core::detect::DetectedCli;

    #[cfg(unix)]
    fn fake(name: &str) -> std::path::PathBuf {
        std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../tests/fixtures/fake-bins")
            .join(name)
    }

    #[cfg(unix)]
    fn api_with_detect(
        dir: &std::path::Path,
        detect: Box<dyn Fn() -> Vec<DetectedCli> + Send + Sync>,
    ) -> std::sync::Arc<crate::Api> {
        let api = crate::tests::file_api(dir);
        let live = crate::live::Live::new_in(
            api.store.clone(),
            api.hub.clone(),
            api.runs.clone(),
            dir.join("approvals.sock"),
            dir.join("no-seqd"),
            std::sync::Arc::new(crate::NoEvents),
            dir.join("data"),
            dir.join("home"),
            detect,
        );
        let _ = api.live.set(live);
        std::sync::Arc::new(api)
    }

    /// A person-asked check uses the app's injected detector and files what the provider probe answers: version,
    /// sign-in and models. The fake Claude Code is signed in through the marker in its default config home.
    #[cfg(unix)]
    #[test]
    fn a_check_uses_the_apps_detector_and_files_the_row() {
        let dir = tempfile::tempdir().unwrap();
        let home = dir.path().join("home");
        std::fs::create_dir_all(home.join(".claude")).unwrap();
        std::fs::write(home.join(".claude/.signed-in"), "").unwrap();
        let api = api_with_detect(
            dir.path(),
            Box::new(|| {
                vec![DetectedCli {
                    kind: "claude".into(),
                    name: "Claude Code (the boot's)".into(),
                    path: fake("fake-claude"),
                }]
            }),
        );
        let row = api.provider_status_check_one("claude");
        assert_eq!(row.name, "Claude Code");
        assert!(
            row.result.installed && row.result.version.is_some(),
            "{row:?}"
        );
        assert!(!row.result.models.is_empty(), "its models: {row:?}");
        assert_eq!(
            row.result.auth.status,
            AuthStatus::Authenticated,
            "its sign-in was asked: {row:?}"
        );
        assert!(
            api.provider_status().iter().any(|r| r.provider == "claude"),
            "the row is what provider_status reads"
        );
    }

    /// Max's walk (Nov 25, 14.png): a signed-in Antigravity's Default model dropdown listed its models while the model
    /// menu said "No models". The menu reads the models cache; the check now keeps what it read there, so both list
    /// the same models.
    #[cfg(unix)]
    #[test]
    fn a_check_keeps_the_models_it_read_for_the_model_menu() {
        let dir = tempfile::tempdir().unwrap();
        std::env::set_var("FAKE_ACP_CONFIG", "1");
        let api = api_with_detect(
            dir.path(),
            Box::new(|| {
                vec![DetectedCli {
                    kind: "antigravity".into(),
                    name: "Antigravity".into(),
                    path: fake("fake-acp"),
                }]
            }),
        );
        let path = seq_providers::models::cache_path(&dir.path().join("data"));
        assert!(
            seq_providers::models::Cache::load(&path)
                .providers
                .is_empty(),
            "nothing is cached before a check"
        );
        let row = api.provider_status_check_one("antigravity");
        let listed: Vec<_> = row.result.models.iter().map(|m| m.id.clone()).collect();
        assert_eq!(
            listed,
            ["swe-fast", "swe-max"],
            "the dialog's list: {row:?}"
        );
        let cache = seq_providers::models::Cache::load(&path);
        let kept: Vec<_> = cache.providers["antigravity"]
            .models
            .iter()
            .map(|m| m.id.clone())
            .collect();
        assert_eq!(kept, listed, "the menu's list is the dialog's");
    }

    /// Provider doctor, person-picked: a check names one provider and probes only that one. When its CLI is missing
    /// the row says so; after the person installs it, the same check is the retry and finds it. Another provider the
    /// detector also names is never probed or filed.
    #[cfg(unix)]
    #[test]
    fn a_check_of_one_provider_retries_only_that_provider() {
        let dir = tempfile::tempdir().unwrap();
        let installed = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
        let flag = installed.clone();
        let detect = move || {
            if !flag.load(std::sync::atomic::Ordering::SeqCst) {
                return vec![DetectedCli {
                    kind: "kiro".into(),
                    name: "Kiro".into(),
                    path: fake("fake-claude"),
                }];
            }
            vec![
                DetectedCli {
                    kind: "grok".into(),
                    name: "Grok".into(),
                    path: fake("fake-claude"),
                },
                DetectedCli {
                    kind: "kiro".into(),
                    name: "Kiro".into(),
                    path: fake("fake-claude"),
                },
            ]
        };
        let api = api_with_detect(dir.path(), Box::new(detect));

        let missing = api.provider_status_check_one("grok");
        assert!(!missing.result.installed, "{missing:?}");
        installed.store(true, std::sync::atomic::Ordering::SeqCst);
        let found =
            api.provider_status_check_one_within("grok", std::time::Duration::from_millis(500));
        assert!(
            found.result.installed,
            "the retry found the picked CLI: {found:?}"
        );
        assert!(
            api.provider_status().iter().all(|r| r.provider != "kiro"),
            "the other detected provider was never checked"
        );
    }

    /// Review 12 (Max, Nov 24: "Gemini CLI still appears in providers and the model picker; it must not"): no list a
    /// person sees holds a hidden provider, derived over `providers::HIDDEN` and each list: the agents the app names
    /// (`detect::KNOWN`), the picker's registry, provider status, the accounts in Settings, the usage set, and what a
    /// direct adoption call would add. Claude is in each list (it is not empty by accident), and the run registry
    /// keeps Gemini CLI with its ACP arguments.
    #[cfg(unix)]
    #[test]
    fn gemini_cli_is_listed_nowhere() {
        use sequence_core::providers::{registry, HIDDEN};
        let dir = tempfile::tempdir().unwrap();
        let (data, home) = (dir.path().join("data"), dir.path().join("home"));
        // Gemini CLI signed in at its default home, beside Claude Code's.
        std::fs::create_dir_all(home.join(".gemini")).unwrap();
        std::fs::write(home.join(".gemini/oauth_creds.json"), "opaque fixture").unwrap();
        std::fs::create_dir_all(home.join(".claude")).unwrap();
        std::fs::write(home.join(".claude/.credentials.json"), "opaque fixture").unwrap();
        let accounts = seq_accounts::Accounts::open(data.clone(), home.clone())
            .unwrap()
            .with_store(Box::new(seq_vault::MemStore::default()));
        accounts.add("gemini", "Gemini", None, false).unwrap();
        let adopted: Vec<String> = accounts
            .adopt_detected_defaults()
            .unwrap()
            .into_iter()
            .map(|a| a.provider)
            .collect();
        let found: Vec<String> = accounts
            .detect()
            .found
            .into_iter()
            .map(|f| f.provider)
            .collect();
        let api = api_with_detect(
            dir.path(),
            Box::new(|| {
                vec![
                    DetectedCli {
                        kind: "claude".into(),
                        name: "Claude Code".into(),
                        path: fake("fake-claude"),
                    },
                    DetectedCli {
                        kind: "gemini".into(),
                        name: "Gemini CLI".into(),
                        path: fake("fake-claude"),
                    },
                ]
            }),
        );
        let _ = api.provider_status_check_one("claude");
        let before = api.provider_status();
        let _ = api.provider_status_check_one("gemini");
        assert_eq!(
            api.provider_status().len(),
            before.len(),
            "the hidden provider was not filed"
        );
        let settings: Vec<String> = crate::accounts::list(&accounts)
            .unwrap()
            .into_iter()
            .map(|p| p.provider)
            .collect();
        let usage: Vec<String> =
            crate::limits_probe::usage_accounts(&data, accounts.list().unwrap())
                .into_iter()
                .map(|a| a.provider)
                .collect();
        let lists: Vec<(&str, Vec<String>)> = vec![
            (
                "the agents the app names",
                sequence_core::detect::KNOWN
                    .iter()
                    .map(|k| k.0.to_string())
                    .collect(),
            ),
            (
                "the model picker",
                Api::list_models()
                    .providers
                    .into_iter()
                    .map(|p| p.id)
                    .collect(),
            ),
            (
                "provider status",
                api.provider_status()
                    .into_iter()
                    .map(|r| r.provider)
                    .collect(),
            ),
            ("Settings accounts", settings),
            ("the usage set", usage),
            ("found on this computer", found),
            ("adopted", adopted),
        ];
        for (what, list) in &lists {
            assert!(
                list.iter().any(|p| p == "claude"),
                "{what} lists Claude: {list:?}"
            );
            for h in HIDDEN {
                assert!(!list.iter().any(|p| p == h), "{what} lists {h}: {list:?}");
            }
        }
        let gemini = registry()
            .provider("gemini")
            .expect("runs still resolve Gemini CLI");
        assert!(!gemini.acp.is_empty(), "its ACP support stays");
    }
}
