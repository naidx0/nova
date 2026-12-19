//! The Metrics read for a workspace (docs/PRODUCT.md "Metrics"): spend per member and per Pilot,
//! runs and how they finished, approvals waiting on a person and approval refusals, over the last
//! `window_secs`. Pure read over rows the machine already holds, with the same visibility rule as
//! `Store::workspace_overview`: a member may read, a person outside the workspace is refused and only
//! workspace members get a row.
//!
//! What counts where: a run is a thread of the workspace touched inside the window
//! (`threads.updated_at`, with `done` and `failed` its completion states, as `home.rs` counts runs);
//! spend is `usage_events` recorded inside the window (each usage event windows by its own `ts`;
//! usage with no reported cost is not in the sum, never $0); refusals are `approval_resolved`
//! messages answered `deny` inside the window (what
//! `receipt::Receipt::denied` sums); approvals held are the still-pending `held_approvals` of the
//! workspace's threads, whenever they were asked (held is a now-state). A Pilot's thread counts to
//! the member who pays for it (`group::billing_owner`), else to the member who prompted it, else to
//! the reader; `totals` sums the member rows (pilots cut across them).
use crate::event::AgentEvent;
use crate::group::{billing_owner, Attribution};
use crate::groupchat::{chat_id_of, member_teammate};
use crate::members::{MemberError, Role};
use crate::store::{now, Store};
use crate::workspaces::member_key;
use rusqlite::{params, OptionalExtension};
use serde::Serialize;
use std::collections::BTreeMap;

type R<T> = std::result::Result<T, MemberError>;

/// The window's tokens that no member row holds: what is left of `window_tokens` after every member's.
fn unattributed(window_tokens: i64, members: &[MetricsRow]) -> i64 {
    window_tokens - members.iter().map(|r| r.tokens).sum::<i64>()
}

fn zero(id: &str, label: &str) -> MetricsRow {
    MetricsRow {
        id: id.to_string(),
        label: label.to_string(),
        spend_micro_usd: 0,
        tokens: 0,
        runs: 0,
        completed: 0,
        failed: 0,
        approvals_held: 0,
        refusals: 0,
    }
}

/// One line of the Metrics page: a member's or a Pilot's numbers for the window.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct MetricsRow {
    /// Member id, Pilot (teammate) id, or "" on `totals`.
    pub id: String,
    /// Display name (the member's or teammate's name; "Total" on `totals`).
    pub label: String,
    /// Priced spend in millionths of a US dollar; usage with no reported cost adds nothing.
    pub spend_micro_usd: i64,
    /// Every token its usage events inside the window carry (prompt and output), priced or not.
    pub tokens: i64,
    /// Workspace threads touched inside the window.
    pub runs: i64,
    /// Runs that finished `done`.
    pub completed: i64,
    /// Runs that finished `failed`.
    pub failed: i64,
    /// Approval questions of the workspace's threads still waiting on a person (whenever asked).
    pub approvals_held: i64,
    /// Approval asks answered `deny` inside the window.
    pub refusals: i64,
}

/// `cost_per_run` of [`ContractMetrics`], in US dollars (`usage_events.cost_micro_usd` / 1,000,000).
/// `median` and `p90` are nearest-rank over priced runs; `unpriced_runs` counts settled runs whose
/// cost is not fully known (never read as $0).
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct CostPerRun {
    pub median: Option<f64>,
    pub p90: Option<f64>,
    pub total: f64,
    pub unpriced_runs: i64,
    /// Cached prompt tokens over every prompt token of the settled runs; `None` with no prompt tokens.
    pub cache_hit: Option<f64>,
}

/// `completion` of [`ContractMetrics`]: `finished / (finished + failed + limit)` over settled runs;
/// `stopped` is left out of both sides. `rate` is `None` when `n` is under 5.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Completion {
    pub rate: Option<f64>,
    pub n: i64,
}

/// `first_event_ms` of [`ContractMetrics`]: per settled run the first assistant-side record
/// (text, tool step or thinking) minus its first user record, nearest-rank over runs that have one.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct FirstEventMs {
    pub median: Option<i64>,
    pub p90: Option<i64>,
}

/// The workspace product metrics of docs/BENCH.md "Product metrics for teams", over the settled
/// runs (`run_id`s of `run_messages`) that started inside the window. Sub-agent runs roll up into
/// their parent. A workspace with no settled runs reports the stats as null.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct ContractMetrics {
    pub cost_per_run: CostPerRun,
    pub completion: Completion,
    pub first_event_ms: FirstEventMs,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct WorkspaceMetrics {
    /// Start of the window the rows cover, Unix milliseconds.
    pub window_start: i64,
    /// End of the window (the read's `now`), Unix milliseconds.
    pub window_end: i64,
    /// Every member the reader may see, with or without activity, in roster order.
    pub members: Vec<MetricsRow>,
    /// Pilots with activity or a held question, by id.
    pub pilots: Vec<MetricsRow>,
    /// Column sums over `members`.
    pub totals: MetricsRow,
    /// Tokens of the workspace's usage events inside the window that no member row holds, counted on their own
    /// (`totals.tokens` plus this is every token of the window): 0 when every unit is attributed.
    pub unattributed_tokens: i64,
}

/// One enumerated run of the contract read: its thread, its record span, and its first user /
/// assistant-side records.
struct RunRow {
    run_id: String,
    thread_id: i64,
    first: i64,
    last: i64,
    first_user: Option<i64>,
    first_agent: Option<i64>,
}

impl Store {
    /// Who a thread of the workspace counts to: `(member, pilot)`. The Pilot it ran for when the
    /// thread carries a teammate marker, and the member its usage bills to (`billing_owner` over the
    /// chat's members). Without a Pilot the member who prompted it; a run that resolves to nobody
    /// visible folds into the reader `person`.
    fn metric_attribution(
        &self,
        thread: i64,
        roster: &BTreeMap<String, String>,
        person: &str,
    ) -> R<(String, Option<String>)> {
        let pilot = self.session_pilot(thread);
        let mut member = None;
        if let Some(cap) = &pilot {
            let members = self.chat_members(&chat_id_of(thread))?;
            if let Some(agent) = members
                .iter()
                .find(|m| member_teammate(&m.id) == Some(cap.as_str()))
            {
                if let Attribution::Person { id } = billing_owner(&members, &agent.id) {
                    if roster.contains_key(&id) {
                        member = Some(id);
                    }
                }
            }
        }
        if member.is_none() {
            member = self
                .conn
                .query_row(
                    "SELECT author FROM messages WHERE thread_id=?1 AND role='user' \
                     AND author IS NOT NULL ORDER BY id LIMIT 1",
                    [thread],
                    |r| r.get::<_, String>(0),
                )
                .optional()?
                .filter(|a| roster.contains_key(a));
        }
        Ok((member.unwrap_or_else(|| person.to_string()), pilot))
    }

    /// The display name of a Pilot: its saved profile's, else the marker's, else its id.
    fn pilot_label(&self, pilot: &str) -> String {
        self.find_teammate(pilot)
            .map(|t| t.name)
            .or_else(|| {
                self.conn
                    .query_row(
                        "SELECT json_extract(body,'$.name') FROM messages WHERE kind='teammate' \
                         AND json_extract(body,'$.id')=?1 ORDER BY id LIMIT 1",
                        [pilot],
                        |r| r.get(0),
                    )
                    .optional()
                    .ok()
                    .flatten()
            })
            .unwrap_or_else(|| pilot.to_string())
    }

    /// The workspace's Metrics rows for the last `window_secs`, for a member `person` of it.
    pub fn workspace_metrics(
        &self,
        ws: &str,
        person: &str,
        window_secs: i64,
    ) -> R<WorkspaceMetrics> {
        self.require_access(&member_key(ws), person, Role::Viewer)?;
        let end = now();
        let start = end.saturating_sub(window_secs.max(0).saturating_mul(1000));
        let in_window = |at: i64| (start..=end).contains(&at);

        let mut order = vec![];
        let mut members: BTreeMap<String, MetricsRow> = BTreeMap::new();
        for m in self.workspace_members(ws)? {
            order.push(m.member_id.clone());
            members.insert(m.member_id.clone(), zero(&m.member_id, &m.name));
        }
        let roster: BTreeMap<String, String> = members
            .iter()
            .map(|(id, r)| (id.clone(), r.label.clone()))
            .collect();
        let mut pilots: BTreeMap<String, MetricsRow> = BTreeMap::new();

        let mut st = self
            .conn
            .prepare("SELECT id,IFNULL(status,''),updated_at FROM threads WHERE workspace=?1")?;
        let threads: Vec<(i64, String, i64)> = st
            .query_map([ws], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?
            .collect::<rusqlite::Result<_>>()?;
        drop(st);
        for (tid, status, updated_at) in threads {
            let (member, pilot) = self.metric_attribution(tid, &roster, person)?;
            if in_window(updated_at) {
                if let Some(r) = members.get_mut(&member) {
                    r.runs += 1;
                    r.completed += (status == "done") as i64;
                    r.failed += (status == "failed") as i64;
                }
                if let Some(cap) = &pilot {
                    let label = self.pilot_label(cap);
                    let r = pilots
                        .entry(cap.clone())
                        .or_insert_with(|| zero(cap, &label));
                    r.runs += 1;
                    r.completed += (status == "done") as i64;
                    r.failed += (status == "failed") as i64;
                }
            }
            let (spend, tokens): (i64, i64) = self.conn.query_row(
                "SELECT IFNULL(SUM(cost_micro_usd),0),IFNULL(SUM(prompt_tokens+output_tokens),0) \
                 FROM usage_events WHERE thread_id=?1 AND ts>=?2 AND ts<=?3",
                params![tid, start, end],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )?;
            let refusals: i64 = self.conn.query_row(
                "SELECT COUNT(*) FROM messages WHERE thread_id=?1 AND kind='approval_resolved' \
                 AND json_extract(body,'$.decision')='deny' AND created_at>=?2 AND created_at<=?3",
                params![tid, start, end],
                |r| r.get(0),
            )?;
            if spend > 0 || tokens > 0 || refusals > 0 {
                if let Some(r) = members.get_mut(&member) {
                    r.spend_micro_usd += spend;
                    r.tokens += tokens;
                    r.refusals += refusals;
                }
                if let Some(cap) = &pilot {
                    let label = self.pilot_label(cap);
                    let r = pilots
                        .entry(cap.clone())
                        .or_insert_with(|| zero(cap, &label));
                    r.spend_micro_usd += spend;
                    r.tokens += tokens;
                    r.refusals += refusals;
                }
            }
        }

        let mut st = self.conn.prepare(
            "SELECT h.thread_id,IFNULL(h.teammate,'') FROM held_approvals h \
             JOIN threads t ON t.id=h.thread_id WHERE h.state='pending' AND t.workspace=?1",
        )?;
        let held: Vec<(i64, String)> = st
            .query_map([ws], |r| Ok((r.get(0)?, r.get(1)?)))?
            .collect::<rusqlite::Result<_>>()?;
        drop(st);
        for (tid, mate) in held {
            let (member, marker) = self.metric_attribution(tid, &roster, person)?;
            if let Some(r) = members.get_mut(&member) {
                r.approvals_held += 1;
            }
            let pilot = if mate.is_empty() { marker } else { Some(mate) };
            if let Some(cap) = pilot {
                let label = self.pilot_label(&cap);
                pilots
                    .entry(cap.clone())
                    .or_insert_with(|| zero(&cap, &label))
                    .approvals_held += 1;
            }
        }

        let members: Vec<MetricsRow> = order
            .into_iter()
            .filter_map(|id| members.remove(&id))
            .collect();
        let totals = MetricsRow {
            id: String::new(),
            label: "Total".into(),
            spend_micro_usd: members.iter().map(|r| r.spend_micro_usd).sum(),
            tokens: members.iter().map(|r| r.tokens).sum(),
            runs: members.iter().map(|r| r.runs).sum(),
            completed: members.iter().map(|r| r.completed).sum(),
            failed: members.iter().map(|r| r.failed).sum(),
            approvals_held: members.iter().map(|r| r.approvals_held).sum(),
            refusals: members.iter().map(|r| r.refusals).sum(),
        };
        // Counted apart from the rows, so a usage event that reaches no member shows here instead of vanishing.
        let window_tokens: i64 = self.conn.query_row(
            "SELECT IFNULL(SUM(e.prompt_tokens+e.output_tokens),0) FROM usage_events e \
             JOIN threads t ON t.id=e.thread_id WHERE t.workspace=?1 AND e.ts>=?2 AND e.ts<=?3",
            params![ws, start, end],
            |r| r.get(0),
        )?;
        let unattributed_tokens = unattributed(window_tokens, &members);
        Ok(WorkspaceMetrics {
            unattributed_tokens,
            window_start: start,
            window_end: end,
            members,
            pilots: pilots.into_values().collect(),
            totals,
        })
    }

    /// One run's settled outcome, from its own records in order (`turn_outcomes`' rules applied to a
    /// `run_id` instead of a user-text turn): `done` finishes, an `error` fails, `exit` settles as
    /// finished, failed or stopped by code and termination. A failure recorded on a usage-limit
    /// message is `limit`; a run with nothing that settles it is `open`.
    fn run_outcome(&self, run_id: &str) -> R<String> {
        let mut st = self.conn.prepare(
            "SELECT m.kind,m.body FROM run_messages rm JOIN messages m \
             ON m.id=rm.msg_id AND m.thread_id=rm.thread_id WHERE rm.run_id=?1 ORDER BY m.id",
        )?;
        let rows: Vec<(String, String)> = st
            .query_map([run_id], |r| Ok((r.get(0)?, r.get(1)?)))?
            .collect::<rusqlite::Result<_>>()?;
        let mut result = "open";
        let mut limit = false;
        for (kind, body) in &rows {
            match kind.as_str() {
                "done" if result == "open" => result = "finished",
                "error" if result == "open" => {
                    result = "failed";
                    limit = crate::json_from_str::<serde_json::Value>(body)
                        .ok()
                        .and_then(|v| v["message"].as_str().map(String::from))
                        .is_some_and(|m| crate::failover::is_limit_message(&m));
                }
                "exit" => {
                    if let Ok(AgentEvent::Exit {
                        code, termination, ..
                    }) = crate::json_from_str(body)
                    {
                        result = match (code, termination) {
                            (_, Some(crate::event::ExitTermination::Stopped)) => "stopped",
                            (None, Some(crate::event::ExitTermination::Unexpected)) => "failed",
                            (None, None) => "stopped", // the historical read of untagged rows
                            (Some(0), _) if result != "failed" => "finished",
                            (Some(0), _) | (Some(_), _) => "failed",
                        };
                    }
                }
                _ => {}
            }
        }
        Ok(if result == "failed" && limit {
            "limit".into()
        } else {
            result.into()
        })
    }

    /// The workspace's contract metrics (docs/BENCH.md "Product metrics for teams") over the last
    /// `window_secs`, for a member `person` of it: cost per run, completion and time to first event,
    /// over settled runs only. The same visibility rule as `Store::workspace_metrics`.
    pub fn workspace_contract_metrics(
        &self,
        ws: &str,
        person: &str,
        window_secs: i64,
    ) -> R<ContractMetrics> {
        self.require_access(&member_key(ws), person, Role::Viewer)?;
        let end = now();
        let start = end.saturating_sub(window_secs.max(0).saturating_mul(1000));

        // One row per run on the workspace's own threads: its first and last record (the run's
        // span), its first user record and its first assistant-side record (text, step, thinking).
        let mut st = self.conn.prepare(
            "SELECT rm.run_id,rm.thread_id,MIN(m.created_at),MAX(m.created_at),\
             MIN(CASE WHEN m.role='user' THEN m.created_at END),\
             MIN(CASE WHEN m.role='agent' AND m.kind IN ('text','step','thinking') THEN m.created_at END) \
             FROM run_messages rm JOIN messages m ON m.id=rm.msg_id AND m.thread_id=rm.thread_id \
             JOIN threads t ON t.id=rm.thread_id \
             WHERE t.workspace=?1 AND t.parent_id IS NULL \
             GROUP BY rm.run_id HAVING MIN(m.created_at)>=?2 AND MIN(m.created_at)<=?3",
        )?;
        let runs: Vec<RunRow> = st
            .query_map(params![ws, start, end], |r| {
                Ok(RunRow {
                    run_id: r.get(0)?,
                    thread_id: r.get(1)?,
                    first: r.get(2)?,
                    last: r.get(3)?,
                    first_user: r.get(4)?,
                    first_agent: r.get(5)?,
                })
            })?
            .collect::<rusqlite::Result<_>>()?;
        drop(st);

        let mut costs: Vec<i64> = vec![];
        let mut unpriced_runs = 0i64;
        let (mut cache_read, mut prompt_tokens) = (0i64, 0i64);
        let (mut finished, mut n) = (0i64, 0i64);
        let mut deltas: Vec<i64> = vec![];
        for run in runs {
            match self.run_outcome(&run.run_id)?.as_str() {
                "open" => continue,
                "finished" => {
                    finished += 1;
                    n += 1;
                }
                "failed" | "limit" => n += 1,
                _ => {}
            }
            // The run's own usage events, plus its sub-agents': usage recorded on a descendant
            // thread inside the run's span. Priced only when every event has a reported cost.
            let (events, priced, sum, cached, prompt): (i64, i64, Option<i64>, i64, i64) = self.conn.query_row(
                "WITH RECURSIVE d(id) AS (SELECT ?4 UNION ALL \
                 SELECT t.id FROM threads t JOIN d ON t.parent_id=d.id) \
                 SELECT COUNT(e.id),COUNT(e.cost_micro_usd),SUM(e.cost_micro_usd),\
                 IFNULL(SUM(e.cache_read_tokens),0),IFNULL(SUM(e.prompt_tokens),0) FROM usage_events e \
                 WHERE e.run_id=?1 OR (e.thread_id IN (SELECT id FROM d WHERE id<>?4) \
                 AND e.ts>=?2 AND e.ts<=?3)",
                params![run.run_id, run.first, run.last, run.thread_id],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?)),
            )?;
            (cache_read, prompt_tokens) = (cache_read + cached, prompt_tokens + prompt);
            if events > 0 && events == priced {
                costs.push(sum.unwrap_or(0));
            } else {
                unpriced_runs += 1;
            }
            if let (Some(u), Some(a)) = (run.first_user, run.first_agent) {
                deltas.push(a - u);
            }
        }

        fn rank<T: Copy>(sorted: &[T], p: f64) -> Option<T> {
            if sorted.is_empty() {
                return None;
            }
            let r = ((p * sorted.len() as f64).ceil() as usize).clamp(1, sorted.len());
            Some(sorted[r - 1])
        }
        costs.sort_unstable();
        deltas.sort_unstable();
        let total = costs.iter().sum::<i64>() as f64 / 1_000_000.0;
        Ok(ContractMetrics {
            cost_per_run: CostPerRun {
                median: rank(&costs, 0.5).map(|c| c as f64 / 1_000_000.0),
                p90: rank(&costs, 0.9).map(|c| c as f64 / 1_000_000.0),
                total,
                unpriced_runs,
                cache_hit: (prompt_tokens > 0).then(|| cache_read as f64 / prompt_tokens as f64),
            },
            completion: Completion {
                rate: (n >= 5).then_some(finished as f64 / n as f64),
                n,
            },
            first_event_ms: FirstEventMs {
                median: rank(&deltas, 0.5),
                p90: rank(&deltas, 0.9),
            },
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::group::{AgentOrigin, ChatMember};
    use crate::groupchat::{chat_id_of, mate_member_id};
    use crate::teammates::{marker, Teammate};
    use crate::workspaces::LinkKind;
    use rusqlite::params;
    use serde_json::{json, Value};

    /// The window the tests read: one hour.
    const WINDOW: i64 = 3600;

    fn mate(id: &str, name: &str, agent: &str) -> Teammate {
        serde_json::from_value(json!({"id": id, "name": name, "agent": agent})).unwrap()
    }

    /// A workspace with Ana (owner) and Ben (member), and the linked project /p every fixture thread
    /// names so the `threads_workspace` trigger places them in it.
    fn team() -> (Store, String) {
        let s = Store::memory_db().unwrap();
        let ws = s.create_workspace("Team", "ana").unwrap().id;
        let net = crate::members::Loopback::default();
        let inv = s
            .workspace_invite(&net, &ws, "ana", "ben", Role::Member)
            .unwrap();
        s.accept_invite(&net, &inv.code, "ben", "Ben", &[]).unwrap();
        s.workspace_link(&ws, "ana", LinkKind::Project, "/p")
            .unwrap();
        (s, ws)
    }

    fn thread(s: &Store, title: &str) -> i64 {
        s.create_thread_as(title, "claude", None, "chat", Some("/p"))
            .unwrap()
    }

    /// A run of Pilot `mate` in the workspace, billed to `owner` (`billing_owner` over the chat's
    /// members: the agent was added by that member).
    fn piloted(s: &Store, owner: (&str, &str), mate: &Teammate) -> i64 {
        s.put_teammate(mate).unwrap();
        let t = thread(s, "work");
        s.add_thread_person(t, owner.0, owner.1).unwrap();
        s.add_chat_member(
            &chat_id_of(t),
            &ChatMember::agent(
                &mate_member_id(&mate.id),
                &mate.name,
                &mate.agent,
                AgentOrigin::AddedBy { by: owner.0.into() },
            ),
        )
        .unwrap();
        s.add_message(t, "agent", "teammate", &marker(mate))
            .unwrap();
        t
    }

    fn deny(s: &Store, t: i64) {
        s.add_message(
            t,
            "agent",
            "approval_resolved",
            &json!({"type": "approval_resolved", "id": "a", "decision": "deny"}).to_string(),
        )
        .unwrap();
    }

    /// Spend is read from `usage_events` (per event, windowed by its `ts`), not the cumulative
    /// `thread_spend` row: the fixtures plant usage events, the read sums them.
    fn spend_at(s: &Store, t: i64, micros: Option<i64>, at: i64) {
        s.conn
            .execute(
                "INSERT INTO usage_events(run_id,thread_id,ts,cost_micro_usd) VALUES(NULL,?1,?2,?3)",
                params![t, at, micros],
            )
            .unwrap();
    }
    fn spend(s: &Store, t: i64, micros: i64) {
        spend_at(s, t, Some(micros), now());
    }

    /// T1: Rex's run billed to Ana, done, 500 micros, 2 refusals, 1 held question.
    /// T2: Zed's run billed to Ben, failed, 300 micros, 1 refusal.
    /// T3: Ana's own run (no Pilot, her prompt), done, 200 micros and an unpriced usage event
    ///     (which must not change the priced sum).
    /// T4: Rex's older run billed to Ana, done, 999 micros, 5 refusals, 1 held question —
    ///     every timestamp outside the window but the held question still open.
    /// T5: a run in no workspace (Personal): done, 777 micros — never counted.
    fn fixture() -> (Store, String) {
        let (s, ws) = team();
        let rex = mate("rex", "Rex", "claude");
        let zed = mate("zed", "Zed", "codex");

        let t1 = piloted(&s, ("ana", "Ana"), &rex);
        s.set_status(t1, "done").unwrap();
        spend(&s, t1, 500);
        deny(&s, t1);
        deny(&s, t1);
        s.put_held(
            "h1",
            "r1",
            Some(t1),
            "rex",
            "Bash",
            "Deploy?",
            &Value::Null,
            i64::MAX,
        )
        .unwrap();

        let t2 = piloted(&s, ("ben", "Ben"), &zed);
        s.set_status(t2, "failed").unwrap();
        spend(&s, t2, 300);
        deny(&s, t2);

        let t3 = thread(&s, "ana solo");
        s.add_message_by(t3, "user", "text", "do it", Some("ana"))
            .unwrap();
        s.set_status(t3, "done").unwrap();
        spend(&s, t3, 200);
        spend(&s, t3, 0);
        s.conn
            .execute(
                "UPDATE usage_events SET cost_micro_usd=NULL WHERE thread_id=?1 AND cost_micro_usd=0",
                [t3],
            )
            .unwrap();

        let t4 = piloted(&s, ("ana", "Ana"), &rex);
        s.set_status(t4, "done").unwrap();
        spend(&s, t4, 999);
        for _ in 0..5 {
            deny(&s, t4);
        }
        s.put_held(
            "h4",
            "r4",
            Some(t4),
            "rex",
            "Bash",
            "Push?",
            &Value::Null,
            i64::MAX,
        )
        .unwrap();
        let old = now() - 2 * WINDOW * 1000;
        s.conn
            .execute(
                "UPDATE threads SET updated_at=?2 WHERE id=?1",
                params![t4, old],
            )
            .unwrap();
        s.conn
            .execute(
                "UPDATE usage_events SET ts=?2 WHERE thread_id=?1",
                params![t4, old],
            )
            .unwrap();
        s.conn
            .execute(
                "UPDATE messages SET created_at=?2 WHERE thread_id=?1",
                params![t4, old],
            )
            .unwrap();

        let t5 = s.create_thread("personal run", "claude", None).unwrap();
        s.set_status(t5, "done").unwrap();
        spend(&s, t5, 777);
        (s, ws)
    }

    fn row<'a>(rows: &'a [MetricsRow], id: &str) -> &'a MetricsRow {
        rows.iter().find(|r| r.id == id).unwrap_or_else(|| {
            panic!(
                "no row {id} in {:?}",
                rows.iter().map(|r| r.id.as_str()).collect::<Vec<_>>()
            )
        })
    }

    fn numbers(r: &MetricsRow) -> (i64, i64, i64, i64, i64, i64) {
        (
            r.spend_micro_usd,
            r.runs,
            r.completed,
            r.failed,
            r.approvals_held,
            r.refusals,
        )
    }

    #[test]
    fn spend_sums_per_member_and_per_pilot() {
        let (s, ws) = fixture();
        let m = s.workspace_metrics(&ws, "ana", WINDOW).unwrap();
        assert_eq!(row(&m.members, "ana").spend_micro_usd, 700);
        assert_eq!(row(&m.members, "ben").spend_micro_usd, 300);
        assert_eq!(row(&m.pilots, "rex").spend_micro_usd, 500);
        assert_eq!(row(&m.pilots, "zed").spend_micro_usd, 300);
        assert_eq!(m.totals.spend_micro_usd, 1000);
    }

    #[test]
    fn completion_counts_done_and_failed_runs() {
        let (s, ws) = fixture();
        let m = s.workspace_metrics(&ws, "ana", WINDOW).unwrap();
        assert_eq!(
            (
                row(&m.members, "ana").runs,
                row(&m.members, "ana").completed,
                row(&m.members, "ana").failed
            ),
            (2, 2, 0)
        );
        assert_eq!(
            (
                row(&m.members, "ben").runs,
                row(&m.members, "ben").completed,
                row(&m.members, "ben").failed
            ),
            (1, 0, 1)
        );
        let rex = row(&m.pilots, "rex");
        assert_eq!((rex.runs, rex.completed, rex.failed), (1, 1, 0));
        let zed = row(&m.pilots, "zed");
        assert_eq!((zed.runs, zed.completed, zed.failed), (1, 0, 1));
        assert_eq!(
            (m.totals.runs, m.totals.completed, m.totals.failed),
            (3, 2, 1)
        );
    }

    /// A run the person stopped is a run with its spend and tokens counted, but neither completed nor failed (lane K2:
    /// it is stored `stopped`, no longer `done`).
    #[test]
    fn a_stopped_run_counts_its_spend_but_not_as_completed() {
        let (s, ws) = fixture();
        let before = s.workspace_metrics(&ws, "ana", WINDOW).unwrap();
        let solo = s
            .threads()
            .unwrap()
            .into_iter()
            .find(|t| t.title == "ana solo")
            .unwrap()
            .id;
        s.set_status(solo, "stopped").unwrap();
        let m = s.workspace_metrics(&ws, "ana", WINDOW).unwrap();
        let (was, ana) = (row(&before.members, "ana"), row(&m.members, "ana"));
        assert_eq!((ana.runs, ana.completed, ana.failed), (2, 1, 0));
        assert_eq!(
            (ana.spend_micro_usd, ana.tokens),
            (was.spend_micro_usd, was.tokens)
        );
    }

    #[test]
    fn approvals_held_and_refusals_are_counted() {
        let (s, ws) = fixture();
        let m = s.workspace_metrics(&ws, "ana", WINDOW).unwrap();
        // T1's held question bills to Ana/Rex; T4's is still open though its run left the window.
        assert_eq!(row(&m.members, "ana").approvals_held, 2);
        assert_eq!(row(&m.pilots, "rex").approvals_held, 2);
        assert_eq!(row(&m.members, "ana").refusals, 2);
        assert_eq!(row(&m.members, "ben").refusals, 1);
        assert_eq!(row(&m.pilots, "rex").refusals, 2);
        assert_eq!(row(&m.pilots, "zed").refusals, 1);
        s.settle_live_held("h1", crate::teammates::HeldState::Allowed)
            .unwrap();
        let m = s.workspace_metrics(&ws, "ana", WINDOW).unwrap();
        assert_eq!(row(&m.pilots, "rex").approvals_held, 1);
    }

    #[test]
    fn runs_outside_the_window_are_excluded() {
        let (s, ws) = fixture();
        let m = s.workspace_metrics(&ws, "ana", WINDOW).unwrap();
        // T4's run, spend and refusals are all before the window; only its still-open question stays.
        assert_eq!(row(&m.members, "ana").runs, 2);
        assert_eq!(row(&m.members, "ana").spend_micro_usd, 700);
        assert_eq!(row(&m.members, "ana").refusals, 2);
        assert_eq!(row(&m.pilots, "rex").runs, 1);
        // T5 sits in Personal, not in this workspace at all.
        assert!(m.totals.runs == 3 && m.totals.spend_micro_usd == 1000);
    }

    #[test]
    fn an_empty_store_is_all_zero() {
        let (s, ws) = team();
        let m = s.workspace_metrics(&ws, "ana", WINDOW).unwrap();
        assert_eq!(m.members.len(), 2);
        for r in m.members.iter().chain(std::iter::once(&m.totals)) {
            assert_eq!(numbers(r), (0, 0, 0, 0, 0, 0), "{r:?}");
        }
        assert!(m.pilots.is_empty());
        assert!(m.window_end - m.window_start == WINDOW * 1000);
        assert!(s.workspace_metrics(&ws, "stranger", WINDOW).is_err());
    }

    #[test]
    fn totals_equal_the_sum_of_rows() {
        let (s, ws) = fixture();
        let m = s.workspace_metrics(&ws, "ana", WINDOW).unwrap();
        let sum = |f: fn(&MetricsRow) -> i64| m.members.iter().map(f).sum::<i64>();
        let t = &m.totals;
        assert_eq!(
            numbers(t),
            (
                sum(|r| r.spend_micro_usd),
                sum(|r| r.runs),
                sum(|r| r.completed),
                sum(|r| r.failed),
                sum(|r| r.approvals_held),
                sum(|r| r.refusals),
            )
        );
    }

    // The BENCH.md "Product metrics for teams" contract (m2): one run is one `run_id` of
    // `run_messages`, windowed by its first record; a sub-agent's run rolls up into its parent.
    const USD: i64 = 1_000_000; // one US dollar in micro-USD

    /// One stored run record under `run_id`, stamped at `at` (epoch ms).
    fn rec(s: &Store, run: &str, t: i64, role: &str, kind: &str, body: &str, at: i64) {
        let id = s.add_run_message(run, t, role, kind, body).unwrap();
        s.conn
            .execute(
                "UPDATE messages SET created_at=?2 WHERE id=?1",
                params![id, at],
            )
            .unwrap();
    }

    /// A usage event of `run` on `t`, priced `micros` (`None`: unpriced), at `at`.
    fn usage(s: &Store, run: &str, t: i64, micros: Option<i64>, at: i64) {
        s.conn
            .execute(
                "INSERT INTO usage_events(run_id,thread_id,ts,cost_micro_usd) VALUES(?1,?2,?3,?4)",
                params![run, t, at, micros],
            )
            .unwrap();
    }

    /// A settled finished run on `t`: prompt at `at`, reply 40 ms later, done and a clean exit.
    fn finished_run(s: &Store, t: i64, run: &str, at: i64) {
        rec(s, run, t, "user", "text", "do it", at);
        rec(
            s,
            run,
            t,
            "agent",
            "text",
            r#"{"type":"text","delta":"ok"}"#,
            at + 40,
        );
        rec(
            s,
            run,
            t,
            "agent",
            "done",
            r#"{"type":"done","summary":"ok"}"#,
            at + 60,
        );
        rec(
            s,
            run,
            t,
            "agent",
            "exit",
            r#"{"type":"exit","code":0,"duration_ms":1,"stderr_tail":""}"#,
            at + 70,
        );
    }

    /// `n` finished runs priced `cost` micros each on fresh threads, `step` ms apart from `at`.
    fn finished_priced(s: &Store, n: usize, at: i64, step: i64, cost: i64) {
        for i in 0..n {
            let t = thread(s, "work");
            let run = format!("r{i}");
            finished_run(s, t, &run, at + i as i64 * step);
            usage(s, &run, t, Some(cost), at + i as i64 * step + 50);
        }
    }

    #[test]
    fn an_open_run_is_not_counted() {
        let (s, ws) = team();
        finished_priced(&s, 5, now() - 500, 10, USD);
        // Still open at the window's end: a prompt and a reply, nothing that settles it.
        let t = thread(&s, "work");
        rec(&s, "open-run", t, "user", "text", "go", now() - 60);
        rec(&s, "open-run", t, "agent", "text", "{}", now() - 20);
        usage(&s, "open-run", t, Some(9 * USD), now() - 10);
        let m = s.workspace_contract_metrics(&ws, "ana", WINDOW).unwrap();
        assert_eq!(m.cost_per_run.total, 5.0);
        assert_eq!(m.cost_per_run.unpriced_runs, 0);
        assert_eq!((m.completion.n, m.completion.rate), (5, Some(1.0)));
        assert_eq!(m.first_event_ms.median, Some(40));
    }

    #[test]
    fn a_stopped_run_is_excluded_from_completion() {
        let (s, ws) = team();
        finished_priced(&s, 5, now() - 500, 10, USD);
        // The person pressed stop: settled as `stopped`, so it stays in cost and first event but
        // out of both sides of the completion rate.
        let t0 = now();
        let t = thread(&s, "work");
        rec(&s, "stopped-run", t, "user", "text", "go", t0 - 60);
        rec(&s, "stopped-run", t, "agent", "text", "{}", t0 - 60 + 500);
        rec(
            &s,
            "stopped-run",
            t,
            "agent",
            "exit",
            r#"{"type":"exit","code":0,"duration_ms":1,"stderr_tail":"","termination":"stopped"}"#,
            t0 - 40,
        );
        usage(&s, "stopped-run", t, Some(USD), t0 - 50);
        let m = s.workspace_contract_metrics(&ws, "ana", WINDOW).unwrap();
        assert_eq!((m.completion.n, m.completion.rate), (5, Some(1.0)));
        assert_eq!(m.cost_per_run.total, 6.0);
        // [40,40,40,40,40,500]: p90 picks the stopped run's slower first event.
        assert_eq!(m.first_event_ms.p90, Some(500));
    }

    #[test]
    fn an_old_thread_with_a_new_turn_counts_only_its_new_run() {
        let (s, ws) = team();
        finished_priced(&s, 4, now() - 500, 10, USD);
        let t = thread(&s, "work");
        let old = now() - 3 * WINDOW * 1000;
        finished_run(&s, t, "run-old", old);
        usage(&s, "run-old", t, Some(99 * USD), old + 50);
        finished_run(&s, t, "run-new", now() - 100);
        usage(&s, "run-new", t, Some(USD), now() - 50);
        let m = s.workspace_contract_metrics(&ws, "ana", WINDOW).unwrap();
        // The old run's records and spend stay before the window: only the five new runs count.
        assert_eq!((m.completion.n, m.completion.rate), (5, Some(1.0)));
        assert_eq!(m.cost_per_run.total, 5.0);
        assert_eq!(m.first_event_ms.median, Some(40));
    }

    #[test]
    fn an_unpriced_run_is_excluded_from_median_and_counted() {
        let (s, ws) = team();
        finished_priced(&s, 5, now() - 500, 10, USD);
        // Settled, but its model reported no price: not $0, just unpriced.
        let t = thread(&s, "work");
        finished_run(&s, t, "unpriced-run", now() - 60);
        usage(&s, "unpriced-run", t, None, now() - 50);
        let m = s.workspace_contract_metrics(&ws, "ana", WINDOW).unwrap();
        assert_eq!(m.cost_per_run.median, Some(1.0));
        assert_eq!(m.cost_per_run.p90, Some(1.0));
        assert_eq!(m.cost_per_run.total, 5.0);
        assert_eq!(m.cost_per_run.unpriced_runs, 1);
        // It is still a settled run: completion counts it.
        assert_eq!((m.completion.n, m.completion.rate), (6, Some(1.0)));
    }

    #[test]
    fn spend_in_a_window_ignores_cost_from_before_it() {
        let (s, ws) = team();
        let t = thread(&s, "work");
        s.add_message_by(t, "user", "text", "do it", Some("ana"))
            .unwrap();
        // The cumulative number a thread carries must not leak into the window: the event before
        // the window stays out, the one inside is counted.
        usage(&s, "run-t", t, Some(5_000_000), now() - 2 * WINDOW * 1000);
        usage(&s, "run-t", t, Some(700), now());
        let m = s.workspace_metrics(&ws, "ana", WINDOW).unwrap();
        assert_eq!(row(&m.members, "ana").spend_micro_usd, 700);
    }

    #[test]
    fn completion_is_none_under_five_runs() {
        let (s, ws) = team();
        finished_priced(&s, 4, now() - 500, 10, USD);
        let m = s.workspace_contract_metrics(&ws, "ana", WINDOW).unwrap();
        assert_eq!((m.completion.n, m.completion.rate), (4, None));
    }

    #[test]
    fn first_event_excludes_runs_without_an_assistant_record() {
        let (s, ws) = team();
        // Five finished runs whose first events are 10..50 ms.
        let t0 = now();
        for (i, gap) in [10i64, 20, 30, 40, 50].iter().enumerate() {
            let t = thread(&s, "work");
            let run = format!("r{i}");
            rec(&s, &run, t, "user", "text", "go", t0 - 500);
            rec(&s, &run, t, "agent", "text", "{}", t0 - 500 + gap);
            rec(
                &s,
                &run,
                t,
                "agent",
                "exit",
                r#"{"type":"exit","code":0,"duration_ms":1,"stderr_tail":""}"#,
                t0 - 400,
            );
            usage(&s, &run, t, Some(USD), t0 - 450);
        }
        // A failed run with no assistant-side record (only its exit): it counts in completion but
        // has no first-event value at all.
        let t = thread(&s, "work");
        rec(&s, "no-reply", t, "user", "text", "go", now() - 300);
        rec(
            &s,
            "no-reply",
            t,
            "agent",
            "exit",
            r#"{"type":"exit","code":1,"duration_ms":1,"stderr_tail":""}"#,
            now() - 200,
        );
        usage(&s, "no-reply", t, Some(USD), now() - 250);
        let m = s.workspace_contract_metrics(&ws, "ana", WINDOW).unwrap();
        assert_eq!(m.first_event_ms.median, Some(30));
        assert_eq!(m.first_event_ms.p90, Some(50));
        assert_eq!(m.completion.n, 6);
        assert!((m.completion.rate.unwrap() - 5.0 / 6.0).abs() < 1e-9);
    }

    #[test]
    fn sub_agent_runs_roll_up_to_the_parent() {
        let (s, ws) = team();
        finished_priced(&s, 4, now() - 500, 10, USD);
        let p = thread(&s, "parent");
        finished_run(&s, p, "parent-run", now() - 100);
        usage(&s, "parent-run", p, Some(USD), now() - 50);
        // A delegated child run: its records sit on its own thread under the parent, its usage
        // event inside the parent run's span rolls up into the parent's cost, and it is not a run.
        let c = s
            .create_thread_as("child", "claude", Some(p), "chat", Some("/p"))
            .unwrap();
        rec(&s, "child-run", c, "user", "text", "sub", now() - 90);
        rec(
            &s,
            "child-run",
            c,
            "agent",
            "exit",
            r#"{"type":"exit","code":0,"duration_ms":1,"stderr_tail":""}"#,
            now() - 80,
        );
        usage(&s, "child-run", c, Some(USD / 2), now() - 85);
        let m = s.workspace_contract_metrics(&ws, "ana", WINDOW).unwrap();
        // Six run records exist but the child is not one: five parent-side runs.
        assert_eq!(m.completion.n, 5);
        // Priced costs [1,1,1,1,1.5]: the child's $0.50 is inside the parent's run.
        assert_eq!(m.cost_per_run.p90, Some(1.5));
        assert_eq!(m.cost_per_run.total, 5.5);
    }

    #[test]
    fn median_and_p90_by_hand() {
        let (s, ws) = team();
        // Ten finished runs costing $1..$10: nearest rank picks the 5th and 9th of the sorted list.
        for i in 1..=10i64 {
            let t = thread(&s, "work");
            let run = format!("r{i}");
            finished_run(&s, t, &run, now() - 1000 + i * 10);
            usage(&s, &run, t, Some(i * USD), now() - 1000 + i * 10 + 5);
        }
        let m = s.workspace_contract_metrics(&ws, "ana", WINDOW).unwrap();
        assert_eq!(m.cost_per_run.median, Some(5.0));
        assert_eq!(m.cost_per_run.p90, Some(9.0));
        assert_eq!(m.cost_per_run.total, 55.0);
        assert_eq!(m.cost_per_run.unpriced_runs, 0);
        assert_eq!((m.completion.n, m.completion.rate), (10, Some(1.0)));
    }

    /// A settled run that hit its plan's usage limit reads `limit`: inside the completion
    /// denominator, not a `finished` and not a plain `failed`.
    #[test]
    fn a_limit_run_counts_in_the_denominator() {
        let (s, ws) = team();
        finished_priced(&s, 4, now() - 500, 10, USD);
        let t = thread(&s, "work");
        rec(&s, "limited", t, "user", "text", "go", now() - 60);
        rec(
            &s,
            "limited",
            t,
            "agent",
            "error",
            r#"{"type":"error","message":"You've hit your usage limit"}"#,
            now() - 55,
        );
        rec(
            &s,
            "limited",
            t,
            "agent",
            "exit",
            r#"{"type":"exit","code":0,"duration_ms":1,"stderr_tail":""}"#,
            now() - 50,
        );
        let m = s.workspace_contract_metrics(&ws, "ana", WINDOW).unwrap();
        assert_eq!((m.completion.n, m.completion.rate), (5, Some(0.8)));
    }

    /// A `record_run_event_id` usage event is the run's usage event: run-linked, timestamped, its
    /// provider-reported cost (or unpriced `None`, never $0).
    #[test]
    fn a_usage_event_is_stored_with_its_run() {
        let (s, _ws) = team();
        let t = thread(&s, "work");
        s.record_run_event_id(
            "r1",
            t,
            "claude",
            "d1",
            &crate::AgentEvent::Usage {
                input_tokens: 10,
                output_tokens: 5,
                cache_read_tokens: 1,
                cache_creation_tokens: 2,
                reasoning_tokens: 0,
                context_tokens: 0,
                context_window: 0,
                calls: Default::default(),
                cost_micro_usd: Some(42),
            },
        )
        .unwrap();
        s.record_run_event_id(
            "r1",
            t,
            "claude",
            "d1",
            &crate::AgentEvent::Usage {
                input_tokens: 1,
                output_tokens: 1,
                cache_read_tokens: 0,
                cache_creation_tokens: 0,
                reasoning_tokens: 0,
                context_tokens: 0,
                context_window: 0,
                calls: Default::default(),
                cost_micro_usd: None,
            },
        )
        .unwrap();
        let costs: Vec<Option<i64>> = s
            .conn
            .prepare("SELECT cost_micro_usd FROM usage_events WHERE run_id='r1' ORDER BY id")
            .unwrap()
            .query_map([], |r| r.get(0))
            .unwrap()
            .collect::<rusqlite::Result<_>>()
            .unwrap();
        assert_eq!(costs, [Some(42), None]);
    }

    /// The contract over an empty workspace: every stat null, the counts zero, outsiders refused.
    #[test]
    fn an_empty_workspace_reports_nulls() {
        let (s, ws) = team();
        let m = s.workspace_contract_metrics(&ws, "ana", WINDOW).unwrap();
        assert_eq!(
            m.cost_per_run,
            CostPerRun {
                median: None,
                p90: None,
                total: 0.0,
                unpriced_runs: 0,
                cache_hit: None
            }
        );
        assert_eq!(m.completion, Completion { rate: None, n: 0 });
        assert_eq!(
            m.first_event_ms,
            FirstEventMs {
                median: None,
                p90: None
            }
        );
        assert!(s
            .workspace_contract_metrics(&ws, "stranger", WINDOW)
            .is_err());
    }

    /// System design slice 12: every token of the window is held by a member row, priced or not, with a Pilot's run
    /// also on its Pilot's row; nothing is left over; and the settled runs report their cache hit rate. Usage is
    /// recorded the way a run records it (`record_run_event_id`), so the stored tokens are the provider's own.
    #[test]
    fn every_unit_of_usage_is_attributed_to_a_member_or_a_pilot() {
        let (s, ws) = team();
        let used = |run: &str, t: i64, fresh: u64, cached: u64, out: u64, cost: Option<u64>| {
            let ev = crate::AgentEvent::Usage {
                input_tokens: fresh,
                output_tokens: out,
                cache_read_tokens: cached,
                cache_creation_tokens: 0,
                reasoning_tokens: 0,
                context_tokens: 0,
                context_window: 0,
                calls: Default::default(),
                cost_micro_usd: cost,
            };
            s.record_run_event_id(run, t, "claude", "d1", &ev).unwrap();
        };
        let rex = mate("rex", "Rex", "claude");
        let zed = mate("zed", "Zed", "codex");
        let t1 = piloted(&s, ("ana", "Ana"), &rex);
        let t2 = piloted(&s, ("ben", "Ben"), &zed);
        let t3 = thread(&s, "ana solo");
        s.add_message_by(t3, "user", "text", "do it", Some("ana"))
            .unwrap();
        let at = now() - 1000;
        for (t, run) in [(t1, "r1"), (t2, "r2"), (t3, "r3")] {
            finished_run(&s, t, run, at);
        }
        used("r1", t1, 100, 300, 50, Some(500)); // 450 tokens, Rex's, billed to Ana
        used("r2", t2, 40, 0, 10, Some(300)); // 50, Zed's, billed to Ben
        used("r3", t3, 70, 10, 20, None); // 100, Ana's own, unpriced: still hers
        used("r3", t3, 0, 0, 0, Some(5)); // a priced event with no tokens

        let m = s.workspace_metrics(&ws, "ana", WINDOW).unwrap();
        let tok = |rows: &[MetricsRow], id: &str| row(rows, id).tokens;
        assert_eq!((tok(&m.members, "ana"), tok(&m.members, "ben")), (550, 50));
        assert_eq!((tok(&m.pilots, "rex"), tok(&m.pilots, "zed")), (450, 50));
        assert_eq!((m.totals.tokens, m.unattributed_tokens), (600, 0));
        assert_eq!(m.totals.spend_micro_usd, 805);

        let c = s.workspace_contract_metrics(&ws, "ana", WINDOW).unwrap();
        // 310 cached of 520 prompt tokens (fresh plus cached) over the three settled runs.
        assert_eq!(c.cost_per_run.cache_hit, Some(310.0 / 520.0));
        assert_eq!(c.cost_per_run.unpriced_runs, 1);
    }

    /// The unattributed count is not vacuous: a window with 50 tokens no member row holds counts 50, and none when
    /// the rows hold them all.
    #[test]
    fn the_unattributed_count_counts_a_planted_gap() {
        let mut ana = zero("ana", "Ana");
        ana.tokens = 550;
        let mut ben = zero("ben", "Ben");
        ben.tokens = 50;
        assert_eq!(unattributed(650, &[ana.clone(), ben.clone()]), 50);
        assert_eq!(unattributed(600, &[ana, ben]), 0);
        assert_eq!(unattributed(0, &[]), 0);
    }
}
