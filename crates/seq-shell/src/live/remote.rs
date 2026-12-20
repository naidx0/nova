//! Work handed to another computer: open it there, follow its events, settle it when it ends.
use super::*;

/// A side thread here whose turn runs on a linked computer: its events and answer come from the peer glue.
#[derive(Clone)]
pub(super) struct RemoteSide {
    pub(super) tid: i64,
    pub(super) parent: i64,
    pub(super) agent: String,
    pub(super) title: String,
    pub(super) tx: watch::Sender<TaskResult>,
    pub(super) binding: Option<RemoteBinding>,
    pub(super) machine_pick: Option<sequence_core::context_handoff::Side>,
}

#[derive(Clone, PartialEq, Eq)]
pub(super) struct RemoteBinding {
    pub(super) peer_key: String,
    pub(super) chat_id: String,
    pub(super) run_id: String,
    pub(super) message_id: String,
}

impl RemoteBinding {
    pub(super) fn new(peer_key: &str, chat_id: &str, run_id: &str, message_id: &str) -> Self {
        Self {
            peer_key: peer_key.into(),
            chat_id: chat_id.into(),
            run_id: run_id.into(),
            message_id: message_id.into(),
        }
    }
}

pub(super) fn remote_binding_matches(
    saved: &sequence_core::store::RemoteTask,
    peer_key: &str,
    chat_id: &str,
    run_id: &str,
    message_id: &str,
) -> bool {
    saved.peer_key.as_deref() == Some(peer_key)
        && saved.chat_id.as_deref() == Some(chat_id)
        && saved.run_id.as_deref() == Some(run_id)
        && saved.message_id.as_deref() == Some(message_id)
}

pub(super) fn remote_state_matches_outcome(
    state: &str,
    stored: Option<&str>,
    outcome: sequence_core::store::RemoteTaskOutcome,
) -> bool {
    sequence_core::store::RemoteTaskState::parse(state, stored)
        .is_ok_and(|state| state.matches_outcome(outcome))
}

pub(super) fn remote_state_is_terminal(state: &str) -> bool {
    matches!(state, "completed" | "failed" | "stopped")
}

/// Where a lead's `delegate {machine}` runs ([`pick_machine`]): here, as a delegate always did, or on one linked
/// computer, by its row on the device list.
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum MachinePick {
    Here,
    There(Box<crate::peers::devices::DeviceRow>),
}

/// The computer `wanted` names on the device list `rows` (this computer's row and its linked ones), by name in any
/// case, by key, or by a key's first eight or more characters. Nothing named, `local`, `here`, `this computer` and
/// this computer's own name or key are here. Fails closed, with a sentence a lead can act on: a name no linked computer
/// has (the refusal lists the ones it has), a computer still waiting for its pairing yes, one turned off in Settings
/// (`off`), one offline, and a name two computers share (the refusal gives each one's key).
pub(crate) fn pick_machine(
    rows: &[crate::peers::devices::DeviceRow],
    off: impl Fn(&str) -> bool,
    wanted: &str,
) -> Result<MachinePick, String> {
    let w = wanted.trim();
    let lower = w.to_lowercase();
    if w.is_empty() {
        return Ok(MachinePick::Here);
    }
    let by_key = |key: &str| {
        let key = key.to_lowercase();
        key == lower
            || (lower.len() >= 8
                && lower.chars().all(|c| c.is_ascii_hexdigit())
                && key.starts_with(&lower))
    };
    let names = |r: &&crate::peers::devices::DeviceRow| {
        r.name.trim().to_lowercase() == lower || by_key(&r.key)
    };
    let linked = |r: &&crate::peers::devices::DeviceRow| !r.this && r.pair_number.is_none();
    let here = seq_mcp::local_machine(w) || rows.iter().filter(|r| r.this).any(|r| names(&r));
    let there: Vec<_> = rows.iter().filter(linked).filter(names).collect();
    let short = |k: &str| k.chars().take(8).collect::<String>();
    match (here, there.as_slice()) {
        (true, []) => Ok(MachinePick::Here),
        (false, []) => {
            let all: Vec<&str> = rows
                .iter()
                .filter(linked)
                .map(|r| r.name.as_str())
                .collect();
            Err(match all.is_empty() {
                true => {
                    format!("{w} is not a computer of yours: this computer has no linked computer.")
                }
                false => format!(
                    "No linked computer is called {w}. Your linked computers: {}.",
                    all.join(", ")
                ),
            })
        }
        (false, [one]) if off(&one.key) => Err(sequence_core::settings::device_off_line(&one.name)),
        (false, [one]) if !one.online => Err(format!(
            "{} is offline, so nothing was sent to it.",
            one.name
        )),
        (false, [one]) => Ok(MachinePick::There(Box::new((*one).clone()))),
        _ => {
            let mut each: Vec<String> = there
                .iter()
                .map(|r| format!("{} {}", r.name, short(&r.key)))
                .collect();
            if here {
                each.push("this computer".into());
            }
            Err(format!(
                "More than one computer is called {w}: name the one you mean by its key ({}).",
                each.join(", ")
            ))
        }
    }
}

pub(super) fn fail_remote_waiter(r: &RemoteSide, task_id: &str, message: &str) {
    let mut result = TaskResult::new(task_id, TaskStatus::Failed, message);
    result.thread_id = Some(r.tid);
    result.agent = Some(r.agent.clone());
    let _ = r.tx.send(result);
}

impl Live {
    /// A side thread of `parent` for a teammate on another of the person's computers (docs/PEER-CHATS-PLAN.md 17d): made
    /// here like any side thread (so it shows and `await` waits on it), but nothing runs here; the peer glue sends the
    /// prompt into the link's chat and brings its events and answer back ([`Live::remote_event`], [`Live::end_remote`]).
    #[cfg(test)]
    pub fn open_remote(
        self: &Arc<Self>,
        parent: i64,
        t: &sequence_core::teammates::Teammate,
        prompt: &str,
        pick: Option<&crate::peers::devices::DevicePick>,
    ) -> Result<(i64, String), String> {
        self.open_remote_target(
            parent,
            &t.agent,
            Some(t),
            t.device.as_ref().map(|d| d.name.as_str()),
            prompt,
            pick,
        )
    }

    /// Stop this branch after the caller has checked ownership. Only a receipt settles a linked task.
    pub(crate) fn stop_delegated(&self, thread: i64, by_lead: bool) -> Result<(), String> {
        if by_lead {
            self.children.stop_thread_by_lead(thread);
        } else {
            self.children.stop_thread(thread);
        }
        let runs: Vec<_> = self
            .remote
            .lock()
            .map_err(crate::e)?
            .values()
            .cloned()
            .collect();
        let mut targets = Vec::new();
        if !runs.is_empty() {
            // Local intermediates may already have finished and left ChildStops.
            let store = self.store.lock().map_err(crate::e)?;
            for run in runs {
                let mut parent = Some(run.parent);
                let mut seen = std::collections::HashSet::new();
                while let Some(id) = parent {
                    if run.tid == thread || id == thread {
                        targets.push(run);
                        break;
                    }
                    if !seen.insert(id) {
                        break;
                    }
                    parent = store
                        .thread(id)
                        .map_err(crate::e)?
                        .and_then(|t| t.parent_id);
                }
            }
        }
        if targets.is_empty() {
            return self.peers.get().map_or(Ok(()), |peers| {
                peers.with(|m| m.stop_continuation(thread, None))
            });
        }
        let peers = self
            .peers
            .get()
            .ok_or("The linked computer cannot be reached.")?;
        peers.with(|m| {
            let mut result = m.stop_continuation(thread, None);
            for r in targets {
                let next = match r.binding {
                    Some(b) => m.request_device_stop(
                        r.tid,
                        &b.peer_key,
                        &b.chat_id,
                        &b.run_id,
                        &b.message_id,
                    ),
                    None => Err("The linked run is still connecting. Try Stop again.".into()),
                };
                result = result.and(next);
            }
            result
        })
    }

    pub(crate) fn open_remote_target(
        self: &Arc<Self>,
        parent: i64,
        agent: &str,
        mate: Option<&sequence_core::teammates::Teammate>,
        device: Option<&str>,
        prompt: &str,
        pick: Option<&crate::peers::devices::DevicePick>,
    ) -> Result<(i64, String), String> {
        let title = delegation_title(prompt);
        // Its header names the model sent, as a local side thread's does. The marker names no provider and a follow-up
        // runs the thread's agent with it, so a pick of another provider writes none.
        let run = pick.filter(|p| p.provider == agent).and_then(|p| {
            sequence_core::providers::delegate_args(
                &p.provider,
                p.model.as_deref(),
                p.effort.as_deref(),
            )
            .ok()
        });
        let (tid, task_id) = {
            let s = self.store.guard();
            let provider = pick.map_or(agent, |p| p.provider.as_str());
            if let Some(why) = sequence_core::workspace_rules::agent_barred(&s, parent, provider) {
                return Err(why);
            }
            let project = s
                .thread(parent)
                .map_err(|e| e.to_string())?
                .and_then(|t| t.project)
                .filter(|p| !p.trim().is_empty());
            s.create_remote_task_on(
                &title,
                agent,
                parent,
                project.as_deref(),
                prompt,
                &mate.map(crate::teammates::marker).unwrap_or_default(),
                device,
                run.as_ref().and_then(model_marker).as_deref(),
            )
            .map_err(|e| e.to_string())?
        };
        let profile = mate.map(crate::teammates::view);
        let model = run
            .as_ref()
            .and_then(|r| r.model.clone())
            .or_else(|| mate.and_then(|t| t.model.clone()));
        let _ = self.events.send("thread://spawned", json!({ "parent": parent, "thread_id": tid, "agent": agent, "title": title, "prompt": prompt, "task_id": task_id, "model": model, "queued": false, "teammate": profile, "device": device }));
        let tx = self.register_task(&task_id, tid, agent, mate.and_then(|t| t.model.as_deref()));
        self.remote.guard().insert(
            task_id.clone(),
            RemoteSide {
                tid,
                parent,
                agent: agent.to_string(),
                title,
                tx,
                binding: None,
                machine_pick: None,
            },
        );
        Ok((tid, task_id))
    }

    pub(crate) fn mark_machine_pick(&self, task: &str, pick: &crate::peers::devices::DevicePick) {
        if let (Some(r), Some(model)) = (self.remote.guard().get_mut(task), &pick.model) {
            r.machine_pick = Some(sequence_core::context_handoff::Side {
                agent: pick.provider.clone(),
                model: model.clone(),
                effort: pick.effort.clone(),
            });
        }
    }

    /// One event of a remote side thread's run, shown in its thread like a local one's. The model the run reports, when
    /// it is not the one sent (a computer that ran its own), becomes the model its header names.
    pub fn remote_event(&self, thread: i64, ev: &Value) {
        let reported = (ev["type"] == "session")
            .then(|| ev["model"].as_str())
            .flatten();
        if let Some(model) = reported.map(str::trim).filter(|m| !m.is_empty()) {
            self.remote_model(thread, model);
        }
        let _ = self.events.send(
            "thread://event",
            json!({ "thread_id": thread, "event": ev }),
        );
    }

    /// An error line in a remote side thread's stream.
    fn remote_error(&self, thread: i64, message: impl Into<String>) {
        let message = message.into();
        self.remote_event(thread, &json!(AgentEvent::Error { message }));
    }

    /// Only a thread with a marker (the pick was its agent's): a report it resolves names the model a follow-up runs, one
    /// it does not (an ACP agent's display name) names only the label. The effort sent stays where that model takes it.
    pub(super) fn remote_model(&self, thread: i64, reported: &str) {
        let Ok(s) = self.store.lock() else { return };
        let (Some(sent), effort) = sequence_core::team::asked_of(&s, thread) else {
            return;
        };
        let reg = sequence_core::providers::registry();
        let Some(p) = (s.thread(thread).ok().flatten()).and_then(|t| reg.provider(&t.agent)) else {
            return;
        };
        let id = p.resolve_model(reported);
        let label = match &id {
            Some(id) => p.model_label(id),
            None => reported
                .chars()
                .filter(|c| !c.is_control())
                .take(80)
                .collect(),
        };
        if label == p.model_label(&sent) {
            return;
        }
        let model = id.unwrap_or(sent);
        let takes = |e: &String| p.model(&model).is_none_or(|m| m.efforts.contains(e));
        let effort = effort.filter(takes);
        let mark = json!({ "type": "model", "model": model, "effort": effort, "label": label });
        let _ = s.set_model_marker(thread, &mark.to_string());
    }

    /// Persist the exact peer binding after the outbox entry has been committed. The in-memory binding is set first so
    /// a fast peer response remains verifiable if the Store write itself fails; after a restart, only the durable one is used.
    pub fn bind_remote_task(
        &self,
        task_id: &str,
        peer_key: &str,
        chat_id: &str,
        run_id: &str,
        message_id: &str,
    ) -> Result<(), String> {
        {
            let mut remote = self.remote.guard();
            let r = remote
                .get_mut(task_id)
                .ok_or("remote task disappeared before binding")?;
            let binding = RemoteBinding::new(peer_key, chat_id, run_id, message_id);
            match &r.binding {
                Some(current) if *current != binding => {
                    return Err("remote task binding changed".into())
                }
                Some(_) => {}
                None => r.binding = Some(binding),
            }
        }
        let s = self.store.guard();
        if s.bind_remote_task(task_id, peer_key, chat_id, run_id, message_id)
            .map_err(crate::e)?
            || s.remote_task(task_id)
                .map_err(crate::e)?
                .is_some_and(|saved| {
                    remote_binding_matches(&saved, peer_key, chat_id, run_id, message_id)
                })
        {
            return Ok(());
        }
        Err("remote task binding could not be persisted".into())
    }

    /// A local ask setup failure is terminal for the child, but it has no peer receipt binding.
    pub fn fail_remote(&self, task_id: &str, text: &str) -> bool {
        let Some(r) = self.remote.guard().get(task_id).cloned() else {
            return false;
        };
        let saved = self.store.guard().finish_remote_task(
            task_id,
            sequence_core::store::RemoteTaskOutcome::Failed,
            text,
        );
        let unresolved = match saved {
            Ok(true) => None,
            Ok(false) => Some("The linked-computer setup failed, but its child failure could not be committed; this task is unresolved and will be marked unknown after restart.".to_string()),
            Err(e) => Some(format!(
                "Could not save linked-computer setup failure: {e}. This task is unresolved and will be marked unknown after restart."
            )),
        };
        // There is no peer binding or terminal retry source for a setup failure. An unsaved one resolves the current
        // waiter explicitly, and either way the unbound in-memory association goes, so it cannot wait forever or accept a
        // later unrelated peer event. The durable pending row is conservatively recovered as unknown.
        if let Some(message) = &unresolved {
            self.remote_error(r.tid, message);
            fail_remote_waiter(&r, task_id, message);
        }
        self.remote.guard().remove(task_id);
        if unresolved.is_some() {
            return false;
        }
        self.finish_child(
            r.tid,
            r.parent,
            &r.agent,
            &r.title,
            text,
            None,
            TaskStatus::Failed,
            ThreadStatus::Failed,
            None,
            task_id,
            &r.tx,
            None,
        );
        true
    }

    /// The linked run ended. Only a matching peer/chat/run/message binding may settle the local child. A task the app's
    /// restart left unknown is settled by a late result only when it was bound before the restart and the result names
    /// that same binding ([`Store::finish_late_remote_task`]); any other late result leaves it unknown.
    #[allow(clippy::too_many_arguments)]
    pub fn end_remote(
        &self,
        task_id: &str,
        peer_key: &str,
        chat_id: &str,
        run_id: &str,
        message_id: &str,
        thread_hint: Option<i64>,
        outcome: &PeerOutcome,
        text: &str,
    ) -> Result<bool, String> {
        let terminal_outcome = match outcome.kind {
            PeerOutcomeKind::Finished => sequence_core::store::RemoteTaskOutcome::Completed,
            PeerOutcomeKind::Stopped => sequence_core::store::RemoteTaskOutcome::Stopped,
            PeerOutcomeKind::Failed | PeerOutcomeKind::Limited => {
                sequence_core::store::RemoteTaskOutcome::Failed
            }
            PeerOutcomeKind::Unknown => return Ok(false),
        };
        let status = match terminal_outcome {
            sequence_core::store::RemoteTaskOutcome::Completed => TaskStatus::Done,
            sequence_core::store::RemoteTaskOutcome::Stopped => TaskStatus::Stopped,
            _ => TaskStatus::Failed,
        };
        let live = self.remote.guard().get(task_id).cloned();
        let receipt = RemoteBinding::new(peer_key, chat_id, run_id, message_id);
        if let Some(r) = &live {
            if r.binding.as_ref() != Some(&receipt) {
                self.remote_error(
                    r.tid,
                    "A linked-computer result did not match its saved peer, chat, run and prompt.",
                );
                return Ok(false);
            }
        }
        let warn = |message: String| {
            if let Some(tid) = live.as_ref().map(|r| r.tid).or(thread_hint) {
                self.remote_error(tid, message);
            }
        };
        let row = self.store.guard().remote_task(task_id);
        let Some(saved) = row.map_err(|e| {
            warn(format!("Could not load linked-computer task: {e}"));
            e.to_string()
        })?
        else {
            warn("The linked-computer result has no durable task association.".into());
            return Ok(false);
        };
        let matches = remote_binding_matches(&saved, peer_key, chat_id, run_id, message_id);
        if remote_state_is_terminal(&saved.state) {
            return Ok(matches
                && remote_state_matches_outcome(
                    &saved.state,
                    saved.terminal_outcome.as_deref(),
                    terminal_outcome,
                ));
        }
        let late = live.is_none();
        let r = if let Some(r) = live {
            // A fast receipt can beat the first write. The store only binds a completely unbound pending task.
            if !matches {
                self.bind_remote_task(task_id, peer_key, chat_id, run_id, message_id)
                    .inspect_err(|e| {
                        self.remote_error(
                            r.tid,
                            format!("Could not save linked-computer task binding: {e}"),
                        );
                    })?;
            }
            r
        } else {
            if saved.state != "unknown" || !matches {
                self.remote_error(
                    saved.thread_id,
                    "The linked-computer result arrived after restart; this task remains unknown.",
                );
                return Ok(false);
            }
            // After restart there is no live waiter. The lead reads the committed result from the store.
            RemoteSide {
                tid: saved.thread_id,
                parent: saved.parent_id,
                agent: saved.agent,
                title: saved.title,
                tx: watch::channel(TaskResult::new(task_id, TaskStatus::Running, "")).0,
                binding: Some(receipt),
                machine_pick: None,
            }
        };
        let saved = {
            let s = self.store.guard();
            if late {
                s.finish_late_remote_task(
                    task_id,
                    [peer_key, chat_id, run_id, message_id],
                    terminal_outcome,
                    text,
                )
            } else {
                s.finish_remote_task(task_id, terminal_outcome, text)
            }
        };
        let committed = saved.map_err(|e| {
            self.remote_error(r.tid, format!("Could not save linked-computer result: {e}"));
            e.to_string()
        })?;
        if !committed {
            // Unknown, mismatched, missing, duplicate or conflicting receipts never synthesize a terminal result.
            return Ok(false);
        }
        if let Some(pick) = r
            .machine_pick
            .as_ref()
            .filter(|_| status == TaskStatus::Done)
        {
            let s = self.store.guard();
            if crate::peers::devices::run_on(&s, r.parent).as_deref() == Some(peer_key) {
                if let Ok(Some(uid)) = s.thread_uid(r.parent) {
                    let _ = s.set_kv(
                        &format!("machine_model.{peer_key}.{uid}"),
                        &json!(pick).to_string(),
                    );
                }
            }
        }
        self.remote.guard().remove(task_id);
        // The stream Exit is withheld until the same transaction has stored the child result and final status.
        let stopped = status == TaskStatus::Stopped;
        self.remote_event(
            r.tid,
            &json!(AgentEvent::Exit {
                code: Some(i32::from(status == TaskStatus::Failed)),
                duration_ms: 0,
                stderr_tail: String::new(),
                termination: stopped.then_some(seq_providers::ExitTermination::Stopped),
            }),
        );
        // Remote projects are not local execution roots. Persist an explicit unverified summary,
        // but never run the receiving machine's settle checks against an unknown project.
        let run_status = match &outcome.kind {
            PeerOutcomeKind::Finished => sequence_core::settle::RunStatus::Finished,
            PeerOutcomeKind::Stopped => sequence_core::settle::RunStatus::Stopped,
            PeerOutcomeKind::Failed | PeerOutcomeKind::Limited => {
                sequence_core::settle::RunStatus::Failed
            }
            PeerOutcomeKind::Unknown => sequence_core::settle::RunStatus::Open,
        };
        let settlement =
            crate::settlement::settle_without_project(&self.store, r.tid, run_id, run_status);
        let _ = self.events.send("thread://settlement", &settlement);
        self.finish_child(
            r.tid,
            r.parent,
            &r.agent,
            &r.title,
            text,
            None,
            status,
            match status {
                TaskStatus::Done => ThreadStatus::Done,
                TaskStatus::Stopped => ThreadStatus::Stopped,
                _ => ThreadStatus::Failed,
            },
            settlement.persistence_error.as_deref(),
            task_id,
            &r.tx,
            None,
        );
        Ok(true)
    }
}
