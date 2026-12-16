//! Settings > Providers' accounts: every connected account per provider, adding one (the CLI's own sign-in in an
//! isolated home, a pasted key, or the person's own proxy), removing one and choosing the default. The accounts
//! database is seq-accounts'; keys go to the OS credential store and are never returned.
use crate::{e, Api, R};
use seq_accounts::{Account, AccountDefault, Accounts, CustomPreset, LoginFlow, Removed};
use sequence_core::accounts::ProviderAccounts;
use std::path::Path;

/// A key on its way to the credential store: wiped when it drops, never printed. It is seq-accounts' own type, so
/// the store's add functions take it as it is (#959).
pub use seq_accounts::Key;

/// How a new account connects. Not `Clone`: a copy of a key is one more buffer to wipe.
#[derive(PartialEq)]
pub enum NewAccount {
    /// The CLI's own sign-in, in a home of its own (the sign-in runs next, `login_run`).
    CliSignIn,
    ApiKey(Key),
    Proxy {
        base_url: String,
        key: Option<Key>,
    },
}

/// As derived, but a proxy's address prints without its `user:password@` part (#959).
impl std::fmt::Debug for NewAccount {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            NewAccount::CliSignIn => f.write_str("CliSignIn"),
            NewAccount::ApiKey(key) => f.debug_tuple("ApiKey").field(key).finish(),
            NewAccount::Proxy { base_url, key } => f
                .debug_struct("Proxy")
                .field("base_url", &printable_url(base_url))
                .field("key", key)
                .finish(),
        }
    }
}

/// A pasted address as it may print: its scheme, host, port and path. Everything up to the last `@` is taken for
/// `user:password` (a mistyped password may hold a `/`) and never prints; nor does a query or a fragment. An `@`
/// that comes after a `?` or a `#` may belong to either, so then only the scheme prints. So an `@` further on makes
/// the print shorter, never longer. An `@` written `%40` or full-width (U+FF20) counts as one: neither is userinfo
/// to a URL parser, but what stands before it may be a password.
fn printable_url(url: &str) -> String {
    // Whole matches found by `rfind`, so both cuts are on character boundaries.
    let at = ["@", "%40", "\u{ff20}"]
        .iter()
        .filter_map(|at| url.rfind(at).map(|i| (i, i + at.len())))
        .max();
    let (scheme, rest) = match at.map(|(i, end)| (&url[..i], &url[end..])) {
        Some((userinfo, rest)) => {
            let (scheme, hidden) = userinfo.split_once("://").unwrap_or(("", userinfo));
            // A `?` or a `#` before the mark: the mark may stand in a query or a fragment (`?email=a%40b&key=...`),
            // and what follows it there is not a host. Nothing after the scheme is safe to show.
            if hidden.contains(['?', '#']) {
                (scheme, "")
            } else {
                (scheme, rest)
            }
        }
        None => url.split_once("://").unwrap_or(("", url)),
    };
    let rest = rest.split(['?', '#']).next().unwrap_or_default();
    let named = !scheme.is_empty()
        && scheme
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || "+-.".contains(c));
    if named {
        format!("{scheme}://{rest}")
    } else {
        rest.to_owned()
    }
}

/// The accounts database the run engine uses: its data folder, else the app's.
pub(crate) fn db(api: &Api) -> R<Accounts> {
    let (data, home) = match api.live.get() {
        Some(l) => (l.data.clone(), l.home.clone()),
        None => (crate::live::data_dir(), crate::live::user_home()),
    };
    Accounts::open(data, home).map_err(e)
}

/// Every provider's accounts as Settings lists them: a hidden provider's (`providers::HIDDEN`, Gemini CLI) are not shown.
pub fn list(db: &Accounts) -> R<Vec<ProviderAccounts>> {
    let mut v = db.by_provider().map_err(e)?;
    v.retain(|p| sequence_core::providers::shown(&p.provider));
    Ok(v)
}

pub fn add(db: &Accounts, provider: &str, label: &str, how: NewAccount) -> R<Account> {
    let label = label.trim();
    let label = if label.is_empty() { "Account" } else { label };
    match how {
        NewAccount::CliSignIn => db.add(provider, label, None, false),
        // The buffer the caller handed over moves into the wiping owner: no copy of it is made here (#948).
        NewAccount::ApiKey(k) => db.add_key(provider, label, k),
        NewAccount::Proxy { base_url, key } => db.add_endpoint(provider, label, &base_url, key),
    }
    .map_err(e)
}

/// A custom OpenAI-compatible provider as Settings > Providers lists it: its name, base URL, the state word its row
/// shows and its accounts.
#[derive(Debug, Clone, PartialEq, serde::Serialize)]
pub struct CustomProvider {
    pub id: String,
    pub name: String,
    pub base_url: String,
    pub state: &'static str,
    pub account_ids: Vec<String>,
}

/// The state word a keyed custom provider's row shows ("Endpoint" without a key).
pub const CUSTOM_STATE: &str = "Key";

/// What a provider's models page (`<base>/v1/models`) answered when it was added: the ids it lists, and whether it
/// speaks Anthropic's Messages API (its answer carries `has_more`; an OpenAI-compatible list does not).
#[derive(Debug, Clone, PartialEq)]
pub struct EndpointModels {
    pub models: Vec<String>,
    pub anthropic: bool,
}

/// The models a provider at `base_url` lists: the local presets' own port probe (`local_models`), one curl GET of
/// the models page for anything remote, no key sent.
pub fn endpoint_models(base_url: &str, http: &dyn seq_clis::Http) -> R<EndpointModels> {
    for p in seq_accounts::CUSTOM_PRESETS {
        let local = match p.name {
            "Ollama" => Some("ollama"),
            "LM Studio" => Some("lmstudio"),
            _ => None,
        };
        if let Some(local) = local
            .filter(|_| seq_accounts::models_url(base_url) == seq_accounts::models_url(p.base_url))
        {
            let got = seq_providers::local_models(local);
            return match got.reason {
                Some(why) => Err(format!("{}: {why}", p.name)),
                None => Ok(EndpointModels {
                    models: got.models,
                    anthropic: false,
                }),
            };
        }
    }
    let text = http
        .get(&seq_accounts::models_url(base_url))
        .map_err(|e| e.to_string())?;
    let v: serde_json::Value = crate::json_from_str(&text)
        .map_err(|_| "the models page did not answer JSON".to_string())?;
    let models = v
        .get("data")
        .and_then(|d| d.as_array())
        .map(|a| {
            a.iter()
                .filter_map(|m| m.get("id").and_then(|i| i.as_str()).map(str::to_string))
                .collect()
        })
        .unwrap_or_default();
    Ok(EndpointModels {
        models,
        anthropic: v.get("has_more").is_some(),
    })
}

/// A custom provider named `name` at `base_url` (http or https), with `key` if it wants one (a local Ollama does
/// not), created as an endpoint account on the first installed harness that takes a base URL: Codex, else Claude
/// Code when the server speaks Anthropic's Messages API (an OpenAI-only server is refused, never tried on it). The
/// account is labelled `name` and asks for the first model the server listed; its key goes to the OS credential
/// store, never to a file. `installed` says which harness CLIs are on this computer, `listed` reads the server.
pub fn add_custom_provider(
    db: &Accounts,
    name: &str,
    base_url: &str,
    key: Option<&str>,
    installed: &dyn Fn(&str) -> bool,
    listed: &dyn Fn(&str) -> R<EndpointModels>,
) -> R<Account> {
    let name = name.trim();
    if name.is_empty() {
        return Err("the provider needs a name".into());
    }
    if !base_url.trim_start().starts_with("http://")
        && !base_url.trim_start().starts_with("https://")
    {
        return Err("the base URL must start with http:// or https://".into());
    }
    let got = listed(base_url)?;
    let harness = if installed("codex") {
        "codex"
    } else if installed("claude") {
        if !got.anthropic {
            return Err(format!(
                "{name} speaks the OpenAI API, which Claude Code cannot run on; install Codex"
            ));
        }
        "claude"
    } else {
        return Err("Codex or Claude Code must be installed to run a provider".into());
    };
    let model = got
        .models
        .first()
        .ok_or_else(|| format!("{name} lists no models a Pilot can run"))?;
    // The store owns the key it is given: a copy of the caller's, wiped when the store is done with it (#959).
    let key = key.map(Key::from);
    db.add_provider_endpoint(harness, name, base_url, key, model, "chat")
        .map_err(e)
}

/// Every custom provider with an account, in the order the accounts list them: a stored `Provider::Custom`, or a
/// named provider's endpoint account (Add provider since #557).
pub fn custom_providers(db: &Accounts) -> R<Vec<CustomProvider>> {
    let mut out: Vec<CustomProvider> = vec![];
    for a in db.list().map_err(e)? {
        let (id, name, base_url) = match a.custom() {
            Some(seq_accounts::Provider::Custom { id, name, base_url }) => (id, name, base_url),
            _ => match (&a.provider_name, &a.base_url) {
                (Some(n), Some(b)) if a.kind == seq_accounts::AccountKind::Endpoint => (
                    format!("{}{}", seq_accounts::CUSTOM_PREFIX, seq_accounts::slug(n)),
                    n.clone(),
                    b.clone(),
                ),
                _ => continue,
            },
        };
        match out.iter_mut().find(|c| c.id == id) {
            Some(c) => c.account_ids.push(a.id),
            None => out.push(CustomProvider {
                id,
                name,
                base_url,
                state: if a.has_key { CUSTOM_STATE } else { "Endpoint" },
                account_ids: vec![a.id],
            }),
        }
    }
    Ok(out)
}

/// A new name for an account (1 to 80 characters).
pub fn rename(db: &Accounts, account_id: &str, name: &str) -> R<Account> {
    db.rename(account_id, name).map_err(e)
}

/// The account a new chat of its provider runs on (the `global` default; a chat's pin still comes first).
pub fn set_default(db: &Accounts, account_id: &str) -> R<AccountDefault> {
    let a = db.get(account_id).map_err(e)?;
    db.set_default("global", &a.provider, &a.id).map_err(e)
}

impl Api {
    pub fn accounts_list(&self) -> R<Vec<ProviderAccounts>> {
        list(&db(self)?)
    }

    pub fn accounts_add(&self, provider: &str, label: &str, how: NewAccount) -> R<Account> {
        add(&db(self)?, provider, label, how)
    }

    /// Our record and the account's key go; the chats pinned to it run on the default next.
    pub fn accounts_remove(&self, account_id: &str) -> R<Removed> {
        db(self)?.remove_with_pins(account_id).map_err(e)
    }

    /// Adds a custom OpenAI-compatible provider (see [`add_custom_provider`]) as an endpoint account on the first
    /// installed harness that takes a base URL (Codex, else Claude Code when the server speaks its Messages API).
    pub fn add_custom_provider(&self, name: &str, base_url: &str, key: Option<&str>) -> R<Account> {
        let found = self.installed_ids();
        add_custom_provider(
            &db(self)?,
            name,
            base_url,
            key,
            &|p| found.iter().any(|k| k == p),
            &|u| endpoint_models(u, &seq_clis::CurlHttp),
        )
    }

    /// The agent CLIs the app's one detector names: the boot's (fakes in tests and shots), else this computer's.
    pub(crate) fn detected(&self) -> Vec<sequence_core::detect::DetectedCli> {
        match self.live.get() {
            Some(l) => l.detected(),
            None => seq_clis::detect(),
        }
    }

    /// The ids of the agent CLIs detected on this computer (fakes in tests).
    pub(crate) fn installed_ids(&self) -> Vec<String> {
        self.detected().into_iter().map(|d| d.kind).collect()
    }

    /// The custom providers with their name, base URL and state word "Key".
    pub fn custom_providers(&self) -> R<Vec<CustomProvider>> {
        custom_providers(&db(self)?)
    }

    /// The known OpenAI-compatible providers "Add provider" offers (OpenRouter, Ollama, LM Studio).
    pub fn custom_presets(&self) -> &'static [CustomPreset] {
        seq_accounts::CUSTOM_PRESETS
    }

    /// A new name for the account (1 to 80 characters).
    pub fn accounts_rename(&self, account_id: &str, name: &str) -> R<Account> {
        rename(&db(self)?, account_id, name)
    }

    pub fn accounts_set_default(&self, account_id: &str) -> R<AccountDefault> {
        set_default(&db(self)?, account_id)
    }

    /// Add provider's one real test run before the account is saved: the sign-in the picked CLI already has in its
    /// own default home. The person asked for this run by pressing Run test.
    pub fn provider_test_run_kind(&self, kind: &str, model: Option<&str>) -> R<()> {
        let env = match self.live.get() {
            Some(live) => live.account_for(0, kind),
            None => seq_providers::AccountEnv {
                provider: kind.into(),
                ..Default::default()
            },
        };
        self.provider_test_run_env(kind, env, model, kind)
    }

    fn provider_test_run_env(
        &self,
        kind: &str,
        env: seq_providers::AccountEnv,
        model: Option<&str>,
        tag: &str,
    ) -> R<()> {
        let program = self
            .detected()
            .into_iter()
            .find(|d| d.kind == kind)
            .map(|d| d.path)
            .ok_or_else(|| format!("{kind} is not installed"))?;
        let cwd = std::env::temp_dir().join(format!("sequence-provider-test-{tag}"));
        crate::rt::block_on(crate::providers::test_run(program, env, model, cwd))
    }

    /// Save the picked provider after its setup test passed: the CLI's own default home becomes its imported account,
    /// with the model the test ran as the account's default.
    pub fn accounts_use_default(&self, kind: &str, label: &str, model: &str) -> R<Account> {
        use_default(&db(self)?, kind, label, model)
    }

    /// The CLI's own sign-in for the account, in its home, where the person can see it.
    pub fn accounts_login(&self, account_id: &str) -> R<()> {
        let db = db(self)?;
        let a = db.get(account_id).map_err(e)?;
        let program = crate::live::program_for(&a.provider)
            .ok_or_else(|| format!("{} is not installed", a.provider))?;
        let flow = login_flow_for(&db, &a, &program)?;
        seq_accounts::launch_login(&flow, &format!("Sign in: {}", a.label)).map_err(e)
    }
}

/// [`Api::accounts_use_default`] on an open accounts database.
pub fn use_default(db: &Accounts, kind: &str, label: &str, model: &str) -> R<Account> {
    let label = if label.trim().is_empty() {
        "Default"
    } else {
        label.trim()
    };
    let a = db.add(kind, label, None, true).map_err(e)?;
    db.set_signed_in(&a.id).map_err(e)?;
    db.set_model(&a.id, model).map_err(e)
}

/// The flow a sign-in launches: the first method an ACP agent advertised at `initialize`, else the
/// provider's default (`Accounts::login`, which also marks `signing_in`). The agent is asked on the
/// runtime and this thread waits on the channel — `rt::block_on` would panic on a caller that is
/// already inside it. `signing_in` is marked only once a flow exists, so a dead agent fails plainly.
pub(crate) fn login_flow_for(db: &Accounts, a: &Account, program: &Path) -> R<LoginFlow> {
    if seq_providers::acp_args(&a.provider).is_none() {
        return db.login(&a.id, &program.to_string_lossy()).map_err(e);
    }
    let env = db.run_env(&a.id).map_err(e)?;
    let cwd = env.config_dir.clone();
    let name = program.to_string_lossy().to_string();
    let (tx, rx) = std::sync::mpsc::channel();
    let program = program.to_path_buf();
    crate::rt::spawn(async move {
        let _ = tx.send(seq_providers::preferred_login_flow(&program, &env, &cwd).await);
    });
    let flow = rx
        .recv()
        .map_err(|_| "the sign-in probe never answered".to_string())?
        .map_err(e)?;
    let _ = db.login(&a.id, &name).map_err(e)?;
    Ok(flow)
}

/// One account's newest plan limit: how much of its tightest current window is used, which window that is, and when it
/// resets.
#[derive(Debug, Clone, PartialEq, serde::Serialize)]
pub struct PlanLimit {
    pub provider: String,
    pub account_label: String,
    pub plan: Option<String>,
    pub used_pct: f64,
    pub window: seq_usage::WindowKind,
    pub resets_at: Option<i64>,
}

/// How far a usage surface may trust an account's number: read in the last [`FRESH_FOR`], as of its reading within
/// [`AS_OF_FOR`], or unknown with one reason and no number (never 0% with an invented reset).
#[derive(Debug, Clone, PartialEq, serde::Serialize)]
#[serde(tag = "state", rename_all = "snake_case")]
pub enum LimitState {
    Fresh,
    AsOf { observed_at: i64 },
    Unknown { why: NoNumber },
}

/// Why an account's number is unknown.
#[derive(Debug, Clone, Copy, PartialEq, serde::Serialize)]
#[serde(rename_all = "snake_case")]
pub enum NoNumber {
    /// Nothing has been read for it yet.
    NeverRead,
    /// Its window has reset since the last reading.
    Lapsed,
    /// Its last reading is older than [`AS_OF_FOR`].
    Stale,
    /// The newest probe, after the last reading, did not get one (signed out, failed, no plan limits).
    Probe(seq_usage::ProbeReason),
}

/// A reading this recent is shown as current.
pub const FRESH_FOR: i64 = 10 * 60_000;
/// A reading this recent is shown "as of" its time; an older one is unknown.
pub const AS_OF_FOR: i64 = 24 * 3_600_000;

/// `limit` is `None` when the CLI has not reported one for this account (or the provider has no source).
#[derive(Debug, Clone, PartialEq, serde::Serialize)]
pub struct AccountPlanLimit {
    pub account_id: String,
    pub limit: Option<PlanLimit>,
    /// What the last limits probe found (`limits_probe`): why `limit` is `None`, when it is. `None`: never probed.
    pub reason: Option<seq_usage::ProbeReason>,
    pub state: LimitState,
}

/// One account's windows in the usage contract (T3 Code's per-provider `usageLimits`): every window its CLI reported,
/// each with its id, kind, label and length, and how far they can be trusted. `windows` is empty when `state` is
/// unknown: no number is shown for it.
#[derive(Debug, Clone, PartialEq, serde::Serialize)]
pub struct AccountLimits {
    pub account_id: String,
    pub provider: String,
    pub account_label: String,
    pub plan: Option<String>,
    pub state: LimitState,
    /// What the last limits probe found. `None`: never probed.
    pub reason: Option<seq_usage::ProbeReason>,
    pub windows: Vec<seq_usage::Window>,
}

/// What can be shown for one account: its current readings (no estimate, none older than [`AS_OF_FOR`]) among those
/// `keep` takes, and their state.
struct Read {
    live: Vec<seq_usage::LimitSnapshot>,
    state: LimitState,
    reason: Option<seq_usage::ProbeReason>,
}

/// The CLI accounts the limits probe asks (Claude, Codex, Antigravity: `limits_probe::probes`), plus what their turns'
/// own events (`rate_limit_event`, the statusline, Codex's `rateLimits`) stored. Nothing is invented for any other
/// provider.
fn read(
    a: &Account,
    usage: Option<&seq_usage::Usage>,
    now: i64,
    keep: impl Fn(&seq_usage::LimitSnapshot) -> bool,
) -> Read {
    let snaps: Vec<seq_usage::LimitSnapshot> = usage
        .filter(|_| {
            a.kind == seq_accounts::AccountKind::Cli && crate::limits_probe::probes(&a.provider)
        })
        .and_then(|u| u.limits(Some(&a.id), now).ok())
        .unwrap_or_default()
        .into_iter()
        .filter(|l| l.provider == a.provider && keep(l))
        .collect();
    // An estimate is a window that reset since its reading (`Usage::limits` reports it as 0%): never a number here. A
    // reading older than a day is not one either.
    let lapsed = |l: &seq_usage::LimitSnapshot| l.source == seq_usage::Source::Estimate;
    let probe = usage.and_then(|u| u.probe_reason(&a.id));
    let reason = probe.map(|r| r.0);
    // A failed read (T3 Code's `probeFailed`) keeps the last good reading; the account changing (signed out, no plan,
    // expired) ends it.
    let failed_after = |at: i64| {
        probe
            .filter(|(r, t)| *r != seq_usage::ProbeReason::Ok && *t > at)
            .map(|p| p.0)
    };
    let outdates = |at: i64| failed_after(at).filter(|r| *r != seq_usage::ProbeReason::Failed);
    let live: Vec<seq_usage::LimitSnapshot> = snaps
        .iter()
        .filter(|l| !lapsed(l) && now - l.observed_at <= AS_OF_FOR)
        .cloned()
        .collect();
    let state = match live.iter().map(|l| l.observed_at).max() {
        Some(at) => match outdates(at) {
            Some(r) => LimitState::Unknown {
                why: NoNumber::Probe(r),
            },
            None if now - at <= FRESH_FOR => LimitState::Fresh,
            None => LimitState::AsOf { observed_at: at },
        },
        None => LimitState::Unknown {
            why: match failed_after(i64::MIN) {
                Some(r) => NoNumber::Probe(r),
                None if snaps.iter().any(lapsed) => NoNumber::Lapsed,
                None if !snaps.is_empty() => NoNumber::Stale,
                None => NoNumber::NeverRead,
            },
        },
    };
    let live = if matches!(state, LimitState::Unknown { .. }) {
        vec![]
    } else {
        live
    };
    Read {
        live,
        state,
        reason,
    }
}

/// Each account's tightest whole-allowance window ([`read`]; a model-scoped window is not the account's limit).
pub fn plan_limits_from(
    accounts: &[Account],
    usage: Option<&seq_usage::Usage>,
    now: i64,
) -> Vec<AccountPlanLimit> {
    accounts
        .iter()
        .map(|a| {
            let r = read(a, usage, now, |l| !l.model_scoped());
            let limit = r
                .live
                .iter()
                .max_by(|x, y| x.used_pct.total_cmp(&y.used_pct))
                .map(|l| PlanLimit {
                    provider: a.provider.clone(),
                    account_label: a.label.clone(),
                    plan: a.plan.clone(),
                    used_pct: l.used_pct,
                    window: l.window,
                    resets_at: l.resets_at,
                });
            AccountPlanLimit {
                account_id: a.id.clone(),
                limit,
                reason: r.reason,
                state: r.state,
            }
        })
        .collect()
}

/// Every window of each account ([`read`]), in the usage contract.
/// The rows since `since` (epoch ms) of `accounts` (the usage set) only, oldest first, from an open `usage.db`.
pub fn usage_events_from(
    accounts: &[Account],
    usage: &seq_usage::Usage,
    since: i64,
) -> R<Vec<seq_usage::UsageEvent>> {
    let mut v = usage.events(since, None).map_err(e)?;
    v.retain(|ev| accounts.iter().any(|a| a.id == ev.account_id));
    Ok(v)
}

pub fn account_limits_from(
    accounts: &[Account],
    usage: Option<&seq_usage::Usage>,
    now: i64,
) -> Vec<AccountLimits> {
    accounts
        .iter()
        .map(|a| {
            let r = read(a, usage, now, |_| true);
            AccountLimits {
                account_id: a.id.clone(),
                provider: a.provider.clone(),
                account_label: a.label.clone(),
                plan: a.plan.clone(),
                state: r.state,
                reason: r.reason,
                windows: r
                    .live
                    .iter()
                    .map(seq_usage::LimitSnapshot::to_window)
                    .collect(),
            }
        })
        .collect()
}

impl Api {
    /// `f` given the enabled accounts (`limits_probe::usage_accounts`) and `usage.db` read only (`None` before it
    /// exists). With the run engine started, the file stays open between reads ([`seq_usage::Reader`]).
    pub(crate) fn usage_read<T>(
        &self,
        f: impl FnOnce(&[Account], Option<&seq_usage::Usage>) -> R<T>,
    ) -> R<T> {
        let (data, listed) = match self.live.get() {
            Some(l) => (l.data.clone(), l.accounts_list()),
            None => (crate::live::data_dir(), db(self)?.list().map_err(e)),
        };
        let accounts = crate::limits_probe::usage_accounts(&data, listed?);
        match self.live.get() {
            Some(l) => f(&accounts, l.usage_reader.lock().map_err(e)?.get()),
            None => {
                let path = data.join("usage.db");
                let usage = path
                    .exists()
                    .then(|| {
                        seq_usage::Usage::open_read_only(&path, jiff::tz::TimeZone::system()).ok()
                    })
                    .flatten();
                f(&accounts, usage.as_ref())
            }
        }
    }

    /// The latest plan limit per account, read from `usage.db` (read only). No file yet: every account is `None`.
    pub fn plan_limits(&self) -> R<Vec<AccountPlanLimit>> {
        self.usage_read(|accounts, usage| {
            Ok(plan_limits_from(
                accounts,
                usage,
                jiff::Timestamp::now().as_millisecond(),
            ))
        })
    }

    /// Every window of every enabled account, read from `usage.db` (read only): the Usage page's Limits view. No file
    /// yet: every account is unknown, never read.
    pub fn account_limits(&self) -> R<Vec<AccountLimits>> {
        self.usage_read(|accounts, usage| {
            Ok(account_limits_from(
                accounts,
                usage,
                jiff::Timestamp::now().as_millisecond(),
            ))
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use sequence_core::accounts::ConnectedAs;
    use std::path::PathBuf;

    fn open(tag: &str) -> Accounts {
        let d = std::env::temp_dir().join(format!("seqs-acc-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        Accounts::open(d.join("data"), d.join("home"))
            .unwrap()
            .with_store(Box::new(seq_vault::MemStore::default()))
    }

    #[test]
    fn codex_cli_default_is_stored_without_a_model_override() {
        let db = open("codex-default");
        let a = use_default(&db, "codex", "Codex", "default").unwrap();
        assert_eq!(db.get(&a.id).unwrap().model.as_deref(), Some("default"));
        assert!(db.cli_args(&a.id).unwrap().is_empty());

        db.set_model(&a.id, "gpt-6.1-sol").unwrap();
        assert_eq!(db.cli_args(&a.id).unwrap(), ["-c", "model=gpt-6.1-sol"]);
    }

    /// Save in Add provider must never say "Could not save the provider" (as it did for Devin and Antigravity).
    /// Every provider the dialog offers must save as the person's added default-home account, whatever model its probe
    /// listed; the subject set is the registry's own list, not a hand-written one.
    #[test]
    fn every_provider_add_provider_offers_can_be_saved() {
        for (kind, name, _) in sequence_core::providers::known_rows() {
            for model in ["default", "swe-2-1-medium", "gemini-4-neon-high"] {
                let db = open(&format!("save-{kind}-{model}"));
                let a = use_default(&db, kind, name, model)
                    .unwrap_or_else(|why| panic!("{kind} with {model}: {why}"));
                assert_eq!(a.model.as_deref(), Some(model));
                assert!(a.imported, "{kind}: the CLI's own home");
                // Saved a second time (the person opens Add provider again): one more account, not a failure.
                use_default(&db, kind, name, model)
                    .unwrap_or_else(|why| panic!("{kind} again: {why}"));
            }
        }
    }

    /// Cost and Tokens once counted every row in `usage.db` while Limits listed the usage set, so the views showed
    /// different data. The rows they count are the usage set's: one of an enabled account counts, one under an old
    /// `default` id, a removed account or a provider turned off does not.
    #[test]
    fn cost_and_tokens_count_the_accounts_limits_lists() {
        let db = open("parity");
        let d = std::env::temp_dir().join(format!("seqs-parity-usage-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        let u = seq_usage::Usage::open(d.join("usage.db"), jiff::tz::TimeZone::UTC).unwrap();
        let (work, team) = (
            db.add("claude", "Work", None, false).unwrap(),
            db.add("codex", "Team", None, false).unwrap(),
        );
        for (i, (provider, account)) in [
            ("claude", work.id.as_str()),
            ("claude", "default"),
            ("codex", team.id.as_str()),
            ("codex", "acc_removed"),
        ]
        .into_iter()
        .enumerate()
        {
            let r = seq_usage::RunUsage {
                provider: provider.into(),
                account_id: account.into(),
                session_id: format!("s{i}"),
                project: "p".into(),
                model: "m".into(),
                ts: 1_000 + i as i64,
                input: 10,
                output: 1,
                cache_write: 0,
                cache_read: 0,
                reasoning: 0,
                request_id: Some(format!("r{i}")),
                task_class: seq_usage::RunClass::Unknown,
            };
            assert!(u.insert_run(r).unwrap());
        }
        let ids = |set: &[Account]| {
            let mut v: Vec<String> = usage_events_from(set, &u, 0)
                .unwrap()
                .into_iter()
                .map(|e| e.account_id)
                .collect();
            v.sort();
            v
        };
        let mut both = vec![work.id.clone(), team.id.clone()];
        both.sort();
        assert_eq!(
            ids(&db.list().unwrap()),
            both,
            "the enabled accounts' rows only"
        );
        assert_eq!(
            ids(std::slice::from_ref(&work)),
            std::slice::from_ref(&work.id),
            "a provider turned off counts nothing"
        );
        let _ = std::fs::remove_dir_all(&d);
    }

    /// Usage truth: a number on a usage surface is Fresh (read in the last 10 minutes) or as of its reading (within a
    /// day), and names its window. A lapsed window, a reading older than a day, or one a newer probe outdates (signed
    /// out, no plan; not a failed read) is Unknown with its reason, and has no number (never 0% with an invented reset).
    #[test]
    fn a_stale_or_lapsed_snapshot_is_unknown_never_a_number() {
        use seq_usage::{ProbeReason, WindowKind};
        let db = open("truth");
        let (min, hour) = (60_000_i64, 3_600_000_i64);
        let now = 1_795_000_000_000_i64;
        let iso = |ms: i64| jiff::Timestamp::from_millisecond(ms).unwrap().to_string();
        let d = std::env::temp_dir().join(format!("seqs-truth-usage-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        let u = seq_usage::Usage::open(d.join("usage.db"), jiff::tz::TimeZone::UTC).unwrap();
        let read = |id: &str, at: i64, five_reset: i64, week_reset: i64| {
            let got = serde_json::json!({ "rate_limits_available": true, "rate_limits": {
                "five_hour": { "utilization": 40.0, "resets_at": iso(five_reset) },
                "seven_day": { "utilization": 70.0, "resets_at": iso(week_reset) } } });
            u.ingest_claude_usage(&got, id, at).unwrap();
        };
        let mut accounts = vec![];
        for (name, at, five, week) in [
            ("Fresh", now - 2 * min, now + 3 * hour, now + 90 * hour),
            ("Hours", now - 2 * hour, now + 3 * hour, now + 90 * hour),
            ("Old", now - 30 * hour, now + 3 * hour, now + 90 * hour),
            ("Lapsed", now - 6 * hour, now - hour, now - hour),
            ("Out", now - 3 * min, now + 3 * hour, now + 90 * hour),
        ] {
            let a = db.add("claude", name, None, false).unwrap();
            read(&a.id, at, five, week);
            accounts.push(a);
        }
        u.record_probe("claude", &accounts[4].id, ProbeReason::SignedOut, now - min)
            .unwrap();
        let got = plan_limits_from(&accounts, Some(&u), now);
        let fresh = got[0]
            .limit
            .as_ref()
            .expect("a fresh reading has its number");
        assert_eq!(
            (got[0].state.clone(), fresh.window, fresh.used_pct),
            (LimitState::Fresh, WindowKind::Weekly, 70.0),
            "the tightest window, named"
        );
        assert_eq!(
            got[1].state,
            LimitState::AsOf {
                observed_at: now - 2 * hour
            }
        );
        assert!(
            got[1].limit.is_some(),
            "an hours-old reading keeps its number, as of its time"
        );
        for (i, why) in [
            (2, NoNumber::Stale),
            (3, NoNumber::Lapsed),
            (4, NoNumber::Probe(ProbeReason::SignedOut)),
        ] {
            assert_eq!(
                got[i].state,
                LimitState::Unknown { why },
                "{}",
                accounts[i].label
            );
            assert!(got[i].limit.is_none(), "{}: no number", accounts[i].label);
        }
        let _ = std::fs::remove_dir_all(&d);
    }

    /// T3 Code's failed read: a probe that failed (a timeout, a CLI error) keeps the account's last good reading, as of
    /// its time, so a flake never empties a Limits card. Signed out is the account changing, not a failed read: it
    /// still ends the number.
    #[test]
    fn a_failed_probe_keeps_the_last_good_reading() {
        use seq_usage::ProbeReason;
        let db = open("flake");
        let (min, hour) = (60_000_i64, 3_600_000_i64);
        let now = 1_795_000_000_000_i64;
        let iso = |ms: i64| jiff::Timestamp::from_millisecond(ms).unwrap().to_string();
        let d = std::env::temp_dir().join(format!("seqs-flake-usage-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        let u = seq_usage::Usage::open(d.join("usage.db"), jiff::tz::TimeZone::UTC).unwrap();
        let got = serde_json::json!({ "rate_limits_available": true, "rate_limits": {
            "five_hour": { "utilization": 40.0, "resets_at": iso(now + 3 * hour) } } });
        let a = db.add("claude", "Work", None, false).unwrap();
        u.ingest_claude_usage(&got, &a.id, now - 20 * min).unwrap();
        u.record_probe("claude", &a.id, ProbeReason::Failed, now - min)
            .unwrap();
        let read = plan_limits_from(std::slice::from_ref(&a), Some(&u), now);
        assert_eq!(
            read[0].state,
            LimitState::AsOf {
                observed_at: now - 20 * min
            },
            "the reading stays, as of its time"
        );
        assert!(read[0].limit.is_some(), "with its number");
        let _ = std::fs::remove_dir_all(&d);
    }

    /// Usage truth, the window contract: every window a CLI reports reaches the Limits view under its own label and
    /// length (T3 Code's), the ones Nova used to drop included: Claude's `model_scoped` "Fable", Antigravity's Argon
    /// family and its windowless quota, Codex's `rateLimitsByLimitId.codex` and its monthly credit cap. A model's own
    /// Codex limit (`limitId` "spark") is not the account's allowance.
    #[test]
    fn every_reported_window_keeps_its_label_and_length() {
        let db = open("windows");
        let now = 1_795_000_000_000_i64;
        let d = std::env::temp_dir().join(format!("seqs-windows-usage-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        let u = seq_usage::Usage::open(d.join("usage.db"), jiff::tz::TimeZone::UTC).unwrap();
        let at = |h: i64| {
            jiff::Timestamp::from_millisecond(now + h * 3_600_000)
                .unwrap()
                .to_string()
        };
        let claude = db.add("claude", "Max", None, false).unwrap();
        u.ingest_claude_usage(
            &serde_json::json!({ "rate_limits_available": true, "rate_limits": {
                "five_hour": { "utilization": 10.0, "resets_at": at(2) },
                "seven_day": { "utilization": 20.0, "resets_at": at(90) },
                "model_scoped": [
                    { "display_name": "Opus", "utilization": 30.0, "resets_at": at(90) },
                    { "display_name": "Fable", "utilization": 40.0, "resets_at": at(90) } ] } }),
            &claude.id,
            now,
        )
        .unwrap();
        let codex = db.add("codex", "Pro", None, false).unwrap();
        let secs = now / 1000 + 7_200;
        u.ingest_codex_probe(
            &serde_json::json!({
                "rateLimits": { "limitId": "spark", "primary": { "usedPercent": 99.0, "windowDurationMins": 300 } },
                "rateLimitsByLimitId": { "codex": {
                    "limitId": "codex",
                    "primary": { "usedPercent": 5.0, "windowDurationMins": 300, "resetsAt": secs },
                    "secondary": { "usedPercent": 15.0, "windowDurationMins": 10080, "resetsAt": secs },
                    "individualLimit": { "remainingPercent": 75.0, "resetsAt": secs } } } }),
            &codex.id,
            now,
        )
        .unwrap();
        let mut agy = db.add("gemini", "Google", None, false).unwrap();
        agy.provider = "antigravity".into();
        u.ingest_antigravity(
            &[serde_json::json!({ "groups": [
                { "buckets": [ { "bucketId": "gemini-5h", "window": "5h", "remainingFraction": 0.5, "resetTime": at(2) } ] },
                { "displayName": "Gemini Argon", "buckets": [
                    { "bucketId": "gemini-argon-weekly", "window": "weekly", "remainingFraction": 0.25, "resetTime": at(90) } ] },
                { "buckets": [ { "bucketId": "3p-quota", "remainingFraction": 0.9 } ] } ] })],
            &[],
            &agy.id,
            now,
        )
        .unwrap();
        let got = account_limits_from(&[claude, codex, agy], Some(&u), now);
        let shown = |i: usize| -> std::collections::BTreeSet<(String, Option<u32>, i64)> {
            got[i]
                .windows
                .iter()
                .map(|w| (w.label.clone(), w.window_mins, w.used_pct.round() as i64))
                .collect()
        };
        let want = |v: &[(&str, Option<u32>, i64)]| -> std::collections::BTreeSet<(String, Option<u32>, i64)> {
            v.iter().map(|(l, m, p)| (l.to_string(), *m, *p)).collect()
        };
        let (week, month) = (Some(10_080), Some(43_200));
        assert_eq!(
            shown(0),
            want(&[
                ("Session", Some(300), 10),
                ("Weekly", week, 20),
                ("Weekly \u{b7} Opus", week, 30),
                ("Weekly \u{b7} Fable", week, 40)
            ])
        );
        assert_eq!(
            shown(1),
            want(&[
                ("Session", Some(300), 5),
                ("Weekly", week, 15),
                ("Monthly credit limit", month, 25)
            ]),
            "the codex allowance, not spark's"
        );
        assert_eq!(
            shown(2),
            want(&[
                ("Gemini \u{b7} 5-hour", Some(300), 50),
                ("Gemini Argon \u{b7} Weekly", week, 75),
                ("Claude & GPT (shared) \u{b7} Quota", None, 10)
            ])
        );
        for a in &got {
            let ids: std::collections::BTreeSet<&str> =
                a.windows.iter().map(|w| w.id.as_str()).collect();
            assert_eq!(
                ids.len(),
                a.windows.len(),
                "{}: one id per window",
                a.provider
            );
        }
        let _ = std::fs::remove_dir_all(&d);
    }

    /// Usage truth: a probe's answer is the account's whole window set. After a sign-in as someone else, the windows
    /// only the old sign-in had (its Opus weekly) are gone, not mixed in with the new one's.
    #[test]
    fn a_new_sign_in_drops_the_old_windows() {
        let db = open("signin");
        let now = 1_795_000_000_000_i64;
        let d = std::env::temp_dir().join(format!("seqs-signin-usage-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        let u = seq_usage::Usage::open(d.join("usage.db"), jiff::tz::TimeZone::UTC).unwrap();
        let at = |h: i64| {
            jiff::Timestamp::from_millisecond(now + h * 3_600_000)
                .unwrap()
                .to_string()
        };
        let a = db.add("claude", "Work", None, false).unwrap();
        u.ingest_claude_usage(
            &serde_json::json!({ "rate_limits_available": true, "rate_limits": {
                "five_hour": { "utilization": 80.0, "resets_at": at(2) },
                "seven_day_opus": { "utilization": 90.0, "resets_at": at(90) } } }),
            &a.id,
            now - 60_000,
        )
        .unwrap();
        u.ingest_claude_usage(
            &serde_json::json!({ "rate_limits_available": true, "rate_limits": {
                "five_hour": { "utilization": 5.0, "resets_at": at(4) } } }),
            &a.id,
            now,
        )
        .unwrap();
        let got = account_limits_from(std::slice::from_ref(&a), Some(&u), now);
        let shown: Vec<(&str, f64)> = got[0]
            .windows
            .iter()
            .map(|w| (w.label.as_str(), w.used_pct))
            .collect();
        assert_eq!(shown, [("Session", 5.0)]);
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn add_list_set_default_and_remove_several_accounts_of_one_provider() {
        let db = open("crud");
        let a = add(&db, "claude", "Work", NewAccount::CliSignIn).unwrap();
        let b = add(&db, "claude", " ", NewAccount::ApiKey("sk-ant-x".into())).unwrap();
        let c = add(
            &db,
            "codex",
            "Proxy",
            NewAccount::Proxy {
                base_url: "http://127.0.0.1:8317".into(),
                key: None,
            },
        )
        .unwrap();
        assert_eq!(b.label, "Account", "a blank name is filled in");
        let got = list(&db).unwrap();
        assert_eq!(got.len(), 2);
        assert_eq!(got[0].accounts.len(), 2);
        assert!(
            got[0].accounts[0].is_default,
            "the first account until the person picks one"
        );
        assert_eq!(got[1].accounts[0].connected_as, ConnectedAs::Proxy);
        set_default(&db, &b.id).unwrap();
        let on: Vec<String> = list(&db).unwrap()[0]
            .accounts
            .iter()
            .filter(|x| x.is_default)
            .map(|x| x.id.clone())
            .collect();
        assert_eq!(on, std::slice::from_ref(&b.id));
        assert!(set_default(&db, "acc_nobody").is_err());
        assert!(db.remove_with_pins(&b.id).unwrap().removed);
        let left = list(&db).unwrap();
        assert_eq!(
            left[0]
                .accounts
                .iter()
                .map(|x| x.id.clone())
                .collect::<Vec<_>>(),
            [a.id]
        );
        assert_eq!(left[1].accounts[0].id, c.id);
        assert!(add(&db, "nope", "x", NewAccount::CliSignIn).is_err());
    }

    /// #959: `{:?}` and `{:#?}` of a new account never carry its key, not even a piece of it.
    #[test]
    fn a_new_account_never_prints_its_key() {
        const KEY: &str = "sk-test-FAKE-959-QZXJWVQK";
        // Every variant, so one added later cannot hold a key without landing here.
        let holds_key = |a: &NewAccount| match a {
            NewAccount::CliSignIn => false,
            NewAccount::ApiKey(_) | NewAccount::Proxy { .. } => true,
        };
        let all = [
            NewAccount::CliSignIn,
            NewAccount::ApiKey(KEY.to_string().into()),
            NewAccount::Proxy {
                base_url: "https://proxy.example".into(),
                key: Some(KEY.to_string().into()),
            },
        ];
        assert_eq!(all.iter().filter(|a| holds_key(a)).count(), 2);
        for a in &all {
            for shown in [format!("{a:?}"), format!("{a:#?}")] {
                let leaked: Vec<&str> = (0..KEY.len() - 3)
                    .map(|i| &KEY[i..i + 4])
                    .filter(|piece| shown.contains(piece))
                    .collect();
                assert!(leaked.is_empty(), "{shown} carries {leaked:?} of the key");
                assert_eq!(shown.contains("<redacted>"), holds_key(a), "{shown}");
            }
        }
    }

    /// #959: an `@` written `%40` or full-width (U+FF20) ends the `user:password` part as a plain one does, so
    /// neither prints; an address with none prints whole; no input panics.
    #[test]
    fn a_proxy_address_drops_userinfo_behind_an_encoded_or_full_width_at() {
        const USER: &str = "fakeuser959";
        const PASS: &str = "fakepass959";
        // Control first: the plain `@`.
        for at in ["@", "%40", "\u{ff20}"] {
            for url in [
                format!("https://{USER}:{PASS}{at}host/"),
                // Beside a plain `@`, on either side of it.
                format!("https://{USER}:p@{PASS}{at}host/"),
                format!("https://{USER}:p{at}{PASS}@host/"),
                // Beside text of more than one byte a character, and with no scheme.
                format!("https://\u{e9}{USER}:{PASS}\u{65e5}{at}host/"),
                format!("{USER}:{PASS}{at}host/"),
            ] {
                let whole = if url.starts_with("https") {
                    "https://host/"
                } else {
                    "host/"
                };
                assert_eq!(printable_url(&url), whole, "{url}");
                let a = NewAccount::Proxy {
                    base_url: url.clone(),
                    key: None,
                };
                let shown = format!("{a:?} {a:#?}");
                assert!(
                    !shown.contains(USER) && !shown.contains(PASS),
                    "{url} prints {shown}"
                );
            }
        }
        for whole in ["https://host:8443/v1", "http://[::1]:8080/"] {
            assert_eq!(printable_url(whole), whole);
        }
        // An `@` in a query or a fragment (an email there is written `%40`) must not make the text after it print
        // as if it were the host (PR 987 review).
        for at in ["@", "%40", "\u{ff20}"] {
            for url in [
                format!("https://host/v1?email=a{at}b&key=FAKEQUERYKEY"),
                format!("https://host/v1#frag{at}x&key=FAKEQUERYKEY"),
                format!("https://host?password=p{at}FAKEQUERYKEY"),
            ] {
                assert_eq!(printable_url(&url), "https://", "{url}");
            }
        }
        // A query with no `@` in it prints as before: host and path, no query.
        assert_eq!(
            printable_url("https://host/v1?key=FAKEQUERYKEY"),
            "https://host/v1"
        );
        assert_eq!(printable_url(""), "");
        assert_eq!(printable_url("@"), "");
        for odd in [
            "%40",
            "\u{ff20}",
            "%4",
            "%",
            "\u{e9}%40",
            "\u{ff20}\u{e9}",
            "://",
            "@://@",
            "%40%40\u{ff20}@",
            "\u{65e5}\u{672c}@\u{65e5}\u{672c}?\u{ff20}#%40",
        ] {
            let _ = printable_url(odd);
        }
    }

    /// #557: Add provider makes an endpoint account on the first installed harness that takes a base URL, under the
    /// name the person gave; the harness order and the refusals.
    #[test]
    fn a_custom_provider_becomes_an_endpoint_account_on_the_first_installed_harness() {
        let db = open("custom");
        add(&db, "claude", "Work", NewAccount::CliSignIn).unwrap();
        let openai = |_: &str| {
            Ok(EndpointModels {
                models: vec!["m-1".into()],
                anthropic: false,
            })
        };
        let anthropic = |_: &str| {
            Ok(EndpointModels {
                models: vec!["claude-corp-1".into()],
                anthropic: true,
            })
        };
        let codex = |p: &str| p == "codex";
        // Codex first, even when Claude Code is installed too.
        let p = seq_accounts::CUSTOM_PRESETS
            .iter()
            .find(|p| p.name == "LM Studio")
            .unwrap();
        let a = add_custom_provider(
            &db,
            p.name,
            p.base_url,
            None,
            &|p| p == "codex" || p == "claude",
            &openai,
        )
        .unwrap();
        assert_eq!(a.provider, "codex");
        assert_eq!(a.kind, seq_accounts::AccountKind::Endpoint);
        assert_eq!(a.model.as_deref(), Some("m-1"));
        let got = custom_providers(&db).unwrap();
        assert_eq!(
            got,
            [CustomProvider {
                id: "custom_lm_studio".into(),
                name: "LM Studio".into(),
                base_url: "http://localhost:1234".into(),
                state: "Endpoint",
                account_ids: vec![a.id.clone()],
            }]
        );
        let row = list(&db)
            .unwrap()
            .into_iter()
            .find(|g| g.provider == "custom_lm_studio")
            .unwrap();
        assert_eq!(row.accounts[0].connected_as, ConnectedAs::Proxy);
        // Claude Code alone runs only a server that speaks Anthropic's Messages API; an OpenAI-only one is refused
        // in one line and nothing is stored.
        let err = add_custom_provider(
            &db,
            "Ollama",
            "http://localhost:11434/v1",
            None,
            &|p| p == "claude",
            &openai,
        )
        .unwrap_err();
        assert_eq!(
            err,
            "Ollama speaks the OpenAI API, which Claude Code cannot run on; install Codex"
        );
        assert!(db.list().unwrap().iter().all(|x| x.label != "Ollama"));
        let c = add_custom_provider(
            &db,
            "Corp",
            "https://llm.corp.example",
            Some("k"),
            &|p| p == "claude",
            &anthropic,
        )
        .unwrap();
        assert_eq!(c.provider, "claude");
        assert_eq!(
            db.cli_args(&c.id).unwrap(),
            ["--model".to_string(), "claude-corp-1".to_string()]
        );
        // No harness at all, a server that lists no models, and a bad base URL: one line each, nothing stored.
        let none = |_: &str| false;
        assert_eq!(
            add_custom_provider(&db, "X", "http://x.example/v1", None, &none, &openai).unwrap_err(),
            "Codex or Claude Code must be installed to run a provider"
        );
        let empty = |_: &str| {
            Ok(EndpointModels {
                models: vec![],
                anthropic: false,
            })
        };
        assert_eq!(
            add_custom_provider(&db, "Empty", "http://e.example/v1", None, &codex, &empty)
                .unwrap_err(),
            "Empty lists no models a Pilot can run"
        );
        assert_eq!(
            add_custom_provider(&db, "Mine", "example.com/v1", Some("k"), &codex, &openai)
                .unwrap_err(),
            "the base URL must start with http:// or https://"
        );
        assert!(db.remove_with_pins(&a.id).unwrap().removed);
        let left = custom_providers(&db).unwrap();
        assert_eq!(left.len(), 1, "the Corp endpoint stays");
        assert_eq!(list(&db).unwrap().len(), 2, "the built-in account stays");
    }

    /// `login_flow_for` (what `accounts_login` launches): asks an ACP agent for its own sign-in —
    /// the advertised method wins when it names one — else the provider default, with `signing_in`
    /// marked only once a flow exists. The fake ACP agent advertises nothing without FAKE_ACP_* in
    /// the account env (kept off process env: it would leak into parallel tests).
    #[test]
    fn an_acp_sign_in_flow_defaults_or_fails_and_a_non_acp_one_never_asks() {
        let db = open("acpflow");
        let program = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../../tests/fixtures/fake-bins/fake-acp")
            .with_extension(if cfg!(windows) { "cmd" } else { "" });
        let a = add(&db, "opencode", "W", NewAccount::CliSignIn).unwrap();
        let flow = login_flow_for(&db, &a, &program).unwrap();
        let LoginFlow::Pty { argv, env } = &flow;
        assert_eq!(
            argv.as_slice(),
            [
                program.to_string_lossy().to_string(),
                "auth".into(),
                "login".into()
            ]
        );
        assert_eq!(env, &db.run_env(&a.id).unwrap().env);
        assert_eq!(
            db.status(&a.id, None).unwrap().state,
            seq_accounts::SignInState::SigningIn,
            "a flow exists: the account is marked"
        );
        // A non-ACP provider is never asked: the provider default straight from `Accounts::login`.
        let b = add(&db, "codex", "W", NewAccount::CliSignIn).unwrap();
        let flow = login_flow_for(&db, &b, &program).unwrap();
        let LoginFlow::Pty { argv, .. } = &flow;
        assert_eq!(
            argv.as_slice(),
            [program.to_string_lossy().to_string(), "login".into()]
        );
        // An agent that cannot answer `initialize` fails the sign-in and marks nothing.
        let c = add(&db, "gemini", "W", NewAccount::CliSignIn).unwrap();
        let missing = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../../tests/fixtures/fake-bins/no-such-agent");
        assert!(login_flow_for(&db, &c, &missing).is_err());
        assert_eq!(
            db.status(&c.id, None).unwrap().state,
            seq_accounts::SignInState::SignedOut,
            "the probe failed before any mark"
        );
    }

    fn codex_limits(pct: u32, resets: i64) -> String {
        format!(
            r#"{{"rateLimits":{{"primary":{{"usedPercent":{pct},"windowDurationMins":300,"resetsAt":{resets}}}}}}}"#
        )
    }

    #[test]
    fn plan_limits_read_the_latest_value_per_account_and_none_when_unknown() {
        let db = open("planlimits");
        let now = 1_800_000_000_000_i64;
        let claude = add(&db, "claude", "Work", NewAccount::CliSignIn).unwrap();
        let codex = add(&db, "codex", "Pro", NewAccount::CliSignIn).unwrap();
        let other = add(&db, "codex", "Second", NewAccount::CliSignIn).unwrap();
        let grok = add(&db, "grok", "Grok", NewAccount::CliSignIn).unwrap();
        let usage = seq_usage::Usage::memory(jiff::tz::TimeZone::UTC).unwrap();
        let ev = r#"{"type":"rate_limit_event","rate_limit_info":{"status":"allowed","resetsAt":1800003600,"rateLimitType":"five_hour","utilization":0.37}}"#;
        let got = usage
            .ingest_claude_live(ev, &claude.id, now - 2_000)
            .unwrap();
        assert!(!got.is_empty(), "fixture line is parsed: {got:?}");
        usage
            .ingest_codex_live(&codex_limits(40, 1_800_003_600), &codex.id, now - 2_000)
            .unwrap();
        usage
            .ingest_codex_live(&codex_limits(55, 1_800_003_600), &codex.id, now - 1_000)
            .unwrap();
        usage
            .ingest_codex_live(&codex_limits(90, 1_800_003_600), "grok-acc", now - 1_000)
            .unwrap();
        let rows = plan_limits_from(&db.list().unwrap(), Some(&usage), now);
        let of = |id: &str| {
            rows.iter()
                .find(|r| r.account_id == id)
                .unwrap()
                .limit
                .clone()
        };
        let c = of(&claude.id).expect("claude limit");
        assert_eq!(c.used_pct.round(), 37.0);
        assert_eq!(c.account_label, "Work");
        assert_eq!(c.resets_at, Some(1_800_003_600_000));
        assert_eq!(of(&codex.id).unwrap().used_pct, 55.0, "latest wins");
        assert_eq!(of(&other.id), None, "no report for this account");
        assert_eq!(of(&grok.id), None, "no source for this provider");
        let none = plan_limits_from(&db.list().unwrap(), None, now);
        assert!(none.iter().all(|r| r.limit.is_none()));
    }
}
