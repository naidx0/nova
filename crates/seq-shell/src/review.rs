//! A code review of a coding thread's changes (docs/CORE-API.md "Code review"): a reviewer on the agent and model the
//! person picks reads the thread's diff in an ephemeral read-only session, and its reply becomes findings
//! kept with the thread ([`sequence_core::review`]). Fix selected sends the chosen findings to the thread's own agent as
//! one message, the way the person's own message goes.
use crate::live::{Guard, Live};
use crate::v2_bridge::V2PromptRequest;
use crate::{Api, R};
use sequence_core::review::{self, Finding, Review, Reviewer, Scope, State, Status};
use sequence_core::store::ThreadStatus;
use sequence_core::worktree;
use serde::Serialize;
use serde_json::json;
use std::path::Path;
use std::sync::Arc;

/// How much of the diff the reviewer's prompt carries; it reads the rest from the files it names.
pub const PATCH_MAX: usize = 48 * 1024;
/// The event each change to a thread's review sends: `{thread}`.
pub const CHANGED: &str = "review://changed";
pub const NO_CHANGES: &str = "Nothing to review: this thread has no changes.";
pub const NO_GIT: &str = "Only a thread working in a git folder can be reviewed.";
pub const RUNNING: &str = "A review of this thread is already running.";
const CANCELLED: &str = "Review cancelled.";
pub const NOT_FINISHED: &str = "The review did not finish, so it gave no findings.";
pub const NO_REVIEWER: &str =
    "No agent here can review. Add Claude Code or Codex in Settings, Providers.";
pub const WORKING: &str = "The thread's agent is still working. Try again once its turn ends.";

/// A thread's review as the app shows it, with the reviewer a new review starts on unless one is picked.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct View {
    #[serde(flatten)]
    pub review: Review,
    pub reviewers: Vec<String>,
    pub suggested: Option<Reviewer>,
}

/// What a review reads: where (the repository's top, where the diff's paths resolve), the thread folder's place in the
/// repository, a summary, the patch and every changed file.
struct Change {
    project: Option<String>,
    folder: String,
    within: String,
    summary: String,
    patch: String,
    cut: bool,
    files: Vec<String>,
}

/// Claude gets only Read, Glob and Grep. Codex runs in its read-only sandbox.
/// An ACP agent keeps its own settings and MCP servers,
/// which may grant a write Nova never sees asked, and Pi asks nothing, so neither is held.
pub(crate) fn holds_reads(provider: &str) -> bool {
    matches!(
        seq_providers::transport_for(provider),
        seq_providers::Transport::ClaudeStreamJson | seq_providers::Transport::CodexAppServer
    )
}

/// Where `thread` runs, as a review must know it before it touches anything: on this computer, in its folder here (`None`
/// when it has none). Refused for a copy of another computer's thread or a shared guest's
/// ([`crate::peers::thread_files::local_folder`]), a side thread sent to a linked computer (its receipt, or the
/// destination kept after the receipt is pruned: [`sequence_core::sessions::check_local_resume`]) and a thread pinned to
/// run on one (Run here, New on another computer). A store that cannot say refuses too.
fn runs_here(s: &sequence_core::Store, thread: i64) -> Result<Option<String>, String> {
    let folder = crate::peers::thread_files::local_folder(s, thread)?;
    let row = (s.thread(thread).map_err(|e| e.to_string())?).ok_or("That thread is gone.")?;
    sequence_core::sessions::check_local_resume(s, &row).map_err(|e| e.message)?;
    let pin = s
        .kv(&crate::peers::devices::run_on_key(thread))
        .map_err(|e| e.to_string())?;
    if pin.is_some_and(|k| !k.trim().is_empty()) {
        return Err(crate::peers::thread_files::NOT_LOCAL.into());
    }
    Ok(folder)
}

/// Whether `provider` can run a review: a chat agent Nova holds to reads ([`holds_reads`]).
fn can_review(provider: &str) -> bool {
    seq_providers::chat_runnable(provider) && holds_reads(provider)
}

/// The reviewer a new review starts on: another agent than the one that wrote the code, in `found` order; else the
/// writer's own on another of its models; else none.
fn pick_reviewer(
    writer: &str,
    model: &str,
    found: &[String],
    reg: &sequence_core::providers::Registry,
) -> Option<Reviewer> {
    if let Some(other) = found.iter().find(|k| *k != writer) {
        return Some(Reviewer {
            provider: other.clone(),
            model: None,
            effort: None,
        });
    }
    found.iter().any(|k| k == writer).then(|| Reviewer {
        provider: writer.to_string(),
        model: reg.provider(writer).and_then(|p| {
            p.models
                .iter()
                .find(|m| m.id != model && m.id != "default")
                .map(|m| m.id.clone())
        }),
        effort: None,
    })
}

fn idle(s: &sequence_core::Store, thread: i64) -> R<()> {
    let row = s
        .thread(thread)
        .map_err(|e| e.to_string())?
        .ok_or_else(|| format!("thread {thread} not found"))?;
    if ThreadStatus::parse(&row.status).is_none_or(ThreadStatus::is_working) {
        return Err(WORKING.into());
    }
    Ok(())
}

pub(crate) struct ActiveReview {
    reviewer: Reviewer,
    cancel: tokio::sync::watch::Sender<bool>,
}

impl Live {
    fn reviewers(&self) -> Vec<String> {
        self.cli_kinds()
            .into_iter()
            .filter(|k| can_review(k))
            .collect()
    }

    /// The reviewer a new review of `thread` starts on ([`pick_reviewer`]) among the agents here that can review.
    fn suggest_reviewer(&self, thread: i64, reviewers: &[String]) -> Option<Reviewer> {
        let side = self.store.guard().thread_side(thread).ok().flatten();
        let (writer, model) = side.map(|s| (s.agent, s.model)).unwrap_or_default();
        pick_reviewer(&writer, &model, reviewers, &Api::models_for(Some(self)))
    }

    fn review_view(&self, thread: i64) -> Result<View, String> {
        let r = {
            let s = self.store.guard();
            let mut r = review::load(&s, thread)?;
            // The snapshot is cancellable before there is a scope to persist.
            if let Some(active) = self.reviews.guard().get(&thread) {
                r.state = State::Running;
                r.reviewer = Some(active.reviewer.clone());
                r.error = None;
            }
            r
        };
        let reviewers = self.reviewers();
        Ok(View {
            review: r,
            suggested: self.suggest_reviewer(thread, &reviewers),
            reviewers,
        })
    }

    fn emit_review(&self, thread: i64) {
        let _ = self
            .events
            .send(CHANGED, json!({ "thread": thread.to_string() }));
    }

    /// What `thread` changed: its worktree's branch against the merge base, else its git folder against `HEAD`.
    /// Blocking (git).
    fn change_of(&self, thread: i64) -> Result<Change, String> {
        // A thread that runs on another computer changed its folder there: nothing of this disk is read for it, even at
        // the same path.
        let (local, recorded) = {
            let s = self.store.guard();
            let local = runs_here(&s, thread)?;
            idle(&s, thread)?;
            (local, s.thread_worktree(thread).map_err(|e| e.to_string())?)
        };
        let project = local.clone();
        let (d, folder, against) = match recorded {
            // Merged or discarded: what it changed is not in a folder any more.
            Some((dir, _)) if dir.is_empty() => return Err(NO_CHANGES.into()),
            Some(_) => {
                let wt = self.worktree_of(thread)?;
                let d = worktree::diff(&wt, PATCH_MAX)?;
                let at = (local.filter(|p| !p.trim().is_empty()))
                    .unwrap_or_else(|| wt.path.to_string_lossy().into_owned());
                (d, at, true)
            }
            None => {
                let folder = local.filter(|p| !p.trim().is_empty()).ok_or(NO_GIT)?;
                if !worktree::is_repo(Path::new(&folder)) {
                    return Err(NO_GIT.into());
                }
                (
                    worktree::folder_diff(Path::new(&folder), PATCH_MAX)?,
                    folder,
                    false,
                )
            }
        };
        if d.files.is_empty() {
            return Err(NO_CHANGES.into());
        }
        let summary = if against {
            format!("{} against {}", d.stat, d.into)
        } else {
            format!("{} on {}", d.stat, d.branch)
        };
        // The diff's paths are from the repository's top; the thread's folder may sit inside it.
        let within = worktree::subdir(Path::new(&folder))?
            .to_string_lossy()
            .replace('\\', "/");
        let top = worktree::toplevel(Path::new(&folder))?;
        Ok(Change {
            project,
            folder: top.to_string_lossy().into_owned(),
            within,
            summary,
            patch: d.patch,
            cut: d.patch_truncated,
            files: d.files.into_iter().map(|f| f.path).collect(),
        })
    }

    /// Only the snapshot reserves the writer. The review has its own cancellation handle.
    async fn review_start(self: &Arc<Self>, thread: i64, pick: Reviewer) -> Result<View, String> {
        // Fix selected reserves the turn before its status changes. Hold the same reservation through the snapshot.
        let _start = self
            .api()
            .ok_or(review::STOPPED)?
            .runs
            .reserve_start(thread)
            .map_err(|_| WORKING)?;
        let some = |v: Option<String>| v.filter(|v| !v.trim().is_empty());
        let reviewer = match some(Some(pick.provider)) {
            Some(provider) => Reviewer {
                provider,
                model: some(pick.model),
                effort: some(pick.effort),
            },
            None => self
                .suggest_reviewer(thread, &self.reviewers())
                .ok_or(NO_REVIEWER)?,
        };
        if !self.detected().iter().any(|d| d.kind == reviewer.provider) {
            return Err(format!(
                "{} is not set up on this computer.",
                reviewer.provider
            ));
        }
        if !can_review(&reviewer.provider) {
            return Err(format!(
                "{} cannot keep a run to reads, so it cannot review.",
                reviewer.provider
            ));
        }
        let (cancel, stop) = tokio::sync::watch::channel(false);
        {
            let mut reviews = self.reviews.guard();
            if reviews.contains_key(&thread) {
                return Err(RUNNING.into());
            }
            reviews.insert(
                thread,
                ActiveReview {
                    reviewer: reviewer.clone(),
                    cancel,
                },
            );
        }
        self.emit_review(thread);
        match self.begin_review(thread, reviewer, stop).await {
            Ok(()) => self.review_view(thread),
            Err(why) => {
                self.reviews.guard().remove(&thread);
                self.emit_review(thread);
                Err(why)
            }
        }
    }

    async fn begin_review(
        self: &Arc<Self>,
        thread: i64,
        reviewer: Reviewer,
        mut stop: tokio::sync::watch::Receiver<bool>,
    ) -> Result<(), String> {
        let live = self.clone();
        let cancel = stop.clone();
        let change = crate::rt::spawn_blocking(move || {
            sequence_core::process::cancellable(cancel, || live.change_of(thread))
        })
        .await
        .map_err(|e| e.to_string())?;
        if *stop.borrow() {
            {
                let s = self.store.guard();
                let mut r = review::load(&s, thread)?;
                r.state = State::Cancelled;
                r.error = None;
                r.at_ms = crate::routines::now_ms();
                review::save(&s, thread, &r)?;
                self.reviews.guard().remove(&thread);
            }
            self.emit_review(thread);
            return Ok(());
        }
        let change = change?;
        let (prompt, earlier) = {
            let s = self.store.guard();
            let mut r = review::load(&s, thread)?;
            let earlier: Vec<&Finding> = r.earlier();
            let prompt = review::reviewer_prompt(
                &Scope {
                    summary: &change.summary,
                    patch: &change.patch,
                    cut: change.cut,
                    files: &change.files,
                },
                &earlier,
            );
            let earlier: Vec<String> = earlier.iter().map(|f| f.id.clone()).collect();
            r.within = change.within;
            r.begin(reviewer.clone(), change.summary, crate::routines::now_ms());
            review::save(&s, thread, &r)?;
            (prompt, earlier)
        };
        self.emit_review(thread);
        let live = self.clone();
        crate::rt::spawn(async move {
            let reply = tokio::select! {
                biased;
                _ = stop.changed() => Err(CANCELLED.to_string()),
                result = tokio::time::timeout(std::time::Duration::from_secs(600),
                    live.review_reply(thread, reviewer, change.project, change.folder, prompt)) =>
                        result.unwrap_or_else(|_|Err(NOT_FINISHED.into())),
            }
            .and_then(|text| {
                let earlier: Vec<&str> = earlier.iter().map(String::as_str).collect();
                // Parser diagnostics may quote a field, value or ID copied from the patch.
                review::parse_reply(&text, &earlier).map_err(|why| {
                    let reason = if why.contains("missing field") {
                        "the reply has a missing field."
                    } else if why.starts_with(&format!("{} it resolves ", review::BAD_REPLY)) {
                        "the resolved finding IDs are invalid."
                    } else {
                        "the reply does not match the findings schema."
                    };
                    format!("{} {reason}", review::BAD_REPLY)
                })
            });
            live.end_review(thread, reply);
        });
        Ok(())
    }

    /// A single provider session, outside the chat event pump, history, run log and share tap.
    async fn review_reply(
        self: &Arc<Self>,
        thread: i64,
        reviewer: Reviewer,
        project: Option<String>,
        folder: String,
        prompt: String,
    ) -> R<String> {
        use seq_providers::{AgentEvent, SessionSpec};
        // Take the same unthreaded slot as seq_providers::open before resolving the parent.
        // A deleted or moved parent must not start a CLI after a long wait.
        let slot = self.review_slots.acquire_unthreaded().await;
        let agent = &reviewer.provider;
        let program = self.program_for(agent).ok_or(NO_REVIEWER)?;
        let (account, args) = self
            .review_account(thread, agent, reviewer.model.is_some())
            .map_err(|_| "The review account could not be opened.")?;
        {
            let s = self.store.guard();
            if runs_here(&s, thread).map_err(|_| NOT_FINISHED)? != project
                || review::load(&s, thread).map_err(|_| NOT_FINISHED)?.state != State::Running
            {
                return Err(NOT_FINISHED.into());
            }
        }
        let extra = match (
            Api::run_models_for(Some(self)).provider(agent),
            reviewer.model.as_deref(),
        ) {
            (Some(p), Some(m)) => p.args(m, reviewer.effort.as_deref()),
            _ => vec![],
        };
        let mut spec = SessionSpec::new(program, account);
        spec.cwd = folder.into();
        spec.args = seq_providers::start_args(agent, extra);
        spec.args.extend(args);
        spec.ephemeral = true;
        spec.codes_elsewhere = true;
        spec.mcp_strict = true;
        if agent == "claude" {
            spec.args
                .extend(["--strict-mcp-config", "--tools", "Read,Glob,Grep"].map(String::from));
            spec.settings =
                Some(json!({"disableAllHooks":true, "autoMemoryEnabled":false}).to_string());
        } else if agent == "codex" {
            // Older CLIs only recognize codex_hooks and warn but continue on unknown keys.
            spec.args.extend(
                [
                    "-c",
                    "features.hooks=false",
                    "-c",
                    "features.codex_hooks=false",
                    "-c",
                    "notify=[]",
                ]
                .map(String::from),
            );
        }
        self.require_provider(agent)?;
        spec.keepalive.push(Arc::new(slot));
        let mut session = seq_providers::open(spec).await.map_err(|_| NOT_FINISHED)?;
        let mut text = String::new();
        let read = async {
            self.require_provider(agent).map_err(|_| NOT_FINISHED)?;
            session.prompt(&prompt).await.map_err(|_| NOT_FINISHED)?;
            while let Some(event) = session.events().recv().await {
                match event {
                    AgentEvent::Text { delta, .. } => {
                        if text.len() + delta.len() > 1024 * 1024 {
                            return Err(NOT_FINISHED);
                        }
                        text.push_str(&delta);
                    }
                    AgentEvent::Done { .. } => return Ok(()),
                    AgentEvent::Approval { id, .. } => session
                        .respond(&id, seq_providers::Decision::Deny)
                        .await
                        .map_err(|_| NOT_FINISHED)?,
                    AgentEvent::Error { .. } | AgentEvent::Exit { .. } => return Err(NOT_FINISHED),
                    _ => {}
                }
            }
            Err(NOT_FINISHED)
        };
        let result = read.await;
        session.close().await;
        result?;
        Ok(text)
    }

    fn end_review(&self, thread: i64, reply: Result<review::Reply, String>) {
        {
            let s = self.store.guard();
            let cancelled = self
                .reviews
                .guard()
                .remove(&thread)
                .is_some_and(|active| *active.cancel.borrow());
            match review::load(&s, thread) {
                Ok(mut r) if r.state == State::Running => {
                    let now = crate::routines::now_ms();
                    if cancelled {
                        r.state = State::Cancelled;
                        r.at_ms = now;
                    } else {
                        match reply {
                            Ok(reply) => r.finish(reply, now),
                            Err(why) => r.fail(why, now),
                        }
                    }
                    if let Err(err) = review::save(&s, thread, &r) {
                        eprintln!("Could not finish review: {err}");
                    }
                }
                Ok(_) => {} // Deleted parent or recovery already ended the review.
                Err(err) => eprintln!("Could not load review: {err}"),
            }
        }
        self.emit_review(thread);
    }

    /// Set findings `ids` of `thread`'s review to `to`.
    fn review_set(&self, thread: i64, ids: &[String], to: Status) -> Result<(), String> {
        {
            let s = self.store.guard();
            let mut r = review::load(&s, thread)?;
            r.set(ids, to)?;
            review::save(&s, thread, &r)?;
        }
        self.emit_review(thread);
        Ok(())
    }
}

impl Api {
    /// Stop the review independently of any turn in the parent.
    pub fn code_review_cancel(&self, thread: i64) -> R<View> {
        let live = crate::live_of(self)?;
        if let Some(active) = live.reviews.guard().get(&thread) {
            active.cancel.send_replace(true);
        }
        live.review_view(thread)
    }

    /// `code_review`: the thread's review.
    pub fn code_review(&self, thread: i64) -> R<View> {
        crate::live_of(self)?.review_view(thread)
    }

    /// `code_review.start`: review the thread's changes on `pick`, else on the suggested reviewer when it names no agent.
    pub async fn code_review_start(&self, thread: i64, pick: Reviewer) -> R<View> {
        crate::live_of(self)?.review_start(thread, pick).await
    }

    /// `code_review.fix`: the chosen findings as one message to the agent the thread runs on now, on its model and
    /// effort (`Store::thread_side`), sent as the person's own message is (that agent's permission mode), then marked as
    /// being fixed. Refused while the agent works.
    pub fn code_review_fix(&self, thread: i64, ids: Vec<String>) -> R<View> {
        let live = crate::live_of(self)?;
        let (start, r, folder, side) = {
            let s = live.store.guard();
            // Exclude new snapshots from the findings read through path checks and turn launch.
            let start = self.runs.reserve_start(thread).map_err(|_| WORKING)?;
            if live.reviews.guard().contains_key(&thread) {
                return Err(RUNNING.into());
            }
            idle(&s, thread)?;
            let r = review::load(&s, thread)?;
            let side = (s.thread_side(thread).map_err(|e| e.to_string())?)
                .filter(|side| !side.agent.is_empty());
            let folder = runs_here(&s, thread)?.ok_or(NO_GIT)?;
            (start, r, folder, side)
        };
        let chosen = r.chosen(&ids)?;
        review::check_files(Path::new(&folder), &chosen)?;
        let text = review::fix_prompt(&chosen);
        // A side with no model recorded (a thread with no turn yet) runs on its agent's default, else its first model; an
        // agent with none listed sends as a message naming no agent does, on the thread's own.
        let reg = Api::models_for(Some(&live));
        let (provider, model, effort) = match side {
            Some(side) => {
                let model = Some(side.model)
                    .filter(|m| !m.trim().is_empty())
                    .or_else(|| {
                        let p = reg.provider(&side.agent)?;
                        let m = p.model("default").or_else(|| p.models.first())?;
                        Some(m.id.clone())
                    });
                match model {
                    Some(model) => (Some(side.agent), model, side.effort.unwrap_or_default()),
                    None => (None, String::new(), String::new()),
                }
            }
            None => (None, String::new(), String::new()),
        };
        self.submit_prompt(
            V2PromptRequest {
                provider,
                thread_id: Some(thread.to_string()),
                project: None,
                project_remote: None,
                machine: None,
                model,
                effort,
                text,
                mentions: vec![],
                worktree: false,
                permission_mode: None,
            },
            None,
            Some(start),
        )?
        .ok_or(WORKING)?;
        live.review_set(thread, &ids, Status::Fixing)?;
        live.review_view(thread)
    }

    /// `code_review.dismiss`: set the chosen findings aside.
    pub fn code_review_dismiss(&self, thread: i64, ids: Vec<String>) -> R<View> {
        let live = crate::live_of(self)?;
        live.review_set(thread, &ids, Status::Dismissed)?;
        live.review_view(thread)
    }
}

#[cfg(test)]
mod tests;
