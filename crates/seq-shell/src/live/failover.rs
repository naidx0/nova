//! Accounts and failover: the account a run starts on, and where it moves when a plan fills.
use super::*;

/// One lazily opened accounts database per live app. Account lookups happen during turn setup
/// and failover; reopening SQLite also reruns schema checks on every lookup.
pub(super) struct AccountsDb {
    pub(super) data: PathBuf,
    pub(super) home: PathBuf,
    pub(super) db: Mutex<Option<seq_accounts::Accounts>>,
}

impl AccountsDb {
    pub(super) fn new(data: PathBuf, home: PathBuf) -> Self {
        Self {
            data,
            home,
            db: Mutex::default(),
        }
    }

    pub(super) fn with<T>(&self, f: impl FnOnce(&seq_accounts::Accounts) -> T) -> Option<T> {
        let mut db = self.db.guard();
        if db.is_none() {
            *db = seq_accounts::Accounts::open(&self.data, &self.home).ok();
        }
        db.as_ref().map(f)
    }
}

impl Live {
    /// Every account, read on the held `accounts.db` connection: an open per read runs the schema check in a write
    /// transaction.
    pub(crate) fn accounts_list(&self) -> crate::R<Vec<seq_accounts::Account>> {
        self.accounts
            .with(|a| a.list().map_err(crate::e))
            .unwrap_or_else(|| Err("Accounts could not be opened".into()))
    }

    pub(super) fn usage_db(&self) -> Option<Arc<Mutex<seq_usage::Usage>>> {
        let mut g = self.usage.guard();
        if g.is_none() {
            let _ = std::fs::create_dir_all(&self.data);
            *g = seq_usage::Usage::open(self.data.join("usage.db"), jiff::tz::TimeZone::system())
                .ok()
                .map(|u| Arc::new(Mutex::new(u)));
        }
        g.clone()
    }

    /// The account metadata peer streams must never carry: every config home this machine knows, the fallback
    /// home for `provider`, and the account ids themselves. Paths and ids stay local; only their scrubbed shape leaves.
    pub(crate) fn account_protection(&self, provider: &str) -> (Vec<PathBuf>, Vec<String>) {
        let accounts = self
            .accounts
            .with(|a| a.list().unwrap_or_default())
            .unwrap_or_default();
        let mut paths: Vec<PathBuf> = accounts.iter().map(|a| a.home.clone()).collect();
        paths.push(seq_accounts::default_home(provider, &self.home));
        let canonical: Vec<PathBuf> = paths
            .iter()
            .filter_map(|p| std::fs::canonicalize(p).ok())
            .collect();
        paths.extend(canonical);
        paths.sort();
        paths.dedup();
        let mut ids: Vec<String> = accounts.into_iter().map(|a| a.id).collect();
        ids.push(format!("default-{provider}"));
        ids.sort();
        ids.dedup();
        (paths, ids)
    }

    /// The account a thread runs on: its pin (manual switch), else its lead's pin (a side thread works on the account
    /// of the thread that started it), else the person's default for the nearest scope (project, workspace, global),
    /// else the provider's first account, else, with no account of the provider added, the CLI's default home. An
    /// account that cannot be read is an error, never a reason to run on another one. Never reads credentials: only
    /// the config dir is passed.
    pub fn try_account_for(&self, thread_id: i64, provider: &str) -> crate::R<AccountEnv> {
        let lineage = self.lineage(thread_id);
        let scopes = self.default_scopes(&lineage);
        let found = self
            .accounts
            .with(|accounts| lineage_account(accounts, &lineage, &scopes, provider))
            .unwrap_or_else(|| Err("Accounts could not be opened".into()))?;
        Ok(found.unwrap_or_else(|| self.default_cli_home(provider)))
    }

    fn default_cli_home(&self, provider: &str) -> AccountEnv {
        // The CLI still uses its own default home. Naming HOME explicitly keeps a test boot's thrown-away home from
        // leaking the real user's sign-in into a probe; in the app this is the same path the child would inherit.
        let home_key = if cfg!(windows) { "USERPROFILE" } else { "HOME" };
        AccountEnv {
            account_id: format!("default-{provider}"),
            provider: provider.into(),
            config_dir: seq_accounts::default_home(provider, &self.home),
            env: vec![(home_key.to_string(), self.home.display().to_string())].into(),
        }
    }

    /// Reviews use the same pin, scope and provider order as try_account_for. Check a pin's
    /// provider before opening its vault entry, since the writer can use a different CLI.
    pub(crate) fn review_account(
        &self,
        parent: i64,
        provider: &str,
        model_selected: bool,
    ) -> crate::R<(AccountEnv, Vec<String>)> {
        use seq_accounts::AccountKind;
        use sequence_core::accounts::{ANTHROPIC_KEY_VAR, ANTHROPIC_TOKEN_VAR, ENDPOINT_KEY_VAR};

        let lineage = self.lineage(parent);
        let scopes = self.default_scopes(&lineage);
        self.accounts
            .with(|db| {
                let mut pinned = None;
                for thread in lineage {
                    let Some(pin) = db.pin(thread).map_err(crate::e)? else {
                        continue;
                    };
                    if db.get(&pin.account_id).map_err(crate::e)?.provider == provider {
                        pinned = Some(
                            db.run_env(&pin.account_id)
                                .map_err(crate::e)?
                                .into_account(),
                        );
                        break;
                    }
                }
                let account = match pinned {
                    Some(account) => account,
                    None => match lineage_account(db, &[], &scopes, provider)? {
                        Some(account) => account,
                        None => return Ok((self.default_cli_home(provider), vec![])),
                    },
                };
                // run_env omits an unavailable key. Inspect only what actually goes to this
                // spawn, never inherited variables or a second read of the vault.
                let row = db.get(&account.account_id).map_err(crate::e)?;
                if row.kind == AccountKind::Key || row.has_key {
                    let key = match (provider, row.kind) {
                        ("claude", AccountKind::Key) => ANTHROPIC_KEY_VAR,
                        ("claude", _) => ANTHROPIC_TOKEN_VAR,
                        _ => ENDPOINT_KEY_VAR,
                    };
                    if !account
                        .env
                        .iter()
                        .any(|(name, value)| name == key && !value.is_empty())
                    {
                        return Err("The review account key is unavailable.".into());
                    }
                }
                let args = db
                    .cli_args_for_model(&account.account_id, model_selected)
                    .map_err(crate::e)?;
                Ok((account, args))
            })
            .ok_or("Accounts could not be opened")?
    }

    /// [`Self::try_account_for`] for naming the account (usage, display): one that cannot be read is named as the CLI's
    /// default home. A session opens only through `try_account_for`.
    pub fn account_for(&self, thread_id: i64, provider: &str) -> AccountEnv {
        self.try_account_for(thread_id, provider)
            .unwrap_or_else(|_| {
                let home_key = if cfg!(windows) { "USERPROFILE" } else { "HOME" };
                AccountEnv {
                    account_id: format!("default-{provider}"),
                    provider: provider.into(),
                    config_dir: seq_accounts::default_home(provider, &self.home),
                    env: vec![(home_key.to_string(), self.home.display().to_string())].into(),
                }
            })
    }

    /// How the account [`Self::try_account_for`] names is connected, from its row alone: no key is read. `None` when it
    /// cannot be read.
    pub(crate) fn account_kind(
        &self,
        thread_id: i64,
        provider: &str,
    ) -> Option<seq_accounts::AccountKind> {
        let lineage = self.lineage(thread_id);
        let scopes = self.default_scopes(&lineage);
        let find = |db: &seq_accounts::Accounts| -> seq_accounts::Result<_> {
            for thread in lineage {
                let Some(pin) = db.pin(thread)? else { continue };
                let account = db.get(&pin.account_id)?;
                if account.provider == provider {
                    return Ok(account.kind);
                }
            }
            if let Some(id) = db.default_for(&scopes, provider)? {
                return Ok(db.get(&id)?.kind);
            }
            Ok(db.first_for(provider)?.map(|a| a.kind).unwrap_or_default())
        };
        self.accounts.with(|db| find(db).ok()).flatten()
    }

    /// The scopes a default account is looked up in for a thread's `lineage`, nearest first: the registered project of
    /// each thread along it (by folder), the workspaces those projects are linked into (by id), then `global`. The app
    /// links a project into a workspace by its folder (App.tsx `wsLink`), so a link names either the id or the folder.
    pub(super) fn default_scopes(&self, lineage: &[i64]) -> Vec<String> {
        let s = self.store.guard();
        let projects = s.projects().unwrap_or_default();
        let mut found: Vec<&sequence_core::store::ProjectRow> = vec![];
        for t in lineage {
            let Some(folder) = s.thread(*t).ok().flatten().and_then(|t| t.project) else {
                continue;
            };
            if let Some(p) = projects.iter().find(|p| same_folder(&p.path, &folder)) {
                if !found.iter().any(|f| f.id == p.id) {
                    found.push(p);
                }
            }
        }
        let mut out: Vec<String> = found.iter().map(|p| format!("project:{}", p.id)).collect();
        let workspaces = if found.is_empty() {
            vec![]
        } else {
            s.workspaces(None).unwrap_or_default()
        };
        for p in &found {
            let mut ws: Vec<&str> = workspaces
                .iter()
                .filter(|w| {
                    w.projects
                        .iter()
                        .any(|x| *x == p.id || same_folder(x, &p.path))
                })
                .map(|w| w.id.as_str())
                .collect();
            ws.sort_unstable();
            for id in ws {
                let k = format!("workspace:{id}");
                if !out.contains(&k) {
                    out.push(k);
                }
            }
        }
        out.push("global".into());
        out
    }

    /// A thread, then the thread that started it, and so on up to the lead: the pins that apply to it, nearest first.
    /// A thread the store does not know (0: the app's own calls) is itself alone.
    pub(super) fn lineage(&self, thread_id: i64) -> Vec<i64> {
        let mut out = vec![thread_id];
        let s = self.store.guard();
        let mut at = thread_id;
        while let Some(parent) = s.thread(at).ok().flatten().and_then(|t| t.parent_id) {
            // A cycle or a tree deeper than any lead makes: stop rather than loop.
            if out.contains(&parent) || out.len() >= 16 {
                break;
            }
            out.push(parent);
            at = parent;
        }
        out
    }

    /// A usage window of `account_id` reached 100 %: wake the turns that may fail over because of it.
    pub fn limit_reached(&self, account_id: &str) {
        let _ = self.limits.send(account_id.into());
    }

    /// Other agents this thread could continue on (see [`failover_candidates`]), each with the account it was checked
    /// on: the take-over opens on that account or not at all.
    pub(crate) fn failover_candidates(
        &self,
        current: &str,
        thread_id: i64,
    ) -> Vec<(Candidate, String)> {
        self.checked_providers(current, thread_id, None)
    }

    /// An explicit switch checks just the selected CLI, including a new model on the same account.
    pub(crate) fn continuation_account(&self, thread: i64, agent: &str) -> crate::R<String> {
        self.checked_providers("", thread, Some(agent))
            .into_iter()
            .next()
            .map(|(_, id)| id)
            .ok_or_else(|| {
                format!(
                    "{} cannot take this turn now.",
                    sequence_core::failover::agent_label(agent)
                )
            })
    }

    fn checked_providers(
        &self,
        current: &str,
        thread_id: i64,
        target: Option<&str>,
    ) -> Vec<(Candidate, String)> {
        let lineage = self.lineage(thread_id);
        let usage = self.usage_db();
        let now = seq_accounts::now_ms();
        // The usage database is shared with log ingest: take its lock only for the limits read
        // of one account, never across the CLI status commands that make a candidate "signed in".
        // Usage that cannot be read is not room: only a read that found nothing counts as unspent.
        let spent = |account_id: &str| {
            usage
                .as_ref()
                .and_then(|u| u.lock().ok())
                .and_then(|u| u.limits(Some(account_id), now).ok())
                .is_none_or(|l| l.iter().any(|s| s.used_pct >= 100.0))
        };
        let scopes = self.default_scopes(&lineage);
        // The project's order wins; else the chain set for this agent on Settings > Agents (T70).
        let mut detected = self.run_candidates();
        let order = if let Some(agent) = target {
            detected.retain(|d| d.kind == agent);
            Some(vec![agent.to_string()])
        } else {
            let s = self.store.guard();
            s.thread(thread_id)
                .ok()
                .flatten()
                .and_then(|t| t.project)
                .and_then(|p| s.failover_order(&p).ok().flatten())
                .or_else(|| agent_order(&s, current))
        };
        // A turn never carries on with an agent the thread's workspace bars (rules map, Nov 20 2026).
        let ws_policy = workspace_policy_of(&self.store.guard(), thread_id);
        let check = |accounts: &seq_accounts::Accounts| {
            // A previous status command can take seconds. Test each choice as its turn comes.
            let eligible = detected
                .iter()
                .filter(|d| self.require_provider(&d.kind).is_ok());
            checked_candidates(
                accounts,
                &spent,
                eligible,
                current,
                &lineage,
                &scopes,
                order.as_deref(),
            )
        };
        let mut found = if self.provider_choices.get().is_some() {
            // Desktop policy reads Settings and accounts. Never hold the shared account
            // lock while doing that, or block other launches behind a slow status probe.
            let Ok(accounts) = seq_accounts::Accounts::open(&self.data, &self.home) else {
                return Vec::new();
            };
            check(&accounts)
        } else {
            self.accounts.with(check).unwrap_or_default()
        };
        if let Some(p) = &ws_policy {
            found.retain(|(c, _)| p.agent_denial(&c.agent).is_none());
        }
        found
    }

    /// A background request may use another provider only on an added, signed-in plan.
    pub(crate) fn title_accounts(&self) -> Vec<String> {
        use sequence_core::accounts::{ConnectedAs, SignIn};
        self.accounts
            .with(|db| db.by_provider().unwrap_or_default())
            .unwrap_or_default()
            .into_iter()
            .flat_map(|p| p.accounts)
            .filter(|a| a.connected_as == ConnectedAs::CliSignIn && a.sign_in == SignIn::SignedIn)
            .map(|a| a.id)
            .collect()
    }

    /// The agents of `have` (a service's agents, in the person's order for it) a turn on `current` can move to: found
    /// on this computer and not barred by the thread's workspace, as a failover candidate is.
    pub(crate) fn service_candidates(
        &self,
        have: &[&str],
        current: &str,
        thread_id: i64,
    ) -> Vec<Candidate> {
        let found = self.run_candidates();
        let ws_policy = workspace_policy_of(&self.store.guard(), thread_id);
        have.iter()
            .filter(|a| **a != current)
            .filter(|a| {
                ws_policy
                    .as_ref()
                    .is_none_or(|p| p.agent_denial(a).is_none())
            })
            .filter_map(|a| found.iter().find(|d| d.kind == *a))
            .map(|d| Candidate {
                agent: d.kind.clone(),
                program: d.path.clone(),
            })
            .collect()
    }

    /// The person's newest message on the thread: what a turn was asked to do.
    pub(super) fn latest_ask(&self, thread_id: i64) -> Option<String> {
        let store = self.store.guard();
        let msgs = store.text_messages(thread_id, 8).ok()?;
        msgs.into_iter().rfind(|m| m.role == "user").map(|m| m.body)
    }

    /// `agent`'s worst fresh plan window in percent on the account this thread runs it on:
    /// `pick_start`'s `used`. `None` when the usage store has nothing fresh, so a stale or
    /// missing reading never moves a turn.
    pub(super) fn plan_used(&self, thread_id: i64, agent: &str, now: i64) -> Option<f64> {
        let account_id = self.try_account_for(thread_id, agent).ok()?.account_id;
        let snapshots = self
            .usage_db()?
            .lock()
            .ok()?
            .limits(Some(&account_id), now)
            .ok()?;
        seq_usage::worst_used(&snapshots, agent, now)
    }

    /// The plan-aware start ([`pick_start`], gated by the same `failover` opt-in the limit path
    /// gets): a fresh reading that puts the chosen agent's worst plan window at or over
    /// [`PREEMPT_AT`] begins the turn on the candidate with the most room — the same take-over,
    /// packed handoff, runlog line and thread note a mid-turn limit uses. Anything not known for
    /// sure keeps the chosen agent: a stale or missing reading, no candidate, a take-over that
    /// cannot open (a fresh session of the chosen agent then). Returns the session, agent and
    /// prompt the turn runs with, and whether it moved (a moved session is not kept warm under the
    /// first agent's key); the turn's outcome when Stop or a failed reopen ends it here.
    #[allow(clippy::too_many_arguments)]
    pub(super) async fn preempt_start(
        self: &Arc<Self>,
        host: &LiveHost,
        mut session: Box<dyn Session>,
        agent: &str,
        prompt: String,
        failover: &Failover,
        out: &mpsc::Sender<AgentEvent>,
        stop: &mut oneshot::Receiver<()>,
    ) -> Result<(Box<dyn Session>, String, String, bool), fo::Outcome> {
        let now = seq_accounts::now_ms();
        let used = |a: &str| self.plan_used(host.thread_id, a, now);
        if used(agent).is_none_or(|u| u < PREEMPT_AT) {
            return Ok((session, agent.into(), prompt, false));
        }
        let candidates = tokio::select! {
            _ = &mut *stop => return Ok((session, agent.into(), prompt, false)),
            c = fo::Host::candidates(host, agent) => c,
        };
        let Some(c) = pick_start(agent, &candidates, used, PREEMPT_AT) else {
            return Ok((session, agent.into(), prompt, false));
        };
        let to = c.agent.clone();
        // The chosen agent's slot goes first, as at a limit: held while the candidate waits for one, two turns
        // moving at once on a full pool wait on each other for good.
        session.close().await;
        drop(session);
        let opened = tokio::select! {
            _ = &mut *stop => return Err(fo::Outcome::Stopped),
            s = fo::Host::open(host, &c.agent, &c.program) => s,
        };
        let next = match opened {
            Ok(s) => s,
            Err(e) => {
                eprintln!("[live] plan-aware start on {to} could not open a session: {e}");
                let program = (self.detect)().into_iter().find(|d| d.kind == agent);
                let Some(d) = program else {
                    return Err(fo::Outcome::Failed(e));
                };
                return fo::Host::open(host, agent, &d.path)
                    .await
                    .map(|s| (s, agent.into(), prompt, false))
                    .map_err(fo::Outcome::Failed);
            }
        };
        let note = note_why(agent, &to, Why::Preempt);
        if let Some(hook) = &failover.on_switch {
            hook(agent, &to, &note);
        }
        let _ = out
            .send(AgentEvent::Failover {
                from: agent.into(),
                to: to.clone(),
                note,
            })
            .await;
        let _ = out
            .send(AgentEvent::ProviderSwitch {
                from: agent.into(),
                to: to.clone(),
                reason: "preempt".into(),
            })
            .await;
        Ok((next, to, (failover.handoff)(agent, ""), true))
    }

    /// Failover for one turn: the packed context is rebuilt from the snapshot taken when the turn
    /// started, plus whatever the agent had replied when it ran out.
    pub fn failover(
        &self,
        thread_id: i64,
        memory: Vec<MemoryItem>,
        history: Vec<Message>,
        user: String,
    ) -> Failover {
        self.turn_failover(thread_id, memory, Some(history), user)
    }

    /// A direct turn reads its evidence at switch time. A group turn owns only its supplied history.
    pub(crate) fn turn_failover(
        &self,
        thread_id: i64,
        memory: Vec<MemoryItem>,
        history: Option<Vec<Message>>,
        user: String,
    ) -> Failover {
        let store = self.store.clone();
        let log = self
            .data
            .join("runlogs")
            .join(format!("{thread_id}.jsonl"))
            .to_string_lossy()
            .replace('\\', "/");
        let root = self.data.join("runlogs");
        // SEQ_CONTINUE_FROM=0 falls back to the plain handoff: the switch and its error stay out of the log.
        let log_switch = std::env::var("SEQ_CONTINUE_FROM").map_or(true, |v| v != "0");
        Failover {
            limits: self.limits.subscribe(),
            on_switch: log_switch.then(|| -> seq_providers::failover::SwitchHook {
                Box::new(move |from, to, message| {
                    sequence_core::runlog::sink_switch(&root, thread_id, from, to, message)
                })
            }),
            // The agent taking over starts a fresh session of whichever vendor is next, so it gets the tools note (its
            // role brief belonged to the first agent). Only a Claude taking over reads it twice, there and in MCP. A
            // request for a new app keeps the app rule as the prompt's last paragraph ([`chat_turn_prompt`]).
            // The continue header names this thread's run log so the next provider retrieves instead of asking.
            handoff: Box::new(move |from, partial| {
                let label = sequence_core::failover::agent_label(from);
                let packet = match &history {
                    Some(lines) => {
                        sequence_core::context::pack_handoff_at(
                            &memory,
                            lines,
                            &user,
                            &label,
                            partial,
                            24_000,
                            Some(&log),
                        )
                        .prompt
                    }
                    None => store
                        .lock()
                        .ok()
                        .and_then(|s| {
                            s.failover_packet(
                                thread_id,
                                &memory,
                                &user,
                                &label,
                                partial,
                                Some(&log),
                            )
                            .ok()
                        })
                        .unwrap_or_else(|| {
                            format!(
                                "<note>needs_recheck: evidence unavailable.</note>\n{}",
                                sequence_core::context::pack_handoff_at(
                                    &[],
                                    &[],
                                    &user,
                                    &label,
                                    partial,
                                    24_000,
                                    Some(&log)
                                )
                                .prompt
                            )
                        }),
                };
                let prompt = sequence_core::context::with_noted_preamble(None, &packet);
                seq_providers::brief::with_app_rule(prompt, &user)
            }),
        }
    }
}

/// A thread's account for `provider`: the first pin of that provider along its `lineage` (the thread, then its
/// lead, then the lead's lead), else the person's default in the nearest of `scopes`, else the provider's first
/// account; `None` when no account of the provider is added. A side thread so runs on its lead's account; no model
/// chooses one (the delegate tool takes no account), and a default is the person's choice, never read from usage. One
/// account per provider, never a rotation: a pin or default that cannot be read is an error, not a reason to take the
/// next one.
pub(super) fn lineage_account(
    accounts: &seq_accounts::Accounts,
    lineage: &[i64],
    scopes: &[String],
    provider: &str,
) -> crate::R<Option<AccountEnv>> {
    for thread_id in lineage {
        if let Some(env) = accounts.env_for_thread(*thread_id).map_err(crate::e)? {
            if env.provider == provider {
                return Ok(Some(env.into_account()));
            }
        }
    }
    if let Some(id) = accounts.default_for(scopes, provider).map_err(crate::e)? {
        return Ok(Some(
            accounts.run_env(&id).map_err(crate::e)?.into_account(),
        ));
    }
    let Some(first) = accounts.first_for(provider).map_err(crate::e)? else {
        return Ok(None);
    };
    Ok(Some(
        accounts
            .run_env(&first.id)
            .map_err(crate::e)?
            .into_account(),
    ))
}

/// Whether two project folders are the same, as the store and a thread spell them (slashes and a trailing one, and
/// case on Windows, may differ).
pub(super) fn same_folder(a: &str, b: &str) -> bool {
    let n = |p: &str| {
        let p = p.replace('\\', "/");
        let p = p.trim_end_matches('/').to_string();
        if cfg!(windows) {
            p.to_lowercase()
        } else {
            p
        }
    };
    n(a) == n(b)
}

/// Agents a thread could fail over to, in detection order: a *different* provider than `current`
/// that Sequence can open in a chat (`seq_providers::chat_runnable`: Claude, Codex and the ACP
/// agents), signed in, and not out of usage itself. Signed in is the CLI's own status command for
/// the account the thread would run on there (the pin if it is of that provider, else the first
/// account); with no account registered it is the existence of the CLI's login marker. Credentials
/// are never read, and no second account of a provider is tried: if that account is signed out the
/// provider is not a candidate.
pub fn failover_candidates(
    accounts: &seq_accounts::Accounts,
    usage: Option<&seq_usage::Usage>,
    found: &[DetectedCli],
    current: &str,
    thread_id: i64,
    now: i64,
) -> Vec<Candidate> {
    // No usage store is no reading; a store whose read fails is not room.
    let spent = |account_id: &str| {
        usage.is_some_and(|u| {
            u.limits(Some(account_id), now)
                .map_or(true, |l| l.iter().any(|s| s.used_pct >= 100.0))
        })
    };
    failover_candidates_with(accounts, &spent, found, current, &[thread_id])
}

/// [`failover_candidates`] with the "is this account out of usage" check as a function, so a caller
/// that shares the usage database can lock it per check instead of across the status commands, and
/// the thread's `lineage` (itself, then its lead...) whose pins name the account it would run on.
pub fn failover_candidates_with(
    accounts: &seq_accounts::Accounts,
    spent: &dyn Fn(&str) -> bool,
    found: &[DetectedCli],
    current: &str,
    lineage: &[i64],
) -> Vec<Candidate> {
    failover_candidates_scoped(
        accounts,
        spent,
        found,
        current,
        lineage,
        &["global".to_string()],
        None,
    )
}

/// [`failover_candidates_with`] with the thread's default scopes: the account a candidate would run on is the one
/// `Live::account_for` picks (a pin, else the nearest default, else the first account). `order` is the user's fallback
/// order for the project: listed agents come first in that order, the rest in detection order. An account on the
/// person's own endpoint (a paid key) is a candidate only when `order` names its agent: never a silent fallback.
/// The failover chain chosen for `agent` on Settings > Agents, else the app's backup order from Settings > Usage
/// (without `agent` itself), as a candidate order; `None` when neither is chosen.
pub fn agent_order(store: &sequence_core::Store, agent: &str) -> Option<Vec<String>> {
    let mut chain = crate::agents::failover_chain(store, agent);
    if chain.is_empty() {
        chain = crate::agents::clean_chain(agent, store.failover_backups().unwrap_or_default());
    }
    (!chain.is_empty()).then_some(chain)
}

pub fn failover_candidates_scoped(
    accounts: &seq_accounts::Accounts,
    spent: &dyn Fn(&str) -> bool,
    found: &[DetectedCli],
    current: &str,
    lineage: &[i64],
    scopes: &[String],
    order: Option<&[String]>,
) -> Vec<Candidate> {
    checked_candidates(
        accounts,
        spent,
        found.iter(),
        current,
        lineage,
        scopes,
        order,
    )
    .into_iter()
    .map(|(c, _)| c)
    .collect()
}

/// [`failover_candidates_scoped`], each candidate with the account it was checked on. Every check is positive: an
/// account that cannot be read, whose plan cannot be told, or whose usage cannot be read is no candidate.
fn checked_candidates<'a>(
    accounts: &seq_accounts::Accounts,
    spent: &dyn Fn(&str) -> bool,
    found: impl Iterator<Item = &'a DetectedCli>,
    current: &str,
    lineage: &[i64],
    scopes: &[String],
    order: Option<&[String]>,
) -> Vec<(Candidate, String)> {
    let listed = |kind: &str| order.is_some_and(|o| o.iter().any(|k| k == kind));
    let mut out: Vec<(Candidate, String)> = found
        .filter(|d| d.kind != current && seq_providers::chat_runnable(&d.kind))
        .filter_map(|d| {
            // Only an added provider may run. A saved CLI login Nova has no account for stays off.
            let env = lineage_account(accounts, lineage, scopes, &d.kind).ok()??;
            let paid = accounts.get(&env.account_id).ok()?.is_paid();
            if paid && !listed(&d.kind) {
                return None;
            }
            let signed_in = accounts
                .status(&env.account_id, Some(&d.path))
                .is_ok_and(|st| st.state == seq_accounts::SignInState::SignedIn);
            (signed_in && !spent(&env.account_id)).then(|| {
                let c = Candidate {
                    agent: d.kind.clone(),
                    program: d.path.clone(),
                };
                (c, env.account_id)
            })
        })
        .collect();
    if let Some(order) = order {
        // Stable: kinds not listed keep detection order, after the listed ones.
        out.sort_by_key(|(c, _)| {
            order
                .iter()
                .position(|k| *k == c.agent)
                .unwrap_or(usize::MAX)
        });
    }
    out
}

/// The arguments an agent's session starts with ([`seq_providers::start_args`]).
pub(super) fn agent_args(agent: &str, extra: Vec<String>) -> Vec<String> {
    seq_providers::start_args(agent, extra)
}

/// The model and effort a session's extra arguments asked for, read back through the agent's own flag templates
/// (`--model X --effort Y` for Claude, `-c model=X -c model_reasoning_effort=Y` for Codex): what a failover carries on.
pub(super) fn asked_in_args(agent: &str, args: &[String]) -> (Option<String>, Option<String>) {
    let Some(p) = sequence_core::providers::registry().provider(agent) else {
        return (None, None);
    };
    (
        flag_value(&p.model_args, "{model}", args),
        flag_value(&p.effort_args, "{effort}", args),
    )
}

/// The value `key` stands for in the first window of `args` that `template` matches.
pub(super) fn flag_value(template: &[String], key: &str, args: &[String]) -> Option<String> {
    if template.is_empty() || args.len() < template.len() {
        return None;
    }
    args.windows(template.len()).find_map(|window| {
        let mut value = None;
        for (t, a) in template.iter().zip(window) {
            match t.split_once(key) {
                Some((before, after)) => {
                    let v = a.strip_prefix(before)?.strip_suffix(after)?;
                    if v.is_empty() {
                        return None;
                    }
                    value = Some(v.to_string());
                }
                None if t == a => {}
                None => return None,
            }
        }
        value
    })
}

/// The model and effort flags the agent taking a turn over starts with: the turn's model when `next` lists it, else
/// that CLI's own model (a Claude model means nothing to Codex, and a name passed through would fail its start),
/// at the effort the turn asked for when the model (or the CLI, for its own model) takes it.
pub(super) fn failover_args(next: &str, model: Option<&str>, effort: Option<&str>) -> Vec<String> {
    let registry = sequence_core::providers::registry();
    let Some(p) = registry.provider(next) else {
        return vec![];
    };
    let listed = model
        .and_then(|m| p.resolve_model(m))
        .filter(|id| p.model(id).is_some());
    match listed {
        Some(id) => p.args(&id, effort),
        None => effort
            .filter(|e| !p.effort_args.is_empty() && registry.effort_labels.contains_key(*e))
            .map(|e| {
                p.effort_args
                    .iter()
                    .map(|x| x.replace("{effort}", e))
                    .collect()
            })
            .unwrap_or_default(),
    }
}
