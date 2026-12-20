//! Command Center's stations as real data: Fleet, GitHub and PRs, Usage and cost, Memory and Docs.
//!
//! Each snapshot reads the chat store on its read owner ([`Api::reads`], never the writer on the UI thread); the
//! GitHub one also runs `gh` on the blocking pool. Call them off the UI thread: they wait for their reads.
use super::{off_ui, row_status, V2ThreadStatus};
use crate::{Api, R};
use sequence_core::docs::DocItem;
use sequence_core::store::{MemoryItem, ThreadStatus};
use serde::Serialize;
use std::collections::{BTreeMap, HashMap};
use std::ffi::OsString;
use std::path::PathBuf;
use std::time::{Duration, Instant};

/// At most this many project folders are asked for their pull requests: the most recently worked in.
const GH_FOLDERS_MAX: usize = 12;
/// How long the PRs station keeps what it learned of a folder's repository and of `gh`'s sign-in there. The station is
/// read whenever its page opens, and each `git` or `gh` start costs tens of milliseconds (more on Windows).
const GH_KEPT: Duration = Duration::from_secs(60);

/// What the PRs station learned in the last [`GH_KEPT`].
#[derive(Default)]
struct GhSeen {
    /// A project folder's repository top folder, `None` when it is in none.
    roots: HashMap<String, (Option<String>, Instant)>,
    /// The repositories, `gh` and `PATH` whose `gh auth status` passed. A failure is never kept: signing in shows at
    /// once, and a list that fails forgets its repository's entry so a sign-out shows on the next read.
    signed_in: HashMap<(String, PathBuf, OsString), Instant>,
}

static GH_SEEN: std::sync::LazyLock<sequence_core::sync::Mutex<GhSeen>> =
    std::sync::LazyLock::new(Default::default);

fn gh_seen<T>(f: impl FnOnce(&mut GhSeen) -> T) -> T {
    let mut seen = GH_SEEN.lock().unwrap_or_else(|e| e.into_inner());
    let now = Instant::now();
    seen.roots
        .retain(|_, (_, at)| now.duration_since(*at) < GH_KEPT);
    seen.signed_in
        .retain(|_, at| now.duration_since(*at) < GH_KEPT);
    f(&mut seen)
}

/// `folder`'s repository top folder, `None` when it is in none.
fn repo_root(folder: &str) -> Option<String> {
    if let Some(root) = gh_seen(|s| s.roots.get(folder).map(|(r, _)| r.clone())) {
        return root;
    }
    let dir = std::path::Path::new(folder);
    let root = sequence_core::worktree::subdir(dir)
        .ok()
        .and_then(|prefix| {
            let mut root = dir.canonicalize().ok()?;
            for _ in prefix.components() {
                root.pop();
            }
            Some(root.to_string_lossy().into_owned())
        });
    gh_seen(|s| {
        s.roots
            .insert(folder.to_string(), (root.clone(), Instant::now()))
    });
    root
}
/// The memory notes and docs one Memory and Docs snapshot carries, newest first.
const NOTES_MAX: i64 = 200;
const DOCS_MAX: usize = 100;

/// One run on a computer: a thread placed there, or a Pilot run its heartbeat told of.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct V2FleetRun {
    /// The thread, when it is one of this store's; `None` for a Pilot run a linked computer told of.
    pub thread_id: Option<String>,
    pub title: String,
    pub status: V2ThreadStatus,
    /// The Pilot running it, when the heartbeat named one.
    pub pilot: Option<String>,
}

/// One of the person's computers.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct V2FleetMachine {
    pub key: String,
    pub name: String,
    pub this: bool,
    pub online: bool,
    /// `local`, `direct`, `relay` or `ssh`.
    pub transport: String,
    /// What it is (`laptop`, `desktop`, ...), as it said; `None` when it said nothing.
    pub form: Option<String>,
    pub seen_at: Option<i64>,
    /// What it can run; `None` until it told (an unknown computer runs nothing).
    pub capabilities: Option<seq_clis::MachineCapabilities>,
    /// What runs there now: working, waiting or needing the person.
    pub running: Vec<V2FleetRun>,
    /// Threads queued there, not yet started.
    pub queued: usize,
}

/// The Fleet station.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct V2FleetSnapshot {
    pub machines: Vec<V2FleetMachine>,
    pub online: usize,
}

/// One open pull request in one of the person's projects.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct V2GithubPr {
    /// `owner/name`.
    pub repo: String,
    pub number: u64,
    pub title: String,
    pub url: String,
    pub author: String,
    /// `open` or `draft`.
    pub state: String,
    pub head: String,
    pub base: String,
    pub additions: Option<u64>,
    pub deletions: Option<u64>,
    pub checks_total: usize,
    pub checks_failed: usize,
    pub checks_pending: usize,
    /// The failing checks' names, in `gh`'s order (a row reads "rust-windows failed").
    pub failing: Vec<String>,
    /// `APPROVED`, `CHANGES_REQUESTED`, `REVIEW_REQUIRED` or empty, as GitHub reports it.
    pub review: String,
    /// `MERGEABLE`, `CONFLICTING` or `UNKNOWN`.
    pub mergeable: String,
    /// ISO 8601, as GitHub wrote it.
    pub updated_at: String,
    /// The thread that carries this request, when one does.
    pub thread_id: Option<String>,
}

/// A project folder `gh` could not list, in plain words (`gh is not installed`, `gh is not signed in`, ...).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct V2GithubNote {
    pub folder: String,
    pub error: String,
}

/// The GitHub and PRs station.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct V2GithubSnapshot {
    /// Newest change first, one row per URL.
    pub prs: Vec<V2GithubPr>,
    pub notes: Vec<V2GithubNote>,
    /// How many project folders were asked.
    pub folders: usize,
}

/// The Usage and cost station: the last 7, 30 and 90 days.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct V2UsageSnapshot {
    pub d7: seq_usage::CostRollup,
    pub d30: seq_usage::CostRollup,
    pub d90: seq_usage::CostRollup,
    /// Ninety rolling 24-hour token totals, oldest first.
    pub daily: Vec<u64>,
    pub daily_models: Vec<BTreeMap<String, u64>>,
    pub accounts: Vec<AccountUsage>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize)]
pub struct AccountUsage {
    pub provider: String,
    pub account_id: String,
    pub account_label: String,
    pub d1: AccountPeriod,
    pub d7: AccountPeriod,
    pub d30: AccountPeriod,
    pub d90: AccountPeriod,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize)]
pub struct AccountPeriod {
    pub tokens: u64,
    pub usd: Option<f64>,
    pub unpriced_tokens: u64,
}

impl AccountPeriod {
    fn add(&mut self, tokens: u64, usd: Option<f64>) {
        self.tokens += tokens;
        match usd {
            Some(cost) => *self.usd.get_or_insert(0.0) += cost,
            None => self.unpriced_tokens += tokens,
        }
    }
}

/// The Memory and Docs station.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct V2MemorySnapshot {
    /// Every scope's notes, newest first, at most 200.
    pub notes: Vec<MemoryItem>,
    /// Notes per scope (`global`, `project:<folder>`, `teammate:<id>`, ...).
    pub by_scope: Vec<(String, usize)>,
    /// What Pilots and agents published, newest edited first, at most 100.
    pub docs: Vec<DocItem>,
}

/// One turn of a coding thread, as the Control timeline draws it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct V2Run {
    pub thread_id: String,
    pub started_at_ms: i64,
    /// `None` while the turn still runs.
    pub ended_at_ms: Option<i64>,
    /// `finished`, `failed`, `stopped` or `open`.
    pub result: String,
    /// When the turn asked the person for an approval (ms), oldest first.
    pub asks: Vec<i64>,
}

/// The runs station: the turns of the last day.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct V2RunsSnapshot {
    pub runs: Vec<V2Run>,
}

/// How far back the runs station reads.
const RUNS_WINDOW_MS: i64 = 86_400_000;

impl Api {
    /// The runs station: the turns of every top-level coding thread that ran in the last day.
    pub fn v2_runs_snapshot(&self) -> R<V2RunsSnapshot> {
        self.runs_since(super::now_ms() - RUNS_WINDOW_MS)
    }

    /// [`Api::v2_runs_snapshot`] from `since` (ms). A turn a follow-up took over ends where the next one starts; an
    /// open turn on a thread at rest ends at the thread's last move, with the thread's own result.
    pub(crate) fn runs_since(&self, since: i64) -> R<V2RunsSnapshot> {
        let snap = self.sidebar_summary_snapshot();
        let threads: Vec<(i64, i64, String)> = snap
            .threads
            .iter()
            .filter(|t| super::coding_row(t) && t.updated_at >= since)
            .map(|t| (t.id, t.updated_at, t.status.clone()))
            .collect();
        let turns = self.reads(move |s| {
            threads
                .into_iter()
                .map(|(id, at, status)| Ok((id, at, status, s.turn_outcomes_since(id, since)?)))
                .collect::<sequence_core::store::Result<Vec<_>>>()
                .map_err(crate::e)
        })?;
        let mut runs = vec![];
        for (id, updated_at, status, turns) in turns {
            let status = ThreadStatus::parse(&status);
            let live = status.is_some_and(ThreadStatus::is_working);
            let next: Vec<Option<i64>> = turns
                .iter()
                .skip(1)
                .map(|t| Some(t.started_at))
                .chain([None])
                .collect();
            for (t, next) in turns.into_iter().zip(next) {
                let (ended_at_ms, result) = match (t.ended_at, next) {
                    (Some(at), _) => (Some(at), t.result),
                    (None, Some(at)) => (Some(at), "finished".into()),
                    (None, None) if live => (None, t.result),
                    (None, None) => (
                        Some(updated_at.max(t.started_at)),
                        match status {
                            Some(ThreadStatus::Failed) => "failed",
                            Some(ThreadStatus::Stopped) => "stopped",
                            _ => "finished",
                        }
                        .into(),
                    ),
                };
                runs.push(V2Run {
                    thread_id: id.to_string(),
                    started_at_ms: t.started_at,
                    ended_at_ms,
                    result,
                    asks: t.asks,
                });
            }
        }
        Ok(V2RunsSnapshot { runs })
    }

    /// The Fleet station: every linked computer, what it can run, what runs and queues there.
    pub fn v2_fleet_snapshot(&self) -> R<V2FleetSnapshot> {
        self.fleet_with(seq_clis::machine_capabilities)
    }

    /// The GitHub and PRs station: the open pull requests of the person's project folders, read through `gh` on
    /// `PATH`, which keeps its own sign-in.
    pub fn v2_github_snapshot(&self) -> R<V2GithubSnapshot> {
        self.github_with(std::ffi::OsString::from(seq_clis::app_path()))
    }

    /// Forgets what the PRs station keeps of repositories and `gh`'s sign-in, so its next read asks again: the
    /// person asked to refresh.
    pub fn v2_github_forget(&self) {
        gh_seen(|s| *s = GhSeen::default());
    }

    /// The Usage and cost station from `usage.db` (the usage set's accounts, as Settings shows them).
    pub fn v2_usage_snapshot(&self) -> R<V2UsageSnapshot> {
        let now = super::now_ms();
        self.usage_read(|accounts, usage| {
            let mut tally = UsageTally::new(now);
            for a in accounts {
                tally.enable(&a.provider, &a.id, &a.label);
            }
            if let Some(u) = usage {
                u.each_event(now - 90 * DAY_MS, |e| tally.add(e))
                    .map_err(crate::e)?;
            }
            Ok(tally.finish())
        })
    }

    /// The Memory and Docs station.
    pub fn v2_memory_snapshot(&self) -> R<V2MemorySnapshot> {
        self.reads(|s| {
            let notes = s.recall_in("", None, NOTES_MAX).map_err(crate::e)?;
            let docs = s
                .docs_list("recent", Some(DOCS_MAX))
                .map_err(|e| e.message)?;
            let mut scopes = std::collections::BTreeMap::<String, usize>::new();
            for n in &notes {
                *scopes.entry(n.scope.clone()).or_default() += 1;
            }
            Ok(V2MemorySnapshot {
                notes,
                by_scope: scopes.into_iter().collect(),
                docs,
            })
        })
    }

    /// [`Api::v2_fleet_snapshot`] with this computer's capabilities from `probe` (given the project folders) when
    /// the mesh has none.
    pub(crate) fn fleet_with(
        &self,
        probe: impl FnOnce(Vec<String>) -> seq_clis::MachineCapabilities,
    ) -> R<V2FleetSnapshot> {
        let snap = self.sidebar_summary_snapshot();
        let devices = self.devices_list()?.devices;
        let keys: Vec<String> = devices
            .iter()
            .filter(|d| !d.this)
            .map(|d| d.key.clone())
            .collect();
        let mesh = self.peers().ok().filter(|p| p.running()).and_then(|p| {
            p.with_quiet(|m| {
                let local = Some(m.local_capabilities()).filter(|c| c.is_advertised());
                let caps: HashMap<String, seq_clis::MachineCapabilities> = m
                    .peer_capabilities()
                    .into_iter()
                    .map(|(k, c)| (k.to_hex(), c))
                    .collect();
                let runs: HashMap<String, Vec<seq_peer::LiveRunPresence>> = keys
                    .iter()
                    .map(|k| (k.clone(), m.live_runs_of(k)))
                    .collect();
                Ok((local, caps, runs))
            })
            .ok()
        });
        let (local, mut caps, mut runs) = mesh.unwrap_or_default();
        let local = local.unwrap_or_else(|| {
            let mut repos: Vec<String> = snap
                .threads
                .iter()
                .filter_map(|t| t.project.clone())
                .collect();
            repos.sort();
            repos.dedup();
            probe(repos)
        });
        let mut machines: Vec<V2FleetMachine> = devices
            .iter()
            .map(|d| V2FleetMachine {
                key: d.key.clone(),
                name: d.name.clone(),
                this: d.this,
                online: d.online || d.this,
                transport: super::device_transport(d),
                form: d.form.clone(),
                seen_at: d.seen_at,
                capabilities: if d.this {
                    Some(local.clone())
                } else {
                    caps.remove(&d.key)
                },
                running: vec![],
                queued: 0,
            })
            .collect();
        let here = machines.iter().position(|m| m.this).unwrap_or(0);
        for t in &snap.threads {
            if t.archived
                || t.parent_id.is_some()
                || matches!(t.kind.as_str(), "member" | "handoff")
            {
                continue;
            }
            let summary = snap.summary_by_thread.get(&t.id);
            let at = summary
                .and_then(|r| r.host_device_id.as_deref())
                .and_then(|k| {
                    machines
                        .iter()
                        .position(|m| !m.key.is_empty() && m.key == k)
                })
                .unwrap_or(here);
            let Some(m) = machines.get_mut(at) else {
                continue;
            };
            if ThreadStatus::parse(&t.status) == Some(ThreadStatus::Queued) {
                m.queued += 1;
                continue;
            }
            let status = row_status(&t.status, summary, false);
            if matches!(
                status,
                V2ThreadStatus::Working | V2ThreadStatus::Waiting | V2ThreadStatus::NeedsYou
            ) {
                m.running.push(V2FleetRun {
                    thread_id: Some(t.id.to_string()),
                    title: t.title.clone(),
                    status,
                    pilot: None,
                });
            }
        }
        for m in machines.iter_mut().filter(|m| !m.this) {
            for r in runs.remove(&m.key).unwrap_or_default() {
                use seq_peer::RunPresenceStatus as P;
                let status = match r.status {
                    P::Working => V2ThreadStatus::Working,
                    P::NeedsYou => V2ThreadStatus::NeedsYou,
                    P::Failed | P::Idle => continue,
                };
                m.running.push(V2FleetRun {
                    thread_id: None,
                    title: r
                        .step
                        .clone()
                        .filter(|s| !s.trim().is_empty())
                        .unwrap_or_else(|| r.pilot_id.clone()),
                    status,
                    pilot: Some(r.pilot_id),
                });
            }
        }
        Ok(V2FleetSnapshot {
            online: machines.iter().filter(|m| m.online).count(),
            machines,
        })
    }

    /// [`Api::v2_github_snapshot`] with `gh` looked up on `path`.
    pub(crate) fn github_with(&self, path: OsString) -> R<V2GithubSnapshot> {
        let (folders, carriers, gh_off) = self.reads(|s| {
            let mut threads = s.threads().map_err(crate::e)?;
            threads.sort_by_key(|t| std::cmp::Reverse(t.updated_at));
            let mut folders: Vec<String> = vec![];
            for t in threads.iter().filter(|t| !t.archived) {
                let Some(p) = t.project.as_deref().filter(|p| !p.trim().is_empty()) else {
                    continue;
                };
                if !folders.iter().any(|f| f == p) && std::path::Path::new(p).is_dir() {
                    folders.push(p.to_string());
                }
            }

            let mut carriers: HashMap<String, i64> = HashMap::new();
            for tid in s.pr_threads_open().unwrap_or_default() {
                if let Some(url) = s.session_pr(tid).ok().flatten() {
                    carriers.entry(url).or_insert(tid);
                }
            }
            Ok::<_, String>((folders, carriers, sequence_core::settings::hosts_off(s)))
        })?;
        // Resolve subfolders off the store's reader and apply the cap to unique repositories only.
        let folders = off_ui(move || {
            let mut repos = Vec::new();
            for folder in folders {
                let Some(path) = repo_root(&folder) else {
                    continue;
                };
                if !repos.contains(&path) {
                    repos.push(path);
                }
                if repos.len() == GH_FOLDERS_MAX {
                    break;
                }
            }
            repos
        })?;
        let asked = folders.len();
        let read = off_ui(move || {
            let mut prs: Vec<V2GithubPr> = vec![];
            let mut notes = vec![];
            for f in folders {
                let repo = std::path::Path::new(&f);
                let listed = sequence_core::worktree::pr_list_signed(repo, &path, &gh_off, |bin| {
                    let key = (f.clone(), bin.to_path_buf(), path.clone());
                    if gh_seen(|s| s.signed_in.contains_key(&key)) {
                        return Ok(true);
                    }
                    let ok = sequence_core::worktree::gh_signed_in(bin, repo, &path)?;
                    if ok {
                        gh_seen(|s| s.signed_in.insert(key, Instant::now()));
                    }
                    Ok(ok)
                });
                if listed.is_err() {
                    gh_seen(|s| s.signed_in.retain(|(repo, _, _), _| *repo != f));
                }
                match listed {
                    Ok(list) => {
                        for p in list {
                            if prs.iter().any(|x| x.url == p.url) {
                                continue;
                            }
                            prs.push(V2GithubPr {
                                repo: super::parse_pr_repo(&p.url).unwrap_or_default(),
                                thread_id: carriers.get(&p.url).map(i64::to_string),
                                number: p.number,
                                title: p.title,
                                url: p.url,
                                author: p.author,
                                state: p.state,
                                head: p.head,
                                base: p.base,
                                additions: p.additions,
                                deletions: p.deletions,
                                checks_total: p.checks.0,
                                checks_failed: p.checks.1,
                                checks_pending: p.checks.2,
                                failing: p
                                    .check_rows
                                    .iter()
                                    .filter(|c| c.state == "fail")
                                    .map(|c| c.name.clone())
                                    .collect(),
                                review: p.review,
                                mergeable: p.mergeable,
                                updated_at: p.updated_at,
                            });
                        }
                    }
                    Err(error) => {
                        let stop = error == "gh is not installed";
                        notes.push(V2GithubNote { folder: f, error });
                        if stop {
                            break;
                        }
                    }
                }
            }
            prs.sort_by(|a, b| b.updated_at.cmp(&a.updated_at));
            (prs, notes)
        })?;
        Ok(V2GithubSnapshot {
            prs: read.0,
            notes: read.1,
            folders: asked,
        })
    }
}

const DAY_MS: i64 = 86_400_000;

impl V2UsageSnapshot {
    /// One cutoff for the chart, totals and provider shares, even if a device clock runs ahead.
    pub fn from_events(events: Vec<seq_usage::UsageEvent>, now: i64) -> Self {
        let mut tally = UsageTally::new(now);
        for e in &events {
            tally.enable(&e.provider, &e.account_id, &e.account_id);
            tally.add(seq_usage::EventRef {
                ts: e.ts,
                provider: &e.provider,
                account_id: &e.account_id,
                model: &e.model,
                tokens: e.tokens(),
                cost_usd: e.cost_usd,
            });
        }
        tally.finish()
    }
}

/// A [`V2UsageSnapshot`] taken a row at a time, in the rows' order: the rows need not be held.
struct UsageTally {
    accounts: Vec<AccountUsage>,
    start: i64,
    now: i64,
    daily: Vec<u64>,
    daily_models: Vec<BTreeMap<String, u64>>,
    periods: [seq_usage::CostTally; 3],
}

impl UsageTally {
    fn new(now: i64) -> Self {
        UsageTally {
            accounts: Vec::new(),
            start: now - 90 * DAY_MS,
            now,
            daily: vec![0; 90],
            daily_models: vec![BTreeMap::new(); 90],
            periods: [7, 30, 90].map(|days| seq_usage::CostTally::new(now - days * DAY_MS)),
        }
    }

    fn enable(&mut self, provider: &str, id: &str, label: &str) {
        if !self
            .accounts
            .iter()
            .any(|a| a.account_id == id && a.provider == provider)
        {
            self.accounts.push(AccountUsage {
                provider: provider.into(),
                account_id: id.into(),
                account_label: label.into(),
                ..Default::default()
            });
        }
    }

    fn add(&mut self, e: seq_usage::EventRef<'_>) {
        let seq_usage::EventRef {
            ts,
            provider,
            account_id,
            model,
            tokens,
            cost_usd,
        } = e;
        // Only accounts still enabled on this computer contribute to any total.
        let Some(account) = self
            .accounts
            .iter_mut()
            .find(|a| a.account_id == account_id && a.provider == provider)
        else {
            return;
        };
        if !(self.start..=self.now).contains(&ts) {
            return;
        }
        let day = ((ts - self.start) / DAY_MS).min(89) as usize;
        self.daily[day] += tokens;
        if tokens > 0 {
            let name = model.trim();
            let name = if name.is_empty() { "Unspecified" } else { name };
            match self.daily_models[day].get_mut(name) {
                Some(n) => *n += tokens,
                None => {
                    self.daily_models[day].insert(name.to_owned(), tokens);
                }
            }
        }
        if ts >= self.now - DAY_MS {
            account.d1.add(tokens, cost_usd);
        }
        for (period, share) in
            self.periods
                .iter_mut()
                .zip([&mut account.d7, &mut account.d30, &mut account.d90])
        {
            if ts >= period.since() {
                period.add(provider, model, tokens, cost_usd);
                share.add(tokens, cost_usd);
            }
        }
    }

    fn finish(self) -> V2UsageSnapshot {
        let [d7, d30, d90] = self.periods.map(seq_usage::CostTally::finish);
        V2UsageSnapshot {
            d7,
            d30,
            d90,
            daily: self.daily,
            daily_models: self.daily_models,
            accounts: self.accounts,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use sequence_core::approval::{ApprovalHub, Mode};
    use sequence_core::store::Store;
    use sequence_core::sync::Mutex;
    #[cfg(unix)]
    use std::path::Path;
    use std::path::PathBuf;
    use std::sync::Arc;

    fn test_api() -> Api {
        let (hub, _asks) = ApprovalHub::new(Mode::Auto);
        Api {
            store: Arc::new(Mutex::new(Store::memory_db().unwrap())),
            trace_db_path: None,
            hub,
            socket: PathBuf::new(),
            runs: Arc::default(),
            events: Arc::new(crate::NoEvents),
            live: Default::default(),
        }
    }

    fn init_repo(dir: &std::path::Path) {
        let mut git = std::process::Command::new("git");
        sequence_core::process::hide_console(&mut git);
        assert!(git
            .args(["init", "-q"])
            .arg(dir)
            .status()
            .unwrap()
            .success());
    }
    fn scratch(tag: &str) -> PathBuf {
        let p = std::env::temp_dir().join(format!("v2-stations-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&p);
        std::fs::create_dir_all(&p).unwrap();
        p
    }

    fn caps() -> seq_clis::MachineCapabilities {
        seq_clis::MachineCapabilities::from_parts(["claude", "codex"], ["claude"], ["nova"], 8_192)
    }

    #[test]
    fn fleet_lists_this_computer_with_what_runs_and_queues_there() {
        let api = test_api();
        let (run, wait) = {
            let s = api.store.lock().unwrap();
            let run = s
                .create_thread_as("Build the fleet", "claude", None, "chat", Some("/w/nova"))
                .unwrap();
            s.set_status(run, "running").unwrap();
            let wait = s
                .create_thread_as("Answer me", "codex", None, "chat", Some("/w/nova"))
                .unwrap();
            s.set_status(wait, "waiting").unwrap();
            let q = s
                .create_thread_as("Later", "codex", None, "chat", Some("/w/nova"))
                .unwrap();
            s.set_status(q, "queued").unwrap();
            let done = s
                .create_thread_as("Old", "codex", None, "chat", Some("/w/nova"))
                .unwrap();
            s.set_status(done, "done").unwrap();
            (run, wait)
        };
        let snap = api.fleet_with(|_| caps()).unwrap();
        assert_eq!(snap.machines.len(), 1, "no mesh: this computer alone");
        assert_eq!(snap.online, 1);
        let me = &snap.machines[0];
        assert!(me.this && me.online);
        assert_eq!(me.transport, "local");
        assert_eq!(
            me.capabilities
                .as_ref()
                .map(|c| c.installed_providers.clone()),
            Some(vec!["claude".into(), "codex".into()])
        );
        let ids: Vec<Option<String>> = me.running.iter().map(|r| r.thread_id.clone()).collect();
        assert!(
            ids.contains(&Some(run.to_string())) && ids.contains(&Some(wait.to_string())),
            "{:?}",
            me.running
        );
        assert_eq!(
            me.running.len(),
            2,
            "done is not running, queued is the queue: {:?}",
            me.running
        );
        assert_eq!(me.queued, 1);
    }

    /// Control's timeline: every coding thread's turns since a moment, with the moments they asked the person. A turn
    /// the store left open on a thread at rest ends when the thread last moved; one a follow-up took over ends where
    /// the next begins; a thread untouched since then is not read.
    #[test]
    fn runs_station_reads_each_threads_turns_since_a_moment() {
        let api = test_api();
        let (failed, live, rest, steered) = {
            let s = api.store.lock().unwrap();
            let thread = |title: &str| {
                s.create_thread_as(title, "claude", None, "chat", Some("/w/nova"))
                    .unwrap()
            };
            let failed = thread("Failed");
            s.add_message(failed, "user", "text", "go").unwrap();
            s.add_message(failed, "agent", "error", "bad").unwrap();
            let live = thread("Live");
            s.add_message(live, "user", "text", "go").unwrap();
            s.add_message(live, "agent", "approval", "{\"id\":\"q\"}")
                .unwrap();
            s.set_status(live, "running").unwrap();
            let rest = thread("Rest");
            s.add_message(rest, "user", "text", "go").unwrap();
            s.set_status(rest, "done").unwrap();
            let steered = thread("Steered");
            s.add_message(steered, "user", "text", "go").unwrap();
            s.add_message(steered, "user", "text", "and this").unwrap();
            s.add_message(steered, "agent", "done", "{}").unwrap();
            (failed, live, rest, steered)
        };
        let snap = api.runs_since(0).unwrap();
        let runs = |id: i64| -> Vec<&V2Run> {
            snap.runs
                .iter()
                .filter(|r| r.thread_id == id.to_string())
                .collect()
        };
        assert_eq!(runs(failed)[0].result, "failed");
        assert!(runs(failed)[0].ended_at_ms.is_some());
        assert_eq!(runs(live)[0].result, "open");
        assert_eq!(runs(live)[0].ended_at_ms, None);
        assert_eq!(runs(live)[0].asks.len(), 1);
        assert_eq!(runs(rest)[0].result, "finished");
        assert!(runs(rest)[0].ended_at_ms.is_some());
        let steps = runs(steered);
        assert_eq!(steps.len(), 2);
        assert_eq!(steps[0].ended_at_ms, Some(steps[1].started_at_ms));
        assert_eq!(steps[1].result, "finished");
        assert!(api.runs_since(i64::MAX).unwrap().runs.is_empty());
    }

    #[test]
    fn usage_station_prices_known_models_and_leaves_the_unknown_unpriced() {
        let now = 1_800_000_000_000;
        let ev = |provider: &str, model: &str, days_ago: i64, usd: Option<f64>| {
            let mut e = seq_usage::RunUsage {
                provider: provider.into(),
                account_id: "a".into(),
                session_id: format!("s{days_ago}"),
                project: String::new(),
                model: model.into(),
                ts: now - days_ago * DAY_MS,
                input: 100,
                output: 0,
                cache_write: 0,
                cache_read: 0,
                reasoning: 0,
                request_id: None,
                task_class: seq_usage::RunClass::ChatTurn,
            }
            .into_event();
            e.cost_usd = usd;
            e
        };
        let evs = [
            ev("claude", "claude-sonnet-4-5", 1, Some(2.0)),
            ev("codex", "mystery", 3, None),
            ev("claude", "claude-sonnet-4-5", 20, Some(5.0)),
            ev("claude", "claude-sonnet-4-5", 60, Some(10.0)),
        ];
        let snap = V2UsageSnapshot::from_events(evs.into(), now);
        let wire = serde_json::to_value(&snap).unwrap();
        assert_eq!(wire["daily_models"][89]["claude-sonnet-4-5"], 100);
        assert_eq!(wire["daily_models"][87]["mystery"], 100);
        assert_eq!(snap.daily.len(), 90);
        assert_eq!(snap.daily[83..].iter().sum::<u64>(), snap.d7.tokens);
        assert_eq!(snap.daily[60..].iter().sum::<u64>(), snap.d30.tokens);
        assert_eq!(snap.daily.iter().sum::<u64>(), snap.d90.tokens);
        assert_eq!(
            (snap.d7.tokens, snap.d7.usd, snap.d7.unpriced_rows),
            (200, Some(2.0), 1)
        );
        assert_eq!(snap.d7.unpriced_models, ["mystery"]);
        assert_eq!((snap.d30.tokens, snap.d30.usd), (300, Some(7.0)));
        assert_eq!((snap.d90.tokens, snap.d90.usd), (400, Some(17.0)));
        assert!(snap.d90.since < snap.d30.since && snap.d30.since < snap.d7.since);
        let none = V2UsageSnapshot::from_events(vec![ev("codex", "mystery", 1, None)], now);
        assert_eq!(none.d7.usd, None, "nothing priced is never $0");
    }

    #[test]
    fn usage_station_keeps_accounts_separate_across_rolling_ranges() {
        let now = 1_800_000_000_000;
        let row = |id: &str, age: i64, input, usd| {
            let mut e = seq_usage::RunUsage {
                provider: "claude".into(),
                account_id: id.into(),
                session_id: format!("{id}-{age}"),
                project: String::new(),
                model: "shared".into(),
                ts: now - age,
                input,
                output: 0,
                cache_write: 0,
                cache_read: 0,
                reasoning: 0,
                request_id: None,
                task_class: seq_usage::RunClass::ChatTurn,
            }
            .into_event();
            e.cost_usd = usd;
            e
        };
        let snap = V2UsageSnapshot::from_events(
            vec![
                row("a", DAY_MS, 10, Some(0.0)),
                row("b", 0, 20, None),
                row("a", 7 * DAY_MS, 30, None),
                row("b", 30 * DAY_MS, 40, Some(2.0)),
                row("a", 90 * DAY_MS, 50, Some(3.0)),
                row("b", 90 * DAY_MS + 1, 100, Some(9.0)),
                row("a", -1, 100, Some(9.0)),
            ],
            now,
        );
        assert_eq!(snap.daily_models[89]["shared"], 30);
        assert_eq!(snap.d90.providers[0].tokens, 150);
        assert_eq!(snap.d90.usd, Some(5.0));
        let wire = serde_json::to_value(snap).unwrap();
        let accounts = &wire["accounts"];
        assert_eq!(accounts.as_array().map(Vec::len), Some(2));
        let account = |id: &str| {
            accounts
                .as_array()
                .unwrap()
                .iter()
                .find(|a| a["account_id"] == id)
                .unwrap()
        };
        let (a, b) = (account("a"), account("b"));
        assert_eq!(a["d1"]["tokens"], 10);
        assert_eq!(a["d1"]["usd"], 0.0);
        assert_eq!(b["d1"]["tokens"], 20);
        assert_eq!(b["d1"]["usd"], serde_json::Value::Null);
        assert_eq!(a["d7"]["tokens"], 40);
        assert_eq!(a["d7"]["unpriced_tokens"], 30);
        assert_eq!(b["d7"]["tokens"], 20);
        assert_eq!(a["d30"]["tokens"], 40);
        assert_eq!(b["d30"]["tokens"], 60);
        assert_eq!(b["d30"]["usd"], 2.0);
        assert_eq!(b["d30"]["unpriced_tokens"], 20);
        assert_eq!(a["d90"]["tokens"], 90);
        assert_eq!(b["d90"]["tokens"], 60);
    }

    #[test]
    fn memory_station_reads_notes_by_scope_and_docs() {
        let api = test_api();
        {
            let s = api.store.lock().unwrap();
            s.remember("global", "tone", "Short sentences.", "person")
                .unwrap();
            s.remember("global", "ship", "Ship on Fridays.", "person")
                .unwrap();
            s.remember("project:/w/nova", "build", "Use nextest.", "claude")
                .unwrap();
            let tid = s
                .create_thread_as("Write the plan", "claude", None, "chat", Some("/w/nova"))
                .unwrap();
            s.add_artifact(
                tid,
                "plan",
                "Launch plan",
                "",
                "doc",
                "markdown",
                "# Launch\nGo.",
            )
            .unwrap();
        }
        let snap = api.v2_memory_snapshot().unwrap();
        assert_eq!(snap.notes.len(), 3);
        assert_eq!(
            snap.by_scope,
            vec![
                ("global".to_string(), 2),
                ("project:/w/nova".to_string(), 1)
            ]
        );
        assert_eq!(snap.docs.len(), 1);
        assert_eq!(snap.docs[0].title, "Launch plan");
    }

    /// `gh` is the repo's fake (`tests/fixtures/fake-bins/fake-gh`) under the name `gh`, alone on the path.
    #[cfg(unix)]
    fn fake_gh_path(dir: &Path) -> OsString {
        let bin = dir.join("bin");
        std::fs::create_dir_all(&bin).unwrap();
        let fake =
            Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/fixtures/fake-bins/fake-gh");
        std::os::unix::fs::symlink(fake.canonicalize().unwrap(), bin.join("gh")).unwrap();
        std::env::join_paths([bin, "/usr/bin".into(), "/bin".into()]).unwrap()
    }

    #[cfg(unix)]
    #[test]
    fn github_station_lists_open_prs_across_projects_with_checks_and_review() {
        let dir = scratch("gh");
        let path = fake_gh_path(&dir);
        let nova = dir.join("nova");
        let site = dir.join("site");
        let quiet = dir.join("quiet");
        for (folder, auth) in [(&nova, "ok"), (&site, "ok"), (&quiet, "none")] {
            init_repo(folder);
            std::fs::create_dir_all(folder.join(".fake-gh")).unwrap();
            std::fs::write(folder.join(".fake-gh/auth"), auth).unwrap();
        }
        std::fs::write(
            nova.join(".fake-gh/pr-list.json"),
            r#"[{"number":41,"additions":43,"deletions":0,"title":"Fleet station","url":"https://github.com/acme/nova/pull/41","state":"OPEN","isDraft":false,
                "mergeable":"MERGEABLE","updatedAt":"2026-12-10T09:00:00Z","author":{"login":"max"},"headRefName":"f","baseRefName":"main",
                "reviewDecision":"APPROVED","statusCheckRollup":[{"name":"rust","status":"COMPLETED","conclusion":"SUCCESS"},
                {"name":"lint","status":"COMPLETED","conclusion":"FAILURE"},{"name":"macos","status":"IN_PROGRESS","conclusion":""}]},
               {"number":40,"title":"Draft idea","url":"https://github.com/acme/nova/pull/40","state":"OPEN","isDraft":true,
                "updatedAt":"2026-12-01T09:00:00Z","author":{"login":"bot"},"reviewDecision":"","statusCheckRollup":[]}]"#,
        )
        .unwrap();
        std::fs::write(
            site.join(".fake-gh/pr-list.json"),
            r#"[{"number":7,"title":"New hero","url":"https://github.com/acme/site/pull/7","state":"OPEN","isDraft":false,
                "updatedAt":"2026-12-11T09:00:00Z","author":{"login":"max"},"reviewDecision":"CHANGES_REQUESTED","statusCheckRollup":[]}]"#,
        )
        .unwrap();
        let api = test_api();
        let carrier = {
            let s = api.store.lock().unwrap();
            let mut carrier = 0;
            let plain = dir.join("Agent Work");
            let child = nova.join("src");
            std::fs::create_dir_all(&plain).unwrap();
            std::fs::create_dir_all(&child).unwrap();
            for f in [&nova, &site, &quiet, &plain, &child] {
                let tid = s
                    .create_thread_as("Work", "claude", None, "chat", Some(&f.to_string_lossy()))
                    .unwrap();
                if f == &nova {
                    s.set_session_pr(tid, "https://github.com/acme/nova/pull/41")
                        .unwrap();
                    carrier = tid;
                }
            }
            // A second thread in the same folder asks it once.
            s.create_thread_as(
                "Again",
                "claude",
                None,
                "chat",
                Some(&nova.to_string_lossy()),
            )
            .unwrap();
            carrier
        };
        let snap = api.github_with(path).unwrap();
        assert_eq!(snap.folders, 3);
        let rows: Vec<(&str, u64)> = snap
            .prs
            .iter()
            .map(|p| (p.repo.as_str(), p.number))
            .collect();
        assert_eq!(
            rows,
            [("acme/site", 7), ("acme/nova", 41), ("acme/nova", 40)],
            "newest change first, one row per URL"
        );
        let p41 = &snap.prs[1];
        assert_eq!((p41.additions, p41.deletions), (Some(43), Some(0)));
        assert_eq!((snap.prs[0].additions, snap.prs[0].deletions), (None, None));
        assert_eq!(
            (p41.checks_total, p41.checks_failed, p41.checks_pending),
            (3, 1, 1)
        );
        assert_eq!(p41.failing, ["lint"], "the failing check by name");
        assert!(snap.prs[0].failing.is_empty());
        assert_eq!(
            (p41.review.as_str(), p41.author.as_str(), p41.state.as_str()),
            ("APPROVED", "max", "open")
        );
        assert_eq!(p41.thread_id, Some(carrier.to_string()));
        assert_eq!(snap.prs[2].state, "draft");
        assert_eq!(snap.prs[0].review, "CHANGES_REQUESTED");
        assert_eq!(snap.notes.len(), 1, "{:?}", snap.notes);
        assert_eq!(snap.notes[0].error, "gh is not signed in");
        assert!(snap.notes[0].folder.ends_with("quiet"));
    }

    /// The Usage station read through the run engine's held connections: an account and rows other connections write
    /// after the first read show on the next, and the totals equal the rows' own sum to the bit.
    #[test]
    fn usage_station_through_the_engine_sees_later_writes_exactly() {
        let dir = scratch("usage-live");
        let data = dir.join("data");
        std::fs::create_dir_all(&data).unwrap();
        let store = Arc::new(Mutex::new(Store::memory_db().unwrap()));
        let (hub, _asks) = ApprovalHub::new(Mode::Auto);
        let live = crate::live::Live::new_in(
            store.clone(),
            hub.clone(),
            Arc::new(sequence_core::runs::RunRegistry::default()),
            dir.join("approvals.sock"),
            dir.join("seqd"),
            Arc::new(crate::NoEvents),
            data.clone(),
            dir.join("home"),
            Box::new(Vec::new),
        );
        let api = Api {
            store,
            live: Default::default(),
            ..test_api()
        };
        assert!(api.live.set(live).is_ok());
        let now = super::super::now_ms();
        let usage = seq_usage::Usage::open(data.join("usage.db"), jiff::tz::TimeZone::UTC).unwrap();
        let mut costs = vec![];
        let mut add = |account: &str, i: i64, usd: f64| {
            let mut e = seq_usage::RunUsage {
                provider: "claude".into(),
                account_id: account.into(),
                session_id: format!("s{i}"),
                project: "p".into(),
                model: "claude-sonnet-4-5".into(),
                ts: now - 3_600_000 + i,
                input: 100 + i as u64,
                output: 0,
                cache_write: 0,
                cache_read: 0,
                reasoning: 0,
                request_id: None,
                task_class: seq_usage::RunClass::ChatTurn,
            }
            .into_event();
            e.cost_usd = Some(usd);
            assert!(usage.insert(&e).unwrap());
            costs.push(usd);
        };
        let accounts = |label: &str| {
            seq_accounts::Accounts::open(&data, dir.join("home"))
                .unwrap()
                .add("claude", label, None, false)
                .unwrap()
                .id
        };
        let work = accounts("Work");
        for (i, usd) in [0.1, 0.2, 0.7].into_iter().enumerate() {
            add(&work, i as i64, usd);
        }
        let first = api.v2_usage_snapshot().unwrap();
        assert_eq!(first.d90.tokens, 100 + 101 + 102);
        let team = accounts("Team");
        for (i, usd) in [0.3, 1e-9].into_iter().enumerate() {
            add(&team, 10 + i as i64, usd);
        }
        let second = api.v2_usage_snapshot().unwrap();
        assert_eq!(
            second.d90.tokens,
            303 + 110 + 111,
            "the later account and rows"
        );
        let sum = costs.iter().fold(0.0, |a, c| a + c);
        assert_eq!(second.d90.usd.map(f64::to_bits), Some(sum.to_bits()));
        let wire = serde_json::to_value(second).unwrap();
        let rows = wire["accounts"]
            .as_array()
            .expect("local account breakdown");
        assert_eq!(rows.len(), 2);
        for (id, label, tokens) in [(&work, "Work", 303), (&team, "Team", 221)] {
            let row = rows.iter().find(|a| a["account_id"] == *id).unwrap();
            assert_eq!(row["provider"], "claude");
            assert_eq!(row["account_label"], label);
            assert_eq!(row["d7"]["tokens"], tokens);
        }
        let db = seq_accounts::Accounts::open(&data, dir.join("home")).unwrap();
        assert!(db.remove(&team).unwrap());
        let remaining = api.v2_usage_snapshot().unwrap();
        assert_eq!(remaining.d90.tokens, 303);
        let wire = serde_json::to_value(remaining).unwrap();
        assert_eq!(wire["accounts"].as_array().unwrap().len(), 1);
        assert_eq!(wire["accounts"][0]["account_id"], work);

        let replacement = accounts("Team");
        let after = api.v2_usage_snapshot().unwrap();
        assert_eq!(after.d90.tokens, 303, "a new login inherited removed usage");
        assert_eq!(after.d90.usd, first.d90.usd);
        let fresh = after
            .accounts
            .iter()
            .find(|a| a.account_id == replacement)
            .unwrap();
        assert_eq!(fresh.d90, AccountPeriod::default());
        assert_ne!(replacement, team);

        std::fs::write(
            data.join("ui-settings.json"),
            r#"{"providers.off":"claude"}"#,
        )
        .unwrap();
        let off = api.v2_usage_snapshot().unwrap();
        assert_eq!(off.d90.tokens, 0);
        assert_eq!(
            serde_json::to_value(off).unwrap()["accounts"],
            serde_json::json!([])
        );
    }

    /// A folder's repository is resolved once a minute, not by a `git` start on every read of the station; a refresh
    /// asks again.
    #[test]
    fn github_station_keeps_a_folders_repository_until_refresh() {
        let dir = scratch("gh-roots");
        let repo = dir.join("repo");
        init_repo(&repo);
        let api = test_api();
        api.store
            .lock()
            .unwrap()
            .create_thread_as(
                "Work",
                "claude",
                None,
                "chat",
                Some(&repo.to_string_lossy()),
            )
            .unwrap();
        let empty = dir.join("empty-bin");
        std::fs::create_dir_all(&empty).unwrap();
        let read = || {
            api.github_with(empty.clone().into_os_string())
                .unwrap()
                .folders
        };
        assert_eq!(read(), 1);
        std::fs::remove_dir_all(repo.join(".git")).unwrap();
        assert_eq!(read(), 1, "kept, not asked of git again");
        api.v2_github_forget();
        assert_eq!(read(), 0, "a refresh asks again");
    }

    /// `gh auth status` runs once a minute per repository, not on every read. A list that fails forgets the answer, so
    /// a sign-out shows on the next read; a refresh asks again.
    #[cfg(unix)]
    #[test]
    fn github_station_asks_gh_auth_status_once_not_every_read() {
        use std::os::unix::fs::PermissionsExt;
        let dir = scratch("gh-auth");
        let fake = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../tests/fixtures/fake-bins/fake-gh")
            .canonicalize()
            .unwrap();
        let bin = dir.join("bin");
        std::fs::create_dir_all(&bin).unwrap();
        let log = dir.join("calls.log");
        let gh = bin.join("gh");
        std::fs::write(
            &gh,
            format!(
                "#!/bin/sh\necho \"$1 $2\" >> '{}'\nexec '{}' \"$@\"\n",
                log.display(),
                fake.display()
            ),
        )
        .unwrap();
        std::fs::set_permissions(&gh, std::fs::Permissions::from_mode(0o755)).unwrap();
        let path = std::env::join_paths([bin, "/usr/bin".into(), "/bin".into()]).unwrap();
        let repo = dir.join("repo");
        init_repo(&repo);
        std::fs::create_dir_all(repo.join(".fake-gh")).unwrap();
        std::fs::write(repo.join(".fake-gh/auth"), "ok").unwrap();
        std::fs::write(repo.join(".fake-gh/pr-list.json"), "[]").unwrap();
        let api = test_api();
        api.store
            .lock()
            .unwrap()
            .create_thread_as(
                "Work",
                "claude",
                None,
                "chat",
                Some(&repo.to_string_lossy()),
            )
            .unwrap();
        let calls = |what: &str| {
            std::fs::read_to_string(&log)
                .unwrap_or_default()
                .lines()
                .filter(|l| *l == what)
                .count()
        };
        for _ in 0..3 {
            assert!(api.github_with(path.clone()).unwrap().notes.is_empty());
        }
        assert_eq!((calls("auth status"), calls("pr list")), (1, 3));

        // Signed out since: the list fails, and the next read asks gh again and says so.
        std::fs::write(repo.join(".fake-gh/auth"), "none").unwrap();
        std::fs::remove_file(repo.join(".fake-gh/pr-list.json")).unwrap();
        assert_eq!(api.github_with(path.clone()).unwrap().notes.len(), 1);
        let snap = api.github_with(path.clone()).unwrap();
        assert_eq!(snap.notes[0].error, "gh is not signed in");
        assert_eq!(calls("auth status"), 2);

        // Signed in again: a failure is never kept, so it shows on the next read.
        std::fs::write(repo.join(".fake-gh/auth"), "ok").unwrap();
        std::fs::write(repo.join(".fake-gh/pr-list.json"), "[]").unwrap();
        assert!(api.github_with(path.clone()).unwrap().notes.is_empty());
        assert_eq!(calls("auth status"), 3);
        api.v2_github_forget();
        assert!(api.github_with(path).unwrap().notes.is_empty());
        assert_eq!(calls("auth status"), 4, "a refresh asks again");
    }

    #[test]
    fn github_station_without_gh_says_so_and_lists_nothing() {
        let dir = scratch("nogh");
        init_repo(&dir);
        let api = test_api();
        api.store
            .lock()
            .unwrap()
            .create_thread_as("Work", "claude", None, "chat", Some(&dir.to_string_lossy()))
            .unwrap();
        let nested = dir.join("nested");
        std::fs::create_dir_all(&nested).unwrap();
        for project in [nested, scratch("not-a-repository")] {
            api.store
                .lock()
                .unwrap()
                .create_thread_as(
                    "Other",
                    "claude",
                    None,
                    "chat",
                    Some(&project.to_string_lossy()),
                )
                .unwrap();
        }
        let empty = dir.join("empty-bin");
        std::fs::create_dir_all(&empty).unwrap();
        let snap = api.github_with(empty.into_os_string()).unwrap();
        assert_eq!(snap.folders, 1);
        assert!(snap.prs.is_empty());
        assert_eq!(snap.notes.len(), 1);
        assert_eq!(snap.notes[0].error, "gh is not installed");
    }
}
