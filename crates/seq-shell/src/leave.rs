//! "Leave this": the composer's message becomes a walk-away brief (`seqd brief`, in the app). It runs as a chat of its own, in
//! its own git worktree on a branch of its own, judged Auto with the ten-minute hold, and ends on a result card
//! (`bot_result`): Open diff, Merge into the branch the person is on, or Discard. Nothing is merged
//! or pushed by the run.
//!
//! Plan first: the first turn only reads and writes a plan (its agent starts without its shell and edit tools, so the CLI
//! refuses an edit itself) and ends on a plan card; the person's yes on that card (`leave_go`) starts the build turn in
//! the same copy, which ends on the result card.
use crate::live::Live;
use crate::{Api, R};
use sequence_core::approval::Mode;
use sequence_core::event::AgentEvent;
use sequence_core::store::ThreadStatus;
use sequence_core::Store;
use serde::Serialize;
use serde_json::{json, Value};
use std::path::Path;
use std::sync::Arc;

/// What the run is told when it works in its own copy.
const COPY_NOTE: &str = "You work in your own copy of the project, on a branch of its own. Edit files and run the \
project's tests there; do not commit, push or leave the copy. The person reads what you changed and decides.";

/// A note from the app in the run's chat, stored as the agent's own text like any reply.
fn say(s: &Store, thread: i64, text: &str) {
    let ev = AgentEvent::Text {
        delta: text.to_string(),
        phase: None,
    };
    if let Ok(body) = crate::json_to_string(&ev) {
        let _ = s.add_message(thread, "agent", "text", &body);
    }
}

const PLAN_FIRST: &str = "Write the plan first and stop. Read what you need, but do not edit or create any file and do \
not run anything that changes the project. Say the steps, the files you expect to touch and how you will check the work. \
The person reads the plan and says whether to build it.";

const GO_AHEAD: &str = "The person read your plan and said yes. Build it now, in your copy of the project, and finish the \
whole task.";

/// The plan card's own words when the plan turn did not finish, and when it left no plan. Otherwise the card's
/// text is the plan as the agent wrote it, which the chat already shows as the agent's reply.
pub const NOT_FINISHED: &str = "The run did not finish.";
pub const NO_PLAN: &str = "No plan came back.";

/// The person's yes on a plan, as their line in the run's chat reads.
pub const GO_WORD: &str = "Build it";

/// What the person said, from the prompt a walk-away turn stored as their message: the brief as they wrote it, or
/// [`GO_WORD`] for their yes on a plan. The stored prompt also carries the folder, the rules of the copy and the
/// checks, which are for the agent. `None`: the message is not a walk-away prompt, so it reads as written.
pub fn shown(body: &str) -> Option<String> {
    if !body.contains(COPY_NOTE) {
        return None;
    }
    if body.starts_with(GO_AHEAD) {
        return Some(GO_WORD.to_string());
    }
    // `brief_prompt` puts "Work in <folder>." right after the brief; the last one is its own.
    let brief = body.rfind("\n\nWork in ").map_or(body, |i| &body[..i]);
    Some(brief.trim().to_string())
}

/// The chat's name: the first line of what the person wrote.
fn title_of(text: &str) -> String {
    let line = text.lines().map(str::trim).find(|l| !l.is_empty());
    let line = line.unwrap_or("Walk-away task");
    match line.char_indices().nth(60) {
        Some((i, _)) => line[..i].trim_end().to_string(),
        None => line.to_string(),
    }
}

/// The agent the run uses: the one asked for when it can run in a chat here, else the first one that can.
fn pick_agent(live: &Live, asked: Option<&str>) -> Result<String, String> {
    let found = live.detected();
    let ok = |k: &str| found.iter().any(|d| d.kind == k) && seq_providers::chat_runnable(k);
    asked
        .filter(|a| ok(a))
        .map(str::to_string)
        .or_else(|| found.iter().map(|d| d.kind.clone()).find(|k| ok(k)))
        .ok_or_else(|| "No agent is installed that can run this.".to_string())
}

/// What the agent said at the end of its last turn: the text messages after its last tool or step.
fn last_reply(s: &Store, thread: i64) -> String {
    let msgs = s.messages(thread, 0, 5000).unwrap_or_default();
    let mut parts: Vec<String> = vec![];
    for m in msgs.iter().rev() {
        if m.role != "agent" || m.kind != "text" {
            if m.role == "agent" && m.kind == "report" {
                break;
            }
            if parts.is_empty() {
                continue;
            }
            break;
        }
        if let Ok(AgentEvent::Text { delta, .. }) = crate::json_from_str::<AgentEvent>(&m.body) {
            parts.push(delta);
        }
    }
    parts.reverse();
    parts.concat().trim().to_string()
}

/// Whether a plan card is waiting for the person's yes: the newest plan has no message of theirs after it.
fn plan_pending(s: &Store, thread: i64) -> bool {
    let msgs = s.messages(thread, 0, 5000).unwrap_or_default();
    let plan = msgs.iter().rposition(|m| {
        m.kind == "report"
            && crate::json_from_str::<Value>(&m.body)
                .is_ok_and(|v| v["leave_plan"]["thread_id"] == json!(thread))
    });
    plan.is_some_and(|i| !msgs[i..].iter().any(|m| m.role == "user"))
}

/// The plan turn ended: the plan, as written, goes on a card in the chat for the person to read and answer.
fn plan_ready(live: &Live, thread: i64, finished: bool) {
    let (agent, mut text) = {
        let s = live.store.lock().unwrap();
        let agent = s
            .thread(thread)
            .ok()
            .flatten()
            .map_or_else(|| "claude".to_string(), |t| t.agent);
        (agent, last_reply(&s, thread))
    };
    if !finished {
        let n = NOT_FINISHED;
        text = if text.is_empty() {
            n.into()
        } else {
            format!("{text}\n\n{n}")
        };
    }
    if text.is_empty() {
        text = NO_PLAN.into();
    }
    let card = json!({
        "type": "report",
        "agent": agent,
        "title": "Plan",
        "text": text,
        "leave_plan": { "thread_id": thread },
    });
    let _ = live
        .store
        .lock()
        .unwrap()
        .add_message(thread, "agent", "report", &card.to_string());
    let _ = live.events.send("leave://plan", &card);
}

/// One file the run changed, as the result card lists it.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct CopyFile {
    pub path: String,
    pub status: String,
    pub added: Option<u64>,
    pub removed: Option<u64>,
}

/// A check that ran at the end of the run (a gate the person set to run then), and how it went.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct CopyCheck {
    pub name: String,
    pub status: String,
}

/// What a walk-away run left, the card in its chat. Nothing in it is merged or pushed: Open diff, Merge into
/// `into` and Discard are the person's (the `worktree_diff`, `worktree_merge` and `worktree_discard` commands on
/// `thread_id`), and a push is not offered at all.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct CopyResult {
    pub thread_id: i64,
    pub branch: String,
    /// The branch checked out in the live folder, which Merge goes into.
    pub into: String,
    /// `ready` (committed on its branch), `uncommitted` (the run did not finish, or the commit failed), `unchanged` (it
    /// changed nothing and its copy was removed), `readonly` (it ran in the live folder and only read) or `gone` (merged
    /// or discarded).
    pub state: &'static str,
    pub files: Vec<CopyFile>,
    pub added: u64,
    pub removed: u64,
    pub stat: String,
    pub checks: Vec<CopyCheck>,
    /// What the run asked and was refused at once.
    pub declined: Vec<String>,
    pub note: Option<String>,
}

impl CopyResult {
    /// The card as the chat reads it: words, with the data under `bot_result` for the buttons.
    fn report(&self) -> Value {
        let mut lines = vec![];
        match self.state {
            "unchanged" => lines.push("It changed nothing, so its copy was removed.".to_string()),
            "readonly" => lines.push("It ran in your folder and only read.".to_string()),
            _ => lines.push(format!(
                "Changed {} on branch {} (merges into {}).",
                self.stat, self.branch, self.into
            )),
        }
        if !self.checks.is_empty() {
            let c: Vec<String> = self
                .checks
                .iter()
                .map(|c| format!("{} {}", c.name, c.status))
                .collect();
            lines.push(format!("Checks it ran: {}.", c.join(", ")));
        }
        if !self.declined.is_empty() {
            lines.push(format!(
                "Refused without asking: {}.",
                self.declined.join(", ")
            ));
        }
        if let Some(n) = &self.note {
            lines.push(n.clone());
        }
        json!({
            "type": "report",
            "agent": "claude",
            "title": "Result",
            "text": lines.join("\n\n"),
            "bot_result": self,
        })
    }
}

/// The copy of a walk-away run as it is now (blocking, git); `None` for a chat without one. It commits,
/// merges and removes nothing.
fn copy_result(live: &Live, thread: i64) -> Option<CopyResult> {
    let (dir, _) = live
        .store
        .lock()
        .unwrap()
        .thread_worktree(thread)
        .ok()
        .flatten()?;
    let mut r = CopyResult {
        thread_id: thread,
        // The branch it was made on (the prefix in force then), read from git's files; `seq/` once it is gone.
        branch: sequence_core::worktree::branch_at(std::path::Path::new(&dir)).unwrap_or_else(
            || {
                format!(
                    "{}{}",
                    sequence_core::worktree::BRANCH_PREFIX,
                    live.worktree_key(thread)
                )
            },
        ),
        into: String::new(),
        state: "gone",
        files: vec![],
        added: 0,
        removed: 0,
        stat: String::new(),
        checks: vec![],
        declined: vec![],
        note: None,
    };
    if let Ok(d) = live.worktree_action(thread, "diff", None, false, 0) {
        r.into = d["into"].as_str().unwrap_or_default().to_string();
        r.stat = d["stat"].as_str().unwrap_or_default().to_string();
        let files = d["files"].as_array().cloned().unwrap_or_default();
        r.files = files
            .iter()
            .map(|f| CopyFile {
                path: f["path"].as_str().unwrap_or_default().to_string(),
                status: f["status"].as_str().unwrap_or_default().to_string(),
                added: f["added"].as_u64(),
                removed: f["removed"].as_u64(),
            })
            .collect();
        r.added = r.files.iter().filter_map(|f| f.added).sum();
        r.removed = r.files.iter().filter_map(|f| f.removed).sum();
        r.state = if files.iter().any(|f| f["uncommitted"] == json!(true)) {
            "uncommitted"
        } else {
            "ready"
        };
    }
    let saved = live.store.lock().unwrap().latest_settle_summary(thread);
    if let Ok(Some(saved)) = saved {
        r.checks = saved
            .summary
            .checks
            .iter()
            .map(|c| CopyCheck {
                name: c.name.clone(),
                status: format!("{:?}", c.status).to_lowercase(),
            })
            .collect();
    }
    Some(r)
}

/// The run ended: commit what it changed on its own branch (the author is the repository's git config; nothing is
/// pushed), drop the copy when it changed nothing, and put the card in the chat. A run that did not finish is left
/// uncommitted for the person to read. A run in the live folder gets a card only when it was refused something. Blocking
/// (git).
fn finish_copy(live: &Live, thread: i64, finished: bool) {
    let declined = live.hub.take_declined(thread);
    let title = live
        .store
        .lock()
        .unwrap()
        .thread(thread)
        .ok()
        .flatten()
        .map(|t| t.title)
        .unwrap_or_default();
    let has_copy = live
        .store
        .lock()
        .unwrap()
        .thread_worktree(thread)
        .ok()
        .flatten()
        .is_some_and(|(dir, _)| !dir.is_empty());
    let mut note = None;
    if has_copy && finished {
        if let Err(e) = live.worktree_action(thread, "commit", Some(&title), false, 0) {
            note = Some(format!("Its changes could not be committed: {e}"));
        }
    }
    let Some(mut r) = copy_result(live, thread) else {
        return;
    };
    r.declined = declined;
    r.note = note;
    if !has_copy {
        r.state = "readonly";
        if r.declined.is_empty() {
            return;
        }
    } else if r.files.is_empty() && r.state != "gone" {
        // Nothing changed: the copy is clean and merged already, so it goes.
        live.wrap_up_worktree(thread);
        r.state = "unchanged";
    }
    if !finished {
        let n = NOT_FINISHED;
        r.note = Some(r.note.take().map_or(n.into(), |x| format!("{x} {n}")));
    }
    post_card(live, &r);
}

/// Store the card in the run's chat and tell the page.
fn post_card(live: &Live, r: &CopyResult) {
    let _ = live.store.lock().unwrap().add_message(
        r.thread_id,
        "agent",
        "report",
        &r.report().to_string(),
    );
    let _ = live.events.send("bots://result", r);
}

/// One unattended turn of the run, in the thread's worktree: the plan, which only reads ([`Live::plan_turns`]), or the
/// build. It ends on the plan card or the result card.
fn spawn_run(
    live: Arc<Live>,
    thread: i64,
    agent: String,
    folder: String,
    prompt: String,
    plan: bool,
) {
    if plan {
        live.plan_turns
            .lock()
            .expect("plan_turns: nothing panics while holding it")
            .insert(thread);
    }
    crate::rt::spawn(async move {
        let Some(app) = live.api() else {
            live.plan_turns
                .lock()
                .expect("plan_turns: nothing panics while holding it")
                .remove(&thread);
            return;
        };
        let events = live.events.clone();
        let emit: crate::Emit = Arc::new(move |event| {
            let _ = events.send(
                "thread://event",
                json!({ "thread_id": thread, "event": event }),
            );
            true
        });
        let turn = crate::Turn {
            thread_id: thread,
            prompt,
            agent,
            mode: if plan { Mode::Ask } else { Mode::Auto },
            model: None,
            effort: None,
            project: Some(folder),
            unattended: true,
            role: None,
            peer: false,
            device: false,
            teammate: None,
            class: seq_usage::RunClass::Brief,
        };
        let ended = live.clone();
        let on_end: Box<dyn FnOnce(Option<seq_providers::failover::Outcome>) + Send> =
            Box::new(move |outcome| {
                let finished = matches!(outcome, Some(seq_providers::failover::Outcome::Finished));
                ended
                    .plan_turns
                    .lock()
                    .expect("plan_turns: nothing panics while holding it")
                    .remove(&thread);
                crate::rt::spawn_blocking(move || {
                    if plan {
                        plan_ready(&ended, thread, finished)
                    } else {
                        finish_copy(&ended, thread, finished)
                    }
                });
            });
        if let Err(e) = crate::start_turn(&app, turn, emit, Some(on_end)).await {
            live.plan_turns
                .lock()
                .expect("plan_turns: nothing panics while holding it")
                .remove(&thread);
            {
                let s = app.store.lock().unwrap();
                say(&s, thread, &format!("This run could not start: {e}"));
                let _ = s.set_status(thread, "failed");
            }
            crate::rt::spawn_blocking(move || finish_copy(&live, thread, false));
        }
    });
}

/// Start the walk-away run for `text` in `project`. Returns its chat. Refused with a sentence before anything is made when
/// there is nothing to do, no project, no agent, or no git to copy: Auto never runs in the person's own folder.
pub async fn start(
    live: Arc<Live>,
    text: &str,
    project: &str,
    agent: Option<&str>,
    plan_first: bool,
) -> Result<i64, String> {
    let brief = text.trim();
    if brief.is_empty() {
        return Err("Write what to do first.".into());
    }
    if project.trim().is_empty() {
        return Err("Open a project first: Leave this works in its own copy of it.".into());
    }
    let agent = pick_agent(&live, agent)?;
    let folder = project.to_string();
    let repo = folder.clone();
    let is_repo =
        crate::rt::spawn_blocking(move || sequence_core::worktree::is_repo(Path::new(&repo)))
            .await
            .map_err(|e| e.to_string())?;
    if !is_repo {
        return Err("Leave this works in its own copy of the project, and this folder is not a git repository with a commit.".into());
    }
    let thread = live
        .store
        .lock()
        .unwrap()
        .create_thread_as(&title_of(brief), &agent, None, "chat", Some(&folder))
        .map_err(|e| e.to_string())?;
    let (lv, from) = (live.clone(), folder.clone());
    let made = crate::rt::spawn_blocking(move || lv.work_folder(thread, Some(Path::new(&from))))
        .await
        .map_err(|e| e.to_string())
        .and_then(|r| r);
    let dir = match made {
        Ok(Some(dir)) => dir,
        other => {
            let _ = live.store.lock().unwrap().discard_thread(thread);
            return Err(match other {
                Err(e) => format!("Its own copy of the project could not be made: {e}"),
                _ => "This folder has no git to copy.".into(),
            });
        }
    };
    let mut prompt = format!(
        "{}\n\n{COPY_NOTE}",
        seq_providers::brief::brief_prompt(brief, &dir)?
    );
    if plan_first {
        prompt = format!("{prompt}\n\n{PLAN_FIRST}");
    }
    spawn_run(live, thread, agent, folder, prompt, plan_first);
    Ok(thread)
}

/// The person's yes to a plan: the build turn, in the same copy. Refused when the chat has no plan waiting.
pub async fn go(live: Arc<Live>, thread: i64) -> Result<(), String> {
    let lv = live.clone();
    let (agent, folder, prompt, on_device) = crate::rt::spawn_blocking(move || {
        let (t, waiting) = {
            let s = lv.store.lock().unwrap();
            (s.thread(thread).ok().flatten(), plan_pending(&s, thread))
        };
        let t = t.ok_or("That chat is gone.")?;
        if !waiting || ThreadStatus::Running.is(&t.status) {
            return Err("There is no plan waiting for a yes.".to_string());
        }
        let folder = t.project.clone().unwrap_or_default();
        let dir = lv
            .work_folder(thread, None)?
            .ok_or("Its copy of the project is gone.")?;
        let prompt = format!(
            "{}\n\n{COPY_NOTE}",
            seq_providers::brief::brief_prompt(GO_AHEAD, &dir)?
        );
        // Run here (679): the build turn honors the chat's pin like a turn from the composer does —
        // a linked computer's Pilot takes it, a pin that outlived its Pilot refuses, and it is
        // never a quiet local run.
        let app = lv.api().ok_or("The self is still starting.")?;
        let on_device = match app.run_route(thread) {
            route @ (crate::peers::devices::RunRoute::Machine(_)
            | crate::peers::devices::RunRoute::Device(_)) => Some(route),
            crate::peers::devices::RunRoute::Unlinked => {
                return Err("That computer is unlinked.".into());
            }
            crate::peers::devices::RunRoute::Elsewhere(name) => {
                return Err(crate::peers::devices::runs_elsewhere(&name));
            }
            crate::peers::devices::RunRoute::Local => None,
        };
        Ok((t.agent, folder, prompt, on_device))
    })
    .await
    .map_err(|e| e.to_string())??;
    match on_device {
        Some(crate::peers::devices::RunRoute::Device(d)) => {
            let mode = crate::live::setup_mode(Mode::Auto, d.approval);
            crate::peers::commands::ask_device(&live, thread, &d, &prompt, mode)?;
            return Ok(());
        }
        Some(crate::peers::devices::RunRoute::Machine(d)) => {
            let pick = crate::peers::devices::DevicePick {
                provider: agent,
                model: None,
                effort: None,
            };
            crate::peers::commands::ask_machine(
                &live,
                thread,
                &d,
                &prompt,
                Mode::Auto,
                pick,
                None,
            )?;
            return Ok(());
        }
        None => {}
        _ => return Err("That computer is unavailable.".into()),
    }
    spawn_run(live, thread, agent, folder, prompt, false);
    Ok(())
}

impl Api {
    /// The composer's Leave this: the message as a brief, in its own copy of `project`. `plan_first`: a plan to read before it
    /// builds. Returns the chat the run is in.
    pub async fn leave_this(
        &self,
        text: String,
        project: Option<String>,
        agent: Option<String>,
        plan_first: Option<bool>,
    ) -> R<i64> {
        let live = self
            .live
            .get()
            .cloned()
            .ok_or("The self is still starting.")?;
        start(
            live,
            &text,
            project.as_deref().unwrap_or_default(),
            agent.as_deref(),
            plan_first.unwrap_or(false),
        )
        .await
    }

    /// The person's yes on a plan card: builds it, in the plan's copy, and ends on the result card.
    pub async fn leave_go(&self, thread_id: i64) -> R<()> {
        let live = self
            .live
            .get()
            .cloned()
            .ok_or("The self is still starting.")?;
        go(live, thread_id).await
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The person's line in a walk-away chat is what they wrote, not the prompt the agent got.
    #[test]
    fn the_stored_prompt_reads_as_what_the_person_said() {
        let dir = Path::new("/tmp/copy");
        let brief = "Fix the signup form.\n\nWork in small steps.";
        let first = format!(
            "{}\n\n{COPY_NOTE}",
            seq_providers::brief::brief_prompt(brief, dir).unwrap()
        );
        assert_eq!(
            shown(&first).as_deref(),
            Some(brief),
            "the brief as written, its own blank lines kept"
        );
        let planned = format!("{first}\n\n{PLAN_FIRST}");
        assert_eq!(shown(&planned).as_deref(), Some(brief));
        let go = format!(
            "{}\n\n{COPY_NOTE}",
            seq_providers::brief::brief_prompt(GO_AHEAD, dir).unwrap()
        );
        assert_eq!(shown(&go).as_deref(), Some(GO_WORD));
        assert_eq!(
            shown("Fix the signup form."),
            None,
            "an ordinary message reads as written"
        );
    }

    use sequence_core::approval::{ApprovalHub, HeldEvent};
    use sequence_core::detect::DetectedCli;
    use sequence_core::sync::Mutex;
    use std::path::PathBuf;

    /// A running app with the fake Claude as the only CLI, and the walk-away run Leave this started in the folder.
    struct Run {
        dir: PathBuf,
        folder: PathBuf,
        store: Arc<Mutex<Store>>,
        thread: i64,
        live: Arc<Live>,
        /// Each question a held run asked: its tool, and the milliseconds the hub gave for an answer.
        held: Arc<Mutex<Vec<(String, i64)>>>,
        _api: Arc<crate::Api>,
        _asks: tokio::sync::mpsc::UnboundedReceiver<sequence_core::asks::ApprovalRequest>,
    }

    const OLD: &str = "pub fn total() -> u32 {\n    1\n}\n";
    const NEW: &str = "pub fn total() -> u32 {\n    2\n}\n";

    fn fake_claude(dir: &Path, asks: &Path) -> PathBuf {
        let script = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../../tests/fixtures/fake-bins/fake-claude");
        let (path, body) = if cfg!(windows) {
            (
                dir.join("fake-claude.cmd"),
                format!(
                    "@echo off\r\nset FAKE_ASKS_FILE={}\r\npython \"{}\" %*\r\n",
                    asks.display(),
                    script.display()
                ),
            )
        } else {
            (
                dir.join("fake-claude"),
                format!(
                    "#!/bin/sh\nexport FAKE_ASKS_FILE='{}'\nexec python3 '{}' \"$@\"\n",
                    asks.display(),
                    script.display()
                ),
            )
        };
        std::fs::write(&path, body).unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).unwrap();
        }
        path
    }

    fn git(dir: &Path, args: &[&str]) -> String {
        let mut c = std::process::Command::new("git");
        sequence_core::process::hide_console(&mut c);
        let o = c
            .arg("-C")
            .arg(dir)
            .env(
                "GIT_CONFIG_GLOBAL",
                if cfg!(windows) { "NUL" } else { "/dev/null" },
            )
            .env("GIT_CONFIG_NOSYSTEM", "1")
            .args(args)
            .output()
            .expect("git must be installed to run these tests");
        assert!(
            o.status.success(),
            "git {args:?}: {}",
            String::from_utf8_lossy(&o.stderr)
        );
        String::from_utf8_lossy(&o.stdout).trim().to_string()
    }

    struct Booted {
        dir: PathBuf,
        folder: PathBuf,
        store: Arc<Mutex<Store>>,
        live: Arc<Live>,
        held: Arc<Mutex<Vec<(String, i64)>>>,
        api: Arc<crate::Api>,
        asked: tokio::sync::mpsc::UnboundedReceiver<sequence_core::asks::ApprovalRequest>,
    }

    /// The app a run starts in: the fake Claude as the only CLI, a folder with a README and a source file (a git
    /// repository when `git_repo`), and the calls the fake agent asks permission for. `{ROOT}` in a call is the
    /// folder the agent was started in and `{LIVE}` the run's own folder.
    fn boot(tag: &str, hold_ms: u64, git_repo: bool, calls: &Value) -> Booted {
        let dir = std::env::temp_dir().join(format!("seq-leave-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let folder = dir.join("work");
        std::fs::create_dir_all(folder.join("src")).unwrap();
        std::fs::write(folder.join("README.md"), "A small crate.\n").unwrap();
        std::fs::write(folder.join("src").join("lib.rs"), OLD).unwrap();
        if git_repo {
            git(&folder, &["init", "-q", "-b", "main"]);
            for (k, v) in [
                ("user.name", "Test Person"),
                ("user.email", "t@example.com"),
                ("commit.gpgsign", "false"),
                ("core.autocrlf", "false"),
            ] {
                git(&folder, &["config", k, v]);
            }
            git(&folder, &["add", "."]);
            git(&folder, &["commit", "-q", "-m", "init"]);
        }
        let asks = dir.join("asks.json");
        let live_dir = folder.to_string_lossy().replace('\\', "\\\\");
        let calls = calls.to_string().replace("{LIVE}", &live_dir);
        std::fs::write(&asks, calls).unwrap();
        let found = vec![DetectedCli {
            kind: "claude".into(),
            name: "claude".into(),
            path: fake_claude(&dir, &asks),
        }];
        let (hub, asked) = ApprovalHub::new(Mode::Auto);
        let held: Arc<Mutex<Vec<(String, i64)>>> = Arc::default();
        let log = held.clone();
        hub.on_held(move |e| {
            if let HeldEvent::Asked {
                request,
                deadline_ms,
            } = e
            {
                log.lock().unwrap().push((
                    request.tool.clone(),
                    deadline_ms - crate::routines::now_ms(),
                ));
            }
        });
        let store = Arc::new(Mutex::new(Store::memory_db().unwrap()));
        let runs = Arc::new(sequence_core::runs::RunRegistry::default());
        let live = Live::new_in(
            store.clone(),
            hub.clone(),
            runs.clone(),
            dir.join("approvals.sock"),
            dir.join("seqd-not-built.exe"),
            Arc::new(crate::NoEvents),
            dir.join("data"),
            dir.join("home"),
            Box::new(move || found.clone()),
        );
        live.set_unattended_hold_ms(hold_ms);
        let api = Arc::new(crate::Api {
            store: store.clone(),
            trace_db_path: None,
            hub: hub.clone(),
            socket: dir.join("approvals.sock"),
            runs,
            events: Arc::new(crate::NoEvents),
            live: std::sync::OnceLock::new(),
        });
        api.live.set(live.clone()).ok();
        live.api.set(Arc::downgrade(&api)).ok();
        Booted {
            dir,
            folder,
            store,
            live,
            held,
            api,
            asked,
        }
    }

    /// Leave this: the composer's message as a walk-away run in the booted folder (a git repository).
    async fn leave_with(
        tag: &str,
        hold_ms: u64,
        calls: Value,
        text: &str,
        plan_first: bool,
    ) -> Run {
        let b = boot(tag, hold_ms, true, &calls);
        let folder = b.folder.to_string_lossy().into_owned();
        let thread = start(b.live.clone(), text, &folder, Some("claude"), plan_first)
            .await
            .unwrap();
        Run {
            dir: b.dir,
            folder: b.folder,
            store: b.store,
            thread,
            live: b.live,
            held: b.held,
            _api: b.api,
            _asks: b.asked,
        }
    }

    impl Run {
        async fn until(&self, what: &str, mut ok: impl FnMut(&Run) -> bool) {
            let end = std::time::Instant::now() + std::time::Duration::from_secs(120);
            while !ok(self) {
                assert!(std::time::Instant::now() < end, "timed out: {what}");
                tokio::time::sleep(std::time::Duration::from_millis(25)).await;
            }
        }
        /// Everything the chat holds, one message a line.
        fn said(&self) -> String {
            self.store
                .lock()
                .unwrap()
                .messages(self.thread, 0, 500)
                .unwrap()
                .into_iter()
                .map(|m| format!("{}: {}", m.kind, m.body))
                .collect::<Vec<_>>()
                .join("\n")
        }
        fn status(&self) -> String {
            self.store
                .lock()
                .unwrap()
                .thread(self.thread)
                .unwrap()
                .unwrap()
                .status
        }
        /// The question of this chat the hub holds for the person, if it holds one.
        fn asking(&self) -> Option<sequence_core::asks::ApprovalRequest> {
            self.live.hub.pending_requests().into_iter().find(|q| {
                sequence_core::runs::thread_id_from_run_id(&q.run_id) == Some(self.thread)
            })
        }
        /// The person's Stop, as the app's `stop_agent` does for the chat.
        fn stop(&self) {
            self._api.runs.stop_thread(self.thread);
        }
        fn tool_is(&self, tool: &str) -> bool {
            self.asking().is_some_and(|q| q.tool == tool)
        }
        fn git(&self, dir: &Path, args: &[&str]) -> String {
            git(dir, args)
        }
        fn source(&self) -> String {
            std::fs::read_to_string(self.folder.join("src").join("lib.rs")).unwrap()
        }
        /// The person's Merge or Discard button, through the command the page calls.
        async fn act(&self, action: &'static str) -> Value {
            let app = self._api.clone();
            crate::worktree_call(&app, self.thread, action, false)
                .await
                .unwrap()
        }
        /// The newest result card in the chat, as the chat stores it.
        fn card(&self) -> Value {
            let s = self.store.lock().unwrap();
            let m = s
                .messages(self.thread, 0, 500)
                .unwrap()
                .into_iter()
                .rfind(|m| m.kind == "report")
                .expect("a result card");
            crate::json_from_str(&m.body).unwrap()
        }
    }

    impl Drop for Run {
        fn drop(&mut self) {
            // The chat's process may still hold its folder for a moment on Windows.
            for _ in 0..40 {
                if std::fs::remove_dir_all(&self.dir).is_ok() {
                    return;
                }
                std::thread::sleep(std::time::Duration::from_millis(100));
            }
        }
    }

    /// Ticket 53: the composer's message becomes a walk-away run in its own copy, with the hold; the edit lands in the
    /// copy, and the chat ends on the same result card a bot's run left. Rewritten for full auto: the push was asked,
    /// held and denied; now every call runs with nobody asked (the copy has no remote, and the fake runs no git).
    #[cfg(any(windows, target_os = "linux"))]
    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn leave_this_runs_the_message_in_its_own_copy_in_auto_held_and_ends_on_the_result_card()
    {
        assert_eq!(
            crate::UNATTENDED_HOLD_MS,
            10 * 60_000,
            "the real hold is ten minutes"
        );
        let r = leave_with(
            "leave",
            2_000,
            json!([
                ["Read", { "file_path": "{ROOT}/README.md" }],
                ["Edit", { "file_path": "{ROOT}/src/lib.rs", "content": NEW }],
                ["Bash", { "command": "git push origin HEAD" }],
            ]),
            "Make total() return 2\nand check it",
            false,
        )
        .await;
        let live_head = r.git(&r.folder, &["rev-parse", "HEAD"]);
        r.until("the card is in the chat", |r| r.said().contains("Result"))
            .await;
        let said = r.said();
        let key = r.thread.to_string();
        let branch = format!("seq/{key}");
        let wt = sequence_core::worktree::open(&r.live.data, &r.folder, &key).unwrap();
        assert_eq!(wt.branch, branch);
        let canon = |p: &std::path::Path| std::fs::canonicalize(p).unwrap();
        assert!(canon(&wt.path).starts_with(canon(&r.live.data)));
        assert_eq!(
            std::fs::read_to_string(wt.path.join("src").join("lib.rs")).unwrap(),
            NEW,
            "the edit landed in the copy"
        );
        assert_eq!(r.source(), OLD, "the live folder is untouched");
        assert_eq!(r.git(&r.folder, &["rev-parse", "HEAD"]), live_head);
        assert_eq!(r.git(&r.folder, &["status", "--porcelain"]), "");
        // The brief: the person's words, then the copy it works in. The chat is named by the first line.
        assert!(said.contains("Make total() return 2"), "{said}");
        let title = r
            .store
            .lock()
            .unwrap()
            .thread(r.thread)
            .unwrap()
            .unwrap()
            .title;
        assert_eq!(title, "Make total() return 2");
        // Full auto: every call ran without a question, and nothing was held.
        assert!(said.contains("call 1 Edit: allow"), "{said}");
        assert!(said.contains("call 2 Bash: allow"), "{said}");
        assert!(r.held.lock().unwrap().is_empty(), "nobody was asked");
        // The card: the same one a bot's run left, with no bot.
        let card = r.card();
        assert_eq!(card["bot_result"]["state"], "ready", "{card}");
        assert!(
            card["bot_result"].get("bot").is_none(),
            "a walk-away run has no bot: {card}"
        );
        assert_eq!(card["bot_result"]["branch"], branch);
        assert_eq!(card["bot_result"]["into"], "main");
        assert_eq!(card["bot_result"]["files"][0]["path"], "src/lib.rs");
        let now = copy_result(&r.live, r.thread).unwrap();
        assert_eq!((now.state, now.files.len()), ("ready", 1));
        assert_eq!(
            r.git(&r.folder, &["rev-parse", "main"]),
            live_head,
            "not merged"
        );
        assert_eq!(r.git(&r.folder, &["remote"]), "", "nothing was pushed");
        // The person's Merge is the only thing that lands it.
        assert_eq!(r.act("merge").await["outcome"], "fast_forward");
        assert_eq!(r.source(), NEW);
    }

    /// Ticket 53: Stop ends a Leave this run; the card says it did not finish and keeps the copy for the person to read.
    /// The run is held on the agent's own question (the push it waited on runs in full auto).
    #[cfg(any(windows, target_os = "linux"))]
    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn stop_ends_a_leave_this_run_and_its_card_says_it_did_not_finish() {
        let r = leave_with(
            "leave-stop",
            crate::UNATTENDED_HOLD_MS,
            json!([
                ["Edit", { "file_path": "{ROOT}/src/lib.rs", "content": NEW }],
                ["AskUserQuestion", { "questions": [{ "question": "Push it?", "options": [] }] }],
            ]),
            "Fix it",
            false,
        )
        .await;
        r.until("the question waits for an answer", |r| {
            r.tool_is("AskUserQuestion")
        })
        .await;
        r.stop();
        r.until("the card is in the chat", |r| r.said().contains("Result"))
            .await;
        let card = r.card();
        assert_eq!(card["bot_result"]["state"], "uncommitted", "{card}");
        assert!(
            card["text"]
                .as_str()
                .unwrap()
                .contains("The run did not finish."),
            "{card}"
        );
        assert_eq!(r.source(), OLD);
    }

    /// Ticket 53, plan first (slice B): the first turn only plans (its CLI refuses an edit itself), ends on a plan card, and
    /// builds only after the person's yes, in the same copy, ending on the result card. A second yes is refused.
    #[cfg(any(windows, target_os = "linux"))]
    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn plan_first_waits_for_the_persons_yes_and_then_builds_in_the_same_copy() {
        let r = leave_with(
            "leave-plan",
            1_500,
            json!([["Edit", { "file_path": "{ROOT}/src/lib.rs", "content": NEW }]]),
            "Make total() return 2",
            true,
        )
        .await;
        r.until("the plan card is in the chat", |r| {
            r.said().contains("leave_plan")
        })
        .await;
        let wt =
            sequence_core::worktree::open(&r.live.data, &r.folder, &r.thread.to_string()).unwrap();
        let in_copy = || std::fs::read_to_string(wt.path.join("src").join("lib.rs")).unwrap();
        assert_eq!(in_copy(), OLD, "the plan turn changed nothing");
        let said = r.said();
        assert!(
            said.contains("call 0 Edit: deny"),
            "an edit while planning is denied: {said}"
        );
        assert!(
            said.contains("Write the plan first"),
            "the plan is asked for: {said}"
        );
        let plan = r.card();
        assert_eq!(plan["title"], "Plan");
        assert_eq!(plan["leave_plan"]["thread_id"], r.thread);
        assert!(
            plan.get("bot_result").is_none(),
            "no result card before the build"
        );
        r.until("the plan turn is over", |r| r.status() != "running")
            .await;
        go(r.live.clone(), r.thread).await.unwrap();
        r.until("the result card is in the chat", |r| {
            r.said().contains("bot_result")
        })
        .await;
        assert!(r.said().contains("said yes"));
        assert_eq!(in_copy(), NEW, "the build turn edited the same copy");
        assert_eq!(r.source(), OLD, "the live folder is untouched");
        assert_eq!(r.card()["bot_result"]["state"], "ready");
        let again = go(r.live.clone(), r.thread).await.unwrap_err();
        assert_eq!(again, "There is no plan waiting for a yes.");
    }

    /// 679 (audit of 665): a Run here pin on the leave chat binds the build turn the same way it binds a turn from the
    /// composer. A live pin routes the person's yes to that computer's Pilot (this test runs no peer chats, so the
    /// route's own refusal is the proof it never ran here); a pin that outlived its Pilot row refuses with the same
    /// plain copy a chat turn gets; the pin cleared, the build runs here again. Nothing ever runs here while pinned.
    #[cfg(any(windows, target_os = "linux"))]
    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn a_run_here_pin_binds_the_leave_build_turn_and_a_stale_one_refuses() {
        let r = leave_with(
            "leave-pin",
            1_500,
            json!([["Edit", { "file_path": "{ROOT}/src/lib.rs", "content": NEW }]]),
            "Make total() return 2",
            true,
        )
        .await;
        r.until("the plan card is in the chat", |r| {
            r.said().contains("leave_plan")
        })
        .await;
        r.until("the plan turn is over", |r| r.status() != "running")
            .await;
        let wt =
            sequence_core::worktree::open(&r.live.data, &r.folder, &r.thread.to_string()).unwrap();
        let in_copy = || std::fs::read_to_string(wt.path.join("src").join("lib.rs")).unwrap();
        {
            let s = r.store.lock().unwrap();
            let t: sequence_core::teammates::Teammate = serde_json::from_value(
                json!({ "id": "home", "name": "Home", "agent": "claude", "device": { "key": "k-studio", "name": "Studio Mac" } }),
            )
            .unwrap();
            s.put_teammate(&t).unwrap();
        }
        r._api.device_run_turn("k-studio".into(), r.thread).unwrap();
        assert_eq!(
            go(r.live.clone(), r.thread).await.unwrap_err(),
            "Peer chats are not running on this computer.",
            "a live pin routes the yes to the computer, never a run here"
        );
        assert_eq!(in_copy(), OLD, "nothing ran here");
        r.store.lock().unwrap().remove_teammate("home").unwrap();
        assert_eq!(
            go(r.live.clone(), r.thread).await.unwrap_err(),
            "That computer is unlinked.",
            "a stale pin refuses, never a run here"
        );
        assert_eq!(in_copy(), OLD, "nothing ran here");
        // The pin undone, the person's yes builds here again.
        r._api.device_run_turn("".into(), r.thread).unwrap();
        go(r.live.clone(), r.thread).await.unwrap();
        r.until("the result card is in the chat", |r| {
            r.said().contains("bot_result")
        })
        .await;
        assert_eq!(in_copy(), NEW, "the build turn edited the same copy");
    }

    /// Ticket 53: Leave this is refused with a sentence, before a chat or a copy is made, when there is nothing to do or
    /// nothing to copy: Auto never runs in the person's own folder.
    #[cfg(any(windows, target_os = "linux"))]
    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn leave_this_is_refused_without_a_message_a_project_or_git() {
        let b = boot("leave-refuse", 1_000, false, &json!([]));
        let folder = b.folder.to_string_lossy().into_owned();
        let try_it = |text: &'static str, project: String| {
            let live = b.live.clone();
            async move { start(live, text, &project, Some("claude"), false).await }
        };
        assert_eq!(
            try_it("  ", folder.clone()).await.unwrap_err(),
            "Write what to do first."
        );
        assert!(try_it("Fix it", String::new())
            .await
            .unwrap_err()
            .starts_with("Open a project first"));
        let no_git = try_it("Fix it", folder.clone()).await.unwrap_err();
        assert!(no_git.contains("not a git repository"), "{no_git}");
        assert!(
            b.store.lock().unwrap().threads().unwrap().is_empty(),
            "no chat was made"
        );
        assert!(!b.live.data.join("worktrees").exists());
    }

    #[test]
    fn the_chat_is_named_by_the_first_line_cut_at_sixty_characters() {
        assert_eq!(
            title_of("\n  Fix the login loop\nthen more"),
            "Fix the login loop"
        );
        assert_eq!(title_of("   "), "Walk-away task");
        let long = "a".repeat(80);
        assert_eq!(title_of(&long).chars().count(), 60);
        assert_eq!(title_of(&"é".repeat(70)).chars().count(), 60);
    }

    /// The result card says what the run left and stops; its buttons already say what the person
    /// can do, so no closing line repeats them. The control is the readonly card, which never had one.
    #[test]
    fn a_result_card_says_what_changed_and_no_closing_line() {
        let result = |state| CopyResult {
            thread_id: 7,
            branch: "seq/7".into(),
            into: "main".into(),
            state,
            files: vec![],
            added: 3,
            removed: 1,
            stat: "2 files +3 -1".into(),
            checks: vec![],
            declined: vec![],
            note: None,
        };
        let text = |state| result(state).report()["text"].as_str().unwrap().to_string();
        assert_eq!(text("readonly"), "It ran in your folder and only read.");
        for state in ["ready", "uncommitted"] {
            assert_eq!(
                text(state),
                "Changed 2 files +3 -1 on branch seq/7 (merges into main)."
            );
        }
    }
}
