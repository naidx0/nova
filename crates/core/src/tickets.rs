//! The software factory's tickets (docs/plans/PLAN-software-factory.md, slice 1): one piece of work, where it is on the
//! line, and everything that happened to it. The orchestration is code, not a model: [`transition`] is the table of
//! allowed moves and [`decide`] the pure step a move or a failure takes. The [`Store`] methods persist a ticket and append
//! its history in one write transaction, so a status never changes without the event that explains it.
use crate::store::{now, Store};
use rusqlite::{params, OptionalExtension, Transaction, TransactionBehavior};
use serde::{Deserialize, Serialize};

/// Failed rounds (a failing check, gate or review) after which a ticket goes to the person instead of back to building.
pub const MAX_FAILED_ROUNDS: u32 = 2;

/// The tables, created by the schema step that introduced them (store.rs `migrate`, version 26).
pub(crate) const TICKETS_SCHEMA: &str = r#"
CREATE TABLE IF NOT EXISTS tickets(
  id INTEGER PRIMARY KEY, type TEXT NOT NULL, title TEXT NOT NULL, spec TEXT NOT NULL DEFAULT '',
  checks TEXT NOT NULL DEFAULT '[]', acceptance TEXT NOT NULL DEFAULT '[]', approvals TEXT NOT NULL DEFAULT '{}', role TEXT NOT NULL DEFAULT '', agent TEXT NOT NULL DEFAULT '',
  model TEXT NOT NULL DEFAULT '', status TEXT NOT NULL, links TEXT NOT NULL DEFAULT '[]',
  retries INTEGER NOT NULL DEFAULT 0, cost_usd REAL, parent_id INTEGER REFERENCES tickets(id),
  created_at INTEGER NOT NULL, updated_at INTEGER NOT NULL, board_order INTEGER NOT NULL DEFAULT 0, factory_id TEXT);
CREATE INDEX IF NOT EXISTS tickets_status ON tickets(status, id);
CREATE TABLE IF NOT EXISTS ticket_events(
  id INTEGER PRIMARY KEY, ticket_id INTEGER NOT NULL REFERENCES tickets(id) ON DELETE CASCADE, at INTEGER NOT NULL,
  actor TEXT NOT NULL, kind TEXT NOT NULL, from_status TEXT, to_status TEXT NOT NULL,
  retries INTEGER NOT NULL DEFAULT 0, note TEXT NOT NULL DEFAULT '');
CREATE INDEX IF NOT EXISTS ticket_events_ticket ON ticket_events(ticket_id, id);
"#;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FactoryQueueEntry {
    pub id: i64,
    pub ticket_id: i64,
    pub worktree: String,
    pub branch: String,
}

/// What area the work is in; it picks the owner role ([`TicketType::default_role`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum TicketType {
    Ui,
    Backend,
    Test,
    Docs,
    Security,
    Bench,
}

impl TicketType {
    pub const ALL: [TicketType; 6] = [
        Self::Ui,
        Self::Backend,
        Self::Test,
        Self::Docs,
        Self::Security,
        Self::Bench,
    ];
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Ui => "ui",
            Self::Backend => "backend",
            Self::Test => "test",
            Self::Docs => "docs",
            Self::Security => "security",
            Self::Bench => "bench",
        }
    }
    pub fn parse(s: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|t| t.as_str() == s)
    }
    /// The owner role the plan's "Roles by type" table gives the type; docs and bench have none there (empty).
    pub fn default_role(self) -> &'static str {
        match self {
            Self::Ui => "ui-builder",
            Self::Backend => "rust-builder",
            Self::Test => "test-fixer",
            Self::Security => "security-reviewer",
            Self::Docs | Self::Bench => "",
        }
    }
}

/// Where a ticket is on the line. `Done` and `Failed` are the ends; `NeedsPerson` waits for the person; `Later` is parked
/// off the line until the person starts it (`ticket_start`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Status {
    Queued,
    Planning,
    Building,
    Checking,
    Gates,
    Review,
    Done,
    Failed,
    NeedsPerson,
    Later,
}

impl Status {
    /// Every status, in line order, then the ones off the line.
    pub const ALL: [Status; 10] = [
        Self::Queued,
        Self::Planning,
        Self::Building,
        Self::Checking,
        Self::Gates,
        Self::Review,
        Self::Done,
        Self::Failed,
        Self::NeedsPerson,
        Self::Later,
    ];
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Queued => "queued",
            Self::Planning => "planning",
            Self::Building => "building",
            Self::Checking => "checking",
            Self::Gates => "gates",
            Self::Review => "review",
            Self::Done => "done",
            Self::Failed => "failed",
            Self::NeedsPerson => "needs-person",
            Self::Later => "later",
        }
    }
    pub fn parse(s: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|t| t.as_str() == s)
    }
}

impl std::fmt::Display for Status {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.as_str())
    }
}

/// What kind of step a history event records.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum MoveKind {
    /// The ticket was filed (history only; no transition leads here).
    Filed,
    /// One stage forward along the line (planning is optional).
    Advance,
    /// A failing check, gate or review sent the work back to building. Only [`Action::Fail`] takes this edge, so every
    /// return counts a failed round.
    Return,
    /// To the person: by hand from any open stage, or a failure in the last round.
    Escalate,
    /// From the person back to the line; the failed rounds start again at 0.
    Resume,
    /// Given up: closed without the work.
    Abandon,
    /// Orchestrator hygiene only ([`Store::hygiene_move`]): a done ticket whose commit is not on main goes back to
    /// checking, or a failed ticket is requeued. Not in [`transition`], so a normal move still treats the ends as ends.
    Reopen,
    /// The person parked a queued ticket in Later ([`Store::park_ticket`]). Not in [`transition`].
    Park,
}

impl MoveKind {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Filed => "filed",
            Self::Advance => "advance",
            Self::Return => "return",
            Self::Escalate => "escalate",
            Self::Resume => "resume",
            Self::Abandon => "abandon",
            Self::Reopen => "reopen",
            Self::Park => "park",
        }
    }
    fn parse(s: &str) -> Option<Self> {
        [
            Self::Filed,
            Self::Advance,
            Self::Return,
            Self::Escalate,
            Self::Resume,
            Self::Abandon,
            Self::Reopen,
            Self::Park,
        ]
        .into_iter()
        .find(|k| k.as_str() == s)
    }
}

/// The allowed-transition table: `Some(kind)` for every move the line allows, `None` for every other pair.
pub fn transition(from: Status, to: Status) -> Option<MoveKind> {
    use Status::*;
    match (from, to) {
        (Queued, Planning)
        | (Queued, Building)
        | (Planning, Building)
        | (Building, Checking)
        | (Checking, Gates)
        | (Gates, Review)
        | (Review, Done) => Some(MoveKind::Advance),
        (Checking | Gates | Review, Building) => Some(MoveKind::Return),
        (Queued | Planning | Building | Checking | Gates | Review, NeedsPerson) => {
            Some(MoveKind::Escalate)
        }
        (NeedsPerson, Queued | Planning | Building) => Some(MoveKind::Resume),
        // 507 Merge: the person merges work that waited on them (done still needs its commit on main).
        (NeedsPerson, Done) => Some(MoveKind::Advance),
        (Later, Queued) => Some(MoveKind::Advance),
        (
            Queued | Planning | Building | Checking | Gates | Review | NeedsPerson | Later,
            Failed,
        ) => Some(MoveKind::Abandon),
        _ => None,
    }
}

/// The statuses a [`Action::Move`] can take a ticket to from `from` (the table without its return edges), in line order.
pub fn next_moves(from: Status) -> Vec<Status> {
    Status::ALL
        .into_iter()
        .filter(|to| transition(from, *to).is_some_and(|k| k != MoveKind::Return))
        .collect()
}

/// What is asked of a ticket.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Action {
    /// Move to a status the table allows (not a return to building: that is [`Action::Fail`]).
    Move(Status),
    /// The check, gate or review failed: back to building, or to the person after [`MAX_FAILED_ROUNDS`].
    Fail,
}

/// Where a step leaves the ticket.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Decision {
    pub to: Status,
    pub kind: MoveKind,
    /// Failed rounds after the step.
    pub retries: u32,
}

/// The pure step: from a status and its failed-round count, what an action does, or why it is refused. The store adds
/// the ticket id to a refusal.
pub fn decide(from: Status, retries: u32, action: Action) -> Result<Decision, TicketError> {
    match action {
        Action::Move(to) => match transition(from, to) {
            None => Err(TicketError::Illegal {
                id: None,
                from,
                to,
                allowed: next_moves(from),
            }),
            Some(MoveKind::Return) => Err(TicketError::ReturnNeedsFail { id: None, from }),
            Some(MoveKind::Resume) => Ok(Decision {
                to,
                kind: MoveKind::Resume,
                retries: 0,
            }),
            Some(kind) => Ok(Decision { to, kind, retries }),
        },
        Action::Fail => {
            if !matches!(from, Status::Checking | Status::Gates | Status::Review) {
                return Err(TicketError::NothingToFail {
                    id: None,
                    status: from,
                });
            }
            let retries = retries.saturating_add(1);
            Ok(if retries >= MAX_FAILED_ROUNDS {
                Decision {
                    to: Status::NeedsPerson,
                    kind: MoveKind::Escalate,
                    retries,
                }
            } else {
                Decision {
                    to: Status::Building,
                    kind: MoveKind::Return,
                    retries,
                }
            })
        }
    }
}

/// Why a ticket call was refused. JSON: `{"code": "<snake_case variant>", ...fields}`.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(tag = "code", rename_all = "snake_case")]
pub enum TicketError {
    NoSuchTicket {
        id: i64,
    },
    /// The table has no such move; `allowed` is what a move can do from here.
    Illegal {
        id: Option<i64>,
        from: Status,
        to: Status,
        allowed: Vec<Status>,
    },
    /// Back to building is a failed round: it goes through `fail` with a reason.
    ReturnNeedsFail {
        id: Option<i64>,
        from: Status,
    },
    /// Only a check, gate or review can fail.
    NothingToFail {
        id: Option<i64>,
        status: Status,
    },
    Invalid {
        field: String,
        reason: String,
    },
    /// Review to done is refused unless a `commit` link is an ancestor of main (T-176).
    DoneOffMain {
        id: Option<i64>,
        commit: Option<String>,
    },
    Store {
        message: String,
    },
}

fn named(id: &Option<i64>) -> String {
    id.map(|i| format!("ticket {i}"))
        .unwrap_or_else(|| "the ticket".into())
}

impl std::fmt::Display for TicketError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::NoSuchTicket { id } => write!(f, "there is no ticket {id}"),
            Self::Illegal {
                id,
                from,
                to,
                allowed,
            } => {
                write!(f, "{} cannot move from {from} to {to}", named(id))?;
                if allowed.is_empty() {
                    write!(f, "; {from} is the end of the line")
                } else {
                    let a: Vec<&str> = allowed.iter().map(|s| s.as_str()).collect();
                    write!(f, "; from {from} it can move to {}", a.join(", "))
                }
            }
            Self::ReturnNeedsFail { id, from } => write!(
                f,
                "{} goes back from {from} to building only through fail with a reason, which counts the round",
                named(id)
            ),
            Self::NothingToFail { id, status } => write!(
                f,
                "{} is {status}; only a ticket in checking, gates or review can fail",
                named(id)
            ),
            Self::Invalid { field, reason } => write!(f, "{field}: {reason}"),
            Self::DoneOffMain { id, commit } => match (named(id).as_str(), commit.as_deref()) {
                (who, None) => write!(
                    f,
                    "{who} cannot move to done: it has no commit link that is an ancestor of main"
                ),
                (who, Some(sha)) => write!(
                    f,
                    "{who} cannot move to done: {sha} is not an ancestor of main"
                ),
            },
            Self::Store { message } => write!(f, "{message}"),
        }
    }
}
impl std::error::Error for TicketError {}

fn st(e: impl std::fmt::Display) -> TicketError {
    TicketError::Store {
        message: e.to_string(),
    }
}
fn invalid(field: &str, reason: &str) -> TicketError {
    TicketError::Invalid {
        field: field.into(),
        reason: reason.into(),
    }
}

/// How soon a ticket in Later should start.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Priority {
    Low,
    Med,
    High,
}

/// What a ticket may carry besides [`NewTicket`] (schema 37): filed into Later instead of the queue, its priority, the
/// pilot it is for, the person's own words, and who wrote the spec.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct TicketExtra {
    pub later: bool,
    pub priority: Option<Priority>,
    pub pilot: Option<String>,
    pub prompt: Option<String>,
    pub spec_by: Option<String>,
    /// The project (its factory id) the ticket belongs to: it must exist, in [`TicketExtra::workspace`] when that is set.
    /// `None` files it to the workspace's default project.
    pub project: Option<String>,
    /// The workspace it is filed from: checks `project`, and with no project stamps the workspace's default one.
    pub workspace: Option<String>,
}

/// The fields a person edits after filing: everything but the title.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TicketEdit {
    pub spec: String,
    pub role: String,
    pub agent: String,
    pub model: String,
    pub acceptance: Vec<AcceptanceItem>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AcceptanceItem {
    pub id: String,
    pub text: String,
    pub passes: bool,
}

pub fn validate_acceptance(items: &[AcceptanceItem]) -> Result<(), TicketError> {
    let mut ids = std::collections::HashSet::new();
    for item in items {
        required("acceptance.id", &item.id)?;
        required("acceptance.text", &item.text)?;
        if !ids.insert(item.id.trim()) {
            return Err(invalid("acceptance.id", "is duplicated"));
        }
    }
    Ok(())
}

pub fn acceptance_complete(items: &[AcceptanceItem]) -> bool {
    !items.is_empty() && items.iter().all(|item| item.passes)
}

/// A link from a ticket to its work: `branch`, `worktree`, `commit`, `pr`, `artifact`, `screenshot`, or any other
/// lowercase key. A ticket keeps them in the order they were added; the same pair is kept once.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Link {
    pub key: String,
    pub value: String,
}

impl Link {
    pub fn new(key: &str, value: &str) -> Self {
        Self {
            key: key.into(),
            value: value.into(),
        }
    }
    fn check(&self) -> Result<(), TicketError> {
        let k = &self.key;
        if k.is_empty()
            || !k
                .bytes()
                .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-' || b == b'_')
        {
            return Err(invalid(
                "link",
                &format!("key {k:?} is not a lowercase word"),
            ));
        }
        if self.value.trim().is_empty() {
            return Err(invalid("link", &format!("{k} has no value")));
        }
        Ok(())
    }
}

/// One event in a ticket's history.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct HistoryEvent {
    pub id: i64,
    /// Milliseconds since the epoch.
    pub at: i64,
    pub actor: String,
    pub kind: MoveKind,
    /// `None` for the event that filed the ticket.
    pub from: Option<Status>,
    pub to: Status,
    /// Failed rounds after the event.
    pub retries: u32,
    /// The reason of a failure, or the actor's note.
    pub note: String,
}

/// One event of the factory's log: a [`HistoryEvent`] with the ticket it belongs to, for the Factory page's log across
/// tickets. JSON: `{ id, ticket_id, ticket_title, at, actor, kind, from, to, note }`.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct FactoryEvent {
    pub id: i64,
    pub ticket_id: i64,
    pub ticket_title: String,
    /// Milliseconds since the epoch.
    pub at: i64,
    pub actor: String,
    pub kind: MoveKind,
    /// `None` for the event that filed the ticket.
    pub from: Option<Status>,
    pub to: Status,
    pub note: String,
}

/// A page of the factory's log, newest first. JSON: `{ events, next_before }`.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct EventPage {
    pub events: Vec<FactoryEvent>,
    /// The id to pass as `before_id` for the next (older) page; `None` when this page reaches the oldest event.
    pub next_before: Option<i64>,
}

/// The most events one page returns, whatever is asked.
pub const MAX_EVENT_PAGE: usize = 500;

/// A ticket and its history, oldest event first.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Ticket {
    pub id: i64,
    #[serde(rename = "type")]
    pub kind: TicketType,
    pub title: String,
    pub spec: String,
    /// The done-when, as commands or observable results.
    pub checks: Vec<String>,
    pub acceptance: Vec<AcceptanceItem>,
    /// The owner role (empty: none assigned).
    pub role: String,
    pub agent: String,
    pub model: String,
    pub status: Status,
    pub links: Vec<Link>,
    /// Failed rounds since it was filed or last resumed by the person.
    pub retries: u32,
    /// Spend recorded so far in US dollars. `None`: nothing recorded (unpriced, never $0).
    pub cost_usd: Option<f64>,
    /// The ticket this one was filed from (a failure reopened elsewhere, or an issue a review found).
    pub parent: Option<i64>,
    pub created_at: i64,
    pub updated_at: i64,
    pub history: Vec<HistoryEvent>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub priority: Option<Priority>,
    /// The pilot the ticket is for.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub pilot: Option<String>,
    /// The person's own words, beside the spec a pilot wrote from them.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub prompt: Option<String>,
    /// Who wrote the spec: a pilot's id, or the actor who filed it.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub spec_by: Option<String>,
}

/// Who works a ticket: one Pilot, or a plain agent with its model, never both (owner, Nov 5). A Pilot's own model is in
/// its profile; the ticket's `agent` and `model` still say what runs it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Worker {
    #[serde(alias = "captain")]
    Pilot {
        id: String,
    },
    Model {
        agent: String,
        model: String,
    },
}

impl Ticket {
    /// Its one worker: the Pilot when it has one, else its agent and model.
    pub fn worker(&self) -> Worker {
        match &self.pilot {
            Some(id) => Worker::Pilot { id: id.clone() },
            None => Worker::Model {
                agent: self.agent.clone(),
                model: self.model.clone(),
            },
        }
    }

    /// The last link with this key, the same one the factory board reads.
    pub fn link(&self, key: &str) -> Option<&str> {
        self.links
            .iter()
            .rev()
            .find(|l| l.key == key)
            .map(|l| l.value.as_str())
    }
}

/// A ticket to file. It starts `queued`.
#[derive(Debug, Clone)]
pub struct NewTicket {
    pub kind: TicketType,
    pub title: String,
    pub spec: String,
    /// Blank checks are dropped.
    pub checks: Vec<String>,
    pub acceptance: Vec<AcceptanceItem>,
    /// `None`: [`TicketType::default_role`].
    pub role: Option<String>,
    pub agent: String,
    pub model: String,
    pub parent: Option<i64>,
    /// Who filed it (required).
    pub actor: String,
}

pub fn validate_ticket_creation(value: &serde_json::Value) -> Result<(), TicketError> {
    let object = value
        .as_object()
        .ok_or_else(|| invalid("ticket", "must be an object"))?;
    for field in ["type", "title", "spec"] {
        if !object.contains_key(field) {
            return Err(invalid(field, "is required"));
        }
    }
    let kind = object["type"]
        .as_str()
        .ok_or_else(|| invalid("type", "must be a string"))?;
    if TicketType::parse(kind).is_none() {
        return Err(invalid("type", "is not a ticket type"));
    }
    for field in ["title", "spec", "agent", "model", "actor"] {
        if let Some(value) = object.get(field) {
            let text = value
                .as_str()
                .ok_or_else(|| invalid(field, "must be a string"))?;
            if field == "title" || field == "actor" {
                required(field, text)?;
            }
        }
    }
    if let Some(value) = object.get("role") {
        if !value.is_null() && !value.is_string() {
            return Err(invalid("role", "must be a string or null"));
        }
    }
    if let Some(value) = object.get("parent") {
        if !value.is_null() && value.as_i64().is_none() {
            return Err(invalid("parent", "must be a signed 64-bit integer or null"));
        }
    }
    if let Some(value) = object.get("checks") {
        let checks = value
            .as_array()
            .ok_or_else(|| invalid("checks", "must be an array"))?;
        if checks.iter().any(|check| !check.is_string()) {
            return Err(invalid("checks", "items must be strings"));
        }
    }
    if let Some(value) = object.get("acceptance") {
        let items = value
            .as_array()
            .ok_or_else(|| invalid("acceptance", "must be an array"))?;
        let mut acceptance = Vec::new();
        for item in items {
            let item = item
                .as_object()
                .ok_or_else(|| invalid("acceptance", "items must be objects"))?;
            let text = |field: &str| {
                item.get(field).and_then(|v| v.as_str()).ok_or_else(|| {
                    invalid(
                        &format!("acceptance.{field}"),
                        "is required and must be a string",
                    )
                })
            };
            let passes = match item.get("passes") {
                Some(value) => value
                    .as_bool()
                    .ok_or_else(|| invalid("acceptance.passes", "must be a boolean"))?,
                None => false,
            };
            acceptance.push(AcceptanceItem {
                id: text("id")?.into(),
                text: text("text")?.into(),
                passes,
            });
        }
        validate_acceptance(&acceptance)?;
    }
    Ok(())
}

/// What comes with a move or a failure besides the target.
#[derive(Debug, Clone, Default)]
pub struct Step {
    /// Who took the step (required).
    pub actor: String,
    /// A note for the history; for [`Store::fail_ticket`] the reason, which is required.
    pub note: String,
    /// Links to add (a pair already on the ticket is not added twice).
    pub links: Vec<Link>,
    /// Spend to add, in US dollars (finite, not negative).
    pub cost_usd: Option<f64>,
    /// A new agent or model assigned with the step.
    pub agent: Option<String>,
    pub model: Option<String>,
}

const TICKET_COLS: &str = "SELECT id,type,title,spec,checks,acceptance,role,agent,model,status,links,retries,cost_usd,parent_id,created_at,updated_at,priority,captain,prompt,spec_by FROM tickets";

type TicketRow = (
    i64,
    String,
    String,
    String,
    String,
    String,
    String,
    String,
    String,
    String,
    String,
    u32,
    Option<f64>,
    Option<i64>,
    i64,
    i64,
    [Option<String>; 4],
);

fn ticket_row(r: &rusqlite::Row<'_>) -> rusqlite::Result<TicketRow> {
    Ok((
        r.get(0)?,
        r.get(1)?,
        r.get(2)?,
        r.get(3)?,
        r.get(4)?,
        r.get(5)?,
        r.get(6)?,
        r.get(7)?,
        r.get(8)?,
        r.get(9)?,
        r.get(10)?,
        r.get(11)?,
        r.get(12)?,
        r.get(13)?,
        r.get(14)?,
        r.get(15)?,
        [r.get(16)?, r.get(17)?, r.get(18)?, r.get(19)?],
    ))
}

fn unknown(what: &str, id: i64, value: &str) -> TicketError {
    st(format!("ticket {id} has an unknown {what} {value:?}"))
}

fn ticket_of(row: TicketRow, history: Vec<HistoryEvent>) -> Result<Ticket, TicketError> {
    let (
        id,
        kind,
        title,
        spec,
        checks,
        acceptance,
        role,
        agent,
        model,
        status,
        links,
        retries,
        cost,
        parent,
        created,
        updated,
        [priority, pilot, prompt, spec_by],
    ) = row;
    Ok(Ticket {
        id,
        kind: TicketType::parse(&kind).ok_or_else(|| unknown("type", id, &kind))?,
        title,
        spec,
        checks: crate::json_from_str(&checks).map_err(st)?,
        acceptance: crate::json_from_str(&acceptance).map_err(st)?,
        role,
        agent,
        model,
        status: Status::parse(&status).ok_or_else(|| unknown("status", id, &status))?,
        links: crate::json_from_str(&links).map_err(st)?,
        retries,
        cost_usd: cost,
        parent,
        created_at: created,
        updated_at: updated,
        history,
        priority: priority.and_then(|p| serde_json::from_value(serde_json::Value::String(p)).ok()),
        pilot,
        prompt,
        spec_by,
    })
}

#[allow(clippy::too_many_arguments)]
fn add_event(
    tx: &Transaction<'_>,
    ticket: i64,
    at: i64,
    actor: &str,
    kind: MoveKind,
    from: Option<Status>,
    to: Status,
    retries: u32,
    note: &str,
) -> Result<(), TicketError> {
    tx.execute(
        "INSERT INTO ticket_events(ticket_id,at,actor,kind,from_status,to_status,retries,note) VALUES(?1,?2,?3,?4,?5,?6,?7,?8)",
        params![ticket, at, actor, kind.as_str(), from.map(Status::as_str), to.as_str(), retries, note],
    )
    .map_err(st)?;
    Ok(())
}

fn required(field: &str, value: &str) -> Result<(), TicketError> {
    if value.trim().is_empty() {
        Err(invalid(field, "is empty"))
    } else {
        Ok(())
    }
}

impl Store {
    /// One write transaction, taken before the first read (`BEGIN IMMEDIATE`), so the app and `seqd` stepping the same
    /// ticket cannot both read the old status. An error rolls everything back.
    fn ticket_write<T>(
        &self,
        f: impl FnOnce(&Transaction<'_>) -> Result<T, TicketError>,
    ) -> Result<T, TicketError> {
        let tx =
            Transaction::new_unchecked(&self.conn, TransactionBehavior::Immediate).map_err(st)?;
        let out = f(&tx)?;
        tx.commit().map_err(st)?;
        Ok(out)
    }

    pub fn enqueue_factory(
        &self,
        id: i64,
        worktree: &str,
        branch: &str,
    ) -> Result<(), TicketError> {
        required("worktree", worktree)?;
        required("branch", branch)?;
        self.ticket_write(|tx| {
            let status: Option<String> = tx
                .query_row("SELECT status FROM tickets WHERE id=?1", [id], |r| r.get(0))
                .optional()
                .map_err(st)?;
            let status = status.ok_or(TicketError::NoSuchTicket { id })?;
            if status != Status::Checking.as_str() {
                return Err(invalid("status", "ticket must be checking"));
            }
            let exists = tx
                .query_row(
                    "SELECT EXISTS(SELECT 1 FROM factory_queue WHERE ticket_id=?1)",
                    [id],
                    |r| r.get::<_, bool>(0),
                )
                .map_err(st)?;
            if exists {
                return Err(invalid("ticket", "already queued"));
            }
            tx.execute(
                "INSERT INTO factory_queue(ticket_id,worktree,branch) VALUES(?1,?2,?3)",
                params![id, worktree.trim(), branch.trim()],
            )
            .map_err(st)?;
            Ok(())
        })
    }

    pub fn factory_queue(&self) -> Result<Vec<FactoryQueueEntry>, TicketError> {
        self.conn
            .prepare_cached("SELECT id,ticket_id,worktree,branch FROM factory_queue ORDER BY id")
            .map_err(st)?
            .query_map([], |r| {
                Ok(FactoryQueueEntry {
                    id: r.get(0)?,
                    ticket_id: r.get(1)?,
                    worktree: r.get(2)?,
                    branch: r.get(3)?,
                })
            })
            .map_err(st)?
            .collect::<rusqlite::Result<_>>()
            .map_err(st)
    }

    /// The history of one ticket (`None`: of every ticket), as `(ticket id, event)` in ticket then event order.
    fn ticket_history(&self, ticket: Option<i64>) -> Result<Vec<(i64, HistoryEvent)>, TicketError> {
        let mut q = self
            .conn
            .prepare_cached(
                "SELECT ticket_id,id,at,actor,kind,from_status,to_status,retries,note FROM ticket_events
                 WHERE ?1 IS NULL OR ticket_id=?1 ORDER BY ticket_id, id",
            )
            .map_err(st)?;
        let rows = q
            .query_map([ticket], |r| {
                Ok((
                    r.get::<_, i64>(0)?,
                    r.get::<_, i64>(1)?,
                    r.get::<_, i64>(2)?,
                    r.get::<_, String>(3)?,
                    r.get::<_, String>(4)?,
                    r.get::<_, Option<String>>(5)?,
                    r.get::<_, String>(6)?,
                    r.get::<_, u32>(7)?,
                    r.get::<_, String>(8)?,
                ))
            })
            .map_err(st)?;
        let mut out = vec![];
        for row in rows {
            let (ticket, id, at, actor, kind, from, to, retries, note) = row.map_err(st)?;
            let kind =
                MoveKind::parse(&kind).ok_or_else(|| unknown("event kind", ticket, &kind))?;
            let from = match from {
                Some(f) => Some(Status::parse(&f).ok_or_else(|| unknown("status", ticket, &f))?),
                None => None,
            };
            let to = Status::parse(&to).ok_or_else(|| unknown("status", ticket, &to))?;
            out.push((
                ticket,
                HistoryEvent {
                    id,
                    at,
                    actor,
                    kind,
                    from,
                    to,
                    retries,
                    note,
                },
            ));
        }
        Ok(out)
    }

    /// File a ticket: `queued`, with its `filed` event, in one transaction. A parent must exist.
    pub fn file_ticket(&self, new: &NewTicket) -> Result<Ticket, TicketError> {
        self.file_ticket_in(new, None, &TicketExtra::default())
    }

    /// File a ticket with the fields of [`TicketExtra`]: into `later` instead of `queued` when it says so.
    pub fn file_ticket_with(
        &self,
        new: &NewTicket,
        extra: &TicketExtra,
    ) -> Result<Ticket, TicketError> {
        self.file_ticket_in(new, None, extra)
    }

    /// File a ticket scoped to one factory; the id is not checked against the factory table.
    pub fn file_ticket_for_factory(
        &self,
        new: &NewTicket,
        factory: &str,
    ) -> Result<Ticket, TicketError> {
        required("factory", factory.trim())?;
        self.file_ticket_in(new, Some(factory.trim()), &TicketExtra::default())
    }

    fn file_ticket_in(
        &self,
        new: &NewTicket,
        factory: Option<&str>,
        extra: &TicketExtra,
    ) -> Result<Ticket, TicketError> {
        let project = extra
            .project
            .as_deref()
            .map(str::trim)
            .filter(|p| !p.is_empty());
        let workspace = extra
            .workspace
            .as_deref()
            .map(str::trim)
            .filter(|w| !w.is_empty());
        let stamped = match (factory, project, workspace) {
            (None, None, Some(w)) => self.default_factory(w)?,
            _ => None,
        };
        if let (None, Some(p)) = (factory, project) {
            let home: Option<String> = self
                .conn
                .query_row("SELECT workspace_id FROM factories WHERE id=?1", [p], |r| {
                    r.get(0)
                })
                .optional()
                .map_err(st)?;
            match home {
                None => return Err(invalid("project", "is not a project")),
                Some(h) if workspace.is_some_and(|w| w != h) => {
                    return Err(invalid("project", "belongs to another workspace"))
                }
                _ => {}
            }
        }
        let factory = factory.or(project).or(stamped.as_deref());
        let title = new.title.trim();
        let status = if extra.later {
            Status::Later
        } else {
            Status::Queued
        };
        let priority = extra.priority.map(|p| match p {
            Priority::Low => "low",
            Priority::Med => "med",
            Priority::High => "high",
        });
        required("title", title)?;
        required("actor", &new.actor)?;
        let checks: Vec<&str> = new
            .checks
            .iter()
            .map(|c| c.trim())
            .filter(|c| !c.is_empty())
            .collect();
        let checks = crate::json_to_string(&checks).map_err(st)?;
        let mut ids = std::collections::HashSet::new();
        let acceptance: Vec<AcceptanceItem> = new
            .acceptance
            .iter()
            .map(|item| {
                let id = item.id.trim();
                let text = item.text.trim();
                required("acceptance.id", id)?;
                required("acceptance.text", text)?;
                if !ids.insert(id) {
                    return Err(invalid("acceptance.id", "is duplicated"));
                }
                Ok(AcceptanceItem {
                    id: id.into(),
                    text: text.into(),
                    passes: false,
                })
            })
            .collect::<Result<_, TicketError>>()?;
        let acceptance = crate::json_to_string(&acceptance).map_err(st)?;
        let role = new
            .role
            .as_deref()
            .unwrap_or(new.kind.default_role())
            .trim();
        let id = self.ticket_write(|tx| {
            if let Some(p) = new.parent {
                let there = tx
                    .query_row("SELECT 1 FROM tickets WHERE id=?1", [p], |_| Ok(()))
                    .optional()
                    .map_err(st)?;
                if there.is_none() {
                    return Err(TicketError::NoSuchTicket { id: p });
                }
            }
            let at = now();
            tx.execute(
                "INSERT INTO tickets(type,title,spec,checks,acceptance,role,agent,model,status,links,retries,cost_usd,parent_id,created_at,updated_at,factory_id,priority,captain,prompt,spec_by)
                 VALUES(?1,?2,?3,?4,?5,?6,?7,?8,?9,'[]',0,NULL,?10,?11,?11,?12,?13,?14,?15,?16)",
                params![
                    new.kind.as_str(),
                    title,
                    new.spec.trim(),
                    checks,
                    acceptance,
                    role,
                    new.agent.trim(),
                    new.model.trim(),
                    status.as_str(),
                    new.parent,
                    at,
                    factory,
                    priority,
                    extra.pilot,
                    extra.prompt,
                    extra.spec_by
                ],
            )
            .map_err(st)?;
            let id = tx.last_insert_rowid();
            let position: i64 = tx.query_row(
                "SELECT COALESCE(MAX(board_order),-1)+1 FROM tickets WHERE status=?1 AND id<>?2",
                params![status.as_str(), id],
                |r| r.get(0),
            ).map_err(st)?;
            tx.execute("UPDATE tickets SET board_order=?2 WHERE id=?1", params![id, position]).map_err(st)?;
            add_event(tx, id, at, new.actor.trim(), MoveKind::Filed, None, status, 0, "")?;
            Ok(id)
        })?;
        self.ticket(id)?.ok_or(TicketError::NoSuchTicket { id })
    }

    pub fn enqueue_native_gate(
        &self,
        id: i64,
        worktree: &str,
        branch: &str,
    ) -> Result<(), TicketError> {
        required("worktree", worktree)?;
        required("branch", branch)?;
        self.ticket_write(|tx| {
            let status: Option<String> = tx
                .query_row("SELECT status FROM tickets WHERE id=?1", [id], |r| r.get(0))
                .optional()
                .map_err(st)?;
            let status = status.ok_or(TicketError::NoSuchTicket { id })?;
            if status != Status::Building.as_str() {
                return Err(invalid("status", "must be building"));
            }
            tx.execute(
                "INSERT INTO native_gate_queue(ticket_id,worktree,branch) VALUES(?1,?2,?3)",
                params![id, worktree.trim(), branch.trim()],
            )
            .map_err(st)?;
            Ok(())
        })
    }

    pub fn native_gate_queue(&self) -> Result<Vec<(i64, String, String)>, TicketError> {
        self.conn
            .prepare_cached(
                "SELECT ticket_id,worktree,branch FROM native_gate_queue ORDER BY sequence",
            )
            .map_err(st)?
            .query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))
            .map_err(st)?
            .collect::<Result<Vec<_>, _>>()
            .map_err(st)
    }

    /// A ticket with its whole history.
    pub fn ticket(&self, id: i64) -> Result<Option<Ticket>, TicketError> {
        let row = self
            .conn
            .prepare_cached(&format!("{TICKET_COLS} WHERE id=?1"))
            .map_err(st)?
            .query_row([id], ticket_row)
            .optional()
            .map_err(st)?;
        let Some(row) = row else {
            return Ok(None);
        };
        let history = self
            .ticket_history(Some(id))?
            .into_iter()
            .map(|(_, e)| e)
            .collect();
        ticket_of(row, history).map(Some)
    }

    /// Change only the title of an existing ticket. A retitle does not add a status history event.
    pub fn retitle_ticket(&self, id: i64, title: &str) -> Result<Ticket, TicketError> {
        let title = title.trim();
        required("title", title)?;
        self.ticket_write(|tx| {
            let changed = tx
                .execute(
                    "UPDATE tickets SET title=?2,updated_at=?3 WHERE id=?1",
                    params![id, title, now()],
                )
                .map_err(st)?;
            if changed == 0 {
                return Err(TicketError::NoSuchTicket { id });
            }
            Ok(())
        })?;
        self.ticket(id)?.ok_or(TicketError::NoSuchTicket { id })
    }

    pub fn ticket_approvals(
        &self,
        id: i64,
    ) -> Result<std::collections::BTreeMap<String, bool>, TicketError> {
        let approvals: String = self
            .conn
            .query_row("SELECT approvals FROM tickets WHERE id=?1", [id], |row| {
                row.get(0)
            })
            .optional()
            .map_err(st)?
            .ok_or(TicketError::NoSuchTicket { id })?;
        crate::json_from_str(&approvals).map_err(st)
    }

    pub fn set_ticket_approvals(
        &self,
        id: i64,
        approvals: &std::collections::BTreeMap<String, bool>,
    ) -> Result<(), TicketError> {
        for name in approvals.keys() {
            required("approval name", name)?;
        }
        let approvals = crate::json_to_string(approvals).map_err(st)?;
        self.ticket_write(|tx| {
            let changed = tx
                .execute(
                    "UPDATE tickets SET approvals=?2 WHERE id=?1",
                    params![id, approvals],
                )
                .map_err(st)?;
            if changed == 0 {
                return Err(TicketError::NoSuchTicket { id });
            }
            Ok(())
        })
    }

    pub fn edit_ticket_spec(&self, id: i64, spec: &str) -> Result<Ticket, TicketError> {
        self.ticket_write(|tx| {
            let changed = tx
                .execute(
                    "UPDATE tickets SET spec=?2,updated_at=?3 WHERE id=?1",
                    params![id, spec, now()],
                )
                .map_err(st)?;
            if changed == 0 {
                return Err(TicketError::NoSuchTicket { id });
            }
            Ok(())
        })?;
        self.ticket(id)?.ok_or(TicketError::NoSuchTicket { id })
    }

    /// Add a link to a ticket without moving it (a pair already there is kept once). No history event: the status stays.
    pub fn link_ticket(&self, id: i64, link: &Link) -> Result<Ticket, TicketError> {
        link.check()?;
        self.ticket_write(|tx| {
            let links: String = tx
                .query_row("SELECT links FROM tickets WHERE id=?1", [id], |r| r.get(0))
                .optional()
                .map_err(st)?
                .ok_or(TicketError::NoSuchTicket { id })?;
            let mut links: Vec<Link> = crate::json_from_str(&links).map_err(st)?;
            let l = Link::new(&link.key, link.value.trim());
            if !links.contains(&l) {
                links.push(l);
            }
            tx.execute(
                "UPDATE tickets SET links=?2, updated_at=?3 WHERE id=?1",
                params![id, crate::json_to_string(&links).map_err(st)?, now()],
            )
            .map_err(st)?;
            Ok(())
        })?;
        self.ticket(id)?.ok_or(TicketError::NoSuchTicket { id })
    }

    pub fn edit_ticket(&self, id: i64, edit: &TicketEdit) -> Result<Ticket, TicketError> {
        validate_acceptance(&edit.acceptance)?;
        let acceptance = crate::json_to_string(&edit.acceptance).map_err(st)?;
        self.ticket_write(|tx| {
            let changed = tx
                .execute(
                    "UPDATE tickets SET spec=?2,role=?3,agent=?4,model=?5,acceptance=?6,updated_at=?7 WHERE id=?1",
                    params![id, edit.spec.trim(), edit.role.trim(), edit.agent.trim(), edit.model.trim(), acceptance, now()],
                )
                .map_err(st)?;
            if changed == 0 {
                return Err(TicketError::NoSuchTicket { id });
            }
            Ok(())
        })?;
        self.ticket(id)?.ok_or(TicketError::NoSuchTicket { id })
    }

    pub fn delete_ticket(&self, id: i64) -> Result<(), TicketError> {
        self.ticket_write(|tx| {
            tx.execute("UPDATE tickets SET parent_id=NULL WHERE parent_id=?1", [id])
                .map_err(st)?;
            for table in ["ticket_events", "native_gate_queue", "factory_queue"] {
                tx.execute(&format!("DELETE FROM {table} WHERE ticket_id=?1"), [id])
                    .map_err(st)?;
            }
            match tx
                .execute("DELETE FROM tickets WHERE id=?1", [id])
                .map_err(st)?
            {
                0 => Err(TicketError::NoSuchTicket { id }),
                _ => Ok(()),
            }
        })
    }

    /// Every ticket (or those in one status), in board order and ID order, each with its history.
    pub fn tickets(&self, status: Option<Status>) -> Result<Vec<Ticket>, TicketError> {
        self.tickets_in(status, None, None)
    }

    /// The tickets filed for one factory (or those in one status), in board order, each with its history.
    pub fn tickets_for_factory(
        &self,
        factory: &str,
        status: Option<Status>,
    ) -> Result<Vec<Ticket>, TicketError> {
        self.tickets_in(status, Some(factory.trim()), None)
    }

    /// The tickets filed for the factories of one workspace (`factories.workspace_id`), in board order, each with its history.
    pub fn tickets_for_workspace(&self, workspace: &str) -> Result<Vec<Ticket>, TicketError> {
        self.tickets_in(None, None, Some(workspace))
    }

    /// Adds project `project`'s factory `id` to `workspace` (one per project).
    pub fn factory_add(
        &self,
        id: &str,
        workspace: &str,
        project: &str,
        name: &str,
    ) -> Result<(), TicketError> {
        self.conn
            .execute(
                "INSERT INTO factories(id,workspace_id,project_id,name) VALUES(?1,?2,?3,?4)",
                params![id.trim(), workspace.trim(), project.trim(), name.trim()],
            )
            .map_err(st)?;
        Ok(())
    }

    /// The workspace's default project: its first factory. Tickets with no project show on its board.
    pub fn default_factory(&self, workspace: &str) -> Result<Option<String>, TicketError> {
        self.conn
            .query_row(
                "SELECT id FROM factories WHERE workspace_id=?1 ORDER BY rowid LIMIT 1",
                [workspace],
                |r| r.get(0),
            )
            .optional()
            .map_err(st)
    }

    /// The workspace's projects (its factories) as (id, name), the default one first.
    pub fn factories_in(&self, workspace: &str) -> Result<Vec<(String, String)>, TicketError> {
        let mut q = self
            .conn
            .prepare_cached("SELECT id,name FROM factories WHERE workspace_id=?1 ORDER BY rowid")
            .map_err(st)?;
        let rows = q
            .query_map([workspace], |r| Ok((r.get(0)?, r.get(1)?)))
            .map_err(st)?;
        rows.collect::<Result<_, _>>().map_err(st)
    }

    fn tickets_in(
        &self,
        status: Option<Status>,
        factory: Option<&str>,
        workspace: Option<&str>,
    ) -> Result<Vec<Ticket>, TicketError> {
        let rows: Vec<TicketRow> = self
            .conn
            .prepare_cached(&format!(
                "{TICKET_COLS} WHERE (?1 IS NULL OR status=?1) AND (?2 IS NULL OR factory_id=?2) AND (?3 IS NULL OR factory_id IN (SELECT id FROM factories WHERE workspace_id=?3)) ORDER BY board_order,id"
            ))
            .map_err(st)?
            .query_map(params![status.map(Status::as_str), factory, workspace], ticket_row)
            .map_err(st)?
            .collect::<rusqlite::Result<_>>()
            .map_err(st)?;
        let mut by_ticket: std::collections::HashMap<i64, Vec<HistoryEvent>> = Default::default();
        if !rows.is_empty() {
            for (t, e) in self.ticket_history(None)? {
                by_ticket.entry(t).or_default().push(e);
            }
        }
        rows.into_iter()
            .map(|row| {
                let h = by_ticket.remove(&row.0).unwrap_or_default();
                ticket_of(row, h)
            })
            .collect()
    }

    pub fn order_tickets(&self, requested: &[i64]) -> Result<(), TicketError> {
        self.ticket_write(|tx| {
            let mut q = tx
                .prepare("SELECT id,status FROM tickets ORDER BY status,board_order,id")
                .map_err(st)?;
            let rows = q
                .query_map([], |r| Ok((r.get::<_, i64>(0)?, r.get::<_, String>(1)?)))
                .map_err(st)?
                .collect::<rusqlite::Result<Vec<_>>>()
                .map_err(st)?;
            drop(q);
            let mut by_status: std::collections::BTreeMap<String, Vec<i64>> = Default::default();
            let mut known = std::collections::HashMap::new();
            for (id, status) in rows {
                by_status.entry(status.clone()).or_default().push(id);
                known.insert(id, status);
            }
            let mut seen = std::collections::HashSet::new();
            let mut ordered: std::collections::BTreeMap<String, Vec<i64>> = Default::default();
            for id in requested {
                if seen.insert(*id) {
                    if let Some(status) = known.get(id) {
                        ordered.entry(status.clone()).or_default().push(*id);
                    }
                }
            }
            for (status, ids) in by_status {
                let list = ordered.entry(status).or_default();
                list.extend(ids.into_iter().filter(|id| !seen.contains(id)));
                for (position, id) in list.iter().enumerate() {
                    tx.execute(
                        "UPDATE tickets SET board_order=?2 WHERE id=?1",
                        params![id, position as i64],
                    )
                    .map_err(st)?;
                }
            }
            Ok(())
        })
    }

    /// How many tickets the store holds.
    pub fn ticket_count(&self) -> Result<i64, TicketError> {
        self.conn
            .query_row("SELECT COUNT(*) FROM tickets", [], |r| r.get(0))
            .map_err(st)
    }

    /// The factory's log across tickets, newest first, keyset-paged on the event id: at most `limit` events (1 to
    /// [`MAX_EVENT_PAGE`]) with an id below `before_id` (`None`: from the newest). `next_before` is the last id of a page
    /// that has older events behind it, so a page that ends exactly at the oldest event says so and no page is empty.
    pub fn factory_events(
        &self,
        before_id: Option<i64>,
        limit: usize,
    ) -> Result<EventPage, TicketError> {
        let limit = limit.clamp(1, MAX_EVENT_PAGE);
        let mut q = self
            .conn
            .prepare_cached(
                "SELECT e.id,e.ticket_id,t.title,e.at,e.actor,e.kind,e.from_status,e.to_status,e.note
                 FROM ticket_events e JOIN tickets t ON t.id=e.ticket_id
                 WHERE ?1 IS NULL OR e.id<?1 ORDER BY e.id DESC LIMIT ?2",
            )
            .map_err(st)?;
        let rows = q
            .query_map(params![before_id, limit as i64 + 1], |r| {
                Ok((
                    r.get::<_, i64>(0)?,
                    r.get::<_, i64>(1)?,
                    r.get::<_, String>(2)?,
                    r.get::<_, i64>(3)?,
                    r.get::<_, String>(4)?,
                    r.get::<_, String>(5)?,
                    r.get::<_, Option<String>>(6)?,
                    r.get::<_, String>(7)?,
                    r.get::<_, String>(8)?,
                ))
            })
            .map_err(st)?;
        let mut events = vec![];
        for row in rows {
            let (id, ticket_id, ticket_title, at, actor, kind, from, to, note) = row.map_err(st)?;
            let kind =
                MoveKind::parse(&kind).ok_or_else(|| unknown("event kind", ticket_id, &kind))?;
            let from = match from {
                Some(f) => Some(Status::parse(&f).ok_or_else(|| unknown("status", ticket_id, &f))?),
                None => None,
            };
            let to = Status::parse(&to).ok_or_else(|| unknown("status", ticket_id, &to))?;
            events.push(FactoryEvent {
                id,
                ticket_id,
                ticket_title,
                at,
                actor,
                kind,
                from,
                to,
                note,
            });
        }
        let more = events.len() > limit;
        events.truncate(limit);
        let next_before = if more {
            events.last().map(|e| e.id)
        } else {
            None
        };
        Ok(EventPage {
            events,
            next_before,
        })
    }

    /// Move a ticket to `to` when the table allows it (a return to building is [`Store::fail_ticket`]).
    pub fn move_ticket(&self, id: i64, to: Status, step: &Step) -> Result<Ticket, TicketError> {
        self.step_ticket(id, Action::Move(to), step, false)
    }

    /// Orchestrator hygiene (T-176): the two reopen edges that [`transition`] keeps closed so a normal move still treats
    /// done and failed as ends. Failed to queued requeues a ticket; done to checking undoes a done mark whose commit is
    /// not on main. Every other pair goes through [`decide`] as usual.
    pub fn hygiene_move(&self, id: i64, to: Status, step: &Step) -> Result<Ticket, TicketError> {
        self.step_ticket(id, Action::Move(to), step, true)
    }

    /// The person drags a queued ticket into Later: it waits there until Start (`ticket_start`). Only a queued ticket
    /// parks; one already on the line stays there.
    pub fn park_ticket(&self, id: i64, step: &Step) -> Result<Ticket, TicketError> {
        self.step_ticket(id, Action::Move(Status::Later), step, true)
    }

    /// The ticket's check, gate or review failed, for `step.note` (required): back to building with one more failed
    /// round, or to the person after [`MAX_FAILED_ROUNDS`].
    pub fn fail_ticket(&self, id: i64, step: &Step) -> Result<Ticket, TicketError> {
        required("reason", &step.note)?;
        self.step_ticket(id, Action::Fail, step, false)
    }

    fn step_ticket(
        &self,
        id: i64,
        action: Action,
        step: &Step,
        reopen: bool,
    ) -> Result<Ticket, TicketError> {
        required("actor", &step.actor)?;
        for l in &step.links {
            l.check()?;
        }
        if let Some(c) = step.cost_usd {
            if !c.is_finite() || c < 0.0 {
                return Err(invalid("cost", "must be a finite amount, not negative"));
            }
        }
        self.ticket_write(|tx| {
            let row = tx
                .query_row(
                    "SELECT status,retries,links,cost_usd,agent,model FROM tickets WHERE id=?1",
                    [id],
                    |r| {
                        Ok((
                            r.get::<_, String>(0)?,
                            r.get::<_, u32>(1)?,
                            r.get::<_, String>(2)?,
                            r.get::<_, Option<f64>>(3)?,
                            r.get::<_, String>(4)?,
                            r.get::<_, String>(5)?,
                        ))
                    },
                )
                .optional()
                .map_err(st)?;
            let Some((status, retries, links, cost, agent, model)) = row else {
                return Err(TicketError::NoSuchTicket { id });
            };
            let from = Status::parse(&status).ok_or_else(|| unknown("status", id, &status))?;
            let d = match (reopen, action) {
                (true, Action::Move(to))
                    if matches!(
                        (from, to),
                        (Status::Failed, Status::Queued) | (Status::Done, Status::Checking)
                    ) =>
                {
                    Decision {
                        to,
                        kind: MoveKind::Reopen,
                        retries: 0,
                    }
                }
                (true, Action::Move(Status::Later)) if from == Status::Queued => Decision {
                    to: Status::Later,
                    kind: MoveKind::Park,
                    retries,
                },
                _ => decide(from, retries, action).map_err(|e| with_id(e, id))?,
            };
            let mut links: Vec<Link> = crate::json_from_str(&links).map_err(st)?;
            for l in &step.links {
                let l = Link::new(&l.key, l.value.trim());
                if !links.contains(&l) {
                    links.push(l);
                }
            }
            let cost = match (cost, step.cost_usd) {
                (c, None) => c,
                (None, Some(add)) => Some(add),
                (Some(c), Some(add)) => Some(c + add),
            };
            let pick = |new: &Option<String>, old: String| {
                new.as_deref()
                    .map(|s| s.trim().to_string())
                    .unwrap_or(old)
            };
            let at = now();
            let position: i64 = tx.query_row(
                "SELECT COALESCE(MAX(board_order),-1)+1 FROM tickets WHERE status=?1 AND id<>?2",
                params![d.to.as_str(), id],
                |r| r.get(0),
            ).map_err(st)?;
            tx.execute(
                "UPDATE tickets SET status=?2,retries=?3,links=?4,cost_usd=?5,agent=?6,model=?7,updated_at=?8,board_order=?9 WHERE id=?1",
                params![
                    id,
                    d.to.as_str(),
                    d.retries,
                    crate::json_to_string(&links).map_err(st)?,
                    cost,
                    pick(&step.agent, agent),
                    pick(&step.model, model),
                    at,
                    position
                ],
            )
            .map_err(st)?;
            add_event(
                tx,
                id,
                at,
                step.actor.trim(),
                d.kind,
                Some(from),
                d.to,
                d.retries,
                step.note.trim(),
            )
        })?;
        self.ticket(id)?.ok_or(TicketError::NoSuchTicket { id })
    }
}

/// A refusal from [`decide`], naming the ticket.
fn with_id(e: TicketError, ticket: i64) -> TicketError {
    match e {
        TicketError::Illegal {
            from, to, allowed, ..
        } => TicketError::Illegal {
            id: Some(ticket),
            from,
            to,
            allowed,
        },
        TicketError::ReturnNeedsFail { from, .. } => TicketError::ReturnNeedsFail {
            id: Some(ticket),
            from,
        },
        TicketError::NothingToFail { status, .. } => TicketError::NothingToFail {
            id: Some(ticket),
            status,
        },
        other => other,
    }
}
