//! Watching one of the person's computers from another, over `env` (`peers/env.rs` carries the frames,
//! `seq_peer::env`): the computer watched keeps a feed for each watcher, and the watcher folds what arrives.
//!
//! - **The shell** ([`SHELL_WATCH`]): the computer's own threads its other computers know, each with its status, and
//!   the questions its runs wait on (`envapi::EnvShell`). The watch starts with all of it; each change after is one
//!   numbered item with only what changed. A watcher that missed an item (a gap, a dropped link) says so in its cursor
//!   and gets the whole shell again, as one compact item; so does one that says nothing for [`RESEND_MS`] (twice
//!   as long after each such resend, up to a cap).
//! - **A thread** ([`THREAD_WATCH`], only for a thread open in a window): where it starts names the finished messages
//!   after the newest the watcher holds (`envapi::thread_messages`); then each run of the thread streams as the
//!   stream's numbered batches (`seq_peer::stream`). A run already going when the watch starts comes first as a
//!   snapshot of what it did so far; one the watcher fell behind on, or lost batches of, is sent again from its cursor,
//!   or as a snapshot. Each item names the uids of the messages its events are, so the watcher knows the run's messages
//!   when the device sync brings them, and shows each once.
//! - Items coalesce for a window: [`DIRECT_MS`] on a direct link, [`RELAYED_MS`] on a relayed one.
//! - Every item fits one frame ([`ITEM_MAX`]): batches past it wait for the next item, and a run so far too big for one
//!   goes as a note at a recent batch, the batches after it following. A push that does not go is not counted as sent:
//!   it is tried again after [`RESEND_MS`].
use crate::live::Stamped;
use seq_peer::stream::{
    Accepted, Flow, Out, StreamBatch, StreamConfig, StreamCursor, StreamReceiver, StreamSnapshot,
    Streamer, RESEND_MS,
};
use sequence_core::envapi::{EnvShell, ShellApproval, ShellThread};
use sequence_core::AgentEvent;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

/// The watch of a computer's shell.
pub const SHELL_WATCH: &str = "shell_watch";
/// The watch of one thread, open in a window.
pub const THREAD_WATCH: &str = "thread_watch";
/// How long items coalesce on a direct link.
pub const DIRECT_MS: i64 = 50;
/// How long items coalesce on a relayed link (a relay's message budget is the scarce thing).
pub const RELAYED_MS: i64 = 250;
/// The name a shell's cursor carries in place of a run's.
pub const SHELL: &str = "shell";
/// Runs of one thread a watcher holds at once (two can stream into a thread together).
const RUNS_MAX: usize = 4;
/// Bytes of an item's events at most: one frame ([`seq_peer::env::FRAME_MAX`]) less room for its uids and envelope.
pub const ITEM_MAX: usize = seq_peer::env::FRAME_MAX - 64 * 1024;
/// What a watcher shows in place of what did not fit an item (the device sync carries all of it).
const CUT: &str = "[earlier output of this run is not shown live]";
// A whole shell always fits one item.
const _: () = assert!(sequence_core::envapi::SHELL_BYTES <= ITEM_MAX);

fn json_len<T: Serialize>(v: &T) -> usize {
    serde_json::to_vec(v).map_or(usize::MAX, |b| b.len())
}

/// The window items coalesce in over a link that is `direct` or not.
pub fn window(direct: bool) -> i64 {
    if direct {
        DIRECT_MS
    } else {
        RELAYED_MS
    }
}

/// Whether `ev` ends its run's stream: the turn's end (a warm session ends a turn with `done` and stays open).
pub fn ends_run(ev: &AgentEvent) -> bool {
    matches!(ev, AgentEvent::Done { .. } | AgentEvent::Exit { .. })
}

/// One item of a shell watch.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ShellItem {
    pub seq: u64,
    /// The whole shell; else only what changed since item `seq - 1`.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub full: bool,
    /// The threads new or changed (all of them when `full`).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub threads: Vec<ShellThread>,
    /// The threads no longer in the shell, by uid.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub gone: Vec<String>,
    /// Every question waiting now (there are few).
    #[serde(default)]
    pub approvals: Vec<ShellApproval>,
}

fn whole(seq: u64, s: &EnvShell) -> ShellItem {
    ShellItem {
        seq,
        full: true,
        threads: s.threads.clone(),
        gone: vec![],
        approvals: s.approvals.clone(),
    }
}

fn change(seq: u64, was: &EnvShell, now: &EnvShell) -> ShellItem {
    let before: BTreeMap<&str, &ShellThread> =
        was.threads.iter().map(|t| (t.uid.as_str(), t)).collect();
    let after: BTreeSet<&str> = now.threads.iter().map(|t| t.uid.as_str()).collect();
    ShellItem {
        seq,
        full: false,
        threads: (now.threads.iter())
            .filter(|t| before.get(t.uid.as_str()) != Some(t))
            .cloned()
            .collect(),
        gone: (before.keys())
            .filter(|u| !after.contains(*u))
            .map(|u| u.to_string())
            .collect(),
        approvals: now.approvals.clone(),
    }
}

/// The computer watched: one watcher's shell watch.
#[derive(Debug)]
pub struct ShellFeed {
    seq: u64,
    acked: u64,
    /// What the watcher holds once every item sent so far arrived.
    sent: EnvShell,
    sent_at: i64,
    /// The watcher gets the whole shell next.
    again: bool,
    window: i64,
    /// Whole shells sent again to a watcher that said nothing since: each waits twice as long as the one before.
    resends: u32,
    /// A push that did not go is tried again from here.
    retry_at: i64,
    /// The watcher's link is down: nothing goes, and nothing is looked at, till it comes back ([`ShellFeed::rewind`]).
    away: bool,
}

/// The longest a silent shell watcher waits for the whole shell again: [`RESEND_MS`] doubled this many times.
const RESENDS_MAX: u32 = 6;

impl ShellFeed {
    /// A watch starts at `at`: its answer is the whole shell, item 1.
    pub fn start(now: &EnvShell, window: i64, at: i64) -> (ShellFeed, ShellItem) {
        let feed = ShellFeed {
            seq: 1,
            acked: 0,
            sent: now.clone(),
            sent_at: at,
            again: false,
            window,
            resends: 0,
            retry_at: 0,
            away: false,
        };
        (feed, whole(1, now))
    }

    /// How long a watcher that said nothing waits for the whole shell again.
    fn resend_after(&self) -> i64 {
        RESEND_MS << self.resends.min(RESENDS_MAX)
    }

    /// What to send at `at` for the shell as it is (`now`): the whole shell when the watcher asked for it again or
    /// said nothing for [`RESEND_MS`] (twice that after each such resend, up to a cap), else what changed once the
    /// window since the last item has passed, else nothing.
    pub fn due(&mut self, now: &EnvShell, at: i64) -> Option<ShellItem> {
        let mut out = None;
        self.due_with(now, at, |i| {
            out = Some(i.clone());
            true
        });
        out
    }

    /// [`ShellFeed::due`], the item handed to `send`: it counts as sent only when `send` says it went.
    pub fn due_with(&mut self, now: &EnvShell, at: i64, send: impl FnOnce(&ShellItem) -> bool) {
        if self.away {
            return;
        }
        if !self.again && self.acked < self.seq && at - self.sent_at >= self.resend_after() {
            self.again = true;
            self.resends += 1;
        }
        let changed = *now != self.sent;
        if !(self.again || changed) || at - self.sent_at < self.window || at < self.retry_at {
            return;
        }
        let item = match self.again {
            true => whole(self.seq + 1, now),
            false => change(self.seq + 1, &self.sent, now),
        };
        if !send(&item) {
            self.retry_at = at + RESEND_MS;
            return;
        }
        self.seq += 1;
        self.again = false;
        self.sent = now.clone();
        self.sent_at = at;
    }

    /// The watcher's cursor: what it holds, and whether it wants the whole shell again.
    pub fn on_cursor(&mut self, c: &StreamCursor) {
        let upto = c.upto.min(self.seq);
        if upto > self.acked {
            self.resends = 0;
        }
        self.acked = self.acked.max(upto);
        self.again |= c.resend;
    }

    /// The link came back: what was in flight may be gone, and the watcher gets the whole shell (a watcher that let
    /// the watch go answers it with its stop).
    pub fn rewind(&mut self) {
        self.again = true;
        self.away = false;
    }

    /// The watcher's link is down: wait for it to come back.
    pub fn away(&mut self) {
        self.away = true;
    }

    /// Whether the watcher's link is down.
    pub fn is_away(&self) -> bool {
        self.away
    }

    /// Whether the shell as it is (`now`) differs from what the watcher holds once every item sent so far arrived.
    pub fn behind(&self, now: &EnvShell) -> bool {
        *now != self.sent
    }

    /// When to look again: the window's end when something waits to go, a resend when the watcher is silent.
    pub fn next_deadline(&self, changed: bool) -> Option<i64> {
        if self.away {
            None
        } else if self.again || changed {
            Some((self.sent_at + self.window).max(self.retry_at))
        } else if self.acked < self.seq {
            Some(self.sent_at + self.resend_after())
        } else {
            None
        }
    }
}

/// What a shell item did to the watcher's fold.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Folded {
    Changed,
    Same,
    /// An item came after one that did not arrive: the watcher asks for the whole shell again.
    Gap,
}

/// The watcher: one computer's shell, as it arrived.
#[derive(Debug, Default, Clone)]
pub struct ShellView {
    upto: u64,
    gap: bool,
    threads: BTreeMap<String, ShellThread>,
    approvals: Vec<ShellApproval>,
}

impl ShellView {
    /// Fold `item`: the whole shell replaces what is held, the change after the last item applies, an older one is
    /// dropped, and one after a missing item waits for the whole shell.
    pub fn accept(&mut self, item: ShellItem) -> Folded {
        if item.seq <= self.upto {
            return Folded::Same;
        }
        if !item.full && item.seq != self.upto + 1 {
            self.gap = true;
            return Folded::Gap;
        }
        let was = (self.threads.clone(), self.approvals.clone());
        if item.full {
            self.threads.clear();
        }
        for t in item.threads {
            self.threads.insert(t.uid.clone(), t);
        }
        for g in item.gone {
            self.threads.remove(&g);
        }
        self.approvals = item.approvals;
        self.upto = item.seq;
        self.gap = false;
        match (self.threads.clone(), self.approvals.clone()) == was {
            true => Folded::Same,
            false => Folded::Changed,
        }
    }

    pub fn cursor(&self) -> StreamCursor {
        StreamCursor {
            run: SHELL.into(),
            upto: self.upto,
            resend: self.gap,
        }
    }

    /// Thread `uid` as the computer watched last said.
    pub fn thread(&self, uid: &str) -> Option<&ShellThread> {
        self.threads.get(uid)
    }

    pub fn threads(&self) -> impl Iterator<Item = &ShellThread> {
        self.threads.values()
    }

    pub fn approvals(&self) -> &[ShellApproval] {
        &self.approvals
    }
}

/// One item of a thread watch: one run's batches in order, or the run so far, with the uids of the messages its
/// events are (each named at least once, in the item that first carries one of its events or before).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ThreadItem {
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub batches: Vec<StreamBatch>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub snapshot: Option<StreamSnapshot>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub uids: Vec<String>,
}

/// One run going (or just ended) on this computer, as a stream every watcher of its thread reads.
#[derive(Debug)]
struct Run {
    thread: i64,
    s: Streamer,
    /// Each message uid with the first batch that can carry one of its events.
    uids: Vec<(u64, String)>,
    started_at: i64,
    ended_at: Option<i64>,
}

/// The computer watched: every run going on it, each as one stream ([`Streamer`]) fed by the live taps, so a watcher
/// that opens a thread mid-turn gets the run so far at once. A run that ended is kept [`ENDED_KEEP_MS`] for watchers
/// still catching up.
#[derive(Debug, Default)]
pub struct Runs {
    runs: Vec<Run>,
}

/// How long a run that ended stays for its watchers.
pub const ENDED_KEEP_MS: i64 = 60_000;
/// Runs kept at once: the oldest ended one goes first, and while every one is going a new run is not kept (its
/// watchers get it from the device sync), so no run going loses its watchers.
const KEPT_MAX: usize = 64;

impl Runs {
    /// Whether the run of `st` is kept already.
    pub fn knows(&self, st: &Stamped) -> bool {
        let run = st.run.as_deref().unwrap_or_default();
        (self.runs.iter()).any(|r| r.thread == st.thread && r.s.run() == run)
    }

    /// An event of a run as its pump stored and stamped it; `agent` names the thread's agent for a run first heard.
    pub fn take(&mut self, st: &Stamped, agent: impl FnOnce() -> String, at: i64) {
        let run = st.run.as_deref().unwrap_or_default();
        let i = match (self.runs.iter()).position(|r| r.thread == st.thread && r.s.run() == run) {
            Some(i) => i,
            None => {
                if self.runs.len() >= KEPT_MAX {
                    let Some(old) = (self.runs.iter()).position(|r| r.ended_at.is_some()) else {
                        return;
                    };
                    self.runs.remove(old);
                }
                let cfg = StreamConfig {
                    window_ms: DIRECT_MS,
                    ..StreamConfig::default()
                };
                self.runs.push(Run {
                    thread: st.thread,
                    s: Streamer::new(run, &agent(), cfg),
                    uids: vec![],
                    started_at: at,
                    ended_at: None,
                });
                self.runs.len() - 1
            }
        };
        let r = &mut self.runs[i];
        if let Some(u) = (st.uid.as_ref()).filter(|u| !r.uids.iter().any(|(_, k)| k == *u)) {
            r.uids.push((r.s.head() + 1, u.clone()));
        }
        r.s.push(st.ev.clone(), at);
        if ends_run(&st.ev) {
            r.s.finish();
            r.ended_at.get_or_insert(at);
        }
    }

    /// Cut what waited a window, and let go of runs that ended long enough ago.
    pub fn tick(&mut self, at: i64) {
        for r in &mut self.runs {
            r.s.tick(at);
        }
        self.runs
            .retain(|r| r.ended_at.is_none_or(|e| at - e < ENDED_KEEP_MS));
    }

    /// When a waiting batch is due.
    pub fn next_deadline(&self) -> Option<i64> {
        self.runs.iter().filter_map(|r| r.s.next_deadline()).min()
    }

    fn of(&self, thread: i64) -> impl Iterator<Item = &Run> {
        self.runs.iter().filter(move |r| r.thread == thread)
    }
}

/// One watcher's place in one run.
#[derive(Debug)]
struct Place {
    run: String,
    flow: Flow,
    /// The run was going before the watch: the watcher gets it so far as a snapshot first.
    joined: bool,
}

/// The computer watched: one watcher's watch of one thread, its place in each of the thread's runs.
#[derive(Debug)]
pub struct ThreadFeed {
    pub thread: i64,
    window: i64,
    places: Vec<Place>,
    sent_at: Option<i64>,
    /// When the watch started: a run that starts after it is the watcher's whole, even one that ends at once.
    since: i64,
    /// Runs the watcher holds whole, let go.
    held: BTreeSet<String>,
    /// A push that did not go is tried again from here.
    retry_at: i64,
    /// The watcher's link is down: nothing goes, and nothing is looked at, till it comes back ([`ThreadFeed::rewind`]).
    away: bool,
}

impl ThreadFeed {
    /// A watch of `thread` starts: a run of it already going is joined (its snapshot goes first); one that already
    /// ended is the device sync's to carry.
    pub fn new(thread: i64, runs: &Runs, window: i64, at: i64) -> ThreadFeed {
        ThreadFeed {
            thread,
            window,
            since: at,
            held: BTreeSet::new(),
            places: (runs.of(thread))
                .filter(|r| r.ended_at.is_none())
                .map(|r| Place {
                    run: r.s.run().to_string(),
                    flow: Flow::default(),
                    joined: true,
                })
                .collect(),
            sent_at: None,
            retry_at: 0,
            away: false,
        }
    }

    /// What to send at `at`, once the window since the last item has passed: each run's batches the watcher may have
    /// now (a joined run's snapshot first), one item per run, with the uids they name. A run the watcher holds whole is
    /// let go.
    pub fn due(&mut self, runs: &Runs, at: i64) -> Vec<ThreadItem> {
        let mut out = vec![];
        self.due_with(runs, at, |i| {
            out.push(i);
            true
        });
        out
    }

    /// Whether a direct link has a run with a full `in_flight` window of cut batches ready to go: it goes without
    /// waiting out the window. A relayed link waits all the same: its message budget is the scarce thing, and while it
    /// waits acks come back, so the item that goes carries more.
    fn has_full_backlog(&self, runs: &Runs) -> bool {
        self.window <= DIRECT_MS
            && runs.of(self.thread).any(|r| {
                let Some(p) = self.places.iter().find(|p| p.run == r.s.run()) else {
                    return false;
                };
                p.flow.needs_send(&r.s)
                    && r.s.head().saturating_sub(p.flow.sent) >= r.s.config().in_flight
            })
    }

    /// [`ThreadFeed::due`], each item handed to `send`: a run's place moves only when `send` says its item went.
    pub fn due_with(&mut self, runs: &Runs, at: i64, mut send: impl FnMut(ThreadItem) -> bool) {
        if self.away || at < self.retry_at {
            return;
        }
        if self.sent_at.is_some_and(|s| at - s < self.window) && !self.has_full_backlog(runs) {
            return;
        }
        for r in runs.of(self.thread) {
            let fresh = r.ended_at.is_none() || r.started_at >= self.since;
            let run = r.s.run();
            if fresh && !self.held.contains(run) && !self.places.iter().any(|p| p.run == run) {
                self.places.push(Place {
                    run: r.s.run().to_string(),
                    flow: Flow::default(),
                    joined: false,
                });
            }
        }
        let mut tried = false;
        for p in &mut self.places {
            let Some(r) = runs.of(self.thread).find(|r| r.s.run() == p.run) else {
                continue;
            };
            p.joined &= r.s.head() > 0;
            let mut flow = p.flow.clone();
            let Some(item) = item_of(r, &mut flow, p.joined, at) else {
                // Nothing owed: what the look settled (a rewind with nothing to resend) stays.
                p.flow = flow;
                continue;
            };
            tried = true;
            if send(item) {
                p.flow = flow;
                p.joined = false;
            } else {
                self.retry_at = at + RESEND_MS;
            }
        }
        let held = &mut self.held;
        held.retain(|h| runs.of(self.thread).any(|r| r.s.run() == h));
        self.places.retain(|p| {
            let whole = (runs.of(self.thread))
                .find(|r| r.s.run() == p.run)
                .is_none_or(|r| p.flow.done(&r.s));
            if whole {
                held.insert(p.run.clone());
            }
            !whole
        });
        if tried {
            self.sent_at = Some(at);
        }
    }

    /// The watcher's cursor for one run.
    pub fn on_cursor(&mut self, c: &StreamCursor, at: i64) {
        if let Some(p) = self.places.iter_mut().find(|p| p.run == c.run) {
            p.flow.on_cursor(c, at);
        }
    }

    /// The link came back: what was in flight may be gone.
    pub fn rewind(&mut self) {
        self.away = false;
        self.sent_at = None;
        for p in &mut self.places {
            p.flow.rewind();
        }
    }

    /// The watcher's link is down: wait for it to come back.
    pub fn away(&mut self) {
        self.away = true;
    }

    /// Whether the watcher's link is down.
    pub fn is_away(&self) -> bool {
        self.away
    }

    /// When to look again: a resend, or the window's end while batches wait; never before a push that did not go is
    /// tried again.
    pub fn next_deadline(&self, runs: &Runs) -> Option<i64> {
        if self.away {
            return None;
        }
        let open = if self.has_full_backlog(runs) {
            self.retry_at
        } else {
            self.sent_at
                .map_or(0, |s| s + self.window)
                .max(self.retry_at)
        };
        let waiting =
            runs.of(self.thread)
                .any(|r| match self.places.iter().find(|p| p.run == r.s.run()) {
                    Some(p) => p.joined || p.flow.needs_send(&r.s),
                    None => {
                        (r.ended_at.is_none() || r.started_at >= self.since)
                            && !self.held.contains(r.s.run())
                            && r.s.head() > 0
                    }
                });
        let resend = (self.places.iter())
            .filter_map(|p| p.flow.next_deadline())
            .min();
        [waiting.then_some(open), resend]
            .into_iter()
            .flatten()
            .min()
            .map(|d| d.max(self.retry_at))
    }
}

/// The next item of run `r` for a watcher at `flow` (moved as if it is sent), `joined` when the run so far goes first:
/// as many of its batches as fit one item, with the uids they can carry events of (a whole snapshot: all of them).
fn item_of(r: &Run, flow: &mut Flow, joined: bool, at: i64) -> Option<ThreadItem> {
    let mut item = ThreadItem {
        batches: vec![],
        snapshot: None,
        uids: vec![],
    };
    let acked = flow.acked;
    let mut bytes = 0;
    // A snapshot cut to fit: what came before it is not named, so the window shows it from the store.
    let mut cut = false;
    let mut next = joined.then(|| Out::Snapshot(r.s.snapshot()));
    while let Some(o) = next.take().or_else(|| flow.want(&r.s, at)) {
        let (o, n) = match o {
            Out::Snapshot(s) => {
                let (s, c, len) = fitting(r, s);
                cut = c;
                bytes = 0;
                item.batches.clear();
                (Out::Snapshot(s), len)
            }
            Out::Batch(b) => {
                let (b, len) = fit_batch(b);
                (Out::Batch(b), len)
            }
        };
        if bytes + n > ITEM_MAX && bytes > 0 {
            break;
        }
        bytes += n;
        flow.sent(&o, at);
        match o {
            Out::Batch(b) => item.batches.push(b),
            Out::Snapshot(s) => item.snapshot = Some(s),
        }
    }
    let upto = item.batches.last().map(|b| b.seq);
    let from = match &item.snapshot {
        Some(s) if cut => s.upto,
        _ => acked,
    };
    for (seq, u) in &r.uids {
        let named =
            (item.snapshot.is_some() && !cut) || upto.is_some_and(|l| *seq > from && *seq <= l);
        if named && !item.uids.contains(u) {
            item.uids.push(u.clone());
        }
    }
    (!item.batches.is_empty() || item.snapshot.is_some()).then_some(item)
}

/// The run so far as it can go in one item: whole with its uids, or (too big) a note at a recent batch, the batches
/// after it following as usual; whether it was cut, and its serialized byte length.
fn fitting(r: &Run, s: StreamSnapshot) -> (StreamSnapshot, bool, usize) {
    let uids: usize = r.uids.iter().map(|(_, u)| u.len() + 3).sum();
    let len = json_len(&s);
    if len + uids <= ITEM_MAX {
        return (s, false, len);
    }
    let upto =
        (r.s.head().saturating_sub(r.s.config().in_flight)).max(r.s.oldest().saturating_sub(1));
    let whole = upto == s.upto;
    let cut = StreamSnapshot {
        run: s.run,
        agent: s.agent,
        upto,
        events: vec![AgentEvent::Raw { line: CUT.into() }],
        last: whole && s.last,
        outcome: s.outcome.filter(|_| whole),
        stream_broke: whole && s.stream_broke,
    };
    let cut_len = json_len(&cut);
    (cut, true, cut_len)
}

/// A batch as it can go in one item: one too big keeps its run's end and says the rest is not shown live, with its
/// serialized byte length.
fn fit_batch(mut b: StreamBatch) -> (StreamBatch, usize) {
    let len = json_len(&b);
    if len > ITEM_MAX {
        b.events.retain(ends_run);
        b.events.insert(0, AgentEvent::Raw { line: CUT.into() });
        let cut_len = json_len(&b);
        return (b, cut_len);
    }
    (b, len)
}

/// What a thread item does to what the watcher's window shows.
#[derive(Debug, Clone, PartialEq)]
pub enum Shown {
    /// These events are new, in order.
    Events(Vec<AgentEvent>),
    /// The run so far replaces what was shown of it.
    Reset(Vec<AgentEvent>),
    Nothing,
}

/// The watcher: one thread's runs as they arrived.
#[derive(Debug, Default, Clone)]
pub struct ThreadView {
    runs: Vec<(StreamReceiver, BTreeSet<String>)>,
}

impl ThreadView {
    fn run(&mut self, run: &str, agent: &str) -> &mut (StreamReceiver, BTreeSet<String>) {
        let at = match self.runs.iter().position(|(r, _)| r.run == run) {
            Some(i) => i,
            None => {
                if self.runs.len() >= RUNS_MAX {
                    // A run that ended goes first: one going is let go only when every run held is going.
                    let old = (self.runs.iter()).position(|(r, _)| r.finished());
                    self.runs.remove(old.unwrap_or(0));
                }
                self.runs
                    .push((StreamReceiver::new(run, agent), BTreeSet::new()));
                self.runs.len() - 1
            }
        };
        &mut self.runs[at]
    }

    /// Fold `item`; the run it is of, and what changes on screen.
    pub fn accept(&mut self, item: ThreadItem) -> (String, Shown) {
        let ThreadItem {
            batches,
            snapshot,
            uids,
        } = item;
        let (run, agent) = match (batches.first(), &snapshot) {
            (_, Some(s)) => (s.run.clone(), s.agent.clone()),
            (Some(b), None) => (b.run.clone(), b.agent.clone()),
            (None, None) => return (String::new(), Shown::Nothing),
        };
        let (r, known) = self.run(&run, &agent);
        known.extend(uids);
        let mut shown = match snapshot.map(|s| r.accept_snapshot(s)) {
            Some(Accepted::Reset(e)) => Shown::Reset(e),
            _ => Shown::Nothing,
        };
        for b in batches.into_iter().filter(|b| b.run == run) {
            if let Accepted::Applied(e) = r.accept(b) {
                match &mut shown {
                    Shown::Reset(all) => {
                        for e in e {
                            seq_peer::stream::coalesce(all, e);
                        }
                    }
                    Shown::Events(new) => new.extend(e),
                    Shown::Nothing => shown = Shown::Events(e),
                }
            }
        }
        (run, shown)
    }

    /// The cursor of run `run`, for the computer watched.
    pub fn cursor(&self, run: &str) -> Option<StreamCursor> {
        (self.runs.iter())
            .find(|(r, _)| r.run == run)
            .map(|(r, _)| r.cursor())
    }

    /// Every run's cursor (after the link came back, each is said again).
    pub fn cursors(&self) -> Vec<StreamCursor> {
        self.runs.iter().map(|(r, _)| r.cursor()).collect()
    }

    /// The uids of the messages of the runs held: while a run is shown live, the stored copies of these wait.
    pub fn uids(&self) -> BTreeSet<String> {
        self.runs
            .iter()
            .flat_map(|(_, u)| u.iter().cloned())
            .collect()
    }

    /// The uids of run `run`'s messages.
    pub fn uids_of(&self, run: &str) -> BTreeSet<String> {
        (self.runs.iter())
            .find(|(r, _)| r.run == run)
            .map(|(_, u)| u.clone())
            .unwrap_or_default()
    }

    /// Run `run` as received so far.
    pub fn so_far(&self, run: &str) -> Option<Vec<AgentEvent>> {
        (self.runs.iter())
            .find(|(r, _)| r.run == run)
            .map(|(r, _)| r.events().to_vec())
    }

    /// Whether a run held has not ended.
    pub fn busy(&self) -> bool {
        self.runs.iter().any(|(r, _)| !r.finished())
    }

    /// The runs held that have not ended, each as received so far.
    pub fn going(&self) -> Vec<(String, Vec<AgentEvent>)> {
        (self.runs.iter())
            .filter(|(r, _)| !r.finished())
            .map(|(r, _)| (r.run.clone(), r.events().to_vec()))
            .collect()
    }
}

#[cfg(test)]
mod tests;
