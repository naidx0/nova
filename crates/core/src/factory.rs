//! The software factory board (docs/plans/PLAN-software-factory.md, slice 2): what the Overview draws from the tickets.
//! Each ticket gets its reader column ([`Group`]), how long it has been in its stage, the last reason it was sent back, the
//! latest check of its branch and the moves the line allows from here. The "needs you" items come from rules here, not from
//! the UI: a ticket waiting for the person, one the line gave up on, one whose latest check in this attempt failed, and one
//! stuck in an open stage past a threshold. [`view`] is pure; [`Store::factory_view`] reads the store and the gate runs.
use crate::control::NewGateRun;
use crate::diffstat::{self, Diffstat, BRANCH_MISSING};
use crate::store::Store;
use crate::tickets::{
    next_moves, Link, MoveKind, NewTicket, Status, Step, Ticket, TicketError, TicketType,
    MAX_FAILED_ROUNDS,
};
use rusqlite::{params, OptionalExtension};
use serde::Serialize;
use std::collections::{BTreeSet, HashMap, HashSet};
use std::path::{Path, PathBuf};

const MIN: i64 = 60 * 1000;
const HOUR: i64 = 60 * MIN;

/// A ticket in planning, building, checking, gates or review for longer than this needs the person, whatever its checks say
/// (owner, Oct 30 2026: "1:15", read as 1 h 15 min; it was 2 h). Queued work is waiting for a free builder, not stuck. The
/// Tauri command passes this; tests pass their own.
pub const STUCK_AFTER_MS: i64 = 75 * MIN;

/// A live check whose log has not grown for longer than this is stuck ("No output for 12 min").
pub const SILENT_AFTER_MS: i64 = 10 * MIN;

/// A live check, or its current step, past this many times its usual time is stuck ("Check running 34 min, usually 15 min").
pub const SLOW_FACTOR: i64 = 2;

/// The relative signals wait until a check or step has run this long, so a step that usually takes 20 s is not stuck at 41 s.
pub const SLOW_FLOOR_MS: i64 = 10 * MIN;

/// The actor name the app writes for the person's own moves. A ticket the person gave up on does not ask for them again.
pub const PERSON: &str = "person";

/// The board's reader columns. Needs-person and failed tickets have none: they are in the needs-you strip.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum Group {
    /// Planning and building.
    Working,
    /// Checking, gates and review.
    Checking,
    /// Queued.
    Waiting,
    Done,
}

impl Group {
    pub fn of(s: Status) -> Option<Group> {
        match s {
            Status::Planning | Status::Building => Some(Group::Working),
            Status::Checking | Status::Gates | Status::Review => Some(Group::Checking),
            Status::Queued => Some(Group::Waiting),
            Status::Done => Some(Group::Done),
            Status::Failed | Status::NeedsPerson | Status::Later => None,
        }
    }
}

/// The redesign's five board columns (screen 501), and Later (502), which is off the board. A ticket whose needs-you item
/// is needs-person, a failed check or stuck is in `needs`, whatever its status.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum Column {
    /// Queued.
    Queued,
    /// Planning and building.
    Running,
    /// Checking, gates and review.
    Checking,
    /// Needs-person, a failed check, or stuck.
    Needs,
    /// Done, and failed (with its reason).
    Done,
    /// Parked until the person starts it.
    Later,
}

impl Column {
    /// The board's columns in order, with their titles.
    pub const BOARD: [(Column, &'static str); 5] = [
        (Column::Queued, "Queued"),
        (Column::Running, "Running"),
        (Column::Checking, "Checking"),
        (Column::Needs, "Needs you"),
        (Column::Done, "Done"),
    ];

    pub fn of(s: Status, need: Option<NeedKind>) -> Column {
        match (need, s) {
            (Some(NeedKind::NeedsPerson | NeedKind::CheckFailed | NeedKind::Stuck), _) => {
                Column::Needs
            }
            (_, Status::Queued) => Column::Queued,
            (_, Status::Planning | Status::Building) => Column::Running,
            (_, Status::Checking | Status::Gates | Status::Review) => Column::Checking,
            (_, Status::NeedsPerson) => Column::Needs,
            (_, Status::Done | Status::Failed) => Column::Done,
            (_, Status::Later) => Column::Later,
        }
    }
}

/// The latest finished check of a branch (a gate run, from any project), as the board reads it.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct BranchCheck {
    /// The gate run's id.
    pub id: i64,
    pub branch: String,
    /// The gate's name.
    pub name: String,
    /// `pass`, `fail`, `timeout` or `error`.
    pub outcome: String,
    pub passed: bool,
    /// When the run started (milliseconds since the epoch).
    pub at: i64,
}

impl BranchCheck {
    pub fn new(id: i64, branch: &str, name: &str, outcome: &str, at: i64) -> Self {
        Self {
            id,
            branch: branch.into(),
            name: name.into(),
            outcome: outcome.into(),
            passed: outcome == "pass",
            at,
        }
    }

    /// What went wrong, as one sentence: "UI tests failed on feat/canvas".
    fn failure(&self) -> String {
        let what = match self.outcome.as_str() {
            "timeout" => "timed out",
            "error" => "could not start",
            _ => "failed",
        };
        format!("{} {what} on {}", self.name, self.branch)
    }
}

/// A verify run still going on a branch (scripts/verify.mjs writes `<reports>/<id>/live.json` while it runs and removes it
/// when the report is written), with the usual times of its mode and its current step from the finished reports.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct LiveCheck {
    /// The report id, a local time stamp: "2026-10-30T17-41-22".
    pub id: String,
    pub branch: String,
    /// The verify mode: "touched", "fast", "batch" ...
    pub mode: String,
    /// When it started (milliseconds since the epoch).
    pub started: i64,
    /// When its log or status last changed.
    pub last_output: i64,
    /// The median time of the passing reports of this mode, when there is one.
    pub usual_ms: Option<i64>,
    /// The step running now ("ui e2e (83 files)"), since when, and the median time of that step where it passed.
    pub step: Option<String>,
    pub step_started: Option<i64>,
    pub step_usual_ms: Option<i64>,
}

/// Why a ticket needs the person. The order is the strip's order: the most urgent kind first.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum NeedKind {
    /// The line sent it to the person (by hand, or after the last failed round).
    NeedsPerson,
    /// Its latest check in this attempt failed and nothing newer ran.
    CheckFailed,
    /// In an open stage past the threshold.
    Stuck,
    /// The line gave up on it, and it was not filed again.
    Failed,
}

/// The one thing the needs-you item offers.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum NeedAction {
    /// Open the ticket and choose a move.
    Decide,
    /// Fail the check, gate or review with the check's reason: back to building, one failed round.
    SendBack,
    /// File a queued copy under the failed ticket.
    FileAgain,
}

/// One item of the needs-you strip.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Need {
    pub ticket: i64,
    pub title: String,
    pub kind: NeedKind,
    /// One sentence, shown as it is.
    pub reason: String,
    pub action: NeedAction,
    /// Since when it needs the person: the stage entry, or the failed check's start.
    pub since: i64,
}

/// A ticket as the board draws it.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Card {
    pub ticket: Ticket,
    /// Its one worker ([`Ticket::worker`]).
    pub worker: crate::tickets::Worker,
    /// `None` for needs-person and failed.
    pub group: Option<Group>,
    /// Its column on the redesigned board ([`Column::of`]).
    pub column: Column,
    /// When it entered its status (the event that put it there).
    pub since: i64,
    pub in_stage_ms: i64,
    pub stuck_badge: bool,
    /// The note of the last time it was sent back to building, while it is still open.
    pub sent_back: Option<String>,
    /// The latest check of its branch, when it has a branch and a check ran.
    pub last_check: Option<BranchCheck>,
    /// A verify run still going on its branch, when one is (read from the verify reports folder).
    pub live_check: Option<LiveCheck>,
    /// Where a move can take it from here (the table, without the return edge).
    pub moves: Vec<Status>,
    /// A check, gate or review can fail it (back to building with a reason).
    pub can_fail: bool,
}

/// The whole board: every ticket, newest stage entry first, and what needs the person, most urgent kind first.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct FactoryView {
    pub now: i64,
    pub stuck_after_ms: i64,
    pub cards: Vec<Card>,
    pub needs: Vec<Need>,
}

/// One column of the redesigned board.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct BoardColumn {
    pub id: Column,
    pub title: &'static str,
    pub cards: Vec<Card>,
}

/// The redesigned Factory page in one read: the five columns, Later, and the needs-you items with their reasons.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct FactoryBoard {
    pub now: i64,
    pub columns: Vec<BoardColumn>,
    pub later: Vec<Card>,
    pub needs: Vec<Need>,
}

/// The ticket's branch: its last `branch` link.
pub fn branch_of(t: &Ticket) -> Option<&str> {
    t.links
        .iter()
        .rev()
        .find(|l| l.key == "branch")
        .map(|l| l.value.as_str())
}

/// The last link of a ticket with this key.
fn link_of<'a>(t: &'a Ticket, key: &str) -> Option<&'a str> {
    t.links
        .iter()
        .rev()
        .find(|l| l.key == key)
        .map(|l| l.value.as_str())
}

/// Where a ticket's change is read from. Read after the store's lock is let go: git is the slow part.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DiffSource {
    pub branch: Option<String>,
    /// The ticket's `base` link; the repository's default branch when absent.
    pub base: Option<String>,
    /// The ticket's `repo` link, else the folder of the branch's latest gate run (a ticket names its branch, not its project).
    pub repo: Option<PathBuf>,
}

impl DiffSource {
    /// What the branch changed. A ticket with no branch or no known repository reads like a branch that is gone.
    pub fn read(&self) -> Result<Diffstat, String> {
        match (&self.branch, &self.repo) {
            (Some(branch), Some(repo)) => diffstat::diffstat(repo, self.base.as_deref(), branch),
            (branch, _) => Ok(Diffstat::missing(
                branch.as_deref().unwrap_or(""),
                self.base.as_deref().unwrap_or(""),
                BRANCH_MISSING,
            )),
        }
    }
}

/// When the ticket entered its status: the last event (every event changes the status), else its last update.
pub fn stage_since(t: &Ticket) -> i64 {
    t.history.last().map(|e| e.at).unwrap_or(t.updated_at)
}

/// When this attempt left building: the last building -> checking event. Checks that started before it ran on the code of
/// an earlier round.
fn attempt_since(t: &Ticket) -> Option<i64> {
    t.history
        .iter()
        .rev()
        .find(|e| e.from == Some(Status::Building) && e.to == Status::Checking)
        .map(|e| e.at)
}

/// The stage as the board's chip says it.
pub fn stage_word(s: Status) -> &'static str {
    match s {
        Status::Gates => "final checks",
        Status::NeedsPerson => "waiting for you",
        other => other.as_str(),
    }
}

/// Whole minutes: "45 min" under an hour, else "2 h" or "1 h 20 min" (owner, Oct 30 2026: "in Building 1 h 20 min"; it was
/// "3.3 h" over two hours).
pub fn duration(ms: i64) -> String {
    let m = (ms.max(0) + MIN / 2) / MIN;
    match (m / 60, m % 60) {
        (0, m) => format!("{m} min"),
        (h, 0) => format!("{h} h"),
        (h, m) => format!("{h} h {m} min"),
    }
}

/// Why a ticket in an open stage is stuck, or `None`. A live check on its branch speaks first, where its data allows: no output
/// for longer than [`SILENT_AFTER_MS`], then its current step past [`SLOW_FACTOR`] times that step's usual time, then the whole
/// run past that factor of its mode's usual time (both only after [`SLOW_FLOOR_MS`]). Else the absolute cap: in the stage
/// longer than `stuck_after_ms`.
pub fn stuck_reason(
    stage: Status,
    held: i64,
    live: Option<&LiveCheck>,
    now: i64,
    stuck_after_ms: i64,
) -> Option<String> {
    if let Some(l) = live {
        let quiet = now - l.last_output;
        if quiet > SILENT_AFTER_MS {
            return Some(format!("No output for {}", duration(quiet)));
        }
        let slow = |ran: i64, usual: Option<i64>| {
            usual.filter(|u| *u > 0 && ran > SLOW_FLOOR_MS && ran > SLOW_FACTOR * u)
        };
        if let (Some(step), Some(from)) = (&l.step, l.step_started) {
            if let Some(u) = slow(now - from, l.step_usual_ms) {
                return Some(format!(
                    "Step {step} running {}, usually {}",
                    duration(now - from),
                    duration(u)
                ));
            }
        }
        if let Some(u) = slow(now - l.started, l.usual_ms) {
            return Some(format!(
                "Check running {}, usually {}",
                duration(now - l.started),
                duration(u)
            ));
        }
    }
    (held > stuck_after_ms).then(|| {
        format!(
            "In {} {}, past {}",
            stage_word(stage),
            duration(held),
            duration(stuck_after_ms)
        )
    })
}

fn with_note(head: &str, note: &str) -> String {
    if note.is_empty() {
        head.to_string()
    } else {
        format!("{head}: {note}")
    }
}

/// The needs-you item of one ticket, if it has one: one per ticket, the status first, then a failed check, then stuck.
fn need_of(
    t: &Ticket,
    since: i64,
    check: Option<&BranchCheck>,
    live: Option<&LiveCheck>,
    refiled: &HashSet<i64>,
    now: i64,
    stuck_after_ms: i64,
) -> Option<Need> {
    let last = t.history.last();
    let note = last.map(|e| e.note.as_str()).unwrap_or("");
    let need = |kind, reason: String, action, since| Need {
        ticket: t.id,
        title: t.title.clone(),
        kind,
        reason,
        action,
        since,
    };
    match t.status {
        Status::NeedsPerson => {
            let head = if t.retries >= MAX_FAILED_ROUNDS {
                format!("Sent to you after {} failed rounds", t.retries)
            } else {
                "Sent to you".to_string()
            };
            Some(need(
                NeedKind::NeedsPerson,
                with_note(&head, note),
                NeedAction::Decide,
                since,
            ))
        }
        Status::Failed => {
            let by_person = last.is_some_and(|e| e.actor == PERSON);
            (!by_person && !refiled.contains(&t.id)).then(|| {
                need(
                    NeedKind::Failed,
                    with_note("Failed", note),
                    NeedAction::FileAgain,
                    since,
                )
            })
        }
        Status::Queued | Status::Done | Status::Later => None,
        open => {
            let failed_check = match (open, check, attempt_since(t)) {
                (Status::Checking | Status::Gates | Status::Review, Some(c), Some(from))
                    if !c.passed && c.at >= from =>
                {
                    Some(c)
                }
                _ => None,
            };
            if let Some(c) = failed_check {
                return Some(need(
                    NeedKind::CheckFailed,
                    c.failure(),
                    NeedAction::SendBack,
                    c.at,
                ));
            }
            stuck_reason(open, now - since, live, now, stuck_after_ms)
                .map(|reason| need(NeedKind::Stuck, reason, NeedAction::Decide, since))
        }
    }
}

/// The board from tickets and checks at `now`. `checks` may hold several runs per branch: the newest (by start, then id)
/// is the branch's latest.
pub fn view(
    tickets: Vec<Ticket>,
    checks: &[BranchCheck],
    now: i64,
    stuck_after_ms: i64,
) -> FactoryView {
    view_live(tickets, checks, &[], now, stuck_after_ms)
}

/// [`view`] with the verify runs still going: a ticket whose branch has one carries it, and the stuck rule reads it. When a
/// branch has several, the newest start wins.
pub fn view_live(
    tickets: Vec<Ticket>,
    checks: &[BranchCheck],
    live: &[LiveCheck],
    now: i64,
    stuck_after_ms: i64,
) -> FactoryView {
    let mut running: HashMap<&str, &LiveCheck> = HashMap::new();
    for l in live {
        let e = running.entry(l.branch.as_str()).or_insert(l);
        if l.started > e.started {
            *e = l;
        }
    }
    let mut latest: HashMap<&str, &BranchCheck> = HashMap::new();
    for c in checks {
        let e = latest.entry(c.branch.as_str()).or_insert(c);
        if (c.at, c.id) > (e.at, e.id) {
            *e = c;
        }
    }
    let refiled: HashSet<i64> = tickets.iter().filter_map(|t| t.parent).collect();
    let mut needs = vec![];
    let mut cards: Vec<Card> = tickets
        .into_iter()
        .map(|t| {
            let since = stage_since(&t);
            let check = branch_of(&t).and_then(|b| latest.get(b).copied());
            let run = branch_of(&t).and_then(|b| running.get(b).copied());
            let need = need_of(&t, since, check, run, &refiled, now, stuck_after_ms);
            let column = Column::of(t.status, need.as_ref().map(|n| n.kind));
            needs.extend(need);
            let open = !matches!(t.status, Status::Done | Status::Failed);
            let sent_back = open
                .then(|| {
                    t.history
                        .iter()
                        .rev()
                        .find(|e| e.kind == MoveKind::Return && !e.note.is_empty())
                        .map(|e| e.note.clone())
                })
                .flatten();
            Card {
                group: Group::of(t.status),
                column,
                since,
                in_stage_ms: (now - since).max(0),
                stuck_badge: t.status == Status::Building
                    && now.saturating_sub(since) > 45 * 60_000,
                sent_back,
                last_check: check.cloned(),
                live_check: run.cloned(),
                moves: next_moves(t.status),
                can_fail: matches!(t.status, Status::Checking | Status::Gates | Status::Review),
                worker: t.worker(),
                ticket: t,
            }
        })
        .collect();
    crate::sort::by_key(&mut cards, |c| std::cmp::Reverse((c.since, c.ticket.id)));
    crate::sort::by(&mut needs, &|a, b| {
        a.kind
            .cmp(&b.kind)
            .then((b.since, b.ticket).cmp(&(a.since, a.ticket)))
    });
    FactoryView {
        now,
        stuck_after_ms,
        cards,
        needs,
    }
}

fn st(e: impl std::fmt::Display) -> TicketError {
    TicketError::Store {
        message: e.to_string(),
    }
}

impl Store {
    /// Where ticket `id`'s change is read from ([`DiffSource::read`]).
    pub fn diff_source(&self, id: i64) -> Result<DiffSource, String> {
        let t = self
            .ticket(id)
            .map_err(|e| e.to_string())?
            .ok_or_else(|| format!("There is no ticket {id}."))?;
        let branch = branch_of(&t).map(String::from);
        let repo = match link_of(&t, "repo") {
            Some(r) => Some(PathBuf::from(r)),
            None => match &branch {
                Some(b) => self
                    .conn
                    .query_row(
                        "SELECT project FROM gate_runs WHERE branch=?1 ORDER BY at DESC, id DESC LIMIT 1",
                        [b],
                        |r| r.get::<_, String>(0),
                    )
                    .optional()
                    .map_err(|e| e.to_string())?
                    .map(PathBuf::from),
                None => None,
            },
        };
        Ok(DiffSource {
            branch,
            base: link_of(&t, "base").map(String::from),
            repo,
        })
    }

    /// 507 Merge, as the person: ticket `id`, waiting on them, merges its branch into main where its repository has main
    /// checked out (a fast-forward when it can, else a merge commit; a conflict is undone and changes nothing) and moves to
    /// done with the commit linked, which is then on main.
    pub fn merge_ticket(&self, id: i64) -> Result<Ticket, TicketError> {
        let t = self.ticket(id)?.ok_or(TicketError::NoSuchTicket { id })?;
        if t.status != Status::NeedsPerson {
            return Err(TicketError::Illegal {
                id: Some(id),
                from: t.status,
                to: Status::Done,
                allowed: next_moves(t.status),
            });
        }
        let bad = |reason: String| TicketError::Invalid {
            field: "merge".into(),
            reason,
        };
        let src = self.diff_source(id).map_err(st)?;
        let (Some(branch), Some(repo)) = (src.branch, src.repo) else {
            return Err(bad(format!(
                "ticket {id} names no branch and repository to merge"
            )));
        };
        let git = |args: &[&str]| {
            crate::worktree::git_with(
                &repo,
                args,
                std::time::Duration::from_secs(120),
                &[],
                64 * 1024,
            )
            .map_err(st)
        };
        let words = |o: &crate::process::BoundedOutput| {
            let e = String::from_utf8_lossy(if o.stderr.is_empty() {
                &o.stdout
            } else {
                &o.stderr
            })
            .trim()
            .to_string();
            e.lines().last().unwrap_or_default().to_string()
        };
        let head = git(&["symbolic-ref", "--quiet", "--short", "HEAD"])?;
        let on = String::from_utf8_lossy(&head.stdout).trim().to_string();
        if !head.success() || !matches!(on.as_str(), "main" | "master") {
            return Err(bad(format!(
                "main is not checked out in {}",
                repo.display()
            )));
        }
        let dirty = git(&["status", "--porcelain", "--untracked-files=no"])?;
        if !dirty.success() || !dirty.stdout.is_empty() {
            return Err(bad(format!(
                "{on} has uncommitted changes in {}",
                repo.display()
            )));
        }
        let message = format!("Merge branch '{branch}' (ticket {id})");
        let merged = git(&["merge", "--no-edit", "-m", &message, &branch])?;
        if !merged.success() {
            let _ = git(&["merge", "--abort"]);
            return Err(bad(format!(
                "{branch} does not merge into {on}: {}",
                words(&merged)
            )));
        }
        let sha = git(&["rev-parse", "HEAD"])?;
        let sha = String::from_utf8_lossy(&sha.stdout).trim().to_string();
        let step = Step {
            actor: PERSON.into(),
            note: format!("Merged into {on}"),
            links: vec![Link::new("commit", &sha)],
            ..Step::default()
        };
        refuse_done_off_main(&t, &step.links, &repo)?;
        self.move_ticket(id, Status::Done, &step)
    }

    /// The latest gate run of each branch, across projects (a ticket names its branch, not its project).
    fn branch_checks(&self, branches: &BTreeSet<&str>) -> Result<Vec<BranchCheck>, TicketError> {
        let mut q = self
            .conn
            .prepare_cached(
                "SELECT id,gate_name,outcome,at FROM gate_runs WHERE branch=?1 ORDER BY at DESC, id DESC LIMIT 1",
            )
            .map_err(st)?;
        let mut out = vec![];
        for b in branches {
            let row = q
                .query_row([b], |r| {
                    Ok((
                        r.get::<_, i64>(0)?,
                        r.get::<_, String>(1)?,
                        r.get::<_, String>(2)?,
                        r.get::<_, i64>(3)?,
                    ))
                })
                .optional()
                .map_err(st)?;
            if let Some((id, name, outcome, at)) = row {
                out.push(BranchCheck::new(id, b, &name, &outcome, at));
            }
        }
        Ok(out)
    }

    /// The redesigned board (screens 501 and 502): the cards of each column in board order, then Later, newest first.
    pub fn factory_board(&self, now: i64) -> Result<FactoryBoard, TicketError> {
        self.factory_board_in(now, None)
    }

    /// [`Store::factory_board`] of one project (its factory id): its own tickets, plus the ones with no project when it
    /// is its workspace's default project. `None` is the whole board.
    pub fn factory_board_in(
        &self,
        now: i64,
        project: Option<&str>,
    ) -> Result<FactoryBoard, TicketError> {
        let mut view = self.factory_view(now, STUCK_AFTER_MS)?;
        if let Some(p) = project {
            let mine: HashSet<i64> = self
                .conn
                .prepare_cached(
                    "SELECT id FROM tickets WHERE factory_id=?1 OR (factory_id IS NULL AND ?1=(SELECT f.id FROM factories f
                     WHERE f.workspace_id=(SELECT workspace_id FROM factories WHERE id=?1) ORDER BY f.rowid LIMIT 1))",
                )
                .map_err(st)?
                .query_map([p], |r| r.get(0))
                .map_err(st)?
                .collect::<rusqlite::Result<_>>()
                .map_err(st)?;
            view.cards.retain(|c| mine.contains(&c.ticket.id));
            view.needs.retain(|n| mine.contains(&n.ticket));
        }
        let order: Vec<i64> = self
            .conn
            .prepare_cached("SELECT id FROM tickets ORDER BY board_order, id")
            .map_err(st)?
            .query_map([], |r| r.get(0))
            .map_err(st)?
            .collect::<rusqlite::Result<_>>()
            .map_err(st)?;
        let order: HashMap<i64, usize> = order
            .into_iter()
            .enumerate()
            .map(|(i, id)| (id, i))
            .collect();
        let at = |id: i64| order.get(&id).copied().unwrap_or(usize::MAX);
        let mut cards = view.cards;
        crate::sort::by_key(&mut cards, |c| at(c.ticket.id));
        let columns = Column::BOARD
            .iter()
            .map(|(id, title)| BoardColumn {
                id: *id,
                title,
                cards: cards.iter().filter(|c| c.column == *id).cloned().collect(),
            })
            .collect();
        let mut later: Vec<Card> = cards
            .into_iter()
            .filter(|c| c.column == Column::Later)
            .collect();
        crate::sort::by_key(&mut later, |c| {
            std::cmp::Reverse((c.ticket.created_at, c.ticket.id))
        });
        Ok(FactoryBoard {
            now,
            columns,
            later,
            needs: view.needs,
        })
    }

    /// The board from every ticket and the latest gate run of each ticket's branch.
    pub fn factory_view(&self, now: i64, stuck_after_ms: i64) -> Result<FactoryView, TicketError> {
        self.factory_view_live(now, stuck_after_ms, &[])
    }

    /// [`Store::factory_view`] with the verify runs still going ([`live_checks`] of the reports folder).
    pub fn factory_view_live(
        &self,
        now: i64,
        stuck_after_ms: i64,
        live: &[LiveCheck],
    ) -> Result<FactoryView, TicketError> {
        let tickets = self.tickets(None)?;
        let branches: BTreeSet<&str> = tickets.iter().filter_map(branch_of).collect();
        let checks = self.branch_checks(&branches)?;
        Ok(view_live(tickets, &checks, live, now, stuck_after_ms))
    }

    pub fn file_rule_from_failure(
        &self,
        ticket_id: i64,
        event_id: i64,
        actor: &str,
    ) -> Result<Ticket, TicketError> {
        let source = self
            .ticket(ticket_id)?
            .ok_or(TicketError::NoSuchTicket { id: ticket_id })?;
        let event = source
            .history
            .iter()
            .find(|event| event.id == event_id)
            .ok_or_else(|| TicketError::Invalid {
                field: "event_id".into(),
                reason: format!("ticket {ticket_id} has no event {event_id}"),
            })?;
        if event.to != Status::Failed {
            return Err(TicketError::Invalid {
                field: "event_id".into(),
                reason: format!("event {event_id} did not move ticket {ticket_id} to failed"),
            });
        }
        self.file_ticket(&NewTicket {
            kind: TicketType::Test,
            title: format!("Make this a rule: {}", source.title),
            spec: format!(
                "Source ticket: {ticket_id}\nEvent: {event_id}\nTimestamp: {}\nActor: {}\nKind: {}\nFailure note: {}",
                event.at, event.actor, event.kind.as_str(), event.note
            ),
            checks: vec![],
            acceptance: vec![],
            role: None,
            agent: String::new(),
            model: String::new(),
            parent: Some(ticket_id),
            actor: actor.into(),
        })
    }

    /// File a failed ticket again: a queued copy (type, title, spec, checks, role, agent, model) with the failed one as its
    /// parent and no links. Refused for a ticket that is not failed, or one already filed again.
    pub fn refile_ticket(&self, id: i64, actor: &str) -> Result<Ticket, TicketError> {
        let t = self.ticket(id)?.ok_or(TicketError::NoSuchTicket { id })?;
        if t.status != Status::Failed {
            return Err(TicketError::Invalid {
                field: "status".into(),
                reason: format!(
                    "ticket {id} is {}; only a failed ticket is filed again",
                    t.status
                ),
            });
        }
        let child: Option<i64> = self
            .conn
            .query_row(
                "SELECT id FROM tickets WHERE parent_id=?1 ORDER BY id LIMIT 1",
                [id],
                |r| r.get(0),
            )
            .optional()
            .map_err(st)?;
        if let Some(c) = child {
            return Err(TicketError::Invalid {
                field: "status".into(),
                reason: format!("ticket {id} was already filed again as ticket {c}"),
            });
        }
        self.file_ticket(&NewTicket {
            kind: t.kind,
            title: t.title,
            spec: t.spec,
            checks: t.checks,
            acceptance: t.acceptance,
            role: Some(t.role),
            agent: t.agent,
            model: t.model,
            parent: Some(id),
            actor: actor.into(),
        })
    }

    /// Demo tickets for the driver and screenshots: every column, a ticket sent back, Done longer than its fold, and one of
    /// each needs-you kind but failed (a ticket sent to the person, a failed check, a stuck build). Does nothing when any
    /// ticket exists. Returns whether it seeded. Times are set back from `now` so the board reads like a working day.
    pub fn seed_demo_tickets(&self, now: i64) -> Result<bool, TicketError> {
        if !self.tickets(None)?.is_empty() {
            return Ok(false);
        }
        use Status::*;
        enum Do {
            To(Status),
            Back(&'static str),
        }
        struct Demo {
            kind: TicketType,
            title: &'static str,
            model: &'static str,
            branch: &'static str,
            commit: &'static str,
            /// Minutes before `now` of each step, filed first.
            steps: Vec<(i64, Do)>,
        }
        let line = |done: i64| {
            vec![
                (done + 120, Do::To(Building)),
                (done + 40, Do::To(Checking)),
                (done + 20, Do::To(Gates)),
                (done + 8, Do::To(Review)),
                (done, Do::To(Done)),
            ]
        };
        let d = |kind, title, model, branch, commit, steps| Demo {
            kind,
            title,
            model,
            branch,
            commit,
            steps,
        };
        let sent_back_done = vec![
            (250, Do::To(Building)),
            (200, Do::To(Checking)),
            (185, Do::Back("UI tests: 5 failed after link tabs")),
            (170, Do::To(Checking)),
            (150, Do::To(Gates)),
            (138, Do::To(Review)),
            (130, Do::To(Done)),
        ];
        let demos = vec![
            d(
                TicketType::Test,
                "Fix the 5 UI failures after link tabs",
                "sonnet-5.5-high",
                "fix/after-link-tabs",
                "bea398038",
                sent_back_done,
            ),
            d(
                TicketType::Backend,
                "Factory slice 1: ticket engine and seqd ticket",
                "opus-5.5-xhigh",
                "feat/factory-engine",
                "1e43a46de",
                line(300),
            ),
            d(
                TicketType::Docs,
                "Explain Ask, Auto and Skip, safety and memory scoping",
                "haiku-5.5-xhigh",
                "docs/modes",
                "e0dd583ec",
                line(360),
            ),
            d(
                TicketType::Backend,
                "Memory layers, durability and proactive bots",
                "opus-5.5-xhigh",
                "feat/memory-layers",
                "cbcf73054",
                line(480),
            ),
            d(
                TicketType::Test,
                "Smart tests: tiers, affected-only runner, CI workflow",
                "sonnet-5.5-high",
                "feat/smart-tests",
                "9a4f4deee",
                line(540),
            ),
            d(
                TicketType::Ui,
                "Bots page (memory and bots slice 4)",
                "opus-5.5-medium",
                "feat/bots-page",
                "",
                vec![(29, Do::To(Building))],
            ),
            d(
                TicketType::Backend,
                "Memory holes: undo keeps kind, author and time",
                "sonnet-5.5-high",
                "feat/memory-holes",
                "",
                vec![
                    (70, Do::To(Building)),
                    (40, Do::To(Checking)),
                    (15, Do::Back("cargo test memory_holes: 2 failed")),
                ],
            ),
            d(
                TicketType::Ui,
                "Factory board on Overview",
                "opus-5.5-medium",
                "",
                "",
                vec![(4, Do::To(Planning))],
            ),
            d(
                TicketType::Ui,
                "Voice capture on Windows on Arm",
                "sonnet-5.5-high",
                "feat/voice-arm",
                "",
                vec![(215, Do::To(Building))],
            ),
            d(
                TicketType::Ui,
                "Canvas replaces Pages",
                "opus-5.5-medium",
                "feat/canvas",
                "",
                vec![(90, Do::To(Building)), (31, Do::To(Checking))],
            ),
            d(
                TicketType::Test,
                "Fix 15 script tests already red on main",
                "sonnet-5.5-high",
                "fix/script-tests",
                "",
                vec![
                    (80, Do::To(Building)),
                    (30, Do::To(Checking)),
                    (12, Do::To(Gates)),
                ],
            ),
            d(
                TicketType::Ui,
                "No dot separators in the UI",
                "opus-5.5-xhigh",
                "feat/no-dots",
                "",
                vec![
                    (60, Do::To(Building)),
                    (25, Do::To(Checking)),
                    (15, Do::To(Gates)),
                    (6, Do::To(Review)),
                ],
            ),
            d(
                TicketType::Docs,
                "Sequence 0.2: version bump, release notes, unsigned installer",
                "haiku-5.5-xhigh",
                "",
                "",
                vec![],
            ),
            d(
                TicketType::Ui,
                "Site: real screenshots of the new approach",
                "opus-5.5-medium",
                "",
                "",
                vec![],
            ),
            d(
                TicketType::Backend,
                "Peer chats over the relay",
                "sonnet-5.5-high",
                "feat/relay",
                "",
                vec![
                    (240, Do::To(Building)),
                    (180, Do::To(Checking)),
                    (170, Do::Back("Review: the relay drops frames over 64 KB")),
                    (100, Do::To(Checking)),
                    (42, Do::Back("Review: frames over 64 KB still dropped")),
                ],
            ),
        ];
        let filed_ago = |steps: &[(i64, Do)]| steps.first().map(|(m, _)| m + 20).unwrap_or(36);
        for demo in demos {
            let t = self.file_ticket(&NewTicket {
                kind: demo.kind,
                title: demo.title.into(),
                spec: format!(
                    "{}. Done when the checks below pass and the screen matches the kit.",
                    demo.title
                ),
                checks: vec!["node scripts/verify.mjs touched --base main".into()],
                acceptance: vec![],
                role: None,
                agent: "claude".into(),
                model: demo.model.into(),
                parent: None,
                actor: "orchestrator".into(),
            })?;
            let mut times = vec![now - filed_ago(&demo.steps) * MIN];
            for (i, (ago, what)) in demo.steps.iter().enumerate() {
                let mut links = vec![];
                if i == 0 && !demo.branch.is_empty() {
                    links.push(Link::new("branch", demo.branch));
                }
                let is_done = matches!(what, Do::To(Done));
                if is_done && !demo.commit.is_empty() {
                    links.push(Link::new("commit", demo.commit));
                }
                let step = Step {
                    actor: "orchestrator".into(),
                    note: match what {
                        Do::Back(n) => (*n).into(),
                        Do::To(_) => String::new(),
                    },
                    links,
                    cost_usd: None,
                    agent: None,
                    model: None,
                };
                match what {
                    Do::To(s) => self.move_ticket(t.id, *s, &step)?,
                    Do::Back(_) => self.fail_ticket(t.id, &step)?,
                };
                times.push(now - ago * MIN);
            }
            let ids: Vec<i64> = self
                .ticket(t.id)?
                .map(|t| t.history.iter().map(|e| e.id).collect())
                .unwrap_or_default();
            for (id, at) in ids.iter().zip(&times) {
                self.conn
                    .execute(
                        "UPDATE ticket_events SET at=?2 WHERE id=?1",
                        params![id, at],
                    )
                    .map_err(st)?;
            }
            self.conn
                .execute(
                    "UPDATE tickets SET created_at=?2, updated_at=?3 WHERE id=?1",
                    params![t.id, times[0], times.last().copied().unwrap_or(times[0])],
                )
                .map_err(st)?;
        }
        // The canvas ticket's UI tests failed after it went to checking: a failed check that needs the person.
        self.gate_record_run_with_snapshot(
            "demo",
            &NewGateRun {
                gate_id: "ui-tests".into(),
                event: "push".into(),
                branch: "feat/canvas".into(),
                sha: "4be1c0de2".into(),
                exit_code: Some(1),
                outcome: "fail".into(),
                blocked: false,
                duration_ms: 412_000,
                output: "2 tests failed in canvaspage.e2e".into(),
                source: "manual".into(),
                at: now - 24 * MIN,
            },
            Some(("UI tests", "npm test")),
        )
        .map_err(st)?;
        Ok(true)
    }
}

// ---------------------------------------------------------------- T-176: done-on-main and stale-ticket hygiene

/// Council 2026-11-01 remediations for the live Nova factory store. Applied only when those ids exist; a test store
/// without them is unchanged. Close the third copies (144/145) and keep the older ids (62/65).
pub const NOVA_RESET: &[HygieneFix] = &[
    HygieneFix {
        id: 144,
        to: Status::Failed,
        note: "duplicate of 62; older id kept",
    },
    HygieneFix {
        id: 145,
        to: Status::Failed,
        note: "duplicate of 65; older id kept",
    },
    HygieneFix {
        id: 62,
        to: Status::Queued,
        note: "requeued; 144 closed as duplicate",
    },
    HygieneFix {
        id: 65,
        to: Status::Queued,
        note: "requeued; 145 closed as duplicate",
    },
    HygieneFix {
        id: 161,
        to: Status::Queued,
        note: "building with no thread",
    },
    HygieneFix {
        id: 173,
        to: Status::Failed,
        note: "superseded by T-174 and T-175",
    },
    HygieneFix {
        id: 146,
        to: Status::Checking,
        note: "commit was not on main; waiting for T-183",
    },
];

/// One orchestrator correction: move ticket `id` to `to` and append `note`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct HygieneFix {
    pub id: i64,
    pub to: Status,
    pub note: &'static str,
}

/// A planned hygiene step for one ticket already in the store.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HygieneStep {
    pub id: i64,
    pub from: Status,
    pub to: Status,
    pub note: String,
}

/// The last `commit` among the ticket's links and any about to be added.
pub fn commit_of(ticket: &Ticket, extra: &[Link]) -> Option<String> {
    extra
        .iter()
        .rev()
        .chain(ticket.links.iter().rev())
        .find(|l| l.key == "commit")
        .map(|l| l.value.clone())
}

/// Whether `commit` is an ancestor of `main` (or `master`) in `repo`. A folder that is not a repository is not on main.
pub fn commit_on_main(repo: &Path, commit: &str) -> Result<bool, TicketError> {
    if !crate::worktree::is_repo(repo) {
        return Ok(false);
    }
    let tip = if git_is(
        repo,
        &[
            "rev-parse",
            "--verify",
            "--quiet",
            "refs/heads/main^{commit}",
        ],
    )? {
        "main"
    } else if git_is(
        repo,
        &[
            "rev-parse",
            "--verify",
            "--quiet",
            "refs/heads/master^{commit}",
        ],
    )? {
        "master"
    } else {
        return Ok(false);
    };
    if !git_is(
        repo,
        &[
            "rev-parse",
            "--verify",
            "--quiet",
            &format!("{commit}^{{commit}}"),
        ],
    )? {
        return Ok(false);
    }
    git_is(repo, &["merge-base", "--is-ancestor", commit, tip])
}

/// Refuse a move to done unless a commit link is an ancestor of main. Fail closed: no repo, no commit, or a commit
/// that is not on main is a refusal. The table itself still allows Review to Done so demo seed and unit table tests
/// keep working; the orchestrator (`seqd ticket move` / the app move) calls this first.
pub fn refuse_done_off_main(
    ticket: &Ticket,
    extra: &[Link],
    repo: &Path,
) -> Result<(), TicketError> {
    let commit = commit_of(ticket, extra);
    match commit.as_deref() {
        None => Err(TicketError::DoneOffMain {
            id: Some(ticket.id),
            commit: None,
        }),
        Some(sha) => match commit_on_main(repo, sha) {
            Ok(true) => Ok(()),
            Ok(false) => Err(TicketError::DoneOffMain {
                id: Some(ticket.id),
                commit: Some(sha.to_string()),
            }),
            Err(e) => Err(e),
        },
    }
}

fn git_is(repo: &Path, args: &[&str]) -> Result<bool, TicketError> {
    let mut c = std::process::Command::new("git");
    crate::process::hide_console(&mut c);
    let out = c
        .arg("-C")
        .arg(repo)
        .env(
            "GIT_CONFIG_GLOBAL",
            if cfg!(windows) { "NUL" } else { "/dev/null" },
        )
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .args(args)
        .output()
        .map_err(|e| TicketError::Store {
            message: format!("git could not run: {e}"),
        })?;
    match out.status.code() {
        Some(0) => Ok(true),
        Some(1) => Ok(false),
        _ => Err(TicketError::Store {
            message: format!(
                "git {} failed: {}{}",
                args.join(" "),
                String::from_utf8_lossy(&out.stdout),
                String::from_utf8_lossy(&out.stderr)
            ),
        }),
    }
}

fn has_work_link(ticket: &Ticket) -> bool {
    ticket
        .links
        .iter()
        .any(|l| l.key == "thread" || l.key == "worktree")
}

/// What hygiene would do: named remediations first (when those ids exist), then any building ticket with no thread or
/// worktree link, then any done ticket whose commit is not an ancestor of main.
pub fn plan_hygiene(
    tickets: &[Ticket],
    repo: Option<&Path>,
    extra: &[HygieneFix],
) -> Result<Vec<HygieneStep>, TicketError> {
    let by_id: HashMap<i64, &Ticket> = tickets.iter().map(|t| (t.id, t)).collect();
    let mut claimed = HashSet::new();
    let mut out = vec![];
    for fix in extra {
        let Some(t) = by_id.get(&fix.id) else {
            continue;
        };
        claimed.insert(t.id);
        if t.status != fix.to {
            out.push(HygieneStep {
                id: t.id,
                from: t.status,
                to: fix.to,
                note: fix.note.into(),
            });
        }
    }
    for t in tickets {
        if claimed.contains(&t.id) {
            continue;
        }
        if t.status == Status::Building && !has_work_link(t) {
            out.push(HygieneStep {
                id: t.id,
                from: t.status,
                to: Status::Queued,
                note: "building with no thread or worktree".into(),
            });
        } else if t.status == Status::Done {
            let on_main = match (t.link("commit"), repo) {
                (Some(sha), Some(dir)) => commit_on_main(dir, sha)?,
                _ => false,
            };
            if !on_main {
                out.push(HygieneStep {
                    id: t.id,
                    from: t.status,
                    to: Status::Checking,
                    note: "commit is not an ancestor of main".into(),
                });
            }
        }
    }
    Ok(out)
}

/// Apply [`plan_hygiene`] steps. Building to queued goes through needs-person (the table has no direct edge). Failed to
/// queued and done to checking use [`Store::hygiene_move`]. History is only appended.
pub fn apply_hygiene(
    store: &Store,
    steps: &[HygieneStep],
    actor: &str,
) -> Result<Vec<Ticket>, TicketError> {
    let mut out = vec![];
    for step in steps {
        let Some(t) = store.ticket(step.id)? else {
            return Err(TicketError::NoSuchTicket { id: step.id });
        };
        if t.status == step.to {
            continue;
        }
        let s = Step {
            actor: actor.into(),
            note: step.note.clone(),
            ..Step::default()
        };
        let t = match (t.status, step.to) {
            (Status::Building, Status::Queued) => {
                store.move_ticket(step.id, Status::NeedsPerson, &s)?;
                store.move_ticket(step.id, Status::Queued, &s)?
            }
            (Status::Failed, Status::Queued) | (Status::Done, Status::Checking) => {
                store.hygiene_move(step.id, step.to, &s)?
            }
            _ => store.move_ticket(step.id, step.to, &s)?,
        };
        out.push(t);
    }
    Ok(out)
}

// ---------------------------------------------------------------- verify runs still going (the reports folder)

/// The status file a running verify writes in its run folder.
pub const LIVE_FILE: &str = "live.json";
/// How many of the newest finished reports give the usual times.
const REPORTS_READ: usize = 60;
/// A run folder with a status file and no report whose output stopped this long ago was killed: it is not live.
const ABANDONED_MS: i64 = 24 * HOUR;

/// Where verify reports go: `VERIFY_REPORTS`, else C:/dev/verify-reports on Windows and <temp>/verify-reports elsewhere
/// (scripts/verify.mjs, `Run`).
pub fn reports_dir() -> std::path::PathBuf {
    if let Some(d) = std::env::var_os("VERIFY_REPORTS") {
        return d.into();
    }
    if cfg!(windows) {
        "C:/dev/verify-reports".into()
    } else {
        std::env::temp_dir().join("verify-reports")
    }
}

/// A finished report, as the usual times read it.
#[derive(Debug, Clone, PartialEq)]
pub struct ReportTimes {
    pub id: String,
    pub mode: String,
    pub passed: bool,
    pub branch: String,
    pub total_ms: Option<i64>,
    /// (step key, ms, passed): the key is the step's name without its "(N files)" tail; cached steps are left out.
    pub steps: Vec<(String, i64, bool)>,
}

/// "2026-10-30T17-41-22": the id verify.mjs gives a run (`stamp`).
fn is_stamp(s: &str) -> bool {
    s.len() == 19
        && s.char_indices().all(|(i, c)| match i {
            4 | 7 | 13 | 16 => c == '-',
            10 => c == 'T',
            _ => c.is_ascii_digit(),
        })
}

/// A step's name without its parenthesised tail: "ui e2e (83 files)" -> "ui e2e".
pub fn step_key(name: &str) -> String {
    match name.find(" (") {
        Some(i) => name[..i].trim().to_string(),
        None => name.trim().to_string(),
    }
}

fn seconds(cell: &str) -> Option<i64> {
    let s: f64 = cell.trim().strip_suffix(" s")?.trim().parse().ok()?;
    Some((s * 1000.0).round() as i64)
}

/// Parse one report (scripts/verify.mjs `Run.write`): the mode and verdict from the title, the branch, the run's time from
/// "When", and each step's time and result. `None` when the title is not a verify report's.
pub fn parse_report(id: &str, text: &str) -> Option<ReportTimes> {
    let mut lines = text.lines();
    let (mode, verdict) = lines
        .next()?
        .strip_prefix("# Verify report: ")?
        .split_once(", ")?;
    let mut r = ReportTimes {
        id: id.into(),
        mode: mode.trim().into(),
        passed: verdict.trim() == "PASS",
        branch: String::new(),
        total_ms: None,
        steps: vec![],
    };
    for l in lines {
        let cells: Vec<&str> = l
            .trim()
            .trim_matches('|')
            .split(" | ")
            .map(str::trim)
            .collect();
        match cells.as_slice() {
            ["Branch", b] => r.branch = b.to_string(),
            ["When", w] => r.total_ms = w.rsplit_once(", ").and_then(|(_, t)| seconds(t)),
            [n, name, _exit, time, result, _log]
                if n.len() == 2 && n.chars().all(|c| c.is_ascii_digit()) =>
            {
                if let Some(ms) = seconds(time) {
                    if !result.starts_with("cached") {
                        r.steps
                            .push((step_key(name), ms, result.starts_with("pass")));
                    }
                }
            }
            _ => {}
        }
    }
    Some(r)
}

fn median(mut v: Vec<i64>) -> Option<i64> {
    v.sort_unstable();
    let n = v.len();
    match n {
        0 => None,
        _ if n % 2 == 1 => Some(v[n / 2]),
        _ => Some((v[n / 2 - 1] + v[n / 2]) / 2),
    }
}

/// The median time of the passing reports of `mode`.
pub fn usual_run_ms(reports: &[ReportTimes], mode: &str) -> Option<i64> {
    median(
        reports
            .iter()
            .filter(|r| r.passed && r.mode == mode)
            .filter_map(|r| r.total_ms)
            .collect(),
    )
}

/// The median time of the step `name` (by its key) where it passed, in any report.
pub fn usual_step_ms(reports: &[ReportTimes], name: &str) -> Option<i64> {
    let key = step_key(name);
    median(
        reports
            .iter()
            .flat_map(|r| r.steps.iter())
            .filter(|(k, ms, ok)| *ok && *k == key && *ms > 0)
            .map(|(_, ms, _)| *ms)
            .collect(),
    )
}

fn mtime_ms(p: &std::path::Path) -> Option<i64> {
    let t = std::fs::metadata(p).ok()?.modified().ok()?;
    Some(t.duration_since(std::time::UNIX_EPOCH).ok()?.as_millis() as i64)
}

/// The verify runs still going in `dir`: a run folder with a status file and no report yet. A run is left out when a newer
/// report of the same branch exists (it was superseded) or its output stopped more than a day ago (it was killed). Its last
/// output is the newest change to the status file or a log.
pub fn live_checks(dir: &std::path::Path, now: i64) -> Vec<LiveCheck> {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return vec![];
    };
    let (mut reports, mut runs) = (vec![], vec![]);
    for e in entries.flatten() {
        let name = e.file_name().to_string_lossy().into_owned();
        match name.strip_suffix(".md") {
            Some(id) if is_stamp(id) => reports.push(id.to_string()),
            None if is_stamp(&name) && e.path().join(LIVE_FILE).is_file() => runs.push(name),
            _ => {}
        }
    }
    reports.sort();
    let finished: HashSet<&str> = reports.iter().map(String::as_str).collect();
    let recent: Vec<ReportTimes> = reports
        .iter()
        .rev()
        .take(REPORTS_READ)
        .filter_map(|id| {
            let text = std::fs::read_to_string(dir.join(format!("{id}.md"))).ok()?;
            parse_report(id, &text)
        })
        .collect();
    let mut out = vec![];
    for id in runs
        .into_iter()
        .filter(|id| !finished.contains(id.as_str()))
    {
        let run = dir.join(&id);
        let Some(v) = std::fs::read_to_string(run.join(LIVE_FILE))
            .ok()
            .and_then(|t| crate::json_from_str::<serde_json::Value>(&t).ok())
        else {
            continue;
        };
        let text = |k: &str| v[k].as_str().map(str::to_string);
        let (Some(branch), Some(mode), Some(started)) =
            (text("branch"), text("mode"), v["started"].as_i64())
        else {
            continue;
        };
        let logs = std::fs::read_dir(run.join("logs"))
            .map(|rd| rd.flatten().filter_map(|e| mtime_ms(&e.path())).max())
            .ok()
            .flatten();
        let last_output = [mtime_ms(&run.join(LIVE_FILE)), logs, Some(started)]
            .into_iter()
            .flatten()
            .max()
            .unwrap_or(started);
        if now - last_output > ABANDONED_MS
            || recent.iter().any(|r| r.branch == branch && r.id > id)
        {
            continue;
        }
        let step = text("step");
        out.push(LiveCheck {
            usual_ms: usual_run_ms(&recent, &mode),
            step_usual_ms: step.as_deref().and_then(|s| usual_step_ms(&recent, s)),
            step_started: v["step_started"].as_i64(),
            step,
            id,
            branch,
            mode,
            started,
            last_output,
        });
    }
    crate::sort::by(&mut out, &|a, b| a.id.cmp(&b.id));
    out
}
