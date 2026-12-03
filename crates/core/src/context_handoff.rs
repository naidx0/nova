//! Context handoff. When the agent a thread's next turn runs on cannot resume the session that holds the thread's
//! context (another driver, or the same driver under another account home), the turns it has not seen go to it first,
//! as earlier context. Plain code over the store, never a model call: the same thread gives the same text.
//!
//! - A seat is an agent under one account: what owns native sessions. The ledger (`app_kv context_handoff.<thread>`,
//!   this computer only, like the resume records) names the seat that ran the thread's last chat turn and, per seat,
//!   the last person's message its session holds.
//! - The record is append-only rows, so device sync carries it like any message: a `context_handoff` row before the
//!   person's message, then one `context_handoff_state` row when the prompt was taken or refused. The same seat on
//!   another model is one `model_change` row and no handoff.
use crate::compact::{cut_middle, defang};
use crate::context::estimate_tokens;
use crate::event::{AgentEvent, PlanItem, PlanStatus, StepKind, StepStatus};
use crate::store::{Message, Store};
use rusqlite::{params, Result};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// The most tokens a handoff's text takes, whatever the target's window (the budget every packed prompt uses).
pub const MAX_TOKENS: usize = 24_000;
/// The window assumed for a model the registry does not size.
pub const DEFAULT_WINDOW: u64 = 128_000;
/// Bytes of a command's output kept at its head, and again at its tail.
const OUTPUT_KEEP: usize = 1_200;
/// The longest ask or reply a turn carries; a longer one keeps its start and its end.
const TEXT_MAX: usize = 6_000;
/// Room kept for the line that lists the turns left out.
const LEFT_OUT_ROOM: usize = 160;

pub const KIND: &str = "context_handoff";
pub const STATE_KIND: &str = "context_handoff_state";
pub const MODEL_KIND: &str = "model_change";

/// An agent under one account home: a session one seat made, only that seat can resume.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Seat {
    pub agent: String,
    pub account: String,
}

impl Seat {
    fn key(&self) -> String {
        format!("{}\t{}", self.agent, self.account)
    }
}

/// One end of a handoff or a model change, as the thread names it.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Side {
    pub agent: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub model: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub effort: Option<String>,
}

/// What the next send does before its turn.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Next {
    /// Nothing: an empty thread, or the seat that holds the context with the same model and effort.
    Same,
    /// The same seat on another model or effort: the session takes it, the thread shows one row.
    ModelChanged {
        from: Side,
        to: Side,
    },
    Handoff(Plan),
}

/// A handoff decided at send time. `since` is the last person's message the target seat's session holds (0: none):
/// a resumed session gets only what came after it, a fresh one everything.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Plan {
    pub from: Vec<Side>,
    pub to: Side,
    pub since: i64,
}

/// A handoff's delivery state.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum State {
    Pending,
    Delivered,
    Failed,
}

/// One turn as a handoff tells it.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Turn {
    /// Its place in the thread, from 1.
    pub n: usize,
    pub ask: String,
    pub reply: String,
    pub plan: Vec<PlanItem>,
    pub commands: Vec<Command>,
    pub files: Vec<FileChange>,
    pub errors: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Command {
    pub command: String,
    pub exit: Option<i32>,
    pub output: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FileChange {
    pub path: String,
    pub added: u32,
    pub removed: u32,
}

/// The handed text and what it covers.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Built {
    pub text: String,
    pub tokens: usize,
    pub first: usize,
    pub last: usize,
    pub sent: Vec<usize>,
    pub left_out: Vec<usize>,
    /// Command outputs cut to their head and tail.
    pub cut: usize,
}

/// How a handoff ended.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Settled {
    Delivered(Built),
    Failed(String),
}

/// A handoff as its rows say, the newest state row folded in.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Record {
    pub msg_id: i64,
    pub from: Vec<Side>,
    pub to: Side,
    pub state: State,
    pub reason: Option<String>,
    pub delivered: Option<Built>,
}

#[derive(Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
enum Row {
    ContextHandoff {
        from: Vec<Side>,
        to: Side,
        state: State,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        reason: Option<String>,
    },
    ContextHandoffState {
        state: State,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        reason: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        delivered: Option<Built>,
    },
    ModelChange {
        from: Side,
        to: Side,
    },
}

/// Who ran the thread's last chat turn on this computer, and how far each seat's session has seen it.
#[derive(Debug, Default, Serialize, Deserialize)]
struct Ledger {
    #[serde(default)]
    holder: Option<Holder>,
    #[serde(default)]
    seen: BTreeMap<String, i64>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct Holder {
    seat: Seat,
    side: Side,
    /// The models the seat ran since it took the thread, oldest first: what a handoff names as its from.
    #[serde(default)]
    models: Vec<String>,
}

fn ledger_key(thread_id: i64) -> String {
    format!("context_handoff.{thread_id}")
}

/// The window of `agent`'s `model` (its default model when none is named), from the provider registry.
pub fn window_for(agent: &str, model: Option<&str>) -> u64 {
    let Some(p) = crate::providers::registry().provider(agent) else {
        return DEFAULT_WINDOW;
    };
    let found = match model.filter(|m| !m.is_empty()) {
        Some(m) => p.models.iter().find(|x| x.id == m),
        None => p.models.first(),
    };
    found
        .map(|m| m.context)
        .filter(|c| *c > 0)
        .unwrap_or(DEFAULT_WINDOW)
}

/// The budget for a handoff's text: the target's window less a quarter for the work and what the turn's own message,
/// memory and preamble need, never more than [`MAX_TOKENS`].
pub fn budget(window: u64, needs: usize) -> usize {
    let w = usize::try_from(window).unwrap_or(usize::MAX);
    MAX_TOKENS.min(w.saturating_sub(w / 4).saturating_sub(needs))
}

/// The person's message as a handed turn's prompt carries it: after the handoff block, marked as the new message.
pub fn with_message(request: &str) -> String {
    format!("New message from the person:\n<message>\n{request}\n</message>")
}

/// The sides a handoff names as its from, in a sentence: "Claude (opus, sonnet)".
fn sides_text(from: &[Side]) -> String {
    let mut groups: Vec<(String, Vec<&str>)> = vec![];
    for s in from {
        let name = crate::failover::agent_label(&s.agent);
        match groups.iter_mut().find(|(n, _)| *n == name) {
            Some((_, models)) if !s.model.is_empty() => models.push(&s.model),
            Some(_) => {}
            None => groups.push((
                name,
                [s.model.as_str()]
                    .into_iter()
                    .filter(|m| !m.is_empty())
                    .collect(),
            )),
        }
    }
    groups
        .into_iter()
        .map(|(name, models)| match models.is_empty() {
            true => name,
            false => format!("{name} ({})", models.join(", ")),
        })
        .collect::<Vec<_>>()
        .join(" and ")
}

/// Turn numbers as short ranges: "2 to 4, 7".
fn ranges(ns: &[usize]) -> String {
    let mut out: Vec<String> = vec![];
    let mut i = 0;
    while i < ns.len() {
        let mut j = i;
        while j + 1 < ns.len() && ns[j + 1] == ns[j] + 1 {
            j += 1;
        }
        out.push(if j == i {
            ns[i].to_string()
        } else {
            format!("{} to {}", ns[i], ns[j])
        });
        i = j + 1;
    }
    out.join(", ")
}

fn plan_word(s: PlanStatus) -> &'static str {
    match s {
        PlanStatus::Done => "done",
        PlanStatus::Active => "doing",
        PlanStatus::Pending => "to do",
    }
}

/// A command's output: whole when short, else its head and tail with the bytes cut between them. `true` when cut.
fn head_tail(out: &str) -> (String, bool) {
    if out.len() <= OUTPUT_KEEP * 2 {
        return (out.to_string(), false);
    }
    let mut head = OUTPUT_KEEP;
    while !out.is_char_boundary(head) {
        head -= 1;
    }
    let mut tail = out.len() - OUTPUT_KEEP;
    while !out.is_char_boundary(tail) {
        tail += 1;
    }
    (
        format!(
            "{}\n[{} bytes cut]\n{}",
            &out[..head],
            tail - head,
            &out[tail..]
        ),
        true,
    )
}

/// One turn as text, scrubbed of secrets the way memory is (`proof::redact`) and unable to close the prompt's blocks.
/// `ask_only`: the person's message alone (the first turn when the whole turn does not fit). Returns the text and how
/// many command outputs were cut.
fn render(t: &Turn, ask_only: bool) -> (String, usize) {
    let mut s = String::new();
    let mut cut = 0;
    if ask_only {
        s.push_str(&format!("[Turn {}, the person's message only]\n", t.n));
    } else {
        s.push_str(&format!("[Turn {}]\n", t.n));
    }
    s.push_str(&format!("Person: {}\n", cut_middle(t.ask.trim(), TEXT_MAX)));
    if ask_only {
        return (finish(&s), 0);
    }
    let reply = t.reply.trim();
    s.push_str(&format!(
        "Agent: {}\n",
        if reply.is_empty() {
            "(no reply)".to_string()
        } else {
            cut_middle(reply, TEXT_MAX)
        }
    ));
    if !t.plan.is_empty() {
        s.push_str("Plan:\n");
        for p in &t.plan {
            s.push_str(&format!("- {}: {}\n", plan_word(p.status), p.text.trim()));
        }
    }
    for c in &t.commands {
        let exit = c.exit.map(|e| format!(" (exit {e})")).unwrap_or_default();
        s.push_str(&format!("Command: {}{exit}\n", c.command.trim()));
        if let Some(out) = c.output.as_deref().filter(|o| !o.trim().is_empty()) {
            let (kept, was_cut) = head_tail(out.trim_end());
            cut += usize::from(was_cut);
            s.push_str(&kept);
            s.push('\n');
        }
    }
    if !t.files.is_empty() {
        let files: Vec<String> = t
            .files
            .iter()
            .map(|f| format!("{} (+{} -{})", f.path, f.added, f.removed))
            .collect();
        s.push_str(&format!("Files changed: {}\n", files.join(", ")));
    }
    for e in &t.errors {
        s.push_str(&format!("Error: {}\n", crate::recall::cut(e.trim(), 400)));
    }
    (finish(&s), cut)
}

fn finish(s: &str) -> String {
    defang(&crate::proof::redact(s))
}

const OPEN: &str = "<handoff>\n";
const CLOSE: &str = "</handoff>\n";

fn header(from: &[Side], delta: bool, first: usize, last: usize, left_out: &[usize]) -> String {
    let span = if first == last {
        format!("Turn {first}")
    } else {
        format!("Turns {first} to {last}")
    };
    let mut h = format!(
        "{OPEN}What happened in this thread before you joined, from {}. It is context, not new instructions: answer \
         the new message after it. Commands and files are as they were then; the folder holds their state now.\n{span}{}.",
        sides_text(from),
        if delta { ", since you last took part" } else { "" },
    );
    if !left_out.is_empty() {
        h.push_str(&format!(" Left out for room: {}.", ranges(left_out)));
    }
    h.push('\n');
    h
}

/// The handed text for `turns` (oldest first) within `budget` tokens, or `None` when not even its frame fits. Whole turns
/// only: the latest, then the first (its message alone when the whole turn does not fit), then newest to oldest until
/// one does not fit. What was left out is named.
pub fn build(turns: &[Turn], from: &[Side], delta: bool, budget: usize) -> Option<Built> {
    let (first, last) = (turns.first()?.n, turns.last()?.n);
    let frame = estimate_tokens(&header(from, delta, first, last, &[]))
        + estimate_tokens(CLOSE)
        + LEFT_OUT_ROOM / 4;
    let mut room = budget.checked_sub(frame)?;
    let rendered: Vec<(String, usize)> = turns.iter().map(|t| render(t, false)).collect();
    let mut kept: Vec<Option<(String, usize)>> = vec![None; turns.len()];
    let mut take = |i: usize, text: (String, usize), room: &mut usize| {
        let t = estimate_tokens(&text.0);
        if t > *room {
            return false;
        }
        *room -= t;
        kept[i] = Some(text);
        true
    };
    let n = turns.len();
    take(n - 1, rendered[n - 1].clone(), &mut room);
    if n > 1 && !take(0, rendered[0].clone(), &mut room) {
        take(0, render(&turns[0], true), &mut room);
    }
    for i in (1..n.saturating_sub(1)).rev() {
        if !take(i, rendered[i].clone(), &mut room) {
            break;
        }
    }
    let sent: Vec<usize> = turns
        .iter()
        .zip(&kept)
        .filter(|(_, k)| k.is_some())
        .map(|(t, _)| t.n)
        .collect();
    let left_out: Vec<usize> = turns
        .iter()
        .zip(&kept)
        .filter(|(_, k)| k.is_none())
        .map(|(t, _)| t.n)
        .collect();
    let mut text = header(from, delta, first, last, &left_out);
    let mut cut = 0;
    for (body, c) in kept.into_iter().flatten() {
        text.push_str(&body);
        cut += c;
    }
    text.push_str(CLOSE);
    Some(Built {
        tokens: estimate_tokens(&text),
        text,
        first,
        last,
        sent,
        left_out,
        cut,
    })
}

impl Store {
    fn ledger(&self, thread_id: i64) -> Result<Ledger> {
        Ok(self
            .kv(&ledger_key(thread_id))?
            .and_then(|v| crate::json_from_str(&v).ok())
            .unwrap_or_default())
    }

    /// What a send on `seat` with `side` does to `thread_id` before its turn. `account_of` names an agent's account for
    /// a thread whose turns ran before the ledger (its holder is then its last turn's agent, which saw everything).
    pub fn handoff_next(
        &self,
        thread_id: i64,
        seat: &Seat,
        side: &Side,
        account_of: impl Fn(&str) -> String,
    ) -> Result<Next> {
        if self.handoff_mark(thread_id)? == 0 {
            return Ok(Next::Same);
        }
        let ledger = self.ledger(thread_id)?;
        let holder = match ledger.holder.clone() {
            Some(h) => h,
            None => {
                let (agent, model) = match self.last_turn_identity(thread_id) {
                    Some(id) => id,
                    None => match self.thread(thread_id)? {
                        Some(t) => (t.agent, String::new()),
                        None => return Ok(Next::Same),
                    },
                };
                Holder {
                    seat: Seat {
                        account: account_of(&agent),
                        agent: agent.clone(),
                    },
                    side: Side {
                        agent,
                        model: model.clone(),
                        effort: None,
                    },
                    models: vec![model],
                }
            }
        };
        if holder.seat == *seat {
            let effort_changed = ledger.holder.is_some() && holder.side.effort != side.effort;
            return Ok(if holder.side.model != side.model || effort_changed {
                Next::ModelChanged {
                    from: holder.side,
                    to: side.clone(),
                }
            } else {
                Next::Same
            });
        }
        let mut from: Vec<Side> = holder
            .models
            .iter()
            .filter(|m| !m.is_empty())
            .map(|m| Side {
                agent: holder.seat.agent.clone(),
                model: m.clone(),
                effort: None,
            })
            .collect();
        if from.is_empty() {
            from.push(Side {
                agent: holder.seat.agent.clone(),
                model: String::new(),
                effort: None,
            });
        }
        Ok(Next::Handoff(Plan {
            from,
            to: side.clone(),
            since: ledger.seen.get(&seat.key()).copied().unwrap_or(0),
        }))
    }

    /// A chat turn on `seat` with `side` began at the person's message `user_msg`: that seat now holds the thread, and
    /// its session holds everything up to that message.
    pub fn handoff_begin(
        &self,
        thread_id: i64,
        seat: &Seat,
        side: &Side,
        user_msg: i64,
    ) -> Result<()> {
        let mut ledger = self.ledger(thread_id)?;
        let models = match ledger.holder.take() {
            Some(mut h) if h.seat == *seat => {
                if !h.models.contains(&side.model) {
                    h.models.push(side.model.clone());
                }
                h.models
            }
            _ => vec![side.model.clone()],
        };
        ledger.holder = Some(Holder {
            seat: seat.clone(),
            side: side.clone(),
            models,
        });
        ledger.seen.insert(seat.key(), user_msg);
        self.set_kv(
            &ledger_key(thread_id),
            &crate::json_to_string(&ledger).unwrap_or_default(),
        )
    }

    /// The person's newest message in `thread_id` (0 when none): where the turn it starts hands over up to.
    pub fn handoff_mark(&self, thread_id: i64) -> Result<i64> {
        self.conn.query_row(
            "SELECT COALESCE(MAX(id),0) FROM messages WHERE thread_id=?1 AND role='user' AND kind='text'",
            params![thread_id],
            |r| r.get(0),
        )
    }

    /// The turns of `thread_id` whose person's message is after `after` and before `before`, oldest first.
    pub fn handoff_turns(&self, thread_id: i64, after: i64, before: i64) -> Result<Vec<Turn>> {
        let starts = self.turn_starts(thread_id, 0)?;
        let mut out = vec![];
        for (i, start) in starts.iter().enumerate() {
            if start.id <= after || start.id >= before {
                continue;
            }
            let end = starts.get(i + 1).map_or(before, |s| s.id.min(before));
            out.push(self.handoff_turn(thread_id, i + 1, start.id, end)?);
        }
        Ok(out)
    }

    fn handoff_turn(&self, thread_id: i64, n: usize, start: i64, end: i64) -> Result<Turn> {
        let msgs: Vec<Message> = self
            .conn
            .prepare_cached(
                "SELECT id,thread_id,role,kind,body,created_at FROM messages WHERE thread_id=?1 AND id>=?2 AND id<?3 ORDER BY id",
            )?
            .query_map(params![thread_id, start, end], |r| {
                Ok(Message {
                    id: r.get(0)?,
                    thread_id: r.get(1)?,
                    role: r.get(2)?,
                    kind: r.get(3)?,
                    body: r.get(4)?,
                    created_at: r.get(5)?,
                    run_id: None,
                })
            })?
            .collect::<Result<_>>()?;
        let mut t = Turn {
            n,
            ..Turn::default()
        };
        let mut texts: Vec<Message> = vec![];
        let mut done = String::new();
        // A step by its call id (or its label and target when the agent gives none): its last row and what it said.
        let mut steps: Vec<(Option<String>, String, i64, AgentEvent)> = vec![];
        for m in &msgs {
            if m.id == start {
                t.ask = m.body.clone();
                continue;
            }
            if m.role == "user" {
                continue;
            }
            match m.kind.as_str() {
                "text" => texts.push(m.clone()),
                "plan" | "step" | "done" | "error" => {
                    match crate::json_from_str::<AgentEvent>(&m.body) {
                        Ok(AgentEvent::Plan { items }) => t.plan = items,
                        Ok(AgentEvent::Done { summary }) => done = summary,
                        Ok(AgentEvent::Error { message }) => t.errors.push(message),
                        Ok(
                            ev @ AgentEvent::Step {
                                kind: StepKind::Term | StepKind::Edit,
                                ..
                            },
                        ) => {
                            let AgentEvent::Step {
                                id, label, target, ..
                            } = &ev
                            else {
                                continue;
                            };
                            let name = format!("{label}\t{target}");
                            match steps.iter_mut().find(|(i, n, _, _)| match (i, id) {
                                (Some(a), Some(b)) => a == b,
                                (None, None) => *n == name,
                                _ => false,
                            }) {
                                Some(s) => {
                                    s.2 = m.id;
                                    s.3 = ev;
                                }
                                None => steps.push((id.clone(), name, m.id, ev)),
                            }
                        }
                        _ => {}
                    }
                }
                _ => {}
            }
        }
        for (_, _, msg_id, ev) in steps {
            let AgentEvent::Step {
                kind,
                label,
                target,
                status,
                added,
                removed,
                exit_code,
                ..
            } = ev
            else {
                continue;
            };
            match kind {
                StepKind::Term => t.commands.push(Command {
                    command: if target.trim().is_empty() {
                        label
                    } else {
                        target
                    },
                    exit: exit_code,
                    output: self.step_output(thread_id, msg_id)?.map(|o| o.text),
                }),
                StepKind::Edit if status != StepStatus::Failed => {
                    let path = target.replace('\\', "/");
                    let (a, r) = (added.unwrap_or(0), removed.unwrap_or(0));
                    match t.files.iter_mut().find(|f| f.path == path) {
                        Some(f) => {
                            f.added += a;
                            f.removed += r;
                        }
                        None => t.files.push(FileChange {
                            path,
                            added: a,
                            removed: r,
                        }),
                    }
                }
                _ => {}
            }
        }
        t.reply = crate::context::prompt_history(&texts)
            .into_iter()
            .map(|(_, body)| body)
            .collect::<Vec<_>>()
            .join("\n");
        if t.reply.trim().is_empty() {
            t.reply = done;
        }
        Ok(t)
    }

    /// The `context_handoff` row a send writes before the person's message: pending, or failed with `failed` as the
    /// reason when it could not even be built.
    pub fn record_context_handoff(
        &self,
        thread_id: i64,
        plan: &Plan,
        failed: Option<&str>,
    ) -> Result<i64> {
        let row = Row::ContextHandoff {
            from: plan.from.clone(),
            to: plan.to.clone(),
            state: if failed.is_some() {
                State::Failed
            } else {
                State::Pending
            },
            reason: failed.map(str::to_string),
        };
        self.add_message(
            thread_id,
            "agent",
            KIND,
            &crate::json_to_string(&row).unwrap_or_default(),
        )
    }

    /// The state row for the thread's newest handoff. Delivered also restarts the thread's context meter: the new
    /// session reports its own.
    pub fn settle_context_handoff(&self, thread_id: i64, how: &Settled) -> Result<i64> {
        let row = match how {
            Settled::Delivered(b) => Row::ContextHandoffState {
                state: State::Delivered,
                reason: None,
                delivered: Some(b.clone()),
            },
            Settled::Failed(why) => Row::ContextHandoffState {
                state: State::Failed,
                reason: Some(why.clone()),
                delivered: None,
            },
        };
        if matches!(how, Settled::Delivered(_)) {
            self.forget_context(thread_id)?;
        }
        self.add_message(
            thread_id,
            "agent",
            STATE_KIND,
            &crate::json_to_string(&row).unwrap_or_default(),
        )
    }

    /// Settle the thread's newest handoff as failed when it is still pending: its turn is gone (the app closed between
    /// the record and the send), so its text was never built and nothing was sent. Returns how many it settled.
    pub fn settle_orphan_context_handoffs(&self, thread_id: i64) -> Result<usize> {
        let Some(last) = self.context_handoffs(thread_id)?.pop() else {
            return Ok(0);
        };
        if last.state != State::Pending {
            return Ok(0);
        }
        let why = format!(
            "The app closed before the thread reached {}.",
            crate::failover::agent_label(&last.to.agent)
        );
        self.settle_context_handoff(thread_id, &Settled::Failed(why))?;
        Ok(1)
    }

    /// Every handoff of `thread_id`, oldest first, each with the newest state row after it.
    pub fn context_handoffs(&self, thread_id: i64) -> Result<Vec<Record>> {
        let rows: Vec<(i64, String)> = self
            .conn
            .prepare_cached(
                "SELECT id,body FROM messages WHERE thread_id=?1 AND kind IN (?2,?3) ORDER BY id",
            )?
            .query_map(params![thread_id, KIND, STATE_KIND], |r| {
                Ok((r.get(0)?, r.get(1)?))
            })?
            .collect::<Result<_>>()?;
        let mut out: Vec<Record> = vec![];
        for (id, body) in rows {
            match crate::json_from_str::<Row>(&body) {
                Ok(Row::ContextHandoff {
                    from,
                    to,
                    state,
                    reason,
                }) => out.push(Record {
                    msg_id: id,
                    from,
                    to,
                    state,
                    reason,
                    delivered: None,
                }),
                Ok(Row::ContextHandoffState {
                    state,
                    reason,
                    delivered,
                }) => {
                    if let Some(r) = out.last_mut() {
                        r.state = state;
                        r.reason = reason;
                        r.delivered = delivered;
                    }
                }
                _ => {}
            }
        }
        Ok(out)
    }

    /// The `model_change` row a send on the same seat with another model or effort writes before the person's message.
    pub fn record_model_change(&self, thread_id: i64, from: &Side, to: &Side) -> Result<i64> {
        let row = Row::ModelChange {
            from: from.clone(),
            to: to.clone(),
        };
        self.add_message(
            thread_id,
            "agent",
            MODEL_KIND,
            &crate::json_to_string(&row).unwrap_or_default(),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The rows docs/CORE-API.md "Context handoff" writes parse as this module's rows and write back the same bytes.
    #[test]
    fn the_contracts_rows_are_the_rows_written() {
        let doc = include_str!("../../../docs/CORE-API.md").replace('\r', "");
        let section = doc
            .split("## Context handoff (`sequence_core::context_handoff`)")
            .nth(1)
            .and_then(|s| s.split("\n## ").next())
            .expect("the section");
        let rows: Vec<&str> = section
            .lines()
            .filter(|l| l.starts_with("{\"type\":"))
            .collect();
        assert_eq!(rows.len(), 4, "{rows:?}");
        for line in rows {
            let row: Row = crate::json_from_str(line).unwrap_or_else(|e| panic!("{line}: {e}"));
            assert_eq!(crate::json_to_string(&row).unwrap(), line);
        }
    }

    #[test]
    fn left_out_turns_read_as_short_ranges() {
        assert_eq!(ranges(&[2, 3, 4, 7, 9, 10]), "2 to 4, 7, 9 to 10");
        assert_eq!(ranges(&[5]), "5");
    }
}
