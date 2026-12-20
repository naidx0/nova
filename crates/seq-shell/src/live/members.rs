//! Group chat members: a member's run, its usage and its end.
use super::*;

impl Live {
    /// What a group chat member's turn leaves on its thread, as a one-to-one turn's pump does: each Usage event it
    /// reported in the store (what Metrics windows on) and in usage.db (Settings > Usage), under the session and model
    /// its Session event named.
    pub fn note_member_usage(
        self: &Arc<Self>,
        run_id: &str,
        thread_id: i64,
        agent: &str,
        session_id: &str,
        model: &str,
        ev: &AgentEvent,
    ) {
        if !matches!(ev, AgentEvent::Usage { .. }) {
            return;
        }
        let day = format!(
            "d{}",
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .map(|d| d.as_secs() / 86_400)
                .unwrap_or(0)
        );
        let kept = self
            .store
            .guard()
            .record_run_event_id(run_id, thread_id, agent, &day, ev);
        if let Err(err) = kept {
            eprintln!("[live] failed to store a member's usage: {err}");
        }
        if let Some(usage) = self.usage_db() {
            let account_id = self.account_for(thread_id, agent).account_id;
            let class = seq_usage::RunClass::ChatTurn;
            store_run_usage(
                &self.store,
                &usage,
                Some(run_id),
                thread_id,
                agent,
                &account_id,
                session_id,
                model,
                class,
                ev,
            );
        }
    }

    /// A group member's event of its run `run`, which answers in thread `thread` under member `by`: kept there (its
    /// failure or limit is the turn's own card row, `groupchat::end_row`, stored once elsewhere), and told to the
    /// thread's watchers stamped with the uid its row travels under, read in the lock its write held, as a turn's pump
    /// does (a step as it may leave the proof store, `proof::shared_step`).
    pub fn keep_member_event(
        &self,
        thread: i64,
        run: &str,
        by: &str,
        ev: &AgentEvent,
    ) -> Result<(), String> {
        // As a turn's pump keeps and tells it: a step that is not a command leaves without its output's hash.
        let ev = &sequence_core::proof::shared_step(ev.clone());
        let watchers = self.taps.of(thread);
        let uid = match ev {
            AgentEvent::Error { .. } | AgentEvent::Paused { .. } => None,
            _ => {
                let s = self.store.lock().map_err(|e| e.to_string())?;
                let row = s
                    .keep_event_by(thread, ev, Some(by))
                    .map_err(|e| e.to_string())?;
                self.taps.stamp(&watchers, || stamp_of(&s, ev, row))
            }
        };
        tap_out(&watchers, thread, ev, uid, Some(run));
        Ok(())
    }

    /// A group member's run `run` in thread `thread` is over, however it ended: its watchers hear its end, as they hear
    /// a turn's process exit.
    pub fn member_run_ended(&self, thread: i64, run: &str) {
        let exit = AgentEvent::Exit {
            code: None,
            duration_ms: 0,
            stderr_tail: String::new(),
            termination: None,
        };
        self.taps.tell(thread, &exit, None, Some(run));
    }

    /// The end of a group chat member's turn on its thread: done when it finished, stopped when it was stopped (as a
    /// stopped run's exit reads), failed when it failed or hit its limit. Finished on the Usage page counts done threads.
    pub fn note_member_end(&self, thread_id: i64, outcome: &fo::Outcome) {
        let status = match outcome {
            fo::Outcome::Finished => ThreadStatus::Done,
            fo::Outcome::Stopped => ThreadStatus::Stopped,
            fo::Outcome::Failed(_) | fo::Outcome::Limit(_) => ThreadStatus::Failed,
        };
        let at = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_millis() as i64)
            .unwrap_or_default();
        let set = self.store.guard().set_thread_status(thread_id, status, at);
        if let Err(err) = set {
            eprintln!("[live] failed to settle a member's thread: {err}");
        }
    }

    /// Nova MCP slice 2 (`agent_spawn`): start `pilot` (a teammate id, `mate:<id>` too; `None`: the thread's own agent)
    /// on `task` in a sub-thread of `parent`, as a side thread whose turn `await` waits on. Refused in one line past the
    /// sub-thread depth cap. Returns `{handle, thread_id, pilot, name, agent}`.
    pub fn spawn_member(
        self: &Arc<Self>,
        parent: i64,
        task: &str,
        pilot: Option<&str>,
        judge: Judge,
        depth: u32,
    ) -> Result<Value, String> {
        use sequence_core::threadtools::MAX_DEPTH;
        let (agent, mate) = {
            let s = self.store.guard();
            let at = s.thread_depth(parent).map_err(|e| e.to_string())? + 1;
            if at > MAX_DEPTH {
                return Err(format!(
                    "Sub-threads nest at most {MAX_DEPTH} deep; this one would be depth {at}."
                ));
            }
            match pilot {
                Some(c) => {
                    let id = sequence_core::groupchat::member_teammate(c)
                        .unwrap_or(c)
                        .to_lowercase();
                    let t = s
                        .teammate(&id)
                        .ok()
                        .flatten()
                        .ok_or_else(|| format!("No Pilot is called {c}."))?;
                    (t.agent.clone(), Some(t))
                }
                None => {
                    let t = s
                        .thread(parent)
                        .map_err(|e| e.to_string())?
                        .ok_or_else(|| format!("Thread {parent} does not exist."))?;
                    (t.agent, None)
                }
            }
        };
        let reg = crate::Api::run_models_for(Some(self));
        let run = {
            let s = self.store.lock().map_err(|e| e.to_string())?;
            sequence_core::groupchat::spawn_run_in(&reg, &s, parent, &agent, mate.as_ref())?
        };
        let name = mate.as_ref().map(|t| t.name.clone()).unwrap_or_else(|| {
            sequence_core::providers::registry()
                .provider(&agent)
                .map_or(agent.clone(), |p| p.name.clone())
        });
        let member = mate
            .as_ref()
            .map(|t| sequence_core::groupchat::mate_member_id(&t.id))
            .unwrap_or_else(|| agent.clone());
        let (tid, handle) = self.spawn_side_in(
            SideSpawn {
                parent,
                agent: agent.clone(),
                run,
                prompt: task.to_string(),
                title: None,
                depth,
                judge,
                teammate: mate,
                capped: true,
            },
            false,
        )?;
        Ok(
            json!({"handle": handle, "thread_id": tid, "pilot": member, "captain": member, "name": name, "agent": agent}),
        )
    }
}
