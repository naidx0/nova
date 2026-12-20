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
use rusqlite::{params, OptionalExtension, Result};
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
/// The person sent a failed handoff's message again: that divider and its message copy give their place to the new send.
pub const AGAIN_KIND: &str = "context_handoff_again";
/// The CLI's own compaction as the person types it (`seq_providers::COMPACT`): a command to that CLI, never handed.
const COMPACT: &str = "/compact";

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
    pub completed: Vec<String>,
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

/// A handoff as its rows say, the newest state row of its run folded in.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Record {
    pub msg_id: i64,
    /// The turn's run: its state rows name the same one (message ids differ on the person's other computers).
    pub run: String,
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
        #[serde(default)]
        run: String,
        from: Vec<Side>,
        to: Side,
        state: State,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        reason: Option<String>,
    },
    ContextHandoffState {
        #[serde(default)]
        run: String,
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
    ContextHandoffAgain {
        run: String,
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

pub(crate) fn ledger_key(thread_id: i64) -> String {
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

/// Text scrubbed of secrets the way memory is (`proof::redact`), whole: before any cut, so a key or a private key block
/// across a cut is found in full and nothing after it in the turn is lost.
fn scrub(s: &str) -> String {
    crate::proof::redact(s.trim())
}

/// The command's observed outcome, never inferred from the agent's reply.
pub(crate) fn command_result(command: &str, exit: Option<i32>) -> String {
    let Some(code) = exit else {
        return " (needs_recheck: no exit code)".into();
    };
    let verdict = if !crate::proof::is_check(command) {
        ""
    } else if code != 0 {
        " [check failed, needs_recheck]"
    } else if crate::proof::vacuous(command).is_some() {
        " [needs_recheck]"
    } else {
        " [check passed]"
    };
    format!(" (exit {code}){verdict}")
}

/// One turn as text, each field scrubbed then cut, unable to close the prompt's blocks. `ask_only`: the person's
/// message alone (a turn whose whole does not fit). Returns the text and how many command outputs were cut.
fn render(t: &Turn, ask_only: bool, checkpoint: bool) -> (String, usize) {
    let mut s = String::new();
    let mut cut = 0;
    if ask_only {
        s.push_str(&format!("[Turn {}, the person's message only]\n", t.n));
    } else {
        s.push_str(&format!("[Turn {}]\n", t.n));
    }
    s.push_str(&format!(
        "Person: {}\n",
        cut_middle(&scrub(&t.ask), TEXT_MAX)
    ));
    if ask_only {
        return (defang(&s), 0);
    }
    let reply = scrub(&t.reply);
    s.push_str(&format!(
        "Agent: {}\n",
        if reply.is_empty() {
            "(no reply)".to_string()
        } else {
            cut_middle(&reply, TEXT_MAX)
        }
    ));
    if !t.plan.is_empty() {
        s.push_str("Plan:\n");
        for p in &t.plan {
            s.push_str(&format!("- {}: {}\n", plan_word(p.status), scrub(&p.text)));
        }
    }
    if checkpoint {
        for action in &t.completed {
            s.push_str(&format!("Completed (verify before repeating): {action}\n"));
        }
    }
    for c in &t.commands {
        let exit = command_result(&c.command, c.exit);
        s.push_str(&format!("Command: {}{exit}\n", scrub(&c.command)));
        if let Some(out) = c.output.as_deref().filter(|o| !o.trim().is_empty()) {
            let (kept, was_cut) = head_tail(crate::proof::redact(out).trim_end());
            cut += usize::from(was_cut);
            s.push_str(&kept);
            s.push('\n');
        }
    }
    if !t.files.is_empty() {
        let files: Vec<String> = t
            .files
            .iter()
            .map(|f| format!("{} (+{} -{})", scrub(&f.path), f.added, f.removed))
            .collect();
        s.push_str(&format!("Files changed: {}\n", files.join(", ")));
    }
    for e in &t.errors {
        s.push_str(&format!("Error: {}\n", crate::recall::cut(&scrub(e), 400)));
    }
    (defang(&s), cut)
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

/// The handed text for `turns` (oldest first) within `budget` tokens, or `None` when not even its frame and the newest
/// person's message fit (an empty frame is never sent). Whole turns only: the latest, then the first (each its message
/// alone when the whole turn does not fit), then newest to oldest until one does not fit. What was left out is named.
pub fn build(turns: &[Turn], from: &[Side], delta: bool, budget: usize) -> Option<Built> {
    build_inner(turns, from, delta, budget, false)
}

pub const CONTINUE: &str = "Continue the interrupted request from the saved progress. Do not repeat completed steps. Check unfinished work against the workspace first.";

/// A continuation must carry the interrupted work. Never silently reduce it to the request alone.
pub fn build_checkpoint(turns: &[Turn], from: &[Side], budget: usize) -> Option<Built> {
    // Keep the original request and all of its continuations together, even after several switches.
    let start = turns.iter().rposition(|t| t.ask != CONTINUE)?;
    let built = build_inner(turns, from, false, budget, true)?;
    if built.left_out.iter().any(|&n| n >= turns[start].n) {
        return None;
    }
    Some(built)
}

fn build_inner(
    turns: &[Turn],
    from: &[Side],
    delta: bool,
    budget: usize,
    checkpoint: bool,
) -> Option<Built> {
    let (first, last) = (turns.first()?.n, turns.last()?.n);
    let frame = estimate_tokens(&header(from, delta, first, last, &[]))
        + estimate_tokens(CLOSE)
        + LEFT_OUT_ROOM / 4;
    let mut room = budget.checked_sub(frame)?;
    let rendered: Vec<(String, usize)> =
        turns.iter().map(|t| render(t, false, checkpoint)).collect();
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
    if !take(n - 1, rendered[n - 1].clone(), &mut room) {
        if checkpoint {
            return None;
        }
        take(n - 1, render(&turns[n - 1], true, false), &mut room);
    }
    if n > 1 && !take(0, rendered[0].clone(), &mut room) {
        if checkpoint && turns[1..].iter().all(|t| t.ask == CONTINUE) {
            return None;
        }
        take(0, render(&turns[0], true, false), &mut room);
    }
    for i in (1..n.saturating_sub(1)).rev() {
        if !take(i, rendered[i].clone(), &mut room) {
            break;
        }
    }
    if kept.iter().all(Option::is_none) {
        return None;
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

    /// The agent, model and effort `thread_id` runs on now: the seat that ran its last chat turn, else its last turn's
    /// agent and model (a thread from before the ledger), else its own agent. `None` for an unknown thread.
    pub fn thread_side(&self, thread_id: i64) -> Result<Option<Side>> {
        if let Some(h) = self.ledger(thread_id)?.holder {
            return Ok(Some(h.side));
        }
        let (agent, model) = match self.last_turn_identity(thread_id) {
            Some(id) => id,
            None => match self.thread(thread_id)? {
                Some(t) => (t.agent, String::new()),
                None => return Ok(None),
            },
        };
        Ok(Some(Side {
            agent,
            model,
            effort: None,
        }))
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
            // A model nothing named (the default failover opened) is no model to change from.
            let effort_changed = ledger.holder.is_some() && holder.side.effort != side.effort;
            let named = !holder.side.model.is_empty();
            return Ok(
                if named && (holder.side.model != side.model || effort_changed) {
                    Next::ModelChanged {
                        from: holder.side,
                        to: side.clone(),
                    }
                } else {
                    Next::Same
                },
            );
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
        let since = ledger.seen.get(&seat.key()).copied().unwrap_or(0);
        // Nothing this seat missed is left (a person's message deleted since): an ordinary send, not a handoff.
        if !self.handoff_has_turns(thread_id, since)? {
            return Ok(Next::Same);
        }
        Ok(Next::Handoff(Plan {
            from,
            to: side.clone(),
            since,
        }))
    }

    /// Whether `thread_id` has a person's message after `after` that a handoff carries (the CLI's own compaction is not).
    fn handoff_has_turns(&self, thread_id: i64, after: i64) -> Result<bool> {
        self.conn.query_row(
            "SELECT EXISTS(SELECT 1 FROM messages WHERE thread_id=?1 AND role='user' AND kind='text' AND id>?2
             AND trim(body, char(32,9,10,13))<>?3)",
            params![thread_id, after, COMPACT],
            |r| r.get(0),
        )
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
        )?;
        // A synced reply routes by the thread row. Publish the provider only once
        // its session takes the message, using the existing thread-change trigger.
        self.conn.execute(
            "UPDATE threads SET agent=?2 WHERE id=?1 AND agent<>?2 AND kind='chat'
             AND parent_id IS NULL AND imported IS NULL
             AND NOT EXISTS (SELECT 1 FROM sync_thread_owner WHERE id=?1)",
            rusqlite::params![thread_id, side.agent],
        )?;
        Ok(())
    }

    /// Failover moved the turn that began at the person's message `user_msg` from `from` to `to`, which finished it: `to`
    /// holds the thread now (its session got the thread and the message from failover). `from`'s session never saw how
    /// that turn ended, so a handoff back to it carries the turn again (unless it is `to`: back on its own seat).
    pub fn handoff_moved(
        &self,
        thread_id: i64,
        from: &Seat,
        to: &Seat,
        side: &Side,
        user_msg: i64,
    ) -> Result<()> {
        self.handoff_begin(thread_id, to, side, user_msg)?;
        if from == to {
            return Ok(());
        }
        let mut ledger = self.ledger(thread_id)?;
        if let Some(seen) = ledger.seen.get_mut(&from.key()).filter(|s| **s >= user_msg) {
            *seen = user_msg.saturating_sub(1);
            self.set_kv(
                &ledger_key(thread_id),
                &crate::json_to_string(&ledger).unwrap_or_default(),
            )?;
        }
        Ok(())
    }

    /// The agent failover last moved run `run` of `thread_id` to (its newest `provider_switch` row), when it moved.
    pub fn handoff_run_moved_to(&self, thread_id: i64, run: &str) -> Result<Option<String>> {
        let body: Option<String> = self
            .conn
            .query_row(
                "SELECT m.body FROM messages m JOIN run_messages r ON r.msg_id=m.id AND r.thread_id=m.thread_id
                 WHERE m.thread_id=?1 AND r.run_id=?2 AND m.kind='provider_switch' ORDER BY m.id DESC LIMIT 1",
                params![thread_id, run],
                |r| r.get(0),
            )
            .optional()?;
        Ok(match body.map(|b| crate::json_from_str::<AgentEvent>(&b)) {
            Some(Ok(AgentEvent::ProviderSwitch { to, .. })) => Some(to),
            _ => None,
        })
    }

    /// The person's newest message in `thread_id` (0 when none): where the turn it starts hands over up to.
    pub fn handoff_mark(&self, thread_id: i64) -> Result<i64> {
        self.conn.query_row(
            "SELECT COALESCE(MAX(id),0) FROM messages WHERE thread_id=?1 AND role='user' AND kind='text'",
            params![thread_id],
            |r| r.get(0),
        )
    }

    /// Re-read at the switch. The CLI may have changed both files and the evidence behind
    /// its original memory since the turn began. Never reload unrelated notes or side threads.
    pub fn failover_packet(
        &self,
        thread_id: i64,
        memory: &[crate::store::MemoryItem],
        user: &str,
        from: &str,
        partial: &str,
        log: Option<&str>,
    ) -> Result<String> {
        let mut evidence = String::new();
        let mut valid = Vec::new();
        for m in memory {
            if let Ok(Some(e)) = self.mem_entry(m.id) {
                if e.needs_recheck() {
                    evidence.push_str(&format!(
                        "needs_recheck: memory {} has changed code evidence.\n",
                        e.id
                    ));
                } else if e.deleted_at.is_none()
                    && e.superseded_by.is_none()
                    && e.updated_at == m.updated_at
                {
                    valid.push(m.clone());
                }
            }
        }
        if let Some(facts) = self.thread_facts(thread_id)? {
            for d in crate::proof::build_docs(&facts).into_iter().take(12) {
                evidence.push_str(&format!(
                    "Proof {}: {} ({}/{} verified)\n",
                    defang(&cut_middle(&scrub(&d.doc), 180)),
                    d.roll.verdict,
                    d.roll.verified,
                    d.roll.total
                ));
            }
        }
        let mut turns = self.handoff_turns(thread_id, 0, i64::MAX)?;
        // Keep the most recent outputs. Older output must not force an ask-only
        // handoff that loses the edits, commands and exits of the interrupted turn.
        for command in turns
            .iter_mut()
            .rev()
            .flat_map(|t| t.commands.iter_mut().rev())
            .filter(|c| c.output.is_some())
            .skip(4)
        {
            command.output = None;
        }
        // The final request and streamed tail go in the continuation block below.
        if let Some(last) = turns.last_mut() {
            if last.reply.trim() == partial.trim() {
                last.reply.clear();
            }
            if last.ask.trim() == user.trim()
                && last.reply.is_empty()
                && last.commands.is_empty()
                && last.files.is_empty()
                && last.errors.is_empty()
                && last.plan.is_empty()
            {
                turns.pop();
            }
        }
        let side = Side {
            agent: from.into(),
            ..Default::default()
        };
        let mut packet = build(&turns, &[side], false, MAX_TOKENS / 2)
            .map(|b| b.text)
            .unwrap_or_default();
        if !evidence.is_empty() {
            packet.push_str(&format!("<note>\n{evidence}</note>\n"));
        }
        let remaining = MAX_TOKENS.saturating_sub(estimate_tokens(&packet));
        let tail = crate::context::pack_handoff_at(
            &valid,
            &[],
            user,
            from,
            &defang(&cut_middle(&scrub(partial), TEXT_MAX)),
            remaining,
            log,
        );
        packet.push_str(&tail.prompt);
        Ok(packet)
    }

    /// The turns of `thread_id` whose person's message is after `after` and before `before`, oldest first, numbered by
    /// their place in the thread. A turn that was the CLI's own compaction is not one.
    pub fn handoff_turns(&self, thread_id: i64, after: i64, before: i64) -> Result<Vec<Turn>> {
        let starts = self.turn_starts(thread_id, 0)?;
        let resent = self.resent_messages(thread_id)?;
        // A folder stored empty or blank is none, as everywhere else; the root holds every path and so names none.
        let folder = self
            .thread(thread_id)?
            .and_then(|t| t.project)
            .map(|p| {
                p.trim()
                    .replace('\\', "/")
                    .trim_end_matches('/')
                    .to_string()
            })
            .filter(|p| !p.is_empty())
            .map(|p| format!("{p}/"));
        let mut out = vec![];
        let mut n = 0;
        for (i, start) in starts.iter().enumerate() {
            // A message sent again is handed once, as the send that carried it: the thread no longer shows the copy.
            if resent.contains(&start.id) {
                continue;
            }
            n += 1;
            if start.id <= after || start.id >= before {
                continue;
            }
            let end = starts.get(i + 1).map_or(before, |s| s.id.min(before));
            let t = self.handoff_turn(thread_id, n, start.id, end, folder.as_deref())?;
            if t.ask.trim() != COMPACT {
                out.push(t);
            }
        }
        Ok(out)
    }

    /// Turn `n`, from the person's message `start` to `end`; a file it changed inside `folder` (with its closing slash)
    /// reads relative to it.
    fn handoff_turn(
        &self,
        thread_id: i64,
        n: usize,
        start: i64,
        end: i64,
        folder: Option<&str>,
    ) -> Result<Turn> {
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
        // Without a call id, only an unfinished step can take an update with the same label and target.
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
                        Ok(ev @ AgentEvent::Step { .. }) => {
                            let AgentEvent::Step {
                                id, label, target, ..
                            } = &ev
                            else {
                                continue;
                            };
                            let name = format!("{label}\t{target}");
                            match steps.iter_mut().find(|(i, n, _, previous)| match (i, id) {
                                (Some(a), Some(b)) => a == b,
                                (None, None) => {
                                    *n == name
                                        && matches!(
                                            previous,
                                            AgentEvent::Step {
                                                status: StepStatus::Running,
                                                ..
                                            }
                                        )
                                }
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
                StepKind::Edit if status == StepStatus::Running => t
                    .errors
                    .push(format!("needs_recheck: unfinished edit {target}")),
                StepKind::Edit if status == StepStatus::Done => {
                    let path = target.replace('\\', "/");
                    let path = match folder.and_then(|f| path.strip_prefix(f)) {
                        Some(inside) => inside.to_string(),
                        None => path,
                    };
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
                StepKind::Think => {}
                _ if status == StepStatus::Done => {
                    t.completed.push(format!(
                        "{kind:?} #{msg_id} {}",
                        cut_middle(&scrub(&label), 256)
                    ));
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

    /// The `context_handoff` row the send of run `run` writes before the person's message: pending, or failed with
    /// `failed` as the reason when it could not even be built.
    pub fn record_context_handoff(
        &self,
        thread_id: i64,
        plan: &Plan,
        run: &str,
        failed: Option<&str>,
    ) -> Result<i64> {
        let row = Row::ContextHandoff {
            run: run.to_string(),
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

    /// The state row for the handoff of run `run`. Delivered also restarts the thread's context meter: the new session
    /// reports its own.
    pub fn settle_context_handoff(&self, thread_id: i64, run: &str, how: &Settled) -> Result<i64> {
        let row = match how {
            Settled::Delivered(b) => Row::ContextHandoffState {
                run: run.to_string(),
                state: State::Delivered,
                reason: None,
                delivered: Some(b.clone()),
            },
            Settled::Failed(why) => Row::ContextHandoffState {
                run: run.to_string(),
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

    /// Settle the thread's handoffs still pending as failed when no turn of the thread is working: their turns are gone
    /// (the app closed between the record and the send), so their text was never built and nothing was sent. A turn
    /// still opening its agent keeps its own. Returns how many it settled.
    pub fn settle_orphan_context_handoffs(&self, thread_id: i64) -> Result<usize> {
        let working = self.thread(thread_id)?.is_some_and(|t| {
            crate::threadstatus::ThreadStatus::parse(&t.status)
                .is_some_and(crate::threadstatus::ThreadStatus::is_working)
        });
        if working {
            return Ok(0);
        }
        let pending: Vec<Record> = self
            .context_handoffs(thread_id)?
            .into_iter()
            .filter(|r| r.state == State::Pending)
            .collect();
        for r in &pending {
            let why = format!(
                "The app closed before the thread reached {}.",
                crate::failover::agent_label(&r.to.agent)
            );
            self.settle_context_handoff(thread_id, &r.run, &Settled::Failed(why))?;
        }
        Ok(pending.len())
    }

    /// Every handoff of `thread_id`, oldest first, each with the newest state row of its run.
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
                    run,
                    from,
                    to,
                    state,
                    reason,
                }) => out.push(Record {
                    msg_id: id,
                    run,
                    from,
                    to,
                    state,
                    reason,
                    delivered: None,
                }),
                Ok(Row::ContextHandoffState {
                    run,
                    state,
                    reason,
                    delivered,
                }) => {
                    if let Some(r) = out.iter_mut().rev().find(|r| r.run == run) {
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

    /// The `context_handoff_again` row: the person sent the failed handoff of run `run` again, so the thread draws that
    /// divider and the message it came with no more; the new send's own rows say how it went.
    pub fn context_handoff_again(&self, thread_id: i64, run: &str) -> Result<i64> {
        let row = Row::ContextHandoffAgain {
            run: run.to_string(),
        };
        self.add_message(
            thread_id,
            "agent",
            AGAIN_KIND,
            &crate::json_to_string(&row).unwrap_or_default(),
        )
    }

    /// The person's messages a Send again stood in for: for each failed handoff a `context_handoff_again` row names, the
    /// person's message right after its row. The new send stored that message again.
    pub fn resent_messages(&self, thread_id: i64) -> Result<Vec<i64>> {
        let again: Vec<(i64, String)> = self
            .conn
            .prepare_cached(
                "SELECT id,body FROM messages WHERE thread_id=?1 AND kind=?2 ORDER BY id",
            )?
            .query_map(params![thread_id, AGAIN_KIND], |r| {
                Ok((r.get::<_, i64>(0)?, r.get::<_, String>(1)?))
            })?
            .filter_map(|row| {
                let (id, body) = row.ok()?;
                match crate::json_from_str::<Row>(&body) {
                    Ok(Row::ContextHandoffAgain { run }) => Some((id, run)),
                    _ => None,
                }
            })
            .collect();
        if again.is_empty() {
            return Ok(vec![]);
        }
        let mut copy = self.conn.prepare_cached(
            "SELECT MIN(id) FROM messages WHERE thread_id=?1 AND role='user' AND kind='text' AND id>?2 AND id<?3",
        )?;
        let mut out = vec![];
        for r in self.context_handoffs(thread_id)? {
            if r.state != State::Failed {
                continue;
            }
            // The copy lies between the failed row and the again row that names its run, never after that.
            let Some((at, _)) = again
                .iter()
                .find(|(id, run)| *run == r.run && *id > r.msg_id)
            else {
                continue;
            };
            let found: Option<i64> =
                copy.query_row(params![thread_id, r.msg_id, at], |row| row.get(0))?;
            out.extend(found);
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

    #[test]
    fn checkpoint_never_falls_back_to_just_the_request() {
        let turn = Turn {
            n: 1,
            ask: "finish".into(),
            // A unique marker distinguishes tool progress from the continuation instruction itself.
            reply: "completed-layout ".repeat(800),
            ..Turn::default()
        };
        let turns = [
            turn,
            Turn {
                n: 2,
                ask: CONTINUE.into(),
                ..Turn::default()
            },
        ];
        let small = build(&turns, &[], false, 512).unwrap();
        assert!(!small.text.contains("completed-layout"));
        assert!(build_checkpoint(&turns, &[], 512).is_none());
        assert!(build_checkpoint(&turns, &[], MAX_TOKENS)
            .unwrap()
            .text
            .contains("completed-layout"));
    }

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
        assert_eq!(rows.len(), 5, "{rows:?}");
        for line in rows {
            let row: Row = crate::json_from_str(line).unwrap_or_else(|e| panic!("{line}: {e}"));
            assert_eq!(crate::json_to_string(&row).unwrap(), line);
        }
    }

    /// A thread's side is the seat that ran its last chat turn, model and effort included; before any turn, its own
    /// agent; after failover, the agent that finished the turn.
    #[test]
    fn a_threads_side_is_the_seat_that_holds_it() {
        let s = Store::memory_db().unwrap();
        let t = s.create_thread("t", "codex", None).unwrap();
        let seat = |a: &str| Seat {
            agent: a.into(),
            account: format!("{a}-home"),
        };
        let side = |a: &str, m: &str, e: &str| Side {
            agent: a.into(),
            model: m.into(),
            effort: Some(e.into()),
        };
        let codex = Side {
            agent: "codex".into(),
            ..Side::default()
        };
        assert_eq!(s.thread_side(t).unwrap(), Some(codex));
        assert_eq!(s.thread_side(t + 1).unwrap(), None);
        let first = s.add_message(t, "user", "text", "hello").unwrap();
        s.handoff_begin(t, &seat("codex"), &side("codex", "gpt-6", "high"), first)
            .unwrap();
        assert_eq!(
            s.thread_side(t).unwrap(),
            Some(side("codex", "gpt-6", "high"))
        );
        let second = s.add_message(t, "user", "text", "go on").unwrap();
        s.handoff_moved(
            t,
            &seat("codex"),
            &seat("claude"),
            &side("claude", "opus", "medium"),
            second,
        )
        .unwrap();
        assert_eq!(
            s.thread_side(t).unwrap(),
            Some(side("claude", "opus", "medium"))
        );
    }

    /// Turns the target seat missed that are gone (a person's message deleted since) leave nothing to hand: the send is
    /// an ordinary one, never a failure.
    #[test]
    fn an_empty_delta_is_no_handoff() {
        let s = Store::memory_db().unwrap();
        let t = s.create_thread("t", "claude", None).unwrap();
        let seat = |a: &str| Seat {
            agent: a.into(),
            account: format!("{a}-home"),
        };
        let side = |a: &str| Side {
            agent: a.into(),
            ..Side::default()
        };
        let first = s.add_message(t, "user", "text", "hello").unwrap();
        s.handoff_begin(t, &seat("claude"), &side("claude"), first)
            .unwrap();
        let second = s.add_message(t, "user", "text", "on gemini").unwrap();
        s.handoff_begin(t, &seat("gemini"), &side("gemini"), second)
            .unwrap();
        s.conn
            .execute("DELETE FROM messages WHERE id=?1", [second])
            .unwrap();
        assert_eq!(
            s.handoff_next(t, &seat("claude"), &side("claude"), |_| String::new())
                .unwrap(),
            Next::Same
        );
    }

    /// A file the turn changed inside the thread's folder reads relative to it, as the rest of the handed text does; a
    /// file outside it, or in a folder that only starts with the same letters, keeps its full path.
    #[test]
    fn a_changed_file_in_the_threads_folder_reads_relative_to_it() {
        let s = Store::memory_db().unwrap();
        let t = s
            .create_thread_as("t", "claude", None, "chat", Some("/work/app"))
            .unwrap();
        s.add_message(t, "user", "text", "fix it").unwrap();
        for target in [
            "/work/app/src/a.rs",
            "src/b.rs",
            "/work/apple/c.rs",
            "/etc/hosts",
        ] {
            let step = format!(
                "{{\"type\":\"step\",\"kind\":\"edit\",\"label\":\"Edited\",\"target\":\"{target}\",\"added\":1,\"removed\":0}}"
            );
            s.add_message(t, "agent", "step", &step).unwrap();
        }
        let turns = s.handoff_turns(t, 0, i64::MAX).unwrap();
        let files: Vec<&str> = turns[0].files.iter().map(|f| f.path.as_str()).collect();
        assert_eq!(
            files,
            ["src/a.rs", "src/b.rs", "/work/apple/c.rs", "/etc/hosts"]
        );
        // A folder stored empty, blank or as the root is no folder: every path keeps its own form.
        for folder in ["", "  ", "/"] {
            let t = s
                .create_thread_as("t", "claude", None, "chat", Some(folder))
                .unwrap();
            s.add_message(t, "user", "text", "fix it").unwrap();
            let step = "{\"type\":\"step\",\"kind\":\"edit\",\"label\":\"Edited\",\"target\":\"/etc/hosts\",\"added\":1,\"removed\":0}";
            s.add_message(t, "agent", "step", step).unwrap();
            let turns = s.handoff_turns(t, 0, i64::MAX).unwrap();
            assert_eq!(turns[0].files[0].path, "/etc/hosts", "folder {folder:?}");
        }
    }

    /// A reply still stored as its streamed pieces (agent text rows, each a text event) hands over as one reply of one
    /// turn, and a resent copy before it changes nothing about that.
    #[test]
    fn a_reply_in_pieces_hands_over_as_one_turn() {
        let s = Store::memory_db().unwrap();
        let t = s.create_thread("t", "claude", None).unwrap();
        failed(&s, t, "r1", Some("ask"));
        s.context_handoff_again(t, "r1").unwrap();
        s.add_message(t, "user", "text", "ask").unwrap();
        for piece in ["The form ", "keeps the email ", "now."] {
            let body = format!("{{\"type\":\"text\",\"delta\":\"{piece}\"}}");
            s.add_message(t, "agent", "text", &body).unwrap();
        }
        let turns = s.handoff_turns(t, 0, i64::MAX).unwrap();
        assert_eq!(turns.len(), 1, "{turns:?}");
        assert_eq!(
            (turns[0].ask.as_str(), turns[0].reply.as_str()),
            ("ask", "The form keeps the email now.")
        );
    }

    /// A failed handoff of run `run` in `t`: its record, and the person's message it came with when `copy` is given.
    fn failed(s: &Store, t: i64, run: &str, copy: Option<&str>) -> Option<i64> {
        let plan = Plan {
            from: vec![],
            to: Side::default(),
            since: 0,
        };
        s.record_context_handoff(t, &plan, run, Some("could not start"))
            .unwrap();
        copy.map(|c| s.add_message(t, "user", "text", c).unwrap())
    }

    /// An again row is about the copy before it: one with no failed copy before it never hides a later message.
    #[test]
    fn an_again_row_hides_only_the_copy_before_it() {
        let s = Store::memory_db().unwrap();
        let t = s.create_thread("t", "claude", None).unwrap();
        failed(&s, t, "r1", None);
        s.context_handoff_again(t, "r1").unwrap();
        s.add_message(t, "user", "text", "the new send").unwrap();
        assert!(s.resent_messages(t).unwrap().is_empty());
        let copy = failed(&s, t, "r2", Some("ask")).unwrap();
        s.context_handoff_again(t, "r2").unwrap();
        s.add_message(t, "user", "text", "ask").unwrap();
        assert_eq!(s.resent_messages(t).unwrap(), [copy]);
    }

    /// A chat's conversation leaves the resent copy out and still holds as many lines as it asks for.
    #[test]
    fn the_transcript_drops_a_resent_copy_and_keeps_its_length() {
        let s = Store::memory_db().unwrap();
        let t = s.create_thread("t", "claude", None).unwrap();
        s.add_message(t, "user", "text", "first").unwrap();
        failed(&s, t, "r1", Some("ask"));
        s.context_handoff_again(t, "r1").unwrap();
        s.add_message(t, "user", "text", "ask").unwrap();
        s.add_message(t, "agent", "text", "answer").unwrap();
        let said: Vec<String> = s
            .transcript(t, 3)
            .unwrap()
            .into_iter()
            .map(|l| l.body)
            .collect();
        assert_eq!(said, ["first", "ask", "answer"]);
    }

    #[test]
    fn left_out_turns_read_as_short_ranges() {
        assert_eq!(ranges(&[2, 3, 4, 7, 9, 10]), "2 to 4, 7, 9 to 10");
        assert_eq!(ranges(&[5]), "5");
    }
}
