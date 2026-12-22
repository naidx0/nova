//! The app's commands that belong to no screen module of their own: threads and chats, projects, the models, artifacts
//! and rules lists, memory, approvals and Stop, the agent browser's settings, failover, worktrees, automations, and a
//! chat turn (`run_agent`). Moved from the Tauri shell's lib.rs; the shell keeps one wrapper each (cmd.rs).
use crate::{
    blocking, browser, dm, e, live, live_of, project_key, routines, start_automation_turn,
    worktree_call, Api, Emit, Turn, NO_PROJECT, R,
};
use seq_clis::detect;
use sequence_core::approval::{Decision, Mode};
use sequence_core::detect::DetectedCli;
use sequence_core::Store;

/// The Git repositories a git automation can watch: the work tree each project sits in (its top level), then every
/// repository a workspace links that is a folder on this computer; once each, in that order.
pub fn automation_repos_for_store(store: &Store) -> R<Vec<String>> {
    let mut dirs: Vec<String> = store
        .projects()
        .map_err(e)?
        .into_iter()
        .map(|p| p.path)
        .collect();
    for w in crate::workspaces::list_in(store, None).unwrap_or_default() {
        dirs.extend(w.repos);
    }
    let mut out: Vec<String> = Vec::new();
    for dir in dirs {
        let dir = std::path::Path::new(&dir);
        let top = dir.ancestors().find(|a| a.join(".git").exists());
        if let Some(top) = top.filter(|_| dir.is_dir()) {
            let top = top.to_string_lossy().into_owned();
            if !out.contains(&top) {
                out.push(top);
            }
        }
    }
    Ok(out)
}

impl Api {
    pub fn idle_compact_status(
        &self,
        thread_id: i64,
    ) -> R<sequence_core::compact::IdleCompactStatus> {
        self.reads(|s| {
            s.idle_compact_status(
                thread_id,
                crate::dream::IDLE_BUDGET,
                crate::dream::idle_percent(),
            )
            .map_err(e)
        })
    }

    pub fn memory_recheck(&self, project_dir: &str) -> R<sequence_core::memlayers::MemoryRecheck> {
        self.reads(|s| s.memory_recheck("me", project_dir))
    }

    pub fn detect_agents() -> Vec<DetectedCli> {
        use sequence_core::sync::Mutex;
        use std::sync::OnceLock;
        use std::time::{Duration, Instant};
        type Cache = Option<(Option<std::ffi::OsString>, Instant, Vec<DetectedCli>)>;
        static DETECT_CACHE: OnceLock<Mutex<Cache>> = OnceLock::new();
        let path_env = std::env::var_os("PATH");
        let cache = DETECT_CACHE.get_or_init(|| Mutex::new(None));
        if let Ok(guard) = cache.lock() {
            if let Some((ref p, at, ref rows)) = *guard {
                if *p == path_env && at.elapsed() < Duration::from_secs(5) {
                    return rows.clone();
                }
            }
        }
        let rows = detect();
        if let Ok(mut guard) = cache.lock() {
            *guard = Some((path_env, Instant::now(), rows.clone()));
        }
        rows
    }

    /// Each installed CLI's version, the minimum Sequence supports, and its own update command.
    pub fn cli_versions() -> Vec<seq_clis::CliVersion> {
        cli_version_rows(&detect(), seq_clis::VERSION_TIMEOUT)
    }

    pub fn user_name() -> String {
        std::env::var("USERNAME")
            .or_else(|_| std::env::var("USER"))
            .unwrap_or_else(|_| "User".into())
    }

    pub fn automation_scheduler_status() -> serde_json::Value {
        routines::automation_host_status()
    }

    pub fn automation_runs(
        &self,
        project: Option<String>,
        automation_id: Option<String>,
    ) -> R<Vec<sequence_core::scheduler::AutomationRun>> {
        let project = project.filter(|p| !p.trim().is_empty()).unwrap_or_else(|| {
            std::env::current_dir()
                .map(|p| p.to_string_lossy().into_owned())
                .unwrap_or_default()
        });
        self.reads(move |s| {
            s.automation_runs(&project, automation_id.as_deref(), 200)
                .map_err(e)
        })
    }

    /// What the git trigger's Repo picker lists ([`automation_repos_for_store`]).
    pub fn automation_repos(&self) -> R<Vec<String>> {
        self.reads(automation_repos_for_store)
    }

    pub fn automation_run_now(
        &self,
        id: String,
        project: Option<String>,
    ) -> R<sequence_core::scheduler::AutomationRun> {
        if !routines::automation_host_active() {
            return Err(routines::automation_host_status()["error"]
                .as_str()
                .unwrap_or("The native automation scheduler is unavailable")
                .to_string());
        }
        let live = self
            .live
            .get()
            .cloned()
            .ok_or("The application runtime is not ready")?;
        let project = project.filter(|p| !p.trim().is_empty()).unwrap_or_else(|| {
            std::env::current_dir()
                .map(|p| p.to_string_lossy().into_owned())
                .unwrap_or_default()
        });
        let item = self
            .store
            .lock()
            .unwrap()
            .control_items(&project, "automation")
            .map_err(e)?
            .into_iter()
            .find(|item| item.id == id)
            .ok_or("That automation no longer exists")?;
        if !item.enabled {
            return Err("That automation is paused".into());
        }
        let now = routines::now_ms();
        static NEXT_MANUAL: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
        let occurrence = sequence_core::scheduler::Occurrence {
            id: format!(
                "manual:{now}:{}",
                NEXT_MANUAL.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
            ),
            scheduled_at: now,
            late: false,
        };
        let (outcome, worker) =
            routines::claim_automation_with_worker(&self.store, &project, &item, &occurrence, now)?;
        match outcome {
            sequence_core::scheduler::ClaimOutcome::Started(run) => {
                let Some(worker) = worker else {
                    let error = "Started automation had no local owner".to_string();
                    let _ = self
                        .store
                        .lock()
                        .unwrap()
                        .finish_automation_run(run.id, "failed", None, &error, now);
                    return Err(error);
                };
                let mate = crate::automation_mate(&self.store, &item.data);
                let start = start_automation_turn(
                    live,
                    run.id,
                    &item.name,
                    &item.agent,
                    item.data
                        .get("prompt")
                        .and_then(serde_json::Value::as_str)
                        .unwrap_or(""),
                    &project,
                    worker,
                    mate,
                );
                match start {
                    Ok(()) => Ok(run),
                    Err(error) => {
                        let _ = self
                            .store
                            .lock()
                            .unwrap()
                            .finish_automation_run(run.id, "failed", None, &error, now);
                        Err(error)
                    }
                }
            }
            sequence_core::scheduler::ClaimOutcome::Queued(run) => {
                live.automations_wake.notify_one();
                Ok(run)
            }
            sequence_core::scheduler::ClaimOutcome::Skipped(run) => Err(run.note),
            sequence_core::scheduler::ClaimOutcome::AlreadyClaimed => {
                Err("That manual request was already claimed".into())
            }
            sequence_core::scheduler::ClaimOutcome::Stale => {
                Err("That automation changed before the run could start".into())
            }
        }
    }

    /// A new thread. `kind` is "chat" (default), "project" (an orchestrator session), "member" (a group agent's runs) or
    /// "automation"; anything else is refused. `project` is the folder it works in. `worktree` ("New worktree" on the
    /// composer's start) has the thread write in the folder's own git worktree instead: recorded now, made on the first
    /// turn (`Live::turn_worktree`), so the worktree actions apply. Refused, with no thread made, for no folder or a
    /// folder that is not a git repository (the composer offers it only for one).
    pub fn create_thread(
        &self,
        title: String,
        agent: String,
        kind: Option<String>,
        project: Option<String>,
        worktree: Option<bool>,
    ) -> R<i64> {
        let project = project.filter(|p| !p.is_empty());
        let repo = |p: &str| sequence_core::worktree::is_repo(std::path::Path::new(p));
        if worktree == Some(true) && !project.as_deref().is_some_and(repo) {
            return Err("A new worktree needs a folder that is a git repository. Pick Local, or a repository folder.".into());
        }
        let id = self
            .store
            .lock()
            .unwrap()
            .create_thread_as(
                &title,
                &agent,
                None,
                kind.as_deref().unwrap_or("chat"),
                project.as_deref(),
            )
            .map_err(e)?;
        if let (Some(true), Some(folder)) = (worktree, project.as_deref()) {
            let _ = self
                .store
                .lock()
                .unwrap()
                .set_thread_worktree(id, Some(("", folder)));
        }
        Ok(id)
    }

    /// The branches a New worktree in `folder` can start from: the current one first (T3 Code's base-branch pick).
    pub fn repo_branches(&self, folder: String) -> R<Vec<String>> {
        sequence_core::worktree::branches(std::path::Path::new(&folder))
    }

    /// The branch thread `thread_id`'s New worktree starts from, set before its first turn makes it; `None` goes back
    /// to the folder's current branch. Refused for a thread with no repository folder or a name that is not one of its
    /// branches.
    pub fn thread_set_worktree_base(&self, thread_id: i64, base: Option<String>) -> R<()> {
        let s = self.store.lock().unwrap();
        let key = crate::live::worktree_base_key(thread_id);
        let Some(base) = base.filter(|b| !b.is_empty()) else {
            return s.set_kv(&key, "").map_err(e);
        };
        let folder = s
            .thread(thread_id)
            .map_err(e)?
            .and_then(|t| t.project)
            .filter(|p| !p.is_empty())
            .ok_or("This thread has no folder to make a worktree of.")?;
        if !sequence_core::worktree::is_branch(std::path::Path::new(&folder), &base) {
            return Err(format!("{base} is not a branch of {folder}."));
        }
        s.set_kv(&key, &base).map_err(e)
    }

    /// Record the folder a thread works in (a chat moved before its first message). False when there is no such thread.
    pub fn thread_set_project(&self, thread_id: i64, project: Option<String>) -> R<bool> {
        self.store
            .lock()
            .unwrap()
            .set_thread_project(thread_id, project.as_deref().filter(|p| !p.is_empty()))
            .map_err(e)
    }

    pub fn thread_set_archived(&self, thread_id: i64, archived: bool) -> R<bool> {
        let source = sequence_core::store::ArchiveSource::Menu;
        let changed = self
            .store
            .lock()
            .unwrap()
            .set_archived(thread_id, archived, source)
            .map_err(e)?;
        if changed {
            self.events.emit(
                "thread://archived",
                crate::archived_event(thread_id, archived, source),
            );
            // A restored thread can be swept again once it idles out: the archive loop may be parked
            // with no deadline, so the restore has to reach it.
            if !archived {
                if let Some(live) = self.live.get() {
                    live.idle_archive_wake.notify_one();
                }
            }
        }
        Ok(changed)
    }

    /// Delete a thread for good (the sidebar's Delete, after its question): the thread and its messages leave the store.
    /// False when there is no such thread.
    pub fn thread_delete(&self, thread_id: i64) -> R<bool> {
        self.store
            .lock()
            .unwrap()
            .discard_thread(thread_id)
            .map_err(e)
    }

    /// Pin or unpin a thread in the store, so the sidebar lists it first on every start.
    pub fn thread_set_pinned(&self, thread_id: i64, pinned: bool) -> R<bool> {
        self.store
            .lock()
            .unwrap()
            .set_thread_pinned(thread_id, pinned)
            .map_err(e)
    }

    /// Settle or unsettle a thread (the sidebar's Settle, still-open S1): a settled thread folds under Settled until the
    /// person writes to it again. False when there is no such thread.
    pub fn thread_settle(&self, thread_id: i64, settled: bool) -> R<bool> {
        self.store
            .lock()
            .unwrap()
            .set_thread_settled(thread_id, settled, crate::routines::now_ms())
            .map_err(e)
    }

    /// The colour a thread wears in the sidebar: a project palette name, or `None` for none. False for a name outside
    /// the palette or a missing thread.
    pub fn thread_set_color(&self, thread_id: i64, color: Option<String>) -> R<bool> {
        self.store
            .lock()
            .unwrap()
            .set_thread_color(thread_id, color.as_deref())
            .map_err(e)
    }

    /// Every settled or coloured thread, for the sidebar's Settled fold and its colour marks.
    pub fn thread_marks(
        &self,
    ) -> R<std::collections::HashMap<i64, sequence_core::store::ThreadMark>> {
        self.reads(|s| s.thread_marks().map_err(e))
    }

    /// Rename a thread in the store (the sidebar's Rename), so the Overview and the next start read the new name.
    pub fn thread_rename(&self, thread_id: i64, title: String) -> R<bool> {
        let renamed = self
            .store
            .lock()
            .unwrap()
            .rename_thread(thread_id, &title)
            .map_err(e)?;
        if renamed {
            let _ = self.events.send(
                "thread://renamed",
                serde_json::json!({ "thread_id": thread_id, "title": title }),
            );
        }
        Ok(renamed)
    }

    /// Branch the thread's conversation (the Fork affordance): `Session::fork` on the thread's own session —
    /// warm, else its stored vendor session reopened — and the branch it continues on as a new stored thread,
    /// "<title> (fork)", same agent, kind, parent and project. The new thread's id, or a plain error when the
    /// thread has no session to fork yet (or a turn still runs on it).
    pub async fn thread_fork(&self, thread_id: i64) -> R<i64> {
        let live = self
            .live
            .get()
            .cloned()
            .ok_or("The application runtime is not ready")?;
        live.fork_thread(thread_id).await
    }

    /// Rename a group chat in the store.
    pub fn chat_rename(&self, chat_id: String, title: String) -> R<bool> {
        self.store
            .lock()
            .unwrap()
            .rename_chat(&chat_id, &title)
            .map_err(e)
    }

    /// The projects the person added, oldest first.
    pub fn projects_list(&self) -> R<Vec<sequence_core::store::ProjectRow>> {
        self.reads(|s| s.projects().map_err(e))
    }

    /// Add a project (a folder that exists) and return the list. The same id is kept once.
    pub async fn project_add(
        &self,
        id: String,
        name: String,
        path: String,
    ) -> R<Vec<sequence_core::store::ProjectRow>> {
        let probe = path.clone();
        let is_dir = blocking(move || Ok(std::path::Path::new(&probe).is_dir())).await?;
        if id.trim().is_empty() || name.trim().is_empty() || !is_dir {
            return Err(format!("{path} is not a folder"));
        }
        let s = self.store.lock().unwrap();
        s.add_project(id.trim(), name.trim(), &path).map_err(e)?;
        s.projects().map_err(e)
    }

    /// Set a project's look (a glyph from `project_look::PROJECT_GLYPHS`, a colour from `PROJECT_COLORS`; `None` for
    /// the default from its name) and return the list. Any other glyph or colour is refused.
    pub fn project_set_look(
        &self,
        id: String,
        icon: Option<String>,
        color: Option<String>,
    ) -> R<Vec<sequence_core::store::ProjectRow>> {
        let s = self.store.lock().unwrap();
        if !s
            .set_project_look(&id, icon.as_deref(), color.as_deref())
            .map_err(e)?
        {
            return Err(format!("There is no project {id}."));
        }
        s.projects().map_err(e)
    }

    /// Set a project's tile style, plain (the glyph in its colour on no fill) or filled, and return the list.
    pub fn project_set_style(
        &self,
        id: String,
        plain: bool,
    ) -> R<Vec<sequence_core::store::ProjectRow>> {
        let s = self.store.lock().unwrap();
        if !s.set_project_style(&id, plain).map_err(e)? {
            return Err(format!("There is no project {id}."));
        }
        s.projects().map_err(e)
    }

    /// Forget a project (the folder and its chats stay) and return the list.
    pub fn project_remove(&self, id: String) -> R<Vec<sequence_core::store::ProjectRow>> {
        let s = self.store.lock().unwrap();
        s.remove_project(&id).map_err(e)?;
        s.projects().map_err(e)
    }

    /// Every thread, newest activity first (the Overview board reads this).
    pub fn list_threads(&self) -> R<Vec<sequence_core::store::Thread>> {
        // A teammate's direct message is reached through its row, never listed as a chat (UI wave 2 slice 10).
        self.reads(|s| Ok(dm::without_dms(s, s.threads().map_err(e)?)))
    }

    /// Latest durable settle summary for a thread, or `null` when no run has settled yet.
    pub fn thread_settle_summary(
        &self,
        thread_id: i64,
    ) -> R<Option<sequence_core::settle::PersistedSettleSummary>> {
        self.store.lock().unwrap().latest_settle_summary(thread_id)
    }

    /// What a side thread's runs used (tokens, and cost in USD when the provider reported one), or `null` when none reported.
    pub fn thread_spend(&self, thread_id: i64) -> R<Option<sequence_core::store::ThreadSpend>> {
        self.store
            .lock()
            .unwrap()
            .thread_spend(thread_id)
            .map_err(e)
    }

    /// Read-only audit trail: recent tool approvals with their decisions, from the stored events.
    pub fn audit_log(&self, limit: Option<usize>) -> R<Vec<sequence_core::store::AuditRow>> {
        self.store
            .lock()
            .unwrap()
            .audit(limit.unwrap_or(20))
            .map_err(e)
    }

    /// A thread's stored messages, oldest first, newest `limit` of them (user prompts as `text`, agent
    /// events as their JSON).
    /// The Overview opens threads that are in the store but not loaded in this session with it.
    /// The app URL the thread's turn last announced (`App:`), kept across a restart, for the preview.
    pub fn thread_app_url(&self, thread_id: i64) -> Option<String> {
        crate::live::thread_app_url(&self.store.lock().unwrap(), thread_id)
    }

    pub fn thread_messages(
        &self,
        thread_id: i64,
        limit: Option<i64>,
        before_id: Option<i64>,
    ) -> R<Vec<sequence_core::store::Message>> {
        let limit = limit.unwrap_or(2000).clamp(1, 20_000);
        self.reads(move |s| {
            match before_id {
                // The page before the one the reader has ("Show earlier").
                Some(before) => s.messages_before(thread_id, before, limit),
                None => s.messages(thread_id, 0, limit),
            }
            .map_err(e)
        })
    }

    pub fn chats_list(&self) -> R<Vec<sequence_core::store::Chat>> {
        self.reads(|s| s.chats().map_err(e))
    }

    pub fn chat_create(&self, id: String, title: String) -> R<()> {
        self.store
            .lock()
            .unwrap()
            .create_chat(&id, &title)
            .map_err(e)
    }

    pub fn chat_add_member(
        &self,
        chat_id: String,
        member: sequence_core::group::ChatMember,
    ) -> R<()> {
        self.store
            .lock()
            .unwrap()
            .add_chat_member(&chat_id, &member)
            .map_err(e)
    }

    pub fn chat_members(&self, chat_id: String) -> R<Vec<sequence_core::group::ChatMember>> {
        self.reads(move |s| s.chat_members(&chat_id).map_err(e))
    }

    /// `{ agent member id, Attribution }` for each agent in the chat: who pays for its usage.
    /// Give an agent of a group chat one of the role presets (`sequence_core::group::ROLES`, by id or name), or clear its role
    /// (`role` null). False when the chat has no such agent; a name that is not a preset is an error.
    pub fn chat_set_role(
        &self,
        chat_id: String,
        member_id: String,
        role: Option<String>,
    ) -> R<bool> {
        self.store
            .lock()
            .unwrap()
            .set_chat_role(&chat_id, &member_id, role.as_deref())
            .map_err(e)
    }
}

/// Refuses a provider id the registry does not know.
fn known_provider(kind: &str) -> Result<(), String> {
    if sequence_core::providers::registry()
        .providers
        .iter()
        .any(|p| p.id == kind)
    {
        Ok(())
    } else {
        Err(format!("There is no provider called {kind}."))
    }
}

/// The CLI versions of what is on PATH (`<cli> --version`), keyed by provider id.
pub fn cli_versions(found: &[DetectedCli]) -> std::collections::BTreeMap<String, String> {
    cli_versions_within(found, seq_clis::VERSION_TIMEOUT)
}

/// [`cli_versions`] with each read's deadline. Every CLI is asked at once, and only once per program file
/// ([`version_of`]).
fn cli_versions_within(
    found: &[DetectedCli],
    timeout: std::time::Duration,
) -> std::collections::BTreeMap<String, String> {
    std::thread::scope(|s| {
        let reads: Vec<_> = found
            .iter()
            .map(|d| {
                s.spawn(move || {
                    Some((
                        d.kind.clone(),
                        version_of(&d.path, timeout, FAILED_READ_RETRY)?,
                    ))
                })
            })
            .collect();
        reads
            .into_iter()
            .filter_map(|r| r.join().ok().flatten())
            .collect()
    })
}

/// The `cli_versions` verb's rows: each found CLI's version (read within `timeout`) against its minimum
/// (`seq_clis::MIN_VERSIONS`).
pub fn cli_version_rows(
    found: &[DetectedCli],
    timeout: std::time::Duration,
) -> Vec<seq_clis::CliVersion> {
    let path = seq_clis::app_path();
    found
        .iter()
        .map(|d| {
            let env = [("PATH".into(), crate::agents::update_path(&d.path, &path))];
            let v = seq_clis::read_version_within(&d.path, &env, timeout);
            seq_clis::version_status(&d.kind, v.as_deref())
        })
        .collect()
}

/// How long a failed `--version` read (a timeout under load, a crash) is believed before a run tries again.
const FAILED_READ_RETRY: std::time::Duration = std::time::Duration::from_secs(60);

/// The activity row a run on a CLI below its minimum starts with; `None` otherwise. A version is read once per
/// program file (a changed file, as after an update, is read again); a failed read is retried after
/// [`FAILED_READ_RETRY`], so one slow probe cannot hide the row until the CLI changes. The read runs on the blocking
/// pool: `--version` may take all of `VERSION_TIMEOUT`, which must not hold one of the runtime's four workers.
pub async fn below_minimum_step(
    agent: &str,
    program: &std::path::Path,
) -> Option<sequence_core::AgentEvent> {
    let (timeout, retry) = (seq_clis::VERSION_TIMEOUT, FAILED_READ_RETRY);
    below_minimum_step_off_runtime(agent, program, timeout, retry).await
}

async fn below_minimum_step_off_runtime(
    agent: &str,
    program: &std::path::Path,
    timeout: std::time::Duration,
    retry_failed: std::time::Duration,
) -> Option<sequence_core::AgentEvent> {
    let (agent, program) = (agent.to_string(), program.to_path_buf());
    let read = move || below_minimum_step_within(&agent, &program, timeout, retry_failed);
    crate::rt::spawn_blocking(read).await.ok().flatten()
}

fn below_minimum_step_within(
    agent: &str,
    program: &std::path::Path,
    timeout: std::time::Duration,
    retry_failed: std::time::Duration,
) -> Option<sequence_core::AgentEvent> {
    // An agent with no minimum has no row to give: its CLI is never asked.
    seq_clis::min_version(agent)?;
    let version = version_of(program, timeout, retry_failed);
    let label = seq_clis::below_minimum_line(agent, version.as_deref())?;
    Some(sequence_core::AgentEvent::Step {
        kind: sequence_core::StepKind::Tool,
        label,
        target: String::new(),
        status: sequence_core::StepStatus::Done,
        id: None,
        detail: None,
        added: None,
        removed: None,
        patch: None,
        exit_code: None,
        output_hash: None,
        duration_ms: None,
        place: None,
        output: None,
        output_bytes: None,
        tool: None,
        result: None,
    })
}

/// `program --version` (`None`: the read failed), read once per program file (a changed file, as after an update, is
/// read again) for every caller; a failed read is retried after `retry_failed`.
fn version_of(
    program: &std::path::Path,
    timeout: std::time::Duration,
    retry_failed: std::time::Duration,
) -> Option<String> {
    use sequence_core::sync::Mutex;
    use std::collections::HashMap;
    use std::sync::{Arc, OnceLock};
    use std::time::Instant;
    type Key = (std::path::PathBuf, Option<std::time::SystemTime>);
    /// The version read for the file (`None`: the read failed) and when; empty until the first read ends.
    type Slot = Arc<Mutex<Option<(Option<String>, Instant)>>>;
    static SEEN: OnceLock<Mutex<HashMap<Key, Slot>>> = OnceLock::new();
    let key = (
        program.to_path_buf(),
        std::fs::metadata(program).and_then(|m| m.modified()).ok(),
    );
    let seen = SEEN.get_or_init(Default::default);
    let slot = seen.lock().unwrap().entry(key).or_default().clone();
    // The file's slot stays locked across the read (the map does not): runs that start together ask the CLI once,
    // and a read that failed can never land over one that worked, since a slot holding a version is not read again.
    let mut read = slot.lock().unwrap();
    let cached = read
        .as_ref()
        .filter(|(v, at)| v.is_some() || at.elapsed() < retry_failed)
        .map(|(v, _)| v.clone());
    let version = cached.unwrap_or_else(|| {
        let v = seq_clis::read_version_within(program, &[], timeout);
        *read = Some((v.clone(), Instant::now()));
        v
    });
    drop(read);
    version
}

impl Api {
    /// The registry as the picker shows it right now: the static list, with each provider's models
    /// replaced by what its CLI last reported (cache only, nothing is spawned).
    pub fn list_models() -> sequence_core::providers::Registry {
        Self::models_for(None)
    }

    pub(crate) fn models_for(live: Option<&live::Live>) -> sequence_core::providers::Registry {
        Self::run_models_for(live).shown()
    }

    // Existing Pilots can still run on internal providers absent from the picker.
    pub(crate) fn run_models_for(live: Option<&live::Live>) -> sequence_core::providers::Registry {
        use sequence_core::sync::Mutex;
        use std::sync::OnceLock;
        type Stamp = Option<(std::time::SystemTime, u64)>;
        type Entry = Option<(
            std::path::PathBuf,
            Stamp,
            sequence_core::providers::Registry,
        )>;
        static CACHE: OnceLock<Mutex<Entry>> = OnceLock::new();
        let data = live.map_or_else(live::data_dir, |l| l.data.clone());
        let path = seq_providers::models::cache_path(&data);
        let stamp = std::fs::metadata(&path)
            .ok()
            .and_then(|m| Some((m.modified().ok()?, m.len())));
        let slot = CACHE.get_or_init(|| Mutex::new(None));
        if let Ok(guard) = slot.lock() {
            if let Some((ref p, s, ref reg)) = *guard {
                if *p == path && s == stamp {
                    return reg.clone();
                }
            }
        }
        let cache = seq_providers::models::Cache::load(&path);
        let reg = seq_providers::models::merged(
            sequence_core::providers::registry(),
            &cache,
            &Default::default(),
        );
        if let Ok(mut guard) = slot.lock() {
            *guard = Some((path, stamp, reg.clone()));
        }
        reg
    }

    /// Ask the selected installed CLIs for their models (in parallel, each with a timeout), update the cache, and return
    /// the merged registry. A CLI that fails keeps its cached or static list. `force` ignores a fresh cache.
    pub async fn models_refresh(
        &self,
        force: Option<bool>,
        providers: Option<Vec<String>>,
    ) -> R<sequence_core::providers::Registry> {
        let data = live::data_dir();
        let path = seq_providers::models::cache_path(&data);
        // The boot's detector (the repo's fakes on a test back end), never a second scan of PATH.
        let mut found = self.detected();
        if let Some(ids) = providers {
            found.retain(|cli| ids.contains(&cli.kind));
        }
        let versions = crate::rt::spawn_blocking({
            let found = found.clone();
            move || cli_versions(&found)
        })
        .await
        .map_err(e)?;
        let mut cache = seq_providers::models::Cache::load(&path);
        let now = seq_accounts::now_ms();
        let lv = self.live.get().cloned();
        let tasks = found
            .into_iter()
            .filter(|d| discovers_models(&d.kind))
            .map(|d| {
                let version = versions.get(&d.kind).cloned();
                let fresh = !force.unwrap_or(false)
                    && cache.fresh(&d.kind, version.as_deref(), now).is_some();
                let account = lv.as_ref().map(|l| l.account_for(0, &d.kind));
                async move {
                    if fresh {
                        return (d.kind, version, None);
                    }
                    let account = account.unwrap_or_default();
                    // An ACP agent is asked in its own ACP mode; claude and codex have none.
                    let acp: Vec<String> = seq_providers::acp_args(&d.kind)
                        .unwrap_or_default()
                        .to_vec();
                    let r = seq_providers::models::discover(
                        &d.kind,
                        &d.path,
                        &acp,
                        &account,
                        &std::env::temp_dir(),
                    )
                    .await;
                    (d.kind, version, r.ok())
                }
            });
        for (kind, version, got) in futures_join(tasks).await {
            if let Some(models) = got {
                // Discovery's session answer listed an ACP agent's own modes too: kept for this CLI version.
                if let Some(m) = seq_providers::modes::advertised_for(&kind) {
                    cache.keep_modes(version.clone(), m);
                }
                cache.providers.insert(
                    kind,
                    seq_providers::models::CacheEntry {
                        at_ms: now,
                        version,
                        models,
                    },
                );
            }
        }
        let _ = cache.save(&path);
        Ok(
            seq_providers::models::merged(sequence_core::providers::registry(), &cache, &versions)
                .shown(),
        )
    }
}

/// Whether `kind` is asked for its models: Claude and Codex over their own protocols, and every ACP agent (its models
/// and effort levels come from `session/new`).
fn discovers_models(kind: &str) -> bool {
    matches!(kind, "claude" | "codex" | "pi") || seq_providers::acp_args(kind).is_some()
}

#[cfg(test)]
mod driver_ask_tests {
    use super::*;
    use sequence_core::approval::ApprovalHub;
    use sequence_core::AgentEvent;
    use serde_json::json;

    #[tokio::test]
    async fn cancelling_driver_ask_retires_the_card_and_decline_entry() {
        let (hub, mut asks) = ApprovalHub::new(Mode::Ask);
        let run = "cancelled-driver-ask";
        hub.set_run_mode(run, Mode::Ask);
        let (tx, mut events) = tokio::sync::mpsc::channel(4);
        hub.attach(run, tx);
        let driver_hub = hub.clone();
        let task = tokio::spawn(async move {
            ask_as_driver(
                &driver_hub,
                run,
                "AskUserQuestion",
                json!({"questions": [{"question": "Choose a sample"}]}),
            )
            .await
        });

        let id = tokio::time::timeout(std::time::Duration::from_secs(2), asks.recv())
            .await
            .expect("driver displayed an approval card")
            .unwrap()
            .id;
        assert!(matches!(events.try_recv(), Ok(AgentEvent::Approval { .. })));
        // The question's own channel now holds the decline, so cancelling must retire both ways to answer it.
        assert_eq!(hub.pending_ids(), std::slice::from_ref(&id));
        task.abort();
        assert!(task.await.unwrap_err().is_cancelled());
        assert!(!hub.respond(&id, Decision::Allow));
        assert!(!hub.decline_with_reason(&id, "too late"));
        assert!(hub.pending_ids().is_empty());
        assert!(matches!(
            events.try_recv(),
            Ok(AgentEvent::ApprovalResolved { id: resolved, decision: Decision::Deny }) if resolved == id
        ));
    }
}

#[cfg(test)]
mod discovery_tests {
    use super::discovers_models;

    #[test]
    fn every_acp_agent_is_asked_for_its_models_and_a_flag_agent_is_not() {
        for kind in ["claude", "codex", "gemini", "grok", "opencode", "pi"] {
            assert!(discovers_models(kind), "{kind}");
        }
        assert!(
            !discovers_models("cursor"),
            "no ACP args: it keeps its static list"
        );
        assert!(!discovers_models("nope"));
    }
}

/// Run the discoveries side by side: the slowest CLI sets the wait, not the sum.
pub async fn futures_join<F>(it: impl Iterator<Item = F>) -> Vec<F::Output>
where
    F: std::future::Future + Send + 'static,
    F::Output: Send + 'static,
{
    let handles: Vec<_> = it.map(crate::rt::spawn).collect();
    let mut out = Vec::with_capacity(handles.len());
    for h in handles {
        if let Ok(v) = h.await {
            out.push(v);
        }
    }
    out
}

impl Api {
    /// Every version of a thread's artifacts. The newest of each file has its content; older versions have it only while
    /// the total stays under 2 MB, the rest are listed with `size` and fetched by `artifact_content` when opened.
    pub async fn list_artifacts(
        &self,
        thread_id: i64,
        before_id: Option<i64>,
    ) -> R<sequence_core::artifacts::ArtifactMetaPage> {
        let store = self.store.clone();
        blocking(move || {
            store
                .lock()
                .unwrap_or_else(|p| p.into_inner())
                .artifacts_meta_page(thread_id, before_id)
                .map_err(e)
        })
        .await
    }

    /// One artifact version's stored content (what `list_artifacts` left out).
    pub async fn artifact_content(&self, id: i64) -> R<Option<String>> {
        let store = self.store.clone();
        blocking(move || {
            store
                .lock()
                .unwrap_or_else(|p| p.into_inner())
                .artifact_content(id)
                .map_err(e)
        })
        .await
    }

    pub fn respond_approval(&self, approval_id: String, decision: Decision) -> bool {
        self.resolve_approval(&approval_id, decision, None, || {
            self.hub.respond(&approval_id, decision)
        })
    }

    fn resolve_approval(
        &self,
        id: &str,
        decision: Decision,
        answers: Option<&serde_json::Value>,
        resolve: impl FnOnce() -> bool,
    ) -> bool {
        let Some(q) = self.approvals_pending().into_iter().find(|q| q.id == id) else {
            return false;
        };
        if decision.allowed() && self.hub.is_held(&q.run_id) {
            let s = self.store.lock().expect("core locks do not poison");
            return s.may_answer_live_held(id, &q.run_id).unwrap_or(false) && resolve();
        }
        if q.tool != "request_user_input" {
            return resolve();
        }
        let Some(thread) = q.thread_id else {
            return resolve();
        };
        let Some(record) = pilot_form_record(&q.input, decision, answers) else {
            return resolve();
        };
        // Hold the writer until the record is in place so the resumed run's reply follows it.
        let s = self.store.lock().unwrap_or_else(|e| e.into_inner());
        if !resolve() {
            return false;
        }
        if dm::teammate_of(&s, thread).is_some_and(|id| {
            dm::dm_thread(&s, &id) == Some(thread)
                && s.teammate(&id)
                    .ok()
                    .flatten()
                    .is_some_and(|p| p.device.is_none())
        }) {
            if let Err(err) = s.add_message(thread, "agent", "form_record", &record.to_string()) {
                eprintln!("Could not keep the form in thread {thread}: {err}");
            }
        }
        true
    }

    /// What waiting card `approval_id` says of its yes (docs/CORE-API.md, `approval_terms`).
    pub fn approval_terms(
        &self,
        approval_id: &str,
    ) -> Option<sequence_core::approval::AlwaysTerms> {
        self.hub.always_terms(approval_id)
    }

    /// Decline by typing (#1243): a send in a thread while the card `question_id` waits there answers it as Deny, the
    /// text goes to the agent as the reason and stays in the thread as the person's own message. The view passes the id
    /// of the card it shows, so an older card (a Ship card) is never the one declined. Always a Deny; the text is only
    /// ever the denial message (never a command or an argument). Empty or blank text, a question already answered or
    /// one of another thread declines nothing. Returns the declined question's id, or `None` when nothing was declined
    /// (the send is then a normal message).
    pub fn decline_pending(&self, thread_id: i64, question_id: &str, text: &str) -> Option<String> {
        let reason = text.trim();
        if reason.is_empty() {
            return None;
        }
        let q = self.hub.pending_requests().into_iter().find(|r| {
            r.id == question_id
                && sequence_core::runs::thread_id_from_run_id(&r.run_id) == Some(thread_id)
        })?;
        if !self.resolve_approval(&q.id, Decision::Deny, None, || {
            self.hub.decline_with_reason(&q.id, reason)
        }) {
            return None;
        }
        if let Err(err) = self
            .store
            .lock()
            .unwrap()
            .add_message(thread_id, "user", "text", reason)
        {
            eprintln!("decline_pending: keeping the typed reason in thread {thread_id}: {err}");
        }
        Some(q.id)
    }

    /// Everything that waits for this person (docs/genui-plan.md slice 6): open cards, runs' questions and linked
    /// computers' questions, one list.
    pub fn asks(&self) -> Vec<sequence_core::asks::Waiting> {
        let mut all = sequence_core::asks::waiting(&self.store.lock().unwrap(), &self.hub)
            .unwrap_or_default();
        all.extend(
            self.device_questions()
                .iter()
                .map(crate::peers::devices::DeviceQuestion::waiting),
        );
        all
    }

    /// Whose question one in `thread` is: the thread's title, and the top of its tree when that is another thread, so a
    /// window can show a side agent's question where the person looks.
    pub fn asker(&self, thread: i64) -> Option<(Option<i64>, String)> {
        let read = move |s: &sequence_core::Store| -> R<_> {
            let title = s.thread(thread).map_err(crate::e)?.map(|t| t.title);
            let lead = sequence_core::inbox::root_of(s, thread).filter(|lead| *lead != thread);
            Ok(title.map(|title| (lead, title)))
        };
        self.reads(read).ok().flatten()
    }

    /// The question, form and approval cards nobody has answered, for `home`.
    pub fn card_asks(&self) -> R<Vec<serde_json::Value>> {
        self.reads(|s| s.card_asks().map_err(crate::e))
    }

    /// The trend a Pilot last showed in `thread`, drawable as is (`sequence_core::asks` `Store::shown_trend`): a waiting
    /// ask's card shows it beside the question.
    pub fn ask_trend(&self, thread: i64) -> Option<serde_json::Value> {
        self.store
            .lock()
            .unwrap()
            .shown_trend(thread)
            .ok()
            .flatten()
    }

    /// Answers one of [`Api::asks`] by the trust rule (`sequence_core::asks::may_answer`): a card, a run's approval, or
    /// a linked computer's question (`{"decision": "allow"|"deny"}`, the owner's only).
    pub fn ask_answer(
        &self,
        id: &str,
        answer: &serde_json::Value,
        who: sequence_core::asks::Who,
    ) -> Result<(), String> {
        let Some((chat, run, q)) = crate::peers::devices::device_ask(id) else {
            let store = self.store.lock().unwrap();
            sequence_core::asks::ask_answer(&store, &self.hub, id, answer, who)?;
            drop(store);
            if let Some(live) = self.live.get() {
                live.card_answered(id);
            }
            return Ok(());
        };
        if !sequence_core::asks::may_answer(who, "approval") {
            return Err("Only the owner answers that.".into());
        }
        let allow = match answer["decision"].as_str() {
            Some("allow") => true,
            Some("deny") => false,
            _ => return Err("Say allow or deny.".into()),
        };
        self.device_question_answer(chat, run, q, allow)
    }

    /// A vendor CLI's own question (Claude's `AskUserQuestion`) answered from its card: the person's `answers` go back
    /// to the CLI as the tool's input on an Allow, and nothing is said in the thread as the person. False when the
    /// question is not open in this thread, is not a vendor ask, or an answer is missing.
    pub fn answer_pending(
        &self,
        thread_id: i64,
        question_id: &str,
        answers: &serde_json::Value,
    ) -> bool {
        self.resolve_approval(question_id, Decision::Allow, Some(answers), || {
            self.hub.answer_vendor(thread_id, question_id, answers)
        })
    }
}

/// Keep only the card's checked fields and their answers. Never copy a secret field's
/// options, value or other vendor metadata to the conversation.
fn pilot_form_record(
    input: &serde_json::Value,
    decision: Decision,
    answers: Option<&serde_json::Value>,
) -> Option<serde_json::Value> {
    use sequence_core::asks::{check_answers, vendor_fields};
    use serde_json::{json, Value};

    let mut values = json!({});
    let mut questions = Vec::new();
    for (i, q) in input["questions"].as_array()?.iter().enumerate() {
        let key = format!("q{i}");
        if q["isSecret"] == true {
            questions.push(json!({"question": q["question"]}));
            values[key] = json!("••••");
        } else {
            questions.push(q.clone());
            if decision.allowed() {
                values[&key] = answers?.get(&key)?.clone();
            }
        }
    }
    let fields = vendor_fields("request_user_input", &json!({"questions":questions}))?;
    let answers = if decision.allowed() {
        check_answers(&fields, &values).ok()?
    } else {
        Value::Null
    };
    Some(json!({"fields":fields, "answers":answers}))
}

/// The driver of `run_id` asks the person about `tool` with `input`, and on a Deny is told the text a typed decline of
/// this question gave (none when the person pressed Deny, allowed, or declined another question).
pub(crate) async fn ask_as_driver(
    hub: &sequence_core::approval::ApprovalHub,
    run_id: &str,
    tool: &str,
    input: serde_json::Value,
) -> (Decision, Option<String>) {
    hub.request_driver(run_id, tool, input).await
}

/// A question that is still waiting for the person, as the page needs it to draw the card again after a reload.
#[derive(serde::Serialize)]
pub struct OpenQuestion {
    id: String,
    run_id: String,
    /// The chat whose thread prefix is encoded in this run id; none for other run kinds.
    thread_id: Option<i64>,
    tool: String,
    label: String,
    input: serde_json::Value,
}

impl OpenQuestion {
    /// The chat thread this question waits on (`None` for run kinds that name none): the page shows the card there.
    pub fn thread_id(&self) -> Option<i64> {
        self.thread_id
    }
    /// The approval request id `respond_approval` answers by.
    pub fn id(&self) -> &str {
        &self.id
    }
    /// The card's one-line question ("Allow WebFetch to api.example.com?").
    pub fn label(&self) -> &str {
        &self.label
    }
    /// The tool that asks ("Bash", "WebFetch").
    pub fn tool(&self) -> &str {
        &self.tool
    }
    /// What the tool was called with: the card reads the command or address from it.
    pub fn input(&self) -> &serde_json::Value {
        &self.input
    }
}

impl Api {
    /// Every approval question still waiting. The page lists them when it loads, so a card that was on screen before a
    /// reload is drawn again and answers the run instead of the run waiting for a card nobody can see.
    pub fn approvals_pending(&self) -> Vec<OpenQuestion> {
        self.hub
            .pending_requests()
            .into_iter()
            .map(|r| OpenQuestion {
                thread_id: sequence_core::runs::thread_id_from_run_id(&r.run_id),
                id: r.id,
                run_id: r.run_id,
                tool: r.tool,
                label: r.label,
                input: r.input,
            })
            .collect()
    }

    pub fn stop_agent(&self, thread_id: i64, run_id: Option<String>) {
        match run_id {
            Some(id) => {
                self.runs.stop_run(&id);
            }
            None => {
                let _ = self.stop_thread(thread_id);
            }
        }
    }

    pub(crate) fn stop_thread(&self, thread_id: i64) -> R<()> {
        // A synced copy can only stop a continuation sent to its owner.
        let owner = self
            .store
            .lock()
            .map_err(crate::e)?
            .thread_owner(thread_id)?;
        if let Some(owner) = owner {
            let computer = self.online_thread_owner(&owner)?;
            return self
                .peers()?
                .with(|m| m.stop_continuation(thread_id, Some(&computer.key)));
        }
        self.runs.stop_thread(thread_id);
        // Stop also cancels a turn a usage limit left waiting for its reset.
        if let Ok(s) = self.store.lock() {
            if s.turn_next_get(thread_id)
                .is_ok_and(|n| n.resume_at.is_some())
            {
                let _ = s.turn_resume_at(thread_id, None);
            }
        }
        let Some(live) = self.live.get().cloned() else {
            return Ok(());
        };
        let stopped = live.stop_delegated(thread_id, false);
        crate::rt::spawn(async move { live.close_thread_session(thread_id).await });
        stopped
    }

    /// The agent browser (`src/browser`): whether Nova's Edge or Chrome is there, the choice, the person's own browser
    /// (its name and whether it listens), whether the runs are attached to it, why not when it was chosen, and whether a
    /// browser is running now.
    pub async fn browser_status(&self) -> R<serde_json::Value> {
        let (running, attached, note) = match self.live.get() {
            Some(l) => (
                l.browser.driver.running().await,
                l.browser.driver.attached().await,
                l.browser.driver.note(),
            ),
            None => (false, false, None),
        };
        let found = browser::attach::detect();
        let choice = browser::saved_choice(&live::data_dir())
            .unwrap_or_else(|| browser::default_for(&found));
        let yours = match found {
            browser::attach::Yours::None => serde_json::Value::Null,
            browser::attach::Yours::Off(b) => {
                serde_json::json!({"name": b.name, "listening": false})
            }
            browser::attach::Yours::Ready(b) => {
                serde_json::json!({"name": b.name, "listening": true})
            }
        };
        Ok(serde_json::json!({
            "available": browser::chrome::ChromeDriver::available(),
            "choice": choice.as_str(),
            "yours": yours,
            "attached": attached,
            "note": note,
            "running": running,
        }))
    }

    /// Which browser agents use: `yours` (the person's own, attached with their Allow) or `nova` (Nova's, on its saved
    /// profile). With nothing kept, the person's own where it listens, else Nova's.
    pub fn browser_choice_get() -> R<String> {
        Ok(browser::choice(&live::data_dir()).as_str().to_string())
    }

    /// Remember one of the two in `browser.json` (the browser tool is listed with either), without attaching anything:
    /// [`Api::browser_use`] is the Settings pick. Returns the choice as read back.
    pub fn browser_choice_set(choice: String) -> R<String> {
        let c = browser::BrowserChoice::parse(&choice)
            .ok_or_else(|| format!("not a browser choice: {choice}"))?;
        browser::set_choice(&live::data_dir(), c)?;
        Ok(browser::choice(&live::data_dir()).as_str().to_string())
    }

    /// The Settings pick, and the first run's Your Chrome. `nova`: kept, and the person's browser is let go (the agent's
    /// windows close). `yours`: their own browser is attached now. Where its remote debugging is off, its switch page is
    /// opened for them (macOS; elsewhere the page cannot be opened from outside and the person pastes the address) and a
    /// watch on its `DevToolsActivePort` waits for the switch; `listening` is told once it is on, as the browser asks them
    /// to Allow. Kept on success. When there is none, or they say no, or nobody answers, Nova's browser is kept and the
    /// error is the one line that says so.
    pub async fn browser_use(&self, choice: String, listening: impl FnOnce() + Send) -> R<String> {
        use browser::attach::{self, Yours};
        let c = browser::BrowserChoice::parse(&choice)
            .ok_or_else(|| format!("not a browser choice: {choice}"))?;
        let data = live::data_dir();
        let driver = self.live.get().map(|l| l.browser.driver.clone());
        let nova = |line: String| -> R<String> {
            browser::set_choice(&data, browser::BrowserChoice::Nova)?;
            Err(line)
        };
        if c == browser::BrowserChoice::Nova {
            browser::set_choice(&data, c)?;
            if let Some(d) = &driver {
                if d.attached().await {
                    d.end().await;
                }
            }
            return Ok(c.as_str().into());
        }
        let b = match attach::detect() {
            Yours::None => {
                return nova("No Chrome, Edge or Brave here, so agents use Nova's browser".into())
            }
            Yours::Ready(b) | Yours::Off(b) => b,
        };
        let wait = attach::SWITCH_WAIT;
        if let Err(line) =
            attach::attach_once_on(&b, driver.as_deref(), wait, attach::open_toggle, listening)
                .await
        {
            return nova(line);
        }
        browser::set_choice(&data, c)?;
        Ok(c.as_str().into())
    }

    /// Whether agents are listed the `browser` and `computer` tools (Main's): the browser's one switch
    /// ([`browser::enabled`], on by default) and computer use's in `tools.json` (off by default).
    pub fn tool_switches_get(&self) -> R<seq_mcp::ToolSwitches> {
        Ok(live_of(self)?.tool_switches())
    }

    /// Set one or both switches (a `None` keeps that one). Every open run sees the change on its next tool listing, with no
    /// restart; the switch is only ever listed where the app has the tool (a browser installed; computer use set up).
    pub fn tool_switches_set(
        &self,
        browser: Option<bool>,
        computer: Option<bool>,
    ) -> R<seq_mcp::ToolSwitches> {
        live_of(self)?
            .set_tool_switches(browser, computer)
            .map_err(e)
    }

    /// Stop in the workbench Browser tab: every run of this thread loses its page and cannot open another.
    pub async fn browser_stop(&self, thread_id: i64) -> R<()> {
        let Some(live) = self.live.get() else {
            return Ok(());
        };
        let runs: Vec<String> = live
            .runs
            .lock()
            .unwrap()
            .iter()
            .filter(|(_, t)| **t == thread_id)
            .map(|(r, _)| r.clone())
            .collect();
        live.browser.driver.stop_runs(&runs).await;
        Ok(())
    }

    /// The person's layered memory notes, newest first or best first for a query. A project filter keeps
    /// the person-layer notes too, as a turn in that project sees them (plus its workspace's shared brain).
    pub fn recall_memory(
        &self,
        query: String,
        project: Option<String>,
        chat: Option<i64>,
        thread: Option<i64>,
    ) -> R<Vec<sequence_core::store::MemoryItem>> {
        use sequence_core::memlayers::{Layer, NoteFilter};
        let s = self.store.lock().unwrap();
        let q = query.trim();
        let f = NoteFilter {
            query: (!q.is_empty()).then(|| q.to_string()),
            ..Default::default()
        };
        let mut allow: Vec<(Layer, String)> = vec![];
        if let Some(p) = project.as_deref().map(str::trim).filter(|p| !p.is_empty()) {
            if let Some(k) = sequence_core::matememory::project_scope(Some(p)) {
                allow.push((Layer::Project, k));
            }
            for ws in s.workspaces_of_project(p).unwrap_or_default() {
                allow.push((Layer::Workspace, ws));
            }
        }
        if let Some(c) = chat.or(thread) {
            allow.push((Layer::Chat, c.to_string()));
        }
        Ok(s.mem_notes("me", &f)
            .map_err(e)?
            .into_iter()
            .filter(|n| {
                n.entry.layer == Layer::Person
                    || allow
                        .iter()
                        .any(|(l, k)| *l == n.entry.layer && *k == n.entry.key)
            })
            .take(50)
            .map(|n| sequence_core::recall::mem_item(&n.entry))
            .collect())
    }

    /// Write a note into shared memory by hand ("remember this"). Overwrites the note with the same scope and key.
    /// With a `thread` the note is that thread's project's (or, with no folder, its chat's). With no project, chat or thread
    /// a note saved again stays where it is (an edit, Undo after Forget) and a new one is the person's global note, which
    /// every turn gets (slice 15). `global` is the person's explicit "for every agent" (Make global, Remember for every
    /// agent). "Remember" on a chat message must pass its thread, or the note reaches every workspace.
    /// D4: Tauri commands take their params flat, hence the allow.
    #[allow(clippy::too_many_arguments)]
    pub fn memory_remember(
        &self,
        scope: String,
        key: String,
        body: String,
        source: Option<String>,
        project: Option<String>,
        chat: Option<i64>,
        thread: Option<i64>,
        global: Option<bool>,
    ) -> R<()> {
        let (scope, key, body) = (scope.trim(), key.trim(), body.trim());
        if scope.is_empty() {
            return Err("A memory note needs a scope".into());
        }
        if key.is_empty() || body.is_empty() {
            return Err("A memory note needs a title and text".into());
        }
        use sequence_core::memlayers::{Layer, MemOpts, Place, Who};
        let s = self.store.lock().unwrap();
        let me = Who::Person("me".into());
        let by = source.as_deref().unwrap_or("you").to_string();
        if global == Some(true) {
            let opts = MemOpts {
                kind: "note".into(),
                source: by,
                topic: key.to_string(),
                ..Default::default()
            };
            return s
                .mem_remember(&me, &Place::default(), Layer::Person, body, &opts)
                .map(|_| ())
                .map_err(e);
        }
        // D4: a note written from a thread defaults to that thread's project and chat; explicit params win.
        let mut tags = match thread {
            Some(t) => s.memory_tags_for_thread(t).map_err(e)?,
            None => sequence_core::store::MemoryTags::default(),
        };
        if let Some(c) = chat {
            tags.chat = Some(c);
        }
        if let Some(p) = project {
            let p = p.trim();
            tags.project = (!p.is_empty()).then(|| p.to_string());
        }
        let workspace = tags.project.as_deref().and_then(|p| {
            s.workspaces_of_project(p)
                .ok()
                .and_then(|v| v.into_iter().next())
        });
        // A note saved as `team` in a thread bound to a peer chat goes to the chat's own shared brain (S10):
        // queued here, sealed and couriered by the chat's host, materialized on every machine.
        if scope == "team" {
            if let Some(chat) = thread.and_then(|t| s.mem_team_chat(t)) {
                let res = s
                    .mem_team_queue(&chat, key, body, seq_accounts::now_ms())
                    .map(|_| ())
                    .map_err(e);
                drop(s);
                if res.is_ok() {
                    if let Ok(p) = self.peers() {
                        p.wake().notify();
                    }
                }
                return res;
            }
        }
        let place = Place {
            workspace,
            project: tags.project,
            chat: tags.chat,
            team: None,
        };
        let layer = match scope {
            "workspace" | "team" => Layer::Workspace,
            _ if place.project.is_some() => Layer::Project,
            _ if place.chat.is_some() => Layer::Chat,
            _ => Layer::Person,
        };
        let opts = MemOpts {
            kind: "note".into(),
            source: by,
            topic: key.to_string(),
            origin: tags
                .chat
                .map(|c| sequence_core::memlayers::Origin {
                    anchor: None,
                    kind: "chat".into(),
                    reference: c.to_string(),
                    label: String::new(),
                })
                .unwrap_or_default(),
            ..Default::default()
        };
        s.mem_remember(&me, &place, layer, body, &opts)
            .map(|_| ())
            .map_err(e)
    }

    /// What a note the person typed holds, for the warning at save (nightly ticket 50): the secrets found (a key, a token, a
    /// private key block, a `password=` value; not an email address) and the text with each replaced by the `[redacted]` marker.
    /// It stores nothing: the person picks Remove secret (the UI then saves `cleaned`) or Keep as typed (it saves their text),
    /// and `memory_remember` itself never rewrites a typed note.
    pub fn memory_scan_secrets(body: String) -> sequence_core::proof::SecretScan {
        sequence_core::proof::scan_secrets(&body)
    }

    /// Forget the layered note with this id, exactly that one; its row stays restorable (`memory_restore`).
    /// `false` when there is no such note; the seat rules apply as the store enforces them.
    pub fn memory_forget(&self, id: i64) -> R<bool> {
        let s = self.store.lock().unwrap();
        let Some(n) = s.mem_entry(id).map_err(e)? else {
            return Ok(false);
        };
        let place = s.mem_place_of(&n);
        s.mem_forget(
            &sequence_core::memlayers::Who::Person("me".into()),
            &place,
            id,
        )
        .map(|_| true)
        .map_err(e)
    }

    /// Pin the layered note with this id so every recall that sees it gives it first, or unpin it.
    /// `false` when there is no such note.
    pub fn memory_pin(&self, id: i64, pinned: bool) -> R<bool> {
        let s = self.store.lock().unwrap();
        let Some(n) = s.mem_entry(id).map_err(e)? else {
            return Ok(false);
        };
        let place = s.mem_place_of(&n);
        s.mem_pin(
            &sequence_core::memlayers::Who::Person("me".into()),
            &place,
            id,
            pinned,
        )
        .map(|_| true)
        .map_err(e)
    }

    /// Undo a Forget (ticket 6.1): the forgotten layered note with this id back exactly as it was.
    /// `null` when there is no such note.
    pub fn memory_restore(&self, id: i64) -> R<Option<sequence_core::store::MemoryItem>> {
        let s = self.store.lock().unwrap();
        let Some(n) = s.mem_entry(id).map_err(e)? else {
            return Ok(None);
        };
        let place = s.mem_place_of(&n);
        s.mem_restore(
            &sequence_core::memlayers::Who::Person("me".into()),
            &place,
            id,
        )
        .map(|e| Some(sequence_core::recall::mem_item(&e)))
        .map_err(e)
    }

    /// The notes the newest turn of a thread was given, with why each was chosen and whether it fit.
    pub fn memory_recalled(&self, thread_id: i64) -> R<Vec<sequence_core::store::Recalled>> {
        self.store.lock().unwrap().last_recall(thread_id).map_err(e)
    }

    /// The person's turn in a thread: a thread's run another of the person's computers placed here is theirs from now on
    /// (`Store::set_placed_run`), never vetted as placed.
    #[allow(clippy::too_many_arguments)]
    pub async fn run_agent(
        &self,
        thread_id: i64,
        prompt: String,
        agent: String,
        mode: Mode,
        model: Option<String>,
        effort: Option<String>,
        project: Option<String>,
        unattended: Option<bool>,
        role: Option<String>,
        teammate: Option<String>,
        emit: Emit,
    ) -> R<()> {
        self.run_agent_as(
            thread_id,
            prompt,
            agent,
            mode,
            model,
            effort,
            project,
            unattended,
            role,
            teammate,
            emit,
            None,
            None,
            None,
            &[],
            None,
        )
        .await
    }

    /// [`Api::run_agent`]; `resume` (the timed resume of a turn a usage limit ended) goes on with the run it continues,
    /// a placed one too. `sent_for`: a message the app queued, who queued it and the run it was sent for
    /// ([`sequence_core::approval::Origin`]): its turn keeps that run's seat, and a friend's never goes to a linked
    /// computer, which takes what it is sent as the owner's own.
    #[allow(clippy::too_many_arguments)]
    pub(crate) async fn run_agent_as(
        &self,
        thread_id: i64,
        prompt: String,
        agent: String,
        mode: Mode,
        model: Option<String>,
        effort: Option<String>,
        project: Option<String>,
        unattended: Option<bool>,
        role: Option<String>,
        teammate: Option<String>,
        emit: Emit,
        resume: Option<crate::chat::TimedResume>,
        sent_for: Option<(String, Option<sequence_core::approval::Origin>)>,
        picked: Option<crate::dm::Picked>,
        mentions: &[sequence_core::store::ThreadMention],
        claim: Option<crate::turn::ClaimedTurn<'_>>,
    ) -> R<()> {
        let (who, origin) = match sent_for {
            Some((w, o)) => (Some(w), o),
            None => (None, None),
        };
        let origin = origin.or_else(|| {
            (who.as_deref() == Some(crate::live::LEAD_WAKE_WHO))
                .then(sequence_core::approval::Origin::unknown)
        });
        let friend = origin.as_ref().is_some_and(|o| o.friend);
        let resumed = resume.is_some();
        let reply_mark = resume.and_then(|r| r.reply_mark);
        // Run here (T75): a thread routed to a linked computer runs its turn there, through that computer's
        // pilot; a pin whose Pilot row was deleted refuses plainly (665), never a quiet local turn.
        match self.run_route(thread_id) {
            route
                if reply_mark.is_some()
                    && !matches!(route, crate::peers::devices::RunRoute::Local) =>
            {
                return Err("Continue this run on its own computer.".into());
            }
            crate::peers::devices::RunRoute::Machine(_)
            | crate::peers::devices::RunRoute::Device(_)
                if friend =>
            {
                return Err(crate::turn::FRIEND_STAYS_HERE.into());
            }
            crate::peers::devices::RunRoute::Machine(d) => {
                let live = self
                    .live
                    .get()
                    .ok_or("Peer chats are not running on this computer.")?;
                let pick = crate::peers::devices::DevicePick {
                    provider: agent,
                    model,
                    effort,
                };
                crate::peers::commands::ask_machine(
                    live,
                    thread_id,
                    &d,
                    &crate::dm::with_picks(&prompt, picked.as_ref()),
                    mode,
                    pick,
                    None,
                )?;
                return Ok(());
            }
            crate::peers::devices::RunRoute::Device(t) => {
                let live = self
                    .live
                    .get()
                    .cloned()
                    .ok_or("Peer chats are not running on this computer.")?;
                let mode = crate::live::setup_mode(mode, t.approval);
                // The turn's own pick runs there, not the linked computer's Pilot default.
                let pick = crate::peers::devices::DevicePick {
                    provider: agent.clone(),
                    model: model.clone(),
                    effort: effort.clone(),
                };
                crate::peers::commands::ask_device_with(
                    &live,
                    thread_id,
                    &t,
                    &crate::dm::with_picks(&prompt, picked.as_ref()),
                    mode,
                    Some(&pick),
                    None,
                )?;
                return Ok(());
            }
            crate::peers::devices::RunRoute::Unlinked => {
                return Err("That computer is unlinked.".into());
            }
            crate::peers::devices::RunRoute::Elsewhere(name) => {
                return Err(crate::peers::devices::runs_elsewhere(&name));
            }
            crate::peers::devices::RunRoute::Local => {}
        }
        // Agents allowed (T76): a Pilot runs only where its sandbox lets it.
        if let Some(c) = &teammate {
            let reg = Self::run_models_for(self.live.get().map(std::sync::Arc::as_ref));
            let mut direct = None;
            let placed = {
                let found = {
                    let s = self.store.lock().unwrap_or_else(|e| e.into_inner());
                    s.sandbox_allows(c).map_err(|e| e.message)?;
                    // Where a Pilot runs is one fact (541): placed on a linked computer, its turn goes there through
                    // that computer's Pilot, never running here instead. `run_on` above stays the per-chat override.
                    match s.teammate(&c.to_lowercase()).map_err(e)? {
                        Some(t) => {
                            let p = s.pilot_place(&t).map_err(|e| e.message)?;
                            if t.device.is_none()
                                && (p == sequence_core::sandboxes::AUTO || p.starts_with("device:"))
                            {
                                // Route and sign the same pick as a local direct turn. Keep the original profile for the identity check.
                                let (mut effective, run) = crate::teammates::direct_turn_with(
                                    &s,
                                    &t.id,
                                    Some(thread_id),
                                    &reg,
                                )?;
                                effective.model = run.model;
                                effective.effort = run.effort;
                                direct = Some(effective);
                            }
                            let project =
                                s.thread(thread_id).ok().flatten().and_then(|t| t.project);
                            Some((t, p, project))
                        }
                        None => None,
                    }
                };
                // Auto asks the router outside the store's lock (item 4); none qualifies refuses.
                let found = match (found, self.live.get()) {
                    (Some((t, p, project)), Some(lv)) => {
                        let p = crate::peers::commands::resolve_place(
                            lv,
                            direct.as_ref().unwrap_or(&t),
                            p,
                            project.as_deref(),
                        )?;
                        Some((t, p))
                    }
                    // Fail closed: Auto with no run engine to ask has no computer to pick.
                    (Some((_, p, _)), None) if p == sequence_core::sandboxes::AUTO => {
                        return Err(
                            "Auto-route has no computer to pick: the run engine is not running."
                                .into(),
                        );
                    }
                    (Some((t, p, _)), None) => Some((t, p)),
                    (None, _) => None,
                };
                let s = self.store.lock().unwrap_or_else(|e| e.into_inner());
                match found {
                    Some((t, p)) => p
                        .strip_prefix("device:")
                        .map(|k| {
                            crate::peers::devices::placement(&s, k)
                                .map(|d| (d, t))
                                .ok_or("That computer is unlinked.")
                        })
                        .transpose()?,
                    None => None,
                }
            };
            if let (Some(_), true) = (&placed, friend) {
                return Err(crate::turn::FRIEND_STAYS_HERE.into());
            }
            if let Some((d, t)) = placed {
                let live = self
                    .live
                    .get()
                    .cloned()
                    .ok_or("Peer chats are not running on this computer.")?;
                crate::peers::commands::ask_pilot_on(
                    &live,
                    thread_id,
                    &d,
                    &t,
                    &crate::dm::with_picks(&prompt, picked.as_ref()),
                    mode,
                    direct.as_ref(),
                    None,
                )?;
                return Ok(());
            }
        }
        // A handoff from Settings > Agents or a thread (T70) moves this turn to the agent it named.
        let agent = crate::agents::handed_to(&self.store.lock().unwrap(), thread_id, agent);
        if !resumed {
            (self.store.lock().unwrap())
                .set_placed_run(thread_id, false)
                .map_err(e)?;
        }
        let turn = Turn {
            thread_id,
            prompt,
            agent,
            mode,
            model,
            effort,
            project,
            unattended: unattended.unwrap_or(false),
            role,
            peer: false,
            device: false,
            teammate,
            class: seq_usage::RunClass::ChatTurn,
        };
        use sequence_core::store::PromptOrigin;
        let source = match who.as_deref() {
            None if !mentions.is_empty() => PromptOrigin::Composer(mentions),
            author => PromptOrigin::Other(author),
        };
        // Only a direct local send can opt into a paid speed. Background and remote starts bypass this door.
        let direct = !resumed
            && who.is_none()
            && !turn.unattended
            && turn.role.is_none()
            && turn.teammate.is_none()
            && turn.model.is_some();
        crate::turn::start_checked_turn(
            self, turn, emit, None, None, source, origin, None, picked, None, direct, claim,
            reply_mark,
        )
        .await
    }

    /// "Switch now" on a paused thread's status row: continue on the agent the notice named, through the normal switch.
    pub fn thread_switch_now(thread_id: i64) {
        live::request_switch_now(thread_id);
    }

    /// The app's one "Fail over to another agent" switch (Settings, Agents), off until the person turns it on.
    pub fn failover_default_get(&self) -> R<bool> {
        self.store.lock().unwrap().failover_default().map_err(e)
    }

    /// Flip the app's switch: every project follows it.
    pub fn failover_default_set(&self, enabled: bool) -> R<bool> {
        let s = self.store.lock().unwrap();
        s.set_failover_default(enabled).map_err(e)?;
        Ok(enabled)
    }

    /// Per-project "Fail over to another agent": the project's own answer, else the app's switch.
    pub fn project_failover_get(&self, project: Option<String>) -> R<bool> {
        self.store
            .lock()
            .unwrap()
            .failover_enabled(&project_key(project))
            .map_err(e)
    }

    pub fn project_failover_set(&self, enabled: bool, project: Option<String>) -> R<bool> {
        let s = self.store.lock().unwrap();
        s.set_failover(&project_key(project), enabled).map_err(e)?;
        Ok(enabled)
    }

    /// The user's fallback order for the project: agent kinds, first to last (`null` until set: detection order).
    pub fn project_failover_order_get(&self, project: Option<String>) -> R<Option<Vec<String>>> {
        self.store
            .lock()
            .unwrap()
            .failover_order(&project_key(project))
            .map_err(e)
    }

    pub fn project_failover_order_set(
        &self,
        order: Option<Vec<String>>,
        project: Option<String>,
    ) -> R<Option<Vec<String>>> {
        let s = self.store.lock().unwrap();
        s.set_failover_order(&project_key(project.clone()), order.as_deref())
            .map_err(e)?;
        s.failover_order(&project_key(project)).map_err(e)
    }

    /// A project's Sequence worktrees: `[{thread_id, branch, path, head, missing}]`.
    pub async fn worktree_list(&self, project: String) -> R<Vec<sequence_core::worktree::Listed>> {
        if project.trim().is_empty() {
            return Err(NO_PROJECT.into());
        }
        let lv = live_of(self)?;
        crate::rt::spawn_blocking(move || {
            sequence_core::worktree::list(&lv.data, std::path::Path::new(&project))
        })
        .await
        .map_err(e)?
    }

    /// A side thread's worktree against its merge base, uncommitted changes included, with up to 256 KB of patch.
    pub async fn worktree_diff(&self, thread_id: i64) -> R<serde_json::Value> {
        worktree_call(self, thread_id, "diff", false).await
    }

    /// Merge a side thread's committed worktree: the project's gates first, then a fast-forward or a merge commit; merged,
    /// the worktree is removed.
    pub async fn worktree_merge(&self, thread_id: i64) -> R<serde_json::Value> {
        worktree_call(self, thread_id, "merge", false).await
    }

    /// Drop a side thread's worktree and branch. Uncommitted changes go only with `force`: the person's choice here, never
    /// the model's (the harness tool cannot force).
    pub async fn worktree_discard(
        &self,
        thread_id: i64,
        force: Option<bool>,
    ) -> R<serde_json::Value> {
        worktree_call(self, thread_id, "discard", force.unwrap_or(false)).await
    }

    /// Ship a side thread (#1237): asks once through the approval card, then commits what is left (with `message`, else
    /// the thread's title), pushes its own branch to `origin` (never forced) and runs `gh pr create --fill` when `gh` is
    /// signed in: `{branch, sha, pr, message}`. Without `gh` it is pushed with no PR. A Deny changes nothing.
    pub async fn worktree_ship(
        &self,
        thread_id: i64,
        message: Option<String>,
    ) -> R<serde_json::Value> {
        let lv = live_of(self)?;
        let path = std::ffi::OsString::from(seq_clis::app_path());
        lv.worktree_ship(thread_id, message, path).await.map_err(e)
    }

    /// A thread's pull request as `gh pr view` reads it now: `{state: open|draft|merged|closed, number, title, url,
    /// author, head, head_sha, base, additions, deletions, checks:[all,failed,pending], check_rows:[{name,state,url}],
    /// mergeable, merge_state, review, reviews:[{author,state,body}], created_at, body, mergeability}`,
    /// `{state:"none"}` when the session has none, `{state:"unknown", why}` when gh cannot answer. A read lands on
    /// the session row too.
    pub async fn thread_pr_status(&self, thread_id: i64) -> R<serde_json::Value> {
        let lv = live_of(self)?;
        let path = std::ffi::OsString::from(seq_clis::app_path());
        Ok(lv.thread_pr_status(thread_id, path).await)
    }

    /// Everything thread `thread_id`'s PR panel draws: `{status, detail, watch, merge}` (docs/CORE-API.md, "The PR
    /// panel").
    pub async fn thread_pr_panel(&self, thread_id: i64) -> R<serde_json::Value> {
        let lv = live_of(self)?;
        let path = std::ffi::OsString::from(seq_clis::app_path());
        Ok(lv.thread_pr_panel(thread_id, path).await)
    }

    /// Merge thread `thread_id`'s pull request at the `head` and `base` the panel showed, by the `method` its
    /// confirmation named, deleting its branch on GitHub with `delete_branch`, a choice made against the repository default `delete_branch_default`: the merge book's
    /// `{state, reason?, head, can_merge, method, delete_branch}` (docs/CORE-API.md, "The PR panel").
    #[allow(clippy::too_many_arguments)]
    pub async fn pr_merge(
        &self,
        thread_id: i64,
        url: String,
        head: String,
        base: String,
        method: sequence_core::worktree::MergeMethod,
        delete_branch: bool,
        delete_branch_default: bool,
    ) -> R<serde_json::Value> {
        let path = std::ffi::OsString::from(seq_clis::app_path());
        let ask = crate::pr_merge::Ask {
            head,
            base,
            method,
            delete_branch,
            delete_branch_default,
        };
        live_of(self)?.pr_merge(thread_id, url, ask, path).await
    }

    /// Mark thread `thread_id`'s draft pull request ready for review, then answer as `thread_pr_status` does.
    pub async fn pr_mark_ready(&self, thread_id: i64) -> R<serde_json::Value> {
        let lv = live_of(self)?;
        let path = std::ffi::OsString::from(seq_clis::app_path());
        lv.pr_mark_ready(thread_id, path).await
    }

    /// The log of the check whose page is `url`, on thread `thread_id`'s pull request: `{log}`.
    pub async fn pr_check_log(&self, thread_id: i64, url: String) -> R<serde_json::Value> {
        let lv = live_of(self)?;
        let path = std::ffi::OsString::from(seq_clis::app_path());
        lv.pr_check_log(thread_id, url, path).await
    }

    /// Thread `thread_id`'s checkpoints, newest first: its files as each turn found them.
    pub async fn thread_checkpoints(&self, thread_id: i64) -> R<serde_json::Value> {
        live_of(self)?.thread_checkpoints(thread_id).await
    }

    /// Put thread `thread_id`'s files back as checkpoint `id` held them; the answer names the checkpoint that undoes it.
    pub async fn thread_restore(&self, thread_id: i64, id: String) -> R<serde_json::Value> {
        live_of(self)?.thread_restore(thread_id, id).await
    }

    /// Watch (`on`) thread `thread_id`'s pull request and fix it, or stop: `{watching, verdict, fixes, head, tries,
    /// limit, log}`. Each verdict change is told in the chat (a `system` row) and as `thread://pr_watch`; a failed
    /// check, a conflict or a new review comment sends the thread's agent one follow-up, at most three per head
    /// commit (`crate::pr_watch`).
    pub async fn thread_pr_watch(&self, thread_id: i64, on: bool) -> R<serde_json::Value> {
        let lv = live_of(self)?;
        let path = std::ffi::OsString::from(seq_clis::app_path());
        lv.pr_watch_set(thread_id, on, path).await
    }

    /// Whether thread `thread_id`'s pull request is watched: `{watching, verdict, fixes, head, tries, limit, log}`.
    pub fn thread_pr_watch_state(&self, thread_id: i64) -> R<serde_json::Value> {
        Ok(live_of(self)?.pr_watch_state(thread_id))
    }

    /// Seed a chat that works on thread `thread_id`'s pull request (the pane's "Work on this"): a new listed
    /// thread in the PR's worktree folder or its project, the request's URL and last read state carried over
    /// (`threads.pr`, `pr_state`), its first message naming the request — number, title, url and branches as
    /// `gh pr view` last read them, else just the stored URL — so the agent it is sent to sees the request.
    /// `{thread_id, title, pr}`; an error when the thread has no request `gh` or the store knows of.
    pub async fn work_on_pr(&self, thread_id: i64) -> R<serde_json::Value> {
        let lv = live_of(self)?;
        let path = std::ffi::OsString::from(seq_clis::app_path());
        lv.work_on_pr(thread_id, path).await
    }
}

#[cfg(test)]
mod automation_repos_tests {
    use super::*;

    #[test]
    fn automation_repos_lists_the_work_trees_of_projects_and_linked_repos() {
        let root = std::env::temp_dir().join(format!("auto-repos-{}", std::process::id()));
        let (site, docs, plain) = (root.join("site"), root.join("docs"), root.join("plain"));
        for d in [
            site.join(".git"),
            site.join("web"),
            docs.join(".git"),
            plain.clone(),
        ] {
            std::fs::create_dir_all(d).unwrap();
        }
        let store = Store::memory_db().unwrap();
        assert!(
            automation_repos_for_store(&store).unwrap().is_empty(),
            "no projects, no repos"
        );
        let s = |p: &std::path::Path| p.to_string_lossy().into_owned();
        store
            .add_project("web", "Web", &s(&site.join("web")))
            .unwrap();
        store.add_project("plain", "Plain", &s(&plain)).unwrap();
        assert_eq!(
            automation_repos_for_store(&store).unwrap(),
            [s(&site)],
            "a project inside a repo lists the repo"
        );
        let ws = store.create_workspace("Team", "me").unwrap();
        crate::workspaces::link_in(
            &store,
            &ws.id,
            "me",
            sequence_core::workspaces::LinkKind::Repo,
            &s(&docs),
        )
        .unwrap();
        crate::workspaces::link_in(
            &store,
            &ws.id,
            "me",
            sequence_core::workspaces::LinkKind::Repo,
            &s(&site),
        )
        .unwrap();
        assert_eq!(
            automation_repos_for_store(&store).unwrap(),
            [s(&site), s(&docs)]
        );
        std::fs::remove_dir_all(root).ok();
    }
}

#[cfg(test)]
mod cli_version_tests {
    use super::*;
    use sequence_core::AgentEvent;
    use std::time::Duration;

    /// The deadline these tests give `--version`: a fake answers at once, but a loaded machine can take seconds to
    /// start a freshly written script, which the product's 3 s `VERSION_TIMEOUT` would count as no version.
    const PATIENT: Duration = Duration::from_secs(120);
    const HOUR: Duration = Duration::from_secs(3600);

    fn dir(tag: &str) -> std::path::PathBuf {
        let dir = std::env::temp_dir().join(format!("seq-minver-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    /// A fake `claude` in its own folder that prints `out` for `--version` (nothing and exit 1 when `None`).
    fn fake(tag: &str, out: Option<&str>) -> DetectedCli {
        let dir = dir(tag);
        #[cfg(windows)]
        let body = match out {
            Some(o) => format!("@echo off\r\necho {o}\r\n"),
            None => "@echo off\r\nexit /b 1\r\n".to_string(),
        };
        #[cfg(not(windows))]
        let body = match out {
            Some(o) => format!("#!/bin/sh\necho '{o}'\n"),
            None => "#!/bin/sh\nexit 1\n".to_string(),
        };
        script(&dir, &body)
    }

    /// A fake `claude` 2.0.3 that is slow (5 s) the first time it is asked and fast after, counting every call in
    /// `calls`.
    fn slow_once(tag: &str) -> (DetectedCli, std::path::PathBuf) {
        let dir = dir(tag);
        let (calls, slept) = (dir.join("calls"), dir.join("slept"));
        let (c, m) = (calls.display(), slept.display());
        #[cfg(windows)]
        let body = format!(
            "@echo off\r\necho x>> \"{c}\"\r\nif not exist \"{m}\" (echo x> \"{m}\" & ping -n 6 127.0.0.1 >nul)\r\necho 2.0.3 (Claude Code)\r\n"
        );
        #[cfg(not(windows))]
        let body = format!(
            "#!/bin/sh\necho x >> '{c}'\nif [ ! -e '{m}' ]; then touch '{m}'; sleep 5; fi\necho '2.0.3 (Claude Code)'\n"
        );
        (script(&dir, &body), calls)
    }

    /// A fake `claude` 2.0.3 that takes `secs` to answer, counting every call in the returned file.
    #[cfg(unix)]
    fn counting(tag: &str, secs: u32) -> (DetectedCli, std::path::PathBuf) {
        let dir = dir(tag);
        let calls = dir.join("calls");
        let body = format!(
            "#!/bin/sh\necho x >> '{}'\nsleep {secs}\necho '2.0.3 (Claude Code)'\n",
            calls.display()
        );
        (script(&dir, &body), calls)
    }

    #[cfg(unix)]
    #[test]
    fn an_agent_with_no_minimum_never_asks_its_cli() {
        let (d, file) = counting("nomin", 0);
        assert_eq!(seq_clis::min_version("nosuchagent"), None);
        assert_eq!(
            below_minimum_step_within("nosuchagent", &d.path, PATIENT, HOUR),
            None
        );
        assert_eq!(calls(&file), 0);
        // Control: the same file is asked for an agent that has a minimum.
        assert_below_minimum_row(below_minimum_step_within("claude", &d.path, PATIENT, HOUR));
        assert_eq!(calls(&file), 1);
    }

    #[cfg(unix)]
    #[test]
    fn the_read_does_not_hold_the_runtime_thread_that_starts_the_turn() {
        let (d, _) = counting("offrt", 3);
        // Both halves are one task: a read made on this thread would keep the 50 ms timer from firing for 3 s.
        let (step, ticked) = crate::rt::block_on(async {
            let t = std::time::Instant::now();
            tokio::join!(
                below_minimum_step_off_runtime("claude", &d.path, PATIENT, HOUR),
                async {
                    tokio::time::sleep(Duration::from_millis(50)).await;
                    t.elapsed()
                }
            )
        });
        assert_below_minimum_row(step);
        assert!(ticked < Duration::from_millis(1500), "{ticked:?}");
    }

    #[cfg(unix)]
    #[test]
    fn runs_that_start_together_ask_the_cli_once() {
        let (d, file) = counting("flight", 1);
        let gate = std::sync::Barrier::new(4);
        std::thread::scope(|sc| {
            for _ in 0..4 {
                sc.spawn(|| {
                    gate.wait();
                    assert_below_minimum_row(below_minimum_step_within(
                        "claude", &d.path, PATIENT, HOUR,
                    ));
                });
            }
        });
        assert_eq!(calls(&file), 1);
    }

    #[cfg(unix)]
    #[test]
    fn a_failed_read_that_ends_after_a_good_one_does_not_replace_it() {
        let (d, file) = slow_once("keep");
        std::thread::scope(|sc| {
            // The first probe is the slow one and gives up after 1 s. A script this fresh can fail to start at all
            // while another test forks: then it never counted a call, and it is asked again.
            let mut tries = 0;
            let timed_out = loop {
                let first = Duration::from_secs(1);
                let path = &d.path;
                let run = sc.spawn(move || {
                    below_minimum_step_within("claude", path, first, Duration::ZERO)
                });
                while calls(&file) == 0 && !run.is_finished() {
                    std::thread::sleep(Duration::from_millis(10));
                }
                if calls(&file) > 0 {
                    break run;
                }
                tries += 1;
                assert!(tries < 50, "the fake never started");
            };
            // A second run starts while it is still out, and reads the version.
            assert_below_minimum_row(below_minimum_step_within(
                "claude",
                &d.path,
                PATIENT,
                Duration::ZERO,
            ));
            assert_eq!(timed_out.join().unwrap(), None);
        });
        // The version that was read is what later runs get, without asking again.
        let asked = calls(&file);
        assert_below_minimum_row(below_minimum_step_within("claude", &d.path, PATIENT, HOUR));
        assert_eq!(calls(&file), asked);
    }

    #[test]
    fn the_product_deadline_is_3_s_and_a_failed_read_is_retried_after_60_s() {
        assert_eq!(seq_clis::VERSION_TIMEOUT, Duration::from_secs(3));
        assert_eq!(FAILED_READ_RETRY, Duration::from_secs(60));
    }

    /// `models_refresh` asks every found CLI for its version at once, not one after another, and a program file it has
    /// read (there, or for a run's below-minimum row) is not asked again.
    #[test]
    fn cli_versions_asks_every_cli_together_and_each_file_once() {
        let slow = |tag: &str, kind: &str| {
            let dir = dir(tag);
            let calls = dir.join("calls");
            #[cfg(windows)]
            let body = format!(
                "@echo off\r\necho x>> \"{}\"\r\nping -n 2 127.0.0.1 >nul\r\necho 2.0.3\r\n",
                calls.display()
            );
            #[cfg(not(windows))]
            let body = format!(
                "#!/bin/sh\necho x >> '{}'\nsleep 1\necho '2.0.3'\n",
                calls.display()
            );
            let mut d = script(&dir, &body);
            d.kind = kind.into();
            (d, calls)
        };
        let clis = [
            slow("together-a", "claude"),
            slow("together-b", "codex"),
            slow("together-c", "antigravity"),
        ];
        let found: Vec<DetectedCli> = clis.iter().map(|(d, _)| d.clone()).collect();
        let t = std::time::Instant::now();
        let v = cli_versions_within(&found, PATIENT);
        let took = t.elapsed();
        assert_eq!(v.len(), 3, "{v:?}");
        assert!(v.values().all(|v| v == "2.0.3"), "{v:?}");
        assert!(
            took < Duration::from_millis(2500),
            "read one after another: {took:?}"
        );
        assert_eq!(cli_versions_within(&found, PATIENT), v);
        let asked: Vec<usize> = clis.iter().map(|(_, c)| calls(c)).collect();
        assert_eq!(asked, [1, 1, 1]);
    }

    fn calls(file: &std::path::Path) -> usize {
        std::fs::read_to_string(file).map_or(0, |s| s.lines().count())
    }

    fn script(dir: &std::path::Path, body: &str) -> DetectedCli {
        let path = dir.join(if cfg!(windows) {
            "claude.cmd"
        } else {
            "claude"
        });
        std::fs::write(&path, body).unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).unwrap();
        }
        DetectedCli {
            kind: "claude".into(),
            name: "Claude Code".into(),
            path,
        }
    }

    fn assert_below_minimum_row(step: Option<AgentEvent>) {
        match step {
            Some(AgentEvent::Step { label, .. }) => assert_eq!(
                label,
                "Claude CLI 2.0.3 is below the supported 2.1.0; update with `claude update`"
            ),
            other => panic!("no below-minimum row: {other:?}"),
        }
    }

    #[test]
    fn low_version_is_below_minimum_and_every_run_gets_the_row() {
        let d = fake("low", Some("2.0.3 (Claude Code)"));
        let rows = cli_version_rows(std::slice::from_ref(&d), PATIENT);
        assert_eq!(rows[0].status, seq_clis::VersionStatus::BelowMinimum);
        assert_eq!(rows[0].version.as_deref(), Some("2.0.3"));
        assert_eq!(rows[0].update_hint.as_deref(), Some("claude update"));
        for _ in 0..2 {
            assert_below_minimum_row(below_minimum_step_within("claude", &d.path, PATIENT, HOUR));
        }
    }

    #[test]
    fn high_version_is_ok_and_no_version_is_unknown_without_a_row() {
        let high = fake("high", Some("2.1.4 (Claude Code)"));
        let mute = fake("mute", None);
        let rows = cli_version_rows(&[high.clone(), mute.clone()], PATIENT);
        assert_eq!(rows[0].status, seq_clis::VersionStatus::Ok);
        assert_eq!(rows[1].status, seq_clis::VersionStatus::Unknown);
        assert_eq!(rows[1].version, None);
        assert_eq!(
            below_minimum_step_within("claude", &high.path, PATIENT, HOUR),
            None
        );
        assert_eq!(
            below_minimum_step_within("claude", &mute.path, PATIENT, HOUR),
            None
        );
    }

    #[test]
    fn a_timed_out_read_is_retried_after_its_window_and_a_real_version_is_reused() {
        let (d, file) = slow_once("retry");
        // The first probe outlives its deadline: no version, no row.
        let short = Duration::from_millis(200);
        assert_eq!(
            below_minimum_step_within("claude", &d.path, short, HOUR),
            None
        );
        // Inside the retry window the failure is believed without asking the CLI again.
        let after_timeout = calls(&file);
        assert_eq!(
            below_minimum_step_within("claude", &d.path, PATIENT, HOUR),
            None
        );
        assert_eq!(calls(&file), after_timeout);
        // Once the window is over the next run asks again and gets the row.
        assert_below_minimum_row(below_minimum_step_within(
            "claude",
            &d.path,
            PATIENT,
            Duration::ZERO,
        ));
        let after_read = calls(&file);
        assert_eq!(after_read, after_timeout + 1);
        // Control: a real version is reused, whatever the retry window.
        assert_below_minimum_row(below_minimum_step_within(
            "claude",
            &d.path,
            PATIENT,
            Duration::ZERO,
        ));
        assert_eq!(calls(&file), after_read);
    }
}

#[cfg(test)]
mod worktree_start_tests {
    use super::*;
    use sequence_core::approval::ApprovalHub;
    use sequence_core::sync::Mutex;
    use std::sync::Arc;

    fn api() -> Api {
        Api {
            store: Arc::new(Mutex::new(Store::memory_db().unwrap())),
            trace_db_path: None,
            hub: ApprovalHub::new(Mode::Ask).0,
            socket: std::path::PathBuf::new(),
            runs: Arc::default(),
            events: Arc::new(crate::NoEvents),
            live: Default::default(),
        }
    }

    /// Round-3 council: New worktree on a plain folder (or none) is refused and makes no thread, instead of quietly
    /// starting a Local one the person did not pick.
    #[test]
    fn a_new_worktree_on_a_plain_folder_is_refused_and_makes_no_thread() {
        let api = api();
        let plain = std::env::temp_dir().join(format!("seq-wt-plain-{}", std::process::id()));
        std::fs::create_dir_all(&plain).unwrap();
        let folder = plain.to_string_lossy().into_owned();
        let before = api.store.lock().unwrap().threads().unwrap().len();
        let refused = api.create_thread(
            "t".into(),
            "claude".into(),
            None,
            Some(folder.clone()),
            Some(true),
        );
        assert!(refused.unwrap_err().contains("git repository"));
        assert!(
            api.create_thread("t".into(), "claude".into(), None, None, Some(true))
                .is_err(),
            "no folder at all"
        );
        assert_eq!(
            api.store.lock().unwrap().threads().unwrap().len(),
            before,
            "no thread was made"
        );
        // Local on the same folder still works.
        assert!(api
            .create_thread("t".into(), "claude".into(), None, Some(folder), None)
            .is_ok());
        let _ = std::fs::remove_dir_all(&plain);
    }
}

/// The store key of provider `kind`'s chosen program (still-open S6): one per provider, on this device's store.
fn program_key(kind: &str) -> String {
    format!("program.{kind}")
}

/// Where provider `kind`'s launch arguments are kept (Settings, Providers, "Launch arguments"), one line of text.
pub(crate) fn launch_args_key(kind: &str) -> String {
    format!("launch_args.{kind}")
}

/// Provider `kind`'s launch arguments as saved; none when unset or no longer valid.
pub(crate) fn launch_args_of(store: &Store, kind: &str) -> Vec<String> {
    store
        .kv(&launch_args_key(kind))
        .ok()
        .flatten()
        .and_then(|t| seq_providers::launch_args(&t).ok())
        .unwrap_or_default()
}

/// Points detection at every program the person chose (at boot, before the first turn).
pub fn load_program_paths(store: &Store) {
    for p in &sequence_core::providers::registry().providers {
        let chosen = store
            .kv(&program_key(&p.id))
            .ok()
            .flatten()
            .filter(|v| !v.is_empty());
        sequence_core::detect::set_program(&p.id, chosen.map(std::path::PathBuf::from));
    }
}

impl Api {
    /// The program provider `kind` runs through, when the person chose one (Providers' "Program path").
    pub fn provider_program(&self, kind: String) -> R<Option<String>> {
        let key = program_key(&kind);
        Ok(self
            .reads(move |s| s.kv(&key).map_err(e))?
            .filter(|v| !v.is_empty()))
    }

    /// Provider `kind`'s launch arguments as the person typed them (Providers' "Launch arguments"), blank for none.
    pub fn provider_launch_args(&self, kind: String) -> R<String> {
        Ok(launch_args_of(&self.store.lock().unwrap(), &kind).join(" "))
    }

    /// Saves provider `kind`'s launch arguments (T3 Code's "Additional CLI arguments passed on session start"): added
    /// after Sequence's own on each session it starts from now on. Checked by [`seq_providers::launch_args`]; a refused
    /// line saves nothing. Blank clears them. Returns what is saved.
    pub fn provider_launch_args_set(&self, kind: String, text: String) -> R<Vec<String>> {
        if !sequence_core::providers::registry()
            .providers
            .iter()
            .any(|p| p.id == kind)
        {
            return Err(format!("There is no provider called {kind}."));
        }
        let args = seq_providers::launch_args(&text)?;
        let s = self.store.lock().unwrap();
        if args.is_empty() {
            s.delete_kv(&launch_args_key(&kind)).map_err(e)?;
        } else {
            s.set_kv(&launch_args_key(&kind), &args.join(" "))
                .map_err(e)?;
        }
        Ok(args)
    }

    /// Provider `kind`'s environment variables (Providers' "Environment variables"): names, and plain values; a
    /// secret's value is never returned.
    pub fn provider_env(&self, kind: String) -> R<Vec<crate::provider_env::Var>> {
        Ok(crate::provider_env::list(
            &self.store.lock().unwrap(),
            &kind,
        ))
    }

    /// Sets provider `kind`'s variable `name` to `value`, or removes it (`None`): a secret's value (`secret`, or KEY,
    /// TOKEN, SECRET, PASSWORD, CREDENTIAL or AUTH in its name) goes to the OS credential store, never this device's
    /// store or a log.
    pub fn provider_env_set(
        &self,
        kind: String,
        name: String,
        value: Option<String>,
        secret: bool,
    ) -> R<()> {
        known_provider(&kind)?;
        crate::provider_env::set(
            &self.store.lock().unwrap(),
            &crate::connectors::Vault,
            &kind,
            &name,
            value.as_deref(),
            secret,
        )
    }

    /// Marks provider `kind`'s plain variable `name` a secret (the row's Secret switch): its value moves to the OS
    /// credential store and leaves this device's store.
    pub fn provider_env_secure(&self, kind: String, name: String) -> R<()> {
        known_provider(&kind)?;
        crate::provider_env::secure(
            &self.store.lock().unwrap(),
            &crate::connectors::Vault,
            &kind,
            &name,
        )
    }

    /// Points provider `kind` at `path` (T3 Code's per-provider binary path), or back at PATH (`None` or blank). The
    /// program must be a runnable file that answers `--version` within seq-clis' timeout: what it reports is returned,
    /// and nothing is saved when it does not answer.
    pub fn provider_program_set(&self, kind: String, path: Option<String>) -> R<Option<String>> {
        self.provider_program_set_within(kind, path, seq_clis::VERSION_TIMEOUT)
    }

    /// [`Api::provider_program_set`] with the `--version` wait given: a test's program answers on a machine its own
    /// gate is loading, so the test waits longer than a person would, and a person keeps seq-clis' timeout.
    pub(crate) fn provider_program_set_within(
        &self,
        kind: String,
        path: Option<String>,
        wait: std::time::Duration,
    ) -> R<Option<String>> {
        if !sequence_core::providers::registry()
            .providers
            .iter()
            .any(|p| p.id == kind)
        {
            return Err(format!("There is no provider called {kind}."));
        }
        let path = path.map(|p| p.trim().to_string()).filter(|p| !p.is_empty());
        let Some(path) = path else {
            self.store
                .lock()
                .unwrap()
                .delete_kv(&program_key(&kind))
                .map_err(e)?;
            sequence_core::detect::set_program(&kind, None);
            return Ok(None);
        };
        let full = match path.strip_prefix("~/") {
            Some(rest) => dirs_home().join(rest),
            None => std::path::PathBuf::from(&path),
        };
        if !full.is_absolute() || !full.is_file() {
            return Err(format!("No program at {path}. Give its full path."));
        }
        let version = seq_clis::read_version_within(&full, &[], wait)
            .ok_or_else(|| format!("{path} did not answer --version, so it was not saved."))?;
        let saved = full.to_string_lossy().into_owned();
        self.store
            .lock()
            .unwrap()
            .set_kv(&program_key(&kind), &saved)
            .map_err(e)?;
        sequence_core::detect::set_program(&kind, Some(full));
        Ok(Some(version))
    }
}

fn dirs_home() -> std::path::PathBuf {
    std::env::var_os("HOME")
        .map(std::path::PathBuf::from)
        .unwrap_or_default()
}

#[cfg(test)]
mod archive_source_tests {
    use super::*;
    use sequence_core::store::ArchiveSource;
    use sequence_core::sync::Mutex;
    use std::sync::Arc;

    struct Seen(Mutex<Vec<crate::Event>>);
    impl crate::Events for Seen {
        fn emit(&self, topic: &str, payload: serde_json::Value) {
            self.0.lock().unwrap().push((topic.to_string(), payload));
        }
    }

    /// The person's Archive says so in the store and on the event the app hears; the sweep's and a
    /// lead's tool's events name theirs.
    #[test]
    fn the_menus_archive_says_so_in_the_store_and_on_its_event() {
        let seen = Arc::new(Seen(Mutex::new(Vec::new())));
        let api = Api {
            store: Arc::new(Mutex::new(Store::memory_db().unwrap())),
            trace_db_path: None,
            hub: sequence_core::approval::ApprovalHub::new(Mode::Ask).0,
            socket: std::path::PathBuf::new(),
            runs: Arc::default(),
            events: seen.clone(),
            live: Default::default(),
        };
        let id = api
            .store
            .lock()
            .unwrap()
            .create_thread("Pricing check", "claude", None)
            .unwrap();
        assert!(
            api.thread_set_archived(id, true).unwrap(),
            "control: it archived"
        );
        assert_eq!(
            api.store.lock().unwrap().archive_sources(id).unwrap(),
            ["menu"]
        );
        let heard = seen
            .0
            .lock()
            .unwrap()
            .iter()
            .find(|(t, _)| t == "thread://archived")
            .cloned()
            .expect("the app hears it");
        assert_eq!(
            (heard.1["thread_id"].as_i64(), heard.1["source"].as_str()),
            (Some(id), Some("menu"))
        );
        assert_eq!(
            crate::archived_event(3, true, ArchiveSource::Sweep)["source"],
            "sweep"
        );
        assert_eq!(
            crate::archived_event(3, true, ArchiveSource::Tool)["source"],
            "mcp"
        );
    }
}

#[cfg(test)]
#[test]
fn brain_v2_status_tracks_cache_and_project_evidence() {
    use sequence_core::memlayers::{CodeAnchor, Layer, MemOpts, Origin, Place, Who};
    let dir = tempfile::tempdir().unwrap();
    let api = crate::tests::file_api(dir.path());
    let repo = dir.path().to_str().unwrap();
    let path = dir.path().join("api.rs");
    std::fs::write(&path, "original").unwrap();
    let t = {
        let s = api.store.lock().unwrap();
        let who = Who::Person("me".into());
        let place = Place {
            project: Some(repo.into()),
            ..Default::default()
        };
        let opts = MemOpts {
            origin: Origin {
                anchor: Some(CodeAnchor::capture(repo, "api.rs", None).unwrap()),
                ..Default::default()
            },
            ..Default::default()
        };
        s.mem_remember(&who, &place, Layer::Project, "Original API", &opts)
            .unwrap();
        s.mem_remember(
            &who,
            &place,
            Layer::Project,
            "Unanchored",
            &MemOpts::default(),
        )
        .unwrap();
        s.create_thread("a", "claude", None).unwrap()
    };
    assert_eq!(api.memory_recheck("elsewhere").unwrap().checked, 0);
    assert_eq!(api.memory_recheck(repo).unwrap().stale, 0);
    std::fs::remove_file(path).unwrap();
    let counts = api.memory_recheck(repo).unwrap();
    assert_eq!((counts.checked, counts.stale), (1, 1));
    let status = api.idle_compact_status(t).unwrap();
    assert!(!status.ready);
    assert_eq!(status.context_percent, 0);
    {
        let s = api.store.lock().unwrap();
        s.add_message(t, "user", "text", "fix it").unwrap();
        s.add_message(t, "assistant", "text", "done").unwrap();
        s.set_status(t, "done").unwrap();
        s.set_kv(&format!("thread.context.{t}"), "301/400").unwrap();
        assert!(s.compact_idle(t, 24_000, 75).unwrap());
    }
    let status = api.idle_compact_status(t).unwrap();
    assert!(status.ready);
    assert_eq!(status.context_percent, 75);
    assert_eq!(status.threshold_percent, crate::dream::idle_percent());
    api.store
        .lock()
        .unwrap()
        .add_message(t, "user", "text", "again")
        .unwrap();
    assert!(!api.idle_compact_status(t).unwrap().ready);
}
