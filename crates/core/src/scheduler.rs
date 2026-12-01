//! Durable scheduling policy for unattended automation runs.
//!
//! Existing schedule JSON has no timezone field, so it follows the machine's local timezone like the UI did. The
//! timezone is injected into the pure occurrence function for deterministic tests. Ambiguous fall-back wall times use
//! Jiff's compatible choice (the earlier instant) and nonexistent spring-forward times move forward by the DST gap.
//! Occurrence IDs use the intended local wall slot, so a repeated hour is still one occurrence.

use crate::control::ControlItem;
use crate::store::Store;
use jiff::{civil::Date, tz::TimeZone, Timestamp};
use rusqlite::{params, OptionalExtension, TransactionBehavior};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::BTreeMap;

pub const MAX_RUNNING: usize = 4;
pub const MAX_QUEUED: usize = 100;
pub const RUN_LEASE_MS: i64 = 10 * 60 * 1000;
pub const LATE_AFTER_MS: i64 = 5 * 60 * 1000;

/// `data` keys the scheduler maintains for each automation (docs/CORE-API.md): the newest adjudicated
/// occurrence, how it ended and the thread it ran on. The `automation_run_settled_*` triggers in
/// store.rs write them on every terminal transition; bookkeeping is not an edit, so the claim
/// staleness checks ignore them.
pub const RUN_BOOKKEEPING_KEYS: [&str; 3] = ["last_run_at", "last_status", "last_thread"];

#[derive(Debug, Clone, Deserialize, Serialize, PartialEq, Eq)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Trigger {
    Manual,
    Schedule {
        freq: Frequency,
        time: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        day: Option<u8>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        dom: Option<u8>,
        /// IANA zone the wall time is in ("America/New_York"); absent or unknown follows the machine's zone.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        tz: Option<String>,
    },
    /// Additive trigger shape. `at` is epoch milliseconds, selected from local date/time UI controls.
    Once {
        at: i64,
    },
    /// A local repository's refs moved (seq-shell `gitwatch`). `events` are the new-automation form's switches in its
    /// order: pull request opened, push, tag, check failed. Only push (a branch matching `branches`, comma-separated
    /// names where `*` is any run of characters, moved or appeared) and tag (a tag appeared or moved) are seen here.
    Git {
        repo: String,
        #[serde(default)]
        events: Vec<bool>,
        #[serde(default)]
        branches: String,
    },
}

#[derive(Debug, Clone, Copy, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum Frequency {
    Hourly,
    Daily,
    Weekdays,
    Weekly,
    Monthly,
}

/// How much a scheduled thing may do in a day (`RoutineProfile.budget`; the same shape the retired
/// bots engine stored, so a migrated bot's routine still deserialises).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Budget {
    pub runs_per_day: u32,
    pub facts_per_run: u32,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Occurrence {
    /// Stable identity for the local wall-clock slot (or the explicit one-shot timestamp).
    pub id: String,
    pub scheduled_at: i64,
    pub late: bool,
}

fn slot(date: Date, hour: i8, minute: i8, tz: &TimeZone) -> Option<(String, i64)> {
    let local = date.at(hour, minute, 0, 0);
    let zoned = tz.to_zoned(local).ok()?;
    let id = format!("{}T{hour:02}:{minute:02}", date);
    Some((id, zoned.timestamp().as_millisecond()))
}

fn parse_hm(value: &str) -> Option<(i8, i8)> {
    let (h, m) = value.split_once(':')?;
    if h.len() != 2 || m.len() != 2 {
        return None;
    }
    let h = h.parse::<i8>().ok()?;
    let m = m.parse::<i8>().ok()?;
    (0..=23).contains(&h).then_some(())?;
    (0..=59).contains(&m).then_some(())?;
    Some((h, m))
}

/// The latest due slot at or before `now_ms`. Returns `None` for malformed/manual/not-yet-due schedules.
/// For outages this returns only the newest slot, coalescing all older missed occurrences into one late run.
pub fn latest_occurrence(
    trigger: &Value,
    created_at: i64,
    last_run_at: Option<i64>,
    now_ms: i64,
    timezone: &TimeZone,
) -> Option<Occurrence> {
    let trigger: Trigger = serde_json::from_value(trigger.clone()).ok()?;
    let (id, scheduled_at) = match trigger {
        Trigger::Manual => return None,
        Trigger::Once { at } if at <= now_ms => (format!("once:{at}"), at),
        Trigger::Once { .. } | Trigger::Git { .. } => return None,
        Trigger::Schedule {
            freq,
            time,
            day,
            dom,
            tz,
        } => {
            if (freq == Frequency::Weekly && day.is_some_and(|d| d > 6))
                || (freq == Frequency::Monthly && dom.is_some_and(|d| !(1..=28).contains(&d)))
            {
                return None;
            }
            let own = tz.and_then(|z| TimeZone::get(&z).ok());
            let timezone = own.as_ref().unwrap_or(timezone);
            let (hour, minute) = parse_hm(&time)?;
            let now = Timestamp::from_millisecond(now_ms)
                .ok()?
                .to_zoned(timezone.clone());
            let today = now.date();
            let mut best: Option<(String, i64)> = None;
            if freq == Frequency::Hourly {
                let local_hour = now.hour();
                let mut date = today;
                let mut candidate_hour = local_hour;
                // A nonexistent wall hour shifts forward across the DST gap and can still be in the future.
                // Walk back until the resolved instant is actually due.
                for _ in 0..25 {
                    let candidate = slot(date, candidate_hour, minute, timezone)?;
                    if candidate.1 <= now_ms {
                        best = Some(candidate);
                        break;
                    }
                    if candidate_hour == 0 {
                        date = date.yesterday().ok()?;
                        candidate_hour = 23;
                    } else {
                        candidate_hour -= 1;
                    }
                }
            }
            let days = if freq == Frequency::Hourly { 0 } else { 70 };
            let mut date = today;
            for _ in 0..days {
                let allowed = match freq {
                    Frequency::Hourly | Frequency::Daily => true,
                    Frequency::Weekdays => {
                        date.weekday().to_sunday_zero_offset() >= 1
                            && date.weekday().to_sunday_zero_offset() <= 5
                    }
                    Frequency::Weekly => {
                        date.weekday().to_sunday_zero_offset() == day.unwrap_or(1) as i8
                    }
                    Frequency::Monthly => date.day() == dom.unwrap_or(1) as i8,
                };
                if allowed {
                    if let Some(candidate) = slot(date, hour, minute, timezone) {
                        if candidate.1 <= now_ms && best.as_ref().is_none_or(|b| candidate.1 > b.1)
                        {
                            best = Some(candidate);
                        }
                    }
                }
                date = date.yesterday().ok()?;
            }
            best?
        }
    };
    if scheduled_at <= created_at || scheduled_at <= last_run_at.unwrap_or(0) {
        return None;
    }
    Some(Occurrence {
        id,
        scheduled_at,
        late: now_ms.saturating_sub(scheduled_at) >= LATE_AFTER_MS,
    })
}

/// What an automation's stored `data` may hold: any trigger the scheduler fires, never one nothing on this computer can
/// receive (a webhook needs a public address, email needs mail access), and a git trigger only on a local repository
/// with push or tag on.
pub fn check_trigger(data: &Value) -> Result<(), String> {
    match data.pointer("/trigger/kind").and_then(Value::as_str) {
        Some("webhook" | "email") => {
            Err("Webhook and email triggers are not available yet.".into())
        }
        Some("git") => {
            match serde_json::from_value(data["trigger"].clone()) {
                Ok(Trigger::Git { repo, events, .. }) => {
                    if !(events.get(1) == Some(&true) || events.get(2) == Some(&true)) {
                        return Err("Pick Push or Tag: pull request and check events are not available yet.".into());
                    }
                    let dir = std::path::Path::new(&repo);
                    let bare = dir.join("HEAD").is_file() && dir.join("refs").is_dir();
                    if repo.trim().is_empty() || !(dir.join(".git").exists() || bare) {
                        return Err("Pick a Git repository on this computer.".into());
                    }
                    Ok(())
                }
                _ => Err("That git trigger is not complete.".into()),
            }
        }
        _ => Ok(()),
    }
}

fn glob(pattern: &str, name: &str) -> bool {
    match pattern.split_once('*') {
        None => pattern == name,
        Some((head, rest)) => name.strip_prefix(head).is_some_and(|tail| {
            (0..=tail.len())
                .filter(|&i| tail.is_char_boundary(i))
                .any(|i| glob(rest, &tail[i..]))
        }),
    }
}

/// The refs a git trigger watches out of all of a repository's (`refs/heads/..` and `refs/tags/..` to object ids):
/// branches matching its `branches` when push is on, every tag when tag is on. `None` when `trigger` is not git.
pub fn git_watched(
    trigger: &Value,
    refs: &BTreeMap<String, String>,
) -> Option<BTreeMap<String, String>> {
    let Ok(Trigger::Git {
        events, branches, ..
    }) = serde_json::from_value(trigger.clone())
    else {
        return None;
    };
    let (push, tag) = (events.get(1) == Some(&true), events.get(2) == Some(&true));
    let globs: Vec<&str> = branches
        .split(',')
        .map(str::trim)
        .filter(|b| !b.is_empty())
        .collect();
    let watched = |name: &str| match (
        name.strip_prefix("refs/heads/"),
        name.strip_prefix("refs/tags/"),
    ) {
        (Some(branch), _) => push && globs.iter().any(|g| glob(g, branch)),
        (_, Some(_)) => tag,
        _ => false,
    };
    Some(
        refs.iter()
            .filter(|(name, _)| watched(name))
            .map(|(k, v)| (k.clone(), v.clone()))
            .collect(),
    )
}

/// The run a git trigger owes when its watched refs went from `before` to `now`: one for everything that moved or
/// appeared (a deleted ref owes nothing). The id names the change, so the same change is claimed once even when it is
/// seen again after a restart.
pub fn git_occurrence(
    before: &BTreeMap<String, String>,
    now: &BTreeMap<String, String>,
    now_ms: i64,
) -> Option<Occurrence> {
    let moved: Vec<String> = now
        .iter()
        .filter(|(name, id)| before.get(*name) != Some(*id))
        .map(|(name, id)| {
            let name = name
                .strip_prefix("refs/heads/")
                .or_else(|| name.strip_prefix("refs/"))
                .unwrap_or(name);
            format!("{name}@{}", &id[..id.len().min(12)])
        })
        .collect();
    let first = moved.first()?;
    let id = match moved.len() {
        1 => format!("git:{first}"),
        n => {
            let hash = moved.join(",").bytes().fold(0xcbf29ce484222325u64, |h, b| {
                (h ^ b as u64).wrapping_mul(0x100000001b3)
            });
            format!("git:{first}+{}:{hash:016x}", n - 1)
        }
    };
    Some(Occurrence {
        id,
        scheduled_at: now_ms,
        late: false,
    })
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AutomationRun {
    pub id: i64,
    pub project: String,
    pub automation_id: String,
    pub occurrence_id: String,
    pub scheduled_at: i64,
    pub status: String,
    pub thread_id: Option<i64>,
    pub note: String,
    pub started_at: i64,
    pub ended_at: Option<i64>,
}

/// A due item copied from the control plane, including its update timestamp so a schedule edited during dispatch cannot
/// be claimed using stale policy.
#[derive(Debug, Clone, PartialEq)]
pub struct DueAutomation {
    pub project: String,
    pub item: ControlItem,
    pub occurrence: Occurrence,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ClaimOutcome {
    Started(AutomationRun),
    Queued(AutomationRun),
    Skipped(AutomationRun),
    AlreadyClaimed,
    Stale,
}

/// Every state an `automation_runs` row can hold: `queued` waits for a slot, `running` and `late`
/// hold the lease a heartbeat extends, the rest are terminal — a terminal row never moves again
/// and only a terminal row carries `ended_at`. `run_move` is the only writer of `status` and
/// `lease_until`; the `automation_run_settled_*` triggers name the same terminal set (a test pins it).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AutomationRunStatus {
    Queued,
    Running,
    Late,
    Completed,
    Failed,
    Stopped,
    Skipped,
}

impl AutomationRunStatus {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Queued => "queued",
            Self::Running => "running",
            Self::Late => "late",
            Self::Completed => "completed",
            Self::Failed => "failed",
            Self::Stopped => "stopped",
            Self::Skipped => "skipped",
        }
    }

    /// A stored status literal. Fails closed: unknown text is `None`, never a guess.
    pub fn parse(status: &str) -> Option<Self> {
        Some(match status {
            "queued" => Self::Queued,
            "running" => Self::Running,
            "late" => Self::Late,
            "completed" => Self::Completed,
            "failed" => Self::Failed,
            "stopped" => Self::Stopped,
            "skipped" => Self::Skipped,
            _ => return None,
        })
    }

    /// The lease-holding states a run may start, heartbeat, attach, settle or be swept from.
    const ACTIVE: [Self; 2] = [Self::Running, Self::Late];
    /// The states a row never leaves once written.
    const TERMINAL: [Self; 4] = [Self::Completed, Self::Failed, Self::Stopped, Self::Skipped];
    fn terminal(self) -> bool {
        Self::TERMINAL.contains(&self)
    }

    /// `'a','b'` for an `IN` clause so read queries share the table's vocabulary.
    fn sql_list(states: &[Self]) -> String {
        states
            .iter()
            .map(|s| format!("'{}'", s.as_str()))
            .collect::<Vec<_>>()
            .join(",")
    }
}

/// One legal move of the automation-run machine: the only way `status` and `lease_until` are ever
/// written. Each variant names its from-set once; a call on a row outside it writes 0 rows —
/// refused, never forced.
enum RunMove<'a> {
    /// queued -> running|late: a slot opened. Stamps started_at and a fresh lease, `late` when the
    /// scheduled slot is already past the late threshold.
    Start { id: i64 },
    /// running|late: record the thread the run executes on (no status write).
    Attach { id: i64, thread: i64 },
    /// running|late, lease still live: extend it past now.
    Heartbeat { id: i64 },
    /// running|late -> a terminal status: the worker settled. Clears the lease and stamps
    /// ended_at in the same write, so a sweep can never refail a finished run.
    Settle {
        id: i64,
        to: AutomationRunStatus,
        thread: Option<i64>,
        note: &'a str,
    },
    /// queued -> skipped: the item was deleted, edited or still busy, or the run was skipped.
    Cancel { id: i64, note: &'a str },
    /// running|late -> failed: `expired` sweeps only leases that ran out, `!expired` sweeps every
    /// live row (a new owner holds the host lock).
    Sweep { expired: bool },
}

/// The machine's only writer.
fn run_move(conn: &rusqlite::Connection, mv: RunMove<'_>, now_ms: i64) -> rusqlite::Result<usize> {
    use AutomationRunStatus as S;
    let queued = S::Queued.as_str();
    let active = S::sql_list(&S::ACTIVE);
    let lease_end = now_ms.saturating_add(RUN_LEASE_MS);
    Ok(match mv {
        RunMove::Start { id } => conn.execute(
            &format!("UPDATE automation_runs SET status=CASE WHEN scheduled_at<=?3 THEN '{}' ELSE '{}' END,started_at=?2,lease_until=?4,note=CASE WHEN scheduled_at<=?3 THEN 'Started late after waiting for an automation slot' ELSE '' END WHERE id=?1 AND status='{queued}'",
                S::Late.as_str(), S::Running.as_str()),
            params![id, now_ms, now_ms.saturating_sub(LATE_AFTER_MS), lease_end],
        )?,
        RunMove::Attach { id, thread } => conn.execute(
            &format!("UPDATE automation_runs SET thread_id=?2 WHERE id=?1 AND status IN ({active})"),
            params![id, thread],
        )?,
        RunMove::Heartbeat { id } => conn.execute(
            &format!("UPDATE automation_runs SET lease_until=?2 WHERE id=?1 AND status IN ({active}) AND lease_until>?3"),
            params![id, lease_end, now_ms],
        )?,
        RunMove::Settle { id, to, thread, note } => conn.execute(
            &format!("UPDATE automation_runs SET status=?2,thread_id=COALESCE(?3,thread_id),note=?4,ended_at=?5,lease_until=NULL WHERE id=?1 AND status IN ({active})"),
            params![id, to.as_str(), thread, note, now_ms],
        )?,
        RunMove::Cancel { id, note } => conn.execute(
            &format!("UPDATE automation_runs SET status='{}',note=?2,ended_at=?3 WHERE id=?1 AND status='{queued}'", S::Skipped.as_str()),
            params![id, note, now_ms],
        )?,
        RunMove::Sweep { expired } => conn.execute(
            &format!("UPDATE automation_runs SET status='{}',note='The app stopped before this run finished',ended_at=?1,lease_until=NULL WHERE status IN ({active}){}",
                S::Failed.as_str(), if expired { " AND lease_until<=?1" } else { "" }),
            [now_ms],
        )?,
    })
}

/// The item's `data` as an edit would leave it: the run bookkeeping keys are the scheduler's own, so a
/// settle landing between a read and a claim (or a queue wait) is not the item having changed.
fn editable_data(data: &Value) -> Value {
    let mut data = data.clone();
    if let Some(object) = data.as_object_mut() {
        for key in RUN_BOOKKEEPING_KEYS {
            object.remove(key);
        }
    }
    data
}

/// `editable_data` for a stored `data` text; unparseable data never equals an edit's.
fn stored_editable(raw: &str) -> Value {
    crate::json_from_str::<Value>(raw)
        .map(|data| editable_data(&data))
        .unwrap_or(Value::Null)
}

/// `research.concurrency` is optional; when present it must be an integer from 1 to 5.
fn research_concurrency(data: &Value) -> Result<Option<usize>, String> {
    let Some(value) = data.get("research").and_then(|r| r.get("concurrency")) else {
        return Ok(None);
    };
    match value.as_u64() {
        Some(n @ 1..=5) => Ok(Some(n as usize)),
        _ => Err("research.concurrency must be an integer from 1 to 5".into()),
    }
}

impl Store {
    /// Enumerate enabled automation rows from every project. The scheduler does not silently skip query failures.
    pub fn scheduled_automations(&self) -> Result<Vec<(String, ControlItem)>, String> {
        let mut stmt = self
            .conn
            .prepare("SELECT project FROM control_items WHERE kind='automation' AND enabled=1 GROUP BY project ORDER BY project")
            .map_err(|e| e.to_string())?;
        let projects = stmt
            .query_map([], |r| r.get::<_, String>(0))
            .map_err(|e| e.to_string())?
            .collect::<Result<Vec<_>, _>>()
            .map_err(|e| e.to_string())?;
        let mut items = Vec::new();
        for project in projects {
            items.extend(
                self.control_items(&project, "automation")
                    .map_err(|e| e.to_string())?
                    .into_iter()
                    .filter(|item| item.enabled)
                    .map(|item| (project.clone(), item)),
            );
        }
        Ok(items)
    }

    /// Claim one due occurrence with a cross-process SQLite write lock and a unique occurrence key.
    /// A claimed occurrence is never executed twice, including after process restart; expired running claims are closed
    /// as failed before a later occurrence is considered.
    pub fn claim_automation(
        &self,
        project: &str,
        item: &ControlItem,
        occurrence: &Occurrence,
        now_ms: i64,
    ) -> Result<ClaimOutcome, String> {
        let tx = rusqlite::Transaction::new_unchecked(&self.conn, TransactionBehavior::Immediate)
            .map_err(|e| e.to_string())?;
        let current: Option<(i64, i64, String)> = tx.query_row(
            "SELECT enabled,updated_at,data FROM control_items WHERE project=?1 AND id=?2 AND kind='automation'",
            params![project, item.id], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        ).optional().map_err(|e| e.to_string())?;
        let Some((enabled, updated_at, data)) = current else {
            tx.rollback().map_err(|e| e.to_string())?;
            return Ok(ClaimOutcome::Stale);
        };
        if enabled == 0
            || !item.enabled
            || updated_at != item.updated_at
            || stored_editable(&data) != editable_data(&item.data)
        {
            tx.rollback().map_err(|e| e.to_string())?;
            return Ok(ClaimOutcome::Stale);
        }
        use AutomationRunStatus as S;
        let limit = research_concurrency(&item.data)?;
        let exists: bool = tx.query_row(
            "SELECT EXISTS(SELECT 1 FROM automation_runs WHERE project=?1 AND automation_id=?2 AND occurrence_id=?3)",
            params![project, item.id, occurrence.id], |r| r.get(0),
        ).map_err(|e| e.to_string())?;
        if exists {
            tx.commit().map_err(|e| e.to_string())?;
            return Ok(ClaimOutcome::AlreadyClaimed);
        }
        let active_set = S::sql_list(&S::ACTIVE);
        let live_set = S::sql_list(&[S::Running, S::Late, S::Queued]);
        let queued_set = S::sql_list(&[S::Queued]);
        let active: i64 = tx
            .query_row(
                &format!("SELECT count(*) FROM automation_runs WHERE status IN ({active_set})"),
                [],
                |r| r.get(0),
            )
            .map_err(|e| e.to_string())?;
        let queued: i64 = tx
            .query_row(
                &format!("SELECT count(*) FROM automation_runs WHERE status IN ({queued_set})"),
                [],
                |r| r.get(0),
            )
            .map_err(|e| e.to_string())?;
        let same_item_running: bool = tx.query_row(
            &format!("SELECT EXISTS(SELECT 1 FROM automation_runs WHERE project=?1 AND automation_id=?2 AND status IN ({live_set}))"),
            params![project, item.id], |r| r.get(0),
        ).map_err(|e| e.to_string())?;
        let item_active: i64 = tx.query_row(
            &format!("SELECT count(*) FROM automation_runs WHERE project=?1 AND automation_id=?2 AND status IN ({active_set})"),
            params![project, item.id], |r| r.get(0),
        ).map_err(|e| e.to_string())?;
        let overlap = limit.is_none() && same_item_running;
        let item_full = limit.is_some_and(|n| item_active as usize >= n);
        let status = if overlap {
            S::Skipped
        } else if item_full || active as usize >= MAX_RUNNING {
            if queued as usize >= MAX_QUEUED {
                S::Skipped
            } else {
                S::Queued
            }
        } else if occurrence.late {
            S::Late
        } else {
            S::Running
        };
        let note = match status {
            S::Skipped if overlap => "The previous automation run is still active".to_string(),
            S::Skipped => "The scheduler queue is full".to_string(),
            S::Queued => "Waiting for an automation slot".to_string(),
            S::Late => "Started late after the computer was unavailable".to_string(),
            _ => String::new(),
        };
        let ended_at = (status == S::Skipped).then_some(now_ms);
        tx.execute(
            "INSERT INTO automation_runs(project,automation_id,occurrence_id,scheduled_at,status,lease_until,started_at,ended_at,note,item_updated_at,item_data) VALUES(?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11)",
            params![project, item.id, occurrence.id, occurrence.scheduled_at, status.as_str(),
                S::ACTIVE.contains(&status).then_some(now_ms.saturating_add(RUN_LEASE_MS)), now_ms, ended_at, note, updated_at, data],
        ).map_err(|e| e.to_string())?;
        let id = tx.last_insert_rowid();
        tx.commit().map_err(|e| e.to_string())?;
        let run = AutomationRun {
            id,
            project: project.to_string(),
            automation_id: item.id.clone(),
            occurrence_id: occurrence.id.clone(),
            scheduled_at: occurrence.scheduled_at,
            status: status.as_str().into(),
            thread_id: None,
            note,
            started_at: now_ms,
            ended_at,
        };
        Ok(match status {
            S::Running | S::Late => ClaimOutcome::Started(run),
            S::Queued => ClaimOutcome::Queued(run),
            _ => ClaimOutcome::Skipped(run),
        })
    }

    /// Durable run history, newest first. `None` for automation_id returns every run in the project.
    pub fn automation_runs(
        &self,
        project: &str,
        automation_id: Option<&str>,
        limit: usize,
    ) -> Result<Vec<AutomationRun>, String> {
        let mut stmt = self.conn.prepare_cached(
            "SELECT id,project,automation_id,occurrence_id,scheduled_at,status,thread_id,note,started_at,ended_at FROM automation_runs WHERE project=?1 AND (?2 IS NULL OR automation_id=?2) ORDER BY id DESC LIMIT ?3",
        ).map_err(|e| e.to_string())?;
        let rows = stmt
            .query_map(
                params![project, automation_id, limit.min(500) as i64],
                |r| {
                    Ok(AutomationRun {
                        id: r.get(0)?,
                        project: r.get(1)?,
                        automation_id: r.get(2)?,
                        occurrence_id: r.get(3)?,
                        scheduled_at: r.get(4)?,
                        status: r.get(5)?,
                        thread_id: r.get(6)?,
                        note: r.get(7)?,
                        started_at: r.get(8)?,
                        ended_at: r.get(9)?,
                    })
                },
            )
            .map_err(|e| e.to_string())?;
        rows.collect::<Result<_, _>>().map_err(|e| e.to_string())
    }

    /// Settle a claimed run once. Terminal states are completed, failed, stopped or skipped. The lease is cleared
    /// atomically so a late completion cannot overwrite a recovery result.
    pub fn finish_automation_run(
        &self,
        id: i64,
        status: &str,
        thread_id: Option<i64>,
        note: &str,
        now_ms: i64,
    ) -> Result<bool, String> {
        let Some(to) = AutomationRunStatus::parse(status).filter(|s| s.terminal()) else {
            return Err(format!("Invalid terminal automation status: {status}"));
        };
        let changed = run_move(
            &self.conn,
            RunMove::Settle {
                id,
                to,
                thread: thread_id,
                note,
            },
            now_ms,
        )
        .map_err(|e| e.to_string())?;
        Ok(changed == 1)
    }

    pub fn set_automation_thread(&self, id: i64, thread_id: i64) -> Result<bool, String> {
        run_move(
            &self.conn,
            RunMove::Attach {
                id,
                thread: thread_id,
            },
            crate::store::now(),
        )
        .map(|changed| changed == 1)
        .map_err(|e| e.to_string())
    }

    pub fn queued_automation_runs(&self, limit: usize) -> Result<Vec<AutomationRun>, String> {
        let mut stmt = self.conn.prepare_cached(
            &format!("SELECT id,project,automation_id,occurrence_id,scheduled_at,status,thread_id,note,started_at,ended_at FROM automation_runs WHERE status='{}' ORDER BY id LIMIT ?1",
                AutomationRunStatus::Queued.as_str()),
        ).map_err(|e| e.to_string())?;
        let rows = stmt
            .query_map([limit.min(MAX_QUEUED) as i64], |r| {
                Ok(AutomationRun {
                    id: r.get(0)?,
                    project: r.get(1)?,
                    automation_id: r.get(2)?,
                    occurrence_id: r.get(3)?,
                    scheduled_at: r.get(4)?,
                    status: r.get(5)?,
                    thread_id: r.get(6)?,
                    note: r.get(7)?,
                    started_at: r.get(8)?,
                    ended_at: r.get(9)?,
                })
            })
            .map_err(|e| e.to_string())?;
        rows.collect::<Result<_, _>>().map_err(|e| e.to_string())
    }

    /// Promote one queued run only when a global slot is available. The immediate transaction makes the concurrency
    /// bound hold across multiple windows/processes sharing this database.
    pub fn promote_queued_automation(&self, id: i64, now_ms: i64) -> Result<bool, String> {
        let tx = rusqlite::Transaction::new_unchecked(&self.conn, TransactionBehavior::Immediate)
            .map_err(|e| e.to_string())?;
        type AutomationClaim = (
            String,
            String,
            i64,
            String,
            Option<i64>,
            Option<i64>,
            Option<String>,
        );
        let claim: Option<AutomationClaim> = tx.query_row(
            &format!("SELECT r.project,r.automation_id,r.item_updated_at,r.item_data,c.enabled,c.updated_at,c.data FROM automation_runs r LEFT JOIN control_items c ON c.project=r.project AND c.id=r.automation_id AND c.kind='automation' WHERE r.id=?1 AND r.status='{}'",
                AutomationRunStatus::Queued.as_str()),
            [id], |r| Ok((r.get(0)?,r.get(1)?,r.get(2)?,r.get(3)?,r.get(4)?,r.get(5)?,r.get(6)?)),
        ).optional().map_err(|e| e.to_string())?;
        let Some((
            project,
            automation_id,
            item_updated_at,
            item_data,
            Some(enabled),
            Some(updated_at),
            Some(data),
        )) = claim
        else {
            run_move(
                &tx,
                RunMove::Cancel {
                    id,
                    note: "Automation was deleted while queued",
                },
                now_ms,
            )
            .map_err(|e| e.to_string())?;
            tx.commit().map_err(|e| e.to_string())?;
            return Ok(false);
        };
        if enabled == 0
            || updated_at != item_updated_at
            || stored_editable(&data) != stored_editable(&item_data)
        {
            run_move(
                &tx,
                RunMove::Cancel {
                    id,
                    note: "Automation changed while queued",
                },
                now_ms,
            )
            .map_err(|e| e.to_string())?;
            tx.commit().map_err(|e| e.to_string())?;
            return Ok(false);
        }
        let active_set = AutomationRunStatus::sql_list(&AutomationRunStatus::ACTIVE);
        let active: i64 = tx
            .query_row(
                &format!("SELECT count(*) FROM automation_runs WHERE status IN ({active_set})"),
                [],
                |r| r.get(0),
            )
            .map_err(|e| e.to_string())?;
        if active as usize >= MAX_RUNNING {
            tx.rollback().map_err(|e| e.to_string())?;
            return Ok(false);
        }
        let limit =
            research_concurrency(&crate::json_from_str(&item_data).map_err(|e| e.to_string())?)?;
        let item_active: i64 = tx.query_row(
            &format!("SELECT count(*) FROM automation_runs WHERE project=?1 AND automation_id=?2 AND status IN ({active_set})"),
            params![project,automation_id], |r| r.get(0),
        ).map_err(|e| e.to_string())?;
        if let Some(n) = limit {
            // A full per-automation limit leaves the run queued so other automations are not blocked.
            if item_active as usize >= n {
                tx.rollback().map_err(|e| e.to_string())?;
                return Ok(false);
            }
        } else if item_active > 0 {
            run_move(
                &tx,
                RunMove::Cancel {
                    id,
                    note: "The previous automation run is still active",
                },
                now_ms,
            )
            .map_err(|e| e.to_string())?;
            tx.commit().map_err(|e| e.to_string())?;
            return Ok(false);
        }
        let changed = run_move(&tx, RunMove::Start { id }, now_ms).map_err(|e| e.to_string())?;
        tx.commit().map_err(|e| e.to_string())?;
        Ok(changed == 1)
    }

    pub fn skip_queued_automation(&self, id: i64, note: &str, now_ms: i64) -> Result<bool, String> {
        run_move(&self.conn, RunMove::Cancel { id, note }, now_ms)
            .map(|changed| changed == 1)
            .map_err(|e| e.to_string())
    }

    /// Recover expired claims at startup or on a scheduler tick; repeat calls are harmless.
    pub fn recover_automation_runs(&self, now_ms: i64) -> Result<usize, String> {
        run_move(&self.conn, RunMove::Sweep { expired: true }, now_ms).map_err(|e| e.to_string())
    }

    /// Reconcile every prior owner's active runs after this process has acquired the exclusive host lock. Acquiring that
    /// lock proves the previous scheduler process has released ownership, even when its last heartbeat has not expired.
    pub fn recover_owned_automation_runs(&self, now_ms: i64) -> Result<usize, String> {
        run_move(&self.conn, RunMove::Sweep { expired: false }, now_ms).map_err(|e| e.to_string())
    }

    /// Extend a live worker's lease. Hosts should heartbeat well before `RUN_LEASE_MS`; a worker must stop if its
    /// lease was recovered or settled by another host.
    pub fn heartbeat_automation_run(&self, id: i64, now_ms: i64) -> Result<bool, String> {
        run_move(&self.conn, RunMove::Heartbeat { id }, now_ms)
            .map(|changed| changed == 1)
            .map_err(|e| e.to_string())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn tz() -> TimeZone {
        TimeZone::get("America/New_York").unwrap()
    }
    fn at(s: &str) -> i64 {
        s.parse::<Timestamp>().unwrap().as_millisecond()
    }
    fn trig(freq: &str, time: &str) -> Value {
        json!({"kind":"schedule","freq":freq,"time":time,"day":0,"dom":1})
    }

    fn automation(data: Value) -> ControlItem {
        ControlItem {
            id: "daily-check".into(),
            kind: "automation".into(),
            name: "Daily check".into(),
            detail: String::new(),
            agent: "claude".into(),
            enabled: true,
            data,
            created_at: 0,
            updated_at: 0,
        }
    }

    #[test]
    fn research_concurrency_claims_and_queue() {
        let store = Store::memory_db().unwrap();
        let item = store
            .control_put(
                "/project",
                &ControlItem {
                    agent: "fake-agent".into(),
                    ..automation(json!({"research":{"concurrency":2}}))
                },
            )
            .unwrap();
        let occurrence = |n: i64| Occurrence {
            id: n.to_string(),
            scheduled_at: n,
            late: false,
        };
        let ClaimOutcome::Started(first) = store
            .claim_automation("/project", &item, &occurrence(1), 1)
            .unwrap()
        else {
            panic!("first must start")
        };
        assert!(matches!(
            store
                .claim_automation("/project", &item, &occurrence(2), 2)
                .unwrap(),
            ClaimOutcome::Started(_)
        ));
        let ClaimOutcome::Queued(queued) = store
            .claim_automation("/project", &item, &occurrence(3), 3)
            .unwrap()
        else {
            panic!("third must queue")
        };
        assert_eq!(
            store
                .claim_automation("/project", &item, &occurrence(3), 3)
                .unwrap(),
            ClaimOutcome::AlreadyClaimed
        );
        assert!(!store.promote_queued_automation(queued.id, 4).unwrap());
        assert!(store
            .finish_automation_run(first.id, "completed", None, "", 4)
            .unwrap());
        assert!(store.promote_queued_automation(queued.id, 4).unwrap());
        let other = store.control_put("/other", &item).unwrap();
        assert!(matches!(
            store
                .claim_automation("/other", &other, &occurrence(1), 5)
                .unwrap(),
            ClaimOutcome::Started(_)
        ));
        let normal = store
            .control_put(
                "/project",
                &ControlItem {
                    id: "normal".into(),
                    ..automation(json!({}))
                },
            )
            .unwrap();
        assert!(matches!(
            store
                .claim_automation("/project", &normal, &occurrence(1), 5)
                .unwrap(),
            ClaimOutcome::Started(_)
        ));
        assert!(matches!(
            store
                .claim_automation("/project", &normal, &occurrence(2), 5)
                .unwrap(),
            ClaimOutcome::Skipped(_)
        ));
    }

    #[test]
    fn research_concurrency_limits_promotions() {
        let store = Store::memory_db().unwrap();
        for value in [json!(0), json!(6), json!("2"), json!(null), json!(1.5)] {
            let item = store
                .control_put(
                    "/invalid",
                    &automation(json!({"research":{"concurrency":value}})),
                )
                .unwrap();
            let occurrence = Occurrence {
                id: "one".into(),
                scheduled_at: 1,
                late: false,
            };
            assert!(store
                .claim_automation("/invalid", &item, &occurrence, 1)
                .is_err());
        }
        let item = store
            .control_put(
                "/project",
                &ControlItem {
                    agent: "fake-agent".into(),
                    ..automation(json!({"research":{"concurrency":5}}))
                },
            )
            .unwrap();
        let mut runs = Vec::new();
        for n in 0..5 {
            let occurrence = Occurrence {
                id: n.to_string(),
                scheduled_at: n,
                late: false,
            };
            runs.push(
                store
                    .claim_automation("/project", &item, &occurrence, n)
                    .unwrap(),
            );
        }
        let ClaimOutcome::Queued(queued) = &runs[4] else {
            panic!("global limit must queue")
        };
        assert!(!store.promote_queued_automation(queued.id, 6).unwrap());
        let ClaimOutcome::Started(first) = &runs[0] else {
            panic!("first must start")
        };
        assert!(store
            .finish_automation_run(first.id, "completed", None, "", 6)
            .unwrap());
        assert!(store.promote_queued_automation(queued.id, 6).unwrap());
    }

    #[test]
    fn occurrence_claim_is_transactional_and_rejects_stale_edits() {
        let store = Store::memory_db().unwrap();
        let item = store.control_put("/project", &automation(json!({"trigger":{"kind":"schedule","freq":"daily","time":"09:00"},"prompt":"check"}))).unwrap();
        let occurrence = Occurrence {
            id: "2024-10-10T09:00".into(),
            scheduled_at: at("2024-10-10T13:00:00Z"),
            late: false,
        };
        assert!(matches!(
            store
                .claim_automation("/project", &item, &occurrence, occurrence.scheduled_at)
                .unwrap(),
            ClaimOutcome::Started(_)
        ));
        assert_eq!(
            store
                .claim_automation("/project", &item, &occurrence, occurrence.scheduled_at + 1)
                .unwrap(),
            ClaimOutcome::AlreadyClaimed
        );

        let changed = store.control_put("/project", &ControlItem { data: json!({"trigger":{"kind":"schedule","freq":"daily","time":"10:00"},"prompt":"changed"}), ..item.clone() }).unwrap();
        assert_eq!(
            store
                .claim_automation(
                    "/project",
                    &item,
                    &Occurrence {
                        id: "2024-10-10T10:00".into(),
                        scheduled_at: occurrence.scheduled_at + 3_600_000,
                        late: false
                    },
                    occurrence.scheduled_at + 3_600_000
                )
                .unwrap(),
            ClaimOutcome::Stale
        );
        assert!(changed.updated_at >= item.updated_at);
    }

    #[test]
    fn two_store_connections_cannot_claim_the_same_occurrence() {
        let path =
            std::env::temp_dir().join(format!("seq-automation-claim-{}.db", std::process::id()));
        let _ = std::fs::remove_file(&path);
        let store = Store::open(&path).unwrap();
        let item = store.control_put("/project", &automation(json!({"trigger":{"kind":"schedule","freq":"daily","time":"09:00"},"prompt":"check"}))).unwrap();
        drop(store);
        let occurrence = Occurrence {
            id: "2024-10-10T09:00".into(),
            scheduled_at: at("2024-10-10T13:00:00Z"),
            late: false,
        };
        let mut threads = Vec::new();
        for _ in 0..2 {
            let path = path.clone();
            let item = item.clone();
            let occurrence = occurrence.clone();
            threads.push(std::thread::spawn(move || {
                let store = Store::open(path).unwrap();
                store
                    .claim_automation("/project", &item, &occurrence, occurrence.scheduled_at)
                    .unwrap()
            }));
        }
        let outcomes: Vec<_> = threads.into_iter().map(|t| t.join().unwrap()).collect();
        assert_eq!(
            outcomes
                .iter()
                .filter(|o| matches!(o, ClaimOutcome::Started(_)))
                .count(),
            1
        );
        assert_eq!(
            outcomes
                .iter()
                .filter(|o| **o == ClaimOutcome::AlreadyClaimed)
                .count(),
            1
        );
        let _ = std::fs::remove_file(path);
    }

    #[test]
    fn schedule_occurrences_follow_local_time_through_dst() {
        let z = tz();
        // Spring gap uses compatible shift: 02:30 becomes 03:30 local, corresponding to 07:30Z.
        let spring = latest_occurrence(
            &trig("daily", "02:30"),
            0,
            None,
            at("2024-03-10T08:00:00Z"),
            &z,
        )
        .unwrap();
        assert_eq!(spring.scheduled_at, at("2024-03-10T07:30:00Z"));
        assert_eq!(spring.id, "2024-03-10T02:30");
        // Fall fold executes the wall slot once at the earlier offset.
        let fall = latest_occurrence(
            &trig("daily", "01:30"),
            0,
            None,
            at("2024-11-03T07:00:00Z"),
            &z,
        )
        .unwrap();
        assert_eq!(fall.scheduled_at, at("2024-11-03T05:30:00Z"));
        assert_eq!(fall.id, "2024-11-03T01:30");
        let hourly = latest_occurrence(
            &trig("hourly", "00:30"),
            0,
            None,
            at("2024-03-10T07:05:00Z"),
            &z,
        )
        .unwrap();
        assert_eq!(hourly.scheduled_at, at("2024-03-10T06:30:00Z"));
        assert_eq!(hourly.id, "2024-03-10T01:30");
    }

    #[test]
    fn automation_schedule_with_a_zone_fires_at_that_zones_wall_time() {
        // 9:00 in New York is 13:00Z in October, whatever zone the machine runs in.
        let ny = json!({"kind":"schedule","freq":"daily","time":"09:00","tz":"America/New_York"});
        let due =
            latest_occurrence(&ny, 0, None, at("2024-10-10T13:30:00Z"), &TimeZone::UTC).unwrap();
        assert_eq!(due.scheduled_at, at("2024-10-10T13:00:00Z"));
        let local = json!({"kind":"schedule","freq":"daily","time":"09:00"});
        let due =
            latest_occurrence(&local, 0, None, at("2024-10-10T13:30:00Z"), &TimeZone::UTC).unwrap();
        assert_eq!(
            due.scheduled_at,
            at("2024-10-10T09:00:00Z"),
            "no zone follows the machine's"
        );
    }

    #[test]
    fn due_policy_coalesces_missed_slots_and_respects_creation_and_last_run() {
        let z = tz();
        let now = at("2024-10-10T14:00:00Z");
        let due = latest_occurrence(
            &trig("daily", "09:00"),
            at("2024-10-01T00:00:00Z"),
            None,
            now,
            &z,
        )
        .unwrap();
        assert_eq!(due.id, "2024-10-10T09:00");
        assert!(due.late);
        assert!(latest_occurrence(&trig("daily", "09:00"), now, None, now, &z).is_none());
        assert!(latest_occurrence(&trig("daily", "09:00"), 0, Some(now), now, &z).is_none());
        assert!(latest_occurrence(&json!({"kind":"manual"}), 0, None, now, &z).is_none());
        assert!(
            latest_occurrence(&json!({"kind":"once","at":now+1000}), 0, None, now, &z).is_none()
        );
    }

    #[test]
    fn run_history_settles_once_and_recovers_expired_claims() {
        let store = Store::memory_db().unwrap();
        let item = store
            .control_put(
                "/project",
                &automation(json!({"trigger":{"kind":"schedule","freq":"daily","time":"09:00"}})),
            )
            .unwrap();
        let occurrence = Occurrence {
            id: "slot-1".into(),
            scheduled_at: 1_000,
            late: false,
        };
        let ClaimOutcome::Started(run) = store
            .claim_automation("/project", &item, &occurrence, 1_000)
            .unwrap()
        else {
            panic!("expected claim")
        };
        assert!(store
            .finish_automation_run(run.id, "completed", Some(42), "done", 2_000)
            .unwrap());
        assert!(!store
            .finish_automation_run(run.id, "failed", None, "late", 3_000)
            .unwrap());
        let rows = store
            .automation_runs("/project", Some(&item.id), 20)
            .unwrap();
        assert_eq!(rows[0].status, "completed");
        assert_eq!(rows[0].thread_id, Some(42));

        let second = Occurrence {
            id: "slot-2".into(),
            scheduled_at: 4_000,
            late: false,
        };
        let ClaimOutcome::Started(orphan) = store
            .claim_automation("/project", &item, &second, 4_000)
            .unwrap()
        else {
            panic!("expected claim")
        };
        // A live task that has run beyond its original ten-minute lease remains running when it heartbeats.
        assert!(store
            .heartbeat_automation_run(orphan.id, 4_000 + RUN_LEASE_MS - 1)
            .unwrap());
        assert_eq!(
            store.recover_automation_runs(4_000 + RUN_LEASE_MS).unwrap(),
            0
        );
        assert_eq!(
            store
                .automation_runs("/project", None, 20)
                .unwrap()
                .into_iter()
                .find(|r| r.id == orphan.id)
                .unwrap()
                .status,
            "running"
        );
        assert_eq!(
            store
                .recover_automation_runs(4_000 + 2 * RUN_LEASE_MS)
                .unwrap(),
            1
        );
        assert_eq!(
            store
                .recover_automation_runs(4_000 + 2 * RUN_LEASE_MS)
                .unwrap(),
            0
        );
        assert_eq!(
            store
                .automation_runs("/project", None, 20)
                .unwrap()
                .into_iter()
                .find(|r| r.id == orphan.id)
                .unwrap()
                .status,
            "failed"
        );
    }

    #[test]
    fn malformed_weekday_and_month_day_are_not_due() {
        let z = tz();
        let now = at("2024-10-10T14:00:00Z");
        assert!(latest_occurrence(
            &json!({"kind":"schedule","freq":"weekly","time":"09:00","day":7}),
            0,
            None,
            now,
            &z
        )
        .is_none());
        assert!(latest_occurrence(
            &json!({"kind":"schedule","freq":"monthly","time":"09:00","dom":31}),
            0,
            None,
            now,
            &z
        )
        .is_none());
    }

    #[test]
    fn queue_allows_only_one_occurrence_per_item_and_revalidates_edits() {
        let store = Store::memory_db().unwrap();
        for n in 0..MAX_RUNNING {
            let item = store
                .control_put(
                    "/project",
                    &ControlItem {
                        id: format!("filler-{n}"),
                        ..automation(json!({"trigger":{"kind":"manual"},"prompt":"fill"}))
                    },
                )
                .unwrap();
            let occurrence = Occurrence {
                id: format!("filler-{n}"),
                scheduled_at: 1_000 + n as i64,
                late: false,
            };
            assert!(matches!(
                store
                    .claim_automation("/project", &item, &occurrence, occurrence.scheduled_at)
                    .unwrap(),
                ClaimOutcome::Started(_)
            ));
        }
        let item = store.control_put("/project", &automation(json!({"trigger":{"kind":"schedule","freq":"daily","time":"09:00"},"prompt":"first"}))).unwrap();
        let first = Occurrence {
            id: "queued-1".into(),
            scheduled_at: 10_000,
            late: false,
        };
        let ClaimOutcome::Queued(queued) = store
            .claim_automation("/project", &item, &first, 10_000)
            .unwrap()
        else {
            panic!("expected queued")
        };
        let second = Occurrence {
            id: "queued-2".into(),
            scheduled_at: 11_000,
            late: false,
        };
        let ClaimOutcome::Skipped(skipped) = store
            .claim_automation("/project", &item, &second, 11_000)
            .unwrap()
        else {
            panic!("expected skipped")
        };
        assert_eq!(skipped.ended_at, Some(11_000));
        let edited = store.control_put("/project", &ControlItem { data:json!({"trigger":{"kind":"schedule","freq":"daily","time":"10:00"},"prompt":"edited"}),..item.clone() }).unwrap();
        assert_eq!(edited.data["prompt"], "edited");
        assert!(!store.promote_queued_automation(queued.id, 12_000).unwrap());
        assert_eq!(
            store
                .automation_runs("/project", Some(&item.id), 20)
                .unwrap()[0]
                .status,
            "skipped"
        );
    }

    #[test]
    fn queued_run_uses_the_same_late_threshold_as_a_direct_claim() {
        let store = Store::memory_db().unwrap();
        let mut running = Vec::new();
        for n in 0..MAX_RUNNING {
            let item = store
                .control_put(
                    "/project",
                    &ControlItem {
                        id: format!("filler-{n}"),
                        ..automation(json!({"trigger":{"kind":"manual"}}))
                    },
                )
                .unwrap();
            let occurrence = Occurrence {
                id: format!("filler-{n}"),
                scheduled_at: 1_000,
                late: false,
            };
            let ClaimOutcome::Started(run) = store
                .claim_automation("/project", &item, &occurrence, 1_000)
                .unwrap()
            else {
                panic!("expected started")
            };
            running.push(run);
        }
        let item = store
            .control_put(
                "/project",
                &automation(json!({"trigger":{"kind":"manual"}})),
            )
            .unwrap();
        let occurrence = Occurrence {
            id: "queued".into(),
            scheduled_at: 2_000,
            late: false,
        };
        let ClaimOutcome::Queued(run) = store
            .claim_automation("/project", &item, &occurrence, 2_000)
            .unwrap()
        else {
            panic!("expected queued")
        };
        store
            .finish_automation_run(running[0].id, "completed", None, "", 3_000)
            .unwrap();
        assert!(store.promote_queued_automation(run.id, 3_000).unwrap());
        assert_eq!(
            store
                .automation_runs("/project", Some(&item.id), 1)
                .unwrap()[0]
                .status,
            "running"
        );
    }

    #[test]
    fn promoting_a_missing_or_already_claimed_run_never_starts_it() {
        let store = Store::memory_db().unwrap();
        assert!(!store.promote_queued_automation(999, 100).unwrap());
        let item = store
            .control_put(
                "/project",
                &automation(json!({"trigger":{"kind":"manual"}})),
            )
            .unwrap();
        let occurrence = Occurrence {
            id: "one".into(),
            scheduled_at: 100,
            late: false,
        };
        let ClaimOutcome::Started(run) = store
            .claim_automation("/project", &item, &occurrence, 100)
            .unwrap()
        else {
            panic!("expected claim");
        };
        assert!(!store.promote_queued_automation(run.id, 101).unwrap());
    }

    #[test]
    fn a_git_trigger_owes_one_run_per_change_on_its_branches_and_tags() {
        let trigger = json!({"kind":"git","repo":"C:/src/app","events":[false,true,false,false],"branches":"main, release/*"});
        let refs = |pairs: &[(&str, &str)]| -> BTreeMap<String, String> {
            pairs
                .iter()
                .map(|(k, v)| (k.to_string(), v.to_string()))
                .collect()
        };
        let all = refs(&[
            ("refs/heads/main", "a1"),
            ("refs/heads/release/1.0", "b1"),
            ("refs/heads/feature", "c1"),
            ("refs/tags/v1", "d1"),
        ]);
        let before = git_watched(&trigger, &all).unwrap();
        assert_eq!(
            before.keys().collect::<Vec<_>>(),
            ["refs/heads/main", "refs/heads/release/1.0"]
        );
        assert_eq!(git_occurrence(&before, &before, 5), None, "nothing moved");
        // An unrelated branch and a tag (tag is off) are not watched, so they owe nothing.
        let mut other = all.clone();
        other.insert("refs/heads/feature".into(), "c2".into());
        other.insert("refs/tags/v2".into(), "e1".into());
        assert_eq!(
            git_occurrence(&before, &git_watched(&trigger, &other).unwrap(), 5),
            None
        );
        // A commit on main owes one run, named by what moved, the same id every time it is seen.
        let mut moved = all.clone();
        moved.insert("refs/heads/main".into(), "a2b3c4d5e6f7a8b9".into());
        let now = git_watched(&trigger, &moved).unwrap();
        let o = git_occurrence(&before, &now, 7).unwrap();
        assert_eq!(
            (o.id.as_str(), o.scheduled_at, o.late),
            ("git:main@a2b3c4d5e6f7", 7, false)
        );
        assert_eq!(git_occurrence(&before, &now, 9).unwrap().id, o.id);
        // A deleted branch owes nothing; a new matching branch and a tag (tag on) do, as one run.
        let mut gone = before.clone();
        gone.remove("refs/heads/release/1.0");
        assert_eq!(git_occurrence(&before, &gone, 5), None);
        let tags = json!({"kind":"git","repo":"x","events":[false,true,true,false],"branches":"release/*"});
        let mut more = all.clone();
        more.insert("refs/heads/release/2.0".into(), "f1".into());
        more.insert("refs/tags/v2".into(), "e1".into());
        let two = git_occurrence(
            &git_watched(&tags, &all).unwrap(),
            &git_watched(&tags, &more).unwrap(),
            5,
        )
        .unwrap();
        assert!(two.id.starts_with("git:release/2.0@f1+1:"), "{}", two.id);
        assert_eq!(
            latest_occurrence(&trigger, 0, None, at("2024-10-10T13:00:00Z"), &tz()),
            None,
            "no clock slot"
        );
        assert_eq!(git_watched(&json!({"kind":"manual"}), &all), None);
    }

    #[test]
    fn the_store_refuses_a_trigger_nothing_here_can_receive() {
        let store = Store::memory_db().unwrap();
        let put = |trigger: Value| {
            store.control_put(
                "/project",
                &automation(json!({"trigger": trigger, "prompt": "go"})),
            )
        };
        for kind in ["webhook", "email"] {
            let refused =
                put(json!({"kind": kind, "path": "/hooks/x", "address": "a@b.co"})).unwrap_err();
            assert_eq!(refused, "Webhook and email triggers are not available yet.");
        }
        let repo = std::env::temp_dir().join(format!("seq-git-trigger-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&repo);
        std::fs::create_dir_all(&repo).unwrap();
        let git = |repo: &std::path::Path, events: Value| json!({"kind":"git","repo":repo,"events":events,"branches":"main"});
        assert!(
            put(git(&repo, json!([false, true, false, false])))
                .unwrap_err()
                .contains("Git repository"),
            "a folder that is not a repository"
        );
        std::fs::create_dir_all(repo.join(".git")).unwrap();
        assert!(
            put(git(&repo, json!([true, false, false, true])))
                .unwrap_err()
                .contains("Pick Push or Tag"),
            "only events seen elsewhere"
        );
        assert!(put(git(&repo, json!([false, true, false, false]))).is_ok());
        assert!(put(git(&repo, json!([false, false, true, false]))).is_ok());
        assert!(put(json!({"kind":"git"})).is_err());
        assert!(put(json!({"kind":"manual"})).is_ok());
        let _ = std::fs::remove_dir_all(&repo);
    }

    /// Nothing wrote the documented bookkeeping keys, so the dedupe guard never engaged and the
    /// page's stored copy stayed "Not run yet". Every terminal transition writes them.
    #[test]
    fn every_bookkeeping_field_is_written_when_a_run_settles() {
        let store = Store::memory_db().unwrap();
        let item = store
            .control_put(
                "/project",
                &automation(json!({"trigger":{"kind":"schedule","freq":"daily","time":"09:00"},"prompt":"go"})),
            )
            .unwrap();
        let occurrence = |id: &str, at: i64| Occurrence {
            id: id.into(),
            scheduled_at: at,
            late: false,
        };
        let data_of = || {
            store
                .control_items("/project", "automation")
                .unwrap()
                .into_iter()
                .find(|i| i.id == item.id)
                .unwrap()
                .data
        };
        for key in RUN_BOOKKEEPING_KEYS {
            assert!(data_of().get(key).is_none(), "{key} before any run");
        }
        let ClaimOutcome::Started(run) = store
            .claim_automation("/project", &item, &occurrence("slot-1", 1_000), 1_000)
            .unwrap()
        else {
            panic!("expected a running claim")
        };
        assert!(store
            .finish_automation_run(run.id, "completed", Some(42), "done", 2_000)
            .unwrap());
        let data = data_of();
        for key in RUN_BOOKKEEPING_KEYS {
            assert!(data.get(key).is_some(), "{key} has no writer");
        }
        assert_eq!(data["last_run_at"], json!(1_000), "the adjudicated slot");
        assert_eq!(data["last_status"], json!("completed"));
        assert_eq!(data["last_thread"], json!(42));
        // The stored value is what the dedupe guard reads on the next tick.
        assert!(latest_occurrence(
            &item.data["trigger"],
            0,
            data["last_run_at"].as_i64(),
            1_500,
            &tz()
        )
        .is_none());
        // A claim-time skip is a settled occurrence too.
        let ClaimOutcome::Started(second) = store
            .claim_automation("/project", &item, &occurrence("slot-2", 3_000), 3_000)
            .unwrap()
        else {
            panic!("expected a running claim")
        };
        assert!(matches!(
            store
                .claim_automation("/project", &item, &occurrence("slot-3", 4_000), 4_000)
                .unwrap(),
            ClaimOutcome::Skipped(_)
        ));
        let data = data_of();
        assert_eq!(data["last_status"], json!("skipped"));
        assert_eq!(data["last_run_at"], json!(4_000));
        // An older occurrence settling after a newer adjudicated one does not regress the keys.
        assert!(store
            .finish_automation_run(second.id, "completed", Some(43), "done", 5_000)
            .unwrap());
        let data = data_of();
        assert_eq!(data["last_status"], json!("skipped"));
        assert_eq!(data["last_run_at"], json!(4_000));
        // Startup recovery settles the orphaned run as failed.
        let ClaimOutcome::Started(_) = store
            .claim_automation("/project", &item, &occurrence("slot-4", 6_000), 6_000)
            .unwrap()
        else {
            panic!("expected a running claim")
        };
        assert_eq!(store.recover_owned_automation_runs(7_000).unwrap(), 1);
        let data = data_of();
        assert_eq!(data["last_status"], json!("failed"));
        assert_eq!(data["last_run_at"], json!(6_000));
    }

    /// A sibling run's settle writes bookkeeping into `data`; a queued run of the same automation
    /// must not read that as an edit and skip itself.
    #[test]
    fn a_siblings_settle_does_not_make_a_queued_run_stale() {
        let store = Store::memory_db().unwrap();
        let item = store
            .control_put(
                "/project",
                &ControlItem {
                    agent: "fake-agent".into(),
                    ..automation(
                        json!({"research":{"concurrency":2},"trigger":{"kind":"manual"},"prompt":"go"}),
                    )
                },
            )
            .unwrap();
        let occurrence = |n: i64| Occurrence {
            id: n.to_string(),
            scheduled_at: n,
            late: false,
        };
        let ClaimOutcome::Started(first) = store
            .claim_automation("/project", &item, &occurrence(1), 1)
            .unwrap()
        else {
            panic!("first must start")
        };
        assert!(matches!(
            store
                .claim_automation("/project", &item, &occurrence(2), 2)
                .unwrap(),
            ClaimOutcome::Started(_)
        ));
        let ClaimOutcome::Queued(queued) = store
            .claim_automation("/project", &item, &occurrence(3), 3)
            .unwrap()
        else {
            panic!("the per-automation limit must queue")
        };
        assert!(store
            .finish_automation_run(first.id, "completed", None, "", 4)
            .unwrap());
        assert!(
            store.promote_queued_automation(queued.id, 5).unwrap(),
            "bookkeeping is not an edit"
        );
    }

    /// Every write to `automation_runs.status` and `lease_until` goes through `run_move`'s table:
    /// each legal move lands its target, each illegal move writes nothing, every stored status is
    /// a name the enum knows and the settle triggers name exactly the terminal set.
    #[test]
    fn run_moves_obey_one_table() {
        let store = Store::memory_db().unwrap();
        let item = store
            .control_put(
                "/project",
                &automation(json!({"trigger":{"kind":"manual"},"prompt":"go"})),
            )
            .unwrap();
        let occurrence = |id: &str, at: i64| Occurrence {
            id: id.into(),
            scheduled_at: at,
            late: false,
        };
        let status_of = |id: i64| -> String {
            store
                .conn
                .query_row(
                    "SELECT status FROM automation_runs WHERE id=?1",
                    [id],
                    |r| r.get(0),
                )
                .unwrap()
        };
        let lease_of = |id: i64| -> Option<i64> {
            store
                .conn
                .query_row(
                    "SELECT lease_until FROM automation_runs WHERE id=?1",
                    [id],
                    |r| r.get(0),
                )
                .unwrap()
        };

        // claim -> running stamps the lease; a heartbeat on the live lease extends it and a
        // thread attaches only on a live row.
        let ClaimOutcome::Started(run) = store
            .claim_automation("/project", &item, &occurrence("a", 1_000), 1_000)
            .unwrap()
        else {
            panic!("expected a running claim")
        };
        assert_eq!(lease_of(run.id), Some(1_000 + RUN_LEASE_MS));
        assert!(store.heartbeat_automation_run(run.id, 2_000).unwrap());
        assert_eq!(lease_of(run.id), Some(2_000 + RUN_LEASE_MS));
        assert!(store.set_automation_thread(run.id, 7).unwrap());
        // settle -> terminal writes ended_at and clears the lease in the same move, so no sweep
        // can refail a finished run.
        assert!(store
            .finish_automation_run(run.id, "completed", None, "done", 3_000)
            .unwrap());
        assert_eq!(
            (status_of(run.id), lease_of(run.id)),
            ("completed".to_string(), None)
        );
        // A terminal row refuses every move: settle, attach, heartbeat, both sweeps.
        for to in AutomationRunStatus::TERMINAL {
            assert!(!store
                .finish_automation_run(run.id, to.as_str(), None, "again", 4_000)
                .unwrap());
        }
        assert!(!store.set_automation_thread(run.id, 8).unwrap());
        assert!(!store.heartbeat_automation_run(run.id, 4_000).unwrap());
        assert_eq!(store.recover_automation_runs(i64::MAX).unwrap(), 0);
        assert_eq!(store.recover_owned_automation_runs(4_000).unwrap(), 0);
        // A non-terminal or unknown status is not a settle.
        for to in AutomationRunStatus::ACTIVE {
            assert!(store
                .finish_automation_run(run.id, to.as_str(), None, "", 4_000)
                .is_err());
        }
        assert!(store
            .finish_automation_run(run.id, "bogus", None, "", 4_000)
            .is_err());
        assert_eq!(status_of(run.id), "completed");

        // The claim edges: with every slot full a due occurrence queues, and a second one for the
        // same automation skips.
        let mut fillers = Vec::new();
        for n in 0..MAX_RUNNING {
            let filler = store
                .control_put(
                    "/project",
                    &ControlItem {
                        id: format!("filler-{n}"),
                        ..automation(json!({"trigger":{"kind":"manual"}}))
                    },
                )
                .unwrap();
            let ClaimOutcome::Started(run) = store
                .claim_automation("/project", &filler, &occurrence("f", 2_000), 2_000)
                .unwrap()
            else {
                panic!("filler must start")
            };
            fillers.push(run);
        }
        let ClaimOutcome::Queued(queued) = store
            .claim_automation("/project", &item, &occurrence("b", 2_000), 2_000)
            .unwrap()
        else {
            panic!("expected a queued claim")
        };
        assert_eq!(
            (status_of(queued.id), lease_of(queued.id)),
            ("queued".to_string(), None)
        );
        assert!(matches!(
            store
                .claim_automation("/project", &item, &occurrence("b2", 2_000), 2_000)
                .unwrap(),
            ClaimOutcome::Skipped(_)
        ));
        // A queued row is not live: it never settles, heartbeats or attaches. It can only start
        // on a free slot or cancel.
        for to in AutomationRunStatus::TERMINAL {
            assert!(!store
                .finish_automation_run(queued.id, to.as_str(), None, "", 2_500)
                .unwrap());
        }
        assert!(!store.heartbeat_automation_run(queued.id, 2_500).unwrap());
        assert!(!store.set_automation_thread(queued.id, 9).unwrap());
        store
            .finish_automation_run(fillers[0].id, "completed", None, "", 3_000)
            .unwrap();
        assert!(store.promote_queued_automation(queued.id, 3_000).unwrap());
        assert_eq!(
            (status_of(queued.id), lease_of(queued.id)),
            ("running".to_string(), Some(3_000 + RUN_LEASE_MS))
        );
        // A second queued run (another automation, so no overlap) cancels to skipped and is then
        // terminal like the rest.
        let second = store
            .control_put(
                "/project",
                &ControlItem {
                    id: "second".into(),
                    ..automation(json!({"trigger":{"kind":"manual"}}))
                },
            )
            .unwrap();
        let ClaimOutcome::Queued(next) = store
            .claim_automation("/project", &second, &occurrence("c", 2_500), 2_500)
            .unwrap()
        else {
            panic!("expected a queued claim")
        };
        assert!(store
            .skip_queued_automation(next.id, "not needed", 2_600)
            .unwrap());
        assert_eq!(status_of(next.id), "skipped");
        assert!(!store.promote_queued_automation(next.id, 3_000).unwrap());
        // The expired sweep fails every lease that ran out and nothing else.
        assert_eq!(store.recover_automation_runs(603_100).unwrap(), 4);
        assert_eq!(status_of(queued.id), "failed");
        // A claim already late enters as late on the same lease rules.
        let ClaimOutcome::Started(late) = store
            .claim_automation(
                "/project",
                &item,
                &Occurrence {
                    id: "late".into(),
                    scheduled_at: 100,
                    late: true,
                },
                603_200,
            )
            .unwrap()
        else {
            panic!("expected a late claim")
        };
        assert_eq!(status_of(late.id), "late");
        // Its fresh lease survives the expired sweep; the owner sweep fails every live row once
        // the host lock is held, and the failed row is then dead to every move.
        assert!(store.heartbeat_automation_run(late.id, 603_250).unwrap());
        assert_eq!(store.recover_automation_runs(603_300).unwrap(), 0);
        assert_eq!(store.recover_owned_automation_runs(603_300).unwrap(), 1);
        assert_eq!(status_of(late.id), "failed");
        assert!(!store.heartbeat_automation_run(late.id, 603_400).unwrap());

        // The table's whole vocabulary round-trips: every stored status is a name the enum knows
        // and exactly the terminal rows carry ended_at.
        let mut st = store
            .conn
            .prepare("SELECT status, ended_at IS NOT NULL FROM automation_runs")
            .unwrap();
        let rows = st
            .query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, bool>(1)?)))
            .unwrap()
            .collect::<Result<Vec<_>, _>>()
            .unwrap();
        assert!(rows.len() > MAX_RUNNING);
        for (status, ended) in rows {
            let parsed = AutomationRunStatus::parse(&status)
                .unwrap_or_else(|| panic!("{status} is not a state the table knows"));
            assert_eq!(ended, parsed.terminal(), "{status} ended_at mismatch");
        }
        // The settle triggers name exactly the enum's terminal set: the second copy cannot drift.
        for trigger in [
            "automation_run_settled_insert",
            "automation_run_settled_update",
        ] {
            let sql: String = store
                .conn
                .query_row(
                    "SELECT sql FROM sqlite_master WHERE name=?1",
                    [trigger],
                    |r| r.get(0),
                )
                .unwrap();
            for status in AutomationRunStatus::TERMINAL {
                assert!(
                    sql.contains(&format!("'{}'", status.as_str())),
                    "{trigger} misses terminal {}",
                    status.as_str()
                );
            }
            for status in AutomationRunStatus::ACTIVE {
                assert!(
                    !sql.contains(&format!("'{}'", status.as_str())),
                    "{trigger} lists live {}",
                    status.as_str()
                );
            }
            assert!(!sql.contains("'queued'"), "{trigger} lists queued");
        }
    }

    #[test]
    fn exclusive_owner_reconciles_unexpired_prior_claims() {
        let store = Store::memory_db().unwrap();
        let item = store
            .control_put(
                "/project",
                &automation(json!({"trigger":{"kind":"manual"},"prompt":"long"})),
            )
            .unwrap();
        let occurrence = Occurrence {
            id: "one".into(),
            scheduled_at: 100,
            late: false,
        };
        let ClaimOutcome::Started(run) = store
            .claim_automation("/project", &item, &occurrence, 100)
            .unwrap()
        else {
            panic!("expected claim")
        };
        assert_eq!(store.recover_owned_automation_runs(101).unwrap(), 1);
        let saved = store
            .automation_runs("/project", Some(&item.id), 10)
            .unwrap()
            .remove(0);
        assert_eq!(saved.status, "failed");
        assert_eq!(saved.ended_at, Some(101));
        assert!(!store.heartbeat_automation_run(run.id, 102).unwrap());
    }
}
