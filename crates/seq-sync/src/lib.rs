//! Device sync for the memory operation log (docs/redesign/research/MEMORY-SYNC.md 6.6, slice S7): a note remembered
//! on one of a person's computers appears on the others.
//!
//! In plain words: every computer keeps a log of note changes, one gap-free chain per device (sequence-core's op log).
//! When two computers of the same person meet on the `sync` channel, each says how far it holds every chain (its
//! version vector, [`Frame::Hello`]); the other sends what is missing, in order, in batches. Each batch ends at a head
//! signed by the machine key of the device that wrote the chain, so a batch checks on its own: the operations hash into
//! one another, the last one is the signed head, and the signer is the member of the device circle that named itself
//! with that device id there. A removed computer's chain counts only up to the operation its removal names (the circle's
//! mark), checked by that operation's hash when it is taken. A chain another member holds is passed on with the origin's
//! signatures (the heads it received), so the always-on computer carries notes between two that are never online
//! together, and it cannot change a word of them. A batch is taken when the sender says its offer is complete (or the
//! connection drops), in one call to the log; a dropped connection resumes from the vector, so nothing is applied
//! twice and nothing already held is sent again. Notes kept on one device only (the `local` chain) are never offered.
//!
//! The engine is a plain state machine over a [`seq_peer::transport::Transport`] (the app's is a sealed iroh channel,
//! [`CHANNEL`]), the log behind [`OpLog`] and the circle behind [`Members`]; the app pumps it on network and log events.
use seq_peer::id::{verify, Identity, KeyId};
use seq_peer::transport::{LinkEvent, Received, Route, Transport, TransportError};
use sequence_core::memlayers::{Head, MemOp, SignedHead, Trust};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet, VecDeque};

/// The channel the engine runs on (members only on the node: `IrohNode::restrict`).
pub const CHANNEL: &str = "sync";
/// The chain of notes that never leave their device (sequence-core's op log).
const LOCAL: &str = "local";
/// Devices one vector may name, and operations one batch may carry.
const MAX_DEVICES: usize = 1024;
const MAX_BATCH_OPS: usize = 4096;
/// Changed notes named in one [`Pumped`] (the app's `memory://changed` payload).
const MAX_UIDS: usize = 64;
/// A connected computer of the circle whose rounds have not both opened in this long is stuck.
pub const STUCK_MS: i64 = 30_000;
/// A stuck round's wait doubles this many times at most (`ask_ms` 3 s: 192 s).
const STUCK_ASKS_DOUBLE: u32 = 6;

/// The memory operation log of this computer (sequence-core's `Store`).
pub trait OpLog {
    /// This computer's device id in the log.
    fn device(&self) -> Result<String, String>;
    /// The highest `seq` held of each device (never the `local` chain).
    fn vector(&self) -> Result<BTreeMap<String, i64>, String>;
    /// The operations of `device` after `after`, in `seq` order.
    fn ops_since(&self, device: &str, after: i64) -> Result<Vec<MemOp>, String>;
    /// Take other devices' operations in one transaction; how many were new. `me` is this computer: a rebuild of the
    /// tables starts from the memory snapshot its key signed ([`own_trust`]) and folds only the operations after it.
    fn apply(&self, ops: &[MemOp], me: &Identity) -> Result<usize, String>;
}

impl OpLog for sequence_core::Store {
    fn device(&self) -> Result<String, String> {
        self.mem_device()
    }
    fn vector(&self) -> Result<BTreeMap<String, i64>, String> {
        self.mem_vector()
    }
    fn ops_since(&self, device: &str, after: i64) -> Result<Vec<MemOp>, String> {
        self.mem_ops_since(device, after)
    }
    fn apply(&self, ops: &[MemOp], me: &Identity) -> Result<usize, String> {
        own_trust(me, |t| self.mem_apply_with(ops, t))
    }
}

/// The trust for this computer's own memory snapshot: this machine's key only, checked as heads are (`verify`).
pub fn own_trust<T>(id: &Identity, f: impl FnOnce(&Trust) -> T) -> T {
    let key = id.key().to_hex();
    let check =
        |k: &str, m: &[u8], s: &[u8; 64]| KeyId::from_hex(k).is_some_and(|k| verify(&k, m, s));
    f(&Trust {
        key: &key,
        check: &check,
    })
}

/// Who is in the person's device circle (seq-peer's `Circle`), as this computer knows it now.
pub trait Members {
    fn is_member(&self, key: &KeyId) -> bool;
    /// Removed and not added again: its chain counts only up to its [`Members::mark`].
    fn was_removed(&self, key: &KeyId) -> bool;
    /// The member that named itself with this device id: the one key its heads may be signed by.
    fn device_key(&self, device: &str) -> Option<KeyId>;
    /// A removed computer's chain: the last operation (`seq`, hash) its removal saw.
    fn mark(&self, device: &str) -> Option<(i64, String)>;
}

impl Members for seq_peer::circle::Circle {
    fn is_member(&self, key: &KeyId) -> bool {
        seq_peer::circle::Circle::is_member(self, key)
    }
    fn was_removed(&self, key: &KeyId) -> bool {
        seq_peer::circle::Circle::was_removed(self, key)
    }
    fn device_key(&self, device: &str) -> Option<KeyId> {
        seq_peer::circle::Circle::device_key(self, device)
    }
    fn mark(&self, device: &str) -> Option<(i64, String)> {
        seq_peer::circle::Circle::mark(self, device).map(|m| (m.seq, m.hash.clone()))
    }
}

/// A snapshot of the circle: its members, the keys it removed, each member's device ids and the removed ones' marks.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Keys {
    pub members: HashSet<KeyId>,
    pub removed: HashSet<KeyId>,
    pub devices: HashMap<String, KeyId>,
    pub marks: HashMap<String, (i64, String)>,
}

impl Members for Keys {
    fn is_member(&self, key: &KeyId) -> bool {
        self.members.contains(key) && !self.removed.contains(key)
    }
    fn was_removed(&self, key: &KeyId) -> bool {
        self.removed.contains(key)
    }
    fn device_key(&self, device: &str) -> Option<KeyId> {
        self.devices
            .get(device)
            .copied()
            .filter(|k| self.is_member(k))
    }
    fn mark(&self, device: &str) -> Option<(i64, String)> {
        self.marks.get(device).cloned()
    }
}

/// What the engine keeps between runs: the signed heads of other devices' chains, to pass those chains on with their
/// origin's signatures. Only the heads a batch must end at are kept: two kept heads in a row span more than one batch
/// of operations, so a chain keeps about two heads per batch of its operations, however small the batches it came in.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct SyncState {
    #[serde(default)]
    pub heads: BTreeMap<String, Vec<Kept>>,
}

/// A head kept to pass a chain on with, and about how many bytes of operations lie since the head kept before it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Kept {
    pub head: SignedHead,
    pub bytes: usize,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Config {
    /// A batch is cut near this many bytes of operations, or this many operations.
    pub batch_bytes: usize,
    pub batch_ops: usize,
    /// Batches in flight to one computer before its receipts.
    pub window: usize,
    /// Operations taken from one computer before its offer is complete are applied at this many.
    pub apply_ops: usize,
    /// A connected computer whose Hello has not come is asked for it this often.
    pub ask_ms: i64,
}

impl Default for Config {
    fn default() -> Config {
        Config {
            batch_bytes: 256 * 1024,
            batch_ops: 1024,
            window: 8,
            apply_ops: 20_000,
            ask_ms: 3_000,
        }
    }
}

/// What the engine did, for the status line and tests.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize)]
pub struct SyncStats {
    pub frames_in: u64,
    pub frames_out: u64,
    /// Operations that arrived in batches of the current round.
    pub ops_in: u64,
    /// Of those, ones this computer held already (sent twice).
    pub ops_dup: u64,
    /// Operations the log took as new.
    pub ops_applied: u64,
    /// Frames refused: from outside the circle, malformed, a chain that does not check, a signer that is removed or not
    /// the device's; and a removed computer's operations that do not reach its mark.
    pub refused: u64,
    /// Batches and receipts of a round that is over (an old connection's).
    pub stale: u64,
    pub hellos: u64,
    pub errors: u64,
}

/// Where the sync with one computer of the circle stands (the Devices page's line for it).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PeerSync {
    pub key: KeyId,
    pub status: PeerSyncStatus,
    /// When the rounds with it last had nothing in flight (ms since 1970).
    pub synced_at: Option<i64>,
}

/// The one answer to how the sync with a computer stands now.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PeerSyncStatus {
    /// Not both rounds open, and not stuck.
    Offline,
    /// Both rounds open, batches to send or acknowledge, or taken and not applied yet.
    Busy,
    /// Both rounds open, nothing in flight.
    Synced,
    /// What it sent last was refused, or its rounds have not opened for [`STUCK_MS`].
    Stuck,
}

impl PeerSyncStatus {
    fn of(open: bool, busy: bool, stuck: bool) -> Self {
        match (stuck, open, busy) {
            (true, ..) => Self::Stuck,
            (false, false, _) => Self::Offline,
            (false, true, true) => Self::Busy,
            (false, true, false) => Self::Synced,
        }
    }

    /// The Devices page's word for it; none while it is not in a sync.
    pub fn word(self) -> Option<&'static str> {
        match self {
            Self::Offline => None,
            Self::Busy => Some("syncing"),
            Self::Synced => Some("synced"),
            Self::Stuck => Some("stuck"),
        }
    }
}

/// What one pump changed in the log.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Pumped {
    /// Operations applied.
    pub applied: usize,
    /// Notes they changed (at most 64), by uid.
    pub uids: Vec<String>,
}

/// One frame on the channel (JSON inside the sealed envelope).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "t", rename_all = "snake_case")]
pub enum Frame {
    /// What the sender holds; the receiver sends what is missing, in this round.
    Hello {
        round: u64,
        vector: BTreeMap<String, i64>,
        /// The sender has no Hello from the receiver (a frame can be lost on a connection that stays up): send one.
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        again: bool,
    },
    /// Operations of one device in `seq` order, ending at a head its device signed. `more`: the sender's offer goes on.
    Ops {
        round: u64,
        ops: Vec<MemOp>,
        head: SignedHead,
        more: bool,
    },
    /// The batch ending at `seq` of `device` arrived.
    Got {
        round: u64,
        device: String,
        seq: i64,
    },
}

/// Batches from one computer in the round this one opened with its Hello.
#[derive(Debug, Default)]
struct Inbound {
    round: u64,
    ready: Vec<MemOp>,
    heads: Vec<SignedHead>,
    /// The last `seq` waiting in `ready`, by device.
    have: BTreeMap<String, i64>,
}

/// What goes to one computer in the round its Hello opened.
#[derive(Debug, Default)]
struct Outbound {
    round: u64,
    /// The last `seq` of each device it holds or was sent.
    sent: BTreeMap<String, i64>,
    queue: VecDeque<Frame>,
    inflight: usize,
    /// When its window last moved (a batch went with none in flight, or a receipt came).
    moved: i64,
}

pub struct Engine {
    id: Identity,
    key: String,
    cfg: Config,
    state: SyncState,
    state_changed: bool,
    device: Option<String>,
    /// The log's vector as last read.
    held: BTreeMap<String, i64>,
    up: HashSet<KeyId>,
    inbound: HashMap<KeyId, Inbound>,
    outbound: HashMap<KeyId, Outbound>,
    nudged: bool,
    /// A member is up and the two rounds with it are not both open.
    half_open: bool,
    /// Batches refused because the circle did not name their device yet, by sender: asked again once it does.
    unnamed: Vec<(KeyId, String)>,
    /// Computers whose last batch was refused, since when each connected computer's rounds are not both open, and when
    /// each last had nothing in flight ([`Engine::peers`]).
    refused_by: HashSet<KeyId>,
    half_since: HashMap<KeyId, i64>,
    /// When each computer whose Hello has not come was last asked for it.
    asked: HashMap<KeyId, i64>,
    /// Asks about a stuck round with each computer since its rounds were last quiet: each doubles the wait for the next,
    /// so a slow link that loses nothing is not asked again behind its own batches for good.
    stuck_asks: HashMap<KeyId, u32>,
    synced_at: HashMap<KeyId, i64>,
    stats: SyncStats,
    last_error: Option<String>,
    /// Milliseconds since 1970: the system clock, or a test's own.
    clock: fn() -> i64,
}

fn plain(s: &str) -> bool {
    !s.is_empty() && s.len() <= 64 && s.chars().all(|c| c.is_ascii_alphanumeric())
}

fn now_ms() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_millis() as i64)
}

fn round_id() -> u64 {
    let mut b = [0u8; 8];
    let _ = getrandom::fill(&mut b);
    u64::from_le_bytes(b).max(1)
}

/// About the bytes an operation takes in a frame (its body is JSON inside JSON, so quotes are escaped).
fn size(o: &MemOp) -> usize {
    o.body.len() * 5 / 4 + 512
}

impl Engine {
    pub fn new(id: Identity, state: SyncState, cfg: Config) -> Engine {
        let key = id.key().to_hex();
        Engine {
            id,
            key,
            cfg,
            state,
            state_changed: false,
            device: None,
            held: BTreeMap::new(),
            up: HashSet::new(),
            inbound: HashMap::new(),
            outbound: HashMap::new(),
            nudged: false,
            half_open: false,
            unnamed: vec![],
            refused_by: HashSet::new(),
            half_since: HashMap::new(),
            asked: HashMap::new(),
            stuck_asks: HashMap::new(),
            synced_at: HashMap::new(),
            stats: SyncStats::default(),
            last_error: None,
            clock: now_ms,
        }
    }

    /// This computer's log grew (a note changed here): offer it to the computers in a round.
    pub fn nudge(&mut self) {
        self.nudged = true;
    }

    pub fn stats(&self) -> SyncStats {
        self.stats
    }

    pub fn last_error(&self) -> Option<&str> {
        self.last_error.as_deref()
    }

    pub fn state(&self) -> &SyncState {
        &self.state
    }

    /// The state to keep, once after each change.
    pub fn take_state(&mut self) -> Option<SyncState> {
        std::mem::take(&mut self.state_changed).then(|| self.state.clone())
    }

    /// Tests: read time from `clock`, so a slow link's timing is exact.
    #[cfg(test)]
    fn set_clock(&mut self, clock: fn() -> i64) {
        self.clock = clock;
    }

    /// Nothing waits to be sent, acknowledged or applied.
    pub fn settled(&self) -> bool {
        !self.nudged
            && self
                .outbound
                .values()
                .all(|o| o.queue.is_empty() && o.inflight == 0)
            && self.inbound.values().all(|i| i.ready.is_empty())
    }

    /// A computer of the circle is connected but the rounds with it are not both open yet (its Hello has not come, or
    /// this one's could not go): look again soon, as a sealed session that is still starting may need its retry.
    pub fn waiting(&self) -> bool {
        self.half_open
    }

    /// Computers in a round with this one (both ways).
    pub fn syncing(&self) -> Vec<KeyId> {
        let mut v: Vec<KeyId> = self
            .inbound
            .keys()
            .filter(|k| self.outbound.contains_key(k))
            .copied()
            .collect();
        v.sort();
        v
    }

    fn fail(&mut self, why: String) {
        self.stats.errors += 1;
        self.last_error = Some(why);
    }

    fn refuse(&mut self, why: String) {
        self.stats.refused += 1;
        self.last_error = Some(why);
    }

    /// Read what arrived, answer it, offer what changed here, and send within the window. Returns what the log took.
    pub fn pump(
        &mut self,
        t: &mut dyn Transport,
        log: &dyn OpLog,
        members: &dyn Members,
    ) -> Pumped {
        let mut out = Pumped::default();
        if self.device.is_none() {
            match log.device() {
                Ok(d) => self.device = Some(d),
                Err(e) => {
                    self.fail(e);
                    return out;
                }
            }
        }
        if self.nudged {
            self.refresh(log);
        }
        while let Some(r) = t.try_recv() {
            match r {
                Received::Link(LinkEvent::PeerUp(k)) => {
                    self.up.insert(k);
                }
                Received::Link(LinkEvent::PeerDown(k)) => {
                    self.up.remove(&k);
                    self.part(k, log, members, &mut out);
                }
                // Dial is unhealthy but frames stay queued: keep the peer in the circle.
                Received::Link(LinkEvent::PeerDegraded(_)) => {}
                Received::Link(LinkEvent::Down) => {
                    self.up.clear();
                    let all: Vec<KeyId> = self
                        .inbound
                        .keys()
                        .chain(self.outbound.keys())
                        .copied()
                        .collect();
                    for k in all {
                        self.part(k, log, members, &mut out);
                    }
                }
                Received::Link(LinkEvent::Up) => {}
                Received::Frame { from, bytes } => {
                    self.frame(from, &bytes, t, log, members, &mut out)
                }
            }
        }
        // The circle now names a device whose batches were refused: ask their sender again.
        let named: Vec<KeyId> = self
            .unnamed
            .iter()
            .filter(|(_, d)| members.device_key(d).is_some())
            .map(|(k, _)| *k)
            .collect();
        self.unnamed
            .retain(|(_, d)| members.device_key(d).is_none());
        for k in named {
            if self.inbound.contains_key(&k) {
                self.apply(k, log, members, &mut out);
                self.inbound.remove(&k);
                self.hello(k, t, log, false);
            }
        }
        // A member that is up and has no round gets a Hello; a computer that left the circle loses its rounds.
        let mut up: Vec<KeyId> = self.up.iter().copied().collect();
        up.sort();
        self.half_open = false;
        for k in up {
            if members.is_member(&k) && !members.was_removed(&k) {
                if !self.inbound.contains_key(&k) {
                    self.hello(k, t, log, false);
                }
                self.half_open |= !self.inbound.contains_key(&k) || !self.outbound.contains_key(&k);
            } else {
                self.inbound.remove(&k);
                self.outbound.remove(&k);
            }
        }
        if std::mem::take(&mut self.nudged) {
            self.refresh(log);
            let peers: Vec<KeyId> = self.outbound.keys().copied().collect();
            for k in peers {
                self.plan(k, log, members);
            }
        }
        self.flush(t);
        let now = (self.clock)();
        let up: Vec<KeyId> = self
            .up
            .iter()
            .filter(|k| members.is_member(k))
            .copied()
            .collect();
        self.half_since.retain(|k, _| up.contains(k));
        self.asked.retain(|k, _| up.contains(k));
        self.stuck_asks.retain(|k, _| up.contains(k));
        for k in up {
            match self.inbound.contains_key(&k) && self.outbound.contains_key(&k) {
                false => {
                    let since = *self.half_since.entry(k).or_insert(now);
                    let last = self.asked.get(&k).copied().unwrap_or(since);
                    if !self.outbound.contains_key(&k) && now - last >= self.cfg.ask_ms {
                        self.asked.insert(k, now);
                        self.apply(k, log, members, &mut out);
                        self.hello(k, t, log, true);
                    }
                }
                true if !self.busy(&k) => {
                    self.synced_at.insert(k, now);
                    self.stuck_asks.remove(&k);
                }
                true => {
                    // A batch or its receipt was lost while the connection stayed up: the window never moves again.
                    let asks = self.stuck_asks.get(&k).copied().unwrap_or(0);
                    let wait = self.cfg.ask_ms << asks.min(STUCK_ASKS_DOUBLE);
                    let stuck = self
                        .outbound
                        .get(&k)
                        .is_some_and(|o| o.inflight > 0 && now - o.moved >= wait);
                    let last = self.asked.get(&k).copied().unwrap_or(0);
                    if stuck && now - last >= wait {
                        self.asked.insert(k, now);
                        self.stuck_asks.insert(k, asks + 1);
                        self.apply(k, log, members, &mut out);
                        self.hello(k, t, log, true);
                    }
                }
            }
        }
        out
    }

    fn busy(&self, k: &KeyId) -> bool {
        self.outbound
            .get(k)
            .is_some_and(|o| !o.queue.is_empty() || o.inflight > 0)
            || self.inbound.get(k).is_some_and(|i| !i.ready.is_empty())
    }

    /// Each computer of the circle the sync has been with since it started: in a round now or not, busy, stuck, and
    /// when it last had nothing in flight.
    pub fn peers(&self) -> Vec<PeerSync> {
        let now = (self.clock)();
        let keys: BTreeSet<KeyId> = self
            .synced_at
            .keys()
            .chain(self.half_since.keys())
            .chain(self.refused_by.iter())
            .copied()
            .collect();
        keys.into_iter()
            .map(|k| PeerSync {
                key: k,
                status: PeerSyncStatus::of(
                    self.inbound.contains_key(&k) && self.outbound.contains_key(&k),
                    self.busy(&k),
                    self.refused_by.contains(&k)
                        || self.half_since.get(&k).is_some_and(|t| now - t >= STUCK_MS),
                ),
                synced_at: self.synced_at.get(&k).copied(),
            })
            .collect()
    }

    fn refresh(&mut self, log: &dyn OpLog) {
        match log.vector() {
            Ok(v) => self.held = v,
            Err(e) => self.fail(e),
        }
    }

    fn send(&mut self, t: &mut dyn Transport, k: KeyId, f: &Frame) -> Result<(), TransportError> {
        let bytes = crate::json_to_vec(f).map_err(|_| TransportError::Closed)?;
        t.send(&Route::Peer(k), bytes)?;
        self.stats.frames_out += 1;
        Ok(())
    }

    /// Open a round with `k`: this computer's vector, after taking what is waiting.
    fn hello(&mut self, k: KeyId, t: &mut dyn Transport, log: &dyn OpLog, again: bool) {
        self.refresh(log);
        let round = round_id();
        let f = Frame::Hello {
            round,
            vector: self.held.clone(),
            again,
        };
        if self.send(t, k, &f).is_ok() {
            self.stats.hellos += 1;
            self.inbound.insert(
                k,
                Inbound {
                    round,
                    ..Inbound::default()
                },
            );
        }
    }

    /// `k` went away: take what came from it, and its rounds end.
    fn part(&mut self, k: KeyId, log: &dyn OpLog, members: &dyn Members, out: &mut Pumped) {
        self.apply(k, log, members, out);
        self.inbound.remove(&k);
        self.outbound.remove(&k);
        self.refused_by.remove(&k);
    }

    fn frame(
        &mut self,
        from: KeyId,
        bytes: &[u8],
        t: &mut dyn Transport,
        log: &dyn OpLog,
        members: &dyn Members,
        out: &mut Pumped,
    ) {
        self.stats.frames_in += 1;
        if !members.is_member(&from) || members.was_removed(&from) {
            return self.refuse(format!(
                "A sync frame from {} (not in the circle).",
                from.short()
            ));
        }
        let Ok(f) = crate::json_from_slice::<Frame>(bytes) else {
            return self.refuse(format!(
                "A sync frame from {} that does not read.",
                from.short()
            ));
        };
        match f {
            Frame::Hello {
                round,
                vector,
                again,
            } => {
                let ok = vector.len() <= MAX_DEVICES
                    && vector
                        .iter()
                        .all(|(d, s)| plain(d) && d != LOCAL && *s >= 0);
                if !ok {
                    return self.refuse(format!(
                        "A vector from {} that does not read.",
                        from.short()
                    ));
                }
                self.outbound.insert(
                    from,
                    Outbound {
                        round,
                        sent: vector,
                        ..Outbound::default()
                    },
                );
                self.refresh(log);
                self.plan(from, log, members);
                if again {
                    self.apply(from, log, members, out);
                    self.inbound.remove(&from);
                    self.hello(from, t, log, false);
                }
            }
            Frame::Got { round, .. } => match self.outbound.get_mut(&from) {
                Some(o) if o.round == round => {
                    o.inflight = o.inflight.saturating_sub(1);
                    o.moved = (self.clock)();
                }
                _ => self.stats.stale += 1,
            },
            Frame::Ops {
                round,
                ops,
                head,
                more,
            } => self.ops(from, round, ops, head, more, t, log, members, out),
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn ops(
        &mut self,
        from: KeyId,
        round: u64,
        ops: Vec<MemOp>,
        head: SignedHead,
        more: bool,
        t: &mut dyn Transport,
        log: &dyn OpLog,
        members: &dyn Members,
        out: &mut Pumped,
    ) {
        if self.inbound.get(&from).is_none_or(|i| i.round != round) {
            self.stats.stale += 1;
            return;
        }
        let mut ops = ops;
        let marked = match self.check(from, &ops, &head, members) {
            Ok(m) => m,
            Err(why) => {
                // Refused, but received: the sender's window moves on.
                if let Some(o) = ops.last() {
                    let (device, seq) = (o.device.clone(), o.seq);
                    let unnamed =
                        members.device_key(&device).is_none() && members.mark(&device).is_none();
                    if unnamed && !self.unnamed.contains(&(from, device.clone())) {
                        self.unnamed.push((from, device.clone()));
                    }
                    let _ = self.send(t, from, &Frame::Got { round, device, seq });
                }
                self.refuse(format!("A batch from {}: {why}", from.short()));
                self.refused_by.insert(from);
                if !more {
                    self.apply(from, log, members, out);
                }
                return;
            }
        };
        self.refused_by.remove(&from);
        // A removed computer's chain counts up to its mark.
        if let Some(m) = marked {
            ops.retain(|o| o.seq <= m);
        }
        let d = ops[0].device.clone();
        let last = ops[ops.len() - 1].seq;
        let have = {
            let i = &self.inbound[&from];
            let held = self.held.get(&d).copied().unwrap_or(0);
            held.max(i.have.get(&d).copied().unwrap_or(0))
        };
        let dup = ops.iter().filter(|o| o.seq <= have).count();
        self.stats.ops_in += ops.len() as u64;
        self.stats.ops_dup += dup as u64;
        let fresh: Vec<MemOp> = ops.into_iter().filter(|o| o.seq > have).collect();
        if fresh.first().is_some_and(|o| o.seq != have + 1) {
            // Something in between was lost: take what came, and ask again from what is held.
            self.fail(format!(
                "A batch from {} skipped operations of device {d}: asked again.",
                from.short()
            ));
            self.apply(from, log, members, out);
            self.inbound.remove(&from);
            return self.hello(from, t, log, false);
        }
        if let Some(i) = self.inbound.get_mut(&from) {
            if !fresh.is_empty() {
                i.have.insert(d.clone(), last);
                i.ready.extend(fresh);
                if marked.is_none() {
                    i.heads.push(head);
                }
            }
        }
        // It holds these: never offer them back to it.
        if let Some(o) = self.outbound.get_mut(&from) {
            let s = o.sent.entry(d.clone()).or_default();
            *s = (*s).max(last);
        }
        let _ = self.send(
            t,
            from,
            &Frame::Got {
                round,
                device: d,
                seq: last,
            },
        );
        let full = self.inbound[&from].ready.len() >= self.cfg.apply_ops;
        if !more || full {
            self.apply(from, log, members, out);
        }
    }

    /// A batch checks on its own: one device's operations in a chain, ending at a head signed by the member the circle
    /// names with this device id. A batch its own device sends came over a channel that authenticated that device: its
    /// signature is for the computers it is passed on to, who check it. A removed computer's chain is checked by its
    /// mark instead (returned: the operations after it are dropped, the rest taken only with the operation it names).
    fn check(
        &self,
        from: KeyId,
        ops: &[MemOp],
        head: &SignedHead,
        members: &dyn Members,
    ) -> Result<Option<i64>, String> {
        let (Some(first), Some(last)) = (ops.first(), ops.last()) else {
            return Err("no operations".into());
        };
        if ops.len() > MAX_BATCH_OPS {
            return Err("too many operations".into());
        }
        let d = &first.device;
        if d == LOCAL || !plain(d) || ops.iter().any(|o| o.device != *d) {
            return Err("not one device's chain".into());
        }
        if ops
            .windows(2)
            .any(|w| w[1].seq != w[0].seq + 1 || w[1].prev_hash != w[0].hash)
        {
            return Err(format!("the operations of device {d} do not chain"));
        }
        if let Some((m, _)) = members.mark(d) {
            return match first.seq > m {
                true => Err(format!(
                    "the operations of device {d} were made after its removal"
                )),
                false => Ok(Some(m)),
            };
        }
        let want = Head {
            device: d.clone(),
            seq: last.seq,
            hash: last.hash.clone(),
        };
        if head.head != want {
            return Err(format!("the head of device {d} is not its last operation"));
        }
        let key = KeyId::from_hex(&head.key).ok_or("a signer key that does not read")?;
        if members.was_removed(&key) {
            return Err(format!(
                "the chain of device {d} is signed by a removed device"
            ));
        }
        match members.device_key(d) {
            None => return Err(format!("device {d} is not in the circle")),
            Some(k) if k != key => {
                return Err(format!(
                    "the chain of device {d} is signed by another device's key"
                ))
            }
            Some(_) => {}
        }
        if key != from {
            head.verify(
                |k| KeyId::from_hex(k).is_some_and(|k| members.is_member(&k)),
                |k, m, s| KeyId::from_hex(k).is_some_and(|k| verify(&k, m, s)),
            )?;
        }
        Ok(None)
    }

    /// Take what came from `k` in one call to the log, and keep the heads of what is now held to pass it on. A removed
    /// computer's operations go in only with the one its mark names: the hashes chain them to it.
    fn apply(&mut self, k: KeyId, log: &dyn OpLog, members: &dyn Members, out: &mut Pumped) {
        let Some(i) = self.inbound.get_mut(&k) else {
            return;
        };
        if i.ready.is_empty() {
            return;
        }
        let mut ready = std::mem::take(&mut i.ready);
        let heads = std::mem::take(&mut i.heads);
        i.have.clear();
        let marked: BTreeSet<String> = ready
            .iter()
            .filter(|o| members.mark(&o.device).is_some())
            .map(|o| o.device.clone())
            .collect();
        for d in marked {
            let Some((m, hash)) = members.mark(&d) else {
                continue;
            };
            if !ready
                .iter()
                .any(|o| o.device == d && o.seq == m && o.hash == hash)
            {
                ready.retain(|o| o.device != d);
                self.refused_by.insert(k);
                self.refuse(format!(
                    "The chain of removed device {d} from {} does not reach its mark.",
                    k.short()
                ));
            }
        }
        if ready.is_empty() {
            return self.refresh(log);
        }
        match log.apply(&ready, &self.id) {
            Ok(n) => {
                self.stats.ops_applied += n as u64;
                out.applied += n;
                if n > 0 {
                    for o in &ready {
                        if out.uids.len() < MAX_UIDS && !out.uids.contains(&o.uid) {
                            out.uids.push(o.uid.clone());
                        }
                    }
                    // Pass it on to the other computers in a round.
                    self.nudged = true;
                }
            }
            Err(e) => self.fail(format!(
                "The batches from {} were not taken: {e}",
                k.short()
            )),
        }
        self.refresh(log);
        for h in heads {
            let (d, seq) = (h.head.device.clone(), h.head.seq);
            if self.held.get(&d).copied().unwrap_or(0) < seq {
                continue;
            }
            let v = self.state.heads.entry(d.clone()).or_default();
            let prev = v.last().map_or(0, |k| k.head.head.seq);
            if seq <= prev {
                continue;
            }
            let mut bytes: usize = ready
                .iter()
                .filter(|o| o.device == d && o.seq > prev && o.seq <= seq)
                .map(size)
                .sum();
            // The head before it is not needed when one batch spans both.
            let before = v.len().checked_sub(2).map_or(0, |i| v[i].head.head.seq);
            if v.last().is_some_and(|p| {
                p.bytes + bytes <= self.cfg.batch_bytes
                    && (seq - before) as usize <= self.cfg.batch_ops
            }) {
                bytes += v.pop().map_or(0, |p| p.bytes);
            }
            v.push(Kept { head: h, bytes });
            self.state_changed = true;
        }
    }

    /// Queue for `k` what this computer holds past what `k` has: its own chain signed now, other chains up to the last
    /// head their devices signed, each cut into batches that end at a signed head, and a removed computer's chain up to
    /// its mark (checked by the mark, so cut anywhere).
    fn plan(&mut self, k: KeyId, log: &dyn OpLog, members: &dyn Members) {
        let Some(round) = self.outbound.get(&k).map(|o| o.round) else {
            return;
        };
        let me = self.device.clone().unwrap_or_default();
        let held = self.held.clone();
        let mut frames = vec![];
        for (d, &top_held) in &held {
            if d == LOCAL {
                continue;
            }
            let sent = self.outbound[&k].sent.get(d).copied().unwrap_or(0);
            let mine = *d == me;
            let mark = members.mark(d).map(|(m, _)| m).filter(|_| !mine);
            let cuts: BTreeSet<i64> = match mine || mark.is_some() {
                true => BTreeSet::new(),
                false => self
                    .state
                    .heads
                    .get(d)
                    .into_iter()
                    .flatten()
                    .map(|k| k.head.head.seq)
                    .filter(|s| *s <= top_held)
                    .collect(),
            };
            let top = match (mine, mark) {
                (true, _) => top_held,
                // Less than the mark cannot be checked by it.
                (false, Some(m)) if top_held >= m => m,
                (false, Some(_)) => 0,
                (false, None) => cuts.last().copied().unwrap_or(0),
            };
            if top <= sent {
                continue;
            }
            let ops: Vec<MemOp> = match log.ops_since(d, sent) {
                Ok(v) => v.into_iter().take_while(|o| o.seq <= top).collect(),
                Err(e) => {
                    self.fail(e);
                    continue;
                }
            };
            if ops.first().is_none_or(|o| o.seq != sent + 1)
                || ops.last().is_none_or(|o| o.seq != top)
            {
                self.fail(format!("The log's chain of device {d} has a gap."));
                continue;
            }
            let anywhere = mine || mark.is_some();
            for batch in self.batches(ops, if anywhere { None } else { Some(&cuts) }) {
                let last = &batch[batch.len() - 1];
                let at = Head {
                    device: d.clone(),
                    seq: last.seq,
                    hash: last.hash.clone(),
                };
                let head = match (mine, mark) {
                    (true, _) => at.sign(&self.key, |m| self.id.sign(m)),
                    (false, Some(_)) => SignedHead {
                        head: at,
                        key: String::new(),
                        sig: String::new(),
                    },
                    (false, None) => match self.state.heads.get(d).and_then(|v| {
                        v.binary_search_by_key(&last.seq, |k| k.head.head.seq)
                            .ok()
                            .map(|i| v[i].head.clone())
                    }) {
                        Some(h) => h,
                        None => break,
                    },
                };
                frames.push(Frame::Ops {
                    round,
                    ops: batch,
                    head,
                    more: true,
                });
            }
            if let Some(o) = self.outbound.get_mut(&k) {
                o.sent.insert(d.clone(), top);
            }
        }
        let Some(o) = self.outbound.get_mut(&k) else {
            return;
        };
        o.queue.extend(frames);
        // The offer is complete at its last batch: the receiver takes it all then.
        let n = o
            .queue
            .iter()
            .filter(|f| matches!(f, Frame::Ops { .. }))
            .count();
        let mut seen = 0;
        for f in o.queue.iter_mut() {
            if let Frame::Ops { more, .. } = f {
                seen += 1;
                *more = seen < n;
            }
        }
    }

    /// Cut a run of one device's operations into batches near the budget, each ending where a cut is allowed (every
    /// operation of this computer's own chain, `cuts` of another's).
    fn batches(&self, ops: Vec<MemOp>, cuts: Option<&BTreeSet<i64>>) -> Vec<Vec<MemOp>> {
        let (mut out, mut cur, mut bytes, mut cut) = (vec![], vec![], 0usize, 0usize);
        for o in ops {
            bytes += size(&o);
            let seq = o.seq;
            cur.push(o);
            if cuts.is_none_or(|c| c.contains(&seq)) {
                cut = cur.len();
            }
            if (bytes >= self.cfg.batch_bytes || cur.len() >= self.cfg.batch_ops) && cut > 0 {
                let rest = cur.split_off(cut);
                out.push(std::mem::replace(&mut cur, rest));
                bytes = cur.iter().map(size).sum();
                cut = 0;
            }
        }
        if !cur.is_empty() {
            out.push(cur);
        }
        out
    }

    /// Send what is queued, within each computer's window.
    fn flush(&mut self, t: &mut dyn Transport) {
        let mut peers: Vec<KeyId> = self.outbound.keys().copied().collect();
        peers.sort();
        for k in peers {
            while let Some(o) = self.outbound.get_mut(&k) {
                if o.inflight >= self.cfg.window.max(1) {
                    break;
                }
                let Some(f) = o.queue.pop_front() else { break };
                match self.send(t, k, &f) {
                    Ok(()) => {
                        if let Some(o) = self.outbound.get_mut(&k) {
                            if o.inflight == 0 {
                                o.moved = (self.clock)();
                            }
                            o.inflight += 1;
                        }
                    }
                    Err(TransportError::TooLarge) => {
                        self.fail("A sync batch was too large to send.".into());
                    }
                    Err(_) => {
                        if let Some(o) = self.outbound.get_mut(&k) {
                            o.queue.push_front(f);
                        }
                        break;
                    }
                }
            }
        }
    }
}

#[allow(dead_code)] // some crates only call it under a feature or a test
pub(crate) fn json_to_string<T: serde::Serialize + ?Sized>(t: &T) -> serde_json::Result<String> {
    serde_json::to_string(&serde_json::to_value(t)?)
}

#[allow(dead_code)] // some crates only call it under a feature or a test
pub(crate) fn json_to_vec<T: serde::Serialize + ?Sized>(t: &T) -> serde_json::Result<Vec<u8>> {
    serde_json::to_vec(&serde_json::to_value(t)?)
}

#[allow(dead_code)] // some crates only call it under a feature or a test
pub(crate) fn json_to_vec_pretty<T: serde::Serialize + ?Sized>(
    t: &T,
) -> serde_json::Result<Vec<u8>> {
    serde_json::to_vec_pretty(&serde_json::to_value(t)?)
}

#[allow(dead_code)] // some crates only call it under a feature or a test
pub(crate) fn json_to_string_pretty<T: serde::Serialize + ?Sized>(
    t: &T,
) -> serde_json::Result<String> {
    serde_json::to_string_pretty(&serde_json::to_value(t)?)
}

#[allow(dead_code)] // some crates only call it under a feature or a test
pub(crate) fn json_from_slice<T: serde::de::DeserializeOwned>(b: &[u8]) -> serde_json::Result<T> {
    serde_json::from_value(serde_json::from_slice(b)?)
}

#[cfg(test)]
mod tests;
