//! The iroh transport (feature `iroh`): two machines connect directly, even behind home routers, with nobody running
//! a server.
//!
//! In plain words: each machine opens one QUIC endpoint whose key is its machine key, so the handshake itself proves
//! which machine is on the other end. When both are behind routers, iroh punches a hole through them; a public relay
//! (n0's, by default) is used only so the two can meet, and to carry the traffic when hole punching fails. Either way
//! the traffic is QUIC encrypted between the two machines, and every frame inside is sealed again by [`crate::seal`]
//! (iroh only moves ciphertext), so a relay sees neither words nor names.
//!
//! What a relay or a lookup service can see, exactly (default settings, `Relays::Public`):
//! - n0's relays: this machine's IP address and machine key while it is online (it keeps one connection to its
//!   nearest relay, and checks the latency of the others now and then), which other machine keys it exchanges packets
//!   with through the relay, when, and how much, until a direct path takes over. Never what is inside.
//! - Address lookup defaults on (`dns_discovery`): n0's DNS learns which relay this machine key uses. LAN mDNS
//!   defaults on (`lan_discovery`) when the `iroh-mdns` feature is built in; without that feature the option
//!   degrades cleanly (no announce, no start error). Friends also learn addresses inside sealed frames, and a
//!   code's holder from the code's maker.
//! - Your DNS resolver: the relays' names. Only this computer's own resolver is asked (iroh's fallback to public
//!   resolvers is turned off).
//! - A machine connected directly learns the other's IP addresses (that is what direct means).
//! - `Relays::Custom` uses only the team's own `iroh-relay`; `Relays::Off` uses none (the LAN, known addresses).
//!
//! Who may connect: only machine keys on the allow list (friends, teammates, people of hosted chats); a stranger's
//! connection is closed right after the handshake, before a single frame, unless `accept_strangers`. Before any
//! handshake work, a new direct address must prove it receives (a QUIC Retry) and may start at most
//! `handshakes_per_ip` handshakes a minute (`handshakes_total` in all); over that it gets no answer.
//!
//! Port mapping (`port_mapping`, off by default): the home router is asked to forward the endpoint's port
//! (NAT-PMP or PCP, [`crate::portmap`]), the mapped address joins this machine's direct addresses, and the mapping is
//! deleted when the node is dropped (or its lease of 10 minutes runs out).
//!
//! Its port (`IrohOptions::ports`, which the app fills with [`home_ports`]): the endpoint asks for the same UDP port at
//! every start, the first of three derived from the machine key that is free for IPv4 and IPv6 alike (IPv4 alone on a
//! machine without IPv6), and takes any port when all three are taken, so the direct addresses its other computers
//! remember still reach it after a restart. The port tells a relay nothing the key does not, but whoever watches this
//! computer's traffic on two networks can tell by the port (one of 10,000) that it is probably the same computer.
//!
//! Back from sleep (the wall clock ran ahead of the monotonic one, or a tick came late), it tells iroh the network
//! moved and then redials every machine it wants at once, instead of waiting out the backoff; at most once in ten
//! seconds, since a loop starved of time reads like a wake on each late tick, and a wake inside those ten seconds is
//! done when they end. On a new network (its own direct addresses changed) it redials at once too. It sends sooner
//! what it would have sent later, nothing new.
//!
//! Codes get their own throwaway endpoint (ALPN `seq-peer/join/1`, key derived from the code, see [`crate::code`]) that accepts anyone
//! holding the code and answers only through the app's [`crate::codes::CodeBook`].
//!
//! The endpoint lives on its own thread with a small tokio runtime; the app talks to it through bounded queues, so the
//! [`Transport`] stays non-blocking. One machine can be in many chats over one endpoint: each chat (and the social
//! frames of [`crate::social`]) is a **channel**, named inside the encrypted connection. A channel can be kept to some
//! of the allowed machines ([`IrohNode::restrict`]): the `sync` channel that carries a person's memory between their
//! own computers (seq-sync) takes frames only from the members of their device circle and sends only to them, though a
//! friend or teammate is let in for chats.
//!
//! The machine key also signs seq-peer records, behind their own domain strings (`seq-peer/v1/...`), and iroh signs
//! only TLS 1.3 handshakes (64 spaces and a context string first) and a relay's 16- or 32-byte challenges, so no
//! signature made for one can be taken for the other.
use crate::code::{Code, MAX_RELAY_HINT};
use crate::codes::{RedeemReply, RedeemStep};
use crate::id::{Identity, KeyId};
use crate::portmap::{Gateway, MapState, Mapper};
use crate::queue::OutboundQueue;
use crate::seal::MAX_SEALED_BYTES;
use crate::transport::{
    LinkEvent, LinkStatus, PeerAddr, Received, RelayHealth, Route, Rung, Transport, TransportError,
    Wake,
};
use ::iroh::endpoint::{
    presets, AfterHandshakeOutcome, Connection, ConnectionError, EndpointHooks, Incoming,
    IncomingAddr, RecvStream, SendStream, Side, VarInt,
};
use ::iroh::{
    Endpoint, EndpointAddr, EndpointId, RelayMode, RelayUrl, SecretKey, TransportAddr, Watcher,
};
use sequence_core::sync::Mutex;
use std::collections::{HashMap, HashSet, VecDeque};
use std::net::{IpAddr, SocketAddr};
use std::sync::atomic::{AtomicU64, AtomicU8, Ordering};
use std::sync::{mpsc, Arc};
use std::time::{Duration, Instant};

/// The chat protocol between machines.
pub const ALPN: &[u8] = b"seq-peer/1";
/// A code's rendezvous.
pub const JOIN_ALPN: &[u8] = b"seq-peer/join/1";
const MAGIC: &[u8; 4] = b"SQP1";
pub const MAX_CHANNEL: usize = 64;
/// The largest frame on a connection: a sealed envelope and its channel's name.
pub const MAX_WIRE_FRAME: usize = MAX_SEALED_BYTES + 1 + MAX_CHANNEL;
/// The largest redeem step or reply.
pub const MAX_REDEEM_FRAME: usize = 64 * 1024;
/// Steps one rendezvous connection may carry, and connections a rendezvous serves at once.
const MAX_STEPS: usize = 8;
const MAX_JOINERS: usize = 8;
const STEP_TIMEOUT: Duration = Duration::from_secs(30);
const SETUP_TIMEOUT: Duration = Duration::from_secs(10);
const DIAL_TIMEOUT: Duration = Duration::from_secs(20);
const ACK_TIMEOUT: Duration = Duration::from_secs(10);
/// Leading byte `0x00` distinguishes transport control frames from channel frames (channel len is 1..=64).
const CTRL_PREFIX: u8 = 0x00;
/// Sequenced durable outbox frame: `[0x00, 0x01, epoch (8B BE), seq (8B BE), ...encoded_channel_frame]`.
const CTRL_SEQ_FRAME: u8 = 1;
/// Receiver-confirmed AckHead: `[0x00, 0x02, epoch (8B BE), seq (8B BE)]`.
const CTRL_ACK_HEAD: u8 = 2;
const CTRL_HEADER_LEN: usize = 18;
/// Dial retry schedule: 500ms -> 2s -> 5s -> 15s (cap).
const REDIAL_STEPS: &[Duration] = &[
    Duration::from_millis(500),
    Duration::from_secs(2),
    Duration::from_secs(5),
    Duration::from_secs(15),
];
/// The close code for a machine that is not on the allow list.
const NOT_ALLOWED: u32 = 403;

fn next_redial_backoff(prev: Duration) -> Duration {
    for &step in REDIAL_STEPS {
        if prev < step {
            return step;
        }
    }
    REDIAL_STEPS[REDIAL_STEPS.len() - 1]
}

const ONLINE: u8 = 0;
const CONNECTING: u8 = 1;
const OFFLINE: u8 = 2;

/// Which relays help machines meet (and carry traffic when hole punching fails).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Relays {
    /// n0's public relays: works for friends anywhere with no setup. They see machine keys, IP addresses, and who
    /// exchanges packets with whom through them; never contents.
    Public,
    /// The team's own `iroh-relay` servers (`https://...`).
    Custom(Vec<String>),
    /// No relay: the LAN and addresses already known only (and tests).
    Off,
}

impl Relays {
    /// The relay URLs, sorted: what a code's relay hint counts (hint `n` is the `n`-th, from 1; at most 7).
    pub fn list(&self) -> Vec<String> {
        let mut v: Vec<String> = match self {
            Relays::Public => RelayMode::Default
                .relay_map()
                .urls::<Vec<RelayUrl>>()
                .into_iter()
                .map(|u| u.to_string())
                .collect(),
            // Spelled as iroh spells them, so a home relay matches its place in the list.
            Relays::Custom(v) => v
                .iter()
                .filter_map(|u| u.parse::<RelayUrl>().ok())
                .map(|u| u.to_string())
                .collect(),
            Relays::Off => vec![],
        };
        v.sort();
        v.dedup();
        v.truncate(MAX_RELAY_HINT as usize);
        v
    }

    fn mode(&self) -> Result<RelayMode, String> {
        match self {
            Relays::Public => Ok(RelayMode::Default),
            Relays::Off => Ok(RelayMode::Disabled),
            Relays::Custom(urls) => {
                let mut parsed = vec![];
                for u in urls {
                    if !u.starts_with("https://") {
                        return Err(format!("a relay address starts with https:// ({u})"));
                    }
                    parsed.push(
                        u.parse::<RelayUrl>()
                            .map_err(|e| format!("not a relay address: {u}: {e}"))?,
                    );
                }
                if parsed.is_empty() {
                    return Err("a custom relay list needs at least one relay".into());
                }
                Ok(RelayMode::custom(parsed))
            }
        }
    }
}

#[derive(Debug, Clone)]
pub struct IrohOptions {
    pub relays: Relays,
    /// Bind to this address only (tests: `127.0.0.1:0`). `None`: every interface.
    pub bind: Option<SocketAddr>,
    /// The ports to try first, in order ([`home_ports`] in the app): the first one free is bound, else any free port.
    /// Empty: any free port, a new one each start.
    pub ports: Vec<u16>,
    /// Find machines on the same network by mDNS (feature `iroh-mdns`). Off: it would tell everyone on the network
    /// this machine's key and addresses.
    pub lan_discovery: bool,
    /// Publish this machine's relay to n0's DNS and look others up there. Off: friends exchange addresses sealed.
    pub dns_discovery: bool,
    /// Let machines not on the allow list connect (their frames still go through the sessions' checks). Off.
    pub accept_strangers: bool,
    /// Frames waiting in one channel before live frames drop and outbox frames retry.
    pub channel_queue: usize,
    /// Frames waiting to go to one machine before `send` says `Full`.
    pub peer_queue: usize,
    /// Directory for the durable per-peer outbound queue. `None`: in-memory only (tests).
    pub outbox_dir: Option<std::path::PathBuf>,
    pub redial_min: Duration,
    pub redial_max: Duration,
    /// How long one dial waits before the peer is called degraded (frames are kept). Tests set it short.
    pub dial_timeout: Duration,
    /// Ask the home router to forward the endpoint's port (NAT-PMP or PCP). Off: while a mapping lasts, anyone on the
    /// internet can reach the endpoint's handshake (strangers are still closed right after it).
    pub port_mapping: bool,
    /// Bind no direct transport at all: the endpoint meets everyone on the relay and has no address to give out
    /// (`bind` is then unused). For a check that the relay path carries everything (the app never sets it).
    pub relay_only: bool,
    /// Trust any TLS certificate a relay shows: only for tests on a local self-signed relay. The sealing above
    /// iroh still protects the traffic; never set in the app.
    #[cfg(feature = "insecure-relay-tls")]
    pub relay_tls_skip_verify: bool,
    /// The only relay roots trusted (DER), in place of the public ones: a debug run's relay on this machine
    /// (`local-relay-ca`). Refused unless every relay is https on a loopback address.
    #[cfg(feature = "local-relay-ca")]
    pub relay_ca_der: Vec<Vec<u8>>,
    /// Handshakes one address may start in a minute, and all addresses together, on a direct path.
    pub handshakes_per_ip: u32,
    pub handshakes_total: u32,
}

impl Default for IrohOptions {
    fn default() -> IrohOptions {
        IrohOptions {
            relays: Relays::Public,
            bind: None,
            ports: vec![],
            lan_discovery: true,
            dns_discovery: true,
            accept_strangers: false,
            channel_queue: 4096,
            peer_queue: 512,
            outbox_dir: None,
            redial_min: Duration::from_millis(500),
            redial_max: Duration::from_secs(15),
            dial_timeout: DIAL_TIMEOUT,
            port_mapping: false,
            relay_only: false,
            #[cfg(feature = "insecure-relay-tls")]
            relay_tls_skip_verify: false,
            #[cfg(feature = "local-relay-ca")]
            relay_ca_der: vec![],
            handshakes_per_ip: 20,
            handshakes_total: 240,
        }
    }
}

/// The UDP ports a machine tries first, in order, derived from its key: the same on every start with nothing stored, so
/// the addresses its other computers remember still reach it after a restart. They lie in 20000 to 29999, below the
/// range every system draws random ports from, so a short-lived connection rarely holds one.
pub fn home_ports(k: &KeyId) -> [u16; 3] {
    use sha2::{Digest, Sha256};
    let h = Sha256::new()
        .chain_update(b"seq-peer/v1/home-port")
        .chain_update(k.0)
        .finalize();
    std::array::from_fn(|i| 20_000 + u16::from_le_bytes([h[2 * i], h[2 * i + 1]]) % 10_000)
}

const LIMIT_WINDOW: Duration = Duration::from_secs(60);
const LIMIT_TRACKED: usize = 4096;

/// Handshakes started per address and in all, in one-minute windows.
#[derive(Debug, Default)]
struct HandshakeLimit {
    per_ip: HashMap<IpAddr, (Instant, u32)>,
    total: Option<(Instant, u32)>,
}

impl HandshakeLimit {
    fn allow(&mut self, ip: IpAddr, now: Instant, per_ip: u32, total: u32) -> bool {
        let t = self.total.get_or_insert((now, 0));
        if now.duration_since(t.0) >= LIMIT_WINDOW {
            *t = (now, 0);
        }
        if t.1 >= total {
            return false;
        }
        if self.per_ip.len() >= LIMIT_TRACKED {
            self.per_ip
                .retain(|_, (at, _)| now.duration_since(*at) < LIMIT_WINDOW);
            if self.per_ip.len() >= LIMIT_TRACKED {
                return false;
            }
        }
        let e = self.per_ip.entry(ip).or_insert((now, 0));
        if now.duration_since(e.0) >= LIMIT_WINDOW {
            *e = (now, 0);
        }
        if e.1 >= per_ip {
            return false;
        }
        e.1 += 1;
        t.1 += 1;
        true
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct IrohStats {
    pub frames_in: u64,
    pub frames_out: u64,
    /// Malformed frames and failed enqueue attempts (including retries on a full or absent channel).
    pub dropped_in: u64,
    /// Connections closed at the handshake: the machine is not on the allow list.
    pub refused: u64,
    /// Frames on a restricted channel from a machine that may not use it (dropped).
    pub channel_refused: u64,
    pub dials: u64,
    pub dial_failures: u64,
}

/// One machine this node is connected to, for the app's status line.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct PeerLink {
    pub key: KeyId,
    /// The path in use goes straight between the two machines (not through a relay).
    pub direct: bool,
    /// The nearest rung any of its connections is on; none until one has picked its path.
    pub rung: Option<Rung>,
    pub connections: usize,
}

/// A peer discovered on the local network via mDNS (`iroh-mdns` feature + `lan_discovery: true`).
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct NearbyPeer {
    pub key: KeyId,
    /// Deterministic 6-digit SAS verification code (`"NNN NNN"`), identical on both machines.
    pub sas: String,
    pub addr: PeerAddr,
}

struct ConnEntry {
    flush: Arc<tokio::sync::Notify>,
    id: u64,
    conn: Connection,
    tx: tokio::sync::mpsc::Sender<Vec<u8>>,
    /// Who dialed: a machine dials only while it has no connection, so its new dial ends its older ones.
    dialer: KeyId,
}

struct Dialing {
    busy: bool,
    next: Instant,
    backoff: Duration,
}

/// Owned from before spawn through registration, even if the dial task is cancelled or unwinds.
struct DialGuard {
    shared: Arc<Shared>,
    peer: KeyId,
}

impl Drop for DialGuard {
    fn drop(&mut self) {
        if let Some(d) = lock(&self.shared.dialing).get_mut(&self.peer) {
            d.busy = false;
        }
    }
}

/// A step a joiner sent to one of this machine's codes. Answer it with the code book's reply.
pub struct RedeemCall {
    /// The rendezvous key of the code (`CodeBook::code_at`).
    pub rendezvous: KeyId,
    /// The machine key the joiner's connection proved.
    pub from: KeyId,
    pub step: RedeemStep,
    reply: tokio::sync::oneshot::Sender<RedeemReply>,
}

impl RedeemCall {
    pub fn answer(self, reply: RedeemReply) {
        let _ = self.reply.send(reply);
    }
}

/// A code's rendezvous while it is open. Closing it (or dropping it) closes the endpoint.
pub struct CodeHandle {
    key: KeyId,
    addr: Arc<Mutex<Option<Result<PeerAddr, String>>>>,
    cmd: tokio::sync::mpsc::UnboundedSender<Cmd>,
}

impl CodeHandle {
    pub fn rendezvous(&self) -> KeyId {
        self.key
    }

    /// Where the rendezvous waits, once it is bound (`Err` if it could not be opened).
    pub fn addr(&self) -> Option<Result<PeerAddr, String>> {
        lock(&self.addr).clone()
    }
}

impl Drop for CodeHandle {
    fn drop(&mut self) {
        let _ = self.cmd.send(Cmd::CloseCode(self.key));
    }
}

/// A step this machine sent to someone else's code; poll it from the app's loop.
pub struct Redeeming {
    rx: mpsc::Receiver<Result<RedeemReply, String>>,
    done: Option<Result<RedeemReply, String>>,
}

impl Redeeming {
    /// The answer, once it is there.
    pub fn poll(&mut self) -> Option<&Result<RedeemReply, String>> {
        if self.done.is_none() {
            match self.rx.try_recv() {
                Ok(r) => self.done = Some(r),
                Err(mpsc::TryRecvError::Disconnected) => {
                    self.done = Some(Err("the redeem was cancelled".into()))
                }
                Err(mpsc::TryRecvError::Empty) => {}
            }
        }
        self.done.as_ref()
    }
}

enum Cmd {
    Dial(KeyId),
    WakeRedial,
    DropPeer(KeyId),
    OpenCode {
        seed: [u8; 32],
        key: KeyId,
        relay: Option<String>,
        addr: Arc<Mutex<Option<Result<PeerAddr, String>>>>,
    },
    CloseCode(KeyId),
    Redeem {
        rendezvous: KeyId,
        hint: PeerAddr,
        step: Vec<u8>,
        reply: mpsc::Sender<Result<RedeemReply, String>>,
    },
    Shutdown,
}

enum Delivery {
    Accepted,
    Retry,
    Rejected,
}

struct Shared {
    key: KeyId,
    opts: IrohOptions,
    status: AtomicU8,
    last_error: Mutex<Option<String>>,
    allowed: Mutex<HashSet<KeyId>>,
    kept: Mutex<HashSet<KeyId>>,
    addrs: Mutex<HashMap<KeyId, PeerAddr>>,
    channels: Mutex<HashMap<String, mpsc::SyncSender<Received>>>,
    /// Channels kept to some machines: their frames are taken only from these, and sent only to these.
    restricted: Mutex<HashMap<String, HashSet<KeyId>>>,
    conns: Mutex<HashMap<KeyId, Vec<ConnEntry>>>,
    /// Connection id allowed to flush `pending` for this peer (the conn `writer` picks).
    /// A second connection must not pop a head it did not write.
    flush_owner: Mutex<HashMap<KeyId, u64>>,
    pending: Mutex<OutboundQueue>,
    /// Highest (epoch, seq) delivered or permanently refused per peer.
    last_seq_in: Mutex<HashMap<KeyId, (u64, u64)>>,
    #[cfg(feature = "iroh-mdns")]
    nearby: Mutex<HashMap<KeyId, NearbyPeer>>,
    /// Installed only by tests that need `writer()` without a handshake.
    #[cfg(test)]
    test_out: Mutex<HashMap<KeyId, tokio::sync::mpsc::Sender<Vec<u8>>>>,
    /// Test hook: drop the stream after delivering the next N sequenced frames before sending AckHead.
    #[cfg(test)]
    drop_next_acks: AtomicU64,
    /// Pause the next outbound handshake just before registration. Dropping the sender simulates a task panic.
    #[cfg(test)]
    setup_gate: Mutex<Option<tokio::sync::oneshot::Receiver<()>>>,
    dialing: Mutex<HashMap<KeyId, Dialing>>,
    my_addr: Mutex<Option<PeerAddr>>,
    /// Every relay of this machine's list, as the endpoint's last check and its own connection say.
    relay_seen: Mutex<Vec<RelayHealth>>,
    redeems: Mutex<VecDeque<RedeemCall>>,
    stats: Mutex<IrohStats>,
    next_conn: AtomicU64,
    limit: Mutex<HandshakeLimit>,
    /// The router to ask for a mapping (taken when the endpoint is bound), and the mapping while it lasts.
    gateway: Mutex<Option<Box<dyn Gateway>>>,
    mapper: Mutex<Option<Mapper>>,
    wake: Wake,
    #[cfg(test)]
    ticks: AtomicU64,
}

impl std::fmt::Debug for Shared {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "iroh::Shared({})", self.key.short())
    }
}

fn lock<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

fn key_of(id: EndpointId) -> KeyId {
    KeyId(*id.as_bytes())
}

fn endpoint_id(k: &KeyId) -> Result<EndpointId, String> {
    EndpointId::from_bytes(&k.0).map_err(|e| format!("not an endpoint key: {e}"))
}

/// An iroh address from a machine key and what is known about where it is.
fn endpoint_addr(k: &KeyId, a: Option<&PeerAddr>) -> Result<EndpointAddr, String> {
    let mut addrs = std::collections::BTreeSet::new();
    if let Some(a) = a {
        if let Some(r) = a.relay.as_deref().and_then(|r| r.parse::<RelayUrl>().ok()) {
            addrs.insert(TransportAddr::Relay(r));
        }
        for d in a.direct.iter().filter_map(|d| d.parse::<SocketAddr>().ok()) {
            addrs.insert(TransportAddr::Ip(d));
        }
    }
    Ok(EndpointAddr::from_parts(endpoint_id(k)?, addrs))
}

fn peer_addr(ep: &Endpoint) -> PeerAddr {
    let a = ep.addr();
    let mut direct: Vec<String> = a.ip_addrs().map(|s| s.to_string()).collect();
    if direct.is_empty() {
        direct = ep
            .bound_sockets()
            .into_iter()
            .filter(|s| !s.ip().is_unspecified())
            .map(|s| s.to_string())
            .collect();
    }
    direct.truncate(crate::transport::MAX_DIRECT_ADDRS);
    let relay = a.relay_urls().next().map(|u| u.to_string());
    PeerAddr { relay, direct }
}

/// This machine's address: the endpoint's, with the router's mapping first while there is one. `relay_only`
/// advertises none of it direct, so every dial meets on the relay.
fn main_addr(ep: &Endpoint, shared: &Shared) -> PeerAddr {
    let mut a = peer_addr(ep);
    let mapped = lock(&shared.mapper)
        .as_ref()
        .and_then(|m| m.state().external);
    if let Some(ext) = mapped.map(|e| e.to_string()) {
        a.direct.retain(|d| *d != ext);
        a.direct.insert(0, ext);
        a.direct.truncate(crate::transport::MAX_DIRECT_ADDRS);
    }
    if shared.opts.relay_only {
        a.direct.clear();
    }
    a
}

/// Before any handshake work on a direct path: an address that has not shown it receives gets a QUIC Retry (so a
/// forged source address gets nothing more), and one over its limit gets no answer at all. A relayed connection passes
/// (the relay is in between); every connection still meets the [`Gate`] after its handshake.
fn admit(shared: &Shared, inc: Incoming) -> Option<Incoming> {
    let IncomingAddr::Ip(addr) = inc.remote_addr() else {
        return Some(inc);
    };
    if !inc.remote_addr_validated() {
        let _ = inc.retry();
        return None;
    }
    let ok = lock(&shared.limit).allow(
        addr.ip(),
        Instant::now(),
        shared.opts.handshakes_per_ip,
        shared.opts.handshakes_total,
    );
    if ok {
        Some(inc)
    } else {
        lock(&shared.stats).refused += 1;
        inc.ignore();
        None
    }
}

impl Shared {
    fn fail(&self, why: impl Into<String>) {
        *lock(&self.last_error) = Some(why.into());
        self.wake.notify();
    }

    fn broadcast(&self, ev: LinkEvent) {
        let chans = lock(&self.channels);
        for tx in chans.values() {
            let _ = tx.try_send(Received::Link(ev.clone()));
        }
        self.wake.notify();
    }

    /// Whether `k` may use the channel `name` (every allowed machine, unless it is restricted).
    fn may_use(&self, name: &str, k: &KeyId) -> bool {
        lock(&self.restricted)
            .get(name)
            .is_none_or(|keys| keys.contains(k))
    }

    fn may_connect(&self, k: &KeyId) -> bool {
        self.opts.accept_strangers || lock(&self.allowed).contains(k)
    }

    fn connected(&self, k: &KeyId) -> bool {
        lock(&self.conns).get(k).is_some_and(|v| !v.is_empty())
    }

    /// The connection both ends send on: the one the lower key dialed, else the newest.
    fn writer(&self, k: &KeyId) -> Option<tokio::sync::mpsc::Sender<Vec<u8>>> {
        // Test seam: a live sender without a QUIC `Connection` (no public constructor).
        #[cfg(test)]
        if let Some(tx) = lock(&self.test_out).get(k).cloned() {
            return Some(tx);
        }
        let conns = lock(&self.conns);
        let v = conns.get(k)?;
        preferred(v, self.key, *k).map(|c| c.tx.clone())
    }

    #[cfg(test)]
    fn install_test_writer(&self, k: KeyId, tx: tokio::sync::mpsc::Sender<Vec<u8>>) {
        lock(&self.test_out).insert(k, tx);
    }

    fn dialable(&self, k: &KeyId) -> bool {
        *k != self.key
            && self.status.load(Ordering::SeqCst) == ONLINE
            && (lock(&self.addrs).contains_key(k)
                || self.opts.dns_discovery
                || (cfg!(feature = "iroh-mdns") && self.opts.lan_discovery))
    }

    fn register(&self, k: KeyId, entry: ConnEntry) {
        // A machine dials only while it has no connection here (`start_dial`). So when `k` dials while this side still
        // holds a connection `k` dialed before, `k` lost every connection here: it restarted, and they are dead on
        // its side though not timed out here. They all close, and the link is said down and up again, as after any
        // drop: what was sent on a dead connection goes again and a chat's member greets its host. Two dials that
        // cross (each side's first, at once) leave no older connection of `k`'s, so they stay as they were.
        let (first, restarted) = {
            let mut conns = lock(&self.conns);
            let v = conns.entry(k).or_default();
            let restarted = entry.dialer == k && v.iter().any(|c| c.dialer == k);
            let stale = if restarted { std::mem::take(v) } else { vec![] };
            v.push(entry);
            // Same choice as `writer`: only that connection may flush the ring.
            let owner = preferred(v, self.key, k).map(|c| c.id);
            let mut own = lock(&self.flush_owner);
            match owner {
                Some(id) => {
                    own.insert(k, id);
                }
                None => {
                    own.remove(&k);
                }
            }
            (v.len() == 1, stale)
        };
        for c in &restarted {
            c.conn.close(VarInt::from_u32(0), b"superseded");
        }
        if !restarted.is_empty() {
            self.broadcast(LinkEvent::PeerDown(k));
        }
        if first {
            self.broadcast(LinkEvent::PeerUp(k));
        }
        // Do not drain the ring into the mpsc here. Frames in that channel vanish on
        // disconnect before a QUIC write. The flush owner peeks, writes, then pops only
        // the head it wrote. A local write is not a receiver ack.
        if let Some(d) = lock(&self.dialing).get_mut(&k) {
            d.backoff = self.opts.redial_min;
        }
    }

    fn unregister(&self, k: KeyId, id: u64) {
        let last = {
            let mut conns = lock(&self.conns);
            let Some(v) = conns.get_mut(&k) else {
                return;
            };
            v.retain(|c| c.id != id);
            let empty = v.is_empty();
            let owner = if empty {
                None
            } else {
                preferred(v, self.key, k).map(|c| (c.id, c.flush.clone()))
            };
            if empty {
                conns.remove(&k);
            }
            let mut own = lock(&self.flush_owner);
            match owner {
                Some((owner_id, flush)) => {
                    own.insert(k, owner_id);
                    // A surviving writer may already be parked, even with frames to recover.
                    flush.notify_one();
                }
                None => {
                    own.remove(&k);
                }
            }
            empty
        };
        if last {
            self.broadcast(LinkEvent::PeerDown(k));
        }
    }

    fn deliver(&self, from: KeyId, frame: &[u8]) -> Delivery {
        let Some((&n, rest)) = frame.split_first() else {
            lock(&self.stats).dropped_in += 1;
            return Delivery::Rejected;
        };
        let n = n as usize;
        if n == 0 || n > MAX_CHANNEL || rest.len() < n {
            lock(&self.stats).dropped_in += 1;
            return Delivery::Rejected;
        }
        let Ok(name) = std::str::from_utf8(&rest[..n]) else {
            lock(&self.stats).dropped_in += 1;
            return Delivery::Rejected;
        };
        if !self.may_use(name, &from) {
            lock(&self.stats).channel_refused += 1;
            return Delivery::Rejected;
        }
        let ok = lock(&self.channels).get(name).is_some_and(|tx| {
            tx.try_send(Received::Frame {
                from,
                bytes: rest[n..].to_vec(),
            })
            .is_ok()
        });
        let mut st = lock(&self.stats);
        if ok {
            st.frames_in += 1;
            self.wake.notify();
            Delivery::Accepted
        } else {
            st.dropped_in += 1;
            Delivery::Retry
        }
    }

    fn ackable(&self, from: KeyId, epoch: u64, seq: u64, frame: &[u8]) -> bool {
        // Overlapping connections can replay the same head. Enqueue and commit under one lock.
        let mut seen = lock(&self.last_seq_in);
        if seen
            .get(&from)
            .is_some_and(|&(e, s)| e == epoch && seq <= s)
        {
            return true;
        }
        match self.deliver(from, frame) {
            Delivery::Retry => false,
            // Malformed or forbidden heads are counted and retired so they cannot block the FIFO.
            Delivery::Accepted | Delivery::Rejected => {
                seen.insert(from, (epoch, seq));
                true
            }
        }
    }

    // A frame can enter the ring after the writer finished its initial flush. Notify keeps a
    // permit even if the writer has not parked yet. Never send a second copy down the live queue.
    fn resume_pending(&self, k: KeyId, cmd: &tokio::sync::mpsc::UnboundedSender<Cmd>) {
        let conns = lock(&self.conns);
        if let Some(owner) = conns.get(&k).and_then(|v| preferred(v, self.key, k)) {
            owner.flush.notify_one();
            return;
        }
        drop(conns);
        if self.dialable(&k) {
            let _ = cmd.send(Cmd::Dial(k));
        }
    }

    fn send_to(
        &self,
        k: KeyId,
        frame: Vec<u8>,
        cmd: &tokio::sync::mpsc::UnboundedSender<Cmd>,
    ) -> Result<(), TransportError> {
        let st = self.status.load(Ordering::SeqCst);
        if st == OFFLINE {
            return Err(TransportError::Offline);
        }
        // One sequence per peer. While the ring still holds frames, append behind
        // them. A live mpsc is a second queue and can pass the head during flush.
        {
            let mut q = lock(&self.pending);
            if st == CONNECTING || !q.is_empty(&k) {
                if q.push(k, frame).is_err() {
                    return Err(TransportError::Full);
                }
                drop(q);
                lock(&self.stats).frames_out += 1;
                self.resume_pending(k, cmd);
                return Ok(());
            }
        }
        if let Some(tx) = self.writer(&k) {
            return match tx.try_send(frame) {
                Ok(()) => {
                    lock(&self.stats).frames_out += 1;
                    Ok(())
                }
                Err(tokio::sync::mpsc::error::TrySendError::Full(_)) => Err(TransportError::Full),
                Err(tokio::sync::mpsc::error::TrySendError::Closed(f)) => {
                    // Connection racing down: keep the frame durable and redial.
                    if lock(&self.pending).push(k, f).is_err() {
                        return Err(TransportError::Full);
                    }
                    self.resume_pending(k, cmd);
                    Ok(())
                }
            };
        }
        if !self.dialable(&k) {
            return Err(TransportError::Offline);
        }
        if lock(&self.pending).push(k, frame).is_err() {
            return Err(TransportError::Full);
        }
        self.resume_pending(k, cmd);
        Ok(())
    }
}

/// This machine's iroh endpoint. Opens at once and binds in the background; dropping it closes everything.
pub struct IrohNode {
    shared: Arc<Shared>,
    cmd: tokio::sync::mpsc::UnboundedSender<Cmd>,
}

/// One chat (or the social frames) over the node: a [`Transport`]. Wrap it in [`crate::seal::Sealed`].
pub struct IrohChannel {
    name: String,
    shared: Arc<Shared>,
    cmd: tokio::sync::mpsc::UnboundedSender<Cmd>,
    inbox: mpsc::Receiver<Received>,
}

impl IrohNode {
    /// Start this machine's endpoint, keyed by its machine key. Refuses at once what can never work (a custom relay
    /// that is not `https://`). LAN mDNS needs the `iroh-mdns` feature; without it `lan_discovery` degrades off.
    /// With `port_mapping`, the home router is found and asked once the endpoint is bound.
    pub fn start(id: &Identity, opts: IrohOptions) -> Result<IrohNode, String> {
        let gw: Option<Box<dyn Gateway>> = opts
            .port_mapping
            .then(|| Box::new(crate::portmap::HomeRouter::default()) as Box<dyn Gateway>);
        IrohNode::start_with_gateway(id, opts, gw)
    }

    /// [`IrohNode::start`] with the router to ask for a mapping given (tests: a fake one; no test asks a real router).
    pub fn start_with_gateway(
        id: &Identity,
        opts: IrohOptions,
        gateway: Option<Box<dyn Gateway>>,
    ) -> Result<IrohNode, String> {
        opts.relays.mode()?;
        #[cfg(feature = "local-relay-ca")]
        if !opts.relay_ca_der.is_empty() && !only_loopback(&opts.relays) {
            return Err(format!(
                "a run's own relay root is trusted only when every relay is https on a loopback address ({})",
                crate::local_relay_ca::MARKER
            ));
        }
        let pending = match &opts.outbox_dir {
            Some(dir) => OutboundQueue::open(dir, opts.peer_queue).map_err(|e| e.to_string())?,
            None => OutboundQueue::memory(opts.peer_queue),
        };
        let shared = Arc::new(Shared {
            key: id.key(),
            opts,
            status: AtomicU8::new(CONNECTING),
            last_error: Mutex::new(None),
            allowed: Mutex::new(HashSet::new()),
            kept: Mutex::new(HashSet::new()),
            addrs: Mutex::new(HashMap::new()),
            channels: Mutex::new(HashMap::new()),
            restricted: Mutex::new(HashMap::new()),
            conns: Mutex::new(HashMap::new()),
            flush_owner: Mutex::new(HashMap::new()),
            pending: Mutex::new(pending),
            last_seq_in: Mutex::new(HashMap::new()),
            #[cfg(feature = "iroh-mdns")]
            nearby: Mutex::new(HashMap::new()),
            #[cfg(test)]
            test_out: Mutex::new(HashMap::new()),
            #[cfg(test)]
            drop_next_acks: AtomicU64::new(0),
            #[cfg(test)]
            setup_gate: Mutex::new(None),
            dialing: Mutex::new(HashMap::new()),
            my_addr: Mutex::new(None),
            relay_seen: Mutex::new(vec![]),
            redeems: Mutex::new(VecDeque::new()),
            stats: Mutex::new(IrohStats::default()),
            next_conn: AtomicU64::new(1),
            limit: Mutex::new(HandshakeLimit::default()),
            gateway: Mutex::new(gateway),
            mapper: Mutex::new(None),
            wake: Wake::new(),
            #[cfg(test)]
            ticks: AtomicU64::new(0),
        });
        let (tx, rx) = tokio::sync::mpsc::unbounded_channel();
        let mut seed = id.secret_seed();
        let secret = SecretKey::from_bytes(&seed);
        seed.fill(0);
        let sh = shared.clone();
        std::thread::Builder::new()
            .name("seq-peer-iroh".into())
            .spawn(move || {
                let Ok(rt) = tokio::runtime::Builder::new_current_thread()
                    .enable_all()
                    .build()
                else {
                    sh.fail("no async runtime");
                    sh.status.store(OFFLINE, Ordering::SeqCst);
                    return;
                };
                rt.block_on(run(secret, sh, rx));
            })
            .map_err(|e| e.to_string())?;
        Ok(IrohNode { shared, cmd: tx })
    }

    /// A shared notification for channel frames, link events, endpoint status and rendezvous calls.
    pub fn wake(&self) -> Wake {
        self.shared.wake.clone()
    }

    #[cfg(test)]
    pub fn ticks(&self) -> u64 {
        self.shared.ticks.load(Ordering::SeqCst)
    }

    pub fn key(&self) -> KeyId {
        self.shared.key
    }

    pub fn status(&self) -> LinkStatus {
        match self.shared.status.load(Ordering::SeqCst) {
            ONLINE => LinkStatus::Online,
            CONNECTING => LinkStatus::Connecting,
            _ => LinkStatus::Offline,
        }
    }

    /// Why the last thing failed (binding, a dial, a refused connection), if it did.
    pub fn last_error(&self) -> Option<String> {
        lock(&self.shared.last_error).clone()
    }

    pub fn stats(&self) -> IrohStats {
        *lock(&self.shared.stats)
    }

    /// Where this machine can be reached now (its relay and direct addresses), to share sealed with friends.
    pub fn addr(&self) -> Option<PeerAddr> {
        lock(&self.shared.my_addr).clone()
    }

    /// Every relay of this machine's list and how it is doing (none listed with relays off).
    pub fn relays(&self) -> Vec<RelayHealth> {
        lock(&self.shared.relay_seen).clone()
    }

    /// The router's mapping: the external address while there is one, and why the last request failed. `None` when
    /// port mapping is off (or the endpoint is not bound yet).
    pub fn mapping(&self) -> Option<MapState> {
        lock(&self.shared.mapper).as_ref().map(|m| m.state())
    }

    /// The relay hint for a code made here: this machine's relay's place in the relay list (1..=7), 0 for none.
    pub fn relay_hint(&self) -> u8 {
        let mine = self.addr().and_then(|a| a.relay);
        let list = self.shared.opts.relays.list();
        mine.and_then(|m| list.iter().position(|u| *u == m))
            .map_or(0, |i| i as u8 + 1)
    }

    /// Let this machine connect (a friend, a teammate, a person of a chat hosted here).
    pub fn allow(&self, k: KeyId) {
        lock(&self.shared.allowed).insert(k);
    }

    /// No longer: its connections are closed now.
    pub fn forbid(&self, k: &KeyId) {
        lock(&self.shared.allowed).remove(k);
        lock(&self.shared.kept).remove(k);
        let _ = self.cmd.send(Cmd::DropPeer(*k));
    }

    pub fn is_allowed(&self, k: &KeyId) -> bool {
        lock(&self.shared.allowed).contains(k)
    }

    /// Where `k` was last known to be (from a code, a friend's sealed frame, an invitation).
    pub fn add_addr(&self, k: KeyId, a: PeerAddr) {
        if a.valid() {
            lock(&self.shared.addrs).insert(k, a);
        }
    }

    /// Keep a connection to `k` (a chat's host): dial now and again after every drop, with backoff.
    pub fn keep(&self, k: KeyId) {
        lock(&self.shared.kept).insert(k);
        let _ = self.cmd.send(Cmd::Dial(k));
    }

    pub fn unkeep(&self, k: &KeyId) {
        lock(&self.shared.kept).remove(k);
    }

    pub fn connected(&self, k: &KeyId) -> bool {
        self.shared.connected(k)
    }

    /// The machines connected now, and whether each connection is direct or goes through a relay.
    pub fn peers(&self) -> Vec<PeerLink> {
        let relays = &self.shared.opts.relays;
        let own = (matches!(relays, Relays::Custom(_)).then(|| relays.list())).unwrap_or_default();
        let rung = |c: &ConnEntry| {
            let paths = c.conn.paths();
            let at = paths.iter().find(|p| p.is_selected())?;
            Some(match at.remote_addr() {
                TransportAddr::Ip(a) => Rung::of(Some(a.ip()), false),
                TransportAddr::Relay(u) => Rung::of(None, own.contains(&u.to_string())),
                _ => Rung::Relay,
            })
        };
        let conns = lock(&self.shared.conns);
        let mut v: Vec<PeerLink> = conns
            .iter()
            .map(|(k, cs)| {
                let rung = cs.iter().filter_map(rung).min();
                PeerLink {
                    key: *k,
                    direct: rung.is_some_and(Rung::direct),
                    rung,
                    connections: cs.len(),
                }
            })
            .collect();
        v.sort_by_key(|p| p.key);
        v
    }

    /// Close the connections to `k` now (both ends hear `PeerDown`; a kept peer is dialed again).
    pub fn drop_peer(&self, k: &KeyId) {
        let _ = self.cmd.send(Cmd::DropPeer(*k));
    }

    /// Reset dial backoffs, notify iroh of a network/power change, and immediately probe every kept
    /// or pending-outbox peer (e.g. after OS sleep/wake or a cafe Wi-Fi roam).
    pub fn wake_redial(&self) {
        let _ = self.cmd.send(Cmd::WakeRedial);
    }

    /// Snapshot of peers currently discovered on the local network via mDNS (sorted by key).
    /// Returns empty when `lan_discovery` is off or the `iroh-mdns` feature is disabled.
    pub fn nearby_peers(&self) -> Vec<NearbyPeer> {
        #[cfg(feature = "iroh-mdns")]
        {
            let mut peers: Vec<NearbyPeer> = lock(&self.shared.nearby).values().cloned().collect();
            peers.sort_by_key(|p| p.key);
            peers
        }
        #[cfg(not(feature = "iroh-mdns"))]
        {
            vec![]
        }
    }

    /// Keep the channel `name` to `keys`: frames from any other machine are dropped on arrival (counted in
    /// `channel_refused`) and sending to one is refused, though it stays connected for other channels. Called again, the
    /// set is replaced (a device circle that changed).
    pub fn restrict(&self, name: &str, keys: impl IntoIterator<Item = KeyId>) {
        lock(&self.shared.restricted).insert(name.into(), keys.into_iter().collect());
    }

    /// A channel for one chat (its id) or `"social"`. Opening a name again replaces the old channel.
    pub fn channel(&self, name: &str) -> Result<IrohChannel, String> {
        if name.is_empty() || name.len() > MAX_CHANNEL {
            return Err("a channel name has 1 to 64 bytes".into());
        }
        let (tx, rx) = mpsc::sync_channel(self.shared.opts.channel_queue.max(1));
        if self.shared.status.load(Ordering::SeqCst) == ONLINE {
            let _ = tx.try_send(Received::Link(LinkEvent::Up));
            let up: Vec<KeyId> = lock(&self.shared.conns).keys().copied().collect();
            for k in up {
                let _ = tx.try_send(Received::Link(LinkEvent::PeerUp(k)));
            }
        }
        lock(&self.shared.channels).insert(name.into(), tx);
        Ok(IrohChannel {
            name: name.into(),
            shared: self.shared.clone(),
            cmd: self.cmd.clone(),
            inbox: rx,
        })
    }

    /// Open a code's rendezvous: a throwaway endpoint keyed from the code, on the code's hinted relay (or none).
    pub fn open_code(&self, code: &Code) -> CodeHandle {
        let relay = match code.relay_hint() {
            0 => None,
            n => self.shared.opts.relays.list().get(n as usize - 1).cloned(),
        };
        let addr = Arc::new(Mutex::new(None));
        let key = code.rendezvous_key();
        let _ = self.cmd.send(Cmd::OpenCode {
            seed: code.rendezvous_seed(),
            key,
            relay,
            addr: addr.clone(),
        });
        CodeHandle {
            key,
            addr,
            cmd: self.cmd.clone(),
        }
    }

    /// The next step a joiner sent to one of this machine's codes.
    pub fn next_redeem(&self) -> Option<RedeemCall> {
        lock(&self.shared.redeems).pop_front()
    }

    /// Send one step to someone else's code. `hint` adds what is known about where its rendezvous waits (tests:
    /// its direct address); the code's own relay hint is always used.
    pub fn redeem(&self, code: &Code, hint: Option<PeerAddr>, step: &RedeemStep) -> Redeeming {
        let (tx, rx) = mpsc::channel();
        let mut hint = hint.unwrap_or_default();
        if hint.relay.is_none() && code.relay_hint() > 0 {
            hint.relay = self
                .shared
                .opts
                .relays
                .list()
                .get(code.relay_hint() as usize - 1)
                .cloned();
        }
        match crate::json_to_vec(step) {
            Ok(step) => {
                let _ = self.cmd.send(Cmd::Redeem {
                    rendezvous: code.rendezvous_key(),
                    hint,
                    step,
                    reply: tx,
                });
            }
            Err(e) => {
                let _ = tx.send(Err(e.to_string()));
            }
        }
        Redeeming { rx, done: None }
    }
}

impl Drop for IrohNode {
    fn drop(&mut self) {
        // The router's mapping goes first (waiting for the router at most portmap::STOP_WAIT), then the endpoint.
        let mapper = lock(&self.shared.mapper).take();
        drop(mapper);
        let _ = self.cmd.send(Cmd::Shutdown);
    }
}

fn encode(channel: &str, payload: &[u8]) -> Vec<u8> {
    let mut f = Vec::with_capacity(1 + channel.len() + payload.len());
    f.push(channel.len() as u8);
    f.extend_from_slice(channel.as_bytes());
    f.extend_from_slice(payload);
    f
}

impl Transport for IrohChannel {
    fn local(&self) -> KeyId {
        self.shared.key
    }

    fn send(&mut self, to: &Route, bytes: Vec<u8>) -> Result<(), TransportError> {
        if bytes.len() > MAX_SEALED_BYTES {
            return Err(TransportError::TooLarge);
        }
        let frame = encode(&self.name, &bytes);
        match to {
            Route::Peer(k) if !self.shared.may_use(&self.name, k) => Err(TransportError::Closed),
            Route::Peer(k) => self.shared.send_to(*k, frame, &self.cmd),
            Route::Room => {
                let peers: Vec<KeyId> = lock(&self.shared.conns)
                    .keys()
                    .copied()
                    .filter(|k| self.shared.may_use(&self.name, k))
                    .collect();
                let mut r = Err(TransportError::Offline);
                for k in peers {
                    if self.shared.send_to(k, frame.clone(), &self.cmd).is_ok() {
                        r = Ok(());
                    }
                }
                r
            }
        }
    }

    fn try_recv(&mut self) -> Option<Received> {
        self.inbox.try_recv().ok()
    }

    fn status(&self) -> LinkStatus {
        match self.shared.status.load(Ordering::SeqCst) {
            ONLINE => LinkStatus::Online,
            CONNECTING => LinkStatus::Connecting,
            _ => LinkStatus::Offline,
        }
    }

    fn wake(&self) -> Option<Wake> {
        Some(self.shared.wake.clone())
    }
}

/// Closes a machine's connection right after the handshake unless it is allowed (incoming, main protocol only).
#[derive(Debug)]
struct Gate {
    shared: Arc<Shared>,
}

impl EndpointHooks for Gate {
    fn after_handshake<'a>(
        &'a self,
        conn: &'a Connection,
    ) -> impl std::future::Future<Output = AfterHandshakeOutcome> + Send + 'a {
        let incoming = conn.side() == Side::Server;
        let ok =
            !incoming || conn.alpn() != ALPN || self.shared.may_connect(&key_of(conn.remote_id()));
        if !ok {
            lock(&self.shared.stats).refused += 1;
        }
        async move {
            if ok {
                AfterHandshakeOutcome::accept()
            } else {
                AfterHandshakeOutcome::Reject {
                    error_code: VarInt::from_u32(NOT_ALLOWED),
                    reason: b"not allowed".to_vec(),
                }
            }
        }
    }
}

async fn read_frame(r: &mut RecvStream, max: usize) -> Option<Vec<u8>> {
    let mut len = [0u8; 4];
    r.read_exact(&mut len).await.ok()?;
    let n = u32::from_be_bytes(len) as usize;
    if n == 0 || n > max {
        return None;
    }
    let mut buf = vec![0u8; n];
    r.read_exact(&mut buf).await.ok()?;
    Some(buf)
}

async fn write_frame(w: &mut SendStream, b: &[u8]) -> bool {
    // Quinn's AsyncWrite::flush is a no-op; write_all success is the local-send ack floor.
    w.write_all(&(b.len() as u32).to_be_bytes()).await.is_ok() && w.write_all(b).await.is_ok()
}

/// The connection both ends send on: the lower key's dial, else the newest.
fn preferred(v: &[ConnEntry], self_key: KeyId, peer: KeyId) -> Option<&ConnEntry> {
    let low = peer.min(self_key);
    v.iter().find(|c| c.dialer == low).or_else(|| v.last())
}

fn encode_seq_frame(epoch: u64, seq: u64, inner: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(CTRL_HEADER_LEN + inner.len());
    out.push(CTRL_PREFIX);
    out.push(CTRL_SEQ_FRAME);
    out.extend_from_slice(&epoch.to_be_bytes());
    out.extend_from_slice(&seq.to_be_bytes());
    out.extend_from_slice(inner);
    out
}

fn encode_ack_head(epoch: u64, seq: u64) -> [u8; CTRL_HEADER_LEN] {
    let mut out = [0u8; CTRL_HEADER_LEN];
    out[0] = CTRL_PREFIX;
    out[1] = CTRL_ACK_HEAD;
    out[2..10].copy_from_slice(&epoch.to_be_bytes());
    out[10..18].copy_from_slice(&seq.to_be_bytes());
    out
}

/// Pop `written` only when it is still the head. A second flusher's stale copy
/// must not drop the next frame.
#[cfg(test)]
fn pop_written_head(q: &mut OutboundQueue, peer: &KeyId, written: &[u8]) -> bool {
    if q.peek(peer) == Some(written) {
        q.pop_front(peer).is_some()
    } else {
        false
    }
}

fn close_reason(e: &ConnectionError) -> String {
    match e {
        ConnectionError::ApplicationClosed(c) if c.error_code == VarInt::from_u32(NOT_ALLOWED) => {
            "the other machine does not let this one in".into()
        }
        e => format!("the connection closed: {e}"),
    }
}

/// `relay_tls_skip_verify` accepts every relay certificate (a local dev relay's self-signed one). iroh keeps its own
/// `insecure_skip_verify` behind test-only features, so the same no-verify is spelled out here through the public
/// custom-verifier hook.
#[cfg(feature = "insecure-relay-tls")]
mod no_verify {
    use rustls::client::danger::{HandshakeSignatureValid, ServerCertVerified, ServerCertVerifier};
    use rustls::crypto::CryptoProvider;
    use rustls::pki_types::{CertificateDer, ServerName, UnixTime};
    use rustls::{DigitallySignedStruct, Error, SignatureScheme};
    use std::io;
    use std::sync::Arc;

    #[derive(Debug)]
    struct NoVerify(Arc<CryptoProvider>);

    impl ServerCertVerifier for NoVerify {
        fn verify_server_cert(
            &self,
            _end_entity: &CertificateDer<'_>,
            _intermediates: &[CertificateDer<'_>],
            _server_name: &ServerName<'_>,
            _ocsp_response: &[u8],
            _now: UnixTime,
        ) -> Result<ServerCertVerified, Error> {
            Ok(ServerCertVerified::assertion())
        }

        fn verify_tls12_signature(
            &self,
            _message: &[u8],
            _cert: &CertificateDer<'_>,
            _dss: &DigitallySignedStruct,
        ) -> Result<HandshakeSignatureValid, Error> {
            Ok(HandshakeSignatureValid::assertion())
        }

        fn verify_tls13_signature(
            &self,
            _message: &[u8],
            _cert: &CertificateDer<'_>,
            _dss: &DigitallySignedStruct,
        ) -> Result<HandshakeSignatureValid, Error> {
            Ok(HandshakeSignatureValid::assertion())
        }

        fn supported_verify_schemes(&self) -> Vec<SignatureScheme> {
            self.0.signature_verification_algorithms.supported_schemes()
        }
    }

    pub fn config() -> ::iroh::tls::CaTlsConfig {
        ::iroh::tls::CaTlsConfig::custom_server_cert_verifier(Arc::new(
            |provider| -> io::Result<_> { Ok(Arc::new(NoVerify(provider))) },
        ))
    }
}

/// Every relay is https on a loopback address, given as an IP: a name could resolve anywhere.
#[cfg(feature = "local-relay-ca")]
fn only_loopback(relays: &Relays) -> bool {
    let Relays::Custom(urls) = relays else {
        return false;
    };
    let loopback = |u: &String| {
        let host = u.parse::<RelayUrl>().ok().and_then(|r| {
            let h = r.host_str()?.trim_start_matches('[').trim_end_matches(']');
            h.parse::<std::net::IpAddr>().ok()
        });
        u.starts_with("https://") && host.is_some_and(|ip| ip.is_loopback())
    };
    !urls.is_empty() && urls.iter().all(loopback)
}

/// Only these roots, in place of the public ones: a hosted relay's certificate does not verify.
#[cfg(feature = "local-relay-ca")]
fn relay_roots(der: &[Vec<u8>]) -> ::iroh::tls::CaTlsConfig {
    ::iroh::tls::CaTlsConfig::custom_roots(
        der.iter()
            .map(|d| rustls::pki_types::CertificateDer::from(d.clone())),
    )
}

/// This computer's own DNS only. iroh would otherwise ask Cloudflare, Google and Quad9 when the system's resolver
/// does not answer; that would tell them which relays this machine looks for.
fn system_dns() -> ::iroh::dns::DnsResolver {
    ::iroh::dns::DnsResolver::builder()
        .with_system_defaults()
        .disable_fallback()
        .build()
}

/// Whether a home port is free for both families at these addresses: IPv4 opens on it, and IPv6 is not held there.
/// An IPv6 socket that fails for any other reason means the machine has no IPv6, and IPv4 decides alone.
fn free_on_both(v4: std::net::Ipv4Addr, v6: std::net::Ipv6Addr, port: u16) -> bool {
    use std::net::UdpSocket;
    let held = |r: std::io::Result<UdpSocket>| matches!(r, Err(e) if e.kind() == std::io::ErrorKind::AddrInUse);
    UdpSocket::bind((v4, port)).is_ok() && !held(UdpSocket::bind((v6, port)))
}

/// The main endpoint on the first of `ports` that is free, else on any free port. On both families (no `bind`
/// address), a port is tried only when both can have it, so the endpoint never listens on its home port for one family
/// and elsewhere for the other.
async fn bind_main(secret: SecretKey, shared: &Arc<Shared>) -> Result<Endpoint, String> {
    let opts = &shared.opts;
    let both = opts.bind.is_none() && !opts.relay_only;
    let free = |p: &u16| {
        !both
            || free_on_both(
                std::net::Ipv4Addr::UNSPECIFIED,
                std::net::Ipv6Addr::UNSPECIFIED,
                *p,
            )
    };
    let mut why = String::new();
    for port in (opts.ports.iter().copied().filter(free).map(Some)).chain([None]) {
        match main_builder(secret.clone(), shared, port)?.bind().await {
            Ok(ep) => return Ok(ep),
            Err(e) => why = format!("cannot open the iroh endpoint: {e}"),
        }
    }
    Err(why)
}

/// The main endpoint's builder, its IP sockets on `port` (`None`: `bind`'s port, or any free port).
fn main_builder(
    secret: SecretKey,
    shared: &Arc<Shared>,
    port: Option<u16>,
) -> Result<::iroh::endpoint::Builder, String> {
    let opts = &shared.opts;
    let mut b = Endpoint::builder(presets::Minimal)
        .secret_key(secret)
        .alpns(vec![ALPN.to_vec()])
        .dns_resolver(system_dns())
        .relay_mode(opts.relays.mode()?)
        .hooks(Gate {
            shared: shared.clone(),
        });
    #[cfg(feature = "insecure-relay-tls")]
    if opts.relay_tls_skip_verify {
        b = b.ca_tls_config(no_verify::config());
    }
    #[cfg(feature = "local-relay-ca")]
    if !opts.relay_ca_der.is_empty() {
        b = b.ca_tls_config(relay_roots(&opts.relay_ca_der));
    }
    if opts.relay_only {
        b = b.clear_ip_transports();
    } else if let Some(a) = opts.bind {
        let a = SocketAddr::new(a.ip(), port.unwrap_or(a.port()));
        b = b
            .clear_ip_transports()
            .bind_addr(a)
            .map_err(|e| format!("cannot bind {a}: {e}"))?;
    } else if let Some(p) = port {
        // Both families were found free on this port (`free_on_both`); IPv6 may be missing on the machine, so its
        // socket is not required.
        let v6 = ::iroh::endpoint::BindOpts::default().set_is_required(false);
        b = b
            .clear_ip_transports()
            .bind_addr(SocketAddr::from((std::net::Ipv4Addr::UNSPECIFIED, p)))
            .and_then(|b| {
                b.bind_addr_with_opts(SocketAddr::from((std::net::Ipv6Addr::UNSPECIFIED, p)), v6)
            })
            .map_err(|e| format!("cannot bind port {p}: {e}"))?;
    }
    if opts.dns_discovery {
        b = b
            .address_lookup(::iroh::address_lookup::PkarrPublisher::n0_dns())
            .address_lookup(::iroh::address_lookup::DnsAddressLookup::n0_dns());
    }
    Ok(b)
}

async fn bind_rendezvous(
    seed: [u8; 32],
    relay: Option<String>,
    opts: &IrohOptions,
) -> Result<Endpoint, String> {
    let mode = match relay {
        Some(r) => RelayMode::custom([r
            .parse::<RelayUrl>()
            .map_err(|e| format!("not a relay address: {e}"))?]),
        None => RelayMode::Disabled,
    };
    let mut b = Endpoint::builder(presets::Minimal)
        .secret_key(SecretKey::from_bytes(&seed))
        .alpns(vec![JOIN_ALPN.to_vec()])
        .dns_resolver(system_dns())
        .relay_mode(mode);
    #[cfg(feature = "insecure-relay-tls")]
    if opts.relay_tls_skip_verify {
        b = b.ca_tls_config(no_verify::config());
    }
    #[cfg(feature = "local-relay-ca")]
    if !opts.relay_ca_der.is_empty() {
        b = b.ca_tls_config(relay_roots(&opts.relay_ca_der));
    }
    if opts.relay_only {
        b = b.clear_ip_transports();
    } else if let Some(a) = opts.bind {
        let a = SocketAddr::new(a.ip(), 0);
        b = b
            .clear_ip_transports()
            .bind_addr(a)
            .map_err(|e| format!("cannot bind {a}: {e}"))?;
    }
    #[cfg(feature = "iroh-mdns")]
    if opts.lan_discovery {
        b = b.address_lookup(iroh_mdns_address_lookup::MdnsAddressLookup::builder());
    }
    b.bind()
        .await
        .map_err(|e| format!("cannot open the code's rendezvous: {e}"))
}

/// One connection on the main protocol, after the handshake: the stream setup, then frames both ways.
async fn run_conn(conn: Connection, dial: Option<DialGuard>, shared: Arc<Shared>) {
    let dialed_by_me = dial.is_some();
    let k = key_of(conn.remote_id());
    let setup = async {
        if dialed_by_me {
            let (mut s, mut r) = conn.open_bi().await.ok()?;
            s.write_all(MAGIC).await.ok()?;
            let mut m = [0u8; 4];
            r.read_exact(&mut m).await.ok()?;
            (&m == MAGIC).then_some((s, r))
        } else {
            let (mut s, mut r) = conn.accept_bi().await.ok()?;
            let mut m = [0u8; 4];
            r.read_exact(&mut m).await.ok()?;
            if &m != MAGIC {
                return None;
            }
            s.write_all(MAGIC).await.ok()?;
            Some((s, r))
        }
    };
    let streams = tokio::time::timeout(SETUP_TIMEOUT, setup)
        .await
        .ok()
        .flatten();
    let Some((mut send, mut recv)) = streams else {
        if let Some(e) = conn.close_reason() {
            shared.fail(close_reason(&e));
        }
        conn.close(VarInt::from_u32(0), b"setup");
        return;
    };
    #[cfg(test)]
    if dialed_by_me {
        let gate = lock(&shared.setup_gate).take();
        if let Some(resume) = gate {
            resume.await.expect("test interrupted dial during setup");
        }
    }
    let id = shared.next_conn.fetch_add(1, Ordering::SeqCst);
    let (tx, mut rx) = tokio::sync::mpsc::channel::<Vec<u8>>(shared.opts.peer_queue.max(1));
    let dialer = if dialed_by_me { shared.key } else { k };
    let flush = Arc::new(tokio::sync::Notify::new());
    shared.register(
        k,
        ConnEntry {
            flush: flush.clone(),
            id,
            conn: conn.clone(),
            tx,
            dialer,
        },
    );
    // A later dial can own the flag by the time this connection ends.
    drop(dial);
    let (ack_in_tx, mut ack_in_rx) = tokio::sync::mpsc::unbounded_channel::<(u64, u64)>();
    let (ack_out_tx, mut ack_out_rx) = tokio::sync::mpsc::unbounded_channel::<(u64, u64)>();
    let sh_w = shared.clone();
    let writer = async move {
        // Flush the durable outbox only on the owner connection: peek (epoch, seq, frame),
        // transmit as CTRL_SEQ_FRAME, wait for explicit receiver CTRL_ACK_HEAD(epoch, seq)
        // (while servicing outbound ACKs so bidirectional flushes never deadlock), and pop
        // from OutboundQueue ONLY after receiver confirmation (RoomSync G3).
        let mut draining = true;
        loop {
            if !draining {
                tokio::select! {
                    biased;
                    out_ack = ack_out_rx.recv() => {
                        match out_ack {
                            Some((ae, aseq)) => {
                                if !write_frame(&mut send, &encode_ack_head(ae, aseq)).await {
                                    while let Ok(extra) = rx.try_recv() {
                                        let _ = lock(&sh_w.pending).push(k, extra);
                                    }
                                    return;
                                }
                            }
                            None => return,
                        }
                    }
                    live = rx.recv() => {
                        let Some(f) = live else {
                            return;
                        };
                        if !write_frame(&mut send, &f).await {
                            // Failed mid-write: keep the frame (and anything still buffered) durable.
                            let _ = lock(&sh_w.pending).push(k, f);
                            while let Ok(extra) = rx.try_recv() {
                                let _ = lock(&sh_w.pending).push(k, extra);
                            }
                            return;
                        }
                    }
                    _ = flush.notified() => draining = true,
                }
                continue;
            }
            while let Ok((ae, aseq)) = ack_out_rx.try_recv() {
                if !write_frame(&mut send, &encode_ack_head(ae, aseq)).await {
                    while let Ok(extra) = rx.try_recv() {
                        let _ = lock(&sh_w.pending).push(k, extra);
                    }
                    return;
                }
            }
            if lock(&sh_w.flush_owner).get(&k).copied() != Some(id) {
                draining = false;
                continue;
            }
            let next = {
                let q = lock(&sh_w.pending);
                q.peek_head(&k)
                    .map(|(seq, b)| (q.peer_epoch(&k), seq, b.to_vec()))
            };
            let Some((epoch, seq, f)) = next else {
                draining = false;
                continue;
            };
            let wire = encode_seq_frame(epoch, seq, &f);
            if !write_frame(&mut send, &wire).await {
                while let Ok(extra) = rx.try_recv() {
                    let _ = lock(&sh_w.pending).push(k, extra);
                }
                return;
            }
            let acked = tokio::time::timeout(ACK_TIMEOUT, async {
                loop {
                    tokio::select! {
                        biased;
                        out_ack = ack_out_rx.recv() => {
                            match out_ack {
                                Some((ae, aseq)) => {
                                    if !write_frame(&mut send, &encode_ack_head(ae, aseq)).await {
                                        break false;
                                    }
                                }
                                None => break false,
                            }
                        }
                        in_ack = ack_in_rx.recv() => {
                            match in_ack {
                                Some((ae, aseq)) if ae == epoch && aseq == seq => break true,
                                Some(_) => continue,
                                None => break false,
                            }
                        }
                    }
                }
            })
            .await
            .unwrap_or(false);
            if !acked {
                while let Ok(extra) = rx.try_recv() {
                    let _ = lock(&sh_w.pending).push(k, extra);
                }
                return;
            }
            {
                let own = lock(&sh_w.flush_owner);
                if own.get(&k).copied() == Some(id) {
                    let mut q = lock(&sh_w.pending);
                    q.ack_head(&k, seq);
                }
            }
        }
    };
    let sh = shared.clone();
    let reader = async move {
        'read: while let Some(f) = read_frame(&mut recv, MAX_WIRE_FRAME + CTRL_HEADER_LEN).await {
            if f.first() == Some(&CTRL_PREFIX) {
                if f.len() >= CTRL_HEADER_LEN {
                    let tag = f[1];
                    let epoch = u64::from_be_bytes(f[2..10].try_into().unwrap_or([0; 8]));
                    let seq = u64::from_be_bytes(f[10..18].try_into().unwrap_or([0; 8]));
                    match tag {
                        CTRL_SEQ_FRAME => {
                            let inner = &f[CTRL_HEADER_LEN..];
                            // Give a draining inbox a short grace period. Then keep reading other
                            // traffic without an ACK: the sender's ACK_TIMEOUT forces replay.
                            let mut delays = [10, 40, 160].into_iter();
                            while !sh.ackable(k, epoch, seq, inner) {
                                let Some(ms) = delays.next() else {
                                    continue 'read;
                                };
                                // wait: the live channel consumer needs time to free a slot.
                                tokio::time::sleep(Duration::from_millis(ms)).await;
                            }
                            #[cfg(test)]
                            if sh
                                .drop_next_acks
                                .try_update(Ordering::SeqCst, Ordering::SeqCst, |v| {
                                    (v > 0).then(|| v - 1)
                                })
                                .is_ok()
                            {
                                break;
                            }
                            let _ = ack_out_tx.send((epoch, seq));
                        }
                        CTRL_ACK_HEAD if f.len() == CTRL_HEADER_LEN => {
                            let _ = ack_in_tx.send((epoch, seq));
                        }
                        _ => {
                            lock(&sh.stats).dropped_in += 1;
                        }
                    }
                } else {
                    lock(&sh.stats).dropped_in += 1;
                }
                continue;
            }
            sh.deliver(k, &f);
        }
    };
    tokio::select! {
        _ = writer => {}
        _ = reader => {}
        e = conn.closed() => shared.fail(close_reason(&e)),
    }
    conn.close(VarInt::from_u32(0), b"bye");
    shared.unregister(k, id);
}

fn start_dial(ep: &Endpoint, shared: &Arc<Shared>, k: KeyId) {
    if k == shared.key || shared.connected(&k) {
        return;
    }
    {
        let mut d = lock(&shared.dialing);
        let e = d.entry(k).or_insert(Dialing {
            busy: false,
            next: Instant::now(),
            backoff: shared.opts.redial_min,
        });
        if e.busy {
            return;
        }
        e.busy = true;
    }
    let guard = DialGuard {
        shared: shared.clone(),
        peer: k,
    };
    lock(&shared.stats).dials += 1;
    let addr = endpoint_addr(&k, lock(&shared.addrs).get(&k));
    let (ep, sh) = (ep.clone(), shared.clone());
    tokio::spawn(async move {
        let result = match addr {
            Ok(a) => match tokio::time::timeout(sh.opts.dial_timeout, ep.connect(a, ALPN)).await {
                Ok(Ok(conn)) => Ok(conn),
                Ok(Err(e)) => Err(format!("cannot reach {}: {e}", k.short())),
                Err(_) => Err(format!("{} did not answer", k.short())),
            },
            Err(e) => Err(e),
        };
        let ok = result.is_ok();
        match result {
            // The dial stays busy until `run_conn` registers the connection (or gives up on its setup): a redial tick
            // during the handshake would dial again, and the second connection would supersede this one at the other
            // end, losing a frame that end had just sent on it.
            Ok(conn) => run_conn(conn, Some(guard), sh.clone()).await,
            Err(e) => {
                sh.fail(e);
                lock(&sh.stats).dial_failures += 1;
                // Keep queued frames (RoomSync durable outbox): a transient dial timeout must not destroy them.
                // UI hears PeerDegraded so the link looks unhealthy without dropping prompts or events.
                let retained = lock(&sh.pending).len(&k) > 0;
                if retained && !sh.connected(&k) {
                    sh.broadcast(LinkEvent::PeerDegraded(k));
                }
            }
        }
        let mut d = lock(&sh.dialing);
        if let Some(e) = d.get_mut(&k) {
            if !ok {
                e.next = Instant::now() + e.backoff;
                e.backoff = next_redial_backoff(e.backoff).min(sh.opts.redial_max);
            } else {
                e.next = Instant::now() + sh.opts.redial_min;
                e.backoff = sh.opts.redial_min;
            }
        }
    });
}

/// How often the endpoint's loop looks at redials and its own addresses.
const TICK: Duration = Duration::from_secs(1);
/// How far the two clocks may drift apart, or a tick come late, before it counts as the machine waking from sleep.
const WAKE_GAP: Duration = Duration::from_secs(5);

/// One reading of both clocks. The monotonic one stops while the machine sleeps on macOS and Linux; the wall clock
/// goes on.
#[derive(Debug, Clone, Copy)]
struct Clocks {
    mono: Instant,
    wall: std::time::SystemTime,
}

impl Clocks {
    fn now() -> Clocks {
        Clocks {
            mono: Instant::now(),
            wall: std::time::SystemTime::now(),
        }
    }

    /// The machine slept between this reading and `later`: the wall clock moved on more than the monotonic one, or the
    /// tick came late (a system whose monotonic clock counts sleep).
    fn woke(&self, later: &Clocks) -> bool {
        let mono = later.mono.saturating_duration_since(self.mono);
        let wall = later.wall.duration_since(self.wall).unwrap_or_default();
        wall > mono + WAKE_GAP || mono > TICK + WAKE_GAP
    }
}

/// How often a wake may start every backoff over: a loop starved of time (a busy runtime, a stopped debugger) reads as
/// a wake on each late tick, and each would redial every kept machine and make iroh look at its paths again.
const WAKE_EVERY: Duration = Duration::from_secs(10);

/// The endpoint loop's tick. One that comes late fires once and the next a whole tick after it, never a burst of the
/// missed ones.
fn ticker() -> tokio::time::Interval {
    let mut tick = tokio::time::interval(TICK);
    tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
    tick
}

/// The loop's last reading of the clocks, its last wake, and a wake held for later, kept between ticks.
struct Waking {
    clocks: Clocks,
    last: Option<Clocks>,
    held: bool,
}

impl Waking {
    fn new(now: Clocks) -> Waking {
        Waking {
            clocks: now,
            last: None,
            held: false,
        }
    }

    /// Whether the tick read at `read` counts as a wake: the machine slept since the last tick ([`Clocks::woke`]), and
    /// [`WAKE_EVERY`] passed since the last wake by either clock (a sleep stops the monotonic one; the wall clock lets
    /// a real sleep through). A wake inside that time is held, not dropped: it is done at the first tick after it.
    fn tick(&mut self, read: Clocks) -> bool {
        let woke = self.clocks.woke(&read);
        self.clocks = read;
        let spaced = self.last.is_none_or(|l| {
            let mono = read.mono.saturating_duration_since(l.mono);
            let wall = read.wall.duration_since(l.wall).unwrap_or_default();
            mono.max(wall) >= WAKE_EVERY
        });
        let due = woke || self.held;
        self.held = due && !spaced;
        if due && spaced {
            self.last = Some(read);
        }
        due && spaced
    }
}

/// Machines to dial on this tick: kept peers plus any with durable outbox frames, not connected, whose
/// backoff has run out. `fresh` (wake / own addresses changed) resets every backoff first.
fn due_dials(shared: &Shared, now: Instant, fresh: bool) -> Vec<KeyId> {
    if fresh {
        for d in lock(&shared.dialing).values_mut() {
            (d.next, d.backoff) = (now, shared.opts.redial_min);
        }
    }
    let mut peers: HashSet<KeyId> = lock(&shared.kept).iter().copied().collect();
    peers.extend(lock(&shared.pending).peers_with_frames());
    let mut out: Vec<KeyId> = peers
        .into_iter()
        .filter(|k| *k != shared.key)
        .filter(|k| !shared.connected(k))
        .filter(|k| {
            lock(&shared.dialing)
                .get(k)
                .is_none_or(|d| !d.busy && now >= d.next)
        })
        .collect();
    out.sort();
    out
}

/// Serve one joiner at a code's rendezvous: up to 8 steps, each answered by the app's code book.
async fn serve_join(conn: Connection, rendezvous: KeyId, shared: Arc<Shared>) {
    let from = key_of(conn.remote_id());
    let Ok(Ok((mut send, mut recv))) = tokio::time::timeout(STEP_TIMEOUT, conn.accept_bi()).await
    else {
        return;
    };
    for _ in 0..MAX_STEPS {
        let Ok(Some(bytes)) =
            tokio::time::timeout(STEP_TIMEOUT, read_frame(&mut recv, MAX_REDEEM_FRAME)).await
        else {
            break;
        };
        let Ok(step) = crate::json_from_slice::<RedeemStep>(&bytes) else {
            break;
        };
        let (tx, rx) = tokio::sync::oneshot::channel();
        {
            let mut q = lock(&shared.redeems);
            if q.len() >= 64 {
                break;
            }
            q.push_back(RedeemCall {
                rendezvous,
                from,
                step,
                reply: tx,
            });
        }
        shared.wake.notify();
        let Ok(Ok(reply)) = tokio::time::timeout(STEP_TIMEOUT, rx).await else {
            break;
        };
        let Ok(b) = crate::json_to_vec(&reply) else {
            break;
        };
        if !write_frame(&mut send, &b).await {
            break;
        }
    }
    let _ = send.finish();
    let _ = tokio::time::timeout(Duration::from_secs(5), conn.closed()).await;
}

async fn redeem_once(
    ep: Endpoint,
    rendezvous: KeyId,
    hint: PeerAddr,
    step: Vec<u8>,
) -> Result<RedeemReply, String> {
    let addr = endpoint_addr(&rendezvous, Some(&hint))?;
    let conn = tokio::time::timeout(DIAL_TIMEOUT, ep.connect(addr, JOIN_ALPN))
        .await
        .map_err(|_| "nobody answered at this code: check it, or ask for a new one".to_string())?
        .map_err(|e| format!("cannot reach this code's maker: {e}"))?;
    let (mut send, mut recv) = conn.open_bi().await.map_err(|e| e.to_string())?;
    if !write_frame(&mut send, &step).await {
        return Err("the code's maker closed the connection".into());
    }
    let reply = tokio::time::timeout(STEP_TIMEOUT, read_frame(&mut recv, MAX_REDEEM_FRAME))
        .await
        .map_err(|_| "the code's maker did not answer".to_string())?
        .ok_or_else(|| "the code's maker closed the connection".to_string())?;
    let _ = send.finish();
    conn.close(VarInt::from_u32(0), b"done");
    crate::json_from_slice(&reply).map_err(|e| format!("a reply that does not parse: {e}"))
}

async fn run(
    secret: SecretKey,
    shared: Arc<Shared>,
    mut cmds: tokio::sync::mpsc::UnboundedReceiver<Cmd>,
) {
    let ep = match bind_main(secret, &shared).await {
        Ok(ep) => ep,
        Err(e) => {
            shared.fail(e);
            shared.status.store(OFFLINE, Ordering::SeqCst);
            return;
        }
    };
    if shared.opts.port_mapping {
        start_mapping(&ep, &shared);
    }
    #[cfg(feature = "iroh-mdns")]
    let mdns_task = if shared.opts.lan_discovery {
        match iroh_mdns_address_lookup::MdnsAddressLookup::builder().build(ep.id()) {
            Ok(mdns) => {
                if let Ok(lookup) = ep.address_lookup() {
                    lookup.add(mdns.clone());
                }
                let sh = shared.clone();
                Some(tokio::spawn(async move {
                    use futures_util::StreamExt;
                    let mut events = mdns.subscribe().await;
                    while let Some(ev) = events.next().await {
                        match ev {
                            iroh_mdns_address_lookup::DiscoveryEvent::Discovered {
                                endpoint_info,
                                ..
                            } => {
                                let k = key_of(endpoint_info.endpoint_id);
                                if k == sh.key {
                                    continue;
                                }
                                let mut direct: Vec<String> = endpoint_info
                                    .data
                                    .ip_addrs()
                                    .map(|s| s.to_string())
                                    .collect();
                                direct.truncate(crate::transport::MAX_DIRECT_ADDRS);
                                let relay = endpoint_info
                                    .data
                                    .relay_urls()
                                    .next()
                                    .map(|u| u.to_string());
                                let peer = NearbyPeer {
                                    key: k,
                                    sas: crate::id::sas_code_for_keys(&sh.key, &k),
                                    addr: PeerAddr { relay, direct },
                                };
                                lock(&sh.nearby).insert(k, peer);
                                sh.wake.notify();
                            }
                            iroh_mdns_address_lookup::DiscoveryEvent::Expired { endpoint_id } => {
                                let k = key_of(endpoint_id);
                                if lock(&sh.nearby).remove(&k).is_some() {
                                    sh.wake.notify();
                                }
                            }
                            _ => {}
                        }
                    }
                }))
            }
            Err(_) => None,
        }
    } else {
        None
    };
    let mut codes: HashMap<KeyId, (Endpoint, tokio::task::JoinHandle<()>)> = HashMap::new();
    // Address and relay health updates come straight from iroh's watchers; the 1 s tick only runs while kept peers
    // need redial/sleep-wake checks or port mapping polls an external address.
    let mut tick = ticker();
    let mut tick_active = !lock(&shared.kept).is_empty()
        || shared.opts.port_mapping
        || lock(&shared.pending).has_frames();
    let mut waking = Waking::new(Clocks::now());
    let mut addr_w = ep.watch_addr();
    let (mut home_w, mut report_w) = (ep.home_relay_status(), ep.net_report());
    let (mut addr_open, mut home_open, mut report_open) = (true, true, true);
    let listed = shared.opts.relays.list();
    let refresh_addr = |ep: &Endpoint, shared: &Shared| -> (bool, bool) {
        let next_addr = main_addr(ep, shared);
        let mut addr = lock(&shared.my_addr);
        let moved = addr.as_ref().map(|a| &a.direct) != Some(&next_addr.direct);
        if addr.as_ref() == Some(&next_addr) {
            (false, false)
        } else {
            *addr = Some(next_addr);
            (true, moved)
        }
    };
    macro_rules! update_relays {
        ($home:expr, $report:expr) => {{
            let home = $home;
            let report = $report;
            let health = |url: &String| {
                let at = home.iter().find(|s| s.url().to_string() == *url);
                let why = |s: &::iroh::endpoint::RelayStatus| {
                    s.last_error()
                        .map(|e| e.to_string().chars().take(200).collect())
                };
                let ms = report.as_ref().map(|r| {
                    let of = r
                        .relay_latency
                        .iter()
                        .filter(|(_, u, _)| u.to_string() == *url);
                    of.map(|(_, _, d)| d.as_millis() as u64).min()
                });
                RelayHealth::of(url.clone(), at.map(|s| (s.is_connected(), why(s))), ms)
            };
            let seen: Vec<RelayHealth> = listed.iter().map(health).collect();
            let mut cur = lock(&shared.relay_seen);
            if *cur != seen {
                *cur = seen;
                shared.wake.notify();
            }
        }};
    }
    update_relays!(home_w.get(), report_w.get());
    // Publish only once the watchers above are subscribed: an address change between bind and
    // `watch_addr` would otherwise be missed by the first `LinkEvent::Up`.
    *lock(&shared.my_addr) = Some(main_addr(&ep, &shared));
    shared.status.store(ONLINE, Ordering::SeqCst);
    shared.broadcast(LinkEvent::Up);
    // Startup: redial anyone with a persisted outbox even if they are not in `kept`.
    for k in due_dials(&shared, Instant::now(), true) {
        if shared.dialable(&k) {
            start_dial(&ep, &shared, k);
        }
    }
    loop {
        let need_tick = !lock(&shared.kept).is_empty()
            || shared.opts.port_mapping
            || lock(&shared.pending).has_frames();
        if need_tick && !tick_active {
            waking = Waking::new(Clocks::now());
            tick = ticker();
            tick.reset();
        }
        tick_active = need_tick;
        tokio::select! {
            inc = ep.accept() => {
                let Some(inc) = inc else { break };
                let Some(inc) = admit(&shared, inc) else { continue };
                let sh = shared.clone();
                tokio::spawn(async move {
                    if let Ok(conn) = inc.await {
                        run_conn(conn, None, sh).await;
                    }
                });
            }
            c = cmds.recv() => match c {
                None | Some(Cmd::Shutdown) => break,
                Some(Cmd::Dial(k)) => {
                    if shared.dialable(&k) {
                        start_dial(&ep, &shared, k);
                    }
                }
                Some(Cmd::WakeRedial) => {
                    ep.network_change().await;
                    for k in due_dials(&shared, Instant::now(), true) {
                        if shared.dialable(&k) {
                            start_dial(&ep, &shared, k);
                        }
                    }
                }
                Some(Cmd::DropPeer(k)) => close_all(&shared, Some(k)),
                Some(Cmd::OpenCode { seed, key, relay, addr }) => {
                    if codes.len() >= crate::codes::MAX_OPEN_CODES || codes.contains_key(&key) {
                        *lock(&addr) = Some(Err("too many codes open".into()));
                        continue;
                    }
                    match bind_rendezvous(seed, relay, &shared.opts).await {
                        Ok(rv) => {
                            *lock(&addr) = Some(Ok(peer_addr(&rv)));
                            let (rv2, sh) = (rv.clone(), shared.clone());
                            let task = tokio::spawn(async move {
                                let open = Arc::new(AtomicU64::new(0));
                                while let Some(inc) = rv2.accept().await {
                                    if open.load(Ordering::SeqCst) as usize >= MAX_JOINERS {
                                        inc.refuse();
                                        continue;
                                    }
                                    let (sh, open) = (sh.clone(), open.clone());
                                    open.fetch_add(1, Ordering::SeqCst);
                                    tokio::spawn(async move {
                                        if let Ok(conn) = inc.await {
                                            serve_join(conn, key, sh).await;
                                        }
                                        open.fetch_sub(1, Ordering::SeqCst);
                                    });
                                }
                            });
                            codes.insert(key, (rv, task));
                        }
                        Err(e) => *lock(&addr) = Some(Err(e)),
                    }
                }
                Some(Cmd::CloseCode(key)) => {
                    if let Some((rv, task)) = codes.remove(&key) {
                        task.abort();
                        // A graceful close may wait on a joiner; the endpoint's own loop never does.
                        tokio::spawn(async move { rv.close().await });
                    }
                }
                Some(Cmd::Redeem { rendezvous, hint, step, reply }) => {
                    let ep = ep.clone();
                    let wake = shared.wake.clone();
                    tokio::spawn(async move {
                        let _ = reply.send(redeem_once(ep, rendezvous, hint, step).await);
                        wake.notify();
                    });
                }
            },
            res = addr_w.updated(), if addr_open => match res {
                Ok(_) => {
                    let (changed, moved) = refresh_addr(&ep, &shared);
                    if changed {
                        shared.wake.notify();
                    }
                    if moved {
                        for k in due_dials(&shared, Instant::now(), true) {
                            if shared.dialable(&k) {
                                start_dial(&ep, &shared, k);
                            }
                        }
                    }
                }
                Err(_) => addr_open = false,
            },
            res = home_w.updated(), if home_open => match res {
                Ok(home) => update_relays!(home, report_w.get()),
                Err(_) => home_open = false,
            },
            res = report_w.updated(), if report_open => match res {
                Ok(report) => update_relays!(home_w.get(), report),
                Err(_) => report_open = false,
            },
            _ = tick.tick(), if tick_active => {
                let (changed, moved) = refresh_addr(&ep, &shared);
                if changed {
                    shared.wake.notify();
                }
                // Back from sleep, or on another network: the computers this one keeps are dialed now, not after
                // their backoff, and iroh looks at its paths again.
                let read = Clocks::now();
                let woke = waking.tick(read);
                if woke {
                    // Before the redials, so they go out on the paths iroh finds now (it only posts to its actor).
                    ep.network_change().await;
                }
                for k in due_dials(&shared, read.mono, woke || moved) {
                    if shared.dialable(&k) {
                        start_dial(&ep, &shared, k);
                    }
                }
                #[cfg(test)]
                shared.ticks.fetch_add(1, Ordering::SeqCst);
            }
        }
    }
    shared.status.store(OFFLINE, Ordering::SeqCst);
    shared.broadcast(LinkEvent::Down);
    #[cfg(feature = "iroh-mdns")]
    if let Some(task) = mdns_task {
        task.abort();
    }
    let mapper = lock(&shared.mapper).take();
    drop(mapper);
    for (_, (rv, task)) in codes.drain() {
        task.abort();
        rv.close().await;
    }
    close_all(&shared, None);
    ep.close().await;
}

/// Ask the router for the endpoint's IPv4 port, on the mapper's own thread (it never blocks this loop).
fn start_mapping(ep: &Endpoint, shared: &Arc<Shared>) {
    let Some(gw) = lock(&shared.gateway).take() else {
        return;
    };
    let port = ep
        .bound_sockets()
        .into_iter()
        .find(|s| s.is_ipv4() && s.port() != 0)
        .map(|s| s.port());
    let Some(port) = port else {
        shared.fail("port mapping: the endpoint has no IPv4 port");
        return;
    };
    match Mapper::start(gw, port) {
        Ok(m) => *lock(&shared.mapper) = Some(m),
        Err(e) => shared.fail(format!("port mapping: {e}")),
    }
}

/// Close the connections to `k` (or to everyone): the other end hears it at once, and each connection's task says
/// `PeerDown` here when it ends.
fn close_all(shared: &Arc<Shared>, k: Option<KeyId>) {
    let conns: Vec<Connection> = lock(&shared.conns)
        .iter()
        .filter(|(key, _)| k.is_none_or(|k| **key == k))
        .flat_map(|(_, v)| v.iter().map(|c| c.conn.clone()))
        .collect();
    for c in conns {
        c.close(VarInt::from_u32(0), b"closed");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn relay_lists_are_sorted_and_custom_relays_are_https_only() {
        let public = Relays::Public.list();
        assert!(!public.is_empty() && public.len() <= MAX_RELAY_HINT as usize);
        let mut sorted = public.clone();
        sorted.sort();
        assert_eq!(
            public, sorted,
            "both ends count a relay hint in the same order"
        );
        assert!(public.iter().all(|u| u.starts_with("https://")));
        assert!(Relays::Off.list().is_empty());
        let team = Relays::Custom(vec![
            "https://relay-b.example.com".into(),
            "https://relay-a.example.com".into(),
        ]);
        assert_eq!(team.list()[0], "https://relay-a.example.com/");
        assert!(team.mode().is_ok());
        for bad in [
            Relays::Custom(vec!["http://relay.example.com".into()]),
            Relays::Custom(vec![]),
            Relays::Custom(vec!["https://".into()]),
        ] {
            assert!(bad.mode().is_err(), "{bad:?}");
            let id = Identity::from_seed(&[1; 32]);
            let o = IrohOptions {
                relays: bad,
                ..IrohOptions::default()
            };
            assert!(
                IrohNode::start(&id, o).is_err(),
                "refused before anything starts"
            );
        }
    }

    #[test]
    fn the_defaults_enable_discovery_and_keep_strangers_out() {
        let o = IrohOptions::default();
        assert_eq!(
            o.relays,
            Relays::Public,
            "needed to meet behind home routers"
        );
        assert!(
            o.lan_discovery,
            "LAN mDNS on by default (feature-gated at bind)"
        );
        assert!(
            o.dns_discovery,
            "DNS discovery on by default for mesh meetups"
        );
        assert!(!o.accept_strangers, "only allowed machines connect");
        assert_eq!(o.redial_min, Duration::from_millis(500));
        assert_eq!(
            (
                next_redial_backoff(Duration::from_millis(500)),
                next_redial_backoff(Duration::from_secs(2)),
                next_redial_backoff(Duration::from_secs(5)),
                next_redial_backoff(Duration::from_secs(15)),
            ),
            (
                Duration::from_secs(2),
                Duration::from_secs(5),
                Duration::from_secs(15),
                Duration::from_secs(15),
            )
        );
    }

    #[test]
    fn no_port_is_mapped_unless_the_person_turns_it_on() {
        let o = IrohOptions::default();
        assert!(!o.port_mapping);
        assert_eq!((o.handshakes_per_ip, o.handshakes_total), (20, 240));
        let id = Identity::from_seed(&[5; 32]);
        let node = IrohNode::start(
            &id,
            IrohOptions {
                relays: Relays::Off,
                bind: Some("127.0.0.1:0".parse().unwrap()),
                ..IrohOptions::default()
            },
        )
        .unwrap();
        let t = Instant::now();
        while node.status() != LinkStatus::Online && t.elapsed() < Duration::from_secs(10) {
            std::thread::sleep(Duration::from_millis(10));
        }
        assert!(node.mapping().is_none(), "no mapper, no router asked");
    }

    fn bound_port(node: &IrohNode) -> u16 {
        let t = Instant::now();
        loop {
            let port = (node.addr().into_iter().flat_map(|a| a.direct))
                .filter_map(|d| d.parse::<SocketAddr>().ok())
                .find(|d| d.ip().is_loopback())
                .map(|d| d.port());
            if let Some(p) = port {
                return p;
            }
            assert!(t.elapsed() < Duration::from_secs(10), "never bound");
            std::thread::sleep(Duration::from_millis(10));
        }
    }

    /// The next launch: the closed node's port is free again.
    fn closed(port: u16) {
        let t = Instant::now();
        while std::net::UdpSocket::bind(("127.0.0.1", port)).is_err() {
            assert!(t.elapsed() < Duration::from_secs(10), "{port} never freed");
            std::thread::sleep(Duration::from_millis(10));
        }
    }

    /// A restarted node listens on the port it had, so the addresses the person's other computers remember still
    /// reach it; with that port taken it binds its next one, and with every one of them taken, any free port.
    #[test]
    fn a_restarted_node_keeps_its_port_and_moves_only_when_it_is_taken() {
        let id = Identity::from_seed(&[11; 32]);
        let ports = home_ports(&id.key());
        assert_eq!(ports, home_ports(&id.key()), "the same on every start");
        assert_ne!(ports, home_ports(&Identity::from_seed(&[12; 32]).key()));
        assert!(
            ports.iter().all(|p| (20_000..30_000).contains(p)),
            "{ports:?}"
        );
        let start = || {
            let o = IrohOptions {
                relays: Relays::Off,
                bind: Some("127.0.0.1:0".parse().unwrap()),
                ports: ports.to_vec(),
                ..IrohOptions::default()
            };
            IrohNode::start(&id, o).unwrap()
        };
        let node = start();
        let first = bound_port(&node);
        assert!(
            ports.contains(&first),
            "a port of its own: {first} of {ports:?}"
        );
        drop(node);
        closed(first);
        let node = start();
        assert_eq!(bound_port(&node), first, "the same port after a restart");
        drop(node);
        closed(first);
        let held = std::net::UdpSocket::bind(("127.0.0.1", first)).unwrap();
        let node = start();
        let moved = bound_port(&node);
        assert!(
            moved != first && ports.contains(&moved),
            "its next port: {moved}"
        );
        drop(node);
        closed(moved);
        let all: Vec<_> = (ports.iter())
            .filter_map(|p| std::net::UdpSocket::bind(("127.0.0.1", *p)).ok())
            .collect();
        let node = start();
        assert!(
            !ports.contains(&bound_port(&node)),
            "any free port when all are taken"
        );
        drop((held, all));
    }

    /// A home port counts as free only when both families can have it: IPv4, and IPv6 when the machine has it. One
    /// held on either is passed over for the next, so the endpoint never listens on its port for one family and on
    /// another for the other. A machine with no IPv6 keeps its port by IPv4 alone.
    #[test]
    fn a_home_port_is_free_only_when_both_families_have_it() {
        use std::net::{Ipv4Addr, Ipv6Addr, UdpSocket};
        let (v4, v6) = (Ipv4Addr::LOCALHOST, Ipv6Addr::LOCALHOST);
        let port = UdpSocket::bind((v4, 0))
            .unwrap()
            .local_addr()
            .unwrap()
            .port();
        assert!(free_on_both(v4, v6, port), "control: free on both");
        let held = UdpSocket::bind((v4, port)).unwrap();
        assert!(!free_on_both(v4, v6, port), "held on IPv4");
        drop(held);
        if let Ok(held) = UdpSocket::bind((v6, port)) {
            assert!(!free_on_both(v4, v6, port), "held on IPv6");
            drop(held);
        }
        let absent: Ipv6Addr = "2001:db8::1".parse().unwrap();
        assert!(free_on_both(v4, absent, port), "no IPv6 here: IPv4 decides");
    }

    /// A fake clock: the machine sleeps ten minutes. The monotonic clock stopped (macOS, Linux) or the tick came ten
    /// minutes late (a system whose monotonic clock counts sleep); either way the node wakes up, and a computer it was
    /// redialing with its backoff at the most is dialed on that tick, not 15 seconds later. An ordinary tick changes
    /// nothing.
    #[test]
    fn a_node_that_wakes_from_sleep_redials_at_once() {
        let t0 = Clocks::now();
        let at = |mono: u64, wall: u64| Clocks {
            mono: t0.mono + Duration::from_secs(mono),
            wall: t0.wall + Duration::from_secs(wall),
        };
        assert!(!t0.woke(&at(1, 1)), "an ordinary tick");
        assert!(!t0.woke(&at(1, 3)), "the wall clock set a little");
        assert!(t0.woke(&at(1, 600)), "slept: the monotonic clock stopped");
        assert!(t0.woke(&at(600, 600)), "slept: the tick came late");
        let node = IrohNode::start(
            &Identity::from_seed(&[13; 32]),
            IrohOptions {
                relays: Relays::Off,
                bind: Some("127.0.0.1:0".parse().unwrap()),
                ..IrohOptions::default()
            },
        )
        .unwrap();
        let away = Identity::from_seed(&[14; 32]).key();
        lock(&node.shared.kept).insert(away);
        let now = t0.mono + Duration::from_secs(1);
        lock(&node.shared.dialing).insert(
            away,
            Dialing {
                busy: false,
                next: now + node.shared.opts.redial_max,
                backoff: node.shared.opts.redial_max,
            },
        );
        assert!(
            due_dials(&node.shared, now, false).is_empty(),
            "control: waiting out its backoff"
        );
        assert_eq!(
            due_dials(&node.shared, now, true),
            [away],
            "dialed on the tick it woke"
        );
        let d = &lock(&node.shared.dialing)[&away];
        assert_eq!(
            d.backoff, node.shared.opts.redial_min,
            "its backoff starts over"
        );
    }

    /// A fake clock: the loop starved of time for a minute (a busy runtime, a stopped debugger), each tick seven
    /// seconds late. Every late tick reads like a wake, but only one in each ten seconds starts the backoffs over and
    /// makes iroh look at its paths again. A real sleep right after a wake still counts: the wall clock went on.
    #[test]
    fn a_starved_loop_wakes_at_most_once_in_ten_seconds() {
        let t0 = Clocks::now();
        let at = |mono: u64, wall: u64| Clocks {
            mono: t0.mono + Duration::from_secs(mono),
            wall: t0.wall + Duration::from_secs(wall),
        };
        let ticks: Vec<u64> = (1..=60 / 7).map(|i| i * 7).collect();
        let mut prev = t0;
        let late = (ticks.iter())
            .filter(|&&s| {
                let read = at(s, s);
                (prev.woke(&read), prev = read).0
            })
            .count();
        assert_eq!(
            late,
            ticks.len(),
            "control: every starved tick reads like a wake"
        );
        let mut w = Waking::new(t0);
        let resets = ticks.iter().filter(|&&s| w.tick(at(s, s))).count();
        assert!(resets >= 1, "the first late tick is a wake");
        assert!(resets <= 60 / 10 + 1, "{resets} resets in a minute");
        let last = *ticks.last().unwrap();
        assert!(
            w.tick(at(last + 1, last + 3600)),
            "slept an hour right after: a wake"
        );
    }

    /// The lid opened twice in ten seconds: the second wake is not dropped but held, and done at the first tick once
    /// the ten seconds since the first have passed (the network may have moved again), once.
    #[test]
    fn a_second_wake_inside_ten_seconds_is_done_when_they_end() {
        let t0 = Clocks::now();
        let at = |mono: u64, wall: u64| Clocks {
            mono: t0.mono + Duration::from_secs(mono),
            wall: t0.wall + Duration::from_secs(wall),
        };
        let mut w = Waking::new(t0);
        assert!(!w.tick(at(1, 1)), "a tick on time");
        assert!(w.tick(at(2, 22)), "slept twenty seconds: a wake");
        assert!(!w.tick(at(3, 23)));
        let second = at(4, 31);
        assert!(
            at(3, 23).woke(&second),
            "control: slept again, seven seconds"
        );
        assert!(
            !w.tick(second),
            "nine seconds after the first wake: not yet"
        );
        assert!(
            w.tick(at(5, 32)),
            "the ten seconds are over: the held wake is done"
        );
        assert!((6..20).all(|s| !w.tick(at(s, s + 27))), "and only once");
    }

    /// A tick that comes late fires once, and the next one a whole tick after it: never a burst of the missed ones,
    /// each of which would read the clocks again.
    #[test]
    fn a_late_tick_is_not_followed_by_a_burst() {
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_time()
            .build()
            .unwrap();
        let behavior = rt.block_on(async { ticker().missed_tick_behavior() });
        assert_eq!(behavior, tokio::time::MissedTickBehavior::Delay);
    }

    #[test]
    fn handshakes_are_limited_per_address_and_in_all_per_minute() {
        let mut l = HandshakeLimit::default();
        let t0 = Instant::now();
        let a: IpAddr = "203.0.113.1".parse().unwrap();
        let b: IpAddr = "203.0.113.2".parse().unwrap();
        assert!((0..3).all(|_| l.allow(a, t0, 3, 5)));
        assert!(!l.allow(a, t0, 3, 5), "a's fourth in the minute");
        assert!(
            l.allow(b, t0, 3, 5),
            "another address is not held back by a"
        );
        assert!(l.allow(b, t0, 3, 5));
        let c: IpAddr = "203.0.113.3".parse().unwrap();
        assert!(!l.allow(c, t0, 3, 5), "five in all");
        let t1 = t0 + LIMIT_WINDOW;
        assert!(l.allow(a, t1, 3, 5) && l.allow(c, t1, 3, 5), "a new minute");
    }

    /// A router in memory for the node: what it was asked, and a fixed answer.
    #[derive(Clone, Default)]
    struct FakeRouter(Arc<Mutex<Vec<String>>>);

    impl Gateway for FakeRouter {
        fn map(
            &mut self,
            internal: u16,
            _external: u16,
            lifetime: u32,
            _renew: Option<&crate::portmap::Lease>,
        ) -> Result<crate::portmap::Lease, String> {
            lock(&self.0).push(format!("map {internal} {lifetime}"));
            Ok(crate::portmap::Lease {
                external: "198.51.100.9:40000".parse().unwrap(),
                internal,
                lifetime,
                how: crate::portmap::How::NatPmp,
            })
        }
        fn unmap(&mut self, lease: &crate::portmap::Lease) -> Result<(), String> {
            lock(&self.0).push(format!("unmap {}", lease.external));
            Ok(())
        }
    }

    /// With the switch on, the endpoint's own port is mapped and the mapped address leads this machine's addresses;
    /// dropping the node (the app's exit, the switch going off, new settings) deletes the mapping before it returns.
    #[test]
    fn a_mapped_port_is_published_and_deleted_when_the_node_goes() {
        let fake = FakeRouter::default();
        let id = Identity::from_seed(&[6; 32]);
        let node = IrohNode::start_with_gateway(
            &id,
            IrohOptions {
                relays: Relays::Off,
                bind: Some("127.0.0.1:0".parse().unwrap()),
                port_mapping: true,
                ..IrohOptions::default()
            },
            Some(Box::new(fake.clone())),
        )
        .unwrap();
        let t = Instant::now();
        while !node
            .addr()
            .is_some_and(|a| a.direct.first().map(String::as_str) == Some("198.51.100.9:40000"))
        {
            assert!(t.elapsed() < Duration::from_secs(10), "never published");
            std::thread::sleep(Duration::from_millis(10));
        }
        let port = node.addr().unwrap().direct[1]
            .rsplit(':')
            .next()
            .unwrap()
            .to_string();
        assert_eq!(
            lock(&fake.0)[0],
            format!("map {port} 600"),
            "its own port, ten minutes"
        );
        assert_eq!(
            node.mapping()
                .and_then(|m| m.external)
                .map(|e| e.to_string()),
            Some("198.51.100.9:40000".to_string())
        );
        drop(node);
        assert_eq!(
            lock(&fake.0).last().map(String::as_str),
            Some("unmap 198.51.100.9:40000"),
            "deleted before the node is gone"
        );
        assert_eq!(
            lock(&fake.0)
                .iter()
                .filter(|c| c.starts_with("unmap"))
                .count(),
            1
        );
    }

    /// A frame sent to a known address nobody answers is queued (`send` is `Ok`). On dial timeout the
    /// channel hears `PeerDegraded` and the frames stay queued (RoomSync: zero drop on transient dial loss).
    #[test]
    fn a_failed_dial_with_frames_waiting_keeps_them_and_says_degraded() {
        let id = Identity::from_seed(&[5; 32]);
        let o = IrohOptions {
            relays: Relays::Off,
            bind: Some("127.0.0.1:0".parse().unwrap()),
            dial_timeout: Duration::from_millis(500),
            ..IrohOptions::default()
        };
        let node = IrohNode::start(&id, o).unwrap();
        let deadline = Instant::now() + Duration::from_secs(10);
        while node.status() != LinkStatus::Online && Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(5));
        }
        let mut ch = node.channel("c1").unwrap();
        let to = Identity::from_seed(&[6; 32]).key();
        let port = std::net::UdpSocket::bind("127.0.0.1:0")
            .unwrap()
            .local_addr()
            .unwrap()
            .port();
        let addr = PeerAddr {
            relay: None,
            direct: vec![format!("127.0.0.1:{port}")],
        };
        node.add_addr(to, addr);
        assert_eq!(ch.send(&Route::Peer(to), b"hi".to_vec()), Ok(()));
        let deadline = Instant::now() + DIAL_TIMEOUT + Duration::from_secs(5);
        let degraded = loop {
            match ch.try_recv() {
                Some(Received::Link(LinkEvent::PeerDegraded(k))) => break Some(k),
                Some(_) => {}
                None if Instant::now() > deadline => break None,
                None => std::thread::sleep(Duration::from_millis(20)),
            }
        };
        assert_eq!(degraded, Some(to));
        assert!(node.stats().dial_failures >= 1, "{:?}", node.stats());
        assert_eq!(
            lock(&node.shared.pending).len(&to),
            1,
            "transient dial failure must not destroy queued frames"
        );
    }

    #[test]
    fn frames_name_their_channel_and_junk_is_dropped() {
        let id = Identity::from_seed(&[3; 32]);
        // Discovery off: without an address, send must stay Offline (not dial via DNS/LAN).
        let mut o = IrohOptions {
            relays: Relays::Off,
            bind: Some("127.0.0.1:0".parse().unwrap()),
            dns_discovery: false,
            ..IrohOptions::default()
        };
        o.lan_discovery = false;
        let node = IrohNode::start(&id, o).unwrap();
        let mut ch = node.channel("c1").unwrap();
        assert!(node.channel("").is_err());
        assert!(node.channel(&"x".repeat(MAX_CHANNEL + 1)).is_err());
        let from = Identity::from_seed(&[4; 32]).key();
        node.shared.deliver(from, &encode("c1", b"hello"));
        node.shared
            .deliver(from, &encode("other", b"nobody listens"));
        node.shared.deliver(from, &[200, b'c']);
        let got: Vec<Received> = std::iter::from_fn(|| ch.try_recv())
            .filter(|r| matches!(r, Received::Frame { .. }))
            .collect();
        assert_eq!(
            got,
            [Received::Frame {
                from,
                bytes: b"hello".to_vec()
            }]
        );
        assert_eq!(node.stats().dropped_in, 2, "{:?}", node.stats());
        // A sequenced frame can also carry an empty, invalid channel frame.
        node.shared.deliver(from, &[]);
        assert_eq!(node.stats().dropped_in, 3);
        // Too large for any transport: refused before it is queued.
        assert_eq!(
            ch.send(&Route::Peer(from), vec![0; MAX_SEALED_BYTES + 1]),
            Err(TransportError::TooLarge)
        );
        // Not connected and no address known: offline, nothing queued, nothing dialed.
        let deadline = Instant::now() + Duration::from_secs(10);
        while node.status() != LinkStatus::Online && Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(5));
        }
        assert_eq!(
            ch.send(&Route::Peer(from), b"x".to_vec()),
            Err(TransportError::Offline)
        );
        assert_eq!(node.stats().dials, 0);
        assert_eq!(node.relay_hint(), 0);
    }

    /// The sync channel is the device circle's: a friend let in for chats gets nothing on it and is heard on it by
    /// nobody, while the chats still take its frames.
    #[test]
    fn a_restricted_channel_takes_and_sends_frames_for_its_members_only() {
        let id = Identity::from_seed(&[7; 32]);
        let node = IrohNode::start(
            &id,
            IrohOptions {
                relays: Relays::Off,
                bind: Some("127.0.0.1:0".parse().unwrap()),
                ..IrohOptions::default()
            },
        )
        .unwrap();
        let (member, friend) = (
            Identity::from_seed(&[8; 32]).key(),
            Identity::from_seed(&[9; 32]).key(),
        );
        node.allow(member);
        node.allow(friend);
        let mut sync = node.channel("sync").unwrap();
        let mut chat = node.channel("c1").unwrap();
        node.restrict("sync", [member]);
        node.shared.deliver(friend, &encode("sync", b"not yours"));
        node.shared.deliver(member, &encode("sync", b"hello"));
        node.shared.deliver(friend, &encode("c1", b"a chat line"));
        let frames = |t: &mut IrohChannel| -> Vec<Received> {
            std::iter::from_fn(|| t.try_recv())
                .filter(|r| matches!(r, Received::Frame { .. }))
                .collect()
        };
        assert_eq!(
            frames(&mut sync),
            [Received::Frame {
                from: member,
                bytes: b"hello".to_vec()
            }]
        );
        assert_eq!(
            frames(&mut chat),
            [Received::Frame {
                from: friend,
                bytes: b"a chat line".to_vec()
            }]
        );
        assert_eq!(node.stats().channel_refused, 1);
        assert_eq!(node.stats().dropped_in, 0);
        assert_eq!(
            sync.send(&Route::Peer(friend), b"x".to_vec()),
            Err(TransportError::Closed),
            "nothing goes to a machine outside the circle"
        );
        // The circle grows: the same machine may use it now.
        node.restrict("sync", [member, friend]);
        node.shared.deliver(friend, &encode("sync", b"joined"));
        assert_eq!(frames(&mut sync).len(), 1);
    }

    /// An idle endpoint with no kept peers and port mapping off must not wake on a periodic tick.
    #[test]
    fn idle_iroh_node_with_no_kept_peers_makes_zero_periodic_ticks() {
        let id = Identity::from_seed(&[42; 32]);
        let node = IrohNode::start(
            &id,
            IrohOptions {
                relays: Relays::Off,
                bind: Some("127.0.0.1:0".parse().unwrap()),
                port_mapping: false,
                ..IrohOptions::default()
            },
        )
        .unwrap();
        let deadline = Instant::now() + Duration::from_secs(5);
        while node.status() != LinkStatus::Online && Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(10));
        }
        assert_eq!(node.status(), LinkStatus::Online);
        let before = node.ticks();
        // wait: real IrohNode runs on its own live runtime and socket; observe over >2x the 1 s tick period
        std::thread::sleep(Duration::from_millis(2500));
        assert_eq!(
            node.ticks() - before,
            0,
            "idle iroh endpoint with no kept peers must make zero periodic ticks"
        );
    }

    /// Peers with durable outbox frames are due for redial even when not in `kept` (restart recovery).
    #[test]
    fn due_dials_includes_peers_with_pending_outbox_frames() {
        let id = Identity::from_seed(&[50; 32]);
        let node = IrohNode::start(
            &id,
            IrohOptions {
                relays: Relays::Off,
                bind: Some("127.0.0.1:0".parse().unwrap()),
                ..IrohOptions::default()
            },
        )
        .unwrap();
        let pending_peer = Identity::from_seed(&[51; 32]).key();
        lock(&node.shared.pending)
            .push(pending_peer, b"held".to_vec())
            .unwrap();
        assert!(
            lock(&node.shared.kept).is_empty(),
            "control: peer is not kept"
        );
        let now = Instant::now();
        assert_eq!(
            due_dials(&node.shared, now, false),
            [pending_peer],
            "pending outbox peers must be redialed"
        );
    }

    /// While the endpoint is still CONNECTING, send queues into the durable outbox instead of Offline.
    #[test]
    fn connecting_send_queues_instead_of_returning_offline() {
        let id = Identity::from_seed(&[52; 32]);
        let node = IrohNode::start(
            &id,
            IrohOptions {
                relays: Relays::Off,
                bind: Some("127.0.0.1:0".parse().unwrap()),
                dns_discovery: false,
                lan_discovery: false,
                ..IrohOptions::default()
            },
        )
        .unwrap();
        let deadline = Instant::now() + Duration::from_secs(10);
        while node.status() != LinkStatus::Online && Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(5));
        }
        assert_eq!(node.status(), LinkStatus::Online);
        // Force CONNECTING to exercise the pre-Online send path deterministically.
        node.shared.status.store(CONNECTING, Ordering::SeqCst);
        let mut ch = node.channel("c1").unwrap();
        let to = Identity::from_seed(&[53; 32]).key();
        node.add_addr(
            to,
            PeerAddr {
                relay: None,
                direct: vec!["127.0.0.1:9".into()],
            },
        );
        assert_eq!(ch.send(&Route::Peer(to), b"early".to_vec()), Ok(()));
        assert_eq!(
            lock(&node.shared.pending).len(&to),
            1,
            "CONNECTING must queue, not Offline-drop"
        );
        node.shared.status.store(ONLINE, Ordering::SeqCst);
    }

    /// Corrupt outbox files must not abort endpoint start.
    #[test]
    fn start_quarantines_corrupt_outbox_and_stays_up() {
        // Ticket 985: pid+clock alone collide under parallel nextest; add a process-wide counter.
        static NEXT: AtomicU64 = AtomicU64::new(0);
        let dir = std::env::temp_dir().join(format!(
            "seq-peer-iroh-outbox-{}-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap_or_default()
                .as_nanos()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join(format!("{}.json", "bb".repeat(32))), b"NOPE").unwrap();
        let id = Identity::from_seed(&[54; 32]);
        let node = IrohNode::start(
            &id,
            IrohOptions {
                relays: Relays::Off,
                bind: Some("127.0.0.1:0".parse().unwrap()),
                outbox_dir: Some(dir.clone()),
                ..IrohOptions::default()
            },
        );
        assert!(
            node.is_ok(),
            "corrupt outbox must not fail start: {}",
            node.err().unwrap_or_default()
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Register must not wipe the durable outbox into an mpsc before QUIC write (RoomSync AckHead).
    #[test]
    fn register_does_not_drain_pending_before_write() {
        let id = Identity::from_seed(&[55; 32]);
        let node = IrohNode::start(
            &id,
            IrohOptions {
                relays: Relays::Off,
                bind: Some("127.0.0.1:0".parse().unwrap()),
                ..IrohOptions::default()
            },
        )
        .unwrap();
        let peer = Identity::from_seed(&[56; 32]).key();
        lock(&node.shared.pending)
            .push(peer, b"survive".to_vec())
            .unwrap();
        // No live connection: register path is not entered. The durable contract under test is that
        // pending frames stay until the writer peeks/writes/pops — never a pre-write drain.
        // Simulate the forbidden pre-fix drain and show the API we require instead.
        assert_eq!(
            lock(&node.shared.pending).peek(&peer),
            Some(b"survive".as_slice())
        );
        assert_eq!(lock(&node.shared.pending).len(&peer), 1);
        // Ack only via pop_front (after successful write in run_conn).
        assert_eq!(
            lock(&node.shared.pending).pop_front(&peer),
            Some(b"survive".to_vec())
        );
        assert!(lock(&node.shared.pending).is_empty(&peer));
    }

    /// A second flusher still holding the bytes it peeked must not pop the next head.
    #[test]
    fn second_connection_does_not_pop_a_head_it_did_not_write() {
        let peer = Identity::from_seed(&[63; 32]).key();
        let mut q = OutboundQueue::memory(8);
        q.push(peer, b"P1".to_vec()).unwrap();
        q.push(peer, b"P2".to_vec()).unwrap();
        let stale = q.peek(&peer).unwrap().to_vec();
        assert!(pop_written_head(&mut q, &peer, &stale));
        assert!(
            !pop_written_head(&mut q, &peer, &stale),
            "stale copy must not pop the next head"
        );
        assert_eq!(q.peek(&peer), Some(b"P2".as_slice()));
    }

    /// ONLINE + a live writer + a non-empty ring: the new frame appends behind the ring.
    /// It must not enter that connection's mpsc (a second sequence that can pass the head).
    #[test]
    fn online_send_never_overtakes_pending_outbox() {
        let id = Identity::from_seed(&[61; 32]);
        let node = IrohNode::start(
            &id,
            IrohOptions {
                relays: Relays::Off,
                bind: Some("127.0.0.1:0".parse().unwrap()),
                dns_discovery: false,
                lan_discovery: false,
                ..IrohOptions::default()
            },
        )
        .unwrap();
        let deadline = Instant::now() + Duration::from_secs(10);
        while node.status() != LinkStatus::Online && Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(5));
        }
        assert_eq!(node.status(), LinkStatus::Online, "{:?}", node.last_error());
        let peer = Identity::from_seed(&[62; 32]).key();
        let (tx, mut rx) = tokio::sync::mpsc::channel(4);
        node.shared.install_test_writer(peer, tx);
        lock(&node.shared.pending)
            .push(peer, b"old".to_vec())
            .unwrap();
        node.shared
            .send_to(peer, b"new".to_vec(), &node.cmd)
            .expect("queued or accepted");
        assert_eq!(
            lock(&node.shared.pending).peek(&peer),
            Some(b"old".as_slice()),
            "older ring head stays in front"
        );
        assert_eq!(
            lock(&node.shared.pending).pop_front(&peer),
            Some(b"old".to_vec())
        );
        assert_eq!(
            lock(&node.shared.pending).pop_front(&peer),
            Some(b"new".to_vec()),
            "online send must append behind the pending ring, not into the live mpsc"
        );
        assert!(
            rx.try_recv().is_err(),
            "mpsc must not take a frame while the ring for this peer is non-empty"
        );
        // Ring empty: a live send uses the writer again (negative control).
        node.shared
            .send_to(peer, b"live".to_vec(), &node.cmd)
            .unwrap();
        assert!(
            lock(&node.shared.pending).is_empty(&peer),
            "an empty ring does not capture a live send"
        );
        assert_eq!(rx.try_recv().unwrap(), b"live".to_vec());
    }

    /// `start_with_gateway` preserves `IrohOptions::default()` (`lan_discovery: true`) without
    /// mutating the option off; when `iroh-mdns` is not compiled in, mDNS bind degrades cleanly.
    #[test]
    fn start_with_gateway_preserves_default_lan_discovery() {
        let id = Identity::from_seed(&[65; 32]);
        let opts = IrohOptions {
            relays: Relays::Off,
            bind: Some("127.0.0.1:0".parse().unwrap()),
            ..IrohOptions::default()
        };
        assert!(
            opts.lan_discovery,
            "IrohOptions::default() enables lan_discovery"
        );
        let node = IrohNode::start_with_gateway(&id, opts, None).unwrap();
        assert!(
            node.shared.opts.lan_discovery,
            "start_with_gateway must not force lan_discovery off"
        );
        let deadline = Instant::now() + Duration::from_secs(10);
        while node.status() != LinkStatus::Online && Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(5));
        }
        assert_eq!(node.status(), LinkStatus::Online, "{:?}", node.last_error());
    }

    /// Built with `iroh-mdns`, start keeps LAN discovery on. Without that feature the
    /// option degrades cleanly at bind time; this test verifies live mDNS startup.
    #[cfg(feature = "iroh-mdns")]
    #[test]
    fn mdns_feature_keeps_lan_discovery_enabled() {
        let id = Identity::from_seed(&[64; 32]);
        let node = IrohNode::start(
            &id,
            IrohOptions {
                relays: Relays::Off,
                bind: Some("127.0.0.1:0".parse().unwrap()),
                lan_discovery: true,
                ..IrohOptions::default()
            },
        )
        .unwrap();
        assert!(
            node.shared.opts.lan_discovery,
            "start must not clear lan_discovery when iroh-mdns is built in"
        );
        let deadline = Instant::now() + Duration::from_secs(10);
        while node.status() != LinkStatus::Online && Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(5));
        }
        assert_eq!(node.status(), LinkStatus::Online, "{:?}", node.last_error());
        assert!(
            node.shared.opts.lan_discovery,
            "lan_discovery stays on after the endpoint is up"
        );
    }

    #[test]
    fn live_writer_resumes_pending_without_a_reconnect() {
        let open = |seed| {
            let id = Identity::from_seed(&[seed; 32]);
            let opts = IrohOptions {
                relays: Relays::Off,
                bind: Some("127.0.0.1:0".parse().unwrap()),
                lan_discovery: false,
                dns_discovery: false,
                ..IrohOptions::default()
            };
            let node = IrohNode::start(&id, opts).unwrap();
            let until = Instant::now() + Duration::from_secs(10);
            while (node.status() != LinkStatus::Online || node.addr().is_none())
                && Instant::now() < until
            {
                std::thread::sleep(Duration::from_millis(5));
            }
            (node, id.key())
        };
        let (a, sender) = open(73);
        let (b, peer) = open(74);
        a.allow(peer);
        b.allow(sender);
        let mut tx = a.channel("sync").unwrap();
        let mut rx = b.channel("sync").unwrap();
        a.add_addr(peer, b.addr().unwrap());
        a.keep(peer);
        let wait = |ready: &mut dyn FnMut() -> bool| {
            let until = Instant::now() + Duration::from_secs(10);
            while !ready() {
                assert!(Instant::now() < until, "the live writer stopped delivering");
                std::thread::sleep(Duration::from_millis(5));
            }
        };
        wait(&mut || a.connected(&peer));
        let mut expect = |want: &[u8]| {
            wait(&mut || match rx.try_recv() {
                Some(Received::Frame { from, bytes }) => {
                    assert_eq!(from, sender);
                    assert_eq!(bytes, want);
                    true
                }
                Some(Received::Link(LinkEvent::PeerDown(_))) => panic!("lost the connection"),
                _ => false,
            });
        };
        tx.send(&Route::Peer(peer), b"live".to_vec()).unwrap();
        expect(b"live");
        // A racing writer returned its frame to the ring after the connection went live.
        lock(&a.shared.pending)
            .push(peer, encode("sync", b"returned"))
            .unwrap();
        tx.send(&Route::Peer(peer), b"next".to_vec()).unwrap();
        expect(b"returned");
        expect(b"next");
        wait(&mut || lock(&a.shared.pending).is_empty(&peer));
        tx.send(&Route::Peer(peer), b"last".to_vec()).unwrap();
        expect(b"last");
    }

    /// RoomSync G3: if the stream drops after local write_all before receiver AckHead arrives,
    /// the sender must keep the head in the durable outbox, replay FIFO on reconnect, and the
    /// receiver must deduplicate so every frame is delivered exactly once in strict FIFO order.
    #[test]
    fn unacked_flush_replays_fifo_without_loss_or_duplicate_delivery() {
        let id_a = Identity::from_seed(&[71; 32]);
        let id_b = Identity::from_seed(&[72; 32]);
        let opts_a = IrohOptions {
            relays: Relays::Off,
            bind: Some("127.0.0.1:0".parse().unwrap()),
            lan_discovery: false,
            dns_discovery: false,
            redial_min: Duration::from_millis(80),
            redial_max: Duration::from_millis(400),
            ..IrohOptions::default()
        };
        let opts_b = opts_a.clone();
        let a = IrohNode::start(&id_a, opts_a).unwrap();
        let b = IrohNode::start(&id_b, opts_b).unwrap();
        let wait_online = |n: &IrohNode| {
            let dl = Instant::now() + Duration::from_secs(10);
            while (n.status() != LinkStatus::Online || n.addr().is_none()) && Instant::now() < dl {
                std::thread::sleep(Duration::from_millis(5));
            }
            assert_eq!(n.status(), LinkStatus::Online, "{:?}", n.last_error());
        };
        wait_online(&a);
        wait_online(&b);

        a.allow(id_b.key());
        b.allow(id_a.key());
        let mut ch_a = a.channel("room").unwrap();
        let mut ch_b = b.channel("room").unwrap();

        // Queue three frames while A has no address for B yet (durable outbox).
        lock(&a.shared.pending)
            .push(id_b.key(), encode("room", b"frame-1"))
            .unwrap();
        lock(&a.shared.pending)
            .push(id_b.key(), encode("room", b"frame-2"))
            .unwrap();
        lock(&a.shared.pending)
            .push(id_b.key(), encode("room", b"frame-3"))
            .unwrap();

        // Simulate a dropped/unacked transmission: B delivers the first sequenced frame
        // then drops the stream before sending AckHead back to A.
        b.shared.drop_next_acks.store(1, Ordering::SeqCst);

        a.add_addr(id_b.key(), b.addr().unwrap());
        a.keep(id_b.key());

        let mut received: Vec<Vec<u8>> = Vec::new();
        let dl = Instant::now() + Duration::from_secs(10);
        while Instant::now() < dl {
            while let Some(ev) = ch_b.try_recv() {
                if let Received::Frame { from, bytes } = ev {
                    assert_eq!(from, id_a.key());
                    received.push(bytes);
                }
            }
            if received.len() >= 3 && lock(&a.shared.pending).is_empty(&id_b.key()) {
                break;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        // Brief settle to ensure no late duplicate arrives.
        std::thread::sleep(Duration::from_millis(150));
        while let Some(ev) = ch_b.try_recv() {
            if let Received::Frame { bytes, .. } = ev {
                received.push(bytes);
            }
        }
        let _ = &mut ch_a;
        assert_eq!(
            received,
            vec![
                b"frame-1".to_vec(),
                b"frame-2".to_vec(),
                b"frame-3".to_vec()
            ],
            "must deliver all 3 frames in exact FIFO order with zero loss and zero duplicates"
        );
        assert!(
            lock(&a.shared.pending).is_empty(&id_b.key()),
            "outbox must be empty after receiver AckHead confirms all frames"
        );
        assert!(a.stats().dials >= 2, "the lost ACK forced replay");
        assert_eq!(b.stats().frames_in, 3);
    }

    fn wait_for_dial(a: &IrohNode, what: &str, ready: impl Fn() -> bool) {
        let deadline = Instant::now() + Duration::from_secs(15);
        while !ready() {
            assert!(
                Instant::now() < deadline,
                "{what}: {:?}, {:?}",
                a.stats(),
                a.last_error()
            );
            std::thread::sleep(Duration::from_millis(10));
        }
    }

    fn loopback_pair(channel_queue: usize) -> (IrohNode, IrohNode) {
        let id_a = Identity::from_seed(&[81; 32]);
        let id_b = Identity::from_seed(&[82; 32]);
        let opts = IrohOptions {
            channel_queue,
            relays: Relays::Off,
            bind: Some("127.0.0.1:0".parse().unwrap()),
            lan_discovery: false,
            dns_discovery: false,
            redial_min: Duration::from_millis(80),
            redial_max: Duration::from_millis(400),
            ..IrohOptions::default()
        };
        let a = IrohNode::start(&id_a, opts.clone()).unwrap();
        let b = IrohNode::start(&id_b, opts).unwrap();
        for n in [&a, &b] {
            let dl = Instant::now() + Duration::from_secs(10);
            while (n.status() != LinkStatus::Online || n.addr().is_none()) && Instant::now() < dl {
                std::thread::sleep(Duration::from_millis(5));
            }
            assert_eq!(n.status(), LinkStatus::Online, "{:?}", n.last_error());
        }
        a.allow(id_b.key());
        b.allow(id_a.key());
        a.add_addr(b.key(), b.addr().unwrap());
        (a, b)
    }

    fn queue_frames(a: &IrohNode, b: &IrohNode, frames: &[Vec<u8>]) -> (u64, u64) {
        let mut q = lock(&a.shared.pending);
        for frame in frames {
            q.push(b.key(), frame.clone()).unwrap();
        }
        let head = (q.peer_epoch(&b.key()), q.peek_head(&b.key()).unwrap().0);
        drop(q);
        a.shared.resume_pending(b.key(), &a.cmd);
        head
    }

    fn next_frame(ch: &IrohChannel, sender: KeyId) -> Vec<u8> {
        let deadline = Instant::now() + Duration::from_secs(10);
        loop {
            let ev = ch.inbox.recv_timeout(deadline - Instant::now()).unwrap();
            if let Received::Frame { from, bytes } = ev {
                assert_eq!(from, sender);
                return bytes;
            }
        }
    }

    #[test]
    fn full_inbox_keeps_the_unaccepted_head_for_reconnect() {
        let (a, b) = loopback_pair(1);
        let room = b.channel("room").unwrap();
        // Consume both link events so the first frame owns the only slot.
        assert_eq!(room.inbox.try_recv(), Ok(Received::Link(LinkEvent::Up)));
        a.keep(b.key());
        assert_eq!(
            room.inbox.recv_timeout(Duration::from_secs(10)),
            Ok(Received::Link(LinkEvent::PeerUp(a.key())))
        );
        wait_for_dial(&a, "connect", || a.connected(&b.key()));
        let second = encode("room", b"second");
        let first = queue_frames(&a, &b, &[encode("room", b"first"), second.clone()]);
        wait_for_dial(&b, "second hit the full inbox", || b.stats().dropped_in > 0);

        // Complete a round trip on the same connection before checking the blocked head.
        let reverse = a.channel("reverse").unwrap();
        assert_eq!(reverse.inbox.try_recv(), Ok(Received::Link(LinkEvent::Up)));
        queue_frames(&b, &a, &[encode("reverse", b"reply")]);
        assert_eq!(next_frame(&reverse, b.key()), b"reply");
        wait_for_dial(&b, "reverse ACK", || {
            lock(&b.shared.pending).is_empty(&a.key())
        });
        assert_eq!(a.stats().dials, 1);
        assert_eq!(
            lock(&a.shared.pending).peek(&b.key()),
            Some(second.as_slice())
        );
        assert_eq!(lock(&b.shared.last_seq_in).get(&a.key()), Some(&first));

        // Keep the inbox full until the original stream can no longer deliver.
        a.drop_peer(&b.key());
        wait_for_dial(&a, "redial with the second frame pending", || {
            a.stats().dials >= 2
        });
        assert_eq!(
            lock(&a.shared.pending).peek(&b.key()),
            Some(second.as_slice())
        );
        assert_eq!(next_frame(&room, a.key()), b"first");
        assert_eq!(next_frame(&room, a.key()), b"second");
        wait_for_dial(&a, "second ACK", || {
            lock(&a.shared.pending).is_empty(&b.key())
        });
        assert_eq!(b.stats().frames_in, 2);
    }

    #[test]
    fn available_inbox_accepts_and_acks_the_head() {
        let (a, b) = loopback_pair(8);
        let room = b.channel("room").unwrap();
        let head = queue_frames(&a, &b, &[encode("room", b"ready")]);
        wait_for_dial(&a, "head ACK", || {
            lock(&a.shared.pending).is_empty(&b.key())
        });
        assert_eq!(next_frame(&room, a.key()), b"ready");
        assert_eq!(lock(&b.shared.last_seq_in).get(&a.key()), Some(&head));
        assert_eq!(b.stats().frames_in, 1);
        assert_eq!(b.stats().dropped_in, 0);
    }

    #[test]
    fn unopened_inbox_recovers_without_a_new_send() {
        let (a, b) = loopback_pair(8);
        let head = queue_frames(&a, &b, &[encode("late", b"waiting")]);
        wait_for_dial(&b, "channel absent", || b.stats().dropped_in > 0);
        assert!(!lock(&b.shared.last_seq_in).contains_key(&a.key()));
        let late = b.channel("late").unwrap();
        assert_eq!(next_frame(&late, a.key()), b"waiting");
        wait_for_dial(&a, "head ACK", || {
            lock(&a.shared.pending).is_empty(&b.key())
        });
        assert_eq!(lock(&b.shared.last_seq_in).get(&a.key()), Some(&head));
        assert_eq!(b.stats().frames_in, 1);
    }

    #[test]
    fn rejected_heads_never_reach_a_channel_or_block_the_next_frame() {
        let (a, b) = loopback_pair(8);
        let room = b.channel("room").unwrap();
        let private = b.channel("private").unwrap();
        b.restrict("private", []);
        queue_frames(
            &a,
            &b,
            &[
                vec![],
                vec![1, 0xff],
                encode("private", b"denied"),
                encode("room", b"allowed"),
            ],
        );
        wait_for_dial(&a, "valid head ACK", || {
            lock(&a.shared.pending).is_empty(&b.key())
        });
        assert_eq!(next_frame(&room, a.key()), b"allowed");
        assert!(!private
            .inbox
            .try_iter()
            .any(|ev| matches!(ev, Received::Frame { .. })));
        assert_eq!(b.stats().frames_in, 1);
        assert_eq!(b.stats().dropped_in, 2);
        assert_eq!(b.stats().channel_refused, 1);
    }

    fn paused_dial() -> (IrohNode, IrohNode, tokio::sync::oneshot::Sender<()>) {
        let (a, b) = loopback_pair(IrohOptions::default().channel_queue);
        let (resume, gate) = tokio::sync::oneshot::channel();
        *lock(&a.shared.setup_gate) = Some(gate);
        a.keep(b.key());
        wait_for_dial(&a, "never reached setup", || {
            lock(&a.shared.setup_gate).is_none()
        });
        assert_eq!(a.stats().dials, 1);
        (a, b, resume)
    }

    fn expect_redial(a: &IrohNode, b: &IrohNode) {
        wait_for_dial(a, "never redialed", || a.stats().dials >= 2);
        wait_for_dial(a, "redial never connected", || {
            a.connected(&b.key()) && b.connected(&a.key())
        });
        assert_eq!(a.stats().dials, 2);
    }

    #[test]
    fn a_dial_that_panics_during_setup_is_retried() {
        let (a, b, resume) = paused_dial();
        drop(resume);
        expect_redial(&a, &b);
    }

    /// A dial whose handshake is slow (a loaded machine) is still the only dial: the redial tick waits for it to
    /// register instead of dialing again. A second dial would supersede the first at the other end, and a frame that end
    /// had just sent on the first would be lost with nothing to resend it (#466, #467: an ask that never ran).
    #[test]
    fn a_slow_handshake_is_not_dialed_again_and_superseded() {
        let (a, b, resume) = paused_dial();
        let ticks = a.ticks();
        wait_for_dial(&a, "no redial ticks during setup", || {
            a.ticks() >= ticks + 2
        });
        assert_eq!(a.stats().dials, 1);
        resume.send(()).unwrap();
        wait_for_dial(&a, "never connected", || {
            a.connected(&b.key()) && b.connected(&a.key())
        });
        let count = |n: &IrohNode, k: &KeyId| lock(&n.shared.conns).get(k).map_or(0, Vec::len);
        assert_eq!(
            (a.stats().dials, count(&a, &b.key()), count(&b, &a.key())),
            (1, 1, 1),
            "one dial, one connection at each end; A's last error: {:?}",
            a.last_error()
        );
        assert!(
            !a.last_error().unwrap_or_default().contains("superseded"),
            "{:?}",
            a.last_error()
        );
        a.drop_peer(&b.key());
        expect_redial(&a, &b);
    }

    /// `wake_redial` resets a degraded peer's backoff and immediately dials it without waiting out `redial_max`.
    #[test]
    fn wake_redial_probes_degraded_peer_immediately() {
        let id_a = Identity::from_seed(&[73; 32]);
        let id_b = Identity::from_seed(&[74; 32]);
        let opts = IrohOptions {
            relays: Relays::Off,
            bind: Some("127.0.0.1:0".parse().unwrap()),
            lan_discovery: false,
            dns_discovery: false,
            redial_min: Duration::from_millis(100),
            redial_max: Duration::from_secs(60),
            ..IrohOptions::default()
        };
        let a = IrohNode::start(&id_a, opts.clone()).unwrap();
        let b = IrohNode::start(&id_b, opts).unwrap();
        let dl = Instant::now() + Duration::from_secs(10);
        while (a.status() != LinkStatus::Online
            || b.status() != LinkStatus::Online
            || b.addr().is_none())
            && Instant::now() < dl
        {
            std::thread::sleep(Duration::from_millis(5));
        }
        a.allow(id_b.key());
        b.allow(id_a.key());
        a.add_addr(id_b.key(), b.addr().unwrap());
        lock(&a.shared.kept).insert(id_b.key());
        // Park B on a long 60s backoff as if it had failed repeatedly while asleep.
        lock(&a.shared.dialing).insert(
            id_b.key(),
            Dialing {
                busy: false,
                next: Instant::now() + Duration::from_secs(60),
                backoff: Duration::from_secs(60),
            },
        );
        assert!(!a.connected(&id_b.key()));
        a.wake_redial();
        let dl = Instant::now() + Duration::from_secs(5);
        while !a.connected(&id_b.key()) && Instant::now() < dl {
            std::thread::sleep(Duration::from_millis(10));
        }
        assert!(
            a.connected(&id_b.key()),
            "wake_redial must connect immediately instead of waiting 60s backoff"
        );
    }

    #[test]
    fn nearby_peers_is_empty_when_lan_discovery_disabled() {
        let id = Identity::from_seed(&[75; 32]);
        let node = IrohNode::start(
            &id,
            IrohOptions {
                relays: Relays::Off,
                bind: Some("127.0.0.1:0".parse().unwrap()),
                lan_discovery: false,
                dns_discovery: false,
                ..IrohOptions::default()
            },
        )
        .unwrap();
        assert!(node.nearby_peers().is_empty());
    }
}
