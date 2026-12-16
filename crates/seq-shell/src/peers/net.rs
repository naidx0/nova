//! What the glue needs from the network, and an in-memory network of machines for tests.
//!
//! [`Net`] is the shape of `seq_peer::iroh::IrohNode` (one endpoint per machine, keyed by the machine key): named
//! channels (each chat, and `"social"`), an allow list that closes strangers' connections before a single frame, kept
//! connections to chat hosts, and a code's rendezvous. The app's real one is `IrohNet` (feature `peers`); [`MemNet`]
//! gives several machines in one process the same rules, so the whole flow is tested without internet.
use seq_peer::code::Code;
use seq_peer::codes::{RedeemReply, RedeemStep};
use seq_peer::id::KeyId;
use seq_peer::transport::{
    LinkEvent, LinkStatus, PeerAddr, Received, RelayHealth, Route, Rung, Transport, TransportError,
    Wake,
};
use sequence_core::sync::Mutex;
use serde::Serialize;
use std::collections::{HashMap, HashSet, VecDeque};
use std::sync::{mpsc, Arc};

/// The redeem steps and replies the glue accepts, like the iroh transport's cap.
pub const MAX_REDEEM_FRAME: usize = 64 * 1024;
/// A channel's name: a chat id or `"social"` (the iroh transport's limit).
pub const MAX_CHANNEL: usize = 64;

/// A step a joiner sent to one of this machine's codes; answer it with the code book's reply.
pub struct RedeemCall {
    pub rendezvous: KeyId,
    pub from: KeyId,
    pub step: RedeemStep,
    pub answer: Box<dyn FnOnce(RedeemReply) + Send>,
}

/// A step this machine sent to someone else's code.
pub trait RedeemPoll: Send {
    /// The answer, once it is there.
    fn poll(&mut self) -> Option<Result<RedeemReply, String>>;
}

/// A code's rendezvous while it is open; dropping it closes it.
pub trait CodeOpen: Send {
    fn rendezvous(&self) -> KeyId;
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize)]
pub struct NetStats {
    pub frames_in: u64,
    pub frames_out: u64,
    pub dropped_in: u64,
    pub refused: u64,
    pub dials: u64,
    pub dial_failures: u64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct PeerLinkView {
    pub key: KeyId,
    pub direct: bool,
    pub rung: Option<Rung>,
    pub connections: usize,
}

pub trait Net: Send {
    fn key(&self) -> KeyId;
    fn status(&self) -> LinkStatus;
    fn addr(&self) -> Option<PeerAddr>;
    fn relay(&self) -> Option<String> {
        self.addr().and_then(|a| a.relay)
    }
    /// Every relay of this machine's list and how it is doing.
    fn relay_list(&self) -> Vec<RelayHealth> {
        vec![]
    }
    fn relay_hint(&self) -> u8;
    /// Relays are on (a list of them is configured): a code waits for a hint, or the other computer cannot find it.
    fn relays_on(&self) -> bool {
        false
    }
    fn channel(&self, name: &str) -> Result<Box<dyn Transport>, String>;
    fn allow(&self, k: KeyId);
    fn forbid(&self, k: &KeyId);
    fn is_allowed(&self, k: &KeyId) -> bool;
    fn add_addr(&self, k: KeyId, a: PeerAddr);
    fn keep(&self, k: KeyId);
    fn unkeep(&self, k: &KeyId);
    /// Keep the channel `name` to `keys` (the `sync` channel to the device circle): frames from others are dropped and
    /// nothing is sent to them, though they stay connected for chats. Called again, the set is replaced.
    fn restrict(&self, _name: &str, _keys: Vec<KeyId>) {}
    fn open_code(&self, code: &Code) -> Box<dyn CodeOpen>;
    fn next_redeem(&self) -> Option<RedeemCall>;
    fn redeem(&self, code: &Code, hint: Option<PeerAddr>, step: &RedeemStep)
        -> Box<dyn RedeemPoll>;
    fn peers(&self) -> Vec<PeerLinkView>;
    fn last_error(&self) -> Option<String>;
    fn stats(&self) -> NetStats;
    /// Notifications for inbound traffic and link changes, when the backend supports them.
    fn wake(&self) -> Option<Wake> {
        None
    }
    /// Timers (the in-memory network redials kept machines here; iroh does it on its own thread).
    fn tick(&self) {}
    /// Reset dial backoffs and immediately probe degraded/kept peers after OS sleep/wake or network change.
    /// Returns `true` when the transport supports wake-redial and triggered a probe.
    fn wake_redial(&self) -> bool {
        false
    }
    /// The home router's port mapping (`PeersSettings::port_mapping`): `{ external, last_error }`, or `null` when
    /// there is none.
    fn mapping(&self) -> serde_json::Value {
        serde_json::Value::Null
    }
    /// The `seq-relay` WebSocket this machine joins as a companion path to its device circle (`ws_net.rs`), or none.
    /// Called again, the relay, room or members are replaced; a network without one ignores it.
    fn ws_relay(&self, _relay: Option<WsRelay>) {}
}

/// A `seq-relay` room on one relay: the device circle's room, and the circle's computers this one takes frames from
/// and sends to there (nobody else in the room is heard).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WsRelay {
    /// `wss://`, or `ws://` to this computer only.
    pub url: String,
    pub room: String,
    pub members: Vec<KeyId>,
}

/// A boxed transport is a transport (so a channel can be wrapped in `seq_peer::Sealed`).
pub struct Chan(pub Box<dyn Transport>);

impl Transport for Chan {
    fn local(&self) -> KeyId {
        self.0.local()
    }
    fn send(&mut self, to: &Route, bytes: Vec<u8>) -> Result<(), TransportError> {
        self.0.send(to, bytes)
    }
    fn try_recv(&mut self) -> Option<Received> {
        self.0.try_recv()
    }
    fn status(&self) -> LinkStatus {
        self.0.status()
    }
    fn wake(&self) -> Option<Wake> {
        self.0.wake()
    }
}

/// Plaintext frames a machine sent, recorded above the sealing layer (tests: what a peer would read).
pub type Tap = Arc<Mutex<Vec<(String, Vec<u8>)>>>;

/// Tests: the plaintext frames a machine's channel answers offline instead of sending, by channel name and frame.
#[cfg(test)]
pub type Refuse = Arc<dyn Fn(&str, &[u8]) -> bool + Send + Sync>;

/// A transport that records what goes out through it (above sealing), for tests.
pub struct Tapped<T: Transport> {
    pub inner: T,
    pub name: String,
    pub tap: Tap,
    #[cfg(test)]
    pub refuse: Option<Refuse>,
}

impl<T: Transport> Transport for Tapped<T> {
    fn local(&self) -> KeyId {
        self.inner.local()
    }
    fn send(&mut self, to: &Route, bytes: Vec<u8>) -> Result<(), TransportError> {
        if let Ok(mut t) = self.tap.lock() {
            t.push((self.name.clone(), bytes.clone()));
        }
        #[cfg(test)]
        if self.refuse.as_ref().is_some_and(|r| r(&self.name, &bytes)) {
            return Err(TransportError::Offline);
        }
        self.inner.send(to, bytes)
    }
    fn try_recv(&mut self) -> Option<Received> {
        self.inner.try_recv()
    }
    fn status(&self) -> LinkStatus {
        self.inner.status()
    }
    fn wake(&self) -> Option<Wake> {
        self.inner.wake()
    }
}

// ---------------------------------------------------------------------------------------------------------------
// No network at all: what a machine runs before its person uses peer chats (nothing is announced to any relay).

struct OfflineChan(KeyId);

impl Transport for OfflineChan {
    fn local(&self) -> KeyId {
        self.0
    }
    fn send(&mut self, _to: &Route, _bytes: Vec<u8>) -> Result<(), TransportError> {
        Err(TransportError::Offline)
    }
    fn try_recv(&mut self) -> Option<Received> {
        None
    }
    fn status(&self) -> LinkStatus {
        LinkStatus::Offline
    }
}

struct NoCode(KeyId);
impl CodeOpen for NoCode {
    fn rendezvous(&self) -> KeyId {
        self.0
    }
}

struct NoAnswer;
impl RedeemPoll for NoAnswer {
    fn poll(&mut self) -> Option<Result<RedeemReply, String>> {
        Some(Err("peer chats are not started on this machine yet".into()))
    }
}

/// A network that sends and receives nothing: no endpoint, no relay, no address. The app starts the real one only
/// once the person uses peer chats (they acknowledge the risk notice, redeem a code, or already have friends or chats).
pub struct OfflineNet(pub KeyId);

impl Net for OfflineNet {
    fn key(&self) -> KeyId {
        self.0
    }
    fn status(&self) -> LinkStatus {
        LinkStatus::Offline
    }
    fn addr(&self) -> Option<PeerAddr> {
        None
    }
    fn relay_hint(&self) -> u8 {
        0
    }
    fn channel(&self, _name: &str) -> Result<Box<dyn Transport>, String> {
        Ok(Box::new(OfflineChan(self.0)))
    }
    fn allow(&self, _k: KeyId) {}
    fn forbid(&self, _k: &KeyId) {}
    fn is_allowed(&self, _k: &KeyId) -> bool {
        false
    }
    fn add_addr(&self, _k: KeyId, _a: PeerAddr) {}
    fn keep(&self, _k: KeyId) {}
    fn unkeep(&self, _k: &KeyId) {}
    fn open_code(&self, code: &Code) -> Box<dyn CodeOpen> {
        Box::new(NoCode(code.rendezvous_key()))
    }
    fn next_redeem(&self) -> Option<RedeemCall> {
        None
    }
    fn redeem(
        &self,
        _code: &Code,
        _hint: Option<PeerAddr>,
        _step: &RedeemStep,
    ) -> Box<dyn RedeemPoll> {
        Box::new(NoAnswer)
    }
    fn peers(&self) -> Vec<PeerLinkView> {
        vec![]
    }
    fn last_error(&self) -> Option<String> {
        None
    }
    fn stats(&self) -> NetStats {
        NetStats::default()
    }
}

// ---------------------------------------------------------------------------------------------------------------
// The in-memory network.

/// Frames waiting in one channel before new ones are dropped (the sessions resend).
const CHANNEL_QUEUE: usize = 4096;

#[derive(Default)]
struct Node {
    online: bool,
    allowed: HashSet<KeyId>,
    kept: HashSet<KeyId>,
    channels: HashMap<String, VecDeque<Received>>,
    /// Channels kept to some machines (as `IrohNode::restrict`).
    restricted: HashMap<String, HashSet<KeyId>>,
    redeems: VecDeque<RedeemCall>,
    stats: NetStats,
    last_error: Option<String>,
    /// Bumped each time the machine starts, so channels of an old run go dead.
    gen: u64,
    /// Rung for what arrives here only (a frame for one of its channels, its own link changes), as iroh's node rings.
    wake: Wake,
    /// Tests ([`MemNetwork::by_address`]): the machines this one was given an address for since it started; it dials
    /// only those, as an iroh node with no lookup service does. `None`: it reaches anyone.
    known: Option<HashSet<KeyId>>,
}

#[derive(Default)]
struct World {
    nodes: HashMap<KeyId, Node>,
    /// Unordered pairs of connected machines.
    conns: HashSet<(KeyId, KeyId)>,
    /// Tests: pairs cut ([`MemNetwork::cut`]): neither dials the other until [`MemNetwork::mend`].
    cut: HashSet<(KeyId, KeyId)>,
    /// Tests: frames still to be lost on the way, by sender, receiver and channel ([`MemNetwork::lose`]).
    lose: HashMap<(KeyId, KeyId, String), usize>,
    /// Tests: sealed data frames still to be lost on the way ([`MemNetwork::lose_data`]).
    lose_data: HashMap<(KeyId, KeyId, String), usize>,
    /// Tests: frames still to be answered `Offline` with the link up, by sender, receiver and channel
    /// ([`MemNetwork::refuse`]).
    refuse: HashMap<(KeyId, KeyId, String), usize>,
    /// Tests: a frame for a machine cut off is taken and lost, not refused ([`MemNetwork::takes_cut`]).
    takes_cut: bool,
    /// A code's rendezvous key to the machine that opened it.
    codes: HashMap<KeyId, KeyId>,
    /// Tests: relays on, with this machine's hint once it reached one (0: not yet). `None`: relays off.
    relay: Option<u8>,
}

fn pair(a: KeyId, b: KeyId) -> (KeyId, KeyId) {
    if a <= b {
        (a, b)
    } else {
        (b, a)
    }
}

impl World {
    fn broadcast(&mut self, to: KeyId, ev: LinkEvent) {
        if let Some(n) = self.nodes.get_mut(&to) {
            for q in n.channels.values_mut() {
                if q.len() < CHANNEL_QUEUE {
                    q.push_back(Received::Link(ev.clone()));
                }
            }
            n.wake.notify();
        }
    }

    fn wake(&self, key: &KeyId) -> Option<Wake> {
        self.nodes.get(key).map(|n| n.wake.clone())
    }

    fn connected(&self, a: KeyId, b: KeyId) -> bool {
        self.conns.contains(&pair(a, b))
    }

    /// `a` dials `b`: up when `b` is online and lets `a` in (only incoming connections are checked, as in iroh).
    fn dial(&mut self, a: KeyId, b: KeyId) -> bool {
        if a == b || self.connected(a, b) {
            return a != b;
        }
        if self.cut.contains(&pair(a, b)) {
            return false;
        }
        if let Some(n) = self.nodes.get_mut(&a) {
            n.stats.dials += 1;
            if n.known.as_ref().is_some_and(|k| !k.contains(&b)) {
                n.stats.dial_failures += 1;
                n.last_error = Some("no address for the other machine".into());
                return false;
            }
        }
        let ok = self
            .nodes
            .get(&b)
            .is_some_and(|n| n.online && n.allowed.contains(&a));
        if !ok {
            let online = self.nodes.get(&b).is_some_and(|n| n.online);
            if let Some(n) = self.nodes.get_mut(&b) {
                if online {
                    n.stats.refused += 1;
                }
            }
            if let Some(n) = self.nodes.get_mut(&a) {
                n.stats.dial_failures += 1;
                n.last_error = Some(if online {
                    "the other machine does not let this one in".into()
                } else {
                    "cannot reach the other machine".into()
                });
            }
            return false;
        }
        self.conns.insert(pair(a, b));
        self.broadcast(a, LinkEvent::PeerUp(b));
        self.broadcast(b, LinkEvent::PeerUp(a));
        true
    }

    fn drop_conn(&mut self, a: KeyId, b: KeyId) {
        if self.conns.remove(&pair(a, b)) {
            self.broadcast(a, LinkEvent::PeerDown(b));
            self.broadcast(b, LinkEvent::PeerDown(a));
        }
    }
}

/// Several machines on one in-memory network (tests and the app with no transport built in).
#[derive(Clone, Default)]
pub struct MemNetwork {
    world: Arc<Mutex<World>>,
}

impl MemNetwork {
    pub fn new() -> MemNetwork {
        MemNetwork::default()
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, World> {
        self.world.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Start the machine with this key on the network (again: an old run's channels go dead).
    pub fn join(&self, key: KeyId) -> MemNet {
        let mut w = self.lock();
        let n = w.nodes.entry(key).or_default();
        n.online = true;
        n.gen += 1;
        n.channels.clear();
        n.redeems.clear();
        // A machine that starts again has forgotten every address it was given.
        if let Some(k) = n.known.as_mut() {
            k.clear();
        }
        let gen = n.gen;
        MemNet {
            net: self.clone(),
            key,
            gen,
        }
    }

    /// Tests: the machine `key` dials only machines it was given an address for ([`Net::add_addr`]) since it started,
    /// as a real node does; a machine that dials it is reached either way.
    pub fn by_address(&self, key: KeyId) {
        if let Some(n) = self.lock().nodes.get_mut(&key) {
            n.known.get_or_insert_with(HashSet::new);
        }
    }

    /// Tests: relays on, with `hint` the relay every machine here has reached (0: none reached yet); `None` is off.
    pub fn set_relay(&self, hint: Option<u8>) {
        self.lock().relay = hint;
    }

    /// Tests: the link between `a` and `b` drops, as a network fault would (each hears it); sending on it fails until
    /// [`MemNetwork::mend`].
    pub fn cut(&self, a: KeyId, b: KeyId) {
        let mut w = self.lock();
        w.cut.insert(pair(a, b));
        w.drop_conn(a, b);
    }

    /// Tests: the link between `a` and `b` drops (each hears it), and the next frame either sends dials it again.
    pub fn drop_link(&self, a: KeyId, b: KeyId) {
        self.lock().drop_conn(a, b);
    }

    /// Tests: `a` dials `b` again after [`MemNetwork::cut`]; whether they are linked.
    pub fn mend(&self, a: KeyId, b: KeyId) -> bool {
        let mut w = self.lock();
        w.cut.remove(&pair(a, b));
        w.dial(a, b)
    }

    /// Tests: the next `n` frames `from` sends to `to` on channel `name` are lost on the way (each send goes).
    pub fn lose(&self, from: KeyId, to: KeyId, name: &str, n: usize) {
        self.lock().lose.insert((from, to, name.into()), n);
    }

    /// Tests: the next `n` sealed data frames `from` sends to `to` on channel `name` are lost on the way (each send
    /// goes); handshakes and resets pass.
    pub fn lose_data(&self, from: KeyId, to: KeyId, name: &str, n: usize) {
        self.lock().lose_data.insert((from, to, name.into()), n);
    }

    /// Tests: sealed data frames [`MemNetwork::lose_data`] has still to lose.
    pub fn losing_data(&self, from: KeyId, to: KeyId, name: &str) -> usize {
        let w = self.lock();
        w.lose_data
            .get(&(from, to, name.into()))
            .copied()
            .unwrap_or(0)
    }

    /// Tests: the next `n` frames `from` sends to `to` on channel `name` are answered `Offline` with the link still up
    /// and no link event after it, as iroh answers a frame on a connection that just closed while another one lives.
    pub fn refuse(&self, from: KeyId, to: KeyId, name: &str, n: usize) {
        self.lock().refuse.insert((from, to, name.into()), n);
    }

    /// Tests: frames [`MemNetwork::refuse`] has still to refuse.
    pub fn refusing(&self, from: KeyId, to: KeyId, name: &str) -> usize {
        let w = self.lock();
        w.refuse.get(&(from, to, name.into())).copied().unwrap_or(0)
    }

    /// Tests: a frame for a machine cut off is taken and lost, as iroh takes a frame for a machine whose address it
    /// knows and dials it (the dial fails later), instead of answering `Offline` at once.
    pub fn takes_cut(&self, on: bool) {
        self.lock().takes_cut = on;
    }

    /// Tests: frames [`MemNetwork::lose`] has still to lose.
    pub fn losing(&self, from: KeyId, to: KeyId, name: &str) -> usize {
        let w = self.lock();
        w.lose.get(&(from, to, name.into())).copied().unwrap_or(0)
    }

    /// Whether a machine with this key is on the network now (tests: nothing is announced before it is used).
    pub fn knows(&self, key: &KeyId) -> bool {
        self.lock().nodes.get(key).is_some_and(|n| n.online)
    }

    /// Plaintext is never visible here: the sessions seal every frame first. For tests: frames waiting for `key`.
    pub fn queued(&self, key: &KeyId) -> usize {
        self.lock()
            .nodes
            .get(key)
            .map_or(0, |n| n.channels.values().map(VecDeque::len).sum())
    }
}

/// One machine's endpoint on a [`MemNetwork`].
pub struct MemNet {
    net: MemNetwork,
    key: KeyId,
    gen: u64,
}

impl MemNet {
    fn live(&self, w: &World) -> bool {
        w.nodes
            .get(&self.key)
            .is_some_and(|n| n.online && n.gen == self.gen)
    }
}

impl Drop for MemNet {
    /// The machine goes offline: its connections drop, what was waiting for it is lost.
    fn drop(&mut self) {
        let mut w = self.net.lock();
        if !self.live(&w) {
            return;
        }
        if let Some(n) = w.nodes.get_mut(&self.key) {
            n.online = false;
            n.channels.clear();
            n.redeems.clear();
        }
        let gone: Vec<(KeyId, KeyId)> = w
            .conns
            .iter()
            .copied()
            .filter(|(a, b)| *a == self.key || *b == self.key)
            .collect();
        for (a, b) in gone {
            w.drop_conn(a, b);
        }
        w.codes.retain(|_, maker| *maker != self.key);
    }
}

struct MemChannel {
    net: MemNetwork,
    key: KeyId,
    gen: u64,
    name: String,
}

impl Transport for MemChannel {
    fn local(&self) -> KeyId {
        self.key
    }

    fn send(&mut self, to: &Route, bytes: Vec<u8>) -> Result<(), TransportError> {
        if bytes.len() > seq_peer::seal::MAX_SEALED_BYTES {
            return Err(TransportError::TooLarge);
        }
        let mut w = self.net.lock();
        let live = w
            .nodes
            .get(&self.key)
            .is_some_and(|n| n.online && n.gen == self.gen);
        if !live {
            return Err(TransportError::Offline);
        }
        let targets: Vec<KeyId> = match to {
            Route::Peer(k) => vec![*k],
            Route::Room => w
                .conns
                .iter()
                .filter_map(|(a, b)| {
                    if *a == self.key {
                        Some(*b)
                    } else if *b == self.key {
                        Some(*a)
                    } else {
                        None
                    }
                })
                .collect(),
        };
        let may = |w: &World, at: KeyId, k: KeyId| {
            w.nodes
                .get(&at)
                .and_then(|n| n.restricted.get(&self.name))
                .is_none_or(|keys| keys.contains(&k))
        };
        if let Route::Peer(k) = to {
            if !may(&w, self.key, *k) {
                return Err(TransportError::Closed);
            }
        }
        let mut res = Err(TransportError::Offline);
        for k in targets {
            if !may(&w, self.key, k) {
                continue;
            }
            if !w.connected(self.key, k) && !w.dial(self.key, k) {
                if w.takes_cut && w.cut.contains(&pair(self.key, k)) {
                    res = Ok(());
                }
                continue;
            }
            let refused = (w.refuse.get_mut(&(self.key, k, self.name.clone()))).filter(|n| **n > 0);
            if let Some(n) = refused {
                *n -= 1;
                continue;
            }
            if !may(&w, k, self.key) {
                // Dropped on arrival, as iroh drops it.
                res = Ok(());
                continue;
            }
            let lost = (w.lose.get_mut(&(self.key, k, self.name.clone()))).filter(|n| **n > 0);
            if let Some(n) = lost {
                *n -= 1;
                res = Ok(());
                continue;
            }
            let data = sealed_data(&bytes);
            let lost = (w.lose_data.get_mut(&(self.key, k, self.name.clone())))
                .filter(|n| data && **n > 0);
            if let Some(n) = lost {
                *n -= 1;
                res = Ok(());
                continue;
            }
            let Some(n) = w.nodes.get_mut(&k) else {
                continue;
            };
            match n.channels.get_mut(&self.name) {
                Some(q) if q.len() < CHANNEL_QUEUE => {
                    q.push_back(Received::Frame {
                        from: self.key,
                        bytes: bytes.clone(),
                    });
                    n.stats.frames_in += 1;
                    n.wake.notify();
                }
                _ => n.stats.dropped_in += 1,
            }
            res = Ok(());
        }
        if res.is_ok() {
            if let Some(n) = w.nodes.get_mut(&self.key) {
                n.stats.frames_out += 1;
            }
        }
        res
    }

    fn try_recv(&mut self) -> Option<Received> {
        let mut w = self.net.lock();
        let n = w.nodes.get_mut(&self.key)?;
        if !n.online || n.gen != self.gen {
            return None;
        }
        n.channels.get_mut(&self.name)?.pop_front()
    }

    fn status(&self) -> LinkStatus {
        let w = self.net.lock();
        if w.nodes
            .get(&self.key)
            .is_some_and(|n| n.online && n.gen == self.gen)
        {
            LinkStatus::Online
        } else {
            LinkStatus::Offline
        }
    }

    fn wake(&self) -> Option<Wake> {
        self.net.lock().wake(&self.key)
    }
}

/// Whether `bytes` is a sealed data frame: its second byte, once decoded, is the data kind (3).
fn sealed_data(bytes: &[u8]) -> bool {
    use base64::Engine;
    let head = bytes.strip_prefix(seq_peer::seal::PREFIX.as_bytes());
    let head = head.and_then(|b| b.get(..4));
    let kind = head.and_then(|b| base64::engine::general_purpose::STANDARD.decode(b).ok());
    kind.is_some_and(|b| b.get(1) == Some(&3))
}

struct MemCode {
    net: MemNetwork,
    key: KeyId,
}

impl CodeOpen for MemCode {
    fn rendezvous(&self) -> KeyId {
        self.key
    }
}

impl Drop for MemCode {
    fn drop(&mut self) {
        self.net.lock().codes.remove(&self.key);
    }
}

struct MemRedeem {
    rx: mpsc::Receiver<Result<RedeemReply, String>>,
    done: Option<Result<RedeemReply, String>>,
}

impl RedeemPoll for MemRedeem {
    fn poll(&mut self) -> Option<Result<RedeemReply, String>> {
        if self.done.is_none() {
            match self.rx.try_recv() {
                Ok(r) => self.done = Some(r),
                Err(mpsc::TryRecvError::Disconnected) => {
                    self.done = Some(Err("the redeem was cancelled".into()))
                }
                Err(mpsc::TryRecvError::Empty) => {}
            }
        }
        self.done.clone()
    }
}

impl Net for MemNet {
    fn key(&self) -> KeyId {
        self.key
    }

    fn status(&self) -> LinkStatus {
        if self.live(&self.net.lock()) {
            LinkStatus::Online
        } else {
            LinkStatus::Offline
        }
    }

    fn wake(&self) -> Option<Wake> {
        self.net.lock().wake(&self.key)
    }

    fn addr(&self) -> Option<PeerAddr> {
        // An address only this test network understands: no relay, no real socket.
        Some(PeerAddr {
            relay: None,
            direct: vec!["127.0.0.1:9".into()],
        })
    }

    fn relay_hint(&self) -> u8 {
        self.net.lock().relay.unwrap_or(0)
    }

    fn relays_on(&self) -> bool {
        self.net.lock().relay.is_some()
    }

    fn channel(&self, name: &str) -> Result<Box<dyn Transport>, String> {
        if name.is_empty() || name.len() > MAX_CHANNEL {
            return Err("a channel name has 1 to 64 bytes".into());
        }
        let mut w = self.net.lock();
        if !self.live(&w) {
            return Err("this machine is offline".into());
        }
        let peers: Vec<KeyId> = w
            .conns
            .iter()
            .filter_map(|(a, b)| {
                if *a == self.key {
                    Some(*b)
                } else if *b == self.key {
                    Some(*a)
                } else {
                    None
                }
            })
            .collect();
        let n = w.nodes.get_mut(&self.key).expect("live above");
        let mut q = VecDeque::new();
        q.push_back(Received::Link(LinkEvent::Up));
        for p in peers {
            q.push_back(Received::Link(LinkEvent::PeerUp(p)));
        }
        n.channels.insert(name.into(), q);
        Ok(Box::new(MemChannel {
            net: self.net.clone(),
            key: self.key,
            gen: self.gen,
            name: name.into(),
        }))
    }

    fn allow(&self, k: KeyId) {
        if let Some(n) = self.net.lock().nodes.get_mut(&self.key) {
            n.allowed.insert(k);
        }
    }

    fn forbid(&self, k: &KeyId) {
        let mut w = self.net.lock();
        if let Some(n) = w.nodes.get_mut(&self.key) {
            n.allowed.remove(k);
            n.kept.remove(k);
        }
        w.drop_conn(self.key, *k);
    }

    fn is_allowed(&self, k: &KeyId) -> bool {
        self.net
            .lock()
            .nodes
            .get(&self.key)
            .is_some_and(|n| n.allowed.contains(k))
    }

    fn add_addr(&self, k: KeyId, _a: PeerAddr) {
        if let Some(known) =
            (self.net.lock().nodes.get_mut(&self.key)).and_then(|n| n.known.as_mut())
        {
            known.insert(k);
        }
    }

    fn keep(&self, k: KeyId) {
        let mut w = self.net.lock();
        if let Some(n) = w.nodes.get_mut(&self.key) {
            n.kept.insert(k);
        }
        w.dial(self.key, k);
    }

    fn unkeep(&self, k: &KeyId) {
        if let Some(n) = self.net.lock().nodes.get_mut(&self.key) {
            n.kept.remove(k);
        }
    }

    fn restrict(&self, name: &str, keys: Vec<KeyId>) {
        if let Some(n) = self.net.lock().nodes.get_mut(&self.key) {
            n.restricted.insert(name.into(), keys.into_iter().collect());
        }
    }

    fn open_code(&self, code: &Code) -> Box<dyn CodeOpen> {
        let key = code.rendezvous_key();
        self.net.lock().codes.insert(key, self.key);
        Box::new(MemCode {
            net: self.net.clone(),
            key,
        })
    }

    fn next_redeem(&self) -> Option<RedeemCall> {
        let mut w = self.net.lock();
        if !self.live(&w) {
            return None;
        }
        w.nodes.get_mut(&self.key)?.redeems.pop_front()
    }

    fn redeem(
        &self,
        code: &Code,
        _hint: Option<PeerAddr>,
        step: &RedeemStep,
    ) -> Box<dyn RedeemPoll> {
        let (tx, rx) = mpsc::channel();
        let rendezvous = code.rendezvous_key();
        let mut w = self.net.lock();
        let maker = w.codes.get(&rendezvous).copied();
        // The step crosses the wire as JSON, under the same cap as the iroh transport's.
        let bytes = crate::json_to_vec(step).unwrap_or_default();
        let step: Option<RedeemStep> = (bytes.len() <= MAX_REDEEM_FRAME)
            .then(|| crate::json_from_slice(&bytes).ok())
            .flatten();
        match (maker, step) {
            (Some(m), Some(step)) if w.nodes.get(&m).is_some_and(|n| n.online) => {
                let reply_tx = tx.clone();
                let wake = w.wake(&self.key);
                let call = RedeemCall {
                    rendezvous,
                    from: self.key,
                    step,
                    answer: Box::new(move |r: RedeemReply| {
                        let ok = crate::json_to_vec(&r)
                            .ok()
                            .filter(|b| b.len() <= MAX_REDEEM_FRAME)
                            .and_then(|b| crate::json_from_slice(&b).ok());
                        let _ = reply_tx.send(ok.ok_or_else(|| "a reply too large".to_string()));
                        if let Some(w) = &wake {
                            w.notify();
                        }
                    }),
                };
                if let Some(n) = w.nodes.get_mut(&m) {
                    n.redeems.push_back(call);
                    n.wake.notify();
                }
            }
            _ => {
                let _ = tx.send(Err("cannot reach the code's rendezvous".into()));
            }
        }
        drop(tx);
        Box::new(MemRedeem { rx, done: None })
    }

    fn peers(&self) -> Vec<PeerLinkView> {
        let w = self.net.lock();
        let mut v: Vec<PeerLinkView> = w
            .conns
            .iter()
            .filter_map(|(a, b)| {
                let other = if *a == self.key {
                    *b
                } else if *b == self.key {
                    *a
                } else {
                    return None;
                };
                Some(PeerLinkView {
                    key: other,
                    direct: true,
                    rung: Some(Rung::Lan),
                    connections: 1,
                })
            })
            .collect();
        v.sort_by_key(|p| p.key);
        v
    }

    fn last_error(&self) -> Option<String> {
        self.net
            .lock()
            .nodes
            .get(&self.key)
            .and_then(|n| n.last_error.clone())
    }

    fn stats(&self) -> NetStats {
        self.net
            .lock()
            .nodes
            .get(&self.key)
            .map(|n| n.stats)
            .unwrap_or_default()
    }

    fn tick(&self) {
        let mut w = self.net.lock();
        if !self.live(&w) {
            return;
        }
        let kept: Vec<KeyId> = w
            .nodes
            .get(&self.key)
            .map(|n| n.kept.iter().copied().collect())
            .unwrap_or_default();
        for k in kept {
            if !w.connected(self.key, k) && w.nodes.get(&k).is_some_and(|n| n.online) {
                w.dial(self.key, k);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use seq_peer::id::Identity;

    fn key(n: u8) -> KeyId {
        Identity::from_seed(&[n; 32]).key()
    }

    fn frames(t: &mut dyn Transport) -> Vec<Received> {
        std::iter::from_fn(|| t.try_recv()).collect()
    }

    #[test]
    fn a_stranger_is_refused_before_a_frame_and_an_allowed_machine_connects() {
        let net = MemNetwork::new();
        let alex = net.join(key(1));
        let bo = net.join(key(2));
        let eve = net.join(key(9));
        let mut at = alex.channel("c1").unwrap();
        let mut bt = bo.channel("c1").unwrap();
        let mut et = eve.channel("c1").unwrap();
        alex.allow(key(2));
        // Eve is not on Alex's list: refused at the "handshake", nothing reaches the channel.
        assert_eq!(
            et.send(&Route::Peer(key(1)), b"hi".to_vec()),
            Err(TransportError::Offline)
        );
        assert_eq!(alex.stats().refused, 1);
        assert!(eve
            .last_error()
            .unwrap()
            .contains("does not let this one in"));
        // Bo is: connected (both hear it) and his frame arrives.
        bt.send(&Route::Peer(key(1)), b"hello".to_vec()).unwrap();
        let got = frames(&mut *at);
        assert!(got.contains(&Received::Link(LinkEvent::PeerUp(key(2)))));
        assert!(got.contains(&Received::Frame {
            from: key(2),
            bytes: b"hello".to_vec()
        }));
        assert!(!got
            .iter()
            .any(|r| matches!(r, Received::Frame { from, .. } if *from == key(9))));
        // Forbidding him closes the connection; his next frame is refused.
        alex.forbid(&key(2));
        assert!(frames(&mut *bt).contains(&Received::Link(LinkEvent::PeerDown(key(1)))));
        assert!(bt.send(&Route::Peer(key(1)), b"again".to_vec()).is_err());
    }

    #[test]
    fn a_kept_host_is_dialed_again_after_it_restarts_and_an_old_run_goes_dead() {
        let net = MemNetwork::new();
        let alex = net.join(key(1));
        alex.allow(key(2));
        let bo = net.join(key(2));
        let mut bt = bo.channel("c1").unwrap();
        bo.keep(key(1));
        assert!(frames(&mut *bt).contains(&Received::Link(LinkEvent::PeerUp(key(1)))));
        let old = alex.channel("c1").unwrap();
        drop(alex);
        assert!(frames(&mut *bt).contains(&Received::Link(LinkEvent::PeerDown(key(1)))));
        assert_eq!(old.status(), LinkStatus::Offline);
        let alex = net.join(key(1));
        alex.allow(key(2));
        let _at = alex.channel("c1").unwrap();
        bo.tick();
        assert!(frames(&mut *bt).contains(&Received::Link(LinkEvent::PeerUp(key(1)))));
    }

    /// A machine on addresses dials only one it was given an address for since it started; it is reached either way.
    #[test]
    fn a_machine_on_addresses_dials_only_where_it_was_told() {
        let net = MemNetwork::new();
        let alex = net.join(key(1));
        alex.allow(key(2));
        let bo = net.join(key(2));
        bo.allow(key(1));
        net.by_address(key(2));
        let mut bt = bo.channel("c1").unwrap();
        bo.keep(key(1));
        assert!(!frames(&mut *bt).contains(&Received::Link(LinkEvent::PeerUp(key(1)))));
        assert!(bo.last_error().unwrap().contains("no address"));
        bo.add_addr(key(1), PeerAddr::default());
        bo.tick();
        assert!(frames(&mut *bt).contains(&Received::Link(LinkEvent::PeerUp(key(1)))));
        drop((bt, bo));
        let bo = net.join(key(2));
        bo.allow(key(1));
        let mut bt = bo.channel("c1").unwrap();
        bo.keep(key(1));
        assert!(
            !frames(&mut *bt).contains(&Received::Link(LinkEvent::PeerUp(key(1)))),
            "started again: forgotten"
        );
        let _at = alex.channel("c1").unwrap();
        alex.keep(key(2));
        assert!(
            frames(&mut *bt).contains(&Received::Link(LinkEvent::PeerUp(key(1)))),
            "dialed, it is reached"
        );
    }

    #[test]
    fn a_code_is_answered_only_while_its_rendezvous_is_open() {
        let net = MemNetwork::new();
        let alex = net.join(key(1));
        let bo = net.join(key(2));
        let code = Code::generate(seq_peer::code::CodeKind::Friend, 0).unwrap();
        let open = alex.open_code(&code);
        let mut r = bo.redeem(&code, None, &RedeemStep::peek(&code));
        let call = alex.next_redeem().expect("the step reached the maker");
        assert_eq!((call.rendezvous, call.from), (open.rendezvous(), key(2)));
        (call.answer)(RedeemReply::Refused {
            why: seq_peer::codes::RedeemRefusal::WrongCode,
        });
        assert!(matches!(r.poll(), Some(Ok(RedeemReply::Refused { .. }))));
        drop(open);
        let mut r = bo.redeem(&code, None, &RedeemStep::peek(&code));
        assert!(matches!(r.poll(), Some(Err(_))));
        assert!(alex.next_redeem().is_none());
    }
}
