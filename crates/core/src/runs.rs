//! Run identity. Approval sinks, harness MCP callers and stop handles are all keyed by a run id, so
//! two agents running on one stored thread (a group chat) each need their own: a shared id would let
//! the second `attach` replace the first's approval sink, the first `detach` remove the second's,
//! and one stop handle overwrite the other.
use crate::sync::Mutex;
use std::collections::{HashMap, HashSet};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::OnceLock;
use tokio::sync::oneshot;

static PROCESS_NONCE: OnceLock<u128> = OnceLock::new();
static NEXT_REGISTRY: AtomicU64 = AtomicU64::new(1);

/// Resolve the thread prefix of a run id. Accept the historical `t<thread>` and
/// `t<thread>-<agent>-<sequence>` forms as well as current registry IDs, while
/// rejecting arbitrary strings that merely begin with `t` and digits.
pub fn thread_id_from_run_id(run_id: &str) -> Option<i64> {
    let rest = run_id.strip_prefix('t')?;
    let mut parts = rest.split('-');
    let raw_thread = parts.next()?;
    let thread = raw_thread.parse::<i64>().ok()?;
    if thread <= 0 || thread.to_string() != raw_thread {
        return None;
    }
    let suffix: Vec<_> = parts.collect();
    let valid_agent = |agent: &str| {
        !agent.is_empty()
            && agent
                .bytes()
                .all(|c| c.is_ascii_alphanumeric() || c == b'_')
    };
    let positive_number = |number: &str| {
        number
            .parse::<u64>()
            .ok()
            .is_some_and(|value| value > 0 && value.to_string() == number)
    };
    let valid_suffix = match suffix.as_slice() {
        [] => true,
        // Legacy run ID emitted before RunRegistry added its process nonce.
        [agent, sequence] => valid_agent(agent) && positive_number(sequence),
        // Current: t<thread>-<agent>-<32 hex nonce>-<registry>-<sequence>.
        [agent, nonce, registry, sequence] => {
            valid_agent(agent)
                && nonce.len() == 32
                && nonce.bytes().all(|c| c.is_ascii_hexdigit())
                && positive_number(registry)
                && positive_number(sequence)
        }
        _ => false,
    };
    valid_suffix.then_some(thread)
}

pub struct RunRegistry {
    seq: AtomicU64,
    instance: u64,
    stops: Mutex<HashMap<String, (i64, oneshot::Sender<()>)>>,
    draining: Mutex<HashMap<String, oneshot::Sender<()>>>,
    starting: Mutex<HashSet<i64>>,
}

impl Default for RunRegistry {
    fn default() -> Self {
        let instance = NEXT_REGISTRY.fetch_add(1, Ordering::Relaxed);
        Self {
            seq: AtomicU64::new(0),
            instance,
            stops: Mutex::new(HashMap::new()),
            draining: Mutex::default(),
            starting: Mutex::default(),
        }
    }
}

fn process_nonce() -> u128 {
    *PROCESS_NONCE.get_or_init(|| {
        let started = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|duration| duration.as_nanos())
            .unwrap_or_default();
        (u128::from(std::process::id()) << 96) ^ started
    })
}

/// Serializes the status check through launch, including the gap between two runs.
pub struct StartReservation {
    registry: std::sync::Arc<RunRegistry>,
    thread: i64,
    pending: Option<String>,
}

impl StartReservation {
    pub fn watch(&mut self, run: &str) -> oneshot::Receiver<()> {
        let (tx, rx) = oneshot::channel();
        self.registry.register(run, self.thread, tx);
        self.pending = Some(run.into());
        rx
    }

    /// The turn's event pump now owns cleanup of the same handle.
    pub fn launched(&mut self) {
        self.pending = None;
    }
}

impl Drop for StartReservation {
    fn drop(&mut self) {
        if let Some(run) = &self.pending {
            self.registry.finish(run);
        }
        self.registry.starting.lock().unwrap().remove(&self.thread);
    }
}

impl RunRegistry {
    pub fn reserve_start(
        self: &std::sync::Arc<Self>,
        thread: i64,
    ) -> Result<StartReservation, &'static str> {
        if !self.starting.lock().unwrap().insert(thread) {
            return Err("A turn is already starting on this thread.");
        }
        Ok(StartReservation {
            registry: self.clone(),
            thread,
            pending: None,
        })
    }

    /// A run id unique across this process and unlikely to collide with an earlier process.
    pub fn run_id(&self, thread_id: i64, agent: &str) -> String {
        let n = self.seq.fetch_add(1, Ordering::Relaxed) + 1;
        let agent: String = agent
            .chars()
            .map(|c| if c.is_ascii_alphanumeric() { c } else { '_' })
            .collect();
        format!(
            "t{thread_id}-{agent}-{:032x}-{}-{n}",
            process_nonce(),
            self.instance
        )
    }

    /// Remember how to stop `run_id`, a run of `thread_id`.
    pub fn register(&self, run_id: &str, thread_id: i64, stop: oneshot::Sender<()>) {
        self.stops
            .lock()
            .unwrap()
            .insert(run_id.into(), (thread_id, stop));
    }

    /// The run ended: forget its stop handle (only its own).
    pub fn finish(&self, run_id: &str) {
        self.stops.lock().unwrap().remove(run_id);
        if let Some(done) = self.draining.lock().unwrap().remove(run_id) {
            let _ = done.send(());
        }
    }

    /// Stop only this run and wait for its producer and event pump to finish.
    pub fn stop_and_drain(&self, run_id: &str) -> Option<oneshot::Receiver<()>> {
        let mut stops = self.stops.lock().unwrap();
        let (_, stop) = stops.remove(run_id)?;
        stop.send(()).ok()?;
        let (done, wait) = oneshot::channel();
        self.draining.lock().unwrap().insert(run_id.into(), done);
        Some(wait)
    }

    /// Stop one run. False when it is not running.
    pub fn stop_run(&self, run_id: &str) -> bool {
        match self.stops.lock().unwrap().remove(run_id) {
            Some((_, k)) => k.send(()).is_ok(),
            None => false,
        }
    }

    /// Stop every run of a thread (the Stop button is per thread). Returns how many were signalled.
    pub fn stop_thread(&self, thread_id: i64) -> usize {
        let mut g = self.stops.lock().unwrap();
        let ids: Vec<String> = g
            .iter()
            .filter(|(_, (t, _))| *t == thread_id)
            .map(|(id, _)| id.clone())
            .collect();
        ids.iter()
            .filter_map(|id| g.remove(id))
            .map(|(_, k)| k.send(()).is_ok())
            .filter(|ok| *ok)
            .count()
    }
}

/// One delegated thread in the tree below a lead.
struct Child {
    parent: i64,
    /// `None` once the thread ended by itself. A finished thread stays in the tree for as long as a thread it
    /// started is still running, because the lead's Stop reaches that one only through it.
    stop: Option<oneshot::Sender<()>>,
    /// Asked for and waiting for a slot of its lead's batch (security review of ux-w17, H2): kept in the tree so a
    /// Stop finds it, and pruned only once it has started and ended.
    queued: bool,
}

#[derive(Default)]
struct ChildTree {
    nodes: HashMap<i64, Child>,
    /// Threads that were told to stop (leads, and everything below them): nothing may register under them
    /// until the thread runs again.
    stopped: HashSet<i64>,
    /// Threads their lead stopped with its `thread stop` tool (and what they started), not the person: the result the
    /// lead hears says so. Cleared when the thread is asked for a new turn.
    by_lead: HashSet<i64>,
}

impl ChildTree {
    /// `thread` or any thread above it was stopped.
    fn under_stopped(&self, thread: i64) -> bool {
        let mut t = thread;
        let mut seen = HashSet::new();
        while seen.insert(t) {
            if self.stopped.contains(&t) {
                return true;
            }
            match self.nodes.get(&t) {
                Some(c) => t = c.parent,
                None => return false,
            }
        }
        false
    }

    /// Every thread below `parent` (not `parent` itself), however deep, finished ones included.
    fn below(&self, parent: i64) -> Vec<i64> {
        let mut found: Vec<i64> = vec![];
        let mut frontier = vec![parent];
        while let Some(p) = frontier.pop() {
            for (child, c) in self.nodes.iter() {
                if c.parent == p && !found.contains(child) {
                    found.push(*child);
                    frontier.push(*child);
                }
            }
        }
        found
    }

    /// Drop finished threads that no running thread hangs below.
    fn prune(&mut self) {
        loop {
            let parents: HashSet<i64> = self.nodes.values().map(|c| c.parent).collect();
            let dead: Vec<i64> = self
                .nodes
                .iter()
                .filter(|(id, c)| c.stop.is_none() && !c.queued && !parents.contains(id))
                .map(|(id, _)| *id)
                .collect();
            if dead.is_empty() {
                return;
            }
            for d in dead {
                self.nodes.remove(&d);
            }
        }
    }

    fn stop(&mut self, threads: Vec<i64>) -> usize {
        let mut n = 0;
        for t in threads {
            self.stopped.insert(t);
            if let Some(c) = self.nodes.remove(&t) {
                if c.stop.map(|k| k.send(()).is_ok()).unwrap_or(false) {
                    n += 1;
                }
            }
        }
        n
    }
}

/// Stop handles of threads that another thread started with `delegate`, so stopping a lead thread also
/// stops everything it started (its side agents, and theirs).
#[derive(Default)]
pub struct ChildStops {
    inner: Mutex<ChildTree>,
}

impl ChildStops {
    /// `child` was started by `parent`; sending on `stop` ends it. A `parent` that was stopped (or sits below a
    /// stopped thread) takes no new children, and a queued `child` that was stopped while it waited does not start
    /// (security review of ux-w17, H2): `stop` is fired at once and this returns false. Call it before the child's
    /// CLI opens, and open nothing on false.
    pub fn register(&self, child: i64, parent: i64, stop: oneshot::Sender<()>) -> bool {
        let mut g = self.inner.lock().unwrap();
        if g.stopped.contains(&child) || g.under_stopped(parent) {
            g.stopped.insert(child);
            let _ = stop.send(());
            return false;
        }
        g.nodes.insert(
            child,
            Child {
                parent,
                stop: Some(stop),
                queued: false,
            },
        );
        true
    }

    /// A new turn of `child` was asked for under `parent` (a `delegate`, or a `thread_message`); it may wait for a
    /// slot before it [`register`](Self::register)s. Asking anew is what lifts an earlier stop of `child` itself
    /// (never the slot freeing); a stop of `child` or anything above it from now on keeps it from starting. False (and
    /// `child` stays stopped) when `parent` was stopped.
    pub fn queue(&self, child: i64, parent: i64) -> bool {
        let mut g = self.inner.lock().unwrap();
        if g.under_stopped(parent) {
            g.stopped.insert(child);
            return false;
        }
        g.stopped.remove(&child);
        g.by_lead.remove(&child);
        g.nodes.insert(
            child,
            Child {
                parent,
                stop: None,
                queued: true,
            },
        );
        true
    }

    /// The child ended by itself. Its place in the tree stays while a thread it started still runs.
    pub fn finish(&self, child: i64) {
        let mut g = self.inner.lock().unwrap();
        if let Some(c) = g.nodes.get_mut(&child) {
            c.stop = None;
        }
        g.prune();
    }

    /// `thread` runs again (a new turn): it takes children again.
    pub fn restart(&self, thread: i64) {
        self.inner.lock().unwrap().stopped.remove(&thread);
    }

    /// Stop every thread below `parent`, however deep. Returns how many were signalled.
    pub fn stop_descendants(&self, parent: i64) -> usize {
        let mut g = self.inner.lock().unwrap();
        let all = g.below(parent);
        g.stopped.insert(parent);
        let n = g.stop(all);
        g.prune();
        n
    }

    /// Stop `thread` itself when it is a delegated thread, and everything below it. Returns how many were signalled.
    pub fn stop_thread(&self, thread: i64) -> usize {
        self.stop_thread_as(thread, false)
    }

    /// [`ChildStops::stop_thread`] from the lead's own `thread stop` tool: the results its lead hears say the lead
    /// stopped them, not the person.
    pub fn stop_thread_by_lead(&self, thread: i64) -> usize {
        self.stop_thread_as(thread, true)
    }

    fn stop_thread_as(&self, thread: i64, by_lead: bool) -> usize {
        let mut g = self.inner.lock().unwrap();
        let mut all = g.below(thread);
        all.push(thread);
        if by_lead {
            g.by_lead.extend(all.iter().copied());
        }
        let n = g.stop(all);
        g.prune();
        n
    }

    /// `thread`'s last stop came from its lead's `thread stop` tool rather than the person.
    pub fn stopped_by_lead(&self, thread: i64) -> bool {
        self.inner.lock().unwrap().by_lead.contains(&thread)
    }
}

/// What a delegated thread hands back to the thread that started it when it ends: its result, including
/// artifacts and page cards, is forwarded into the parent thread, not only kept in the child thread. Stored in the parent as
/// one `report` message (`thread_messages` kind `"report"`, CORE-API "Delegation"); it is a marker, not text, so no prompt
/// carries it twice (the lead already read the result through `await`).
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Report {
    /// Always `"report"`, so the stored body reads like the other markers (`who`, `model`).
    #[serde(rename = "type")]
    pub kind: String,
    pub thread_id: i64,
    pub agent: String,
    pub title: String,
    pub text: String,
    /// The short model label the thread ran on ("Haiku 5.5"), when it was asked for one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model: Option<String>,
    /// The Pilot that did the work when the thread ran as another Pilot (`delegate` with a teammate): `{id, name}`,
    /// so the asking thread says who reported.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pilot: Option<serde_json::Value>,
    /// The newest version of each page or document the thread published, as copied into the parent (its version there).
    pub artifacts: Vec<ReportArtifact>,
    /// The pages the thread showed (`show` kind `page`: the page's data), newest last; the parent draws their cards.
    pub pages: Vec<serde_json::Value>,
    /// The child run's durable claim/check/document verdict, when it was recorded.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub settlement: Option<crate::settle::PersistedSettleSummary>,
    /// The child's receipt: how far its result was checked, and the run's own numbers ([`child_receipt`]).
    /// Absent when the thread recorded no settle summary (it reads as reports always have).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub receipt: Option<ChildReceipt>,
    /// A read error is kept visible without losing the child's ordinary result and artifacts.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub settlement_error: Option<String>,
}

#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct ReportArtifact {
    pub key: String,
    pub title: String,
    pub language: String,
    pub version: i64,
}

/// A finished sub-agent hands its lead one short result: at most this many words (wave 61, wave 13 item 15). The rest stays in
/// the side thread, which the harness `thread` tool's read action reaches. The same cap holds for the `report` in the lead's chat and for `await`.
pub const RESULT_MAX_WORDS: usize = 150;

/// ...and at most this many bytes. A result with no spaces (minified JSON, CJK text, a blob) is one
/// "word" to the word cap and used to come through whole.
pub const RESULT_MAX_BYTES: usize = 4 * 1024;

/// What follows a result that was cut at [`RESULT_MAX_WORDS`] or [`RESULT_MAX_BYTES`].
pub const RESULT_CUT_NOTE: &str = "(Shortened. thread read has the rest.)";

/// `text` as the lead gets it: whole when it is within [`RESULT_MAX_WORDS`] words and
/// [`RESULT_MAX_BYTES`] bytes, else a cut in the middle — about 2/3 head and 1/3 tail of each cap, so
/// the verdict a result usually ends with survives — then [`RESULT_CUT_NOTE`]. A cut never lands
/// inside a char. Line breaks inside the kept parts stay.
pub fn concise_result(text: &str) -> String {
    if text.len() <= RESULT_MAX_BYTES && text.split_whitespace().nth(RESULT_MAX_WORDS).is_none() {
        return text.to_string();
    }
    const GAP: &str = "\n[...]\n";
    let keep = RESULT_MAX_BYTES - GAP.len();
    let head = take_prefix(text, RESULT_MAX_WORDS * 2 / 3, keep * 2 / 3);
    let tail = take_suffix(text, RESULT_MAX_WORDS / 3, keep / 3);
    format!("{head}{GAP}{tail}\n\n{RESULT_CUT_NOTE}")
}

/// The longest prefix of `s` that is at most `words` words and `bytes` bytes, ending on a char
/// boundary (on a word end when `words` is what stops it).
fn take_prefix(s: &str, words: usize, bytes: usize) -> &str {
    let mut end = bytes.min(s.len());
    while !s.is_char_boundary(end) {
        end -= 1;
    }
    let mut n = 0;
    let mut in_word = false;
    for (i, c) in s.char_indices() {
        if i >= end {
            break;
        }
        if c.is_whitespace() {
            in_word = false;
        } else if !in_word {
            in_word = true;
            n += 1;
            if n > words {
                end = i;
                break;
            }
        }
    }
    s[..end].trim_end()
}

/// The longest suffix of `s` that is at most `words` words and `bytes` bytes, starting on a char
/// boundary (on a word start when `words` is what stops it).
fn take_suffix(s: &str, words: usize, bytes: usize) -> &str {
    let mut start = s.len().saturating_sub(bytes);
    while !s.is_char_boundary(start) {
        start += 1;
    }
    let mut begins = vec![];
    let mut in_word = false;
    for (i, c) in s[start..].char_indices() {
        if c.is_whitespace() {
            in_word = false;
        } else if !in_word {
            in_word = true;
            begins.push(i);
        }
    }
    if begins.len() > words {
        start += begins[begins.len() - words];
    }
    s[start..].trim_start()
}

/// Where a delegated task stands (`await`'s `status`). Lives here so the turn driver (`seq-providers`) and the harness
/// (`seq-mcp`, which re-exports it) share one type.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TaskStatus {
    Running,
    Done,
    Failed,
    /// The person, or the lead with its `thread stop` tool, stopped it before it finished: not a failure.
    Stopped,
}

/// A delegated task of a lead's run that has ended while the lead's turn was being held open for it.
#[derive(Debug, Clone, PartialEq)]
pub struct Settled {
    pub task_id: String,
    pub status: TaskStatus,
    pub result: String,
    /// The child's receipt ([`child_receipt`]); `None` when its run recorded no settle summary.
    pub receipt: Option<ChildReceipt>,
}

/// How far a child's result was checked (`claimed`: its own word, nothing Sequence saw; `checked`: a check that could
/// fail passed after its last change; `unverified`: a check failed, or what ran could not fail).
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CheckLevel {
    Claimed,
    Checked,
    Unverified,
}

/// The receipt a finished child hands its lead: the check level and the run's own numbers, read from the records the
/// run already left (its settle summary, its step proofs, its spend row). Fields a run did not record stay `None`,
/// and a cost is never written as 0 when the agent stated none.
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct ChildReceipt {
    pub level: CheckLevel,
    /// Why the level is not `checked`, in words the lead can repeat ("no check ran").
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub detail: Option<String>,
    /// First to last stored message of the run.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub took_ms: Option<u64>,
    /// The run's tool steps.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub calls: Option<u64>,
    /// Its recorded input and output tokens (`thread_spend`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tokens: Option<u64>,
    /// Its recorded cost, when the agent's stream stated one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cost_micro_usd: Option<u64>,
}

impl ChildReceipt {
    /// The level as the lead reads it: "checked", or the word with its reason ("claimed: no check ran").
    pub fn level_words(&self) -> String {
        let level = match self.level {
            CheckLevel::Claimed => "claimed",
            CheckLevel::Checked => "checked",
            CheckLevel::Unverified => "unverified",
        };
        match &self.detail {
            Some(d) => format!("{level}: {d}"),
            None => level.into(),
        }
    }
    /// The run's numbers as one clause ("4m 12s, 31 calls, 212k tokens"); `None` when none were recorded.
    pub fn meta(&self) -> Option<String> {
        let parts: Vec<String> = [
            self.took_ms.map(took),
            self.calls.map(|c| format!("{c} calls")),
            self.tokens.map(|t| format!("{} tokens", compact_count(t))),
            self.cost_micro_usd.map(compact_cost),
        ]
        .into_iter()
        .flatten()
        .collect();
        (!parts.is_empty()).then(|| parts.join(", "))
    }
}

fn took(ms: u64) -> String {
    let s = ms / 1000;
    match (s / 3600, s % 3600 / 60, s % 60) {
        (0, 0, s) => format!("{s}s"),
        (0, m, s) => format!("{m}m {s:02}s"),
        (h, m, _) => format!("{h}h {m}m"),
    }
}

fn compact_count(n: u64) -> String {
    if n >= 1_000_000 {
        format!("{:.1}M", n as f64 / 1e6)
    } else if n >= 10_000 {
        format!("{}k", (n + 500) / 1_000)
    } else if n >= 1_000 {
        format!("{:.1}k", n as f64 / 1e3)
    } else {
        n.to_string()
    }
}

fn compact_cost(micro: u64) -> String {
    let usd = micro as f64 / 1e6;
    format!("${usd:.p$}", p = if usd >= 0.01 { 2 } else { 4 })
}

/// The child's receipt for a lead (and the `report` marker): `None` when its thread recorded no settle summary (an
/// older thread, or a run settled nowhere), which then reads exactly as it did before receipts.
pub fn child_receipt(store: &crate::Store, child: i64) -> Option<ChildReceipt> {
    store
        .latest_settle_summary(child)
        .ok()
        .flatten()
        .map(|saved| receipt(store, child, &saved))
}

/// Level and numbers from one persisted summary and the run it names. The run's own commands come from
/// [`crate::settle::run_commands`] (`term` step, a `target`, an uncut proof row): a command is a check Sequence saw
/// ([`crate::proof::is_check`]), and a check that cannot fail ([`crate::proof::vacuous`]) counts as no check.
fn receipt(
    store: &crate::Store,
    child: i64,
    saved: &crate::settle::PersistedSettleSummary,
) -> ChildReceipt {
    use crate::settle::{CheckStatus, ClaimVerdict, SettleVerdict};
    let s = &saved.summary;
    let snap = store.run_proof_snapshot(&saved.run_id, child).ok();
    let commands = snap
        .as_ref()
        .map(crate::settle::run_commands)
        .unwrap_or_default();
    let real = |r: &crate::proof::Run| {
        crate::proof::is_check(&r.command) && crate::proof::vacuous(&r.command).is_none()
    };
    let evidenced =
        |c: &crate::settle::ClaimEvidence| c.evidence_ids.iter().any(|id| !id.trim().is_empty());
    let gate_ran = s
        .checks
        .iter()
        .any(|c| !matches!(c.status, CheckStatus::CouldNotStart | CheckStatus::NotRun));
    // "A check ran" in the run's own terms: a real check command or a check attempt that could not fail, a settle
    // gate that ran, or a claim the run's commands backed (their ids are its evidence).
    let ran = commands
        .iter()
        .any(|r| crate::proof::is_check(&r.command) || crate::proof::vacuous(&r.command).is_some())
        || gate_ran
        || s.claims.iter().any(&evidenced);
    let passed = s
        .claims
        .iter()
        .any(|c| c.verdict == ClaimVerdict::Verified && evidenced(c))
        || commands.iter().any(|r| real(r) && r.exit_code == Some(0))
        || s.checks.iter().any(|c| {
            c.status == CheckStatus::Passed
                && c.evidence_id
                    .as_deref()
                    .is_some_and(|id| !id.trim().is_empty())
        });
    let failed = s.verdict == SettleVerdict::Failed
        || commands
            .iter()
            .any(|r| real(r) && r.exit_code.is_some_and(|e| e != 0));
    let completion_ok = s.completion.as_ref().is_none_or(|c| c.verified);
    let could_fail = commands.iter().any(&real) || gate_ran;
    let (level, detail) = if completion_ok && (s.verdict == SettleVerdict::Verified || passed) {
        (CheckLevel::Checked, None)
    } else if failed {
        (CheckLevel::Unverified, Some("a check failed".into()))
    } else if !ran {
        (CheckLevel::Claimed, Some("no check ran".into()))
    } else {
        (
            CheckLevel::Unverified,
            (!could_fail).then(|| "the check could not fail".into()),
        )
    };
    let calls = snap
        .as_ref()
        .map(|snap| snap.messages.iter().filter(|m| m.kind == "step").count() as u64)
        .filter(|n| *n > 0);
    let took_ms = snap.as_ref().and_then(|snap| {
        let lo = snap.messages.iter().map(|m| m.created_at).min()?;
        let hi = snap.messages.iter().map(|m| m.created_at).max()?;
        (hi > lo).then(|| (hi - lo) as u64)
    });
    let spend = store.thread_spend(child).ok().flatten();
    ChildReceipt {
        level,
        detail,
        took_ms,
        calls,
        tokens: spend
            .as_ref()
            .map(|s| (s.input_tokens + s.output_tokens).max(0) as u64)
            .filter(|t| *t > 0),
        cost_micro_usd: spend
            .and_then(|s| s.cost_micro_usd)
            .and_then(|c| u64::try_from(c).ok()),
    }
}

/// The prompt that continues a lead's turn once its open delegated tasks have settled: one short line, then one line per
/// task with its status, the level its receipt states when it has one and its result as [`concise_result`] cuts it
/// (line breaks folded). Empty when nothing settled.
pub fn continuation(done: &[Settled]) -> String {
    if done.is_empty() {
        return String::new();
    }
    let mut p = String::from("The tasks you delegated have ended:");
    for t in done {
        let mut status = match t.status {
            TaskStatus::Running => "running".to_string(),
            TaskStatus::Done => "done".to_string(),
            TaskStatus::Failed => "failed".to_string(),
            TaskStatus::Stopped => "stopped".to_string(),
        };
        if let Some(r) = &t.receipt {
            status.push_str(", ");
            status.push_str(&r.level_words());
            if let Some(meta) = r.meta() {
                status.push_str(", ");
                status.push_str(&meta);
            }
        }
        let result = concise_result(&t.result)
            .split_whitespace()
            .collect::<Vec<_>>()
            .join(" ");
        p.push_str(&format!("\n- {} ({status})", t.task_id));
        if !result.is_empty() {
            p.push_str(": ");
            p.push_str(&result);
        }
    }
    p
}

/// The prompt that continues a lead's turn when its delegated tasks are still running after `waited`: it may look at them,
/// message them or stop them, and finish without them if it can.
pub fn still_running(waited: std::time::Duration) -> String {
    format!(
        "The tasks you delegated are still running after {} minutes and have not reported. Check on them (await, thread read), \
         message them or stop them, then carry on. If you finish without them, say which are still open.",
        (waited.as_secs() / 60).max(1)
    )
}

/// The prompt that sends a run back once when it edited files after its last test or build run (the completion gate,
/// [`crate::proof::Completion`]).
pub const CHECK_GATE: &str = "You edited files after your last test or build run. Run the project's own tests or build now and fix what fails, then finish. If the project has none, say so.";

/// At most this many pages ride along in one report (a page is at most 50 blocks, `artifacts::PAGE_MAX_BLOCKS`).
pub const REPORT_MAX_PAGES: usize = 16;

/// Hand a finished delegated thread's result to its parent: the newest version of each artifact of `child` is copied into
/// `parent` (so the parent's Library and pane list it, after a restart too; the same content is the same version), its page
/// cards are collected, and one `report` message is stored in `parent`. Returns what was stored.
pub fn report_to_parent(
    store: &crate::Store,
    child: i64,
    parent: i64,
    agent: &str,
    title: &str,
    text: &str,
    model: Option<&str>,
) -> crate::store::Result<Report> {
    report_to_parent_with_settlement_error(store, child, parent, agent, title, text, model, None)
}

#[allow(clippy::too_many_arguments)]
pub fn report_to_parent_with_settlement_error(
    store: &crate::Store,
    child: i64,
    parent: i64,
    agent: &str,
    title: &str,
    text: &str,
    model: Option<&str>,
    settlement_error: Option<&str>,
) -> crate::store::Result<Report> {
    let mut newest: Vec<crate::artifacts::Artifact> = vec![];
    for a in store.artifacts(child)? {
        match newest.iter_mut().find(|x| x.key == a.key) {
            Some(x) => *x = a,
            None => newest.push(a),
        }
    }
    let mut artifacts = vec![];
    for a in newest {
        let row = store.add_artifact(
            parent,
            &a.key,
            &a.title,
            &a.path,
            &a.kind,
            &a.language,
            &a.content,
        )?;
        artifacts.push(ReportArtifact {
            key: row.key,
            title: row.title,
            language: row.language,
            version: row.version,
        });
    }
    let mut pages: Vec<serde_json::Value> = store
        .messages(child, 0, 4000)?
        .into_iter()
        .filter(|m| m.kind == "widget")
        .filter_map(|m| crate::json_from_str::<serde_json::Value>(&m.body).ok())
        .filter(|v| v["kind"] == "page" && v["data"].is_object())
        .map(|v| v["data"].clone())
        .collect();
    if pages.len() > REPORT_MAX_PAGES {
        pages.drain(..pages.len() - REPORT_MAX_PAGES);
    }
    // A failed write for this run must not make an older run's Verified result look current in
    // the parent report. Preserve the explicit error and omit any stale durable summary.
    let (settlement, saved_error) = if settlement_error.is_some() {
        (None, None)
    } else {
        match store.latest_settle_summary(child) {
            Ok(Some(saved)) => (Some(saved), None),
            Ok(None) => (None, None),
            Err(error) => (None, Some(error)),
        }
    };
    let receipt = settlement
        .as_ref()
        .map(|saved| receipt(store, child, saved));
    let report = Report {
        kind: "report".into(),
        thread_id: child,
        agent: agent.into(),
        title: title.into(),
        text: concise_result(text),
        model: model.map(String::from),
        pilot: store
            .thread_teammate(child)
            .map(|t| serde_json::json!({"id": t.id, "name": t.name})),
        artifacts,
        pages,
        settlement,
        receipt,
        settlement_error: settlement_error.map(str::to_string).or(saved_error),
    };
    let body = crate::json_to_string(&report).unwrap_or_default();
    store.add_message(parent, "agent", "report", &body)?;
    Ok(report)
}

/// The `report` `lead` got when its side thread `child` last ended, read back for an `await` this process did not start
/// (the app closed and started again since). `None` when the child's newest turn ended without one (the app closed
/// under it, a linked computer's result was never confirmed) or has not ended: a report older than its newest exit is
/// an earlier turn's.
pub fn stored_report(store: &crate::Store, lead: i64, child: i64) -> Option<Report> {
    let exit: i64 = store
        .conn
        .query_row(
            "SELECT COALESCE(MAX(id),0) FROM messages WHERE thread_id=?1 AND kind='exit'",
            [child],
            |r| r.get(0),
        )
        .ok()?;
    let mut rows = store
        .conn
        .prepare("SELECT body FROM messages WHERE thread_id=?1 AND kind='report' AND id>?2 ORDER BY id DESC")
        .ok()?;
    let bodies: Vec<String> = rows
        .query_map(rusqlite::params![lead, exit], |r| r.get::<_, String>(0))
        .ok()?
        .flatten()
        .collect();
    bodies
        .iter()
        .filter_map(|body| crate::json_from_str::<Report>(body).ok())
        .find(|r| r.thread_id == child)
}

/// Why a thread's newest turn failed, as it stored it (its newest `error` row).
pub fn last_error(store: &crate::Store, thread: i64) -> Option<String> {
    let body: String = store
        .conn
        .query_row(
            "SELECT body FROM messages WHERE thread_id=?1 AND kind='error' ORDER BY id DESC LIMIT 1",
            [thread],
            |r| r.get(0),
        )
        .ok()?;
    match crate::json_from_str::<crate::event::AgentEvent>(&body).ok()? {
        crate::event::AgentEvent::Error { message } => Some(message),
        _ => None,
    }
}

#[cfg(test)]
mod report_tests {
    use super::*;

    /// Agent to agent communication: a Pilot that
    /// asked another Pilot gets that Pilot's report back in its thread, saying who did the work; a plain sub-thread's
    /// report names no Pilot.
    #[test]
    fn a_report_from_another_pilot_names_that_pilot() {
        let s = crate::Store::memory_db().unwrap();
        let lead = s.create_thread("Plan the launch", "claude", None).unwrap();
        let t: crate::teammates::Teammate = serde_json::from_value(
            serde_json::json!({"id": "ada", "name": "Ada", "agent": "codex"}),
        )
        .unwrap();
        s.put_teammate(&t).unwrap();
        let asked = s
            .create_thread("Check the pricing page", "codex", Some(lead))
            .unwrap();
        s.add_message(asked, "agent", "teammate", &crate::teammates::marker(&t))
            .unwrap();
        let plain = s
            .create_thread("Count the docs", "claude", Some(lead))
            .unwrap();
        report_to_parent(
            &s,
            asked,
            lead,
            "codex",
            "Check the pricing page",
            "Two prices differ.",
            None,
        )
        .unwrap();
        report_to_parent(
            &s,
            plain,
            lead,
            "claude",
            "Count the docs",
            "Nine docs.",
            None,
        )
        .unwrap();
        let reports: Vec<serde_json::Value> = s
            .messages(lead, 0, 100)
            .unwrap()
            .into_iter()
            .filter(|m| m.kind == "report")
            .map(|m| serde_json::from_str(&m.body).unwrap())
            .collect();
        assert_eq!(
            reports[0]["pilot"],
            serde_json::json!({"id": "ada", "name": "Ada"})
        );
        assert_eq!(reports[0]["text"], "Two prices differ.");
        assert!(reports[1].get("pilot").is_none(), "{}", reports[1]);
    }

    #[test]
    fn a_finished_side_thread_hands_its_pages_and_documents_to_its_parent() {
        let s = crate::Store::memory_db().unwrap();
        let lead = s.create_thread("Landing page", "claude", None).unwrap();
        let kid = s
            .create_thread("Draft the copy", "claude", Some(lead))
            .unwrap();
        s.add_artifact(kid, "landing", "Landing", "", "html", "html", "<h1>v1</h1>")
            .unwrap();
        s.add_artifact(kid, "landing", "Landing", "", "html", "html", "<h1>v2</h1>")
            .unwrap();
        s.add_artifact(kid, "notes", "Notes", "", "markdown", "markdown", "# n")
            .unwrap();
        let page = serde_json::json!({"type": "widget", "kind": "page", "data": {"title": "Weekly", "blocks": []}});
        s.add_message(kid, "agent", "widget", &page.to_string())
            .unwrap();
        let card = serde_json::json!({"type": "widget", "kind": "stats", "data": {"items": []}});
        s.add_message(kid, "agent", "widget", &card.to_string())
            .unwrap();
        let settlement = crate::settle::SettleSummary::build(
            crate::settle::RunStatus::Finished,
            vec![crate::settle::CheckEvidence {
                id: "gate-1".into(),
                name: "Typecheck".into(),
                status: crate::settle::CheckStatus::Passed,
                exit_code: Some(0),
                evidence_id: Some("gate-run:1".into()),
                detail: None,
            }],
            vec![],
            vec![],
        );
        let saved = s
            .record_settle_summary(kid, "run-kid-1", &settlement)
            .unwrap();
        // Negative control: before the report, the lead's Library is empty (it was, wave 6).
        assert!(s.artifacts(lead).unwrap().is_empty());
        let r = report_to_parent(
            &s,
            kid,
            lead,
            "claude",
            "Draft the copy",
            "Done.",
            Some("Haiku 5.5"),
        )
        .unwrap();
        assert_eq!(r.settlement, Some(saved));
        let got: Vec<(&str, i64)> = r
            .artifacts
            .iter()
            .map(|a| (a.key.as_str(), a.version))
            .collect();
        assert_eq!(
            got,
            [("landing", 1), ("notes", 1)],
            "the newest version of each, once"
        );
        let lead_arts = s.artifacts(lead).unwrap();
        assert_eq!(lead_arts.len(), 2);
        assert_eq!(lead_arts[0].content, "<h1>v2</h1>");
        assert_eq!(
            r.pages,
            [serde_json::json!({"title": "Weekly", "blocks": []})],
            "pages only, not other cards"
        );
        let stored = s.messages(lead, 0, 10).unwrap();
        assert_eq!(stored.last().unwrap().kind, "report");
        let back: Report = crate::json_from_str(&stored.last().unwrap().body).unwrap();
        assert_eq!(back, r);
        assert!(
            s.text_messages(lead, 10).unwrap().is_empty(),
            "no prompt carries the report"
        );
        // The same result again copies nothing new.
        report_to_parent(&s, kid, lead, "claude", "Draft the copy", "Done.", None).unwrap();
        assert_eq!(s.artifacts(lead).unwrap().len(), 2);
    }

    /// Wave 61 (wave 13 item 15): a sub-agent that writes its whole transcript hands the lead one short result.
    #[test]
    fn a_long_result_is_cut_to_the_cap_before_the_lead_reads_it() {
        let words = |t: &str| t.split_whitespace().count();
        let long: String = (1..=600).map(|n| format!("word{n} ")).collect::<String>() + "end";
        let before = words(&long);
        assert_eq!(before, 601);
        let after = words(&concise_result(&long));
        assert!(
            // The one-word "[...]" gap marker joins the cut note since the cut keeps a head and a tail.
            after <= RESULT_MAX_WORDS + words(RESULT_CUT_NOTE) + 1,
            "{before} words before, {after} after"
        );
        assert!(concise_result(&long).starts_with("word1 word2"));
        assert!(
            // The cap now keeps the first 2/3 and the last 1/3: word150 was the head-only cut edge.
            concise_result(&long).contains("word100")
                && !concise_result(&long).contains("word101")
                && concise_result(&long).contains("word600")
        );
        // A result within the cap, and one exactly at it, is untouched (control).
        let short = "Fixed the header.
Tests pass.";
        assert_eq!(concise_result(short), short);
        let exact: String = (1..=RESULT_MAX_WORDS).map(|n| format!("w{n} ")).collect();
        assert_eq!(concise_result(&exact), exact);
        // The report in the lead's chat carries the capped text.
        let s = crate::Store::memory_db().unwrap();
        let lead = s.create_thread("Lead", "claude", None).unwrap();
        let kid = s.create_thread("Kid", "claude", Some(lead)).unwrap();
        let r = report_to_parent(&s, kid, lead, "claude", "Kid", &long, None).unwrap();
        assert_eq!(r.text, concise_result(&long));
        assert!(words(&r.text) < before / 3);
    }

    /// Lane F slice 1: the word cap counts whitespace-separated words, so a result with no spaces
    /// (minified JSON, a blob) was one "word" and came through whole; the byte ceiling caps it.
    #[test]
    fn a_result_without_spaces_is_still_capped() {
        let blob = format!("{{\"data\":\"{}\"}}", "x".repeat(100_000));
        let out = concise_result(&blob);
        assert!(
            out.len() <= RESULT_MAX_BYTES + RESULT_CUT_NOTE.len() + 2,
            "a one-word 100 KB result used to come through whole: {} bytes",
            out.len()
        );
        assert!(
            out.contains("\n[...]\n") && out.ends_with(RESULT_CUT_NOTE),
            "{out}"
        );
    }

    /// A cut result keeps its end, where reports and errors usually carry the verdict.
    #[test]
    fn the_tail_survives_the_cut() {
        let s = (1..=600).map(|n| format!("word{n} ")).collect::<String>() + "the verdict was PASS";
        let out = concise_result(&s);
        assert!(out.contains("the verdict was PASS"), "{out}");
        assert!(
            out.starts_with("word1") && out.contains("word100") && out.contains("[...]"),
            "{out}"
        );
        assert!(
            !out.contains("word101") && !out.contains("word554"),
            "the middle goes: {out}"
        );
    }

    /// Negative control: a result within both caps comes back byte for byte.
    #[test]
    fn a_short_result_is_unchanged() {
        let s = "Fixed the header.\nTests pass.";
        assert_eq!(concise_result(s), s);
        // One 4 KB word sits at the byte ceiling, not past it.
        let edge = "x".repeat(RESULT_MAX_BYTES);
        assert_eq!(concise_result(&edge), edge);
    }

    /// A byte cut lands on a char boundary: a CJK char is three bytes, a naive cut would split one.
    #[test]
    fn cjk_cut_stays_on_a_char_boundary() {
        let s = "\u{754c}".repeat(2_000);
        let out = concise_result(&s);
        let (head, rest) = out.split_once("\n[...]\n").unwrap();
        let (tail, note) = rest.split_once("\n\n").unwrap();
        assert_eq!(note, RESULT_CUT_NOTE);
        assert!(
            head.len() % 3 == 0 && tail.len() % 3 == 0,
            "head {} and tail {} bytes split a char",
            head.len(),
            tail.len()
        );
    }

    /// Turn guard (agent-loop slice 1): a lead whose turn ended with delegated tasks still open is continued with their
    /// results: one short line, then one line per task, each result capped like `await`'s, and nothing when none settled.
    #[test]
    fn a_continuation_lists_each_settled_task_on_one_capped_line() {
        let words = |t: &str| t.split_whitespace().count();
        assert_eq!(continuation(&[]), "", "nothing settled, nothing to say");
        let long: String = (1..=600).map(|n| format!("word{n}\n")).collect();
        let done = [
            Settled {
                task_id: "task-1".into(),
                status: TaskStatus::Done,
                result: "found X".into(),
                receipt: None,
            },
            Settled {
                task_id: "task-2".into(),
                status: TaskStatus::Failed,
                result: long.clone(),
                receipt: None,
            },
        ];
        let c = continuation(&done);
        let lines: Vec<&str> = c.lines().collect();
        assert_eq!(
            lines.len(),
            1 + done.len(),
            "one line, then one per task: {c}"
        );
        assert!(words(lines[0]) <= 12, "a short line, not rules: {c}");
        assert!(
            lines[1].contains("task-1")
                && lines[1].contains("done")
                && lines[1].contains("found X"),
            "{c}"
        );
        assert!(
            lines[2].contains("task-2") && lines[2].contains("failed"),
            "{c}"
        );
        assert!(
            // Head+tail cut now: first 2/3 of the words, then the marker, then the last 1/3.
            lines[2].contains("word100")
                && !lines[2].contains("word101")
                && lines[2].contains("word600"),
            "cut at the word cap: {c}"
        );
        assert!(lines[2].contains(RESULT_CUT_NOTE), "{c}");
        assert!(words(&c) < words(&long) / 3, "{} words", words(&c));
        assert!(!c.contains('\u{b7}'), "no middle dot: {c}");
    }

    /// Who stopped a side thread: the lead's `thread stop` marks it (and what it started), the person's Stop does not, and
    /// a new turn of it forgets the mark.
    #[test]
    fn a_stop_remembers_whether_the_lead_made_it() {
        let c = ChildStops::default();
        let (tx, _rx) = tokio::sync::oneshot::channel();
        assert!(c.register(2, 1, tx));
        let (tx, _rx3) = tokio::sync::oneshot::channel();
        assert!(c.register(3, 2, tx));
        let (tx, _rx4) = tokio::sync::oneshot::channel();
        assert!(c.register(4, 1, tx));
        assert_eq!(c.stop_thread_by_lead(2), 2);
        assert!(c.stopped_by_lead(2) && c.stopped_by_lead(3));
        assert_eq!(c.stop_thread(4), 1);
        assert!(!c.stopped_by_lead(4), "the person's stop");
        assert!(c.queue(2, 1));
        assert!(!c.stopped_by_lead(2), "a new turn forgets the lead's stop");
    }

    /// A side thread the person or its lead stopped reaches the lead as `stopped`, never `failed`: on `await`'s wire and
    /// in the continuation line.
    #[test]
    fn a_stopped_task_reads_stopped_to_its_lead() {
        assert_eq!(
            serde_json::to_value(TaskStatus::Stopped).unwrap(),
            serde_json::json!("stopped")
        );
        let c = continuation(&[Settled {
            task_id: "task-9".into(),
            status: TaskStatus::Stopped,
            result: "The person stopped it before it finished.".into(),
            receipt: None,
        }]);
        let line = c.lines().nth(1).unwrap();
        assert!(line.contains("task-9") && line.contains("stopped"), "{c}");
        assert!(!line.contains("failed"), "{c}");
    }

    #[test]
    fn run_ids_are_unique_across_registry_restarts_and_do_not_overwrite_settlements() {
        let first_registry = RunRegistry::default();
        let first_id = first_registry.run_id(17, "claude");
        drop(first_registry);
        let restarted_registry = RunRegistry::default();
        let second_id = restarted_registry.run_id(17, "claude");
        assert_ne!(first_id, second_id);

        let store = crate::Store::memory_db().unwrap();
        let thread = store.create_thread("run identity", "claude", None).unwrap();
        for run_id in [&first_id, &second_id] {
            let summary = crate::settle::SettleSummary::build(
                crate::settle::RunStatus::Finished,
                Vec::new(),
                Vec::new(),
                vec![run_id.clone()],
            );
            store
                .record_settle_summary(thread, run_id, &summary)
                .unwrap();
        }
        assert!(store.settle_summary(thread, &first_id).unwrap().is_some());
        assert!(store.settle_summary(thread, &second_id).unwrap().is_some());
    }

    #[test]
    fn thread_id_parser_accepts_supported_run_formats_and_rejects_malformed_ids() {
        let registry = RunRegistry::default();
        let current = registry.run_id(42, "claude");
        assert_eq!(thread_id_from_run_id(&current), Some(42));
        assert_eq!(thread_id_from_run_id("t42"), Some(42));
        assert_eq!(thread_id_from_run_id("t42-codex-3"), Some(42));
        for malformed in [
            "chat-42",
            "t0",
            "t042",
            "t-42",
            "t42-",
            "t42-codex-nope",
            "t42-codex-xyz-1-2",
            "t42-codex-0000000000000000000000000000000g-1-2",
            "t42-codex-00000000000000000000000000000000-1",
            "t42-codex-00000000000000000000000000000000-1-2-extra",
        ] {
            assert_eq!(thread_id_from_run_id(malformed), None, "{malformed}");
        }
    }

    #[test]
    fn a_settle_persistence_error_does_not_forward_an_older_verified_summary() {
        let s = crate::Store::memory_db().unwrap();
        let lead = s.create_thread("Lead", "claude", None).unwrap();
        let kid = s.create_thread("Child", "claude", Some(lead)).unwrap();
        let previous = crate::settle::SettleSummary::build(
            crate::settle::RunStatus::Finished,
            vec![crate::settle::CheckEvidence {
                id: "gate-1".into(),
                name: "Typecheck".into(),
                status: crate::settle::CheckStatus::Passed,
                exit_code: Some(0),
                evidence_id: Some("gate:old".into()),
                detail: None,
            }],
            Vec::new(),
            Vec::new(),
        );
        s.record_settle_summary(kid, "old-run", &previous).unwrap();

        let report = report_to_parent_with_settlement_error(
            &s,
            kid,
            lead,
            "claude",
            "Child",
            "Finished, but current verification could not be saved.",
            None,
            Some("database unavailable"),
        )
        .unwrap();
        assert!(report.settlement.is_none());
        assert_eq!(
            report.settlement_error.as_deref(),
            Some("database unavailable")
        );
    }

    /// Ticket 585 (`a_claim_is_not_a_check` in docs/design/subagent-performance.md): the lead is told how far a
    /// child's result was checked. A fake child that claims a pass with no check reads `claimed: no check ran`; one
    /// whose check failed before its change and passed after reads `checked`; a run that ran only a check that could
    /// not fail reads `unverified`; a child with no receipt reads exactly as before.
    #[test]
    fn a_claim_is_not_a_check() {
        use crate::event::{AgentEvent, StepKind, StepStatus};
        let s = crate::Store::memory_db().unwrap();
        let lead = s.create_thread("Lead", "claude", None).unwrap();
        let step = |kind: StepKind, target: &str, exit_code: Option<i32>| AgentEvent::Step {
            kind,
            label: target.into(),
            target: target.into(),
            status: StepStatus::Done,
            id: None,
            detail: None,
            added: None,
            removed: None,
            patch: None,
            exit_code,
            output_hash: None,
            duration_ms: Some(12),
            place: None,
            output: None,
            output_bytes: None,
            tool: None,
            result: None,
        };
        let text = |t: &str| AgentEvent::Text {
            delta: t.into(),
            phase: None,
        };
        // A fake child's run, persisted the way the live pump persists events, then settled the way
        // `settlement::finish` does (no opted-in gates here, so `checks` is empty).
        let run = |kid: i64, run_id: &str, events: Vec<AgentEvent>| {
            for ev in events {
                if let Some(msg) = s
                    .record_run_event_id(run_id, kid, "codex", "2026-11-10", &ev)
                    .unwrap()
                {
                    if let Some(rec) =
                        crate::proofdb::StepRecord::of(kid, msg, "codex", "", &ev, |o| {
                            o.to_string()
                        })
                    {
                        s.add_step_proof(&rec).unwrap();
                    }
                }
            }
            let snap = s.run_proof_snapshot(run_id, kid).unwrap();
            let (claims, out, docs, missing) = crate::settle::run_evidence_from_snapshot(
                &snap,
                crate::settle::RunStatus::Finished,
            );
            let summary = crate::settle::SettleSummary::build(
                crate::settle::RunStatus::Finished,
                vec![],
                claims,
                missing,
            )
            .with_documents(docs)
            .with_run_output(out);
            s.record_settle_summary(kid, run_id, &summary).unwrap();
        };
        let line_for = |kid: i64| {
            continuation(&[Settled {
                task_id: "t-1".into(),
                status: TaskStatus::Done,
                result: "All tests pass.".into(),
                receipt: child_receipt(&s, kid),
            }])
            .lines()
            .nth(1)
            .unwrap()
            .to_string()
        };

        // A claim with no check: the child said it, nothing ran that could fail.
        let kid = s.create_thread("Kid", "claude", Some(lead)).unwrap();
        run(kid, "run-claimed", vec![text("All tests pass.")]);
        assert!(
            line_for(kid).contains("(done, claimed: no check ran)"),
            "{}",
            line_for(kid)
        );

        // A real failing-then-passing check: it exited 1 before the edit and 0 after it, so it can fail.
        let kid2 = s.create_thread("Kid2", "claude", Some(lead)).unwrap();
        run(
            kid2,
            "run-checked",
            vec![
                step(StepKind::Term, "cargo test", Some(1)),
                step(StepKind::Edit, "src/a.rs", None),
                step(StepKind::Term, "cargo test", Some(0)),
                text("All tests pass."),
            ],
        );
        let checked = line_for(kid2);
        assert!(checked.contains("(done, checked"), "{checked}");

        // A check that could not fail: `true` ran, so nothing was verified.
        let kid3 = s.create_thread("Kid3", "claude", Some(lead)).unwrap();
        run(
            kid3,
            "run-vacuous",
            vec![
                step(StepKind::Term, "true", Some(0)),
                text("All tests pass."),
            ],
        );
        assert!(
            line_for(kid3).contains("(done, unverified: the check could not fail"),
            "{}",
            line_for(kid3)
        );

        // The receipt rides the report marker too, with the run's numbers.
        s.add_thread_spend(kid2, 210_000, 2_000, Some(40_000))
            .unwrap();
        let report =
            report_to_parent(&s, kid2, lead, "claude", "Kid2", "All tests pass.", None).unwrap();
        let receipt = report
            .receipt
            .expect("the report carries the child's receipt");
        assert_eq!(receipt.level, CheckLevel::Checked);
        assert_eq!(receipt.calls, Some(3));
        let meta = receipt.meta().unwrap();
        assert!(
            meta.contains("3 calls") && meta.contains("212k tokens"),
            "{meta}"
        );
        let stored: Report =
            crate::json_from_str(&s.messages(lead, 0, 10).unwrap().last().unwrap().body).unwrap();
        assert_eq!(
            stored.receipt.as_ref().map(|r| &r.level),
            Some(&CheckLevel::Checked)
        );
        // A report marker written before receipts still parses (control).
        let old = r#"{"type":"report","thread_id":1,"agent":"a","title":"t","text":"x","artifacts":[],"pages":[]}"#;
        assert!(crate::json_from_str::<Report>(old)
            .unwrap()
            .receipt
            .is_none());

        // A child with no receipt (an older thread) reads exactly as today.
        let kid4 = s.create_thread("Kid4", "claude", Some(lead)).unwrap();
        assert_eq!(line_for(kid4), "- t-1 (done): All tests pass.");
    }
}
