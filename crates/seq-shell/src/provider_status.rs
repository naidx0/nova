//! Provider status checks the person asks for, one provider at a time. A pick in Add provider, its Retry and an added
//! row's Check again run the free probe (`seq_providers::probe::check`, after T3 Code's provider snapshot, MIT, T3
//! Tools Inc.): installed and version, signed in or out with the fix, how it is signed in, and its models. No check
//! spends a token or polls at idle; the one boot check is adoption's, of a CLI Nova holds no account for
//! ([`Api::adopt_signed_in_clis`]).

use crate::Api;
use seq_providers::probe::ProbeResult;
use seq_providers::status::{Book, ProviderStatus};
use sequence_core::sync::Mutex;
use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::LazyLock;

/// The rows by data folder: one app has one set of providers, and test apps never share theirs.
static BOOKS: LazyLock<Mutex<BTreeMap<PathBuf, Book>>> = LazyLock::new(Mutex::default);
/// The `app_kv` key listing the providers [`Api::adopt_signed_in_clis`] has added, one per line.
const ADOPTED_KEY: &str = "accounts.adopted";
/// One check at a time: two presses never spawn the same CLI together.
static CHECKING: Mutex<()> = Mutex::new(());

/// The ACP agents this process has asked for their permission modes: each is asked at most once, one at a time.
static MODES_ASKED: LazyLock<Mutex<std::collections::BTreeSet<String>>> =
    LazyLock::new(Mutex::default);

/// An ACP agent's own permission modes before its first run on this computer (its modes come only in a session
/// answer): the list the models cache keeps for its CLI version, else one probe of the agent, `initialize` and
/// `session/new` with no prompt (`seq_providers::modes::probe_acp`), kept there for that version. Each agent is asked at
/// most once per process; `None` when it is not installed, not an ACP agent, or lists no modes.
pub(crate) fn acp_modes_before_first_run(
    live: Option<std::sync::Arc<crate::live::Live>>,
    agent: &str,
) -> Option<seq_providers::modes::ProviderModes> {
    let acp = seq_providers::acp_args(agent)?;
    let mut asked = MODES_ASKED.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(m) = seq_providers::modes::provider_modes(agent) {
        return Some(m);
    }
    if !asked.insert(agent.to_string()) {
        return None;
    }
    let detected = live
        .as_ref()
        .map_or_else(seq_clis::detect, |l| l.detected());
    let cli = detected.into_iter().find(|d| d.kind == agent)?;
    let version = seq_clis::read_version(&cli.path, &[]);
    let path = seq_providers::models::cache_path(
        &live
            .as_ref()
            .map_or_else(crate::live::data_dir, |l| l.data.clone()),
    );
    if let Some(m) = seq_providers::models::Cache::load(&path).modes_for(agent, version.as_deref())
    {
        seq_providers::modes::remember(m.clone());
        return Some(m.clone());
    }
    let account = live.as_ref().map_or_else(
        || seq_providers::AccountEnv {
            provider: agent.into(),
            ..Default::default()
        },
        |l| l.account_for(0, agent),
    );
    let cwd = std::env::temp_dir();
    let m = crate::rt::block_on(seq_providers::modes::probe_acp(
        agent, &cli.path, acp, &account, &cwd,
    ))
    .ok()
    .flatten()?;
    let mut cache = seq_providers::models::Cache::load(&path);
    cache.keep_modes(version, m.clone());
    let _ = cache.save(&path);
    Some(m)
}

/// Forget which agents were asked, as a new process would.
#[cfg(all(test, unix))]
pub(crate) fn forget_probes() {
    MODES_ASKED
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .clear();
}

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
    /// read one list (the menu once said "No models" for a signed-in Antigravity whose dialog had listed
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

    /// Every agent CLI signed in at its own home joins the usage set once, as Use CLI account adds it. Usage lists the
    /// accounts Nova holds, so a Claude Code signed in before Nova was (on a Mac its sign-in is in the Keychain, never
    /// a file) did not show beside a Codex the person had added. Signed in is what the CLI's own check says; a provider
    /// turned off, one already held and one adopted before (the person may have removed it since) are left alone.
    /// The real app runs this once per launch, off the UI thread (seq-bridge `boot::start_services`).
    pub fn adopt_signed_in_clis(&self) -> crate::R<Vec<seq_accounts::Account>> {
        use crate::e;
        let off = crate::limits_probe::providers_off(&self.status_book_key());
        let before = self.store.lock().map_err(e)?.kv(ADOPTED_KEY).map_err(e)?;
        let mut once: std::collections::BTreeSet<String> = before
            .unwrap_or_default()
            .lines()
            .map(String::from)
            .collect();
        let db = crate::accounts::db(self)?;
        let held: Vec<String> = db
            .list()
            .map_err(e)?
            .into_iter()
            .map(|a| a.provider)
            .collect();
        let mut adopted = Vec::new();
        for kind in self.installed_ids() {
            if held.contains(&kind)
                || once.contains(&kind)
                || off.contains(&kind)
                || !sequence_core::providers::shown(&kind)
            {
                continue;
            }
            let st = self.provider_status_check_one(&kind);
            if st.result.auth.status != seq_providers::probe::AuthStatus::Authenticated {
                continue;
            }
            let label = st.result.auth.email.unwrap_or(st.name);
            adopted.push(crate::accounts::use_default(&db, &kind, &label, "default")?);
            once.insert(kind);
            let list = once.iter().cloned().collect::<Vec<_>>().join("\n");
            self.store
                .lock()
                .map_err(e)?
                .set_kv(ADOPTED_KEY, &list)
                .map_err(e)?;
        }
        Ok(adopted)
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
    use sequence_core::detect::DetectedCli;

    #[cfg(unix)]
    fn fake(name: &str) -> std::path::PathBuf {
        std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../tests/fixtures/fake-bins")
            .join(name)
    }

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

    #[test]
    fn the_workbench_uses_the_model_cache_of_its_own_profile() {
        let dir = tempfile::tempdir().unwrap();
        let api = api_with_detect(dir.path(), Box::new(Vec::new));
        let mut model = sequence_core::providers::registry()
            .provider("codex")
            .unwrap()
            .models[0]
            .clone();
        model.id = "profile-only-model".into();
        let effort = model.efforts[0].clone();
        let pick = || api.v2_set_default_model("codex".into(), model.id.clone(), effort.clone());
        assert!(pick().is_err(), "unknown before the provider check");
        api.remember_models("codex", std::slice::from_ref(&model));
        pick().unwrap();
        let saved = api.v2_model_defaults().unwrap().default.unwrap();
        assert_eq!(saved.model, model.id);
        let modes = api
            .v2_permission_modes(None, model.id, None)
            .unwrap()
            .unwrap();
        assert_eq!(modes.provider, "codex");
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

    /// A signed-in Antigravity's Default model dropdown listed its models while the model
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

    /// Gemini CLI must not appear in providers or the model picker: no list a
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

    #[cfg(unix)]
    fn acp_agent(dir: &std::path::Path) -> std::sync::Arc<crate::Api> {
        api_with_detect(
            dir,
            Box::new(|| {
                vec![DetectedCli {
                    kind: "antigravity".into(),
                    name: "Antigravity".into(),
                    path: fake("fake-acp"),
                }]
            }),
        )
    }

    #[cfg(unix)]
    fn calls(path: &std::path::Path) -> Vec<String> {
        std::fs::read_to_string(path)
            .unwrap_or_default()
            .lines()
            .map(String::from)
            .collect()
    }

    /// An ACP agent's composer showed no permission pill until it had run once here. Before that first run the pill
    /// asks the agent the way it answers: `initialize` and one `session/new`, no prompt. It asks once, and keeps the
    /// answer in the models cache under the CLI version.
    #[cfg(unix)]
    #[test]
    fn an_acp_agents_modes_show_before_its_first_run_from_one_probe() {
        let dir = tempfile::tempdir().unwrap();
        let log = dir.path().join("calls.txt");
        std::env::set_var("FAKE_ACP_MODES", "1");
        std::env::set_var("FAKE_ACP_CALLS", &log);
        let api = acp_agent(dir.path());
        let read = || {
            api.v2_permission_modes(None, "antigravity".into(), None)
                .unwrap()
                .expect("the agent's own modes before any run")
        };
        let m = read();
        assert_eq!(
            (
                m.modes.iter().map(|x| x.id.as_str()).collect::<Vec<_>>(),
                m.selected.as_str()
            ),
            (vec!["ask", "code", "architect"], "code")
        );
        assert_eq!(calls(&log), ["initialize", "session/new"], "no prompt");
        assert_eq!(read(), m);
        assert_eq!(calls(&log).len(), 2, "asked once");
        let version = crate::commands::cli_versions(&api.detected())
            .get("antigravity")
            .cloned();
        let path = seq_providers::models::cache_path(&dir.path().join("data"));
        assert_eq!(
            seq_providers::models::Cache::load(&path)
                .modes_for("antigravity", version.as_deref())
                .map(|c| c.default.as_str()),
            Some("code"),
            "kept for this CLI version"
        );
    }

    /// A list kept for this CLI version is read back without starting the agent; an agent whose answer lists no modes
    /// still shows no pill (and is asked once).
    #[cfg(unix)]
    #[test]
    fn a_kept_list_starts_nothing_and_a_modeless_agent_shows_no_pill() {
        let dir = tempfile::tempdir().unwrap();
        let log = dir.path().join("calls.txt");
        std::env::set_var("FAKE_ACP_CALLS", &log);
        std::env::remove_var("FAKE_ACP_MODES");
        let api = acp_agent(dir.path());
        assert_eq!(
            api.v2_permission_modes(None, "antigravity".into(), None)
                .unwrap(),
            None
        );
        assert_eq!(calls(&log), ["initialize", "session/new"]);
        assert_eq!(
            api.v2_permission_modes(None, "antigravity".into(), None)
                .unwrap(),
            None
        );
        assert_eq!(calls(&log).len(), 2, "a modeless agent is asked once");

        let dir = tempfile::tempdir().unwrap();
        let log = dir.path().join("calls.txt");
        std::env::set_var("FAKE_ACP_CALLS", &log);
        let api = acp_agent(dir.path());
        let version = crate::commands::cli_versions(&api.detected())
            .get("antigravity")
            .cloned();
        let path = seq_providers::models::cache_path(&dir.path().join("data"));
        let mut cache = seq_providers::models::Cache::default();
        cache.keep_modes(
            version,
            seq_providers::modes::ProviderModes {
                provider: "antigravity".into(),
                modes: vec![seq_providers::modes::ModeOption {
                    id: "careful".into(),
                    label: "Careful".into(),
                    detail: String::new(),
                    kind: seq_providers::modes::ModeKind::Other,
                }],
                default: "careful".into(),
            },
        );
        cache.save(&path).unwrap();
        // This process already asked once above; a kept list is what a new process reads, so forget the ask.
        super::forget_probes();
        let m = api
            .v2_permission_modes(None, "antigravity".into(), None)
            .unwrap()
            .expect("the kept list");
        assert_eq!(m.selected, "careful");
        assert!(
            calls(&log).is_empty(),
            "nothing was started: {:?}",
            calls(&log)
        );
    }

    /// Usage listed only the CLIs a person had added by hand: Claude Code signed in on a Mac (its sign-in is in the
    /// Keychain, so its home holds no credential file) beside an added Codex showed Codex alone. Each CLI the CLI's own
    /// check finds signed in at its own home joins the usage set, once: a signed-out one, a provider turned off and one
    /// the person removed afterwards stay out.
    #[test]
    fn signed_in_clis_join_the_usage_set_once() {
        let bin = |name: &str| {
            std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("../../tests/fixtures/fake-bins")
                .join(name)
                .with_extension(if cfg!(windows) { "cmd" } else { "" })
        };
        let dir = tempfile::tempdir().unwrap();
        let (data, home) = (dir.path().join("data"), dir.path().join("home"));
        // Claude Code signed in as its `auth status` says, with no `.credentials.json` in its home.
        std::fs::create_dir_all(home.join(".claude")).unwrap();
        std::fs::write(home.join(".claude/.signed-in"), "").unwrap();
        let detected = vec![
            DetectedCli {
                kind: "claude".into(),
                name: "Claude Code".into(),
                path: bin("fake-claude"),
            },
            DetectedCli {
                kind: "codex".into(),
                name: "Codex".into(),
                path: bin("fake-codex"),
            },
        ];
        let api = api_with_detect(dir.path(), Box::new(move || detected.clone()));
        let usage = || -> Vec<String> {
            let accounts = seq_accounts::Accounts::open(data.clone(), home.clone()).unwrap();
            crate::limits_probe::usage_accounts(&data, accounts.list().unwrap())
                .into_iter()
                .map(|a| a.provider)
                .collect()
        };
        assert!(usage().is_empty());

        let adopted = api.adopt_signed_in_clis().unwrap();
        assert_eq!(
            adopted
                .iter()
                .map(|a| a.provider.as_str())
                .collect::<Vec<_>>(),
            ["claude"],
            "only the signed-in CLI joins"
        );
        assert!(adopted[0].imported, "the CLI's own home, never a copy");
        assert_eq!(usage(), ["claude"], "Usage lists Claude Code");
        assert!(
            api.adopt_signed_in_clis().unwrap().is_empty(),
            "held already"
        );

        // Removed by the person: it stays removed on the next launch.
        let accounts = seq_accounts::Accounts::open(data.clone(), home.clone()).unwrap();
        accounts.remove(&adopted[0].id).unwrap();
        assert!(api.adopt_signed_in_clis().unwrap().is_empty());
        assert!(usage().is_empty());

        // A provider turned off is never adopted, even once signed in.
        std::fs::create_dir_all(home.join(".codex")).unwrap();
        std::fs::write(home.join(".codex/.signed-in"), "").unwrap();
        std::fs::write(
            data.join("ui-settings.json"),
            r#"{"providers.off":"codex"}"#,
        )
        .unwrap();
        assert!(api.adopt_signed_in_clis().unwrap().is_empty());
        std::fs::remove_file(data.join("ui-settings.json")).unwrap();
        let codex = api.adopt_signed_in_clis().unwrap();
        assert_eq!(
            codex
                .iter()
                .map(|a| a.provider.as_str())
                .collect::<Vec<_>>(),
            ["codex"],
            "turned back on and signed in, it joins"
        );
    }
}
