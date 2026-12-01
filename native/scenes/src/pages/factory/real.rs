//! Factory on the person's factory store (`factory_board`): the five columns, Later, and what needs the person with
//! its one action. Moves go through the store (`ticket_start`, `ticket_merge`, and the needs-you action through
//! `waiting_act`), the ticket's conversation opens through `ticket_thread`, an open ticket reads its run and
//! conversation through `ticket_activity`, and a failed check's output through `gate_run_output`.

use gpui::{App, SharedString, Window};
use nova_data::serde_json::{json, Value};
use nova_data::sequence_core::factory::{Card, Column as CoreColumn, FactoryBoard, NeedAction, NeedKind};
use nova_data::sequence_core::homeapi::TicketActivity;
use nova_data::sequence_core::teammates::Teammate;
use nova_data::sequence_core::tickets::{Status as CoreStatus, Worker as CoreWorker};
use nova_shell::Route;

use super::data::{Check, CheckState, Column, Msg, Need, Output, Priority, Run, Status, Step, Ticket, Worker};
use super::FactoryState;
use crate::pages::home::backend::{self, date, fail, model_name, stamp, who_of, Area, Back};
use crate::pages::home::ui::Who;

fn status(s: CoreStatus) -> Status {
    match s {
        CoreStatus::Queued => Status::Queued,
        CoreStatus::Planning => Status::Planning,
        CoreStatus::Building => Status::Building,
        CoreStatus::Checking => Status::Checking,
        CoreStatus::Gates => Status::Gates,
        CoreStatus::Review => Status::Review,
        CoreStatus::Done => Status::Done,
        CoreStatus::Failed => Status::Failed,
        CoreStatus::NeedsPerson => Status::NeedsPerson,
        CoreStatus::Later => Status::Later,
    }
}

fn column(c: CoreColumn) -> Option<Column> {
    match c {
        CoreColumn::Queued => Some(Column::Queued),
        CoreColumn::Running => Some(Column::Running),
        CoreColumn::Checking => Some(Column::Checking),
        CoreColumn::Needs => Some(Column::Needs),
        CoreColumn::Done => Some(Column::Done),
        CoreColumn::Later => None,
    }
}

/// The person, a pilot of the roster, or the agent or actor by name.
fn actor(a: &str, roster: &[Teammate]) -> Who {
    match a {
        "person" | "" => Who::me(),
        id => who_of(Some(id), id, roster),
    }
}

/// The done-when lines with the state the board knows: all passed when done, running while a check runs, the
/// branch's latest check otherwise; waiting before the line reaches checking.
fn checks(card: &Card) -> Vec<Check> {
    let t = &card.ticket;
    let state = if t.status == CoreStatus::Done {
        CheckState::Passed
    } else if card.live_check.is_some() {
        CheckState::Running
    } else if let Some(c) = &card.last_check {
        if c.passed {
            CheckState::Passed
        } else {
            CheckState::Failed
        }
    } else if matches!(t.status, CoreStatus::Checking | CoreStatus::Gates | CoreStatus::Review) {
        CheckState::Running
    } else {
        CheckState::Waiting
    };
    let mut names: Vec<SharedString> = t.checks.iter().map(|c| SharedString::from(c.clone())).collect();
    if names.is_empty() {
        names.extend(card.last_check.as_ref().map(|c| SharedString::from(c.name.clone())));
    }
    names.into_iter().map(|name| Check { name, state }).collect()
}

fn ticket(card: &Card, board: &FactoryBoard, roster: &[Teammate]) -> Ticket {
    let t = &card.ticket;
    let worker = match &card.worker {
        CoreWorker::Pilot { id } => Worker::Pilot(who_of(Some(id), id, roster)),
        CoreWorker::Model { agent, model } => Worker::Model(worker_name(agent, model, &t.role)),
    };
    let priority = match nova_data::serde_json::to_value(t.priority).ok().as_ref().and_then(Value::as_str) {
        Some("low") => Priority::Low,
        Some("high") => Priority::High,
        _ => Priority::Med,
    };
    let need = board.needs.iter().find(|n| n.ticket == t.id).map(|n| {
        let action = match (n.action, n.kind) {
            (NeedAction::Decide, NeedKind::NeedsPerson) => Some(("resume", "Resume")),
            (NeedAction::Decide, _) => None,
            (NeedAction::SendBack, _) => Some(("send_back", "Send back")),
            (NeedAction::FileAgain, _) => Some(("file_again", "File again")),
        };
        Need { reason: n.reason.clone().into(), action: action.map(|(id, label)| (id.into(), label.into())) }
    });
    Ticket {
        id: t.id,
        title: t.title.clone().into(),
        prompt: t.prompt.clone().unwrap_or_default().into(),
        spec: t.spec.clone().into(),
        spec_by: actor(t.spec_by.as_deref().unwrap_or(""), roster),
        worker,
        status: status(t.status),
        priority,
        added_by: actor(t.history.first().map(|h| h.actor.as_str()).unwrap_or(""), roster),
        added: date(t.created_at).into(),
        checks: checks(card),
        run: history_run(t),
        conversation: Vec::new(),
        output: None,
        files: 0,
        board: column(card.column),
        need,
        last_check: card.last_check.as_ref().filter(|c| !c.passed).map(|c| c.id),
        thread: t.link("thread").and_then(|v| v.parse().ok()),
        mergeable: false,
        links: changes(&t.links),
        asked_by: t.link("asked_by").map(|a| if a == "me" { crate::pages::home::ui::Who::me().name() } else { a.to_string().into() }),
        planned_by: t.link("planned_by").map(|p| p.to_string().into()),
        since: (card.since > 0).then_some(card.since),
    }
}

/// The name a ticket's worker shows when it has no Pilot: its model, else its agent (a builder slot is not a name),
/// else its role ("UI builder"), else Unassigned. A factory lead files many tickets with only a role.
pub fn worker_name(agent: &str, model: &str, role: &str) -> SharedString {
    let generic = |a: &str| a.is_empty() || a.starts_with("builder") || a == "orchestrator";
    if !model.trim().is_empty() {
        return model_name(model.trim());
    }
    if !generic(agent) {
        return model_name(agent);
    }
    let words: Vec<String> = role
        .split(['-', '_', ' '])
        .filter(|w| !w.is_empty())
        .enumerate()
        .map(|(i, w)| match w {
            "ui" | "ux" | "qa" => w.to_ascii_uppercase(),
            w if i == 0 => {
                let mut c = w.chars();
                c.next().map(|f| f.to_uppercase().chain(c).collect()).unwrap_or_default()
            }
            w => w.to_string(),
        })
        .collect();
    if words.is_empty() {
        "Unassigned".into()
    } else {
        words.join(" ").into()
    }
}

/// The branch and commits a ticket names, as its changes card lists them.
fn changes(links: &[nova_data::sequence_core::tickets::Link]) -> Vec<SharedString> {
    links
        .iter()
        .filter_map(|l| match l.key.as_str() {
            "branch" => Some(format!("Branch {}", l.value)),
            "commit" => Some(format!("Commit {}", l.value.chars().take(9).collect::<String>())),
            "pr" => Some(format!("Pull request {}", l.value)),
            _ => None,
        })
        .map(Into::into)
        .collect()
}

/// The ticket's work as its history tells it (a factory lead's steps carry no run of the app's own): each move with a
/// note, the last one still going while the ticket is on the line. `None` when no step says anything.
fn history_run(t: &nova_data::sequence_core::tickets::Ticket) -> Option<Run> {
    let steps: Vec<_> = t.history.iter().skip(1).filter(|h| !h.note.trim().is_empty()).collect();
    let (first, last) = (steps.first()?, steps.last()?);
    let going = matches!(t.status, CoreStatus::Planning | CoreStatus::Building | CoreStatus::Checking | CoreStatus::Gates);
    let n = steps.len();
    Some(Run {
        // One step has no span to tell.
        took: if n > 1 { nova_kit::platform::duration(((last.at - first.at).max(0) / 1000) as u32).into() } else { SharedString::default() },
        steps: steps
            .iter()
            .enumerate()
            .map(|(i, h)| Step {
                text: crate::pages::home::ui::one_line(&h.note).into(),
                meta: (!matches!(h.actor.as_str(), "person" | "")).then(|| SharedString::from(h.actor.clone())),
                done: !(going && i + 1 == n),
            })
            .collect(),
        rounds: t.retries,
        cost: t.cost_usd,
    })
}

/// An open ticket's run (505), conversation (504) and change (507) from `ticket_activity`.
pub fn activity(t: &mut Ticket, a: &TicketActivity, roster: &[Teammate], now: i64) {
    t.thread = a.thread_id.or(t.thread);
    t.mergeable = a.mergeable;
    t.files = a.diff.as_ref().and_then(|d| d["files"].as_u64()).unwrap_or(0) as u32;
    // The app's own run when it has one; a lead's ticket keeps the steps its history tells.
    let run = a.run.as_ref().filter(|r| !r.steps.is_empty()).map(|r| Run {
        took: nova_kit::platform::duration(((r.ended_at.unwrap_or(now) - r.started_at).max(0) / 1000) as u32).into(),
        steps: r
            .steps
            .iter()
            .map(|st| Step {
                text: st.text.clone().into(),
                meta: st.added.map(|a| match st.removed {
                    Some(r) if r > 0 => format!("+{a} -{r}").into(),
                    _ => format!("+{a}").into(),
                }),
                done: r.ended_at.is_some() || st.status != "running",
            })
            .collect(),
        rounds: 0,
        cost: None,
    });
    if run.is_some() {
        t.run = run;
    }
    t.conversation = a
        .conversation
        .iter()
        .map(|m| Msg {
            who: if m.person { Who::me() } else { who_of(m.pilot.as_deref(), &m.who, roster) },
            at: stamp(m.at, now),
            text: m.text.clone().into(),
        })
        .collect();
}

/// Every ticket on the board, column by column in board order, then Later.
pub fn tickets(board: &FactoryBoard, roster: &[Teammate]) -> Vec<Ticket> {
    board.columns.iter().flat_map(|c| c.cards.iter()).chain(board.later.iter()).map(|c| ticket(c, board, roster)).collect()
}

/// Project `project`'s tickets from the store (`None`: every project's), for a board beside a chat.
pub fn tickets_in(b: &Back, project: Option<&str>) -> Vec<Ticket> {
    let roster = b.api.teammates_list(None).unwrap_or_default();
    b.api.factory_board_in(project).map(|board| tickets(&board, &roster)).unwrap_or_default()
}

/// The kept project of workspace `ws`, and the kept view of project `p` (1049), in the store's key-value table; with no
/// project the view is kept per workspace (`ws:<id>`).
fn project_key(ws: &str) -> String {
    format!("factory.project.{ws}")
}
fn view_key(b: &Back, p: Option<&str>) -> String {
    match p {
        Some(p) => format!("factory.view.{p}"),
        None => format!("factory.view.ws:{}", crate::pages::foundations::workspace::current_in(&b.api).unwrap_or_default()),
    }
}

/// The current workspace's projects and the current one: the kept pick while the workspace has it, else its default.
/// `None` (no workspace or no projects yet) is the whole board.
pub fn project(b: &Back) -> (Option<String>, Vec<(String, String)>) {
    let Some(ws) = crate::pages::foundations::workspace::current_in(&b.api) else { return (None, Vec::new()) };
    let all = b.api.factories_in(&ws).unwrap_or_default();
    let kept = b.api.ui_store().lock().ok().and_then(|s| s.kv(&project_key(&ws)).ok().flatten()).filter(|k| all.iter().any(|(id, _)| id == k));
    (kept.or_else(|| b.api.default_project(&ws).ok().flatten()), all)
}

/// The current project's board from the store, with its kept view.
pub fn load(b: &Back) -> Result<FactoryState, String> {
    let roster = b.api.teammates_list(None).unwrap_or_default();
    let (project, projects) = project(b);
    let board = b.api.factory_board_in(project.as_deref()).map_err(|e| backend::say(&e))?;
    let key = view_key(b, project.as_deref());
    let view = b.api.ui_store().lock().ok().and_then(|s| s.kv(&key).ok().flatten()).unwrap_or_default();
    let layout = if view.starts_with("list") { super::Layout::List } else { super::Layout::Board };
    let (pilots, waiting) = team_with(b, &roster);
    let tickets = tickets(&board, &roster);
    Ok(FactoryState { tickets, real: true, pilots, waiting, project, projects, layout, compact: view.ends_with("compact"), ..FactoryState::empty() })
}

/// Keeps project `id` as the current workspace's board, then reads it.
pub fn pick_project(id: &str, cx: &mut App) {
    let Some(b) = backend::back(cx) else { return };
    if let (Some(ws), Ok(s)) = (crate::pages::foundations::workspace::current_in(&b.api), b.api.store.lock()) {
        let _ = s.set_kv(&project_key(&ws), id);
    }
    reload(cx);
}

/// Keeps the current project's view, then draws it.
pub fn set_view(layout: super::Layout, compact: bool, cx: &mut App) {
    let Some(b) = backend::back(cx) else { return };
    let Some(s) = cx.try_global::<FactoryState>() else { return };
    let v = format!("{}{}", if layout == super::Layout::List { "list" } else { "board" }, if compact { " compact" } else { "" });
    let key = view_key(&b, s.project.as_deref());
    if let Ok(st) = b.api.store.lock() {
        let _ = st.set_kv(&key, &v);
    }
    let s = cx.global_mut::<FactoryState>();
    (s.layout, s.compact) = (layout, compact);
}

/// A failed check's output (506): the store's tail of the run, its last 24 lines.
pub fn output(b: &Back, run_id: i64) -> Option<Output> {
    let run = b.call("gate_run_output", json!({ "run_id": run_id })).ok()?;
    let text = run["output"].as_str().unwrap_or_default();
    let lines: Vec<&str> = text.lines().collect();
    let tail = &lines[lines.len().saturating_sub(24)..];
    Some(Output { check: run["gate_name"].as_str().unwrap_or("Check").to_string().into(), lines: tail.iter().map(|l| SharedString::from(l.to_string())).collect() })
}

/// The open ticket's output when its latest check failed, its run, its conversation and its change.
fn fill_output(b: &Back, s: &mut FactoryState) {
    if let super::View::Ticket(id) = s.view {
        let run = s.ticket(id).and_then(|t| t.last_check);
        let out = run.and_then(|r| output(b, r));
        let act = b.api.ticket_activity(id);
        let roster = b.api.teammates_list(None).unwrap_or_default();
        if let Some(t) = s.tickets.iter_mut().find(|t| t.id == id) {
            t.output = out;
            if let Ok(a) = act {
                activity(t, &a, &roster, nova_data::now_ms());
            }
        }
    }
}

/// Reads the board again, keeping the view (an open ticket stays open while it exists).
pub fn reload(cx: &mut App) {
    let Some(b) = backend::back(cx) else { return };
    let Some(old) = cx.try_global::<FactoryState>().cloned() else { return };
    // A follow-up in flight keeps the page's conversation; the reload at the turn's end replaces it.
    let keep: Vec<(i64, Vec<_>)> = old.tickets.iter().filter(|t| super::ticket::following(t.id, cx)).map(|t| (t.id, t.conversation.clone())).collect();
    match load(&b) {
        Ok(new) => {
            let mut s = FactoryState { view: old.view, list: old.list, run_open: old.run_open, later_open: old.later_open, expanded: old.expanded, ask: old.ask, ..new };
            if let super::View::Ticket(id) = s.view {
                if s.ticket(id).is_none() {
                    s.view = s.list;
                }
            }
            fill_output(&b, &mut s);
            super::bump(cx);
            for (id, said) in keep {
                if let Some(t) = s.tickets.iter_mut().find(|t| t.id == id) {
                    t.conversation = said;
                }
            }
            cx.set_global(s);
        }
        Err(e) => fail(e, cx),
    }
}

/// The overview's team and what waits on the person, from Home's overview: each Pilot, working when it thinks,
/// searches or works now.
fn team_with(b: &Back, roster: &[Teammate]) -> (Vec<(Who, bool)>, Option<usize>) {
    use nova_data::sequence_core::pilots::PilotState;
    let Ok(o) = b.api.home_overview() else { return (Vec::new(), None) };
    let pilots = o
        .pilots
        .iter()
        .map(|c| {
            (
                who_of(Some(&c.status.id), &c.name, roster),
                matches!(
                    c.status.state,
                    PilotState::Thinking
                        | PilotState::Searching
                        | PilotState::Reading
                        | PilotState::Writing
                        | PilotState::Working
                        | PilotState::Waiting
                ),
            )
        })
        .collect();
    (pilots, Some(o.waiting.len()))
}

/// The first read, and the subscription that keeps the board live.
pub fn start(b: &Back, cx: &mut App) -> FactoryState {
    backend::listen(Area::Factory, reload, cx);
    load(b).unwrap_or_else(|e| {
        fail(e, cx);
        FactoryState { real: true, ..FactoryState::empty() }
    })
}

/// Opens ticket `id` on the person's board, with its failed check's output, its run (shown while it runs) and its
/// conversation.
pub fn open(b: &Back, id: i64, cx: &mut App) {
    let s = cx.global_mut::<FactoryState>();
    s.open(id);
    let mut s = s.clone();
    fill_output(b, &mut s);
    s.run_open = s.ticket(id).and_then(|t| t.run.as_ref()).is_some_and(|r| r.steps.iter().any(|st| !st.done));
    cx.set_global(s);
}

/// What the person asked of ticket `id`: Start (Later into the queue) or its needs-you action (resume, send back, file
/// again), through the store as the person.
pub fn act(b: &Back, id: i64, what: &str) -> Result<(), String> {
    let r = match what {
        "start" => b.call("ticket_start", json!({ "id": id })),
        "park" => b.call("ticket_park", json!({ "id": id })),
        action => b.call("waiting_act", json!({ "id": format!("ticket:{id}"), "action": action })),
    };
    r.map(drop).map_err(|e| backend::say(&e))
}

/// 507 Merge in the background (git may take a while): the board reads the store again and a toast says how it went.
pub fn merge(b: &Back, id: i64, cx: &mut App) {
    let api = b.api.clone();
    let job = nova_data::seq_shell::rt::spawn_blocking(move || api.home_call("ticket_merge", json!({ "id": id })));
    cx.spawn(async move |cx| {
        let r = job.await.map_err(|e| e.to_string()).and_then(|r| r.map_err(|e| backend::say(&e)));
        cx.update(|cx| {
            match r {
                Ok(_) => nova_kit::overlays::toast(nova_kit::overlays::Toast::done("Merged"), cx),
                Err(e) => fail(e, cx),
            }
            reload(cx);
            cx.refresh_windows();
        })
    })
    .detach();
}

/// [`act`], then the board reads the store again.
pub fn act_and_reload(id: i64, what: &str, window: &mut Window, cx: &mut App) {
    let Some(b) = backend::back(cx) else { return };
    if what == "merge" {
        return merge(&b, id, cx);
    }
    if let Err(e) = act(&b, id, what) {
        fail(e, cx);
    }
    reload(cx);
    window.refresh();
}

/// Plan section 13, M4: the board's order within a column kept in the person's store (`ticket_order`), then the board
/// read again.
pub fn order_and_reload(ids: Vec<i64>, window: &mut Window, cx: &mut App) {
    let Some(b) = backend::back(cx) else { return };
    if let Err(e) = b.call("ticket_order", json!({ "ids": ids })) {
        fail(backend::say(&e), cx);
    }
    reload(cx);
    window.refresh();
}

/// The ticket's conversation: the thread its `thread` link names, else a new one linked to it.
pub fn thread(b: &Back, id: i64) -> Result<i64, String> {
    let v = b.call("ticket_thread", json!({ "id": id })).map_err(|e| backend::say(&e))?;
    v["thread_id"].as_i64().ok_or_else(|| "The ticket has no conversation.".to_string())
}

/// Opens the ticket's conversation in the chat, or (`changes`) the Changes pane of its thread.
pub fn open_thread(id: i64, changes: bool, window: &mut Window, cx: &mut App) {
    let Some(b) = backend::back(cx) else { return };
    match thread(&b, id) {
        Ok(t) if changes => crate::pages::home::ui::go(crate::pages::surfaces::real_route(t, &crate::pages::surfaces::Open::Changes), window, cx),
        Ok(t) => crate::pages::home::ui::go(crate::real::route_of(&b.api, t), window, cx),
        Err(e) => fail(e, cx),
    }
}
