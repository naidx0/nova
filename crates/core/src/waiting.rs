//! The one count of what waits for the person: chats asking a question, factory tickets sent to
//! them, automations whose latest run failed, and routine approvals held past two minutes. Counts only: the Home strip, the
//! sidebar and the away-from-the-window toast all read this one query, so none of them can disagree.
use crate::chatapi::ApiError;
use crate::factory::{NeedAction, NeedKind, PERSON, STUCK_AFTER_MS};
use crate::store::{now, Store};
use crate::tickets::{Status, Step};
use rusqlite::{params, OptionalExtension};
use serde::Serialize;
use serde_json::{json, Value};
use std::collections::HashMap;

/// A held approval counts once it has waited this long; a quicker answer is still in the person's hands in the window.
pub const HELD_AFTER_MS: i64 = 2 * 60 * 1000;
/// A failed automation run stops counting this long after it ended, so an automation nobody opens again does not nag forever.
pub const FINDING_WINDOW_MS: i64 = 7 * 24 * 60 * 60 * 1000;

/// The rows behind each count, shared by the count and the list so the two cannot disagree. `?1` is the held cut-off for
/// chats and approvals, and the oldest end time for findings.
const CHATS: &str = "FROM threads WHERE status='waiting' AND archived=0 AND kind<>'automation' AND id NOT IN \
     (SELECT thread_id FROM held_approvals WHERE state='pending' AND asked_at<=?1 AND thread_id IS NOT NULL)";
const HELD: &str = "FROM held_approvals WHERE state='pending' AND asked_at<=?1";
const FINDINGS: &str = "FROM automation_runs r WHERE r.status='failed' AND r.ended_at>=?1 \
     AND r.id=(SELECT max(x.id) FROM automation_runs x WHERE x.project=r.project AND x.automation_id=r.automation_id \
               AND x.status IN ('completed','failed','stopped')) \
     AND EXISTS(SELECT 1 FROM control_items c WHERE c.project=r.project AND c.id=r.automation_id AND c.kind='automation')";
/// A finished or stopped side thread that still has its worktree: its work was neither merged nor discarded.
const MERGES: &str = "FROM threads WHERE status IN ('done','stopped') AND worktree<>''";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize)]
pub struct Waiting {
    /// Chats waiting on an answer, except those whose routine question is already counted under `approvals`.
    pub chats: usize,
    pub tickets: usize,
    pub findings: usize,
    pub approvals: usize,
    /// Finished side threads whose worktree waits to be merged.
    pub merges: usize,
    pub total: usize,
}

impl Waiting {
    /// The same count with the factory's needs-you tickets set (the factory may live in another store).
    pub fn with_tickets(mut self, tickets: usize) -> Self {
        self.tickets = tickets;
        self.total = self.chats + self.tickets + self.findings + self.approvals + self.merges;
        self
    }
}

impl Store {
    /// Everything that waits, factory tickets included, from this one store.
    pub fn waiting(&self, now_ms: i64) -> Result<Waiting, String> {
        let tickets = self
            .factory_view(now_ms, STUCK_AFTER_MS)
            .map_err(|e| e.to_string())?
            .needs
            .len();
        Ok(self.waiting_local(now_ms)?.with_tickets(tickets))
    }

    /// Everything but the factory tickets, which a separate factory store holds ([`Waiting::with_tickets`]).
    pub fn waiting_local(&self, now_ms: i64) -> Result<Waiting, String> {
        let one = |rows: &str, p: &[&dyn rusqlite::ToSql]| -> Result<usize, String> {
            self.conn
                .query_row(&format!("SELECT count(*) {rows}"), p, |r| {
                    r.get::<_, i64>(0)
                })
                .map(|n| n as usize)
                .map_err(|e| e.to_string())
        };
        let held_before = now_ms - HELD_AFTER_MS;
        Ok(Waiting {
            chats: one(CHATS, params![held_before])?,
            findings: one(FINDINGS, params![now_ms - FINDING_WINDOW_MS])?,
            approvals: one(HELD, params![held_before])?,
            merges: one(MERGES, params![])?,
            ..Waiting::default()
        }
        .with_tickets(0))
    }

    /// [`Store::waiting`] at the clock.
    pub fn waiting_now(&self) -> Result<Waiting, String> {
        self.waiting(now())
    }
}

/// What a waiting item is. Each kind is one count of [`Waiting`]: `approval` and `chat` are `chats`, `routine` is
/// `approvals`, `ticket` is `tickets`, `finding` is `findings` and `merge` is `merges`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum WaitingKind {
    Approval,
    Chat,
    Routine,
    Ticket,
    Finding,
    Merge,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub struct WaitingAction {
    pub id: &'static str,
    pub label: &'static str,
    pub primary: bool,
}

/// Where an action goes: the existing handler and the arguments it takes.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Route {
    pub command: &'static str,
    pub args: Value,
}

/// One thing waiting for the person, with the buttons it offers.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct WaitingItem {
    pub id: String,
    pub kind: WaitingKind,
    /// The pilot who asks, when one does.
    pub pilot: Option<String>,
    /// The pilot's name, else the agent or automation that asks.
    pub who: String,
    pub title: String,
    pub detail: Option<String>,
    /// The chat it is in (the title of its top thread), a ticket's project (its board's name, else "Board"), or an
    /// automation's project.
    #[serde(rename = "where")]
    pub place: Option<String>,
    pub thread_id: Option<i64>,
    pub ticket_id: Option<i64>,
    pub since: i64,
    pub actions: Vec<WaitingAction>,
    #[serde(skip)]
    routes: Vec<Route>,
}

type Act = (WaitingAction, Route);

fn act(
    id: &'static str,
    label: &'static str,
    primary: bool,
    command: &'static str,
    args: Value,
) -> Act {
    (
        WaitingAction { id, label, primary },
        Route { command, args },
    )
}

fn open(primary: bool, args: Value) -> Act {
    act("open", "Open", primary, "open", args)
}

impl WaitingItem {
    fn new(kind: WaitingKind, id: String, title: String, since: i64, acts: Vec<Act>) -> Self {
        let (actions, routes) = acts.into_iter().unzip();
        Self {
            id,
            kind,
            pilot: None,
            who: String::new(),
            title,
            detail: None,
            place: None,
            thread_id: None,
            ticket_id: None,
            since,
            actions,
            routes,
        }
    }
}

/// What `waiting_act` did: the route of the action, and whether this call ran it (`done`, with its `result`) or left it to
/// the shell's handler.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Acted {
    pub id: String,
    pub action: String,
    pub done: bool,
    pub route: Route,
    pub result: Option<Value>,
}

/// A question the person answered ("Asked earlier").
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Answered {
    pub id: String,
    pub kind: WaitingKind,
    pub pilot: Option<String>,
    pub who: String,
    pub title: String,
    pub answer: String,
    pub thread_id: Option<i64>,
    pub ticket_id: Option<i64>,
    pub at: i64,
}

impl Store {
    pub(crate) fn rows<T, P: rusqlite::Params>(
        &self,
        sql: &str,
        p: P,
        f: impl FnMut(&rusqlite::Row) -> rusqlite::Result<T>,
    ) -> rusqlite::Result<Vec<T>> {
        self.conn.prepare(sql)?.query_map(p, f)?.collect()
    }

    /// The pilot a thread works for (its `teammate` marker), and the title of its top thread.
    pub(crate) fn asker(&self, thread: i64) -> rusqlite::Result<(Option<String>, Option<String>)> {
        let mate: Option<String> = self
            .conn
            .query_row(
                "SELECT json_extract(body,'$.id') FROM messages WHERE thread_id=?1 AND kind='teammate' ORDER BY id LIMIT 1",
                [thread],
                |r| r.get(0),
            )
            .optional()?
            .flatten();
        let top = self
            .conn
            .query_row(
                "WITH RECURSIVE up(id,parent_id,title,d) AS (SELECT id,parent_id,title,0 FROM threads WHERE id=?1 UNION ALL \
                 SELECT t.id,t.parent_id,t.title,d+1 FROM threads t JOIN up ON t.id=up.parent_id WHERE d<32) \
                 SELECT title FROM up ORDER BY d DESC LIMIT 1",
                [thread],
                |r| r.get(0),
            )
            .optional()?;
        Ok((mate, top))
    }

    /// The thread's oldest approval question with no answer stored: `(id, label, asked at)`.
    fn open_ask(&self, thread: i64) -> rusqlite::Result<Option<(String, String, i64)>> {
        self.conn
            .query_row(
                "SELECT json_extract(m.body,'$.id'), COALESCE(json_extract(m.body,'$.label'),''), m.created_at FROM messages m \
                 WHERE m.thread_id=?1 AND m.kind='approval' AND json_extract(m.body,'$.id') IS NOT NULL \
                 AND NOT EXISTS(SELECT 1 FROM messages r WHERE r.thread_id=?1 \
                 AND r.kind='approval_resolved' AND r.id>m.id AND json_extract(r.body,'$.id')=json_extract(m.body,'$.id')) \
                 ORDER BY m.id LIMIT 1",
                [thread],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
            )
            .optional()
    }

    /// Each pilot's name by id, to say who asks.
    fn pilot_names(&self) -> rusqlite::Result<HashMap<String, String>> {
        Ok(self
            .teammates()?
            .into_iter()
            .map(|t| (t.id, t.name))
            .collect())
    }
}

fn named(names: &HashMap<String, String>, mate: &Option<String>, other: &str) -> String {
    match mate {
        Some(m) => names.get(m).unwrap_or(m).clone(),
        None => other.to_string(),
    }
}

impl Store {
    /// Everything waiting for the person, newest first, each with its actions: the rows behind [`Store::waiting`], from
    /// this store and the factory's (`factory` may be this store).
    pub fn waiting_list(&self, factory: &Store, now_ms: i64) -> Result<Vec<WaitingItem>, ApiError> {
        let names = self.pilot_names()?;
        let mut out = self.waiting_chats(&names, now_ms)?;
        out.extend(self.waiting_others(&names, now_ms)?);
        out.extend(waiting_tickets(factory, &names, now_ms)?);
        crate::sort::by(&mut out, &|a, b| (b.since, &b.id).cmp(&(a.since, &a.id)));
        Ok(out)
    }

    /// Chats waiting on an answer (their open approval, when one is stored) and held routine questions.
    fn waiting_chats(
        &self,
        names: &HashMap<String, String>,
        now_ms: i64,
    ) -> Result<Vec<WaitingItem>, ApiError> {
        use WaitingKind::*;
        let held_before = now_ms - HELD_AFTER_MS;
        let mut out = vec![];
        let chats = self.rows(
            &format!("SELECT id,title,agent,updated_at {CHATS}"),
            [held_before],
            |r| {
                Ok((
                    r.get::<_, i64>(0)?,
                    r.get::<_, String>(1)?,
                    r.get::<_, String>(2)?,
                    r.get(3)?,
                ))
            },
        )?;
        for (tid, title, agent, at) in chats {
            let (mate, place) = self.asker(tid)?;
            let it = match self.open_ask(tid)? {
                Some((ask, label, asked)) => WaitingItem::new(
                    Approval,
                    format!("approval:{tid}:{ask}"),
                    label,
                    asked,
                    vec![
                        act(
                            "deny",
                            "Deny",
                            false,
                            "respond_approval",
                            json!({ "approval_id": ask, "decision": "deny" }),
                        ),
                        act(
                            "allow",
                            "Allow",
                            true,
                            "respond_approval",
                            json!({ "approval_id": ask, "decision": "allow" }),
                        ),
                    ],
                ),
                None => WaitingItem::new(
                    Chat,
                    format!("chat:{tid}"),
                    title,
                    at,
                    vec![open(true, json!({ "thread_id": tid }))],
                ),
            };
            let who = named(names, &mate, &agent);
            out.push(WaitingItem {
                who,
                pilot: mate,
                place,
                thread_id: Some(tid),
                ..it
            });
        }
        let held = self.rows(
            &format!("SELECT id,thread_id,teammate,label,asked_at {HELD}"),
            [held_before],
            |r| {
                Ok((
                    r.get::<_, i64>(0)?,
                    r.get::<_, Option<i64>>(1)?,
                    r.get::<_, String>(2)?,
                    r.get(3)?,
                    r.get(4)?,
                ))
            },
        )?;
        for (id, tid, mate, label, at) in held {
            let place = match tid {
                Some(t) => self.asker(t)?.1,
                None => None,
            };
            let it = WaitingItem::new(
                Routine,
                format!("routine:{id}"),
                label,
                at,
                vec![
                    act(
                        "deny",
                        "Deny",
                        false,
                        "routine_approval_answer",
                        json!({ "id": id, "allow": false }),
                    ),
                    act(
                        "allow",
                        "Allow",
                        true,
                        "routine_approval_answer",
                        json!({ "id": id, "allow": true }),
                    ),
                ],
            );
            let mate = Some(mate).filter(|m| !m.is_empty());
            out.push(WaitingItem {
                who: named(names, &mate, "Routine"),
                pilot: mate,
                place,
                thread_id: tid,
                ..it
            });
        }
        Ok(out)
    }

    /// Failed automations and finished worktrees waiting to merge.
    fn waiting_others(
        &self,
        names: &HashMap<String, String>,
        now_ms: i64,
    ) -> Result<Vec<WaitingItem>, ApiError> {
        use WaitingKind::*;
        let mut out = vec![];
        let findings = self.rows(
            &format!(
                "SELECT r.id,r.project,r.automation_id,r.ended_at,r.note,\
                 (SELECT name FROM control_items c WHERE c.project=r.project AND c.id=r.automation_id) {FINDINGS}"
            ),
            [now_ms - FINDING_WINDOW_MS],
            |r| {
                Ok((r.get::<_, i64>(0)?, r.get::<_, String>(1)?, r.get::<_, String>(2)?, r.get(3)?,
                    r.get::<_, String>(4)?, r.get::<_, String>(5)?))
            },
        )?;
        for (id, project, automation, at, note, name) in findings {
            let args = json!({ "project": project, "automation_id": automation });
            let it = WaitingItem::new(
                Finding,
                format!("finding:{id}"),
                name.clone(),
                at,
                vec![open(true, args)],
            );
            let detail = Some(note).filter(|n| !n.is_empty());
            out.push(WaitingItem {
                who: name,
                place: Some(project),
                detail,
                ..it
            });
        }
        let merges = self.rows(
            &format!("SELECT id,title,agent,updated_at {MERGES}"),
            params![],
            |r| {
                Ok((
                    r.get::<_, i64>(0)?,
                    r.get::<_, String>(1)?,
                    r.get::<_, String>(2)?,
                    r.get(3)?,
                ))
            },
        )?;
        for (tid, title, agent, at) in merges {
            let (mate, place) = self.asker(tid)?;
            let branch = self
                .thread(tid)?
                .and_then(|t| t.worktree)
                .map(|w| w.branch)
                .unwrap_or_default();
            let checks: Option<String> = self
                .conn
                .query_row(
                    "SELECT outcome FROM gate_runs WHERE branch=?1 ORDER BY at DESC, id DESC LIMIT 1",
                    [&branch],
                    |r| r.get(0),
                )
                .optional()?;
            let it = WaitingItem::new(
                Merge,
                format!("merge:{tid}"),
                format!("Merge {title}"),
                at,
                vec![
                    act(
                        "view",
                        "View changes",
                        false,
                        "worktree_diff",
                        json!({ "thread_id": tid }),
                    ),
                    act(
                        "merge",
                        "Merge",
                        true,
                        "worktree_merge",
                        json!({ "thread_id": tid }),
                    ),
                ],
            );
            let detail = checks.map(|c| {
                if c == "pass" {
                    "Checks passed"
                } else {
                    "Checks failed"
                }
                .to_string()
            });
            let who = named(names, &mate, &agent);
            out.push(WaitingItem {
                who,
                pilot: mate,
                place,
                thread_id: Some(tid),
                detail,
                ..it
            });
        }
        Ok(out)
    }
}

/// Where a ticket waits: its project's name (the board a channel or Details opens), else "Board" for a ticket filed with
/// no project. Mission Control has no sidebar row any more, so the row names the board, not the page.
fn board_of(factory: &Store, id: i64) -> String {
    factory
        .conn
        .query_row(
            "SELECT f.name FROM tickets t JOIN factories f ON f.id=t.factory_id WHERE t.id=?1",
            [id],
            |r| r.get::<_, String>(0),
        )
        .ok()
        .map(|n| n.trim().to_string())
        .filter(|n| !n.is_empty())
        .unwrap_or_else(|| "Board".into())
}

/// The factory's needs-you tickets, each with the move the strip offers.
fn waiting_tickets(
    factory: &Store,
    names: &HashMap<String, String>,
    now_ms: i64,
) -> Result<Vec<WaitingItem>, ApiError> {
    let board = factory.factory_view(now_ms, STUCK_AFTER_MS)?;
    let mut out = vec![];
    for need in board.needs {
        let id = need.ticket;
        let next = match need.action {
            NeedAction::Decide if need.kind == NeedKind::NeedsPerson => Some(act(
                "resume",
                "Resume",
                true,
                "ticket_move",
                json!({ "id": id, "to": "queued" }),
            )),
            NeedAction::Decide => None,
            NeedAction::SendBack => Some(act(
                "send_back",
                "Send back",
                true,
                "ticket_fail",
                json!({ "id": id, "reason": need.reason }),
            )),
            NeedAction::FileAgain => Some(act(
                "file_again",
                "File again",
                true,
                "ticket_refile",
                json!({ "id": id }),
            )),
        };
        let acts = [Some(open(next.is_none(), json!({ "ticket_id": id }))), next]
            .into_iter()
            .flatten()
            .collect();
        let t = board.cards.iter().map(|c| &c.ticket).find(|t| t.id == id);
        let mate = t.and_then(|t| t.pilot.clone());
        let agent = t
            .map(|t| t.agent.as_str())
            .filter(|a| !a.is_empty())
            .unwrap_or("Board");
        let it = WaitingItem::new(
            WaitingKind::Ticket,
            format!("ticket:{id}"),
            need.title,
            need.since,
            acts,
        );
        out.push(WaitingItem {
            who: named(names, &mate, agent),
            pilot: mate,
            place: Some(board_of(factory, id)),
            ticket_id: Some(id),
            detail: Some(need.reason),
            ..it
        });
    }
    Ok(out)
}

impl Store {
    /// Take one action of one waiting item. The store's own steps (a ticket move, send back or file
    /// again) run here; every other action comes back as a route for the shell's existing handler.
    pub fn waiting_act(
        &self,
        factory: &Store,
        now_ms: i64,
        id: &str,
        action: &str,
    ) -> Result<Acted, ApiError> {
        let item = self
            .waiting_list(factory, now_ms)?
            .into_iter()
            .find(|i| i.id == id)
            .ok_or_else(|| ApiError::not_found("That is no longer waiting."))?;
        let Some(k) = item.actions.iter().position(|a| a.id == action) else {
            let ids: Vec<&str> = item.actions.iter().map(|a| a.id).collect();
            return Err(ApiError::invalid(format!(
                "This item offers {}.",
                ids.join(", ")
            )));
        };
        let route = item.routes[k].clone();
        let person = |note: &str| Step {
            actor: PERSON.into(),
            note: note.into(),
            ..Step::default()
        };
        let n = route.args["id"].as_i64().unwrap_or_default();
        let result = match route.command {
            "ticket_move" => {
                let to = route.args["to"]
                    .as_str()
                    .and_then(Status::parse)
                    .unwrap_or(Status::Queued);
                Some(json!(factory.move_ticket(n, to, &person(""))?))
            }
            "ticket_fail" => Some(json!(
                factory.fail_ticket(n, &person(route.args["reason"].as_str().unwrap_or("")))?
            )),
            "ticket_refile" => Some(json!(factory.refile_ticket(n, PERSON)?)),
            _ => None,
        };
        if result.is_some() {
            self.changed(crate::changes::Change::Waiting);
        }
        Ok(Acted {
            id: id.into(),
            action: action.into(),
            done: result.is_some(),
            route,
            result,
        })
    }

    /// What the person answered, newest first: approvals in chats, routine questions, pilots' proposals, and tickets
    /// they took back from "needs you" (in the factory store). At most `limit`, 1 to 200.
    pub fn waiting_history(
        &self,
        factory: &Store,
        limit: usize,
    ) -> Result<Vec<Answered>, ApiError> {
        let limit = limit.clamp(1, 200);
        let names = self.pilot_names()?;
        let mut out = self.answered_here(&names, limit as i64)?;
        let taken = factory.rows(
            "SELECT e.ticket_id,e.id,t.title,t.captain,t.agent,e.to_status,e.at FROM ticket_events e \
             JOIN tickets t ON t.id=e.ticket_id WHERE e.actor='person' AND e.from_status='needs-person' \
             ORDER BY e.at DESC, e.id DESC LIMIT ?1",
            [limit as i64],
            |r| {
                Ok((r.get::<_, i64>(0)?, r.get::<_, i64>(1)?, r.get(2)?, r.get::<_, Option<String>>(3)?,
                    r.get::<_, String>(4)?, r.get::<_, String>(5)?, r.get(6)?))
            },
        )?;
        for (id, ev, title, mate, agent, to, at) in taken {
            out.push(Answered {
                id: format!("ticket:{id}:{ev}"),
                kind: WaitingKind::Ticket,
                who: named(&names, &mate, &agent),
                pilot: mate,
                title,
                answer: if to == "failed" { "Dropped" } else { "Resumed" }.into(),
                thread_id: None,
                ticket_id: Some(id),
                at,
            });
        }
        crate::sort::by(&mut out, &|a, b| (b.at, &b.id).cmp(&(a.at, &a.id)));
        out.truncate(limit);
        Ok(out)
    }

    fn answered_here(
        &self,
        names: &HashMap<String, String>,
        limit: i64,
    ) -> Result<Vec<Answered>, ApiError> {
        use WaitingKind::*;
        let one = |id: String,
                   kind,
                   mate: Option<String>,
                   other: &str,
                   title: String,
                   answer: &str,
                   thread_id,
                   at| Answered {
            id,
            kind,
            who: named(names, &mate, other),
            pilot: mate,
            title,
            answer: answer.into(),
            thread_id,
            ticket_id: None,
            at,
        };
        let mut out = vec![];
        let asks = self.rows(
            "SELECT r.thread_id, json_extract(r.body,'$.id'), json_extract(r.body,'$.decision'), r.created_at, t.agent, \
             (SELECT COALESCE(json_extract(a.body,'$.label'),'') FROM messages a WHERE a.thread_id=r.thread_id \
              AND a.kind='approval' AND a.id<r.id AND json_extract(a.body,'$.id')=json_extract(r.body,'$.id') \
              ORDER BY a.id DESC LIMIT 1) \
             FROM messages r JOIN threads t ON t.id=r.thread_id WHERE r.kind='approval_resolved' \
             AND json_extract(r.body,'$.decision') IS NOT NULL \
             AND json_extract(r.body,'$.id') NOT IN (SELECT ask_id FROM held_approvals) ORDER BY r.id DESC LIMIT ?1",
            [limit],
            |r| {
                Ok((r.get::<_, i64>(0)?, r.get::<_, String>(1)?, r.get::<_, String>(2)?, r.get(3)?,
                    r.get::<_, String>(4)?, r.get::<_, Option<String>>(5)?))
            },
        )?;
        for (tid, ask, decision, at, agent, label) in asks {
            let Some(label) = label else { continue };
            let answer = match decision.as_str() {
                "deny" => "Denied",
                "allow_always" => "Always allowed",
                _ => "Allowed",
            };
            let mate = self.asker(tid)?.0;
            out.push(one(
                format!("approval:{tid}:{ask}"),
                Approval,
                mate,
                &agent,
                label,
                answer,
                Some(tid),
                at,
            ));
        }
        let held = self.rows(
            "SELECT id,thread_id,teammate,label,state,COALESCE(decided_at,asked_at) FROM held_approvals \
             WHERE state<>'pending' ORDER BY COALESCE(decided_at,asked_at) DESC, id DESC LIMIT ?1",
            [limit],
            |r| Ok((r.get::<_, i64>(0)?, r.get(1)?, r.get::<_, String>(2)?, r.get(3)?, r.get::<_, String>(4)?, r.get(5)?)),
        )?;
        for (id, tid, mate, label, state, at) in held {
            let answer = match state.as_str() {
                "allowed" => "Allowed",
                "denied" => "Denied",
                _ => "Expired",
            };
            let mate = Some(mate).filter(|m| !m.is_empty());
            out.push(one(
                format!("routine:{id}"),
                Routine,
                mate,
                "Routine",
                label,
                answer,
                tid,
                at,
            ));
        }
        Ok(out)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tickets::{NewTicket, Status, Step, TicketType};
    use serde_json::json;

    const T0: i64 = 1_800_000_000_000;

    fn ticket_for_the_person(s: &Store) {
        let t = s
            .file_ticket(&NewTicket {
                kind: TicketType::Backend,
                title: "Pick the API".into(),
                spec: "s".into(),
                checks: vec![],
                acceptance: vec![],
                role: None,
                agent: "claude".into(),
                model: String::new(),
                parent: None,
                actor: "person".into(),
            })
            .unwrap();
        let step = Step {
            actor: "agent".into(),
            note: "which API?".into(),
            ..Step::default()
        };
        s.move_ticket(t.id, Status::NeedsPerson, &step).unwrap();
    }

    fn sql(s: &Store, q: &str, p: &[&dyn rusqlite::ToSql]) {
        s.conn.execute(q, p).unwrap();
    }

    /// A store holding one of each kind, plus near-misses that must not count.
    fn full(s: &Store) {
        let th = s.create_thread("Asks", "claude", None).unwrap();
        s.set_status(th, "waiting").unwrap();
        ticket_for_the_person(s);
        sql(s, "INSERT INTO control_items(project,id,kind,name,created_at,updated_at) VALUES('p','a1','automation','Nightly',?1,?1)", params![T0]);
        sql(s, "INSERT INTO automation_runs(project,automation_id,occurrence_id,scheduled_at,status,started_at,ended_at) VALUES('p','a1','o1',?1,'failed',?1,?1)", params![T0 - 1000]);
        let held = s.create_thread("Routine", "claude", None).unwrap();
        s.set_status(held, "waiting").unwrap();
        s.put_held(
            "x1",
            "r1",
            Some(held),
            "Juniper",
            "bash",
            "ls",
            &json!({}),
            T0 + 1000,
        )
        .unwrap();
        sql(
            s,
            "UPDATE held_approvals SET asked_at=?1",
            params![T0 - 3 * 60 * 1000],
        );
    }

    #[test]
    fn one_of_each_kind_counts_once() {
        let s = Store::memory_db().unwrap();
        full(&s);
        let w = s.waiting(T0).unwrap();
        assert_eq!(
            w,
            Waiting {
                chats: 1,
                tickets: 1,
                findings: 1,
                approvals: 1,
                merges: 0,
                total: 4,
            }
        );
    }

    #[test]
    fn an_approval_waits_two_minutes_before_it_counts_and_is_never_counted_twice() {
        let s = Store::memory_db().unwrap();
        full(&s);
        sql(
            &s,
            "UPDATE held_approvals SET asked_at=?1",
            params![T0 - 60 * 1000],
        );
        let w = s.waiting(T0).unwrap();
        assert_eq!(
            (w.approvals, w.chats, w.total),
            (0, 2, 4),
            "its chat shows as a chat until it counts as an approval"
        );
    }

    #[test]
    fn a_later_success_or_an_old_failure_is_not_a_finding() {
        let s = Store::memory_db().unwrap();
        full(&s);
        sql(&s, "INSERT INTO automation_runs(project,automation_id,occurrence_id,scheduled_at,status,started_at,ended_at) VALUES('p','a1','o2',?1,'completed',?1,?1)", params![T0 - 10]);
        assert_eq!(s.waiting(T0).unwrap().findings, 0);
        sql(
            &s,
            "DELETE FROM automation_runs WHERE occurrence_id='o2'",
            params![],
        );
        assert_eq!(s.waiting(T0).unwrap().findings, 1);
        assert_eq!(s.waiting(T0 + FINDING_WINDOW_MS).unwrap().findings, 0);
    }

    #[test]
    fn an_empty_store_waits_for_nothing() {
        let s = Store::memory_db().unwrap();
        assert_eq!(s.waiting(T0).unwrap().total, 0);
    }

    /// `full` plus an approval question in the waiting chat and a finished side thread that kept its worktree.
    fn full_with_asks(s: &Store) -> (i64, i64) {
        full(s);
        let th = s
            .threads()
            .unwrap()
            .into_iter()
            .find(|t| t.title == "Asks")
            .unwrap()
            .id;
        let ask = json!({ "type": "approval", "id": "ask-1", "label": "Approve $240 Figma renewal", "tool": "x", "input": {} });
        s.add_message(th, "agent", "approval", &ask.to_string())
            .unwrap();
        let side = s
            .create_thread("pricing editor", "claude", Some(th))
            .unwrap();
        s.set_thread_worktree(side, Some(("C:/wt/pricing", "C:/repo")))
            .unwrap();
        s.set_status(side, "done").unwrap();
        (th, side)
    }

    fn kinds(items: &[WaitingItem], k: WaitingKind) -> usize {
        items.iter().filter(|i| i.kind == k).count()
    }

    #[test]
    fn the_list_is_the_rows_behind_the_count_kind_by_kind() {
        use WaitingKind::*;
        let s = Store::memory_db().unwrap();
        let (th, side) = full_with_asks(&s);
        let w = s.waiting(T0).unwrap();
        let items = s.waiting_list(&s, T0).unwrap();
        assert_eq!(w.merges, 1);
        assert_eq!(items.len(), w.total);
        assert_eq!(
            [
                kinds(&items, Approval) + kinds(&items, Chat),
                kinds(&items, Routine),
                kinds(&items, Ticket),
                kinds(&items, Finding),
                kinds(&items, Merge)
            ],
            [w.chats, w.approvals, w.tickets, w.findings, w.merges]
        );
        let ask = items.iter().find(|i| i.kind == Approval).unwrap();
        assert_eq!(ask.id, format!("approval:{th}:ask-1"));
        assert_eq!(
            (ask.title.as_str(), ask.thread_id, ask.place.as_deref()),
            ("Approve $240 Figma renewal", Some(th), Some("Asks"))
        );
        let ids: Vec<(&str, bool)> = ask.actions.iter().map(|a| (a.id, a.primary)).collect();
        assert_eq!(ids, [("deny", false), ("allow", true)]);
        let merge = items.iter().find(|i| i.kind == Merge).unwrap();
        assert_eq!(
            (
                merge.title.as_str(),
                merge.thread_id,
                merge.place.as_deref(),
                merge.detail.as_deref()
            ),
            ("Merge pricing editor", Some(side), Some("Asks"), None)
        );
        let ticket = items.iter().find(|i| i.kind == Ticket).unwrap();
        assert_eq!(
            (
                ticket.detail.as_deref(),
                ticket.place.as_deref(),
                ticket.who.as_str()
            ),
            (Some("Sent to you: which API?"), Some("Board"), "claude")
        );
        assert!(
            items.windows(2).all(|p| p[0].since >= p[1].since),
            "newest first"
        );
    }

    #[test]
    fn a_waiting_ticket_names_its_projects_board_not_mission_control() {
        let s = Store::memory_db().unwrap();
        s.factory_add("web", "w1", "p-web", "Website launch")
            .unwrap();
        let new = |title: &str| NewTicket {
            kind: TicketType::Backend,
            title: title.into(),
            spec: "s".into(),
            checks: vec![],
            acceptance: vec![],
            role: None,
            agent: String::new(),
            model: String::new(),
            parent: None,
            actor: "person".into(),
        };
        let step = Step {
            actor: "agent".into(),
            note: "which?".into(),
            ..Step::default()
        };
        let a = s
            .file_ticket_for_factory(&new("On the board"), "web")
            .unwrap();
        let b = s.file_ticket(&new("Filed loose")).unwrap();
        for id in [a.id, b.id] {
            s.move_ticket(id, Status::NeedsPerson, &step).unwrap();
        }
        let items = s.waiting_list(&s, T0).unwrap();
        let place = |t: &str| {
            let i = items.iter().find(|i| i.title == t).unwrap();
            (i.place.clone(), i.who.clone())
        };
        assert_eq!(
            place("On the board"),
            (Some("Website launch".into()), "Board".into()),
            "its project's board"
        );
        assert_eq!(
            place("Filed loose"),
            (Some("Board".into()), "Board".into()),
            "no project: the board"
        );
        assert!(items
            .iter()
            .all(|i| i.place.as_deref() != Some("Mission Control") && i.who != "Mission Control"));
    }

    #[test]
    fn a_merge_carries_its_branch_check_and_leaves_the_list_once_merged() {
        let s = Store::memory_db().unwrap();
        let (_, side) = full_with_asks(&s);
        let branch = s.thread(side).unwrap().unwrap().worktree.unwrap().branch;
        sql(
            &s,
            "INSERT INTO gate_runs(project,gate_id,gate_name,event,branch,command,outcome,at) VALUES('p','g','Tests','push',?1,'t','pass',?2)",
            params![branch, T0],
        );
        let merge = |s: &Store| {
            s.waiting_list(s, T0)
                .unwrap()
                .into_iter()
                .find(|i| i.kind == WaitingKind::Merge)
        };
        assert_eq!(merge(&s).unwrap().detail.as_deref(), Some("Checks passed"));
        s.end_thread_worktree(side).unwrap();
        assert_eq!(merge(&s), None);
        assert_eq!(s.waiting(T0).unwrap().merges, 0);
    }

    /// A side thread the person stopped keeps its worktree's work: it still waits to be merged or discarded (lane K2).
    #[test]
    fn a_stopped_side_thread_with_a_worktree_still_waits_to_merge() {
        let s = Store::memory_db().unwrap();
        let (_, side) = full_with_asks(&s);
        s.set_status(side, "stopped").unwrap();
        assert_eq!(s.waiting(T0).unwrap().merges, 1);
    }

    #[test]
    fn waiting_act_runs_the_stores_own_steps_and_routes_the_rest() {
        let mut s = Store::memory_db().unwrap();
        let (th, _) = full_with_asks(&s);
        let seen = std::sync::Arc::new(crate::sync::Mutex::new(vec![]));
        let to = seen.clone();
        s.set_change_hook(move |c| to.lock().unwrap().push(c.clone()));
        let ask = format!("approval:{th}:ask-1");
        let a = s.waiting_act(&s, T0, &ask, "allow").unwrap();
        assert_eq!(
            (a.done, a.route.command, a.route.args.clone()),
            (
                false,
                "respond_approval",
                json!({ "approval_id": "ask-1", "decision": "allow" })
            )
        );
        assert!(seen.lock().unwrap().is_empty(), "nothing changed here");
        let pick = |s: &Store, k: WaitingKind| {
            s.waiting_list(s, T0)
                .unwrap()
                .into_iter()
                .find(|i| i.kind == k)
                .unwrap()
        };
        let ticket = pick(&s, WaitingKind::Ticket);
        let a = s.waiting_act(&s, T0, &ticket.id, "resume").unwrap();
        assert_eq!(
            (a.done, a.result.unwrap()["status"].as_str()),
            (true, Some("queued"))
        );
        let t = s.ticket(ticket.ticket_id.unwrap()).unwrap().unwrap();
        assert_eq!(t.history.last().unwrap().actor, "person");
        assert_eq!(*seen.lock().unwrap(), [crate::changes::Change::Waiting]);
        assert_eq!(
            s.waiting_act(&s, T0, &ticket.id, "resume")
                .unwrap_err()
                .code,
            "not_found",
            "an item that left the list is refused"
        );
        assert_eq!(
            s.waiting_act(&s, T0, &ask, "merge").unwrap_err().code,
            "invalid"
        );
        let w = s.waiting(T0).unwrap();
        assert_eq!(w.tickets, 0);
    }

    #[test]
    fn history_holds_every_answer_newest_first_and_a_routines_question_once() {
        let s = Store::memory_db().unwrap();
        let (th, _) = full_with_asks(&s);
        let resolved = json!({ "type": "approval_resolved", "id": "ask-1", "decision": "deny" });
        s.add_message(th, "agent", "approval_resolved", &resolved.to_string())
            .unwrap();
        let ask =
            json!({ "type": "approval", "id": "x1", "label": "ls", "tool": "bash", "input": {} });
        s.add_message(th, "agent", "approval", &ask.to_string())
            .unwrap();
        let routine = json!({ "type": "approval_resolved", "id": "x1", "decision": "allow" });
        s.add_message(th, "agent", "approval_resolved", &routine.to_string())
            .unwrap();
        s.orphan_held().unwrap();
        let held_id = s.held_pending().unwrap()[0].id;
        s.answer_held_with(
            held_id,
            crate::teammates::HeldState::Denied,
            T0 + 5,
            |_, _| Ok(()),
        )
        .unwrap();
        let ticket = s
            .waiting_list(&s, T0)
            .unwrap()
            .into_iter()
            .find(|i| i.kind == WaitingKind::Ticket)
            .unwrap();
        s.waiting_act(&s, T0, &ticket.id, "resume").unwrap();
        let h = s.waiting_history(&s, 20).unwrap();
        let got: Vec<(WaitingKind, &str, &str)> = h
            .iter()
            .map(|a| (a.kind, a.title.as_str(), a.answer.as_str()))
            .collect();
        assert_eq!(got.len(), 3, "{got:?}");
        for want in [
            (
                WaitingKind::Approval,
                "Approve $240 Figma renewal",
                "Denied",
            ),
            (WaitingKind::Routine, "ls", "Denied"),
            (WaitingKind::Ticket, "Pick the API", "Resumed"),
        ] {
            assert!(got.contains(&want), "{want:?} in {got:?}");
        }
        assert!(h.windows(2).all(|p| p[0].at >= p[1].at));
        assert_eq!(s.waiting_history(&s, 1).unwrap().len(), 1);
    }

    #[test]
    fn an_approval_row_without_an_id_or_a_decision_breaks_neither_the_list_nor_the_history() {
        let s = Store::memory_db().unwrap();
        let th = s.create_thread("Asks", "claude", None).unwrap();
        s.set_status(th, "waiting").unwrap();
        s.add_message(
            th,
            "agent",
            "approval",
            r#"{"type":"approval","label":"x"}"#,
        )
        .unwrap();
        s.add_message(
            th,
            "agent",
            "approval_resolved",
            r#"{"type":"approval_resolved","id":"a"}"#,
        )
        .unwrap();
        let items = s.waiting_list(&s, T0).unwrap();
        assert_eq!((items.len(), items[0].kind), (1, WaitingKind::Chat));
        assert!(s.waiting_history(&s, 20).unwrap().is_empty());
    }
}
