//! How envelopes move between machines. Every transport carries opaque signed bytes, so an untrusted carrier
//! (a relay, a lossy link) can drop, delay or repeat frames but never forge one.
//!
//! The trait is non-blocking on purpose: sessions are plain state machines the app pumps, and a full queue is the
//! backpressure signal (`TransportError::Full`), never a wait.
use crate::id::KeyId;
use sequence_core::sync::{Condvar, Mutex};
use std::collections::{HashMap, HashSet, VecDeque};
use std::sync::Arc;
use std::time::Duration;

/// How a link's traffic travels, nearest first: the same network, straight over the internet, a relay this
/// machine's person listed, any other relay (n0's public ones unless a friend's machine names another), or a
/// `seq-relay` WebSocket (the account's Nova Connect server, or one the person set) when no QUIC path is up.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, serde::Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Rung {
    Lan,
    Direct,
    OwnRelay,
    Relay,
    Websocket,
}

impl Rung {
    /// The rung of a path to `ip`; with no address a relay carries it (`own`: one on this machine's own list).
    pub fn of(ip: Option<std::net::IpAddr>, own: bool) -> Rung {
        use std::net::IpAddr::{V4, V6};
        let near = match ip.map(|a| a.to_canonical()) {
            Some(V4(a)) => a.is_loopback() || a.is_private() || a.is_link_local(),
            Some(V6(a)) => a.is_loopback() || a.is_unique_local() || a.is_unicast_link_local(),
            None => return if own { Rung::OwnRelay } else { Rung::Relay },
        };
        if near {
            Rung::Lan
        } else {
            Rung::Direct
        }
    }

    pub fn direct(self) -> bool {
        self <= Rung::Direct
    }
}

/// One relay of this machine's list. `state`: `connected` (the machine is reachable through it), `reachable` (the
/// last check got an answer in `latency_ms`), `unreachable` (the last check got none) or `checking` (no check has
/// ended yet). `error`: why the relay this machine tried to listen on refused or dropped it.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct RelayHealth {
    pub url: String,
    pub state: &'static str,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub latency_ms: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}

impl RelayHealth {
    /// `home`: this is the relay the machine listens on, whether it is connected, and why not. `checked`: the
    /// latency the last check measured (none: no answer), or nothing before the first check ends.
    pub fn of(
        url: String,
        home: Option<(bool, Option<String>)>,
        checked: Option<Option<u64>>,
    ) -> RelayHealth {
        let state = match (&home, checked) {
            (Some((true, _)), _) => "connected",
            (_, Some(Some(_))) => "reachable",
            (_, Some(None)) => "unreachable",
            (_, None) => "checking",
        };
        RelayHealth {
            url,
            state,
            latency_ms: checked.flatten(),
            error: home.and_then(|h| h.1),
        }
    }
}

#[derive(Default, Debug)]
struct WakeState {
    generation: u64,
}

/// A generation-based notification shared by a peer network and its pump. The caller snapshots
/// [`Wake::generation`] before pumping and waits on that value afterwards, so notifications that
/// arrive between the pump and the wait are never lost.
#[derive(Clone, Default, Debug)]
pub struct Wake {
    state: Arc<(Mutex<WakeState>, Condvar)>,
}

impl Wake {
    pub fn new() -> Wake {
        Wake::default()
    }

    pub fn generation(&self) -> u64 {
        self.state
            .0
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .generation
    }

    pub fn notify(&self) {
        let mut state = self.state.0.lock().unwrap_or_else(|e| e.into_inner());
        state.generation = state.generation.wrapping_add(1);
        self.state.1.notify_all();
    }

    /// Wait until the generation changes or the optional bound expires. Returns true when a wake
    /// happened, including one that arrived before this call began.
    pub fn wait(&self, observed: u64, timeout: Option<Duration>) -> bool {
        let state = self.state.0.lock().unwrap_or_else(|e| e.into_inner());
        if state.generation != observed {
            return true;
        }
        match timeout {
            Some(timeout) => {
                let (state, _) = self
                    .state
                    .1
                    .wait_timeout_while(state, timeout, |s| s.generation == observed)
                    .unwrap_or_else(|e| e.into_inner());
                state.generation != observed
            }
            None => {
                let state = self
                    .state
                    .1
                    .wait_while(state, |s| s.generation == observed)
                    .unwrap_or_else(|e| e.into_inner());
                state.generation != observed
            }
        }
    }
}

/// Where a machine can be reached directly (iroh): its home relay and its direct addresses. It travels only inside
/// sealed frames, or to the holder of a code the machine made; never in clear to a relay or to strangers.
#[derive(Debug, Clone, PartialEq, Eq, Default, serde::Serialize, serde::Deserialize)]
pub struct PeerAddr {
    /// `https://...` relay URL.
    #[serde(default)]
    pub relay: Option<String>,
    /// `ip:port` socket addresses.
    #[serde(default)]
    pub direct: Vec<String>,
}

/// Most direct addresses one [`PeerAddr`] may carry.
pub const MAX_DIRECT_ADDRS: usize = 8;

impl PeerAddr {
    /// A relay URL is `https://` and short; direct addresses parse as socket addresses; not too many of them.
    pub fn valid(&self) -> bool {
        let relay_ok = self.relay.as_deref().is_none_or(|r| {
            r.len() <= 200
                && r.starts_with("https://")
                && !r.contains(char::is_whitespace)
                && !r[8..].contains('@')
        });
        relay_ok
            && self.direct.len() <= MAX_DIRECT_ADDRS
            && self
                .direct
                .iter()
                .all(|a| a.parse::<std::net::SocketAddr>().is_ok())
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Route {
    Peer(KeyId),
    /// Everyone else on the transport (a relay room).
    Room,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LinkEvent {
    /// This end is connected.
    Up,
    /// This end lost its connection; everything in flight may be gone.
    Down,
    PeerUp(KeyId),
    PeerDown(KeyId),
    /// A dial timed out or failed, but outbound frames for this peer were kept (durable queue /
    /// bounded retention). UI may show a degraded link without dropping prompts or events.
    PeerDegraded(KeyId),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Received {
    /// `from` is the carrier's idea of the sender; sessions also check it against the envelope's signer.
    Frame {
        from: KeyId,
        bytes: Vec<u8>,
    },
    Link(LinkEvent),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TransportError {
    /// The queue toward that peer is full: try again later (backpressure).
    Full,
    /// That peer, or this end, is not connected.
    Offline,
    TooLarge,
    Closed,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LinkStatus {
    Online,
    Connecting,
    Offline,
}

pub trait Transport: Send {
    fn local(&self) -> KeyId;
    fn send(&mut self, to: &Route, bytes: Vec<u8>) -> Result<(), TransportError>;
    fn try_recv(&mut self) -> Option<Received>;
    fn status(&self) -> LinkStatus;
    /// Notifications for inbound frames or link changes, when the transport can provide them.
    fn wake(&self) -> Option<Wake> {
        None
    }
}

/// Fault injection for tests: each frame is dropped, duplicated or moved earlier with these odds (percent).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Faults {
    pub drop_pct: u8,
    pub dup_pct: u8,
    pub reorder_pct: u8,
    pub seed: u64,
}

#[derive(Debug)]
struct Hub {
    cap: usize,
    max_frame: usize,
    queues: HashMap<KeyId, VecDeque<Received>>,
    online: HashSet<KeyId>,
    /// Bumped on each connect, so an old handle of a reconnected key goes dead.
    gens: HashMap<KeyId, u64>,
    faults: Faults,
    rng: u64,
    pub dropped: u64,
    wake: Wake,
}

impl Hub {
    fn roll(&mut self) -> u8 {
        // xorshift64*: deterministic per seed.
        let mut x = self.rng;
        x ^= x >> 12;
        x ^= x << 25;
        x ^= x >> 27;
        self.rng = x;
        (x.wrapping_mul(0x2545_f491_4f6c_dd1d) >> 56) as u8 % 100
    }

    fn deliver(&mut self, from: KeyId, to: KeyId, bytes: Vec<u8>) -> Result<(), TransportError> {
        if !self.online.contains(&to) {
            return Err(TransportError::Offline);
        }
        if self.queues.get(&to).map_or(0, |q| q.len()) >= self.cap {
            return Err(TransportError::Full);
        }
        let f = self.faults;
        if f.drop_pct > 0 && self.roll() < f.drop_pct {
            self.dropped += 1;
            return Ok(());
        }
        let dup = f.dup_pct > 0 && self.roll() < f.dup_pct;
        let reorder = f.reorder_pct > 0 && self.roll() < f.reorder_pct;
        let at = if reorder {
            let len = self.queues.get(&to).map_or(0, |q| q.len());
            if len == 0 {
                0
            } else {
                (self.roll() as usize) % (len + 1)
            }
        } else {
            usize::MAX
        };
        let q = self.queues.entry(to).or_default();
        let item = Received::Frame { from, bytes };
        if dup {
            q.push_back(item.clone());
        }
        if at == usize::MAX || at >= q.len() {
            q.push_back(item);
        } else {
            q.insert(at, item);
        }
        self.wake.notify();
        Ok(())
    }
}

/// An in-memory network: every connected key has a bounded inbox. Used to run several machines in one test.
#[derive(Debug, Clone)]
pub struct MemHub {
    hub: Arc<Mutex<Hub>>,
}

impl MemHub {
    pub fn new(capacity_per_peer: usize) -> MemHub {
        MemHub {
            hub: Arc::new(Mutex::new(Hub {
                cap: capacity_per_peer.max(1),
                // A sealed envelope is bigger than its envelope (crate::seal).
                max_frame: crate::seal::MAX_SEALED_BYTES,
                queues: HashMap::new(),
                online: HashSet::new(),
                gens: HashMap::new(),
                faults: Faults::default(),
                rng: 0x9e37_79b9_7f4a_7c15,
                dropped: 0,
                wake: Wake::new(),
            })),
        }
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, Hub> {
        self.hub.lock().unwrap_or_else(|e| e.into_inner())
    }

    pub fn set_faults(&self, f: Faults) {
        let mut h = self.lock();
        h.faults = f;
        h.rng = f.seed.max(1);
    }

    /// Frames the faults dropped so far.
    pub fn dropped(&self) -> u64 {
        self.lock().dropped
    }

    /// Connect `key` (again). Everyone else hears `PeerUp`; the new end hears `Up` and a `PeerUp` per peer.
    pub fn connect(&self, key: KeyId) -> MemTransport {
        let mut h = self.lock();
        let gen = h.gens.get(&key).copied().unwrap_or(0) + 1;
        h.gens.insert(key, gen);
        let others: Vec<KeyId> = h.online.iter().copied().filter(|k| *k != key).collect();
        h.online.insert(key);
        let mut q = VecDeque::new();
        q.push_back(Received::Link(LinkEvent::Up));
        for o in &others {
            q.push_back(Received::Link(LinkEvent::PeerUp(*o)));
        }
        h.queues.insert(key, q);
        for o in others {
            h.queues
                .entry(o)
                .or_default()
                .push_back(Received::Link(LinkEvent::PeerUp(key)));
        }
        h.wake.notify();
        MemTransport {
            key,
            gen,
            hub: self.hub.clone(),
        }
    }

    /// Cut `key` off. Its inbox is lost (frames in flight vanish), everyone else hears `PeerDown`.
    pub fn disconnect(&self, key: KeyId) {
        let mut h = self.lock();
        if !h.online.remove(&key) {
            return;
        }
        h.queues.remove(&key);
        let others: Vec<KeyId> = h.online.iter().copied().collect();
        for o in others {
            h.queues
                .entry(o)
                .or_default()
                .push_back(Received::Link(LinkEvent::PeerDown(key)));
        }
        h.wake.notify();
    }

    /// Frames waiting for `key`.
    pub fn queued(&self, key: &KeyId) -> usize {
        self.lock().queues.get(key).map_or(0, |q| q.len())
    }
}

#[derive(Debug)]
pub struct MemTransport {
    key: KeyId,
    gen: u64,
    hub: Arc<Mutex<Hub>>,
}

impl MemTransport {
    fn live(&self, h: &Hub) -> bool {
        h.online.contains(&self.key) && h.gens.get(&self.key) == Some(&self.gen)
    }
}

impl Transport for MemTransport {
    fn local(&self) -> KeyId {
        self.key
    }

    fn send(&mut self, to: &Route, bytes: Vec<u8>) -> Result<(), TransportError> {
        let mut h = self.hub.lock().unwrap_or_else(|e| e.into_inner());
        if !self.live(&h) {
            return Err(TransportError::Offline);
        }
        if bytes.len() > h.max_frame {
            return Err(TransportError::TooLarge);
        }
        match to {
            Route::Peer(k) => h.deliver(self.key, *k, bytes),
            Route::Room => {
                let peers: Vec<KeyId> = h
                    .online
                    .iter()
                    .copied()
                    .filter(|k| *k != self.key)
                    .collect();
                let mut res = Ok(());
                for p in peers {
                    if let Err(e) = h.deliver(self.key, p, bytes.clone()) {
                        res = Err(e);
                    }
                }
                res
            }
        }
    }

    fn try_recv(&mut self) -> Option<Received> {
        let mut h = self.hub.lock().unwrap_or_else(|e| e.into_inner());
        if !self.live(&h) {
            return None;
        }
        h.queues.get_mut(&self.key)?.pop_front()
    }

    fn status(&self) -> LinkStatus {
        let h = self.hub.lock().unwrap_or_else(|e| e.into_inner());
        if self.live(&h) {
            LinkStatus::Online
        } else {
            LinkStatus::Offline
        }
    }

    fn wake(&self) -> Option<Wake> {
        Some(
            self.hub
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .wake
                .clone(),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::id::Identity;

    fn k(n: u8) -> KeyId {
        Identity::from_seed(&[n; 32]).key()
    }

    #[test]
    fn a_relays_health_is_one_of_four_states() {
        let of = |home, checked| {
            let r = RelayHealth::of("https://a/".into(), home, checked);
            crate::json_to_string(&r).unwrap()
        };
        let refused = Some((false, Some("refused".to_string())));
        let table = [
            (
                of(Some((true, None)), Some(Some(12))),
                r#""state":"connected","latency_ms":12}"#,
            ),
            (of(Some((true, None)), None), r#""state":"connected"}"#),
            (
                of(None, Some(Some(40))),
                r#""state":"reachable","latency_ms":40}"#,
            ),
            (of(None, Some(None)), r#""state":"unreachable"}"#),
            (
                of(refused.clone(), Some(None)),
                r#""state":"unreachable","error":"refused"}"#,
            ),
            (
                of(refused, Some(Some(9))),
                r#""state":"reachable","latency_ms":9,"error":"refused"}"#,
            ),
            (of(None, None), r#""state":"checking"}"#),
        ];
        for (got, want) in table {
            assert_eq!(got, format!(r#"{{"url":"https://a/",{want}"#));
        }
    }

    #[test]
    fn each_rung_is_told_from_the_address_the_traffic_goes_to() {
        let near = [
            "127.0.0.1",
            "10.1.2.3",
            "172.16.0.9",
            "192.168.1.20",
            "169.254.7.7",
            "::1",
            "fd12:3456::1",
            "fe80::1",
            "::ffff:192.168.1.20",
        ];
        for a in near {
            assert_eq!(Rung::of(Some(a.parse().unwrap()), true), Rung::Lan, "{a}");
        }
        // 100.64.0.0/10 (a carrier's shared range) and 172.32 are not this network.
        for a in [
            "8.8.8.8",
            "100.64.0.1",
            "172.32.0.1",
            "2001:db8::1",
            "::ffff:8.8.8.8",
        ] {
            assert_eq!(
                Rung::of(Some(a.parse().unwrap()), true),
                Rung::Direct,
                "{a}"
            );
        }
        assert_eq!(
            (Rung::of(None, true), Rung::of(None, false)),
            (Rung::OwnRelay, Rung::Relay)
        );
        let all = [Rung::Lan, Rung::Direct, Rung::OwnRelay, Rung::Relay];
        assert_eq!(all.map(Rung::direct), [true, true, false, false]);
        assert!(
            all.is_sorted(),
            "nearest first: the best of a machine's connections is the least"
        );
        assert_eq!(
            crate::json_to_string(&all).unwrap(),
            r#"["lan","direct","own_relay","relay"]"#
        );
    }

    #[test]
    fn wake_generation_prevents_a_notification_between_pump_and_wait_from_being_lost() {
        let wake = Wake::new();
        let observed = wake.generation();
        let (sent, arrived) = std::sync::mpsc::channel();
        let signal = wake.clone();
        std::thread::spawn(move || {
            signal.notify();
            sent.send(()).unwrap();
        });
        arrived.recv().unwrap();
        assert!(wake.wait(observed, None));
    }

    #[test]
    fn in_memory_frame_delivery_wakes_the_waiter() {
        let hub = MemHub::new(4);
        let mut a = hub.connect(k(1));
        let mut b = hub.connect(k(2));
        let wake = b.wake().unwrap();
        let observed = wake.generation();
        a.send(&Route::Peer(k(2)), b"wake".to_vec()).unwrap();
        assert!(wake.wait(observed, Some(Duration::from_millis(20))));
        let received: Vec<_> = std::iter::from_fn(|| b.try_recv()).collect();
        assert!(received.contains(&Received::Frame {
            from: k(1),
            bytes: b"wake".to_vec()
        }));
    }

    #[test]
    fn frames_reach_online_peers_in_order_and_a_full_inbox_pushes_back() {
        let hub = MemHub::new(2);
        let mut a = hub.connect(k(1));
        let mut b = hub.connect(k(2));
        assert_eq!(a.try_recv(), Some(Received::Link(LinkEvent::Up)));
        assert_eq!(a.try_recv(), Some(Received::Link(LinkEvent::PeerUp(k(2)))));
        assert_eq!(b.try_recv(), Some(Received::Link(LinkEvent::Up)));
        assert_eq!(b.try_recv(), Some(Received::Link(LinkEvent::PeerUp(k(1)))));
        a.send(&Route::Peer(k(2)), b"1".to_vec()).unwrap();
        a.send(&Route::Peer(k(2)), b"2".to_vec()).unwrap();
        assert_eq!(
            a.send(&Route::Peer(k(2)), b"3".to_vec()),
            Err(TransportError::Full)
        );
        let got: Vec<_> = std::iter::from_fn(|| b.try_recv()).collect();
        assert_eq!(
            got,
            vec![
                Received::Frame {
                    from: k(1),
                    bytes: b"1".to_vec()
                },
                Received::Frame {
                    from: k(1),
                    bytes: b"2".to_vec()
                },
            ]
        );
        assert_eq!(
            a.send(&Route::Peer(k(9)), b"x".to_vec()),
            Err(TransportError::Offline)
        );
    }

    #[test]
    fn a_disconnect_loses_the_inbox_and_an_old_handle_goes_dead() {
        let hub = MemHub::new(8);
        let mut a = hub.connect(k(1));
        let old_b = hub.connect(k(2));
        while a.try_recv().is_some() {}
        a.send(&Route::Peer(k(2)), b"lost".to_vec()).unwrap();
        hub.disconnect(k(2));
        assert_eq!(
            a.try_recv(),
            Some(Received::Link(LinkEvent::PeerDown(k(2))))
        );
        assert_eq!(old_b.status(), LinkStatus::Offline);
        let mut b = hub.connect(k(2));
        assert_eq!(
            old_b.status(),
            LinkStatus::Offline,
            "the old handle stays dead after a reconnect"
        );
        assert_eq!(b.status(), LinkStatus::Online);
        let got: Vec<_> = std::iter::from_fn(|| b.try_recv()).collect();
        assert!(
            !got.iter().any(|r| matches!(r, Received::Frame { .. })),
            "{got:?}"
        );
    }
}
