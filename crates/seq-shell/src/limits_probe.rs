//! Plan limits asked for, not waited for (every account once read "No limit data"). Limits used to arrive only as
//! a side effect of a run inside Nova (Codex's `account/rateLimits/read` at session start, Claude's `rate_limit_event`
//! or a statusline hook nobody installs), so a fresh install showed none. T3 Code asks each provider directly, as part
//! of its provider snapshot (`packages/provider-core/src/server/snapshotProbe.ts`, `usageLimits.ts`,
//! `apps/server/src/provider/ClaudeProvider.ts`, `claudeUsageLimits.ts`, `CodexProvider.ts`; MIT, T3 Tools Inc.). This
//! is that probe: each added Claude, Codex and Antigravity account is asked when Usage opens or the person asks; what comes back lands
//! in `usage.db` (`limit_snapshots`), and when no limit comes back the reason does (`limit_probes`), so the page says
//! signed out, API key with no plan limits, or the probe failed, instead of a bare "No limit data".

use seq_accounts::{Account, AccountKind};
use seq_providers::models::LimitsAnswer;
use seq_usage::{ProbeReason, Usage};
use serde_json::Value;

/// Asks one account's CLI for its limits. The app's asks the real CLI ([`CliProber`]); a test injects a fake.
pub trait Prober {
    fn probe(&self, account: &Account) -> Result<LimitsAnswer, String>;
}

/// The providers whose CLI can be asked for plan limits.
pub fn probes(provider: &str) -> bool {
    matches!(provider, "claude" | "codex" | "antigravity" | "gemini")
}

/// Why a Claude account has no plan limits, from what `initialize` said about its sign-in: an API key or a cloud
/// provider (Bedrock, Vertex) has none; no sign-in at all is signed out (T3 Code's `claudeAuthMetadata`).
fn claude_without_limits(init: &Value) -> ProbeReason {
    let a = &init["account"];
    let has = |k: &str| a[k].as_str().is_some_and(|s| !s.is_empty());
    // `apiProvider` is `firstParty` for a claude.ai sign-in too (claude 2.1.x); only Bedrock, Vertex and the like are
    // a cloud provider's.
    let cloud = a["apiProvider"]
        .as_str()
        .is_some_and(|p| !p.is_empty() && p != "firstParty");
    if has("apiKeySource") || cloud {
        ProbeReason::NoPlanLimits
    } else if !has("email") && !has("subscriptionType") && !has("tokenSource") {
        ProbeReason::SignedOut
    } else {
        ProbeReason::NoPlanLimits
    }
}

/// Whether a CLI's error is it asking for a sign-in.
fn says_signed_out(message: &str) -> bool {
    let m = message.to_lowercase();
    [
        "not logged in",
        "not signed in",
        "login required",
        "unauthorized",
        "please log in",
        "please login",
        "auth",
    ]
    .iter()
    .any(|w| m.contains(w))
}

/// Stores what one probe heard for `account_id`: the snapshots, and the reason. Returns the reason.
pub fn record(
    usage: &Usage,
    provider: &str,
    account_id: &str,
    heard: Result<LimitsAnswer, String>,
    now: i64,
) -> ProbeReason {
    let reason = match heard {
        Ok(LimitsAnswer::Claude { init, usage: got }) => {
            let stored = usage
                .ingest_claude_usage(&got, account_id, now)
                .map(|v| v.len())
                .unwrap_or(0);
            match (stored, got["rate_limits_available"].as_bool()) {
                (n, _) if n > 0 => ProbeReason::Ok,
                (_, Some(false)) => claude_without_limits(&init),
                _ => ProbeReason::Failed,
            }
        }
        Ok(LimitsAnswer::Codex {
            account,
            config,
            limits,
        }) => {
            let a = account.as_ref().ok();
            // T3 Code: no account while OpenAI auth is required is signed out.
            let signed_out = a.is_some_and(|a| {
                a["account"].is_null() && a["requiresOpenaiAuth"].as_bool() == Some(true)
            });
            let api_key = a.is_some_and(|a| a["account"]["type"].as_str() == Some("apiKey"));
            let stored = match &limits {
                Some(Ok(l)) => usage
                    .ingest_codex_probe(l, account_id, now)
                    .map(|v| v.len())
                    .unwrap_or(0),
                _ => 0,
            };
            let custom = config
                .as_ref()
                .is_some_and(|c| !seq_providers::models::codex_routes_to_native_openai(c));
            if stored > 0 {
                ProbeReason::Ok
            } else if signed_out
                || matches!(&limits, Some(Err(e)) if says_signed_out(e))
                || account.as_ref().err().is_some_and(|e| says_signed_out(e))
            {
                ProbeReason::SignedOut
            } else if api_key {
                ProbeReason::NoPlanLimits
            } else if limits.is_none() && custom {
                ProbeReason::CustomEndpoint
            } else {
                ProbeReason::Failed
            }
        }
        Ok(LimitsAnswer::Antigravity {
            auth,
            summaries,
            models,
            ..
        }) => match auth {
            seq_providers::models::AgyAuth::Ok => {
                let stored = usage
                    .ingest_antigravity(&summaries, &models, account_id, now)
                    .map(|v| v.len())
                    .unwrap_or(0);
                if stored > 0 {
                    ProbeReason::Ok
                } else {
                    ProbeReason::Failed
                }
            }
            seq_providers::models::AgyAuth::NotGoogle => ProbeReason::NoPlanLimits,
            seq_providers::models::AgyAuth::SignedInNoQuota => ProbeReason::NoPlanLimits,
            seq_providers::models::AgyAuth::SignedOut => ProbeReason::SignedOut,
            seq_providers::models::AgyAuth::Expired => ProbeReason::Expired,
            seq_providers::models::AgyAuth::NeedsKeychain => ProbeReason::NeedsKeychain,
        },
        Ok(LimitsAnswer::Gemini { auth, quotas, .. }) => match auth {
            seq_providers::models::AgyAuth::Ok => {
                let stored = usage
                    .ingest_gemini_quota(&quotas, account_id, now)
                    .map(|v| v.len())
                    .unwrap_or(0);
                if stored > 0 {
                    ProbeReason::Ok
                } else {
                    ProbeReason::Failed
                }
            }
            seq_providers::models::AgyAuth::NotGoogle => ProbeReason::NoPlanLimits,
            seq_providers::models::AgyAuth::Expired => ProbeReason::Expired,
            _ => ProbeReason::SignedOut,
        },
        Err(e) if says_signed_out(&e) => ProbeReason::SignedOut,
        Err(_) => ProbeReason::Failed,
    };
    let _ = usage.record_probe(provider, account_id, reason, now);
    reason
}

/// Probes every Claude and Codex CLI account in `accounts` into `usage`. Returns each account's reason.
pub fn probe_all(
    usage: &Usage,
    accounts: &[Account],
    prober: &dyn Prober,
    now: i64,
) -> Vec<(String, ProbeReason)> {
    accounts
        .iter()
        .filter(|a| a.kind == AccountKind::Cli && probes(&a.provider))
        .map(|a| {
            (
                a.id.clone(),
                record(usage, &a.provider, &a.id, prober.probe(a), now),
            )
        })
        .collect()
}

/// One account's Refresh in Settings > Providers: its CLI's own status again (sign-in, identity, plan) and, for a Claude
/// or Codex CLI account, its plan limits as its CLI reports them into `usage`. Only that account is asked. `program` is its
/// provider's installed CLI (`None`: not installed, so only what needs no CLI is read). Returns the account as stored.
pub fn refresh_account(
    db: &seq_accounts::Accounts,
    usage: Option<&Usage>,
    prober: &dyn Prober,
    program: Option<&std::path::Path>,
    id: &str,
    now: i64,
) -> crate::R<Account> {
    let a = db.get(id).map_err(crate::e)?;
    db.status(id, program).map_err(crate::e)?;
    // Only the probes the CLI itself answers (Claude's initialize, Codex's app-server): Antigravity's and Gemini's read
    // the sign-in kept in the account's profile, which Refresh never does (AGENTS.md "Vendor terms").
    let cli_answers = matches!(a.provider.as_str(), "claude" | "codex");
    if let Some(usage) = usage.filter(|_| a.kind == AccountKind::Cli && cli_answers) {
        record(usage, &a.provider, id, prober.probe(&a), now);
    }
    db.get(id).map_err(crate::e)
}

/// The providers turned off in Settings, Providers: `providers.off` in `<data>/ui-settings.json`, one kind a line.
pub fn providers_off(data: &std::path::Path) -> std::collections::BTreeSet<String> {
    std::fs::read_to_string(data.join("ui-settings.json"))
        .ok()
        .and_then(|s| serde_json::from_str::<Value>(&s).ok())
        .and_then(|v| v["providers.off"].as_str().map(String::from))
        .map(|s| {
            s.lines()
                .map(str::trim)
                .filter(|l| !l.is_empty())
                .map(String::from)
                .collect()
        })
        .unwrap_or_default()
}

/// The usage set: the accounts Nova holds whose provider is on. Usage probes, scans and lists these and
/// nothing else: a CLI found on PATH with no account row is an Add offer in Settings, never a row of numbers.
pub fn usage_accounts(data: &std::path::Path, accounts: Vec<Account>) -> Vec<Account> {
    let off = providers_off(data);
    accounts
        .into_iter()
        .filter(|a| !off.contains(&a.provider) && sequence_core::providers::shown(&a.provider))
        .collect()
}

/// The log folders of the usage set's CLI accounts that keep transcripts (Claude's `projects`, Codex's `sessions`).
pub fn log_roots(set: &[Account]) -> Vec<seq_usage::LogRoot> {
    set.iter()
        .filter_map(|a| match a.provider.as_str() {
            "claude" => Some(seq_usage::LogRoot::claude(&a.id, &a.home)),
            "codex" => Some(seq_usage::LogRoot::codex(&a.id, &a.home)),
            _ => None,
        })
        .collect()
}

/// One Antigravity account's quota. An account Nova holds is a private profile (`GEMINI_HOME` is the profile itself, T3
/// Code's `antigravityEnvironment`) whose CLI keeps its sign-in in a file there, so it is read without the keychain.
fn probe_antigravity(
    account: &Account,
    net: &dyn crate::antigravity_limits::AgyNet,
    now: i64,
) -> LimitsAnswer {
    use crate::antigravity_limits::{probe, AgyDirs, Keychain};
    let dirs = AgyDirs {
        gemini: seq_accounts::login_dir("antigravity", &account.home),
    };
    probe(&dirs, net, Keychain::Off, now)
}

/// The real CLIs: each account's own config folder, the CLI the boot's detector found, a deadline per ask.
pub struct CliProber {
    pub accounts: seq_accounts::Accounts,
    pub detected: Vec<sequence_core::detect::DetectedCli>,
}

impl Prober for CliProber {
    fn probe(&self, account: &Account) -> Result<LimitsAnswer, String> {
        // The boot's detector list, never a second PATH lookup: a test or shot's fake CLI is the one asked.
        let program = self
            .detected
            .iter()
            .find(|d| d.kind == account.provider)
            .map(|d| d.path.clone())
            .ok_or_else(|| format!("{} is not installed", account.provider))?;
        let env = self
            .accounts
            .run_env(&account.id)
            .map_err(|e| e.to_string())?
            .into_account();
        if account.provider == "gemini" {
            let now = jiff::Timestamp::now().as_millisecond();
            return Ok(crate::antigravity_limits::gemini_probe(
                &seq_accounts::login_dir("gemini", &account.home),
                &crate::antigravity_limits::HttpNet,
                now,
            ));
        }
        if account.provider == "antigravity" {
            let now = jiff::Timestamp::now().as_millisecond();
            let mut answer = probe_antigravity(account, &crate::antigravity_limits::HttpNet, now);
            if let seq_providers::models::LimitsAnswer::Antigravity {
                auth,
                account: acct,
                summaries,
                models,
            } = &mut answer
            {
                if matches!(
                    auth,
                    seq_providers::models::AgyAuth::SignedOut
                        | seq_providers::models::AgyAuth::NeedsKeychain
                ) {
                    // Sign-in is what the CLI itself reports (the ToS rule), never a token read: an ACP test session
                    // that opens proves the account can run even when Nova cannot read its plan quota.
                    let args = sequence_core::providers::registry()
                        .provider("antigravity")
                        .and_then(|p| p.acp_args().map(|v| v.to_vec()))
                        .unwrap_or_else(|| vec!["acp".into()]);
                    let cwd = std::env::temp_dir();
                    let cli = crate::rt::block_on(seq_providers::probe::check(
                        "antigravity",
                        "Antigravity",
                        &program,
                        Some(&args),
                        &env,
                        &cwd,
                    ));
                    if cli.status == seq_providers::probe::Status::Ready {
                        *auth = seq_providers::models::AgyAuth::SignedInNoQuota;
                        acct.get_or_insert_with(|| account.id.clone());
                        summaries.clear();
                        models.clear();
                    }
                }
            }
            return Ok(answer);
        }
        let cwd = std::env::temp_dir();
        let provider = account.provider.clone();
        let (tx, rx) = std::sync::mpsc::channel();
        crate::rt::spawn(async move {
            let r = match provider.as_str() {
                "claude" => seq_providers::models::probe_claude_limits(&program, &env, &cwd).await,
                _ => seq_providers::models::probe_codex_limits(&program, &env, &cwd).await,
            };
            let _ = tx.send(r.map_err(|e| e.to_string()));
        });
        rx.recv()
            .map_err(|_| "the limits probe never answered".to_string())?
    }
}

static RUNNING: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
static AGAIN: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// Asks every account in the usage set for its plan limits into `<data>/usage.db`; each account's reason, or `None`
/// when the accounts or the database will not open.
fn probe_into(
    data: &std::path::Path,
    home: &std::path::Path,
    detected: &[sequence_core::detect::DetectedCli],
) -> Option<Vec<(String, ProbeReason)>> {
    let accounts = seq_accounts::Accounts::open(data.to_path_buf(), home.to_path_buf()).ok()?;
    let list = usage_accounts(data, accounts.list().ok()?);
    let usage = Usage::open(data.join("usage.db"), jiff::tz::TimeZone::system()).ok()?;
    let prober = CliProber {
        accounts,
        detected: detected.to_vec(),
    };
    Some(probe_all(
        &usage,
        &list,
        &prober,
        jiff::Timestamp::now().as_millisecond(),
    ))
}

impl crate::Api {
    /// The person pressed "Use my Antigravity sign-in": remember it (a flag, never the token) and probe now, which reads
    /// the CLI's keychain entry and raises macOS's allow-access prompt right after the press.
    pub fn antigravity_use_keychain(&self) {
        let data = match self.live.get() {
            Some(l) => l.data.clone(),
            None => crate::live::data_dir(),
        };
        if crate::antigravity_limits::opt_in(&data).is_ok() {
            self.limits_probe();
        }
    }

    /// Settings > Providers' Refresh on one account ([`refresh_account`]), on the caller's thread: says `usage://limits`
    /// once its limits are in.
    pub fn accounts_refresh(&self, account_id: &str) -> crate::R<Account> {
        let (data, home) = match self.live.get() {
            Some(l) => (l.data.clone(), l.home.clone()),
            None => (crate::live::data_dir(), crate::live::user_home()),
        };
        let open = || seq_accounts::Accounts::open(data.clone(), home.clone()).map_err(crate::e);
        let accounts = open()?;
        let detected = self.detected();
        let provider = accounts.get(account_id).map_err(crate::e)?.provider;
        let program = detected
            .iter()
            .find(|d| d.kind == provider)
            .map(|d| d.path.clone());
        let usage = Usage::open(data.join("usage.db"), jiff::tz::TimeZone::system()).ok();
        let prober = CliProber {
            accounts: open()?,
            detected,
        };
        let got = refresh_account(
            &accounts,
            usage.as_ref(),
            &prober,
            program.as_deref(),
            account_id,
            jiff::Timestamp::now().as_millisecond(),
        )?;
        self.events
            .emit("usage://limits", serde_json::json!({ "probed": 1 }));
        Ok(got)
    }

    /// [`Api::limits_probe`]'s ask on the caller's thread, returning each account's reason.
    /// `None` when one is already running (it says `usage://limits` itself) or nothing would open.
    pub fn limits_probe_wait(&self) -> Option<Vec<(String, ProbeReason)>> {
        if RUNNING.swap(true, std::sync::atomic::Ordering::SeqCst) {
            return None;
        }
        let (data, home) = match self.live.get() {
            Some(l) => (l.data.clone(), l.home.clone()),
            None => (crate::live::data_dir(), crate::live::user_home()),
        };
        let got = probe_into(&data, &home, &self.detected());
        self.events.emit(
            "usage://limits",
            serde_json::json!({ "probed": got.as_ref().map_or(0, Vec::len) }),
        );
        RUNNING.store(false, std::sync::atomic::Ordering::SeqCst);
        if AGAIN.swap(false, std::sync::atomic::Ordering::SeqCst) {
            self.limits_probe();
        }
        got
    }

    /// Asks every Claude and Codex account for its plan limits, on a thread of its own, into `<data>/usage.db`; says
    /// `usage://limits` when it is done so an open page reads them. At most one runs at a time.
    pub fn limits_probe(&self) {
        if RUNNING.swap(true, std::sync::atomic::Ordering::SeqCst) {
            // One is running: it goes again when done, so a press made meanwhile is not lost.
            AGAIN.store(true, std::sync::atomic::Ordering::SeqCst);
            return;
        }
        let (data, home) = match self.live.get() {
            Some(l) => (l.data.clone(), l.home.clone()),
            None => (crate::live::data_dir(), crate::live::user_home()),
        };
        let events = self.events.clone();
        let detected = self.detected();
        let _ = std::thread::Builder::new()
            .name("limits-probe".into())
            .spawn(move || {
                let run = || probe_into(&data, &home, &detected).map(|r| r.len());
                loop {
                    AGAIN.store(false, std::sync::atomic::Ordering::SeqCst);
                    let n = run().unwrap_or(0);
                    events.emit("usage://limits", serde_json::json!({ "probed": n }));
                    if !AGAIN.load(std::sync::atomic::Ordering::SeqCst) {
                        break;
                    }
                }
                RUNNING.store(false, std::sync::atomic::Ordering::SeqCst);
            });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    struct Fake(fn(&Account) -> Result<LimitsAnswer, String>);
    impl Prober for Fake {
        fn probe(&self, a: &Account) -> Result<LimitsAnswer, String> {
            (self.0)(a)
        }
    }

    fn account(id: &str, provider: &str, kind: AccountKind) -> Account {
        let mut a: Account = serde_json::from_value(json!({ "id": id, "provider": provider, "label": id, "color": "", "home": format!("/tmp/{id}"), "imported": false, "created_at": 0, "kind": "cli" }))
            .expect("an account");
        a.kind = kind;
        a
    }

    fn usage(tag: &str) -> Usage {
        let d = std::env::temp_dir().join(format!("seqs-limits-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        Usage::open(d.join("usage.db"), jiff::tz::TimeZone::UTC).unwrap()
    }

    /// One detector, in the probe too: a boot's fake CLI is asked, never whatever a bare PATH lookup finds.
    #[test]
    fn the_cli_prober_uses_the_detected_list_it_is_given() {
        let d = std::env::temp_dir().join(format!("seqs-prober-detect-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        let accounts = seq_accounts::Accounts::open(d.join("data"), d.join("home")).unwrap();
        let a = accounts.add("claude", "Work", None, false).unwrap();
        std::fs::write(a.home.join(".signed-in"), "").unwrap();
        std::fs::write(
            a.home.join(".fake-status.json"),
            r#"{"email":"dev@example.com","subscriptionType":"max","rateLimitTier":"max20x"}"#,
        )
        .unwrap();
        let bin = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../tests/fixtures/fake-bins/fake-claude")
            .with_extension(if cfg!(windows) { "cmd" } else { "" });
        let prober = CliProber {
            accounts,
            detected: vec![sequence_core::detect::DetectedCli {
                kind: "claude".into(),
                name: "Claude".into(),
                path: bin,
            }],
        };
        let got = prober.probe(&a).unwrap();
        let LimitsAnswer::Claude { usage, .. } = got else {
            panic!("a claude answer");
        };
        assert_eq!(usage["rate_limits_available"], true);
        assert_eq!(usage["rate_limits"]["five_hour"]["utilization"], 40.0);
        let _ = std::fs::remove_dir_all(&d);
    }

    /// Settings > Providers' Refresh on one account: that account's CLI is asked again for its sign-in, its plan (even
    /// when one was read before: a plan that changed used to stay as first read) and its limits. No other account is.
    #[test]
    fn refreshing_one_account_reads_that_account_again_and_no_other() {
        let d = std::env::temp_dir().join(format!("seqs-refresh-one-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        let accounts = seq_accounts::Accounts::open(d.join("data"), d.join("home")).unwrap();
        let codex = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../tests/fixtures/fake-bins/fake-codex")
            .with_extension(if cfg!(windows) { "cmd" } else { "" });
        let signed_in = |plan: &str| {
            let a = accounts.add("codex", plan, None, false).unwrap();
            std::fs::write(a.home.join(".signed-in"), "").unwrap();
            std::fs::write(a.home.join(".fake-plan"), plan).unwrap();
            accounts.status(&a.id, Some(&codex)).unwrap();
            a
        };
        let (a, b) = (signed_in("plus"), signed_in("plus"));
        std::fs::write(a.home.join(".fake-plan"), "pro").unwrap();
        std::fs::write(b.home.join(".fake-plan"), "pro").unwrap();
        std::fs::remove_file(b.home.join(".signed-in")).unwrap();
        let u = usage("refresh-one");
        let asked = sequence_core::sync::Mutex::new(vec![]);
        struct Asked<'a>(&'a sequence_core::sync::Mutex<Vec<String>>);
        impl Prober for Asked<'_> {
            fn probe(&self, a: &Account) -> Result<LimitsAnswer, String> {
                self.0.lock().unwrap().push(a.id.clone());
                Err("not logged in".into())
            }
        }
        let got =
            refresh_account(&accounts, Some(&u), &Asked(&asked), Some(&codex), &a.id, 5).unwrap();
        assert_eq!(got.id, a.id);
        assert_eq!(
            got.plan.as_deref(),
            Some("ChatGPT Pro"),
            "the new plan is read"
        );
        assert_eq!(
            *asked.lock().unwrap(),
            std::slice::from_ref(&a.id),
            "only that account is probed"
        );
        assert_eq!(
            u.probe_reason(&a.id).map(|r| r.0),
            Some(ProbeReason::SignedOut)
        );
        assert_eq!(
            u.probe_reason(&b.id),
            None,
            "the other account's limits are not asked"
        );
        let rows = accounts.by_provider().unwrap();
        let state = |id: &str| {
            rows[0]
                .accounts
                .iter()
                .find(|r| r.id == id)
                .unwrap()
                .sign_in
        };
        use sequence_core::accounts::SignIn;
        assert_eq!(state(&a.id), SignIn::SignedIn);
        assert_eq!(
            (state(&b.id), accounts.get(&b.id).unwrap().plan.as_deref()),
            (SignIn::SignedIn, Some("ChatGPT Plus")),
            "the other account is not read again: its sign-in and plan stay as last read"
        );
        assert!(
            refresh_account(&accounts, Some(&u), &Asked(&asked), None, "acc_nobody", 5).is_err()
        );
        let _ = std::fs::remove_dir_all(&d);
    }

    /// Refresh asks a CLI and reads no file: Antigravity's and Gemini's quota probes read the sign-in kept in the
    /// account's profile, so Refresh never runs them on those accounts (AGENTS.md "Vendor terms"). A Claude account, which its
    /// CLI answers for, is still asked.
    #[test]
    fn refreshing_an_account_never_runs_a_probe_that_reads_a_credential_file() {
        let d = std::env::temp_dir().join(format!("seqs-refresh-no-file-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        let accounts = seq_accounts::Accounts::open(d.join("data"), d.join("home")).unwrap();
        let u = usage("refresh-no-file");
        let asked = sequence_core::sync::Mutex::new(vec![]);
        struct Asked<'a>(&'a sequence_core::sync::Mutex<Vec<String>>);
        impl Prober for Asked<'_> {
            fn probe(&self, a: &Account) -> Result<LimitsAnswer, String> {
                self.0.lock().unwrap().push(a.provider.clone());
                Err("x".into())
            }
        }
        for provider in ["antigravity", "gemini", "claude"] {
            let a = accounts.add(provider, provider, None, false).unwrap();
            refresh_account(&accounts, Some(&u), &Asked(&asked), None, &a.id, 5).unwrap();
            let probed = u.probe_reason(&a.id).is_some();
            assert_eq!(probed, provider == "claude", "{provider}");
        }
        assert_eq!(*asked.lock().unwrap(), ["claude"]);
        let _ = std::fs::remove_dir_all(&d);
    }

    /// Direction change: a saved CLI login is never adopted just because it exists. The person adds a
    /// provider; only that added account is in the usage set and probed.
    #[test]
    fn a_signed_in_cli_is_probed_only_after_the_person_adds_it() {
        let d = std::env::temp_dir().join(format!("seqs-added-only-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        let (data, home) = (d.join("data"), d.join("home"));
        std::fs::create_dir_all(home.join(".claude")).unwrap();
        std::fs::write(home.join(".claude/.credentials.json"), "opaque fixture").unwrap();
        let accounts = seq_accounts::Accounts::open(data.clone(), home.clone()).unwrap();
        assert!(
            usage_accounts(&data, accounts.list().unwrap()).is_empty(),
            "the saved login alone is no account"
        );
        let a = accounts.add("claude", "Default", None, true).unwrap();
        let set = usage_accounts(&data, accounts.list().unwrap());
        assert_eq!(
            set.iter().map(|a| a.id.as_str()).collect::<Vec<_>>(),
            [a.id.as_str()]
        );
        let probed = probe_all(&usage("added-only"), &set, &Fake(|_| Err("x".into())), 1);
        assert_eq!(probed.len(), 1, "the added account is asked");
        let _ = std::fs::remove_dir_all(&d);
    }

    /// The bug: a fresh, empty usage.db stays empty until a run inside Nova happens to report limits. One probe fills
    /// it, for both CLIs, and plan_limits reads it the way the Usage page does.
    #[test]
    fn one_probe_fills_a_fresh_usage_db() {
        let u = usage("fresh");
        assert!(u.limits(None, 10).unwrap().is_empty(), "fresh");
        let accounts = vec![
            account("acc_claude", "claude", AccountKind::Cli),
            account("acc_codex", "codex", AccountKind::Cli),
        ];
        let fake = Fake(|a| {
            Ok(match a.provider.as_str() {
                "claude" => LimitsAnswer::Claude {
                    init: json!({ "account": { "email": "a@b.c", "subscriptionType": "max" } }),
                    usage: json!({ "rate_limits_available": true, "rate_limits": { "five_hour": { "utilization": 40.0, "resets_at": "2026-11-22T22:00:00Z" }, "seven_day": { "utilization": 12.0 } } }),
                },
                _ => LimitsAnswer::Codex {
                    account: Ok(
                        json!({ "account": { "type": "chatgpt", "planType": "plus" }, "requiresOpenaiAuth": true }),
                    ),
                    config: Some(json!({})),
                    limits: Some(Ok(
                        json!({ "rateLimits": { "primary": { "usedPercent": 25.0, "windowDurationMins": 300 }, "secondary": { "usedPercent": 60.0, "windowDurationMins": 10080 } } }),
                    )),
                },
            })
        });
        let got = probe_all(&u, &accounts, &fake, 10);
        assert_eq!(
            got,
            vec![
                ("acc_claude".into(), ProbeReason::Ok),
                ("acc_codex".into(), ProbeReason::Ok)
            ]
        );
        let stored = u.limits(None, 10).unwrap();
        assert_eq!(
            stored.iter().filter(|l| l.provider == "claude").count(),
            2,
            "{stored:?}"
        );
        assert_eq!(stored.iter().filter(|l| l.provider == "codex").count(), 2);
        assert!(stored
            .iter()
            .all(|l| l.via == Some(seq_usage::LimitVia::Probe)));
        let plan = crate::accounts::plan_limits_from(&accounts, Some(&u), 10);
        assert!(
            plan.iter().all(|p| p.limit.is_some()),
            "the page has a limit for each: {plan:?}"
        );
        assert_eq!(u.probe_reason("acc_codex"), Some((ProbeReason::Ok, 10)));
    }

    /// The usage set (never a CLI the person did not enable, shown with false data): the accounts Nova
    /// holds whose provider is on. A CLI with no account row and a provider turned off in Settings are never probed,
    /// scanned or listed.
    #[test]
    fn only_enabled_accounts_are_probed_scanned_and_listed() {
        let d = std::env::temp_dir().join(format!("seqs-enabled-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        let (data, home) = (d.join("data"), d.join("home"));
        let accounts = seq_accounts::Accounts::open(data.clone(), home.clone())
            .unwrap()
            .with_store(Box::new(seq_vault::MemStore::default()));
        let claude = accounts.add("claude", "Work", None, false).unwrap();
        accounts.add("codex", "Team", None, false).unwrap();
        // Gemini CLI is hidden (`providers::HIDDEN`), so its account is in no usage list; Antigravity is Google.
        accounts.add("gemini", "Gemini", None, false).unwrap();
        let google = accounts.add("antigravity", "Google", None, false).unwrap();
        std::fs::write(
            data.join("ui-settings.json"),
            json!({ "providers.off": "codex" }).to_string(),
        )
        .unwrap();
        let set = usage_accounts(&data, accounts.list().unwrap());
        let ids = |v: &[Account]| v.iter().map(|a| a.id.clone()).collect::<Vec<_>>();
        assert_eq!(
            ids(&set),
            [claude.id.clone(), google.id.clone()],
            "codex is off, gemini is hidden; the rest keep the order they were added"
        );
        let probed: Vec<String> = probe_all(&usage("enabled"), &set, &Fake(|_| Err("x".into())), 1)
            .into_iter()
            .map(|p| p.0)
            .collect();
        assert_eq!(
            probed,
            [claude.id.clone(), google.id.clone()],
            "every enabled account with a probe is asked in that order"
        );
        let roots: Vec<_> = log_roots(&set).into_iter().map(|r| r.account_id).collect();
        assert_eq!(
            roots,
            std::slice::from_ref(&claude.id),
            "only the enabled accounts' logs are scanned"
        );
        let listed: Vec<String> = crate::accounts::plan_limits_from(&set, None, 1)
            .into_iter()
            .map(|p| p.account_id)
            .collect();
        assert_eq!(listed, ids(&set));
        let _ = std::fs::remove_dir_all(&d);
    }

    /// Provider doctor, person-picked: a saved CLI login the person never added is not an account. It is not adopted
    /// at launch or before a limits probe, it is never probed, and no usage row is made for it.
    #[test]
    fn an_unadded_signed_in_config_is_never_adopted_or_probed() {
        let d = std::env::temp_dir().join(format!("seqs-unadded-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        let (data, home) = (d.join("data"), d.join("home"));
        std::fs::create_dir_all(home.join(".claude")).unwrap();
        std::fs::write(home.join(".claude/.credentials.json"), "opaque fixture").unwrap();
        let got = probe_into(&data, &home, &[]).expect("the probe opens");
        assert!(got.is_empty(), "nothing was probed: {got:?}");
        let accounts = seq_accounts::Accounts::open(data.clone(), home.clone()).unwrap();
        assert!(
            accounts.list().unwrap().is_empty(),
            "no account was adopted"
        );
        assert!(
            !data.join("adopted-logins.json").exists(),
            "no adoption log was written"
        );
        let _ = std::fs::remove_dir_all(&d);
    }

    /// No limit, and why: an API key has no plan limits, a custom endpoint spends no plan quota, a CLI with no sign-in is signed out, a CLI that does not answer
    /// failed. An API-key account (not a CLI login) and other providers are not asked.
    #[test]
    fn each_reason_for_no_limit_is_kept() {
        let u = usage("reasons");
        let accounts = vec![
            account("claude_key", "claude", AccountKind::Cli),
            account("claude_out", "claude", AccountKind::Cli),
            account("codex_out", "codex", AccountKind::Cli),
            account("codex_down", "codex", AccountKind::Cli),
            account("codex_key", "codex", AccountKind::Cli),
            account("codex_proxy", "codex", AccountKind::Cli),
            account("opencode", "opencode", AccountKind::Cli),
        ];
        let fake = Fake(|a| match a.id.as_str() {
            "claude_key" => Ok(LimitsAnswer::Claude {
                init: json!({ "account": { "apiKeySource": "ANTHROPIC_API_KEY" } }),
                usage: json!({ "rate_limits_available": false, "rate_limits": null }),
            }),
            "claude_out" => Ok(LimitsAnswer::Claude {
                init: json!({ "account": {} }),
                usage: json!({ "rate_limits_available": false }),
            }),
            "codex_out" => Ok(LimitsAnswer::Codex {
                account: Ok(json!({ "account": null, "requiresOpenaiAuth": true })),
                config: Some(json!({})),
                limits: None,
            }),
            "codex_key" => Ok(LimitsAnswer::Codex {
                account: Ok(json!({ "account": { "type": "apiKey" }, "requiresOpenaiAuth": true })),
                config: Some(json!({})),
                limits: None,
            }),
            "codex_proxy" => Ok(LimitsAnswer::Codex {
                account: Ok(
                    json!({ "account": { "type": "chatgpt" }, "requiresOpenaiAuth": true }),
                ),
                config: Some(json!({ "openai_base_url": "https://proxy.example.com/v1" })),
                limits: None,
            }),
            "codex_down" => Err("timed out: codex account/rateLimits/read".into()),
            _ => panic!("{} is not a provider with plan limits", a.provider),
        });
        let got: std::collections::HashMap<_, _> =
            probe_all(&u, &accounts, &fake, 7).into_iter().collect();
        assert_eq!(got["claude_key"], ProbeReason::NoPlanLimits);
        assert_eq!(got["claude_out"], ProbeReason::SignedOut);
        assert_eq!(got["codex_out"], ProbeReason::SignedOut);
        assert_eq!(got["codex_down"], ProbeReason::Failed);
        assert_eq!(got["codex_key"], ProbeReason::NoPlanLimits);
        assert_eq!(got["codex_proxy"], ProbeReason::CustomEndpoint);
        assert!(!got.contains_key("opencode"));
        assert!(u.limits(None, 7).unwrap().is_empty());
        assert_eq!(
            u.probe_reason("claude_key").map(|r| r.0),
            Some(ProbeReason::NoPlanLimits),
            "kept for the page"
        );
    }

    fn scratch(tag: &str) -> std::path::PathBuf {
        let d = std::env::temp_dir().join(format!("seqs-google-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    /// Two Gemini CLI accounts, each signed in to its own Google account: each is asked with its own token, and the
    /// Usage page shows each one's own quota, a window of kind `other` (no pace tick), the most used model's bucket.
    #[test]
    fn a_google_account_reports_its_own_quota() {
        let root = scratch("gemini");
        let accounts = seq_accounts::Accounts::open(root.join("data"), root.join("home"))
            .unwrap()
            .with_store(Box::new(seq_vault::MemStore::default()));
        let now = 1_795_000_000_000;
        let u = usage("gemini");
        let reset = "2026-11-24T00:00:00Z";
        let mut held = vec![];
        for (label, token, left) in [
            ("Home", "tok-home", [0.9, 0.2]),
            ("Work", "tok-work", [0.6, 0.7]),
        ] {
            let a = accounts.add("gemini", label, None, false).unwrap();
            crate::antigravity_limits::plant_gemini_creds(
                &seq_accounts::login_dir("gemini", &a.home),
                token,
                now + 3_600_000,
            );
            let net = crate::antigravity_limits::StubNet::new(vec![
                (
                    "v1internal:loadCodeAssist",
                    json!({ "cloudaicompanionProject": format!("proj-{label}") }),
                ),
                (
                    "v1internal:retrieveUserQuota",
                    json!({ "buckets": [
                        { "modelId": "gemini-3-pro", "tokenType": "REQUESTS", "remainingFraction": left[0], "resetTime": reset },
                        { "modelId": "gemini-3-flash", "tokenType": "REQUESTS", "remainingFraction": left[1], "resetTime": reset }
                    ] }),
                ),
            ]);
            let got = crate::antigravity_limits::gemini_probe(
                &seq_accounts::login_dir("gemini", &a.home),
                &net,
                now,
            );
            assert!(net.bearers().iter().all(|b| b.as_deref() == Some(token)));
            assert_eq!(record(&u, "gemini", &a.id, Ok(got), now), ProbeReason::Ok);
            held.push(a);
        }
        let plan = crate::accounts::plan_limits_from(&held, Some(&u), now);
        let used: Vec<(f64, seq_usage::WindowKind)> = plan
            .iter()
            .map(|p| {
                p.limit
                    .as_ref()
                    .map(|l| ((l.used_pct * 10.0).round() / 10.0, l.window))
                    .expect("a limit")
            })
            .collect();
        assert_eq!(
            used,
            [
                (80.0, seq_usage::WindowKind::Other),
                (40.0, seq_usage::WindowKind::Other)
            ]
        );
        assert_eq!(
            plan[0].limit.as_ref().unwrap().resets_at,
            Some(reset.parse::<jiff::Timestamp>().unwrap().as_millisecond())
        );
    }

    /// End to end on the fake CLI: no readable quota token but a working Antigravity ACP session is signed in with no
    /// plan limits, never signed out. The control refuses `session/new` and stays signed out.
    #[test]
    fn an_antigravity_probe_opens_the_cli_session_before_it_calls_an_account_signed_out() {
        let root = scratch("cli-probe");
        let accounts = seq_accounts::Accounts::open(root.join("data"), root.join("home"))
            .unwrap()
            .with_store(Box::new(seq_vault::MemStore::default()));
        let a = accounts.add("antigravity", "Work", None, false).unwrap();
        let bin = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../tests/fixtures/fake-bins/fake-acp")
            .with_extension(if cfg!(windows) { "cmd" } else { "" });
        let prober = CliProber {
            accounts,
            detected: vec![sequence_core::detect::DetectedCli {
                kind: "antigravity".into(),
                name: "Antigravity".into(),
                path: bin,
            }],
        };

        let got = prober.probe(&a).unwrap();
        let LimitsAnswer::Antigravity { auth, .. } = &got else {
            panic!("an antigravity answer: {got:?}")
        };
        assert_eq!(*auth, seq_providers::models::AgyAuth::SignedInNoQuota);
        let u = usage("agy-cli-probe");
        assert_eq!(
            record(&u, "antigravity", &a.id, Ok(got), 10),
            ProbeReason::NoPlanLimits
        );
        assert_eq!(
            u.probe_reason(&a.id).map(|r| r.0),
            Some(ProbeReason::NoPlanLimits)
        );

        std::fs::write(a.home.join(".reject-acp-session"), "").unwrap();
        let control = prober.probe(&a).unwrap();
        let LimitsAnswer::Antigravity { auth, .. } = &control else {
            panic!("an antigravity control answer: {control:?}")
        };
        assert_eq!(*auth, seq_providers::models::AgyAuth::SignedOut);
        assert_eq!(
            record(&u, "antigravity", &a.id, Ok(control), 11),
            ProbeReason::SignedOut
        );
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn an_antigravity_cli_session_is_not_reported_as_signed_out() {
        let u = seq_usage::Usage::memory(jiff::tz::TimeZone::UTC).unwrap();
        let reason = record(
            &u,
            "antigravity",
            "acc",
            Ok(seq_providers::models::LimitsAnswer::Antigravity {
                auth: seq_providers::models::AgyAuth::SignedInNoQuota,
                account: Some("acc".into()),
                summaries: vec![],
                models: vec![],
            }),
            10,
        );
        assert_eq!(reason, ProbeReason::NoPlanLimits);
        assert_ne!(reason, ProbeReason::SignedOut);
    }

    /// Antigravity added the T3 way: the account's runs get its own `GEMINI_HOME`, a stand-in SSH session and file
    /// storage, so `agy acp --login` writes the sign-in into the profile; the probe reads that file with the keychain
    /// off and asks Google for the quota with it.
    #[test]
    fn an_antigravity_account_reads_its_profile_token_without_the_keychain() {
        let root = scratch("agy");
        let accounts = seq_accounts::Accounts::open(root.join("data"), root.join("home"))
            .unwrap()
            .with_store(Box::new(seq_vault::MemStore::default()));
        let a = accounts.add("antigravity", "Work", None, false).unwrap();
        let env = accounts.run_env(&a.id).unwrap();
        let var = |k: &str| env.env.iter().find(|(n, _)| n == k).map(|(_, v)| v.clone());
        assert_eq!(var("GEMINI_HOME"), Some(a.home.to_string_lossy().into()));
        assert!(var("SSH_CONNECTION").is_some_and(|v| !v.is_empty()));
        assert_eq!(var("AGY_ACP_FORCE_FILE_STORAGE").as_deref(), Some("1"));
        let now = 1_795_000_000_000;
        crate::antigravity_limits::plant_profile_token(&a.home, "tok-profile", now + 3_600_000);
        let net = crate::antigravity_limits::StubNet::new(vec![(
            "v1internal:retrieveUserQuotaSummary",
            json!({ "buckets": [{ "bucketId": "gemini-5h", "window": "5h", "remainingFraction": 0.25 }] }),
        )]);
        let got = probe_antigravity(&a, &net, now);
        let LimitsAnswer::Antigravity { auth, .. } = &got else {
            panic!("{got:?}")
        };
        assert_eq!(*auth, seq_providers::models::AgyAuth::Ok);
        assert!(net
            .bearers()
            .iter()
            .all(|b| b.as_deref() == Some("tok-profile")));
        let u = usage("agy");
        assert_eq!(
            record(&u, "antigravity", &a.id, Ok(got), now),
            ProbeReason::Ok
        );
        assert!(!u.limits(None, now).unwrap().is_empty());
    }
}
