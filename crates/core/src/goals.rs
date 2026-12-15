//! A thread's goal (docs/redesign/GAPS.md 2.3; the goal tray of screens 102 to 104): a title, steps that each have an
//! owner and a state, and the goal's own state. A thread has at most one open goal (active or paused); without one, the
//! agent's newest `plan` event stands in for it, so the tray shows "1 of 3" for a plain run too.
use crate::changes::Change;
use crate::chatapi::ApiError;
use crate::event::PlanStatus;
use crate::store::{now, Store};
use crate::AgentEvent;
use rusqlite::{params, OptionalExtension};
use serde::{Deserialize, Serialize};

const STEPS_MAX: usize = 20;
const OPEN: &str = "state IN ('active','paused')";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum GoalState {
    Active,
    Paused,
    Done,
    Stopped,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum StepState {
    #[default]
    Waiting,
    Running,
    Done,
    Failed,
}

/// Who a step is for: a pilot, an agent's model, or a person in the chat. Exactly one of the three.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Owner {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[serde(alias = "captain")]
    pub pilot: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub provider: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub member: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct GoalStep {
    #[serde(default)]
    pub id: String,
    pub text: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub owner: Option<Owner>,
    #[serde(default)]
    pub state: StepState,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Goal {
    /// `None` for a plan standing in for a goal.
    pub id: Option<i64>,
    pub thread_id: i64,
    pub title: String,
    pub steps: Vec<GoalStep>,
    pub state: GoalState,
    /// "goal" (set by `goal_set`) or "plan" (the agent's newest plan).
    pub source: &'static str,
    pub created_at: i64,
    pub updated_at: i64,
    /// When the person wants it done (epoch ms), if they said; Home lists open goals by it.
    pub due_at: Option<i64>,
}

fn word(s: GoalState) -> String {
    serde_json::to_value(s)
        .ok()
        .and_then(|v| v.as_str().map(String::from))
        .unwrap_or_default()
}

fn check_steps(mut steps: Vec<GoalStep>) -> Result<Vec<GoalStep>, ApiError> {
    if steps.len() > STEPS_MAX {
        return Err(ApiError::invalid(format!(
            "A goal has at most {STEPS_MAX} steps."
        )));
    }
    for (i, s) in steps.iter_mut().enumerate() {
        s.text = s.text.split_whitespace().collect::<Vec<_>>().join(" ");
        if s.text.is_empty() || s.text.chars().count() > 200 {
            return Err(ApiError::invalid("Write each step in 1 to 200 characters."));
        }
        if s.id.trim().is_empty() {
            s.id = format!("s{}", i + 1);
        }
        if let Some(o) = &s.owner {
            let kinds = [
                o.pilot.is_some(),
                o.provider.is_some() && o.model.is_some(),
                o.member.is_some(),
            ];
            let loose = o.provider.is_some() != o.model.is_some();
            if loose || kinds.iter().filter(|k| **k).count() != 1 {
                return Err(ApiError::invalid(
                    "A step's owner is a pilot, a provider and model, or a member.",
                ));
            }
        }
    }
    let mut ids = std::collections::HashSet::new();
    if !steps.iter().all(|s| ids.insert(s.id.clone())) {
        return Err(ApiError::invalid("Two steps have the same id."));
    }
    Ok(steps)
}

fn goal_row(r: &rusqlite::Row) -> rusqlite::Result<Goal> {
    let state: String = r.get(4)?;
    Ok(Goal {
        id: Some(r.get(0)?),
        thread_id: r.get(1)?,
        title: r.get(2)?,
        steps: crate::json_from_str(&r.get::<_, String>(3)?).unwrap_or_default(),
        state: serde_json::from_value(serde_json::Value::String(state))
            .unwrap_or(GoalState::Stopped),
        source: "goal",
        created_at: r.get(5)?,
        updated_at: r.get(6)?,
        due_at: r.get(7)?,
    })
}

const COLS: &str = "id, thread_id, title, steps, state, created_at, updated_at, due_at";

impl Store {
    fn goal_where(&self, cond: &str, p: i64) -> rusqlite::Result<Option<(Goal, i64)>> {
        self.conn
            .query_row(
                &format!(
                    "SELECT {COLS}, seen_msg FROM goals WHERE {cond} ORDER BY id DESC LIMIT 1"
                ),
                [p],
                |r| Ok((goal_row(r)?, r.get(8)?)),
            )
            .optional()
    }

    fn newest_msg(&self, thread_id: i64) -> rusqlite::Result<i64> {
        self.conn.query_row(
            "SELECT COALESCE(MAX(id),0) FROM messages WHERE thread_id=?1",
            [thread_id],
            |r| r.get(0),
        )
    }

    /// The agent's newest plan after message `after`, as a goal.
    fn plan_goal(&self, thread_id: i64, title: &str, after: i64) -> rusqlite::Result<Option<Goal>> {
        let row: Option<(String, i64)> = self
            .conn
            .query_row(
                "SELECT body, created_at FROM messages WHERE thread_id=?1 AND kind='plan' AND id>?2 ORDER BY id DESC LIMIT 1",
                params![thread_id, after],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .optional()?;
        let Some((body, at)) = row else {
            return Ok(None);
        };
        let Ok(AgentEvent::Plan { items }) = crate::json_from_str(&body) else {
            return Ok(None);
        };
        let steps: Vec<GoalStep> = items
            .into_iter()
            .enumerate()
            .map(|(i, p)| GoalStep {
                id: format!("p{}", i + 1),
                text: p.text,
                owner: None,
                state: match p.status {
                    PlanStatus::Pending => StepState::Waiting,
                    PlanStatus::Active => StepState::Running,
                    PlanStatus::Done => StepState::Done,
                },
            })
            .collect();
        // Done is the run's record, not the plan the agent wrote: a last run that edited after its last check stays open.
        let checked = self
            .latest_settle_summary(thread_id)
            .ok()
            .flatten()
            .and_then(|p| p.summary.completion)
            .is_none_or(|c| c.verified);
        let done = checked && !steps.is_empty() && steps.iter().all(|s| s.state == StepState::Done);
        Ok(Some(Goal {
            id: None,
            thread_id,
            title: title.to_string(),
            steps,
            state: if done {
                GoalState::Done
            } else {
                GoalState::Active
            },
            source: "plan",
            created_at: at,
            updated_at: at,
            due_at: None,
        }))
    }

    /// The thread's open goal (active or paused); else the agent's newest plan since the last goal closed; else that
    /// closed goal; else nothing.
    pub fn goal_get(&self, thread_id: i64) -> Result<Option<Goal>, ApiError> {
        let thread = self
            .thread(thread_id)?
            .ok_or_else(|| ApiError::not_found(format!("There is no thread {thread_id}.")))?;
        if let Some((g, _)) = self.goal_where(&format!("thread_id=?1 AND {OPEN}"), thread_id)? {
            return Ok(Some(g));
        }
        let closed = self.goal_where("thread_id=?1", thread_id)?;
        let after = closed.as_ref().map_or(0, |(_, seen)| *seen);
        if let Some(plan) = self.plan_goal(thread_id, &thread.title, after)? {
            return Ok(Some(plan));
        }
        Ok(closed.map(|(g, _)| g))
    }

    /// What a turn in the thread is told of its goal (the goal is wired into the back end, not only drawn): the
    /// active goal's title and its steps with who has each and how far it is, as a paragraph ahead of the request.
    /// `None` without one: a paused or closed goal, or an agent's plan standing in for one, says nothing.
    pub fn goal_note(&self, thread_id: i64) -> Option<String> {
        let (g, _) = self
            .goal_where(&format!("thread_id=?1 AND {OPEN}"), thread_id)
            .ok()??;
        if g.state != GoalState::Active {
            return None;
        }
        let mut out = format!("The goal of this thread: {}\n", g.title);
        if !g.steps.is_empty() {
            out.push_str("Its steps:\n");
        }
        for step in &g.steps {
            let who = step.owner.as_ref().and_then(|o| {
                o.pilot
                    .as_deref()
                    .or(o.member.as_deref())
                    .or(o.model.as_deref())
            });
            let state = match step.state {
                StepState::Waiting => "to do",
                StepState::Running => "in progress",
                StepState::Done => "done",
                StepState::Failed => "failed",
            };
            match who {
                Some(w) => out.push_str(&format!("- {} ({w}): {state}\n", step.text)),
                None => out.push_str(&format!("- {}: {state}\n", step.text)),
            }
        }
        out.push('\n');
        Some(out)
    }

    /// Set the thread's goal: the open one changes, else a new one starts. Every step done makes it done.
    pub fn goal_set(
        &self,
        thread_id: i64,
        title: &str,
        steps: Vec<GoalStep>,
    ) -> Result<Goal, ApiError> {
        if self.thread(thread_id)?.is_none() {
            return Err(ApiError::not_found(format!(
                "There is no thread {thread_id}."
            )));
        }
        let title = title.split_whitespace().collect::<Vec<_>>().join(" ");
        if title.is_empty() || title.chars().count() > 120 {
            return Err(ApiError::invalid("Name the goal in 1 to 120 characters."));
        }
        let steps = check_steps(steps)?;
        let done = !steps.is_empty() && steps.iter().all(|s| s.state == StepState::Done);
        let json = crate::json_to_string(&steps).unwrap_or_else(|_| "[]".into());
        let (t, seen) = (now(), self.newest_msg(thread_id)?);
        let id = match self.goal_where(&format!("thread_id=?1 AND {OPEN}"), thread_id)? {
            Some((g, _)) => {
                let state = if done { GoalState::Done } else { g.state };
                self.conn.execute(
                    "UPDATE goals SET title=?2, steps=?3, state=?4, seen_msg=?5, updated_at=?6 WHERE id=?1",
                    params![g.id, title, json, word(state), seen, t],
                )?;
                g.id.unwrap_or_default()
            }
            None => {
                let state = if done {
                    GoalState::Done
                } else {
                    GoalState::Active
                };
                self.conn.execute(
                    "INSERT INTO goals(thread_id, title, steps, state, seen_msg, created_at, updated_at) VALUES(?1,?2,?3,?4,?5,?6,?6)",
                    params![thread_id, title, json, word(state), seen, t],
                )?;
                self.conn.last_insert_rowid()
            }
        };
        self.goal_changed(id)
    }

    fn goal_changed(&self, id: i64) -> Result<Goal, ApiError> {
        let (g, _) = self
            .goal_where("id=?1", id)?
            .ok_or_else(|| ApiError::not_found(format!("There is no goal {id}.")))?;
        self.changed(Change::Goal {
            thread_id: g.thread_id,
        });
        Ok(g)
    }

    fn goal_move(&self, id: i64, from: &[GoalState], to: GoalState) -> Result<Goal, ApiError> {
        let (g, _) = self
            .goal_where("id=?1", id)?
            .ok_or_else(|| ApiError::not_found(format!("There is no goal {id}.")))?;
        if !from.contains(&g.state) {
            return Err(ApiError::conflict(format!(
                "The goal is {}.",
                word(g.state)
            )));
        }
        let seen = self.newest_msg(g.thread_id)?;
        self.conn.execute(
            "UPDATE goals SET state=?2, seen_msg=?3, updated_at=?4 WHERE id=?1",
            params![id, word(to), seen, now()],
        )?;
        self.goal_changed(id)
    }

    /// Pause an active goal or resume a paused one. A paused goal holds the thread's next-turn queue.
    pub fn goal_pause(&self, id: i64, paused: bool) -> Result<Goal, ApiError> {
        if paused {
            self.goal_move(
                id,
                &[GoalState::Active, GoalState::Paused],
                GoalState::Paused,
            )
        } else {
            self.goal_move(
                id,
                &[GoalState::Paused, GoalState::Active],
                GoalState::Active,
            )
        }
    }

    /// Stop an open goal for good; the thread's next plan stands in again until a new goal is set.
    pub fn goal_stop(&self, id: i64) -> Result<Goal, ApiError> {
        self.goal_move(
            id,
            &[GoalState::Active, GoalState::Paused],
            GoalState::Stopped,
        )
    }

    /// Set or clear when an open goal is due (epoch ms); a done or stopped goal is `conflict`.
    pub fn goal_due(&self, id: i64, due_at: Option<i64>) -> Result<Goal, ApiError> {
        let n = self.conn.execute(
            &format!("UPDATE goals SET due_at=?2, updated_at=?3 WHERE id=?1 AND {OPEN}"),
            params![id, due_at, now()],
        )?;
        if n == 0 {
            self.goal_where("id=?1", id)?
                .ok_or_else(|| ApiError::not_found(format!("There is no goal {id}.")))?;
            return Err(ApiError::conflict("Only an open goal takes a due date."));
        }
        self.goal_changed(id)
    }

    /// Whether the thread's open goal is paused.
    pub fn goal_paused(&self, thread_id: i64) -> rusqlite::Result<bool> {
        Ok(self
            .goal_where(&format!("thread_id=?1 AND {OPEN}"), thread_id)?
            .is_some_and(|(g, _)| g.state == GoalState::Paused))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sync::Mutex;
    use serde_json::json;
    use std::sync::Arc;

    fn plan(s: &Store, t: i64, items: serde_json::Value) {
        let ev: AgentEvent =
            serde_json::from_value(json!({ "type": "plan", "items": items })).unwrap();
        s.record_event(t, "claude", "d1", &ev).unwrap();
    }

    fn steps(v: serde_json::Value) -> Vec<GoalStep> {
        serde_json::from_value(v).unwrap()
    }

    #[test]
    fn a_plan_stands_in_until_a_goal_is_set_and_after_it_closes() {
        let mut s = Store::memory_db().unwrap();
        let seen = Arc::new(Mutex::new(vec![]));
        let to = seen.clone();
        // Only the changes this test is about: a message write also tells `thread://messages` (the sidebar's), which
        // `changes` tests on its own.
        s.set_change_hook(move |c| {
            if c.event() != "thread://messages" {
                to.lock().unwrap().push(c.clone())
            }
        });
        let t = s.create_thread("Pricing editor", "claude", None).unwrap();
        assert_eq!(s.goal_get(t).unwrap(), None);
        plan(
            &s,
            t,
            json!([{ "text": "Draft three tiers", "status": "done" }, { "text": "Build editor", "status": "active" },
                           { "text": "Review copy" }]),
        );
        let g = s.goal_get(t).unwrap().unwrap();
        assert_eq!(
            (g.id, g.source, g.title.as_str(), g.state),
            (None, "plan", "Pricing editor", GoalState::Active)
        );
        let st: Vec<(&str, StepState)> = g.steps.iter().map(|x| (x.id.as_str(), x.state)).collect();
        assert_eq!(
            st,
            [
                ("p1", StepState::Done),
                ("p2", StepState::Running),
                ("p3", StepState::Waiting)
            ]
        );
        assert_eq!(
            seen.lock().unwrap().as_slice(),
            [Change::Goal { thread_id: t }],
            "the plan event"
        );

        let g = s
            .goal_set(t, " Pricing editor  live on Nova ", steps(json!([
                { "text": "Draft three tiers", "owner": { "provider": "xai", "model": "grok-4" }, "state": "done" },
                { "text": "Build editor", "owner": { "pilot": "researcher" }, "state": "running" },
                { "text": "Review copy", "owner": { "member": "jordan" } }])))
            .unwrap();
        assert_eq!(
            (g.source, g.title.as_str(), g.state),
            ("goal", "Pricing editor live on Nova", GoalState::Active)
        );
        assert_eq!(
            g.steps.iter().map(|x| x.id.as_str()).collect::<Vec<_>>(),
            ["s1", "s2", "s3"]
        );
        plan(&s, t, json!([{ "text": "Something else" }]));
        assert_eq!(
            s.goal_get(t).unwrap().unwrap(),
            g,
            "an open goal wins over a plan"
        );

        let stopped = s.goal_stop(g.id.unwrap()).unwrap();
        assert_eq!(stopped.state, GoalState::Stopped);
        assert_eq!(
            s.goal_get(t).unwrap().unwrap(),
            stopped,
            "the old plan is from before the stop"
        );
        plan(
            &s,
            t,
            json!([{ "text": "Write the launch email", "status": "active" }]),
        );
        assert_eq!(
            s.goal_get(t).unwrap().unwrap().steps[0].text,
            "Write the launch email"
        );
        let again = s.goal_set(t, "Launch email", vec![]).unwrap();
        assert_ne!(again.id, g.id, "a new goal after a stopped one");
        assert_eq!(s.goal_get(t).unwrap(), Some(again));
    }

    #[test]
    fn a_turn_is_told_the_active_goal_and_nothing_else() {
        let s = Store::memory_db().unwrap();
        let t = s.create_thread("Launch", "claude", None).unwrap();
        assert_eq!(s.goal_note(t), None, "no goal");
        let step = |text: &str, who: Option<&str>, state| GoalStep {
            id: String::new(),
            text: text.into(),
            owner: who.map(|w| Owner {
                pilot: Some(w.into()),
                ..Default::default()
            }),
            state,
        };
        s.goal_set(
            t,
            "Signup form live on the new site",
            vec![
                step("Build the form", Some("Shipper"), StepState::Done),
                step("Ask Alex for final copy", Some("Lead"), StepState::Running),
                step("Draft the launch email", None, StepState::Waiting),
            ],
        )
        .unwrap();
        assert_eq!(
            s.goal_note(t).unwrap(),
            "The goal of this thread: Signup form live on the new site\nIts steps:\n- Build the form (Shipper): done\n- Ask Alex for final copy (Lead): in progress\n- Draft the launch email: to do\n\n"
        );
        // Paused, it says nothing; resumed, it is back.
        let id = s.goal_get(t).unwrap().unwrap().id.unwrap();
        s.conn
            .execute("UPDATE goals SET state='paused' WHERE id=?1", [id])
            .unwrap();
        assert_eq!(s.goal_note(t), None, "paused");
        s.conn
            .execute("UPDATE goals SET state='done' WHERE id=?1", [id])
            .unwrap();
        assert_eq!(s.goal_note(t), None, "done");
    }

    #[test]
    fn goal_set_checks_its_input_and_finishes_when_every_step_is_done() {
        let s = Store::memory_db().unwrap();
        let t = s.create_thread("Competitor sheet", "claude", None).unwrap();
        for (title, bad) in [
            ("", json!([])),
            ("Sheet", json!([{ "text": " " }])),
            (
                "Sheet",
                json!([{ "text": "a", "owner": { "provider": "openai" } }]),
            ),
            (
                "Sheet",
                json!([{ "text": "a", "owner": { "pilot": "atlas", "member": "kim" } }]),
            ),
            (
                "Sheet",
                json!([{ "id": "x", "text": "a" }, { "id": "x", "text": "b" }]),
            ),
            (
                "Sheet",
                json!((0..21)
                    .map(|i| json!({ "text": format!("step {i}") }))
                    .collect::<Vec<_>>()),
            ),
        ] {
            assert_eq!(
                s.goal_set(t, title, steps(bad.clone())).unwrap_err().code,
                "invalid",
                "{title} {bad}"
            );
        }
        assert_eq!(
            s.goal_set(999, "Sheet", vec![]).unwrap_err().code,
            "not_found"
        );
        let g = s
            .goal_set(
                t,
                "Sheet",
                steps(json!([{ "text": "Pull prices", "state": "done" }, { "text": "Build" }])),
            )
            .unwrap();
        let id = g.id.unwrap();
        let g = s.goal_set(t, "Sheet", steps(json!([{ "text": "Pull prices", "state": "done" }, { "text": "Build", "state": "done" }]))).unwrap();
        assert_eq!(
            (g.id, g.state),
            (Some(id), GoalState::Done),
            "same goal, now done"
        );
        assert_eq!(s.goal_pause(id, true).unwrap_err().code, "conflict");
    }

    #[test]
    fn pause_resume_and_stop_move_only_an_open_goal() {
        let s = Store::memory_db().unwrap();
        let t = s.create_thread("Watch pages", "claude", None).unwrap();
        let id = s.goal_set(t, "Watch pages", vec![]).unwrap().id.unwrap();
        assert!(!s.goal_paused(t).unwrap());
        assert_eq!(s.goal_pause(id, true).unwrap().state, GoalState::Paused);
        assert!(s.goal_paused(t).unwrap());
        assert_eq!(
            s.goal_pause(id, true).unwrap().state,
            GoalState::Paused,
            "pausing twice is fine"
        );
        assert_eq!(s.goal_pause(id, false).unwrap().state, GoalState::Active);
        assert_eq!(s.goal_stop(id).unwrap().state, GoalState::Stopped);
        assert_eq!(s.goal_stop(id).unwrap_err().code, "conflict");
        assert_eq!(s.goal_pause(id, false).unwrap_err().code, "conflict");
        assert_eq!(s.goal_stop(4242).unwrap_err().code, "not_found");
        assert!(!s.goal_paused(t).unwrap());
    }

    /// Slice A wired: a plan the agent marked all done is Done only when the thread's last run's completion record says
    /// its edits were checked; an unchecked last run keeps the goal open.
    #[test]
    fn a_plan_marked_done_is_done_only_when_the_last_runs_record_is_verified() {
        use crate::settle::{RunStatus, SettleSummary};
        let s = Store::memory_db().unwrap();
        let t = s.create_thread("Parser", "claude", None).unwrap();
        plan(
            &s,
            t,
            json!([{ "text": "Fix the parser", "status": "done" }]),
        );
        assert_eq!(
            s.goal_get(t).unwrap().unwrap().state,
            GoalState::Done,
            "no record: as before"
        );
        let record = |verified: bool| crate::proof::Completion {
            verified,
            last_check: None,
            edits_after_check: usize::from(!verified),
            reason: (!verified).then(|| {
                "The Pilot edited files 1 times and never ran the project's tests or build.".into()
            }),
        };
        let summary = |c| {
            SettleSummary::build(RunStatus::Finished, vec![], vec![], vec![])
                .with_completion(Some(c))
        };
        s.record_settle_summary(t, "run-1", &summary(record(false)))
            .unwrap();
        assert_eq!(s.goal_get(t).unwrap().unwrap().state, GoalState::Active);
        s.record_settle_summary(t, "run-2", &summary(record(true)))
            .unwrap();
        assert_eq!(s.goal_get(t).unwrap().unwrap().state, GoalState::Done);
    }
}
