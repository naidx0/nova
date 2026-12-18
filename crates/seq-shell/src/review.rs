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
    if s.is_review_thread(thread).map_err(crate::e)? {
        if s.kv(&crate::peers::devices::run_on_key(thread))
            .map_err(crate::e)?
            .is_some_and(|k| !k.trim().is_empty())
        {
            return Err(STAYS_HERE.into());
        }
    } else {
        runs_here(s, thread)?;
    }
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
    fn review_view(&self, thread: i64) -> Result<View, String> {
        let mut r = review::load(&self.store.guard(), thread)?;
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
    async fn review_start(self: &Arc<Self>, thread: i64, pick: Reviewer) -> Result<View, String> {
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
        match self.begin_review(thread, reviewer).await {
            Ok(()) => self.review_view(thread),
            Err(why) => {
                self.reviews.guard().remove(&thread);
                Err(why)
            }
        }
    }

    async fn begin_review(self: &Arc<Self>, thread: i64, reviewer: Reviewer) -> Result<(), String> {
        let live = self.clone();
        let change = crate::rt::spawn_blocking(move || live.change_of(thread))
            .await
            .map_err(|e| e.to_string())??;
        let (run, prompt, earlier) = {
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
            let run = s
                .create_thread_as(
                    TITLE,
                    &reviewer.provider,
                    Some(thread),
                    "review",
                    Some(&change.folder),
                )
                .map_err(|e| e.to_string())?;

            r.within = change.within.clone();
            r.begin(
                reviewer.clone(),
                run,
                change.summary,
                crate::routines::now_ms(),
            );
            if let Err(why) = review::save(&s, thread, &r) {
                let _ = s.discard_thread(run);
                return Err(why);
            }
            (run, prompt, earlier)
        };
        self.emit_review(thread);
        let live = self.clone();
        crate::rt::spawn(async move {
            let reply = live
                .review_reply(run, reviewer, change.folder, prompt)
                .await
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
            live.end_review(thread, run, reply);
        });
        Ok(())
    }

    /// A single provider session, outside the chat event pump, history, run log and share tap.
    async fn review_reply(
        self: &Arc<Self>,
        run: i64,
        reviewer: Reviewer,
        folder: String,
        prompt: String,
    ) -> R<String> {
        use seq_providers::AgentEvent;
        let app = self.api().ok_or(STOPPED)?;
        let agent = &reviewer.provider;
        let program = self.program_for(agent).ok_or(NO_REVIEWER)?;
        let extra = match (
            sequence_core::providers::registry().provider(agent),
            reviewer.model.as_deref(),
        ) {
            (Some(p), Some(m)) => p.args(m, reviewer.effort.as_deref()),
            _ => vec![],
        };
        let id = app.runs.run_id(run, agent);
        let mut start = app.runs.reserve_start(run).map_err(|_| NOT_FINISHED)?;
        let mut stop = start.watch(&id);
        self.hub.set_run_mode(&id, Mode::Ask);
        let guard = self.run_guard(&id);
        let mut session = self
            .open_in(agent, program, run, &id, 0, extra, Some(folder.into()))
            .await
            .map_err(|_| NOT_FINISHED)?;
        let read = async {
            session.prompt(&prompt).await.map_err(|_| NOT_FINISHED)?;
            while let Some(event) = session.events().recv().await {
                match event {
                    AgentEvent::Text { delta } => {
                        let mut runs = self.review_text.guard();
                        let text = runs.entry(run).or_default();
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
        let result = tokio::select! {
            _ = &mut stop => Err(STOPPED),
            done = tokio::time::timeout(std::time::Duration::from_secs(600), read) => done.unwrap_or(Err(NOT_FINISHED)),
        };
        session.close().await;
        guard.finish().await;
        let text = self.review_text.guard().remove(&run).unwrap_or_default();
        result?;
        Ok(text)
    }

    fn end_review(&self, thread: i64, run: i64, reply: Result<review::Reply, String>) {
        {
            let s = self.store.guard();
            if let Ok(mut r) = review::load(&s, thread) {
                let now = crate::routines::now_ms();
                match reply {
                    Ok(reply) => r.finish(reply, now),
                    Err(why) => r.fail(why, now),
                }
                if let Err(err) = s.review_end(thread, run, &r) {
                    eprintln!("Could not finish review: {err}");
                }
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
    /// Watch can read the current reply. The prompt and patch are never part of the page.
    pub fn review_messages(&self, run: i64) -> R<Vec<sequence_core::store::Message>> {
        let live = crate::live_of(self)?;
        let Some(thread) = live.store.guard().review_thread(run).map_err(crate::e)? else {
            return Ok(vec![]);
        };
        let Some(body) = live.review_text.guard().get(&run).cloned() else {
            return Ok(vec![]);
        };
        Ok(vec![sequence_core::store::Message {
            id: 1,
            thread_id: run,
            role: "agent".into(),
            kind: "text".into(),
            body: json!({"type":"text","delta":body}).to_string(),
            created_at: thread.updated_at,
            run_id: None,
        }])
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
            if live.reviews.guard().contains(&thread) {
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
