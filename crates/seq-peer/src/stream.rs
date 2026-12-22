//! Streaming one agent run's events to remote members.
//!
//! - **Batching.** Events coalesce (adjacent text deltas join, a running step's update replaces it) and are cut
//!   into a batch a window ([`StreamConfig::window_ms`], 50 ms) after the last batch, when the batch reaches its size
//!   or event cap, or at once for an event a reader should not wait for (a finished step, an approval, the end). An
//!   event that comes a window or more after the last batch goes at once: a source that holds its own text for a
//!   window is not held a second time.
//! - **Backpressure.** Each receiver has a [`Flow`]: at most `in_flight` unacknowledged batches. A slow receiver
//!   never slows the run: batches keep being cut into a bounded log, and a receiver that falls behind the log gets
//!   one [`StreamSnapshot`] (the run so far, folded) instead of the batches it missed. With a single consumer (a
//!   member streaming its own agent to the host) nothing unacknowledged is evicted: new events coalesce in the
//!   pending batch until the consumer catches up, so memory stays bounded by the text itself.
//! - **Resume.** Batches are numbered per run. A [`StreamReceiver`] applies them in order exactly once, buffers early
//!   ones, and answers with a [`StreamCursor`] (`upto`, and `resend` when it saw a gap). The sender goes back to the
//!   cursor after a resend request, a reconnect, or [`RESEND_MS`] of silence (go-back-N).
use sequence_core::{AgentEvent, StepStatus, TextPhase};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, VecDeque};
use std::sync::OnceLock;

/// The host driver's authoritative terminal result, carried separately from process Exit codes.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PeerOutcomeKind {
    Finished,
    Failed,
    Limited,
    Stopped,
    #[serde(other)]
    Unknown,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PeerOutcome {
    pub kind: PeerOutcomeKind,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
}

fn bounded_outcome(mut outcome: PeerOutcome) -> PeerOutcome {
    if let Some(reason) = outcome.reason.take() {
        outcome.reason = Some(visible_peer_text_string(reason.chars().take(512).collect()));
    }
    outcome
}

/// A batch of one run's events, numbered 1, 2, 3, ... per run.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct StreamBatch {
    pub run: String,
    /// The agent member whose run it is.
    pub agent: String,
    pub seq: u64,
    pub events: Vec<AgentEvent>,
    /// The run ended with this batch.
    #[serde(default)]
    pub last: bool,
    /// Authoritative host-driver result on the terminal batch. Missing in older peers, which receivers must treat
    /// as unverified rather than infer success from `Exit(0)`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub outcome: Option<PeerOutcome>,
    /// The runner's stream refused events mid-run, set on the terminal batch only; absent or false means clean.
    /// Older peers ignore it, which fails closed to not knowing about the gap.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub stream_broke: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct StreamCursor {
    pub run: String,
    /// Every batch up to this one arrived.
    pub upto: u64,
    /// Send what follows `upto` again (a gap, or a reconnect).
    #[serde(default)]
    pub resend: bool,
}

/// The run so far, folded: what a receiver that missed evicted batches starts from.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct StreamSnapshot {
    pub run: String,
    pub agent: String,
    /// The batch this snapshot is equal to.
    pub upto: u64,
    pub events: Vec<AgentEvent>,
    #[serde(default)]
    pub last: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub outcome: Option<PeerOutcome>,
    /// The runner's stream refused events mid-run, set on the terminal snapshot only; absent means clean.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub stream_broke: bool,
}

/// A restarted runner starts beyond any batch from the interrupted process.
pub(crate) const RESUMED_SEQ: u64 = 1 << 32;
/// Silence after which a sender goes back to the last acknowledged batch.
pub const RESEND_MS: i64 = 400;
/// Largest text piece in one event; longer deltas are split.
pub const MAX_TEXT_PIECE: usize = 32 * 1024;
/// Largest other event streamed; bigger ones become a note (the durable message or a blob carries them).
pub const MAX_EVENT_BYTES: usize = 128 * 1024;
/// Early batches a receiver keeps while it waits for a gap to fill.
pub const EARLY_MAX: usize = 256;
/// Minimum missed batches before [`Flow::want`] may switch to a compact folded snapshot while batches are still kept.
const SNAPSHOT_MIN_BATCHES: u64 = 16;
/// Largest folded snapshot [`Flow::want`] sends automatically (safely under `MAX_AUTHORED_BYTES` and `ITEM_MAX`).
const MAX_AUTO_SNAPSHOT_BYTES: usize = 192 * 1024;
/// JSON escapes a byte to at most six (`\u0001`): a fold this small always serializes under
/// [`MAX_AUTO_SNAPSHOT_BYTES`]; a bigger one is measured.
const SURE_FIT_BYTES: usize = MAX_AUTO_SNAPSHOT_BYTES / 6;
/// Conservative per-batch framing cost when comparing replaying kept batches against one folded snapshot.
const PER_BATCH_OVERHEAD: usize = 160;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct StreamConfig {
    pub window_ms: i64,
    pub max_bytes: usize,
    pub max_events: usize,
    /// Unacknowledged batches per receiver.
    pub in_flight: u64,
    /// Batches kept for resends.
    pub keep: usize,
    /// The folded run kept for snapshots; beyond this the oldest events are cut (with a note).
    pub fold_max: usize,
}

impl Default for StreamConfig {
    fn default() -> StreamConfig {
        StreamConfig {
            window_ms: 50,
            max_bytes: 16 * 1024,
            max_events: 64,
            in_flight: 8,
            keep: 512,
            fold_max: 2 * 1024 * 1024,
        }
    }
}

/// Approximate wire size of an event.
pub fn size(e: &AgentEvent) -> usize {
    match e {
        AgentEvent::Text { delta, .. } => delta.len() + 24,
        AgentEvent::Thinking { text } => text.len() + 28,
        other => crate::json_to_vec(other).map_or(64, |v| v.len()),
    }
}

/// Events a reader should see without waiting for the window.
pub fn is_boundary(e: &AgentEvent) -> bool {
    !matches!(
        e,
        AgentEvent::Text { .. }
            | AgentEvent::Thinking { .. }
            | AgentEvent::Raw { .. }
            | AgentEvent::Usage { .. }
            | AgentEvent::Step {
                status: StepStatus::Running,
                ..
            }
    )
}

fn split_text(s: &str) -> Vec<String> {
    let mut out = vec![];
    let mut rest = s;
    while rest.len() > MAX_TEXT_PIECE {
        let mut cut = MAX_TEXT_PIECE;
        while !rest.is_char_boundary(cut) {
            cut -= 1;
        }
        out.push(rest[..cut].to_string());
        rest = &rest[cut..];
    }
    out.push(rest.to_string());
    out
}

/// Make an event fit a batch: long text is split, other oversized events become a note.
pub fn fit(e: AgentEvent) -> Vec<AgentEvent> {
    match e {
        // A computer of an older version could not read it, nor the batch it is in.
        AgentEvent::Output { .. } => Vec::new(),
        AgentEvent::Text { delta, phase } if delta.len() > MAX_TEXT_PIECE => split_text(&delta)
            .into_iter()
            .map(|delta| AgentEvent::Text { delta, phase })
            .collect(),
        AgentEvent::Thinking { text } if text.len() > MAX_TEXT_PIECE => split_text(&text)
            .into_iter()
            .map(|text| AgentEvent::Thinking { text })
            .collect(),
        other if size(&other) > MAX_EVENT_BYTES => vec![AgentEvent::Raw {
            line: format!(
                "[an event of {} KB was too large to stream]",
                size(&other) / 1024
            ),
        }],
        other => vec![other],
    }
}

/// Whether text `e` joins text `last`: unless the two declare different phases (narration, then the answer).
fn joins(last: Option<&AgentEvent>, e: &AgentEvent) -> bool {
    match (last, e) {
        (
            Some(AgentEvent::Text { phase: a, delta: x }),
            AgentEvent::Text { phase: b, delta: y },
        ) => {
            !(x.is_empty() && a.is_some() || y.is_empty() && b.is_some())
                && TextPhase::continues(*a, *b)
        }
        _ => false,
    }
}

/// Fold `e` into `acc`: adjacent text and thinking join (text of two declared phases stays two), a step update
/// replaces the running step with the same id, a plan replaces an adjacent plan. Depends only on the last element, so
/// folding batch by batch gives the same result as folding event by event.
pub fn coalesce(acc: &mut Vec<AgentEvent>, e: AgentEvent) {
    enum How {
        Append,
        Replace,
        Push,
    }
    let how = match (acc.last(), &e) {
        (Some(AgentEvent::Text { .. }), AgentEvent::Text { .. }) if joins(acc.last(), &e) => {
            How::Append
        }
        (Some(AgentEvent::Thinking { .. }), AgentEvent::Thinking { .. }) => How::Append,
        (Some(AgentEvent::Plan { .. }), AgentEvent::Plan { .. }) => How::Replace,
        (
            Some(AgentEvent::Step {
                id: Some(a),
                status: StepStatus::Running,
                ..
            }),
            AgentEvent::Step { id: Some(b), .. },
        ) if a == b => How::Replace,
        _ => How::Push,
    };
    match how {
        How::Push => acc.push(e),
        How::Replace => {
            if let Some(last) = acc.last_mut() {
                *last = e;
            }
        }
        How::Append => match (acc.last_mut(), &e) {
            (
                Some(AgentEvent::Text {
                    delta: a,
                    phase: declared,
                }),
                AgentEvent::Text { delta: b, phase },
            ) => {
                a.push_str(b);
                *declared = declared.or(*phase);
            }
            (Some(AgentEvent::Thinking { text: a }), AgentEvent::Thinking { text: b }) => {
                a.push_str(b)
            }
            _ => {}
        },
    }
}

/// Fold `e` into `acc` and return the net change in [`size`] across `acc`.
fn coalesce_delta(acc: &mut Vec<AgentEvent>, e: AgentEvent) -> isize {
    let added = match (acc.last(), &e) {
        (Some(AgentEvent::Text { .. }), AgentEvent::Text { delta, .. })
            if joins(acc.last(), &e) =>
        {
            delta.len() as isize
        }
        (Some(AgentEvent::Thinking { .. }), AgentEvent::Thinking { text }) => text.len() as isize,
        (Some(old @ AgentEvent::Plan { .. }), AgentEvent::Plan { .. }) => {
            size(&e) as isize - size(old) as isize
        }
        (
            Some(
                old @ AgentEvent::Step {
                    id: Some(a),
                    status: StepStatus::Running,
                    ..
                },
            ),
            AgentEvent::Step { id: Some(b), .. },
        ) if a == b => size(&e) as isize - size(old) as isize,
        _ => size(&e) as isize,
    };
    coalesce(acc, e);
    added
}

/// The sending side of one run.
#[derive(Debug, Clone)]
pub struct Streamer {
    cfg: StreamConfig,
    run: String,
    agent: String,
    pending: Vec<AgentEvent>,
    pending_bytes: usize,
    pending_since: Option<i64>,
    /// When the last batch was cut by a push or a tick.
    cut_at: Option<i64>,
    next_seq: u64,
    log: VecDeque<StreamBatch>,
    folded: Vec<AgentEvent>,
    folded_bytes: usize,
    /// The serialized length of `folded`, measured once per fold.
    folded_json: OnceLock<usize>,
    finished: bool,
    finishing: bool,
    outcome: Option<PeerOutcome>,
    /// A push was refused before it reached this stream: the terminal batch and snapshot say so.
    broke: bool,
    /// Single consumer: the newest batch it acknowledged. Nothing after it is evicted.
    single: Option<u64>,
}

impl Streamer {
    /// Many receivers (the host to its members): a laggard gets a snapshot.
    pub fn new(run: &str, agent: &str, cfg: StreamConfig) -> Streamer {
        Streamer {
            cfg,
            run: run.into(),
            agent: agent.into(),
            pending: vec![],
            pending_bytes: 0,
            pending_since: None,
            cut_at: None,
            next_seq: 1,
            log: VecDeque::new(),
            folded: vec![],
            folded_bytes: 0,
            folded_json: OnceLock::new(),
            finished: false,
            finishing: false,
            outcome: None,
            broke: false,
            single: None,
        }
    }

    /// One receiver (a member to the host): never evicts what it has not acknowledged.
    pub fn single(run: &str, agent: &str, cfg: StreamConfig) -> Streamer {
        Streamer {
            single: Some(0),
            ..Streamer::new(run, agent, cfg)
        }
    }

    /// The stream of a run that was live when the app closed: it goes on past every batch the earlier one could have
    /// cut, so a receiver that saw any of them takes what follows as a snapshot.
    pub fn resumed(mut self) -> Streamer {
        self.next_seq = RESUMED_SEQ;
        self.single = self.single.map(|_| self.next_seq - 1);
        self
    }
    pub fn is_resumed(&self) -> bool {
        self.next_seq >= RESUMED_SEQ
    }

    pub fn run(&self) -> &str {
        &self.run
    }
    pub fn agent(&self) -> &str {
        &self.agent
    }
    pub fn config(&self) -> StreamConfig {
        self.cfg
    }
    /// The newest batch cut.
    pub fn head(&self) -> u64 {
        self.next_seq - 1
    }
    /// The oldest batch still kept.
    pub fn oldest(&self) -> u64 {
        self.log.front().map_or(self.next_seq, |b| b.seq)
    }
    pub fn kept(&self) -> usize {
        self.log.len()
    }
    pub fn pending_bytes(&self) -> usize {
        self.pending_bytes
    }
    pub fn finished(&self) -> bool {
        self.finished
    }
    /// Supply the driver's result before the terminal event is pushed and the final batch is cut.
    pub fn set_outcome(&mut self, mut outcome: PeerOutcome) {
        if let Some(reason) = outcome.reason.take() {
            outcome.reason = Some(reason.chars().take(512).collect());
        }
        self.outcome = Some(outcome);
    }
    /// Events of this run were refused before they could stream: the terminal batch and snapshot carry the mark
    /// so remote cards can name the gap instead of a silent success.
    pub fn mark_broke(&mut self) {
        self.broke = true;
    }
    /// Absolute time when a pending batch must be cut, if any.
    pub fn next_deadline(&self) -> Option<i64> {
        // A window after the last batch; what a full single consumer left pending, a window after it first waited.
        self.pending_since
            .map(|at| self.cut_at.map_or(at, |cut| cut.min(at)))
            .map(|at| at.saturating_add(self.cfg.window_ms))
    }
    /// Every cut batch folded: what a receiver that applied them all holds.
    pub fn folded(&self) -> &[AgentEvent] {
        &self.folded
    }
    pub fn batch(&self, seq: u64) -> Option<&StreamBatch> {
        let i = seq.checked_sub(self.oldest())?;
        self.log.get(i as usize)
    }

    /// Whether catching a receiver up from batch `from` is smaller and faster as one folded snapshot
    /// than replaying each kept batch individually.
    fn prefers_snapshot(&self, from: u64) -> bool {
        if self.single.is_some() || self.folded_bytes > MAX_AUTO_SNAPSHOT_BYTES {
            return false;
        }
        let behind = self.head().saturating_sub(from.saturating_sub(1));
        if behind < SNAPSHOT_MIN_BATCHES || behind <= self.cfg.in_flight {
            return false;
        }
        let Some(start) = from.checked_sub(self.oldest()) else {
            return true;
        };
        let mut replay_est = 0usize;
        let mut smaller = false;
        for b in self.log.iter().skip(start as usize) {
            let b_size: usize = b.events.iter().map(size).sum();
            replay_est = replay_est.saturating_add(b_size + PER_BATCH_OVERHEAD);
            if replay_est >= self.folded_bytes {
                smaller = true;
                break;
            }
        }
        if !smaller {
            return false;
        }
        self.folded_bytes <= SURE_FIT_BYTES || self.folded_json_len() <= MAX_AUTO_SNAPSHOT_BYTES
    }

    /// The serialized length of the fold (`usize::MAX` if it does not serialize), measured once until it changes.
    fn folded_json_len(&self) -> usize {
        *(self.folded_json)
            .get_or_init(|| crate::json_to_vec(&self.folded).map_or(usize::MAX, |b| b.len()))
    }

    pub fn snapshot(&self) -> StreamSnapshot {
        StreamSnapshot {
            run: self.run.clone(),
            agent: self.agent.clone(),
            upto: self.head(),
            events: self.folded.clone(),
            last: self.finished,
            outcome: if self.finished {
                self.outcome.clone()
            } else {
                None
            },
            stream_broke: self.finished && self.broke,
        }
    }

    pub fn push(&mut self, e: AgentEvent, now: i64) {
        if self.finished || self.finishing {
            return;
        }
        for e in fit(e) {
            let quiet = self.pending.is_empty()
                && self
                    .cut_at
                    .is_none_or(|cut| now - cut >= self.cfg.window_ms);
            let boundary = is_boundary(&e);
            self.pending_bytes += size(&e);
            self.pending_since.get_or_insert(now);
            coalesce(&mut self.pending, e);
            if quiet
                || boundary
                || self.pending_bytes >= self.cfg.max_bytes
                || self.pending.len() >= self.cfg.max_events
            {
                self.cut_now(now);
            }
        }
    }

    fn cut_now(&mut self, now: i64) {
        let head = self.head();
        self.cut(false);
        if self.head() != head {
            self.cut_at = Some(now);
        }
    }

    /// Cut the pending batch once the window has passed (call this on a timer, every few milliseconds).
    pub fn tick(&mut self, now: i64) {
        if self.finishing {
            self.cut(true);
        } else if self.next_deadline().is_some_and(|due| now >= due) {
            self.cut_now(now);
        }
    }

    /// The run ended: cut what is pending as the last batch.
    pub fn finish(&mut self) {
        if !self.finished {
            self.finishing = true;
            self.cut(true);
        }
    }

    /// The run is live before its first event: an empty opening batch, so a receiver's card can show it working.
    /// Only the first cut opens a stream — later calls do nothing.
    pub fn announce(&mut self) {
        if self.head() == 0 && !self.finished && !self.finishing {
            self.emit(vec![], false);
        }
    }

    /// Single consumer: everything up to `upto` arrived and can be forgotten.
    pub fn ack(&mut self, upto: u64) {
        if let Some(a) = self.single.as_mut() {
            *a = (*a).max(upto.min(self.next_seq - 1));
            let a = *a;
            while self.log.front().is_some_and(|b| b.seq <= a) {
                self.log.pop_front();
            }
        }
    }

    /// Cut the pending events into batches (each within the size and count caps). With a single consumer whose
    /// window is full, what does not fit waits in the pending batch.
    fn cut(&mut self, last: bool) {
        if self.finished || (self.pending.is_empty() && !last) {
            return;
        }
        let since = self.pending_since;
        let mut events: VecDeque<AgentEvent> = std::mem::take(&mut self.pending)
            .into_iter()
            .flat_map(fit)
            .collect();
        let limit = self.cfg.max_bytes.max(MAX_TEXT_PIECE + 64);
        loop {
            if let Some(acked) = self.single {
                if self.head() - acked >= self.cfg.keep as u64 {
                    break;
                }
            }
            let mut group = vec![];
            let mut bytes = 0;
            while let Some(e) = events.front() {
                let sz = size(e);
                if !group.is_empty() && (bytes + sz > limit || group.len() >= self.cfg.max_events) {
                    break;
                }
                bytes += sz;
                group.extend(events.pop_front());
            }
            let is_last = last && events.is_empty();
            if group.is_empty() && !is_last {
                break;
            }
            self.emit(group, is_last);
            if events.is_empty() {
                break;
            }
        }
        self.pending = events.into();
        self.pending_bytes = self.pending.iter().map(size).sum();
        self.pending_since = if self.pending.is_empty() { None } else { since };
    }

    fn emit(&mut self, events: Vec<AgentEvent>, last: bool) {
        let batch = StreamBatch {
            run: self.run.clone(),
            agent: self.agent.clone(),
            seq: self.next_seq,
            events: events.clone(),
            last,
            outcome: if last { self.outcome.clone() } else { None },
            stream_broke: last && self.broke,
        };
        self.next_seq += 1;
        self.folded_json = OnceLock::new();
        for e in events {
            let delta = coalesce_delta(&mut self.folded, e);
            self.folded_bytes = self.folded_bytes.saturating_add_signed(delta);
        }
        if self.folded_bytes > self.cfg.fold_max {
            self.trim_fold();
        }
        self.log.push_back(batch);
        if self.single.is_none() {
            while self.log.len() > self.cfg.keep {
                self.log.pop_front();
            }
        }
        if last {
            self.finished = true;
            self.finishing = false;
        }
    }

    fn trim_fold(&mut self) {
        let note = AgentEvent::Raw {
            line: "[earlier output of this run is not kept]".into(),
        };
        let has_note = self.folded.first() == Some(&note);
        let mut start = usize::from(has_note);
        let mut bytes: usize = self.folded.iter().map(size).sum();
        while bytes > self.cfg.fold_max / 2 && start + 1 < self.folded.len() {
            bytes -= size(&self.folded[start]);
            start += 1;
        }
        self.folded.drain(usize::from(has_note)..start);
        if !has_note {
            self.folded.insert(0, note);
        }
        self.folded_bytes = self.folded.iter().map(size).sum();
    }
}

/// What a sender owes one receiver next.
#[derive(Debug, Clone, PartialEq)]
pub enum Out {
    Batch(StreamBatch),
    Snapshot(StreamSnapshot),
}

/// Flow control toward one receiver.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Flow {
    pub acked: u64,
    pub sent: u64,
    progress_at: i64,
    resend_at: i64,
    /// The link came back and what is owed goes again: the first send arms the resend debounce.
    rewound: bool,
    /// A catch-up snapshot to this receiver could not go: it catches up by batches.
    batches_only: bool,
}

impl Flow {
    pub fn is_full(&self, s: &Streamer) -> bool {
        let acked = self.acked.min(s.head());
        let sent = self.sent.max(acked);
        sent.saturating_sub(acked) >= s.config().in_flight
    }

    /// Whether this receiver has an available batch that should be attempted now.
    pub fn needs_send(&self, s: &Streamer) -> bool {
        let acked = self.acked.min(s.head());
        let sent = self.sent.max(acked);
        sent < s.head() && sent.saturating_sub(acked) < s.config().in_flight
    }

    pub fn next_deadline(&self) -> Option<i64> {
        (self.sent > self.acked).then(|| self.progress_at.saturating_add(RESEND_MS))
    }
    /// The next thing to send, if the window allows. Goes back to `acked` after [`RESEND_MS`] without progress.
    pub fn want(&mut self, s: &Streamer, now: i64) -> Option<Out> {
        self.acked = self.acked.min(s.head());
        if self.sent < self.acked {
            self.sent = self.acked;
        }
        if self.sent > self.acked && now - self.progress_at >= RESEND_MS {
            self.sent = self.acked;
            self.progress_at = now;
        }
        if self.sent >= s.head() {
            // Nothing owed: a rewind before now has nothing to debounce.
            self.rewound = false;
            return None;
        }
        if self.sent - self.acked >= s.config().in_flight {
            return None;
        }
        let next = self.sent + 1;
        let auto = self.sent == self.acked && !self.batches_only && s.prefers_snapshot(next);
        if next < s.oldest() || auto {
            return Some(Out::Snapshot(s.snapshot()));
        }
        s.batch(next).cloned().map(Out::Batch)
    }

    /// `out` went onto the transport.
    pub fn sent(&mut self, out: &Out, now: i64) {
        if self.sent == self.acked {
            self.progress_at = now;
        }
        if self.rewound {
            self.resend_at = now;
            self.rewound = false;
        }
        self.sent = match out {
            Out::Batch(b) => b.seq,
            Out::Snapshot(s) => s.upto,
        };
    }

    /// `out` could not go at all: it would not seal, or the transport refused its size. A catch-up snapshot the kept
    /// batches can stand in for is not counted as sent, and this receiver catches up by batches from here; anything
    /// else is passed over as sent.
    pub fn refused(&mut self, out: &Out, s: &Streamer, now: i64) {
        if matches!(out, Out::Snapshot(_)) && self.sent + 1 >= s.oldest() {
            self.batches_only = true;
            return;
        }
        self.sent(out, now);
    }

    pub fn on_cursor(&mut self, c: &StreamCursor, now: i64) {
        if c.upto > self.acked {
            self.acked = c.upto;
            self.progress_at = now;
        }
        if self.sent < self.acked {
            self.sent = self.acked;
        }
        if c.resend && now - self.resend_at >= RESEND_MS / 4 {
            self.sent = self.acked;
            self.resend_at = now;
            self.rewound = false;
        }
    }

    /// The link went down and came back: what was in flight is gone.
    pub fn rewind(&mut self) {
        self.sent = self.acked;
        self.rewound = true;
    }

    /// The receiver has the whole finished run.
    pub fn done(&self, s: &Streamer) -> bool {
        s.finished() && self.acked >= s.head()
    }
}

#[derive(Debug, Clone, PartialEq)]
pub enum Accepted {
    /// These events are new, in order (the batches' events, or a snapshot's whole run).
    Applied(Vec<AgentEvent>),
    /// The whole run so far replaces what was shown.
    Reset(Vec<AgentEvent>),
    Duplicate,
    /// Kept until the gap before it fills.
    Early,
}

/// The receiving side of one run.
#[derive(Debug, Clone)]
pub struct StreamReceiver {
    pub run: String,
    pub agent: String,
    upto: u64,
    early: BTreeMap<u64, StreamBatch>,
    events: Vec<AgentEvent>,
    last: bool,
    outcome: Option<PeerOutcome>,
    broke: bool,
    applied: u64,
}

impl StreamReceiver {
    pub fn new(run: &str, agent: &str) -> StreamReceiver {
        StreamReceiver {
            run: run.into(),
            agent: agent.into(),
            upto: 0,
            early: BTreeMap::new(),
            events: vec![],
            last: false,
            outcome: None,
            broke: false,
            applied: 0,
        }
    }

    pub fn upto(&self) -> u64 {
        self.upto
    }
    pub fn finished(&self) -> bool {
        self.last
    }
    pub fn outcome(&self) -> Option<&PeerOutcome> {
        self.outcome.as_ref()
    }
    /// The terminal batch or snapshot said the runner's stream refused events mid-run.
    pub fn stream_broke(&self) -> bool {
        self.broke
    }
    /// The run as received, folded.
    pub fn events(&self) -> &[AgentEvent] {
        &self.events
    }
    /// Batches applied (each exactly once).
    pub fn applied(&self) -> u64 {
        self.applied
    }
    pub fn has_gap(&self) -> bool {
        !self.early.is_empty()
    }
    /// The joined text of the run.
    pub fn text(&self) -> String {
        self.events
            .iter()
            .filter_map(|e| match e {
                AgentEvent::Text { delta, .. } => Some(delta.as_str()),
                _ => None,
            })
            .collect()
    }

    fn apply(&mut self, b: StreamBatch, out: &mut Vec<AgentEvent>) {
        self.upto = b.seq;
        self.last |= b.last;
        if b.last {
            self.outcome = b.outcome.map(bounded_outcome);
            self.broke = b.stream_broke;
        }
        self.applied += 1;
        for e in b.events {
            let e = visible_peer_text(e);
            out.push(e.clone());
            coalesce(&mut self.events, e);
        }
    }

    pub fn accept(&mut self, b: StreamBatch) -> Accepted {
        if b.run != self.run || b.seq <= self.upto {
            return Accepted::Duplicate;
        }
        if b.seq > self.upto + 1 {
            if self.early.len() < EARLY_MAX {
                self.early.insert(b.seq, b);
            }
            return Accepted::Early;
        }
        let mut out = vec![];
        self.apply(b, &mut out);
        while let Some(next) = self.early.remove(&(self.upto + 1)) {
            self.apply(next, &mut out);
        }
        let upto = self.upto;
        self.early.retain(|s, _| *s > upto);
        Accepted::Applied(out)
    }

    pub fn accept_snapshot(&mut self, s: StreamSnapshot) -> Accepted {
        if s.run != self.run || s.upto <= self.upto {
            return Accepted::Duplicate;
        }
        self.events = s.events.into_iter().map(visible_peer_text).collect();
        self.upto = s.upto;
        self.last = s.last;
        self.outcome = if s.last {
            s.outcome.map(bounded_outcome)
        } else {
            None
        };
        self.broke = s.last && s.stream_broke;
        let upto = self.upto;
        self.early.retain(|q, _| *q > upto);
        let mut out = vec![];
        while let Some(next) = self.early.remove(&(self.upto + 1)) {
            self.apply(next, &mut out);
        }
        // The snapshot plus any early batches that followed it: the reader replaces what it showed.
        Accepted::Reset(self.events.clone())
    }

    pub fn cursor(&self) -> StreamCursor {
        StreamCursor {
            run: self.run.clone(),
            upto: self.upto,
            resend: self.has_gap(),
        }
    }
}

/// Replace invisible Unicode tag characters before streamed peer text is retained or exposed to the app.
fn visible_peer_text_string(text: String) -> String {
    text.chars()
        .map(|c| {
            if ('\u{E0000}'..='\u{E007F}').contains(&c) {
                '\u{FFFD}'
            } else {
                c
            }
        })
        .collect()
}

fn visible_peer_text(event: AgentEvent) -> AgentEvent {
    let visible = visible_peer_text_string;
    match event {
        AgentEvent::Text { delta, phase } => AgentEvent::Text {
            delta: visible(delta),
            phase,
        },
        AgentEvent::Thinking { text } => AgentEvent::Thinking {
            text: visible(text),
        },
        other => other,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn exposed_deadlines_match_batch_window_and_resend_timer() {
        let mut s = Streamer::new("r", "a", StreamConfig::default());
        assert_eq!(s.next_deadline(), None);
        // The first piece goes at once (no batch before it); the next waits a window after that batch.
        s.push(
            AgentEvent::Text {
                delta: "x".into(),
                phase: None,
            },
            100,
        );
        assert_eq!(s.next_deadline(), None);
        s.push(
            AgentEvent::Text {
                delta: "y".into(),
                phase: None,
            },
            110,
        );
        assert_eq!(s.next_deadline(), Some(150));
        s.tick(150);
        assert_eq!(s.next_deadline(), None);

        let mut flow = Flow {
            sent: 1,
            progress_at: 200,
            ..Flow::default()
        };
        assert_eq!(flow.next_deadline(), Some(200 + RESEND_MS));
        flow.acked = 1;
        assert_eq!(flow.next_deadline(), None);
    }
    use sequence_core::StepKind;

    fn text(s: &str) -> AgentEvent {
        AgentEvent::Text {
            delta: s.into(),
            phase: None,
        }
    }
    #[test]
    fn completion_marks_survive_peer_coalescing() {
        let mark = |phase| AgentEvent::Text {
            delta: String::new(),
            phase: Some(phase),
        };
        let pieces = [
            text("Checking."),
            mark(TextPhase::Commentary),
            text("Fixed."),
            mark(TextPhase::FinalAnswer),
        ];
        let mut folded = vec![];
        for piece in &pieces {
            coalesce(&mut folded, piece.clone());
        }
        assert_eq!(folded, pieces);
    }

    fn step(id: &str, status: StepStatus, detail: &str) -> AgentEvent {
        AgentEvent::Step {
            place: None,
            kind: StepKind::Term,
            label: "Ran".into(),
            target: "cargo test".into(),
            status,
            id: Some(id.into()),
            detail: Some(detail.into()),
            added: None,
            removed: None,
            patch: None,
            exit_code: None,
            output_hash: None,
            duration_ms: None,
            output: None,
            output_bytes: None,
            tool: None,
            result: None,
        }
    }

    /// A source that already holds its text for a window (Claude's reader, 50 ms) is not held a second time: an event
    /// that comes a window or more after the last batch goes at once, so a watcher on a direct link is one window
    /// behind, not two. What comes faster (a CLI's per-token deltas) still waits, until a window after that batch.
    #[test]
    fn text_after_a_quiet_window_goes_at_once_and_faster_text_waits_for_it() {
        let mut s = Streamer::new("r", "a", StreamConfig::default());
        s.push(text("a"), 0);
        assert_eq!(s.head(), 1, "the first piece goes as it comes");
        s.push(text("b"), 20);
        s.push(text("c"), 30);
        assert_eq!(s.head(), 1, "faster pieces wait");
        assert_eq!(s.next_deadline(), Some(50), "a window after the last batch");
        s.tick(49);
        assert_eq!(s.head(), 1);
        s.tick(50);
        assert_eq!(s.head(), 2);
        assert_eq!(s.batch(2).unwrap().events, vec![text("bc")]);
        // A source's own window: its next flush, a window later, goes as it comes, and one a moment early waits only for
        // the rest of the window.
        s.push(text("d"), 100);
        assert_eq!(s.head(), 3);
        s.push(text("e"), 149);
        assert_eq!(s.head(), 3);
        assert_eq!(s.next_deadline(), Some(150));
    }

    #[test]
    fn text_joins_and_a_step_update_replaces_its_running_step() {
        let mut acc = vec![];
        coalesce(&mut acc, text("Hel"));
        coalesce(&mut acc, text("lo"));
        coalesce(&mut acc, step("t1", StepStatus::Running, "line 1"));
        coalesce(&mut acc, step("t1", StepStatus::Running, "line 2"));
        coalesce(&mut acc, step("t2", StepStatus::Running, "other"));
        coalesce(&mut acc, step("t2", StepStatus::Done, ""));
        coalesce(&mut acc, text("!"));
        assert_eq!(
            acc,
            vec![
                text("Hello"),
                step("t1", StepStatus::Running, "line 2"),
                step("t2", StepStatus::Done, ""),
                text("!")
            ]
        );
        // A finished step is never replaced.
        let mut acc = vec![step("t1", StepStatus::Done, "")];
        coalesce(&mut acc, step("t1", StepStatus::Running, "again"));
        assert_eq!(acc.len(), 2);
    }

    #[test]
    fn folding_batch_by_batch_equals_folding_event_by_event() {
        let evs = vec![
            text("a"),
            text("b"),
            step("s", StepStatus::Running, "1"),
            step("s", StepStatus::Running, "2"),
            step("s", StepStatus::Done, ""),
            text("c"),
            text("d"),
        ];
        let mut one = vec![];
        for e in evs.clone() {
            coalesce(&mut one, e);
        }
        for split in 0..evs.len() {
            let (a, b) = evs.split_at(split);
            let fold = |xs: &[AgentEvent]| {
                let mut v = vec![];
                for e in xs.iter().cloned() {
                    coalesce(&mut v, e);
                }
                v
            };
            let mut two = fold(a);
            for e in fold(b) {
                coalesce(&mut two, e);
            }
            assert_eq!(two, one, "split at {split}");
        }
    }

    #[test]
    fn the_window_cuts_quiet_text_and_boundaries_cut_at_once() {
        let mut s = Streamer::new("r", "claude", StreamConfig::default());
        // The opening piece goes at once (no batch before it); what follows within the window waits for it.
        s.push(text("go"), 0);
        assert_eq!(s.head(), 1);
        s.push(text("a"), 10);
        s.push(text("b"), 20);
        s.tick(49);
        assert_eq!(s.head(), 1, "still inside the 50 ms window");
        s.tick(50);
        assert_eq!(s.head(), 2);
        assert_eq!(s.batch(2).unwrap().events, vec![text("ab")]);
        s.push(text("c"), 60);
        s.push(step("t", StepStatus::Done, ""), 61);
        assert_eq!(s.head(), 3, "a finished step does not wait");
        assert_eq!(s.batch(3).unwrap().events.len(), 2);
        s.push(text("end"), 70);
        s.finish();
        assert!(s.finished());
        assert!(s.batch(4).unwrap().last);
        s.push(text("after"), 80);
        assert_eq!(s.head(), 4, "nothing after the end");
    }

    #[test]
    fn size_and_count_caps_cut_a_batch() {
        let cfg = StreamConfig {
            max_bytes: 100,
            max_events: 3,
            ..StreamConfig::default()
        };
        // Each stream opens with a piece that goes at once (no batch before it), so the caps are what cut inside the
        // window after it.
        let mut s = Streamer::new("r", "a", cfg);
        s.push(text("go"), 0);
        assert_eq!(s.head(), 1);
        s.push(text(&"x".repeat(90)), 10);
        assert_eq!(s.head(), 2, "90 bytes plus overhead is over 100");
        let by_count = StreamConfig {
            max_bytes: 100_000,
            ..cfg
        };
        let mut s = Streamer::new("r", "a", by_count);
        s.push(text("go"), 0);
        assert_eq!(s.head(), 1);
        for i in 0..2 {
            s.push(step(&format!("s{i}"), StepStatus::Running, ""), 10);
        }
        assert_eq!(s.head(), 1, "two running steps wait for the window");
        s.push(step("s2", StepStatus::Running, ""), 10);
        assert_eq!(s.head(), 2, "the third hits the count cap");
        assert_eq!(s.batch(2).unwrap().events.len(), 3);
    }

    #[test]
    fn oversized_events_are_split_or_noted() {
        let big = "é".repeat(MAX_TEXT_PIECE);
        let parts = fit(text(&big));
        assert!(parts.len() >= 2);
        assert!(parts.iter().all(|p| size(p) <= MAX_TEXT_PIECE + 24));
        let joined: String = parts
            .iter()
            .map(|p| match p {
                AgentEvent::Text { delta, .. } => delta.as_str(),
                _ => "",
            })
            .collect();
        assert_eq!(joined, big);
        let art = AgentEvent::Artifact {
            artifact_id: None,
            version: None,
            key: "k".into(),
            title: "t".into(),
            path: "".into(),
            kind: "html".into(),
            language: "".into(),
            content: "<p>".repeat(MAX_EVENT_BYTES),
        };
        assert!(matches!(&fit(art)[..], [AgentEvent::Raw { .. }]));
        let printed = AgentEvent::Output { id: None, size: 9 };
        assert!(fit(printed).is_empty(), "an older computer cannot read it");
    }

    #[test]
    fn a_receiver_applies_in_order_once_and_buffers_early_batches() {
        let mut s = Streamer::new("r", "a", StreamConfig::default());
        for w in ["one ", "two ", "three"] {
            s.push(text(w), 0);
            s.tick(100);
        }
        s.finish();
        let b = |n| s.batch(n).unwrap().clone();
        let mut r = StreamReceiver::new("r", "a");
        assert_eq!(r.accept(b(2)), Accepted::Early);
        assert!(r.cursor().resend);
        assert_eq!(
            r.accept(b(1)),
            Accepted::Applied(vec![text("one "), text("two ")])
        );
        assert_eq!(r.accept(b(1)), Accepted::Duplicate);
        assert_eq!(r.accept(b(2)), Accepted::Duplicate);
        assert!(!r.cursor().resend);
        let last = s.batch(s.head()).unwrap().clone();
        r.accept(b(3));
        r.accept(last);
        assert_eq!(r.text(), "one two three");
        assert!(r.finished());
        assert_eq!(r.applied(), s.head());
        assert_eq!(r.events(), s.folded());
    }

    #[test]
    fn a_flow_keeps_its_window_and_goes_back_on_silence_or_request() {
        let cfg = StreamConfig {
            in_flight: 2,
            ..StreamConfig::default()
        };
        let mut s = Streamer::new("r", "a", cfg);
        for i in 0..5 {
            s.push(step(&format!("s{i}"), StepStatus::Done, ""), 0);
        }
        assert_eq!(s.head(), 5);
        let mut f = Flow::default();
        let mut sent = vec![];
        while let Some(o) = f.want(&s, 1000) {
            f.sent(&o, 1000);
            sent.push(o);
        }
        assert_eq!(sent.len(), 2, "window of two");
        f.on_cursor(
            &StreamCursor {
                run: "r".into(),
                upto: 1,
                resend: false,
            },
            1100,
        );
        assert!(matches!(f.want(&s, 1100), Some(Out::Batch(b)) if b.seq == 3));
        // Silence: back to the acknowledged batch.
        let mut f2 = f.clone();
        assert!(matches!(f2.want(&s, 1100 + RESEND_MS), Some(Out::Batch(b)) if b.seq == 2));
        // Request: back at once.
        f.on_cursor(
            &StreamCursor {
                run: "r".into(),
                upto: 1,
                resend: true,
            },
            1200,
        );
        assert!(matches!(f.want(&s, 1200), Some(Out::Batch(b)) if b.seq == 2));
    }

    #[test]
    fn a_receiver_behind_the_kept_log_gets_one_snapshot() {
        let cfg = StreamConfig {
            keep: 4,
            ..StreamConfig::default()
        };
        let mut s = Streamer::new("r", "a", cfg);
        for i in 0..10 {
            s.push(text(&format!("{i} ")), 0);
            s.push(step(&format!("s{i}"), StepStatus::Done, ""), 0);
        }
        assert_eq!(s.kept(), 4);
        let mut f = Flow::default();
        let o = f.want(&s, 0).unwrap();
        let Out::Snapshot(snap) = &o else {
            panic!("{o:?}")
        };
        assert_eq!(snap.upto, s.head());
        let mut r = StreamReceiver::new("r", "a");
        assert!(matches!(
            r.accept_snapshot(snap.clone()),
            Accepted::Reset(_)
        ));
        assert_eq!(r.events(), s.folded());
        assert_eq!(r.accept_snapshot(snap.clone()), Accepted::Duplicate);
    }

    #[test]
    fn a_single_consumer_stream_holds_back_instead_of_evicting() {
        let cfg = StreamConfig {
            keep: 3,
            ..StreamConfig::default()
        };
        let mut s = Streamer::single("r", "a", cfg);
        for i in 0..20 {
            s.push(step(&format!("s{i}"), StepStatus::Done, ""), 0);
        }
        assert_eq!(s.head(), 3, "three unacknowledged batches, the rest wait");
        assert_eq!(s.oldest(), 1, "nothing unacknowledged was evicted");
        s.ack(2);
        assert_eq!(s.oldest(), 3);
        s.push(text("more"), 1);
        s.tick(1000);
        assert_eq!(
            s.head(),
            4,
            "the held events go out together once there is room"
        );
        assert_eq!(s.batch(4).unwrap().events.len(), 18);
        assert_eq!(s.pending_bytes(), 0);
    }

    #[test]
    fn sender_attaches_outcome_only_to_terminal_batch_and_snapshot() {
        let mut sender = Streamer::new("r", "a", StreamConfig::default());
        sender.push(text("done"), 0);
        sender.set_outcome(PeerOutcome {
            kind: PeerOutcomeKind::Finished,
            reason: None,
        });
        sender.finish();
        // The text went at once as the opening batch; the outcome rides only the terminal one.
        assert!(!sender.batch(1).unwrap().last);
        assert_eq!(sender.batch(1).unwrap().outcome, None);
        let end = sender.batch(sender.head()).unwrap();
        assert!(end.last);
        assert_eq!(
            end.outcome.as_ref().unwrap().kind,
            PeerOutcomeKind::Finished
        );
        assert_eq!(
            sender.snapshot().outcome.as_ref().unwrap().kind,
            PeerOutcomeKind::Finished
        );
    }

    #[test]
    fn exit_marker_can_precede_the_empty_typed_terminal_batch() {
        let mut sender = Streamer::new("r", "a", StreamConfig::default());
        sender.push(
            AgentEvent::Exit {
                code: Some(0),
                duration_ms: 1,
                stderr_tail: String::new(),
                termination: None,
            },
            0,
        );
        assert!(!sender.batch(1).unwrap().last);
        sender.set_outcome(PeerOutcome {
            kind: PeerOutcomeKind::Finished,
            reason: None,
        });
        sender.finish();
        let final_batch = sender.batch(2).unwrap();
        assert!(final_batch.last);
        assert!(final_batch.events.is_empty());
        assert_eq!(
            final_batch.outcome.as_ref().unwrap().kind,
            PeerOutcomeKind::Finished
        );

        let mut receiver = StreamReceiver::new("r", "a");
        receiver.accept(sender.batch(1).unwrap().clone());
        receiver.accept(final_batch.clone());
        assert!(receiver.finished());
        assert_eq!(receiver.outcome().unwrap().kind, PeerOutcomeKind::Finished);
    }

    #[test]
    fn typed_outcomes_are_backward_compatible_and_fail_closed() {
        #[derive(Deserialize)]
        struct OldBatch {
            run: String,
            agent: String,
            seq: u64,
            events: Vec<AgentEvent>,
            #[serde(default)]
            last: bool,
        }
        let new_json = serde_json::to_value(StreamBatch {
            run: "r".into(),
            agent: "a".into(),
            seq: 1,
            events: vec![],
            last: true,
            outcome: Some(PeerOutcome {
                kind: PeerOutcomeKind::Stopped,
                reason: Some("stopped".into()),
            }),
            stream_broke: false,
        })
        .unwrap();
        let old = serde_json::from_value::<OldBatch>(new_json.clone()).unwrap();
        assert_eq!(
            (old.run.as_str(), old.agent.as_str(), old.seq, old.last),
            ("r", "a", 1, true)
        );
        assert!(old.events.is_empty());

        let old_json = serde_json::json!({"run":"r","agent":"a","seq":2,"events":[],"last":true});
        let decoded = serde_json::from_value::<StreamBatch>(old_json).unwrap();
        assert!(
            decoded.outcome.is_none(),
            "old senders decode as missing, never guessed success"
        );
        assert!(
            !decoded.stream_broke,
            "no flag on the wire decodes as clean, the current behaviour"
        );
        let future_json = serde_json::json!({"kind":"future_kind","reason":"future"});
        let future = serde_json::from_value::<PeerOutcome>(future_json).unwrap();
        assert_eq!(future.kind, PeerOutcomeKind::Unknown);
    }

    #[test]
    fn a_broke_stream_marks_only_the_terminal_batch_and_snapshot() {
        let mut sender = Streamer::new("r", "a", StreamConfig::default());
        sender.push(text("half"), 0);
        sender.tick(100);
        sender.mark_broke();
        sender.push(text("way"), 200);
        sender.tick(300);
        sender.finish();
        assert!(!sender.batch(1).unwrap().stream_broke);
        assert!(!sender.batch(2).unwrap().stream_broke);
        let last = sender.batch(3).unwrap();
        assert!(last.last && last.stream_broke);
        // A batch that is not flagged leaves the key off the wire entirely.
        assert!(serde_json::to_value(sender.batch(1).unwrap())
            .unwrap()
            .get("stream_broke")
            .is_none());
        assert!(sender.snapshot().stream_broke);

        let mut receiver = StreamReceiver::new("r", "a");
        assert!(!receiver.stream_broke());
        receiver.accept(sender.batch(1).unwrap().clone());
        receiver.accept(sender.batch(2).unwrap().clone());
        assert!(!receiver.stream_broke(), "mid-run batches are not flagged");
        receiver.accept(last.clone());
        assert!(receiver.stream_broke());

        let mut reset = StreamReceiver::new("r", "a");
        reset.accept_snapshot(sender.snapshot());
        assert!(reset.stream_broke());
        let mut mid = StreamReceiver::new("r", "a");
        let mut s2 = Streamer::new("r", "a", StreamConfig::default());
        s2.push(text("x"), 0);
        s2.tick(100);
        mid.accept_snapshot(s2.snapshot());
        assert!(!mid.stream_broke(), "a mid-run snapshot is clean");
    }

    #[test]
    fn typed_outcome_follows_order_dedup_and_snapshot() {
        let terminal = StreamBatch {
            run: "r".into(),
            agent: "a".into(),
            seq: 2,
            events: vec![],
            last: true,
            outcome: Some(PeerOutcome {
                kind: PeerOutcomeKind::Limited,
                reason: Some("limit\u{E0001}".into()),
            }),
            stream_broke: false,
        };
        let mut receiver = StreamReceiver::new("r", "a");
        assert_eq!(receiver.accept(terminal.clone()), Accepted::Early);
        assert!(receiver.outcome().is_none());
        receiver.accept(StreamBatch {
            run: "r".into(),
            agent: "a".into(),
            seq: 1,
            events: vec![],
            last: false,
            outcome: None,
            stream_broke: false,
        });
        assert_eq!(receiver.outcome().unwrap().kind, PeerOutcomeKind::Limited);
        assert_eq!(
            receiver.outcome().unwrap().reason.as_deref(),
            Some("limit\u{FFFD}")
        );
        assert_eq!(receiver.accept(terminal), Accepted::Duplicate);
        assert_eq!(receiver.applied(), 2);

        let mut reset = StreamReceiver::new("r", "a");
        let snapshot = StreamSnapshot {
            run: "r".into(),
            agent: "a".into(),
            upto: 4,
            events: vec![],
            last: true,
            outcome: Some(PeerOutcome {
                kind: PeerOutcomeKind::Stopped,
                reason: Some("stop".into()),
            }),
            stream_broke: false,
        };
        assert!(matches!(
            reset.accept_snapshot(snapshot),
            Accepted::Reset(_)
        ));
        assert_eq!(reset.outcome().unwrap().kind, PeerOutcomeKind::Stopped);
        assert_eq!(
            reset.accept_snapshot(StreamSnapshot {
                run: "r".into(),
                agent: "a".into(),
                upto: 4,
                events: vec![],
                last: true,
                outcome: None,
                stream_broke: false,
            }),
            Accepted::Duplicate
        );
        assert_eq!(reset.outcome().unwrap().kind, PeerOutcomeKind::Stopped);
    }

    #[test]
    fn received_text_and_thinking_make_unicode_tags_visible() {
        let mut r = StreamReceiver::new("run", "claude");
        let accepted = r.accept(StreamBatch {
            run: "run".into(),
            agent: "claude".into(),
            seq: 1,
            events: vec![
                text("a\u{E0001}b"),
                AgentEvent::Thinking {
                    text: "c\u{E007F}d".into(),
                },
            ],
            last: true,
            outcome: None,
            stream_broke: false,
        });
        assert_eq!(
            accepted,
            Accepted::Applied(vec![
                text("a\u{FFFD}b"),
                AgentEvent::Thinking {
                    text: "c\u{FFFD}d".into(),
                },
            ])
        );
        assert_eq!(r.text(), "a\u{FFFD}b");
    }

    #[test]
    fn a_huge_run_keeps_a_bounded_fold_with_a_note() {
        let cfg = StreamConfig {
            fold_max: 1000,
            ..StreamConfig::default()
        };
        let mut s = Streamer::new("r", "a", cfg);
        for i in 0..200 {
            s.push(step(&format!("s{i}"), StepStatus::Done, "some output"), 0);
        }
        let bytes: usize = s.folded().iter().map(size).sum();
        assert!(bytes <= 1000 + 200, "{bytes}");
        assert!(matches!(&s.folded()[0], AgentEvent::Raw { line } if line.contains("not kept")));
        assert_eq!(
            s.folded()
                .iter()
                .filter(|e| matches!(e, AgentEvent::Raw { .. }))
                .count(),
            1
        );
    }

    #[test]
    fn catch_up_behind_by_many_batches_prefers_a_compact_snapshot_over_replaying_each_batch() {
        let mut s = Streamer::new("r", "a", StreamConfig::default());
        let mut now = 0i64;
        for i in 0..100 {
            s.push(text(&format!("chunk-{i:03}-payload-data ")), now);
            now += 60;
            s.tick(now);
        }
        assert_eq!(s.head(), 100);
        assert_eq!(s.oldest(), 1, "control: nothing evicted yet");

        // Receiver at batch 1 (99 batches behind): a single folded snapshot is smaller and 1 RTT.
        let mut flow = Flow {
            acked: 1,
            sent: 1,
            ..Flow::default()
        };
        let out = flow.want(&s, now).expect("catch-up owed");
        let Out::Snapshot(snap) = out else {
            panic!("expected compact snapshot for 99-batch catch-up, got {out:?}");
        };
        assert_eq!(snap.upto, s.head());
        let mut rx = StreamReceiver::new("r", "a");
        rx.accept(s.batch(1).unwrap().clone());
        assert!(matches!(rx.accept_snapshot(snap), Accepted::Reset(_)));
        assert_eq!(rx.events(), s.folded());

        // Control 1: a small gap (5 batches) still replays only the missed batches.
        let mut small = Flow {
            acked: 95,
            sent: 95,
            ..Flow::default()
        };
        assert!(matches!(small.want(&s, now), Some(Out::Batch(b)) if b.seq == 96));

        // Control 2: when folded history is much larger than the missed batches, replay the gap.
        let mut big_prefix = Streamer::new("r2", "a", StreamConfig::default());
        for i in 0..3 {
            big_prefix.push(text(&"x".repeat(30_000)), i * 60);
            big_prefix.tick(i * 60 + 60);
        }
        let prefix_head = big_prefix.head();
        let mut t = 1_000;
        for i in 0..20 {
            big_prefix.push(text(&format!("t{i}")), t);
            t += 60;
            big_prefix.tick(t);
        }
        let mut gap = Flow {
            acked: prefix_head,
            sent: prefix_head,
            ..Flow::default()
        };
        assert!(
            matches!(gap.want(&big_prefix, t), Some(Out::Batch(b)) if b.seq == prefix_head + 1),
            "must not resend 90 KB of already-received prefix for 20 tiny batches"
        );

        // Control 3: single-consumer streams never auto-snapshot.
        let mut single = Streamer::single("r3", "a", StreamConfig::default());
        let mut st = 0;
        for i in 0..40 {
            single.push(text(&format!("s{i:03} ")), st);
            st += 60;
            single.tick(st);
        }
        let mut sf = Flow {
            acked: 1,
            sent: 1,
            ..Flow::default()
        };
        assert!(matches!(sf.want(&single, st), Some(Out::Batch(b)) if b.seq == 2));
    }

    #[test]
    fn a_simultaneous_reconnect_resend_after_rewind_does_not_resend_the_catchup_twice() {
        let mut s = Streamer::new("r", "a", StreamConfig::default());
        let mut now = 0i64;
        for i in 0..40 {
            s.push(text(&format!("word-{i:02} ")), now);
            now += 60;
            s.tick(now);
        }
        let mut flow = Flow {
            acked: 1,
            sent: 1,
            ..Flow::default()
        };
        // Host PeerUp rewinds and immediately sends the catch-up at t = 10_000.
        flow.rewind();
        let first = flow.want(&s, 10_000).expect("catch-up goes on rewind");
        flow.sent(&first, 10_000);
        // Watcher's simultaneous PeerUp cursor arrives 5 ms later with the old upto and resend=true.
        flow.on_cursor(
            &StreamCursor {
                run: "r".into(),
                upto: 1,
                resend: true,
            },
            10_005,
        );
        assert_eq!(
            flow.want(&s, 10_005),
            None,
            "duplicate reconnect resend right after rewind must be debounced"
        );

        // Control: normal packet loss without a prior rewind still triggers an immediate resend.
        // Uses a 3-batch live streamer (below SNAPSHOT_MIN_BATCHES) so batches 1 and 2 go individually.
        let mut s_live = Streamer::new("r", "a", StreamConfig::default());
        for i in 0..3 {
            s_live.push(text(&format!("live-{i} ")), i * 60);
            s_live.tick(i * 60 + 60);
        }
        let mut live = Flow::default();
        let b1 = live.want(&s_live, 20_000).unwrap();
        live.sent(&b1, 20_000);
        let b2 = live.want(&s_live, 20_000).unwrap();
        live.sent(&b2, 20_000);
        live.on_cursor(
            &StreamCursor {
                run: "r".into(),
                upto: 0,
                resend: true,
            },
            20_005,
        );
        assert!(
            matches!(live.want(&s_live, 20_005), Some(Out::Batch(b)) if b.seq == 1),
            "live gap resend must still fire immediately"
        );
    }

    /// A catch-up snapshot that could not go (it would not seal, or the transport refused its size) is not taken as
    /// sent: the receiver catches up by the batches still kept, and is not offered that snapshot again.
    #[test]
    fn a_snapshot_that_cannot_go_falls_back_to_the_kept_batches() {
        let mut s = Streamer::new("r", "a", StreamConfig::default());
        let mut now = 0i64;
        for i in 0..40 {
            s.push(text(&format!("word-{i:02} ")), now);
            now += 60;
            s.tick(now);
        }
        let mut flow = Flow {
            acked: 1,
            sent: 1,
            ..Flow::default()
        };
        let snap = flow.want(&s, now).expect("catch-up owed");
        assert!(matches!(snap, Out::Snapshot(_)), "control: {snap:?}");
        flow.refused(&snap, &s, now);
        assert_eq!(
            flow.sent, 1,
            "a snapshot that did not go is not counted as sent"
        );
        for seq in 2..=9 {
            let out = flow.want(&s, now);
            assert!(
                matches!(&out, Some(Out::Batch(b)) if b.seq == seq),
                "{out:?}"
            );
            flow.sent(&out.unwrap(), now);
        }
        // Later catch-ups by this receiver stay on batches too.
        flow.on_cursor(
            &StreamCursor {
                run: "r".into(),
                upto: 1,
                resend: true,
            },
            now + RESEND_MS,
        );
        assert!(matches!(flow.want(&s, now + RESEND_MS), Some(Out::Batch(b)) if b.seq == 2));

        // Control: past the kept log a snapshot is the only way, and one refused is passed over as before.
        let mut gone = Flow::default();
        let mut tiny = Streamer::new(
            "t",
            "a",
            StreamConfig {
                keep: 2,
                ..StreamConfig::default()
            },
        );
        for i in 0..5 {
            tiny.push(text(&format!("w{i} ")), i * 60);
            tiny.tick(i * 60 + 60);
        }
        let out = gone.want(&tiny, 400).unwrap();
        assert!(matches!(out, Out::Snapshot(_)));
        gone.refused(&out, &tiny, 400);
        assert_eq!(gone.sent, tiny.head());
    }
}
