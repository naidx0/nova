//! Home's overview in one read (docs/redesign/GAPS.md 2.7, screen 401): what runs and what finished today, spend, open
//! goals by due date, the pilots and what they do, what waits for the person, and the newest results.
use crate::chatapi::ApiError;
use crate::goals::{GoalState, GoalStep, StepState};
use crate::pilots::{PilotState, PilotStatus};
use crate::store::Store;
use crate::waiting::WaitingItem;
use rusqlite::OptionalExtension;
use serde::{Deserialize, Serialize};

/// A goal is due soon when its date is at most this far ahead (or already past).
pub const DUE_SOON_MS: i64 = 7 * 24 * 60 * 60 * 1000;
/// How many results Home lists.
pub const RECENT_MAX: usize = 8;

/// What the usage store says was spent (seq-usage `Usage::spend`): priced cost of today and of this month, local days,
/// and the tokens of models with no price, which are not in either sum (unpriced, never $0).
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Spend {
    pub today_usd: f64,
    pub month_usd: f64,
    pub unpriced_tokens: u64,
    /// This month's priced spend of each Pilot by id (#1042), for its own limit; left out of Home's JSON when empty.
    #[serde(default, skip_serializing_if = "std::collections::BTreeMap::is_empty")]
    #[serde(alias = "captains")]
    pub pilots: std::collections::BTreeMap<String, f64>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct HomeStats {
    /// Threads running now.
    pub running: usize,
    /// Pilots thinking, searching or working.
    pub pilots_running: usize,
    /// Runs that finished done today, and factory tickets done today.
    pub done_today: usize,
    /// Factory tickets done today (done needs their commit on main).
    pub merged_today: usize,
    /// `None` when the usage store could not be read.
    pub spend_today_usd: Option<f64>,
    pub open_goals: usize,
    /// Open goals due within [`DUE_SOON_MS`], or overdue.
    pub due_soon: usize,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct OpenGoal {
    pub id: i64,
    pub thread_id: i64,
    pub title: String,
    pub state: GoalState,
    pub due_at: Option<i64>,
    pub steps_done: usize,
    pub steps: usize,
}

/// A pilot as Home's card draws it: its live status with its name, agent and model, and since when it works on its task.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct PilotCard {
    #[serde(flatten)]
    pub status: PilotStatus,
    pub name: String,
    pub agent: String,
    pub model: Option<String>,
    pub since: Option<i64>,
}

/// A finished run or ticket: `kind` "run" (a thread) or "ticket"; `outcome` "done", "failed" or "merged".
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Recent {
    pub kind: &'static str,
    pub id: i64,
    pub title: String,
    pub outcome: &'static str,
    pub at: i64,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct HomeOverview {
    pub now: i64,
    pub stats: HomeStats,
    /// The spend cap and what was spent in its period ("Cap off" on the Spend card).
    pub cap: crate::limits::CapState,
    pub goals: Vec<OpenGoal>,
    pub pilots: Vec<PilotCard>,
    pub waiting: Vec<WaitingItem>,
    /// `None` when the usage store could not be read.
    pub usage: Option<Spend>,
    pub recent: Vec<Recent>,
}

/// The local midnight before `now` in `tz`.
pub fn day_start(now: i64, tz: &jiff::tz::TimeZone) -> i64 {
    jiff::Timestamp::from_millisecond(now)
        .ok()
        .and_then(|t| t.to_zoned(tz.clone()).start_of_day().ok())
        .map(|z| z.timestamp().as_millisecond())
        .unwrap_or(now - now.rem_euclid(86_400_000))
}

impl Store {
    fn count(&self, sql: &str, p: impl rusqlite::Params) -> rusqlite::Result<usize> {
        self.conn
            .query_row(sql, p, |r| r.get::<_, i64>(0))
            .map(|n| n as usize)
    }

    /// Open goals, the soonest due first, then the rest by their last change.
    pub fn open_goals(&self) -> rusqlite::Result<Vec<OpenGoal>> {
        self.rows(
            "SELECT id,thread_id,title,steps,state,due_at FROM goals WHERE state IN ('active','paused') \
             ORDER BY due_at IS NULL, due_at, updated_at DESC, id DESC",
            [],
            |r| {
                let steps: Vec<GoalStep> = crate::json_from_str(&r.get::<_, String>(3)?).unwrap_or_default();
                let state: String = r.get(4)?;
                Ok(OpenGoal {
                    id: r.get(0)?,
                    thread_id: r.get(1)?,
                    title: r.get(2)?,
                    state: if state == "paused" { GoalState::Paused } else { GoalState::Active },
                    due_at: r.get(5)?,
                    steps_done: steps.iter().filter(|s| s.state == StepState::Done).count(),
                    steps: steps.len(),
                })
            },
        )
    }

    /// Every pilot's card, in roster order.
    pub fn pilot_cards(&self) -> rusqlite::Result<Vec<PilotCard>> {
        let mates = self.teammates()?;
        let mut out = vec![];
        for status in self.pilots_status()? {
            let Some(t) = mates.iter().find(|t| t.id == status.id) else {
                continue;
            };
            let since = match status.thread_id {
                Some(id) => self
                    .conn
                    .query_row("SELECT created_at FROM threads WHERE id=?1", [id], |r| {
                        r.get(0)
                    })
                    .optional()?,
                None => None,
            };
            out.push(PilotCard {
                name: t.name.clone(),
                agent: t.agent.clone(),
                model: t.model.clone(),
                since,
                status,
            });
        }
        Ok(out)
    }

    /// The newest finished runs here and tickets in the factory store, newest first.
    fn recent(&self, factory: &Store) -> rusqlite::Result<Vec<Recent>> {
        let max = RECENT_MAX as i64;
        let mut out = self.rows(
            "SELECT id,title,status,updated_at FROM threads WHERE status IN ('done','failed','stopped') \
             ORDER BY updated_at DESC, id DESC LIMIT ?1",
            [max],
            |r| {
                let status = r.get::<_, String>(2)?;
                Ok(Recent {
                    kind: "run",
                    id: r.get(0)?,
                    title: r.get(1)?,
                    outcome: match status.as_str() {
                        "done" => "done",
                        "stopped" => "stopped",
                        _ => "failed",
                    },
                    at: r.get(3)?,
                })
            },
        )?;
        out.extend(factory.rows(
            "SELECT id,title,status,updated_at FROM tickets WHERE status IN ('done','failed') \
             ORDER BY updated_at DESC, id DESC LIMIT ?1",
            [max],
            |r| {
                let done = r.get::<_, String>(2)? == "done";
                Ok(Recent {
                    kind: "ticket",
                    id: r.get(0)?,
                    title: r.get(1)?,
                    outcome: if done { "merged" } else { "failed" },
                    at: r.get(3)?,
                })
            },
        )?);
        crate::sort::by_key(&mut out, |r| std::cmp::Reverse((r.at, r.id)));
        out.truncate(RECENT_MAX);
        Ok(out)
    }

    /// Everything Home's overview draws, in one read. `factory` holds the tickets (it may be this store); `spend` is what
    /// the usage store said, or why it could not be read.
    pub fn home_overview(
        &self,
        factory: &Store,
        now: i64,
        tz: &jiff::tz::TimeZone,
        spend: &Result<Spend, String>,
    ) -> Result<HomeOverview, ApiError> {
        let today = day_start(now, tz);
        let goals = self.open_goals()?;
        let pilots = self.pilot_cards()?;
        let merged_today = factory.count(
            "SELECT count(DISTINCT ticket_id) FROM ticket_events WHERE to_status='done' AND at>=?1",
            [today],
        )?;
        let stats = HomeStats {
            running: self.count("SELECT count(*) FROM threads WHERE status='running'", [])?,
            pilots_running: pilots
                .iter()
                .filter(|c| {
                    matches!(
                        c.status.state,
                        PilotState::Thinking
                            | PilotState::Searching
                            | PilotState::Reading
                            | PilotState::Writing
                            | PilotState::Working
                            | PilotState::Waiting
                    )
                })
                .count(),
            done_today: self.count(
                "SELECT count(*) FROM threads WHERE status='done' AND updated_at>=?1",
                [today],
            )? + merged_today,
            merged_today,
            spend_today_usd: spend.as_ref().ok().map(|s| s.today_usd),
            open_goals: goals.len(),
            due_soon: goals
                .iter()
                .filter(|g| g.due_at.is_some_and(|d| d <= now + DUE_SOON_MS))
                .count(),
        };
        Ok(HomeOverview {
            now,
            stats,
            cap: self.spend_cap(spend)?,
            goals,
            pilots,
            waiting: self.waiting_list(factory, now)?,
            usage: spend.as_ref().ok().cloned(),
            recent: self.recent(factory)?,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tickets::{NewTicket, Status, Step, TicketType};
    use serde_json::json;

    const DAY: i64 = 24 * 60 * 60 * 1000;

    fn ticket(s: &Store, title: &str) -> i64 {
        s.file_ticket(&NewTicket {
            kind: TicketType::Backend,
            title: title.into(),
            spec: "s".into(),
            checks: vec![],
            acceptance: vec![],
            role: None,
            agent: "codex".into(),
            model: String::new(),
            parent: None,
            actor: "person".into(),
        })
        .unwrap()
        .id
    }

    fn walk(s: &Store, id: i64, to: &[Status]) {
        for st in to {
            s.move_ticket(
                id,
                *st,
                &Step {
                    actor: "orchestrator".into(),
                    ..Step::default()
                },
            )
            .unwrap();
        }
    }

    #[test]
    fn the_overview_counts_today_from_local_midnight_and_lists_goals_by_due_date() {
        use Status::*;
        let s = Store::memory_db().unwrap();
        let now = crate::store::now();
        let tz = jiff::tz::TimeZone::UTC;
        let running = s.create_thread("Pricing editor", "claude", None).unwrap();
        s.set_status(running, "running").unwrap();
        let done = s.create_thread("Invoice footer", "claude", None).unwrap();
        s.set_status(done, "done").unwrap();
        let old = s.create_thread("Old work", "claude", None).unwrap();
        s.set_status(old, "done").unwrap();
        s.conn
            .execute(
                "UPDATE threads SET updated_at=?2 WHERE id=?1",
                rusqlite::params![old, day_start(now, &tz) - 1],
            )
            .unwrap();
        let merged = ticket(&s, "Trial banner copy");
        walk(&s, merged, &[Building, Checking, Gates, Review, Done]);
        let failed = ticket(&s, "Coupon codes");
        walk(&s, failed, &[Failed]);
        let late = s.goal_set(running, "Pricing editor live", vec![]).unwrap();
        s.goal_due(late.id.unwrap(), Some(now + 30 * DAY)).unwrap();
        let soon = s.goal_set(done, "Footer shipped", vec![]).unwrap();
        s.goal_due(soon.id.unwrap(), Some(now + DAY)).unwrap();
        let undated = s.goal_set(old, "Someday", vec![]).unwrap();
        s.goal_stop(undated.id.unwrap()).unwrap();
        let o = s
            .home_overview(
                &s,
                now,
                &tz,
                &Ok(Spend {
                    today_usd: 2.5,
                    ..Spend::default()
                }),
            )
            .unwrap();
        assert_eq!(
            serde_json::to_value(&o.stats).unwrap(),
            json!({ "running": 1, "pilots_running": 0, "done_today": 2, "merged_today": 1, "spend_today_usd": 2.5,
                    "open_goals": 2, "due_soon": 1 })
        );
        let goals: Vec<(&str, Option<i64>)> = o
            .goals
            .iter()
            .map(|g| (g.title.as_str(), g.due_at))
            .collect();
        assert_eq!(
            goals,
            [
                ("Footer shipped", Some(now + DAY)),
                ("Pricing editor live", Some(now + 30 * DAY))
            ]
        );
        let recent: Vec<(&str, &str)> = o
            .recent
            .iter()
            .map(|r| (r.title.as_str(), r.outcome))
            .collect();
        for want in [
            ("Invoice footer", "done"),
            ("Trial banner copy", "merged"),
            ("Coupon codes", "failed"),
        ] {
            assert!(recent.contains(&want), "{want:?} in {recent:?}");
        }
        assert!(o.recent.windows(2).all(|p| p[0].at >= p[1].at));
        assert_eq!(o.usage.map(|u| u.today_usd), Some(2.5));
    }

    /// A run the person stopped is a recent run that reads `stopped`, neither done nor failed (lane K2).
    #[test]
    fn a_stopped_run_is_recent_as_stopped() {
        let s = Store::memory_db().unwrap();
        let t = s.create_thread("Halted refactor", "claude", None).unwrap();
        s.set_status(t, "running").unwrap();
        s.set_status(t, "stopped").unwrap();
        let recent = s.recent(&s).unwrap();
        assert_eq!(
            recent
                .iter()
                .map(|r| (r.title.as_str(), r.outcome))
                .collect::<Vec<_>>(),
            [("Halted refactor", "stopped")]
        );
    }

    #[test]
    fn a_pilot_at_work_is_counted_and_carded_with_its_task() {
        let s = Store::memory_db().unwrap();
        let t: crate::teammates::Teammate =
            serde_json::from_value(json!({ "id": "researcher", "name": "Researcher", "agent": "cursor", "model": "composer-2" }))
                .unwrap();
        s.put_teammate(&t).unwrap();
        let side = s
            .create_thread("Building pricing editor", "cursor", None)
            .unwrap();
        s.add_message(side, "user", "text", "Build it").unwrap();
        s.add_message(side, "agent", "teammate", &crate::teammates::marker(&t))
            .unwrap();
        s.add_message(side, "agent", "text", "Working on it")
            .unwrap();
        s.set_status(side, "running").unwrap();
        let o = s
            .home_overview(
                &s,
                crate::store::now(),
                &jiff::tz::TimeZone::UTC,
                &Err("no usage".into()),
            )
            .unwrap();
        assert_eq!(
            (
                o.stats.running,
                o.stats.pilots_running,
                o.stats.spend_today_usd
            ),
            (1, 1, None)
        );
        let c = &o.pilots[0];
        assert_eq!(
            (
                c.name.as_str(),
                c.model.as_deref(),
                c.status.task.as_deref(),
                c.status.thread_id
            ),
            (
                "Researcher",
                Some("composer-2"),
                Some("Building pricing editor"),
                Some(side)
            )
        );
        assert!(c.since.is_some());
    }

    #[test]
    fn day_start_is_local_midnight() {
        let ny = jiff::tz::TimeZone::get("America/New_York").unwrap();
        let at = |s: &str| s.parse::<jiff::Timestamp>().unwrap().as_millisecond();
        assert_eq!(
            day_start(at("2026-11-05T03:00:00Z"), &ny),
            at("2026-11-04T05:00:00Z")
        );
        assert_eq!(
            day_start(at("2026-11-05T15:00:00Z"), &jiff::tz::TimeZone::UTC),
            at("2026-11-05T00:00:00Z")
        );
    }
}
