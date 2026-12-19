//! Side threads and delegated children: start one, run its turn, settle it with its lead, fork a thread.
use super::*;

pub(super) async fn settle_child(
    live: &Live,
    thread_id: i64,
    run_id: &str,
    project: Option<String>,
    outcome: &seq_providers::failover::Outcome,
) -> Option<String> {
    let notice =
        crate::settlement::settle(live.store.clone(), thread_id, run_id, project, outcome).await;
    let error = notice.persistence_error.clone();
    let _ = live.events.send("thread://settlement", &notice);
    error
}

/// A side thread's turn as its lead knows it, for [`Live::complete_child`].
struct ChildEnd<'a> {
    tid: i64,
    parent: i64,
    agent: &'a str,
    title: &'a str,
    label: Option<&'a str>,
    task_id: &'a str,
    run_id: &'a str,
    tx: &'a watch::Sender<TaskResult>,
}

impl Live {
    pub(super) fn register_task(
        &self,
        task_id: &str,
        thread: i64,
        agent: &str,
        label: Option<&str>,
    ) -> watch::Sender<TaskResult> {
        self.register_task_for(task_id, thread, agent, label, None)
    }

    pub(super) fn register_task_for(
        &self,
        task_id: &str,
        thread: i64,
        agent: &str,
        label: Option<&str>,
        routed_from: Option<(i64, String)>,
    ) -> watch::Sender<TaskResult> {
        let (tx, rx) = watch::channel(TaskResult {
            thread_id: Some(thread),
            agent: Some(agent.into()),
            model: label.map(String::from),
            ..TaskResult::new(task_id, TaskStatus::Running, "")
        });
        // A thread's next turn (`thread_message`) keeps its id: its receiver replaces the last turn's.
        if self
            .tasks
            .guard()
            .insert(task_id.into(), LiveTask { rx, routed_from })
            .is_none()
        {
            self.task_order.guard().push_back(task_id.into());
        }
        self.evict_settled_tasks();
        tx
    }

    /// One turn of a side thread: wait for a slot of its lead's batch, open its CLI, stream it, store and report its
    /// result to the lead, and answer `await`. A CLI that cannot start ends the turn as failed, said in the thread and to the
    /// lead, never a thread that looks like it is still working.
    pub(super) fn run_child(self: Arc<Self>, c: ChildTurn) {
        crate::rt::spawn(async move {
            let live = self;
            let ChildTurn {
                tid,
                parent,
                task_id,
                agent,
                title,
                label,
                args,
                program,
                folder,
                run_id,
                depth,
                prompt,
                resume_prompt,
                permit,
                tx,
                isolate,
            } = c;
            // The lead's folder as recorded: a writing child's worktree is made from it below.
            let lead_folder = folder.clone();
            // Resolve once, before the child process starts, and use that exact root for both
            // execution and settle checks. If resolution fails, `open_in` fails closed below.
            let resolved_folder = folder
                .as_ref()
                .and_then(|path| std::fs::canonicalize(path).ok());
            let mut settle_project = resolved_folder
                .as_ref()
                .map(|path| path.to_string_lossy().into_owned());
            // Keep an unresolved `Some(path)` so open_in returns an error instead of falling
            // back to the application's working directory.
            let mut folder = resolved_folder.or(folder);
            let permit = match permit {
                Some(p) => p,
                None => live.slots.acquire(parent).await,
            };
            let end = ChildEnd {
                tid,
                parent,
                agent: &agent,
                title: &title,
                label: label.as_deref(),
                task_id: &task_id,
                run_id: &run_id,
                tx: &tx,
            };
            // Registered before its CLI opens, so a Stop from now on reaches it. A Stop that came while it was queued
            // (its own, or its lead's) holds: it does not start (security review of ux-w17, H2). The sender lives in
            // `children` until the thread ends (dropping it would fire `stop` at once).
            let (stop_tx, stop_rx) = oneshot::channel::<()>();
            if !live.children.register(tid, parent, stop_tx) {
                drop(permit);
                let mut text = format!(
                    "Stopped before it started. {}",
                    stopped_words(live.children.stopped_by_lead(tid))
                );
                let ev = AgentEvent::Exit {
                    code: Some(0),
                    duration_ms: 0,
                    stderr_tail: String::new(),
                    termination: None,
                };
                let proof_error = live
                    .store
                    .guard()
                    .record_run_event_id(&run_id, tid, &agent, "d0", &ev);
                let (status, outcome) = match proof_error {
                    Ok(_) => (
                        TaskStatus::Stopped,
                        seq_providers::failover::Outcome::Stopped,
                    ),
                    Err(error) => {
                        text = format!("{text} Could not persist the run exit: {error}");
                        (
                            TaskStatus::Failed,
                            seq_providers::failover::Outcome::Failed(text.clone()),
                        )
                    }
                };
                let _ = live
                    .events
                    .send("thread://event", json!({ "thread_id": tid, "event": ev }));
                live.children.finish(tid);
                live.complete_child(&end, None, status, &text, &outcome)
                    .await;
                return;
            }
            let _ = live.store.guard().set_status(tid, "running");
            // Counted from before its CLI starts until the thread ends, so the CLI is not updated under it.
            let active = ACTIVE.begin(&agent);
            let h = live.events.clone();
            // Polish 3.1 (D2): a writing side thread works in its own git worktree, made now that it has a slot (or found
            // again on a later turn), and its edits are judged against that folder. Outside a git repository it shares
            // its lead's folder, as before.
            let mut worktree_error = None;
            if isolate {
                let lv = live.clone();
                let from = lead_folder.clone();
                let made = crate::rt::spawn_blocking(move || lv.work_folder(tid, from.as_deref()))
                    .await
                    .map_err(|e| e.to_string())
                    .and_then(|r| r);
                match made {
                    Ok(Some(dir)) => {
                        if let Some(view) = live.worktree_note(tid).await {
                            live.emit_worktree(tid, "made", &view, json!({}));
                        }
                        let dir = std::fs::canonicalize(&dir).unwrap_or(dir);
                        live.hub.set_run_root(&run_id, dir.clone());
                        set_run_scratch_for(&live.hub, &run_id, &agent, &dir);
                        settle_project = Some(dir.to_string_lossy().into_owned());
                        folder = Some(dir);
                    }
                    Ok(None) => {}
                    Err(e) => worktree_error = Some(format!("its worktree could not be made: {e}")),
                }
            }
            let opened = match worktree_error {
                Some(e) => Err(e),
                None => {
                    live.open_in_with_resume(&agent, program, tid, &run_id, depth, args, folder)
                        .await
                }
            };
            let opened = match opened {
                Ok(s) => s,
                Err(message) => {
                    drop(active);
                    drop(permit);
                    live.children.finish(tid);
                    let mut text = crate::turn::start_failure(&agent, &message);
                    let mut proof_error = None;
                    for ev in [
                        AgentEvent::Error {
                            message: text.clone(),
                        },
                        AgentEvent::Exit {
                            code: Some(1),
                            duration_ms: 0,
                            stderr_tail: String::new(),
                            termination: None,
                        },
                    ] {
                        if let Err(error) = live
                            .store
                            .guard()
                            .record_run_event_id(&run_id, tid, &agent, "d0", &ev)
                        {
                            proof_error.get_or_insert(error.to_string());
                        }
                        let _ = h.send("thread://event", json!({ "thread_id": tid, "event": ev }));
                    }
                    if let Some(error) = proof_error {
                        text = format!("{text}; run failure evidence could not be saved: {error}");
                    }
                    let outcome = seq_providers::failover::Outcome::Failed(text.clone());
                    live.complete_child(&end, settle_project, TaskStatus::Failed, &text, &outcome)
                        .await;
                    return;
                }
            };
            let run_guard = live.run_guard(&run_id);
            let resume_context = opened.resume.clone();
            let prompt = if opened.resumed {
                resume_prompt.unwrap_or(prompt)
            } else {
                prompt
            };
            let session = opened.session;
            let (etx, erx) = mpsc::channel(256);
            let h2 = h.clone();
            let stop_live = live.clone();
            let pulse = Mutex::new(sequence_core::threadstatus::ChildPulse::default());
            let pumped = live.pump_with_resume(
                PumpRun {
                    run_id: run_id.clone(),
                    thread_id: tid,
                    agent: agent.clone(),
                    class: seq_usage::RunClass::Child,
                },
                erx,
                move |ev| {
                    // The lead's thread shows what this side thread is doing (`thread://child`).
                    if let Some(pulse) = pulse.guard().after(parent, tid, &ev) {
                        let _ = h2.send("thread://child", pulse);
                    }
                    h2.send("thread://event", json!({ "thread_id": tid, "event": ev }))
                        .is_ok()
                },
                move |_| {
                    stop_live.children.stop_thread(tid);
                },
                resume_context,
            );
            let (text, outcome) = live
                .drive_outcome(
                    session,
                    &agent,
                    tid,
                    run_id.clone(),
                    prompt,
                    None,
                    etx,
                    stop_rx,
                )
                .await;
            // The pump may still hold events the run sent last: they are stored before the lead is told it ended.
            let pump_result = pumped.await.unwrap_or_else(|e| Err(e.to_string()));
            if pump_result.is_err() {
                live.children.stop_thread(tid);
            }
            let (status, text, settlement_outcome) = match pump_result {
                Ok(()) => {
                    let by_lead = live.children.stopped_by_lead(tid);
                    let (status, text) = task_result(&agent, &outcome, text, by_lead);
                    (status, text, outcome)
                }
                Err(err) => (
                    TaskStatus::Failed,
                    err.clone(),
                    seq_providers::failover::Outcome::Failed(err),
                ),
            };
            run_guard.finish().await;
            drop(active);
            drop(permit);
            live.children.finish(tid);
            live.complete_child(&end, settle_project, status, &text, &settlement_outcome)
                .await;
        });
    }

    /// The end of a side thread's turn, however it ended: settled against `project`, its worktree wrapped up, its result
    /// told to its lead ([`Live::finish_child`]) and its run cleared.
    async fn complete_child(
        self: &Arc<Self>,
        c: &ChildEnd<'_>,
        project: Option<String>,
        status: TaskStatus,
        text: &str,
        outcome: &fo::Outcome,
    ) {
        let settle_error = settle_child(self, c.tid, c.run_id, project, outcome).await;
        let wt = self.worktree_wrap_up(c.tid).await;
        self.finish_child(
            c.tid,
            c.parent,
            c.agent,
            c.title,
            text,
            c.label,
            status,
            child_end(status, outcome),
            settle_error.as_deref(),
            c.task_id,
            c.tx,
            wt,
        );
        self.clear_child_run(c.tid, c.run_id);
    }

    /// A task's receiver outlived its run for the app's whole life (one per delegated task, each holding its result
    /// text). Past [`TASKS_KEPT`], the oldest tasks that are no longer running are dropped; a running one never is.
    pub(super) fn evict_settled_tasks(&self) {
        let mut tasks = self.tasks.guard();
        let mut order = self.task_order.guard();
        let mut keep = std::collections::VecDeque::new();
        while let Some(id) = order.pop_front() {
            let settled = tasks
                .get(&id)
                .is_none_or(|task| task.rx.borrow().status != TaskStatus::Running);
            if tasks.len() > TASKS_KEPT && settled {
                tasks.remove(&id);
            } else if tasks.contains_key(&id) {
                keep.push_back(id);
            }
        }
        *order = keep;
    }

    pub(super) fn clear_child_run(&self, thread_id: i64, run_id: &str) {
        let mut runs = self.child_runs.guard();
        if runs
            .get(&thread_id)
            .is_some_and(|current| current == run_id)
        {
            runs.remove(&thread_id);
        }
    }

    /// A side thread's turn ended: its status, its result in the lead's thread (the pages and documents it made, which
    /// the lead's Library and chat list after a restart as well), the UI, and the lead's `await`, naming who made it and,
    /// for a writer in its own worktree, its branch and diff stat (`worktree`).
    #[allow(clippy::too_many_arguments)]
    pub(super) fn finish_child(
        &self,
        tid: i64,
        parent: i64,
        agent: &str,
        title: &str,
        text: &str,
        label: Option<&str>,
        status: TaskStatus,
        end: ThreadStatus,
        settlement_error: Option<&str>,
        task_id: &str,
        tx: &watch::Sender<TaskResult>,
        worktree: Option<WorktreeView>,
    ) {
        let report = {
            let s = self.store.guard();
            let _ = s.set_status(tid, end.as_str());
            // A routine's run record ends with its thread (a no-op for every other thread).
            let ended = s
                .end_routine_run_of_thread(
                    tid,
                    if status == TaskStatus::Done {
                        "done"
                    } else {
                        "failed"
                    },
                    text,
                )
                .unwrap_or(false);
            if !ended && !s.is_routine_thread(tid) {
                crate::routines::event("thread_done");
            }
            sequence_core::runs::report_to_parent_with_settlement_error(
                &s,
                tid,
                parent,
                agent,
                title,
                text,
                label,
                settlement_error,
            )
            .ok()
        };
        let artifacts = report
            .as_ref()
            .map(|r| {
                r.artifacts
                    .iter()
                    .map(|a| a.title.clone())
                    .chain(
                        r.pages
                            .iter()
                            .filter_map(|p| p["title"].as_str().map(String::from)),
                    )
                    .collect()
            })
            .unwrap_or_default();
        let mut event = json!({ "parent": parent, "thread_id": tid, "task_id": task_id, "summary": text, "report": report });
        if let Some(view) = &worktree {
            event["worktree"] = json!(view);
        }
        let _ = self.events.send("thread://report", event);
        let (branch, diff) = worktree.map(|v| (v.branch, v.stat)).unzip();
        let receipt = report.as_ref().and_then(|r| r.receipt.clone());
        let _ = tx.send(TaskResult {
            level: receipt.as_ref().map(|r| r.level_words()),
            meta: receipt.as_ref().and_then(|r| r.meta()),
            thread_id: Some(tid),
            agent: Some(agent.into()),
            model: label.map(String::from),
            artifacts,
            branch,
            diff,
            ..TaskResult::new(task_id, status, text)
        });
    }

    /// A side thread of `parent`, started now or queued behind its batch: a lead's `delegate`, a person's message to an AI
    /// teammate (`teammate_ask`) or a teammate's routine. The thread is made in the parent's project folder, `thread://spawned`
    /// tells the UI, and its result reports to the parent. Returns the thread and the `await` task id.
    pub fn spawn_side(self: &Arc<Self>, sp: SideSpawn) -> Result<(i64, String), String> {
        self.spawn_side_in(sp, false)
    }

    /// [`Live::spawn_side`]; with `isolate` (a lead's writing `delegate`, polish 3.1) the thread works in its own git
    /// worktree when its lead's folder is in a git repository. It starts from the lead's working folder: its project, or
    /// the lead's own worktree when the lead is a writing side thread itself.
    pub fn spawn_side_in(
        self: &Arc<Self>,
        sp: SideSpawn,
        isolate: bool,
    ) -> Result<(i64, String), String> {
        self.spawn_side_at(sp, isolate, None)
    }

    /// [`Self::spawn_side_in`] in project folder `at` when it is given (a coding task handed off from a run that is not
    /// a coding thread), else in its lead's.
    pub fn spawn_side_at(
        self: &Arc<Self>,
        sp: SideSpawn,
        isolate: bool,
        at: Option<String>,
    ) -> Result<(i64, String), String> {
        self.spawn_side_for(sp, isolate, at, None)
    }

    pub(super) fn spawn_side_for(
        self: &Arc<Self>,
        sp: SideSpawn,
        isolate: bool,
        at: Option<String>,
        routed_from: Option<(i64, String)>,
    ) -> Result<(i64, String), String> {
        let SideSpawn {
            parent,
            agent,
            run,
            prompt,
            title: asked_title,
            depth,
            judge,
            teammate,
            capped,
        } = sp;
        if !seq_providers::chat_runnable(&agent) {
            return Err(format!(
                "{} cannot run {agent} as a side agent yet",
                sequence_core::brand::PRODUCT
            ));
        }
        let live = self.clone();
        let program = live
            .program_for(&agent)
            .ok_or_else(|| format!("{agent} CLI not found on PATH"))?;
        let title = asked_title
            .as_deref()
            .map(str::trim)
            .filter(|t| !t.is_empty())
            .map(str::to_string)
            .unwrap_or_else(|| delegation_title(&prompt));
        let title = distinct_title(
            &live.store.guard(),
            title,
            teammate.as_ref().map(|t| t.name.as_str()),
        );
        // Titled from its task's first words, it is named once made, as a new thread is.
        let from_task = asked_title
            .as_deref()
            .map(str::trim)
            .is_none_or(str::is_empty);
        let (task_words, made) = (prompt.clone(), title.clone());
        // #1042: a side thread for a Pilot at or over its spend limit is never made; the lead's call gets why.
        if let Some(t) = &teammate {
            crate::home::pilot_cap(&live.store.guard(), Some(&live.data), &t.id)?;
        }
        // A free slot starts at once; a full batch makes the thread now (visible, `queued`, re-promptable) and starts it
        // when a slot frees. Ten threads asked for are ten threads on screen.
        let permit = live.slots.try_acquire(parent);
        // The side thread works in its lead's project folder (it ran in the app's own folder before).
        let (tid, folder, roster, run_id, prompt_id) = {
            let s = live.store.guard();
            // The lead's workspace limits bind what is started beside it: a session, a teammate's ask, a routine and
            // a delegate alike (rules map, Nov 20 2026). An agent its admins bar never gets a thread.
            if let Some(why) = sequence_core::workspace_rules::agent_barred(&s, parent, &agent) {
                return Err(why);
            }
            // Checked under the same lock that makes the thread, so parallel delegates cannot both pass the cap.
            if capped {
                if let Some(cap) =
                    sequence_core::team::extra_child_cap(&s, parent, live.slots.limit())
                        .map_err(|e| e.to_string())?
                {
                    return Err(seq_mcp::HarnessError::ChildCap(cap).to_string());
                }
            }
            let (project, folder) = side_folder(&s, parent, at);
            let tid = s
                .create_thread_as(&title, &agent, Some(parent), "chat", project.as_deref())
                .map_err(|e| e.to_string())?;
            if let Some(dir) = folder
                .as_deref()
                .filter(|dir| Some(*dir) != project.as_deref().map(Path::new))
            {
                sequence_core::sessions::set_inherited_folder(&s, tid, dir).map_err(crate::e)?;
            }
            // Its own folder's workspace bars it too: the thread just made for it goes again.
            if let Some(why) = sequence_core::workspace_rules::agent_barred(&s, tid, &agent) {
                let _ = s.discard_thread(tid);
                return Err(why);
            }
            let run_id = live.run_ids.run_id(tid, &agent);
            let prompt_id = s
                .add_run_message(&run_id, tid, "user", "text", &prompt)
                .map_err(|e| e.to_string())?;
            if let Some(t) = &teammate {
                let _ = s.add_message(tid, "agent", "teammate", &crate::teammates::marker(t));
            }
            if let Some(mark) = model_marker(&run) {
                let _ = s.add_message(tid, "agent", "model", &mark);
            }
            let _ = s.set_status(
                tid,
                if permit.is_some() {
                    "running"
                } else {
                    "queued"
                },
            );
            let roster = s.teammates().unwrap_or_default();
            (tid, folder, roster, run_id, prompt_id)
        };
        live.child_runs.guard().insert(tid, run_id.clone());
        match judge {
            // A side thread is judged like the run that started it (an unattended lead stays unattended).
            Judge::Inherit(from) => {
                live.hub.inherit_run(&from, &run_id);
                live.thread_starts
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .insert(tid, from);
            }
            // The person who asked it, in their mode for this chat.
            Judge::Mode(m) => live.hub.set_run_mode(&run_id, m),
            // A routine: nobody is there now, so it is judged unattended in its pilot's mode, and what that
            // mode still asks waits for the owner.
            Judge::Held { hold_ms, mode } => {
                live.hub.set_run_held_with_mode(&run_id, hold_ms, mode);
            }
        }
        vouch_child_prompt(&live, &run_id, tid, prompt_id);
        apply_guardrails(&live.hub, &live.store.guard(), &run_id);
        if let Some(t) = &teammate {
            apply_setup(&live.hub, &live.store.guard(), &run_id, t);
        }
        // The folder the child's edits are judged against (polish 0.5): its lead's project folder.
        if let Some(root) = folder
            .as_deref()
            .and_then(|f| std::fs::canonicalize(f).ok())
        {
            set_run_scratch_for(&live.hub, &run_id, &agent, &root);
            live.hub.set_run_root(&run_id, root);
        }
        let task_id = sequence_core::team::task_id(tid);
        let friend = live.hub.is_friend(&run_id);
        let mate = teammate.as_ref().map(crate::teammates::view);
        let mut spawned = json!({ "parent": parent, "thread_id": tid, "agent": agent, "title": title, "prompt": prompt, "task_id": task_id, "model": run.model, "effort": run.effort, "model_label": run.label, "queued": permit.is_none(), "teammate": mate });
        // A writer in a git project gets its own worktree on this branch as it starts (polish 3.1).
        if isolate
            && folder
                .as_deref()
                .is_some_and(sequence_core::worktree::is_repo)
        {
            let prefix = {
                let s = live.store.guard();
                let ws = s.thread_workspace(tid).ok().flatten();
                sequence_core::settings::branch_prefix(&s, ws.as_deref())
            };
            spawned["worktree"] = json!({ "branch": format!("{prefix}{tid}") });
        }
        let _ = live.events.send("thread://spawned", spawned);
        let tx = live.register_task_for(&task_id, tid, &agent, run.label.as_deref(), routed_from);
        // Queued under its lead now, so a Stop before its slot frees holds (when the lead is already stopped it is
        // stopped too, and `run_child` ends it before it starts).
        live.children.queue(tid, parent);
        // Its persona, the other teammates and its own memory for this workspace (wave 43).
        let brief = teammate.as_ref().map(|t| {
            let s = live.store.guard();
            let project = folder.as_ref().map(|f| f.to_string_lossy().into_owned());
            crate::teammates::brief_with_memory(&s, t, &roster, project.as_deref(), false)
        });
        // A new side thread's first turn starts its vendor session, knowing how the chat that asked for it ended; its
        // thread shows the task as asked.
        let prompt = sequence_core::team::with_lead_context(&live.store.guard(), parent, &prompt);
        let prompt = turn_prompt(&agent, false, brief.as_deref(), &prompt);
        live.clone().run_child(ChildTurn {
            tid,
            parent,
            task_id: task_id.clone(),
            agent,
            title,
            label: run.label.clone(),
            args: run.args,
            program,
            folder,
            run_id,
            depth,
            prompt,
            resume_prompt: None,
            permit,
            tx,
            isolate,
        });
        // The namer is the person's own agent in full auto: a friend's task keeps the name made from its words.
        if from_task && !friend {
            live.name_new_thread(tid, task_words, made);
        }
        Ok((tid, task_id))
    }

    /// Name a new chat or delegated task in the background while its original placeholder survives.
    pub(crate) fn name_new_thread(self: &Arc<Self>, tid: i64, task: String, made: String) {
        let live = self.clone();
        crate::rt::spawn(async move {
            let generated = crate::naming::name_on(&live, tid, &task, "").await.title;
            let title = generated.unwrap_or_else(|| {
                let reply = live
                    .store
                    .guard()
                    .messages(tid, 0, 32)
                    .unwrap_or_default()
                    .into_iter()
                    .find(|m| matches!(m.role.as_str(), "agent" | "assistant") && m.kind == "text");
                sequence_core::naming::fallback_title(&task, reply.as_ref().map_or("", |m| &m.body))
            });
            let renamed = {
                let s = live.store.guard();
                s.thread(tid)
                    .ok()
                    .flatten()
                    .is_some_and(|t| !t.archived && t.title == made)
                    && s.rename_thread(tid, &title).unwrap_or(false)
            };
            if renamed {
                let _ = live.events.send(
                    "thread://renamed",
                    json!({ "thread_id": tid, "title": title }),
                );
            }
        });
    }

    /// `thread_fork`: branch the thread's conversation. The thread's own session — warm, else its stored vendor
    /// session reopened the way a turn resumes it — forks at the vendor; the branch it continues on becomes a new
    /// stored thread, kept warm and resumable by the fork's session id. The original keeps its old session id, so
    /// it still resumes. A thread with no vendor session yet, or one a turn still runs on, cannot fork.
    pub async fn fork_thread(self: &Arc<Self>, thread_id: i64) -> Result<i64, String> {
        let thread = {
            let s = self.store.guard();
            s.thread(thread_id)
                .map_err(|e| e.to_string())?
                .ok_or_else(|| "There is no such thread".to_string())?
        };
        // A turn still owns the thread's session: there is nothing idle here to fork.
        if self.runs.guard().values().any(|t| *t == thread_id) {
            return Err("A turn is still running in this thread".into());
        }
        self.require_provider(&thread.agent)?;
        // The stored vendor session id, read without consuming it: a cold open consumes it atomically, so a fork
        // that cannot happen puts it back for the original thread.
        let record = self
            .store
            .guard()
            .resume_record(thread_id)
            .map_err(|e| e.to_string())?;
        // The pinned session: warm from the thread's last turn, it forks in place (no new process).
        if let Some(warm) = self.sessions.remove_thread(thread_id) {
            return self.fork_session(thread, warm, None).await;
        }
        let Some(record) = record else {
            return Err("The thread has no session to fork yet".into());
        };
        // Cold: reopen the stored vendor session exactly as a turn would (native resume), then fork it there.
        let agent = thread.agent.clone();
        let program = self
            .detected()
            .into_iter()
            .find(|d| d.kind == agent)
            .map(|d| d.path)
            .ok_or_else(|| {
                crate::turn::not_connected(&agent)
                    .unwrap_or_else(|| format!("{agent} is not connected"))
            })?;
        let run_id = self.run_ids.run_id(thread_id, &agent);
        // A fork is a run of the same thread: the workspace policy bars its agent like a turn's (lane p7).
        let barred =
            sequence_core::workspace_rules::agent_barred(&self.store.guard(), thread_id, &agent);
        if let Some(why) = barred {
            return Err(why);
        }
        self.hub.set_run_mode(&run_id, self.hub.mode());
        let folder = thread
            .project
            .as_deref()
            .filter(|p| !p.is_empty())
            .map(PathBuf::from);
        let mut opened = match self
            .open_chat(&agent, program, thread_id, &run_id, vec![], folder)
            .await
        {
            Ok(o) => o,
            Err(error) => {
                self.restore_resume(thread_id, &record);
                return Err(error);
            }
        };
        let guard = self.run_guard(&run_id);
        let out = match opened.keep {
            Some(keep) if opened.warm || opened.resumed => {
                let warm = crate::sessions::Warm {
                    key: keep.key,
                    session: opened.session,
                    identity: keep.identity,
                    session_event: keep.session_event,
                    last_used: std::time::Instant::now(),
                };
                self.fork_session(thread, warm, Some(&record)).await
            }
            Some(keep) => {
                // A fresh session holds none of the thread's conversation: nothing to fork.
                opened.session.close().await;
                self.release_identity(&keep.identity);
                self.restore_resume(thread_id, &record);
                Err("The thread's session could not be reopened to fork it".into())
            }
            None => {
                opened.session.close().await;
                self.restore_resume(thread_id, &record);
                Err("The thread's session could not be kept".into())
            }
        };
        guard.finish().await;
        out
    }

    /// [`fork_thread`]'s second half: `warm.session.fork` at the vendor, then the branch it continues on as a new
    /// thread's warm session and resume record. `old`, the record a cold open consumed, is put back for the
    /// original thread whatever happens. A fork that errs keeps the session for the original thread (a driver can
    /// refuse before touching it); a store error after the fork closes it rather than park the new branch for the
    /// old thread.
    pub(super) async fn fork_session(
        self: &Arc<Self>,
        thread: sequence_core::store::Thread,
        mut warm: crate::sessions::Warm,
        old: Option<&sequence_core::resume::Resumable>,
    ) -> Result<i64, String> {
        let mut session = warm.session;
        // A follow-up may have switched providers since the thread was created.
        if let Err(error) = self.require_provider(&warm.key.agent) {
            session.close().await;
            self.release_identity(&warm.identity);
            if let Some(r) = old {
                self.restore_resume(thread.id, r);
            }
            return Err(error);
        }
        let new_sid = match session.fork().await {
            Ok(sid) => sid,
            Err(error) => {
                warm.session = session;
                self.close_identity(&warm.identity).await;
                self.park(
                    Some(Parked {
                        warm: Some(warm),
                        live: Arc::downgrade(self),
                    }),
                    true,
                )
                .await;
                if let Some(r) = old {
                    self.restore_resume(thread.id, r);
                }
                return Err(error.to_string());
            }
        };
        // The branch the session now holds: a new thread, resumable by the fork's vendor id.
        let made = {
            let s = self.store.guard();
            s.create_thread_as(
                &format!("{} (fork)", thread.title),
                &thread.agent,
                thread.parent_id,
                &thread.kind,
                thread.project.as_deref().filter(|p| !p.is_empty()),
            )
            .map_err(|e| e.to_string())
            .and_then(|new_id| {
                s.record_resume(
                    new_id,
                    &sequence_core::resume::Resumable {
                        agent: warm.key.agent.clone(),
                        account_id: warm.key.account_id.clone(),
                        cwd: warm.key.cwd.clone(),
                        config_id: warm.key.config_id.clone(),
                        session_id: new_sid.clone(),
                    },
                )
                .map_err(|e| e.to_string())?;
                Ok(new_id)
            })
        };
        let Ok(new_id) = made else {
            session.close().await;
            self.release_identity(&warm.identity);
            if let Some(r) = old {
                self.restore_resume(thread.id, r);
            }
            return made;
        };
        // The next turn on the fork announces the fork's session id, not the one the session was opened with:
        // the old conversation's stale Session and Usage events are dropped, the newest model is kept.
        let mut model = match &warm.session_event {
            Some(AgentEvent::Session { model, .. }) => model.clone(),
            _ => String::new(),
        };
        loop {
            match session.events().try_recv() {
                Ok(AgentEvent::Session { model: m, .. }) => model = m,
                Ok(_) => {}
                Err(_) => break,
            }
        }
        self.close_identity(&warm.identity).await;
        if let Some(r) = old {
            self.restore_resume(thread.id, r);
        }
        self.park(
            Some(Parked {
                warm: Some(crate::sessions::Warm {
                    key: crate::sessions::Key {
                        thread_id: new_id,
                        ..warm.key
                    },
                    session,
                    identity: warm.identity,
                    session_event: Some(AgentEvent::Session {
                        session_id: new_sid,
                        model,
                    }),
                    last_used: std::time::Instant::now(),
                }),
                live: Arc::downgrade(self),
            }),
            true,
        )
        .await;
        Ok(new_id)
    }
}

/// The lead's words stored as row `row` of thread `thread` are the owner's own only when its run `run_id` sits on the
/// owner's seat: Retry may send them again there ([`sequence_core::Store::mark_own_prompt`], that row by its id, so a
/// line kept meanwhile is never the one marked). A friend's lead's never.
pub(super) fn vouch_child_prompt(live: &Live, run_id: &str, thread: i64, row: i64) {
    if live.hub.has_policy(run_id) && !live.hub.is_friend(run_id) {
        let _ = live.store.guard().mark_own_prompt(thread, row);
    }
}

/// Who a lead's wake turn is from: the results of the threads it started, once they settled ([`LiveHost`]).
pub const LEAD_WAKE_WHO: &str = "Sub-threads";

/// The tasks a waiter already watches for its lead, so a second turn end does not wake the lead twice for them.
pub(super) static WAKE_WATCHED: std::sync::LazyLock<Mutex<std::collections::HashSet<String>>> =
    std::sync::LazyLock::new(Default::default);

/// Each task once it has settled, with its result and its child's receipt.
pub(super) async fn settled(
    live: &Arc<Live>,
    open: Vec<(String, watch::Receiver<TaskResult>)>,
) -> Vec<sequence_core::runs::Settled> {
    let mut done = Vec::with_capacity(open.len());
    for (task_id, mut rx) in open {
        // A closed channel (its task ended without a last word) reads as whatever it last held.
        let _ = rx.wait_for(|r| r.status != TaskStatus::Running).await;
        let r = rx.borrow().clone();
        let receipt = r
            .thread_id
            .and_then(|child| sequence_core::runs::child_receipt(&live.store.guard(), child));
        done.push(sequence_core::runs::Settled {
            task_id,
            status: r.status,
            result: r.result,
            receipt,
        });
    }
    done
}

/// What a side thread's own row says when its turn ended: `stopped` for a stop (even one before it started, which its
/// lead reads as done), else `done` or `failed` as its lead heard it.
pub(super) fn child_end(status: TaskStatus, outcome: &fo::Outcome) -> ThreadStatus {
    match (status, outcome) {
        (_, fo::Outcome::Stopped) => ThreadStatus::Stopped,
        (TaskStatus::Done, _) => ThreadStatus::Done,
        _ => ThreadStatus::Failed,
    }
}

/// What a side thread's end means to the lead that is waiting on it: a failed, limited or stopped child must not read as a
/// finished one with an empty result. Its text says why when the child said nothing. A stop is `stopped`, not a failure,
/// and says who made it: the person, or the lead itself (`by_lead`, its `thread stop` tool).
pub(super) fn task_result(
    agent: &str,
    outcome: &fo::Outcome,
    text: String,
    by_lead: bool,
) -> (TaskStatus, String) {
    let (status, why) = match outcome {
        fo::Outcome::Finished => return (TaskStatus::Done, text),
        // A lost sign-in is said as the person reads it; the lead repeats what it is handed, so the provider's own
        // error (a URL, a request id) stays in the log.
        fo::Outcome::Failed(m) => (
            TaskStatus::Failed,
            match crate::turn::auth_error(agent, m) {
                Some(plain) => {
                    eprintln!("[live] side thread on {agent} failed: {m}");
                    format!("It failed: {}", plain.lines().next().unwrap_or_default())
                }
                None => format!("It failed: {m}"),
            },
        ),
        fo::Outcome::Limit(m) => (
            TaskStatus::Failed,
            format!("It hit its usage limit and stopped: {m}"),
        ),
        fo::Outcome::Stopped => (TaskStatus::Stopped, stopped_words(by_lead).to_string()),
    };
    let text = if text.trim().is_empty() {
        why
    } else {
        format!("{text}\n\n{why}")
    };
    (status, text)
}

/// The line a lead hears for a side thread that was stopped, by the person or by the lead itself.
pub(super) fn stopped_words(by_lead: bool) -> &'static str {
    if by_lead {
        "You stopped it before it finished."
    } else {
        "The person stopped it before it finished."
    }
}

/// One turn of a side thread, queued or running (see [`Live::run_child`]).
pub(super) struct ChildTurn {
    pub(super) tid: i64,
    pub(super) parent: i64,
    pub(super) task_id: String,
    pub(super) agent: String,
    pub(super) title: String,
    pub(super) label: Option<String>,
    pub(super) args: Vec<String>,
    pub(super) program: PathBuf,
    pub(super) folder: Option<PathBuf>,
    pub(super) run_id: String,
    pub(super) depth: u32,
    pub(super) prompt: String,
    pub(super) resume_prompt: Option<String>,
    pub(super) permit: Option<tokio::sync::OwnedSemaphorePermit>,
    pub(super) tx: watch::Sender<TaskResult>,
    /// Works in its own git worktree (polish 3.1), made from `folder` when that is a git repository.
    pub(super) isolate: bool,
}

/// What [`Live::spawn_side`] starts.
pub struct SideSpawn {
    pub parent: i64,
    pub agent: String,
    pub run: sequence_core::providers::DelegateRun,
    /// The task, as the thread shows it and the agent reads it.
    pub prompt: String,
    /// The thread's title; the task's first sentence when none is asked for.
    pub title: Option<String>,
    pub depth: u32,
    pub judge: Judge,
    pub teammate: Option<sequence_core::teammates::Teammate>,
    /// Refuse past the lead's child-agent budget, checked as the thread is made.
    pub capped: bool,
}

/// How a side thread's tool calls are judged.
pub enum Judge {
    /// Like the run that started it.
    Inherit(String),
    /// In the mode of the person who asked.
    Mode(Mode),
    /// A routine (wave 35): unattended in `mode` (the pilot's own; ticket 311), but a question that mode still
    /// raises waits up to `hold_ms` for the owner ("Waiting on you") instead of failing the run, then is denied.
    /// `grant` is the one call the owner already allowed (a re-run after a restart).
    Held { hold_ms: u64, mode: Mode },
}
