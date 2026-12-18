//! A code review of a coding thread's changes (docs/CORE-API.md "Code review"): a reviewer on the agent and model the
//! person picks reads the thread's diff in a side thread of its own that only reads, and its reply becomes findings
//! kept with the thread ([`sequence_core::review`]). Fix selected sends the chosen findings to the thread's own agent as
//! one message, the way the person's own message goes.
use crate::live::{Guard, Live};
use crate::v2_bridge::V2PromptRequest;
use crate::{Api, R};
use sequence_core::approval::Mode;
use sequence_core::review::{self, Finding, Review, Reviewer, Scope, State, Status};
use sequence_core::store::ThreadStatus;
use sequence_core::worktree;
use serde::Serialize;
use serde_json::json;
use std::path::Path;
use std::sync::Arc;

/// How much of the diff the reviewer's prompt carries; it reads the rest from the files it names.
pub const PATCH_MAX: usize = 48 * 1024;
/// The side thread a review runs in.
pub const TITLE: &str = "Code review";
/// The event each change to a thread's review sends: `{thread}`.
pub const CHANGED: &str = "review://changed";
pub const NO_CHANGES: &str = "Nothing to review: this thread has no changes.";
pub const NO_GIT: &str = "Only a thread working in a git folder can be reviewed.";
pub const RUNNING: &str = "A review of this thread is already running.";
pub const STOPPED: &str = "The review stopped before it finished.";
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
    folder: String,
    within: String,
    summary: String,
    patch: String,
    cut: bool,
    files: Vec<String>,
}

/// Whether Nova itself holds `provider`'s runs to reads: Claude starts without its shell and edit tools and asks the hub
/// for every other call, and Codex runs in its read only sandbox. An ACP agent keeps its own settings and MCP servers,
/// which may grant a write Nova never sees asked, and Pi asks nothing, so neither is held.
pub(crate) fn holds_reads(provider: &str) -> bool {
    matches!(
        seq_providers::transport_for(provider),
        seq_providers::Transport::ClaudeStreamJson | seq_providers::Transport::CodexAppServer
    )
}

/// Why a review's side thread, or a thread under it, is not sent to a linked computer, whose agent Nova cannot hold to
/// reads.
pub(crate) const STAYS_HERE: &str =
    "A code review runs on this computer only: its threads are never sent to a linked computer.";

/// Why `agent` does not run in a review's side thread or under it ([`sequence_core::review::under_review`]).
pub(crate) fn not_held(agent: &str) -> String {
    format!("{agent} cannot be held to reads, so it does not run in a code review.")
}

/// Where `thread` runs, as a review must know it before it touches anything: on this computer, in its folder here (`None`
/// when it has none). Refused for a copy of another computer's thread or a shared guest's
/// ([`crate::peers::thread_files::local_folder`]), a side thread sent to a linked computer (its receipt, or the
/// destination kept after the receipt is pruned: [`sequence_core::sessions::check_local_resume`]) and a thread pinned to
/// run on one (Run here, New on another computer). A store that cannot say refuses too.
pub(crate) fn runs_here(s: &sequence_core::Store, thread: i64) -> Result<Option<String>, String> {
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

/// Who may run in `thread` when it is a review's side thread or under one ([`review::under_review`], which a store
/// error answers yes): a run on this computer ([`runs_here`]) on an agent Nova holds to reads ([`holds_reads`]).
/// `here` is false for a turn that would go to a linked computer, refused whatever its agent. Ok: whether `thread` is
/// under a review (a thread under none is not judged).
pub(crate) fn seat(
    s: &sequence_core::Store,
    thread: i64,
    agent: &str,
    here: bool,
) -> Result<bool, String> {
    if !review::under_review(s, thread) {
        return Ok(false);
    }
    if !here {
        return Err(STAYS_HERE.into());
    }
    runs_here(s, thread)?;
    if !holds_reads(agent) {
        return Err(not_held(agent));
    }
    Ok(true)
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

// A thread can move. Earlier findings belong to the folder where the reviewer ran.
fn load_review(s: &sequence_core::Store, thread: i64, allowed_top: Option<&Path>) -> R<Review> {
    let r = review::load(s, thread)?;
    if let (Some(top), Some(run)) = (allowed_top, r.run_thread) {
        if runs_here(s, run)?.as_deref().map(Path::new) != Some(top) {
            return Err(crate::live::FRIEND_FOLDER_REFUSED.into());
        }
    }
    Ok(r)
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

    /// Thread `thread`'s review. One kept as running that this app is not running stopped with the app before it.
    pub fn review_view(&self, thread: i64, allowed_top: Option<&Path>) -> Result<View, String> {
        let mut r = load_review(&self.store.guard(), thread, allowed_top)?;
        if r.state == State::Running && !self.reviews.guard().contains(&thread) {
            r.fail(STOPPED.into(), r.at_ms);
        }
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
            folder: top.to_string_lossy().into_owned(),
            within,
            summary,
            patch: d.patch,
            cut: d.patch_truncated,
            files: d.files.into_iter().map(|f| f.path).collect(),
        })
    }

    /// Start a review of `thread`'s changes on `pick` (the suggested reviewer when it names no agent), in a side thread
    /// of its own whose every run only reads. One review of a thread runs at a time.
    pub async fn review_start(
        self: &Arc<Self>,
        thread: i64,
        pick: Reviewer,
        allowed_top: Option<&Path>,
    ) -> Result<View, String> {
        // Fix selected reserves the turn before its status changes. Hold the same reservation through the snapshot.
        let _start = self
            .api()
            .ok_or(STOPPED)?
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
        if !self.reviews.guard().insert(thread) {
            return Err(RUNNING.into());
        }
        match self.begin_review(thread, reviewer, allowed_top).await {
            Ok(()) => self.review_view(thread, allowed_top),
            Err(why) => {
                self.reviews.guard().remove(&thread);
                Err(why)
            }
        }
    }

    async fn begin_review(
        self: &Arc<Self>,
        thread: i64,
        reviewer: Reviewer,
        allowed_top: Option<&Path>,
    ) -> Result<(), String> {
        let live = self.clone();
        let change = crate::rt::spawn_blocking(move || live.change_of(thread))
            .await
            .map_err(|e| e.to_string())??;
        // The folder may have changed while the owner was deciding.
        if allowed_top.is_some_and(|top| top != Path::new(&change.folder)) {
            return Err(crate::live::FRIEND_FOLDER_REFUSED.into());
        }
        let (run, prompt, earlier) = {
            let s = self.store.guard();
            let mut r = load_review(&s, thread, allowed_top)?;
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
            let run = s
                .create_thread_as(
                    TITLE,
                    &reviewer.provider,
                    Some(thread),
                    "chat",
                    Some(&change.folder),
                )
                .map_err(|e| e.to_string())?;
            review::mark_run(&s, run, thread)?;
            r.within = change.within.clone();
            r.begin(
                reviewer.clone(),
                run,
                change.summary,
                crate::routines::now_ms(),
            );
            review::save(&s, thread, &r)?;
            (run, prompt, earlier)
        };
        self.emit_review(thread);
        self.spawn_review(thread, run, reviewer, change.folder, prompt, earlier);
        Ok(())
    }

    /// The reviewer's turn in side thread `run`, unattended; its end keeps what it found ([`end_review`]).
    fn spawn_review(
        self: &Arc<Self>,
        thread: i64,
        run: i64,
        reviewer: Reviewer,
        folder: String,
        prompt: String,
        earlier: Vec<String>,
    ) {
        let live = self.clone();
        crate::rt::spawn(async move {
            let Some(app) = live.api() else {
                live.end_review(thread, Err(STOPPED.into()));
                return;
            };
            let events = live.events.clone();
            let emit: crate::Emit = Arc::new(move |event| {
                let _ = events.send(
                    "thread://event",
                    json!({ "thread_id": run, "event": event }),
                );
                true
            });
            let turn = crate::Turn {
                thread_id: run,
                prompt,
                agent: reviewer.provider,
                mode: Mode::Ask,
                model: reviewer.model,
                effort: reviewer.effort,
                project: Some(folder),
                unattended: true,
                role: None,
                peer: false,
                device: false,
                teammate: None,
                class: seq_usage::RunClass::Child,
            };
            let ended = live.clone();
            let on_end: Box<dyn FnOnce(Option<seq_providers::failover::Outcome>) + Send> =
                Box::new(move |outcome| {
                    let finished =
                        matches!(outcome, Some(seq_providers::failover::Outcome::Finished));
                    crate::rt::spawn_blocking(move || {
                        let reply = if finished {
                            let text = crate::leave::last_reply(&ended.store.guard(), run);
                            let earlier: Vec<&str> = earlier.iter().map(String::as_str).collect();
                            review::parse_reply(&text, &earlier)
                        } else {
                            Err(NOT_FINISHED.into())
                        };
                        ended.end_review(thread, reply);
                    });
                });
            if let Err(e) = crate::start_turn(&app, turn, emit, Some(on_end)).await {
                live.end_review(thread, Err(format!("The review could not start: {e}")));
            }
        });
    }

    /// Keep what a review of `thread` gave: its findings, or why it gave none.
    fn end_review(&self, thread: i64, reply: Result<review::Reply, String>) {
        {
            let s = self.store.guard();
            if let Ok(mut r) = review::load(&s, thread) {
                let now = crate::routines::now_ms();
                match reply {
                    Ok(reply) => r.finish(reply, now),
                    Err(why) => r.fail(why, now),
                }
                let _ = review::save(&s, thread, &r);
            }
        }
        self.reviews.guard().remove(&thread);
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
    /// `code_review`: the thread's review.
    pub fn code_review(&self, thread: i64) -> R<View> {
        crate::live_of(self)?.review_view(thread, None)
    }

    /// `code_review.start`: review the thread's changes on `pick`, else on the suggested reviewer when it names no agent.
    pub async fn code_review_start(&self, thread: i64, pick: Reviewer) -> R<View> {
        crate::live_of(self)?.review_start(thread, pick, None).await
    }

    /// `code_review.fix`: the chosen findings as one message to the agent the thread runs on now, on its model and
    /// effort (`Store::thread_side`), sent as the person's own message is (that agent's permission mode), then marked as
    /// being fixed. Refused while the agent works.
    pub fn code_review_fix(&self, thread: i64, ids: Vec<String>) -> R<View> {
        let live = crate::live_of(self)?;
        if live.reviews.guard().contains(&thread) {
            return Err(RUNNING.into());
        }
        let (r, folder, side) = {
            let s = live.store.guard();
            idle(&s, thread)?;
            let r = review::load(&s, thread)?;
            let side = (s.thread_side(thread).map_err(|e| e.to_string())?)
                .filter(|side| !side.agent.is_empty());
            let folder = runs_here(&s, thread)?.ok_or(NO_GIT)?;
            (r, folder, side)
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
        self.v2_send_prompt(V2PromptRequest {
            provider,
            thread_id: Some(thread.to_string()),
            project: None,
            machine: None,
            model,
            effort,
            text,
            worktree: false,
            permission_mode: None,
        })?;
        live.review_set(thread, &ids, Status::Fixing)?;
        live.review_view(thread, None)
    }

    /// `code_review.dismiss`: set the chosen findings aside.
    pub fn code_review_dismiss(&self, thread: i64, ids: Vec<String>) -> R<View> {
        let live = crate::live_of(self)?;
        live.review_set(thread, &ids, Status::Dismissed)?;
        live.review_view(thread, None)
    }
}

#[cfg(test)]
mod tests;
