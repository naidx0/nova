//! Control plane storage: per-project security caps, automations and research launches
//! (`control_items`), CI style gates (`gates`) and their results (`gate_runs`).
//! The UI reads and writes these through Tauri commands; nothing here runs an agent.
use crate::store::{now, project_key, project_key_sql, Store};
use rusqlite::{params, OptionalExtension};
use serde::{Deserialize, Serialize};
use serde_json::Value;

pub const KINDS: [&str; 3] = ["cap", "automation", "research"];
pub const EVENTS: [&str; 2] = ["push", "merge"];
pub const MAX_SETTLE_CHECKS: usize = 16;
pub const MAX_SETTLE_TIMEOUT_SECS: u32 = 3600;
const MAX_TEXT: usize = 2000;
const MAX_OUTPUT: usize = 8000;
const MAX_SETTLE_SUMMARY_BYTES: usize = 64 * 1024;
const KEEP_SETTLE_SUMMARIES: i64 = 256;

/// One security cap, automation or research launch. `data` holds the kind specific structure
/// (an automation's trigger and prompt, a research launch's thread id and plan).
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct ControlItem {
    #[serde(default)]
    pub id: String,
    pub kind: String,
    pub name: String,
    #[serde(default)]
    pub detail: String,
    #[serde(default)]
    pub agent: String,
    #[serde(default = "yes")]
    pub enabled: bool,
    #[serde(default = "empty_object")]
    pub data: Value,
    #[serde(default)]
    pub created_at: i64,
    #[serde(default)]
    pub updated_at: i64,
}

fn yes() -> bool {
    true
}
fn empty_object() -> Value {
    Value::Object(Default::default())
}

/// A quick command that runs when a branch receives a push or a merge.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct Gate {
    #[serde(default)]
    pub id: String,
    pub name: String,
    /// "push" (git pre-push) or "merge" (git post-merge).
    pub event: String,
    /// Branch pattern, shell glob: `main`, `release/*`, `*`.
    pub branch: String,
    pub command: String,
    #[serde(default = "default_timeout")]
    pub timeout_secs: u32,
    /// A failing push gate stops the push. A merge cannot be stopped after the fact; it only reports.
    #[serde(default = "yes")]
    pub blocking: bool,
    #[serde(default = "yes")]
    pub enabled: bool,
    /// Also run at the end of an agent turn. This is explicit opt-in; push/merge gates do not imply it.
    #[serde(default)]
    pub run_on_settle: bool,
}
pub fn validate_gate_definition(value: &serde_json::Value) -> Result<Gate, String> {
    let object = value.as_object().ok_or("gate must be an object")?;
    for field in ["name", "event", "branch", "command"] {
        if !object.contains_key(field) {
            return Err(format!("{field} is required"));
        }
    }
    for field in ["id", "name", "event", "branch", "command"] {
        if object.get(field).is_some_and(|v| !v.is_string()) {
            return Err(format!("{field} must be a string"));
        }
    }
    if object
        .get("timeout_secs")
        .is_some_and(|v| v.as_u64().is_none_or(|n| n > u32::MAX.into()))
    {
        return Err("timeout_secs must be an unsigned 32-bit integer".into());
    }
    for field in ["blocking", "enabled", "run_on_settle"] {
        if object.get(field).is_some_and(|v| !v.is_boolean()) {
            return Err(format!("{field} must be a boolean"));
        }
    }
    serde_json::from_value(value.clone()).map_err(|e| e.to_string())
}
fn default_timeout() -> u32 {
    120
}

/// One finished gate run. `outcome` is "pass", "fail", "timeout" or "error" (could not start).
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct GateRun {
    pub id: i64,
    pub gate_id: String,
    pub gate_name: String,
    pub event: String,
    pub branch: String,
    pub sha: String,
    pub command: String,
    pub exit_code: Option<i32>,
    pub outcome: String,
    pub blocked: bool,
    pub duration_ms: i64,
    pub output: String,
    /// "hook" (git ran it) or "manual" (Run now in the app).
    pub source: String,
    pub at: i64,
}

/// A run before it has an id: what a hook spool file or a manual run produces.
#[derive(Debug, Clone, PartialEq)]
pub struct NewGateRun {
    pub gate_id: String,
    pub event: String,
    pub branch: String,
    pub sha: String,
    pub exit_code: Option<i32>,
    pub outcome: String,
    pub blocked: bool,
    pub duration_ms: i64,
    pub output: String,
    pub source: String,
    pub at: i64,
}

fn clean(s: &str) -> String {
    s.trim().chars().take(MAX_TEXT).collect()
}

fn err(e: rusqlite::Error) -> String {
    e.to_string()
}

/// `project` of a `gates` or `gate_runs` row is the asked folder `?1` (its [`project_key`]): the page saves gates under the
/// folder as picked (`C:\proj`) and a finished chat asks under the folder `canonicalize` resolved (`\\?\C:\proj`). Rows
/// keep the folder as written.
fn of_project() -> String {
    format!("{}=?1", project_key_sql("project"))
}

impl Gate {
    /// Normalised copy, or the first thing wrong with it.
    pub fn validated(&self) -> Result<Gate, String> {
        let mut g = self.clone();
        // The id is the first column of a tab separated row the hook runs, and a file name: one plain token.
        g.id = g.id.trim().to_string();
        if !g.id.is_empty()
            && (g.id.len() > 64
                || !g
                    .id
                    .chars()
                    .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-'))
        {
            return Err("A gate id is up to 64 letters, digits, - or _".into());
        }
        g.name = clean(&g.name);
        g.branch = g.branch.trim().to_string();
        g.command = g.command.trim().to_string();
        if g.name.is_empty() {
            return Err("A gate needs a name".into());
        }
        if !EVENTS.contains(&g.event.as_str()) {
            return Err(format!(
                "Unknown gate event {:?}: use push or merge",
                g.event
            ));
        }
        if g.branch.is_empty() || g.branch.chars().any(|c| c.is_whitespace() || c == '\0') {
            return Err(
                "Branch must be one pattern without spaces, for example main or release/*".into(),
            );
        }
        if g.command.is_empty() {
            return Err("A gate needs a command".into());
        }
        if g.command.len() > 500
            || g.command
                .chars()
                .any(|c| c == '\n' || c == '\r' || c == '\t' || c == '\0')
        {
            return Err(
                "The command must be one line of at most 500 characters, without tabs".into(),
            );
        }
        if !(1..=3600).contains(&g.timeout_secs) {
            return Err("Timeout must be between 1 and 3600 seconds".into());
        }
        if g.event == "merge" {
            g.blocking = false;
        }
        Ok(g)
    }
}

impl Store {
    // ---- caps, automations, research ----

    pub fn control_items(&self, project: &str, kind: &str) -> Result<Vec<ControlItem>, String> {
        let mut s = self
            .conn
            .prepare_cached("SELECT id,kind,name,detail,agent,enabled,data,created_at,updated_at FROM control_items WHERE project=?1 AND kind=?2 ORDER BY created_at, rowid")
            .map_err(err)?;
        let rows = s
            .query_map(params![project, kind], |r| {
                let data: String = r.get(6)?;
                Ok(ControlItem {
                    id: r.get(0)?,
                    kind: r.get(1)?,
                    name: r.get(2)?,
                    detail: r.get(3)?,
                    agent: r.get(4)?,
                    enabled: r.get::<_, i64>(5)? != 0,
                    data: crate::json_from_str(&data).unwrap_or_else(|_| empty_object()),
                    created_at: r.get(7)?,
                    updated_at: r.get(8)?,
                })
            })
            .map_err(err)?;
        rows.collect::<Result<_, _>>().map_err(err)
    }

    /// Insert, or update when the id exists. An empty id gets a new one. Returns the stored row.
    pub fn control_put(&self, project: &str, item: &ControlItem) -> Result<ControlItem, String> {
        if !KINDS.contains(&item.kind.as_str()) {
            return Err(format!("Unknown control item kind {:?}", item.kind));
        }
        let name = clean(&item.name);
        if name.is_empty() {
            return Err("Give it a name".into());
        }
        if item.kind == "automation" {
            crate::scheduler::check_trigger(&item.data)?;
        }
        let t = now();
        let id = if item.id.trim().is_empty() {
            format!("{}-{}", item.kind, self.next_id(t))
        } else {
            item.id.trim().to_string()
        };
        let data = crate::json_to_string(&item.data).map_err(|e| e.to_string())?;
        if data.len() > 64_000 {
            return Err("That item is too large".into());
        }
        self.conn
            .execute(
                "INSERT INTO control_items(project,id,kind,name,detail,agent,enabled,data,created_at,updated_at) VALUES(?1,?2,?3,?4,?5,?6,?7,?8,?9,?9)
                 ON CONFLICT(project,id) DO UPDATE SET name=excluded.name, detail=excluded.detail, agent=excluded.agent,
                 enabled=excluded.enabled, data=excluded.data, updated_at=excluded.updated_at WHERE control_items.kind=excluded.kind",
                params![project, id, item.kind, name, clean(&item.detail), clean(&item.agent), item.enabled as i64, data, t],
            )
            .map_err(err)?;
        self.control_items(project, &item.kind)?
            .into_iter()
            .find(|x| x.id == id)
            .ok_or_else(|| "That id belongs to another kind of item".to_string())
    }

    pub fn control_set_enabled(
        &self,
        project: &str,
        id: &str,
        enabled: bool,
    ) -> Result<bool, String> {
        Ok(self
            .conn
            .execute(
                "UPDATE control_items SET enabled=?3, updated_at=?4 WHERE project=?1 AND id=?2",
                params![project, id, enabled as i64, now()],
            )
            .map_err(err)?
            > 0)
    }

    pub fn control_delete(&self, project: &str, id: &str) -> Result<bool, String> {
        Ok(self
            .conn
            .execute(
                "DELETE FROM control_items WHERE project=?1 AND id=?2",
                params![project, id],
            )
            .map_err(err)?
            > 0)
    }

    /// Ids only need to be unique inside a project; time plus a counter is enough.
    fn next_id(&self, t: i64) -> String {
        use std::sync::atomic::{AtomicU32, Ordering};
        static N: AtomicU32 = AtomicU32::new(0);
        format!("{t:x}{:02x}", N.fetch_add(1, Ordering::Relaxed) % 256)
    }

    // ---- gates ----

    pub fn gates(&self, project: &str) -> Result<Vec<Gate>, String> {
        let mut s = self
            .conn
            .prepare_cached(&format!("SELECT id,name,event,branch,command,timeout_secs,blocking,enabled,run_on_settle FROM gates WHERE {} ORDER BY created_at, rowid", of_project()))
            .map_err(err)?;
        let rows = s
            .query_map(params![project_key(project)], |r| {
                Ok(Gate {
                    id: r.get(0)?,
                    name: r.get(1)?,
                    event: r.get(2)?,
                    branch: r.get(3)?,
                    command: r.get(4)?,
                    timeout_secs: r.get::<_, i64>(5)? as u32,
                    blocking: r.get::<_, i64>(6)? != 0,
                    enabled: r.get::<_, i64>(7)? != 0,
                    run_on_settle: r.get::<_, i64>(8)? != 0,
                })
            })
            .map_err(err)?;
        rows.collect::<Result<_, _>>().map_err(err)
    }

    pub fn record_settle_summary(
        &self,
        thread_id: i64,
        run_id: &str,
        summary: &crate::settle::SettleSummary,
    ) -> Result<crate::settle::PersistedSettleSummary, String> {
        if run_id.is_empty() || run_id.len() > 200 {
            return Err("Settle summary run id is invalid".into());
        }
        let body = crate::json_to_string(summary).map_err(|e| e.to_string())?;
        if body.len() > MAX_SETTLE_SUMMARY_BYTES {
            return Err("Settle summary exceeds the storage limit".into());
        }
        let created_at = now();
        self.conn
            .execute(
                "INSERT INTO settle_summaries(thread_id,run_id,body,created_at) VALUES(?1,?2,?3,?4)
                 ON CONFLICT(thread_id,run_id) DO UPDATE SET body=excluded.body, created_at=excluded.created_at",
                params![thread_id, run_id, body, created_at],
            )
            .map_err(err)?;
        self.conn
            .execute(
                "DELETE FROM settle_summaries WHERE thread_id=?1 AND run_id NOT IN
                 (SELECT run_id FROM settle_summaries WHERE thread_id=?1 ORDER BY created_at DESC LIMIT ?2)",
                params![thread_id, KEEP_SETTLE_SUMMARIES],
            )
            .map_err(err)?;
        Ok(crate::settle::PersistedSettleSummary {
            thread_id,
            run_id: run_id.to_string(),
            summary: summary.clone(),
            created_at,
        })
    }

    pub fn settle_summary(
        &self,
        thread_id: i64,
        run_id: &str,
    ) -> Result<Option<crate::settle::PersistedSettleSummary>, String> {
        let row = self
            .conn
            .query_row(
                "SELECT body,created_at FROM settle_summaries WHERE thread_id=?1 AND run_id=?2",
                params![thread_id, run_id],
                |r| Ok((r.get::<_, String>(0)?, r.get::<_, i64>(1)?)),
            )
            .optional()
            .map_err(err)?;
        row.map(|(body, created_at)| {
            if body.len() > MAX_SETTLE_SUMMARY_BYTES {
                return Err("Saved settle summary exceeds the storage limit".into());
            }
            let summary = crate::json_from_str(&body).map_err(|e| e.to_string())?;
            Ok(crate::settle::PersistedSettleSummary {
                thread_id,
                run_id: run_id.to_string(),
                summary,
                created_at,
            })
        })
        .transpose()
    }

    pub fn latest_settle_summary(
        &self,
        thread_id: i64,
    ) -> Result<Option<crate::settle::PersistedSettleSummary>, String> {
        let row = self
            .conn
            .query_row(
                "SELECT run_id,body,created_at FROM settle_summaries WHERE thread_id=?1 ORDER BY created_at DESC, rowid DESC LIMIT 1",
                params![thread_id],
                |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?, r.get::<_, i64>(2)?)),
            )
            .optional()
            .map_err(err)?;
        row.map(|(run_id, body, created_at)| {
            if body.len() > MAX_SETTLE_SUMMARY_BYTES {
                return Err("Saved settle summary exceeds the storage limit".into());
            }
            let summary = crate::json_from_str(&body).map_err(|e| e.to_string())?;
            Ok(crate::settle::PersistedSettleSummary {
                thread_id,
                run_id,
                summary,
                created_at,
            })
        })
        .transpose()
    }

    pub fn gate_put(&self, project: &str, gate: &Gate) -> Result<Gate, String> {
        let g = gate.validated()?;
        let t = now();
        let id = if g.id.trim().is_empty() {
            format!("gate-{}", self.next_id(t))
        } else {
            g.id.trim().to_string()
        };
        let mut selected: Vec<Gate> = self
            .gates(project)?
            .into_iter()
            .filter(|saved| saved.id != id && saved.enabled && saved.run_on_settle)
            .collect();
        if g.enabled && g.run_on_settle {
            selected.push(Gate {
                id: id.clone(),
                ..g.clone()
            });
        }
        if selected.len() > MAX_SETTLE_CHECKS {
            return Err(format!(
                "A project can enable at most {MAX_SETTLE_CHECKS} settle checks"
            ));
        }
        let budget: u32 = selected.iter().map(|gate| gate.timeout_secs).sum();
        if budget > MAX_SETTLE_TIMEOUT_SECS {
            return Err(format!(
                "Enabled settle checks may use at most {MAX_SETTLE_TIMEOUT_SECS} total timeout seconds"
            ));
        }
        // An edit through another spelling of the folder changes the row as written, never adds a second gate with its id.
        let project: String = self
            .conn
            .query_row(
                &format!("SELECT project FROM gates WHERE {} AND id=?2", of_project()),
                params![project_key(project), id],
                |r| r.get(0),
            )
            .optional()
            .map_err(err)?
            .unwrap_or_else(|| project.to_string());
        self.conn
            .execute(
                "INSERT INTO gates(project,id,name,event,branch,command,timeout_secs,blocking,enabled,run_on_settle,created_at,updated_at) VALUES(?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?11)
                 ON CONFLICT(project,id) DO UPDATE SET name=excluded.name, event=excluded.event, branch=excluded.branch, command=excluded.command,
                 timeout_secs=excluded.timeout_secs, blocking=excluded.blocking, enabled=excluded.enabled, run_on_settle=excluded.run_on_settle, updated_at=excluded.updated_at",
                params![project, id, g.name, g.event, g.branch, g.command, g.timeout_secs as i64, g.blocking as i64, g.enabled as i64, g.run_on_settle as i64, t],
            )
            .map_err(err)?;
        Ok(Gate { id, ..g })
    }

    pub fn gate_delete(&self, project: &str, id: &str) -> Result<bool, String> {
        Ok(self
            .conn
            .execute(
                &format!("DELETE FROM gates WHERE {} AND id=?2", of_project()),
                params![project_key(project), id],
            )
            .map_err(err)?
            > 0)
    }

    pub fn gate_record_run(&self, project: &str, run: &NewGateRun) -> Result<i64, String> {
        self.gate_record_run_with_snapshot(project, run, None)
    }

    /// Store evidence against the exact gate configuration captured before a slow run started.
    /// This prevents a concurrent edit from making the run history describe another command.
    pub fn gate_record_run_with_snapshot(
        &self,
        project: &str,
        run: &NewGateRun,
        snapshot: Option<(&str, &str)>,
    ) -> Result<i64, String> {
        let (name, command): (String, String) = self
            .conn
            .query_row(
                &format!(
                    "SELECT name,command FROM gates WHERE {} AND id=?2",
                    of_project()
                ),
                params![project_key(project), run.gate_id],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .unwrap_or_else(|_| (run.gate_id.clone(), String::new()));
        let (name, command) = snapshot
            .map(|(name, command)| (name.to_string(), command.to_string()))
            .unwrap_or((name, command));
        let output: String = run
            .output
            .chars()
            .rev()
            .take(MAX_OUTPUT)
            .collect::<Vec<_>>()
            .into_iter()
            .rev()
            .collect();
        self.conn
            .execute(
                "INSERT INTO gate_runs(project,gate_id,gate_name,event,branch,sha,command,exit_code,outcome,blocked,duration_ms,output,source,at) VALUES(?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?12,?13,?14)",
                params![project, run.gate_id, name, run.event, run.branch, run.sha, command, run.exit_code, run.outcome, run.blocked as i64, run.duration_ms, output, run.source, run.at],
            )
            .map_err(err)?;
        self.conn
            .execute(
                &format!("DELETE FROM gate_runs WHERE {0} AND id NOT IN (SELECT id FROM gate_runs WHERE {0} ORDER BY id DESC LIMIT 500)", of_project()),
                params![project_key(project)],
            )
            .map_err(err)?;
        Ok(self.conn.last_insert_rowid())
    }

    /// Newest first.
    pub fn gate_runs(&self, project: &str, limit: usize) -> Result<Vec<GateRun>, String> {
        let mut s = self
            .conn
            .prepare_cached(&format!(
                "SELECT {GATE_RUN_COLS} FROM gate_runs WHERE {} ORDER BY id DESC LIMIT ?2",
                of_project()
            ))
            .map_err(err)?;
        let rows = s
            .query_map(params![project_key(project), limit as i64], gate_run_row)
            .map_err(err)?;
        rows.collect::<Result<_, _>>().map_err(err)
    }

    /// One gate run for the Factory's failing-check card (506), its command and kept output redacted
    /// ([`crate::proof::redact`]); `None` when there is no such run.
    pub fn gate_run_output(&self, id: i64) -> Result<Option<GateOutput>, String> {
        let run = self
            .conn
            .query_row(
                &format!("SELECT {GATE_RUN_COLS} FROM gate_runs WHERE id=?1"),
                [id],
                gate_run_row,
            )
            .optional()
            .map_err(err)?;
        Ok(run.map(|mut run| {
            let truncated = run.output.chars().count() >= MAX_OUTPUT;
            run.output = crate::proof::redact(&run.output);
            run.command = crate::proof::redact(&run.command);
            GateOutput { run, truncated }
        }))
    }
}

/// A gate run with `truncated`: the run wrote more than the tail of [`MAX_OUTPUT`] characters the store keeps.
#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct GateOutput {
    #[serde(flatten)]
    pub run: GateRun,
    pub truncated: bool,
}

const GATE_RUN_COLS: &str =
    "id,gate_id,gate_name,event,branch,sha,command,exit_code,outcome,blocked,duration_ms,output,source,at";

fn gate_run_row(r: &rusqlite::Row) -> rusqlite::Result<GateRun> {
    Ok(GateRun {
        id: r.get(0)?,
        gate_id: r.get(1)?,
        gate_name: r.get(2)?,
        event: r.get(3)?,
        branch: r.get(4)?,
        sha: r.get(5)?,
        command: r.get(6)?,
        exit_code: r.get(7)?,
        outcome: r.get(8)?,
        blocked: r.get::<_, i64>(9)? != 0,
        duration_ms: r.get(10)?,
        output: r.get(11)?,
        source: r.get(12)?,
        at: r.get(13)?,
    })
}
