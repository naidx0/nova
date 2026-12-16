//! The device circle's `seq-relay` WebSocket: a companion path under every channel, for computers with no QUIC path
//! between them (different networks, no hole punch, iroh relays off). One Nova Connect server is both the account
//! registry (`/v1/*`) and this relay (any WebSocket upgrade on its address), so signing in is enough to get it; a relay
//! the person set (`relay_set_url` with `wss://`) wins over the account's.
//!
//! The relay sits below the sealing: each channel's `Sealed` sees the same frames whichever path brought them, so a
//! change of path keeps its handshake, window and resends. On the relay a frame is a channel tag (a hash of the room
//! and the channel's name) and the sealed bytes; the relay sees keys, room, tags, sizes and timing, never contents.
//! An established QUIC connection is always preferred; the relay carries a frame only while there is none. Frames and
//! presence come only from the circle's members the machine named (fail closed: a revoked computer is no member).
use super::machine::R;
use seq_peer::id::sha256_hex;

/// `wss://` anywhere, `ws://` only to this computer: the account server's https-except-loopback rule, for a
/// WebSocket. The address as it is kept (no trailing `/`).
pub fn ws_url_allowed(url: &str) -> R<String> {
    let u = url.trim();
    let lower = u.to_ascii_lowercase();
    let http = if lower.starts_with("wss://") {
        format!("https://{}", &u[6..])
    } else if lower.starts_with("ws://") {
        format!("http://{}", &u[5..])
    } else {
        return Err(
            "a WebSocket relay address starts with wss:// (or ws:// to this computer)".into(),
        );
    };
    let parsed = seq_http_bridge::url_allowed(&http).map_err(|_| {
        "plain ws:// goes only to this computer: use wss:// for a relay elsewhere".to_string()
    })?;
    clean(parsed)
}

/// The relay of the account server at `base` (`https://` becomes `wss://`, loopback `http://` becomes `ws://`), or
/// none when the address is not one the account may use.
pub fn from_account(base: &str) -> Option<String> {
    clean(seq_http_bridge::url_allowed(base.trim()).ok()?).ok()
}

/// Whether `url` names a WebSocket relay (and not an HTTPS mailbox).
pub fn is_ws(url: &str) -> bool {
    let l = url.trim().to_ascii_lowercase();
    l.starts_with("ws://") || l.starts_with("wss://")
}

fn clean(mut u: reqwest::Url) -> R<String> {
    if u.host_str().is_none_or(str::is_empty)
        || !u.username().is_empty()
        || u.password().is_some()
        || u.query().is_some()
        || u.fragment().is_some()
    {
        return Err("a relay address names a host, with no user name, query or fragment".into());
    }
    let ws = if u.scheme() == "https" { "wss" } else { "ws" };
    u.set_scheme(ws)
        .map_err(|_| "not a relay address".to_string())?;
    let s = u.as_str().trim_end_matches('/').to_string();
    if s.len() > 200 {
        return Err("a relay address has at most 200 characters".into());
    }
    Ok(s)
}

/// The device circle's room on a relay: every computer of the circle meets there, and the relay never sees the
/// circle's own id.
pub fn room_for(circle: &str) -> String {
    sha256_hex(&[b"seq-peer/v1/ws-room\n", circle.as_bytes()])
}

/// A channel's tag in `room`: the first 128 bits of a hash, in hex.
#[cfg(feature = "peers")]
fn tag(room: &str, channel: &str) -> String {
    sha256_hex(&[
        b"seq-peer/v1/ws-channel\n",
        room.as_bytes(),
        b"\n",
        channel.as_bytes(),
    ])[..TAG]
        .to_string()
}

#[cfg(feature = "peers")]
const TAG: usize = 32;

#[cfg(feature = "peers")]
pub use socket::WsNet;

/// The network for settings `s`, with the circle's WebSocket relay beside it unless relays are off: then no relay at
/// all, whatever relay is set or the account names.
#[cfg(feature = "peers")]
pub fn with_relay(
    net: Box<dyn super::net::Net>,
    id: &seq_peer::id::Identity,
    s: &super::machine::PeersSettings,
) -> Box<dyn super::net::Net> {
    match s.relays {
        super::machine::RelaysSetting::Off => net,
        _ => Box::new(WsNet::new(net, id)),
    }
}

/// Longest relay error kept for `relay_list` (docs/CORE-API.md): the relay's own words are untrusted.
pub const MAX_ERROR: usize = 200;

/// The circle's relay as `relay_list` shows it: `connected`, or `unreachable` with why (at most [`MAX_ERROR`]
/// characters), or `checking` before the first try ends.
#[cfg(feature = "peers")]
fn health(url: &str, online: bool, error: Option<String>) -> seq_peer::transport::RelayHealth {
    let error = error
        .filter(|_| !online)
        .map(|e| e.chars().take(MAX_ERROR).collect::<String>());
    let checked = error.is_some().then_some(None);
    seq_peer::transport::RelayHealth::of(url.to_string(), Some((online, error)), checked)
}

#[cfg(feature = "peers")]
mod socket {
    use super::super::net::{
        CodeOpen, Net, NetStats, PeerLinkView, RedeemCall, RedeemPoll, WsRelay,
    };
    use super::{tag, R, TAG};
    use seq_peer::code::Code;
    use seq_peer::codes::RedeemStep;
    use seq_peer::id::{Identity, KeyId};
    use seq_peer::seal::{MAX_SEALED_BYTES, PREFIX};
    use seq_peer::transport::{
        LinkEvent, LinkStatus, PeerAddr, Received, RelayHealth, Route, Rung, Transport,
        TransportError, Wake,
    };
    use seq_peer::ws::{WsOptions, WsTransport};
    use sequence_core::sync::Mutex;
    use std::collections::{HashMap, HashSet, VecDeque};
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::sync::{mpsc, Arc, Weak};

    /// Frames from the relay a channel holds before more are dropped (its sealed sessions resend). Presence never
    /// goes through it: each channel reads who is up from the shared state, so no burst can lose a change.
    pub(super) const CHANNEL_QUEUE: usize = 256;

    /// A network with the circle's relay beside it: every channel is the network's own plus the relay's.
    pub struct WsNet {
        inner: Box<dyn Net>,
        id: Identity,
        shared: Arc<Shared>,
    }

    struct Shared {
        /// A relay is set: channels read it only then.
        on: AtomicBool,
        st: Mutex<State>,
    }

    #[derive(Default)]
    struct State {
        relay: Option<WsRelay>,
        socket: Option<WsTransport>,
        /// Why the relay could not even be tried (an address the client refuses).
        refused: Option<String>,
        members: HashSet<KeyId>,
        /// Everyone the relay says is in the room now; only members count.
        present: HashSet<KeyId>,
        /// Each channel's frames from the relay, by name.
        channels: HashMap<String, mpsc::SyncSender<Received>>,
        /// Tag in the current room to channel name.
        tags: HashMap<String, String>,
    }

    impl State {
        fn online(&self) -> impl Iterator<Item = KeyId> + '_ {
            self.present
                .iter()
                .filter(|k| self.members.contains(k))
                .copied()
        }

        fn retag(&mut self) {
            let room = self
                .relay
                .as_ref()
                .map(|r| r.room.clone())
                .unwrap_or_default();
            self.tags = (self.channels.keys())
                .map(|name| (tag(&room, name), name.clone()))
                .collect();
        }

        /// Everything the socket has: who is in the room, and each member's frame to its own channel.
        fn drain(&mut self) {
            while let Some(r) = self.socket.as_mut().and_then(Transport::try_recv) {
                match r {
                    Received::Link(LinkEvent::Down) => self.present.clear(),
                    Received::Link(LinkEvent::PeerUp(k)) => {
                        self.present.insert(k);
                    }
                    Received::Link(LinkEvent::PeerDown(k)) => {
                        self.present.remove(&k);
                    }
                    Received::Frame { from, bytes } if self.members.contains(&from) => {
                        let Some((t, frame)) = bytes.split_at_checked(TAG) else {
                            continue;
                        };
                        let Some(name) = std::str::from_utf8(t).ok().and_then(|t| self.tags.get(t))
                        else {
                            continue;
                        };
                        let frame = Received::Frame {
                            from,
                            bytes: frame.to_vec(),
                        };
                        let gone = (self.channels.get(name)).is_some_and(|tx| {
                            matches!(tx.try_send(frame), Err(mpsc::TrySendError::Disconnected(_)))
                        });
                        if gone {
                            let name = name.clone();
                            self.channels.remove(&name);
                        }
                    }
                    _ => {}
                }
            }
        }
    }

    fn lock(s: &Shared) -> std::sync::MutexGuard<'_, State> {
        s.st.lock().unwrap_or_else(|e| e.into_inner())
    }

    impl WsNet {
        pub fn new(inner: Box<dyn Net>, id: &Identity) -> WsNet {
            WsNet {
                inner,
                id: id.clone(),
                shared: Arc::new(Shared {
                    on: AtomicBool::new(false),
                    st: Mutex::new(State::default()),
                }),
            }
        }
    }

    impl Net for WsNet {
        fn key(&self) -> KeyId {
            self.inner.key()
        }
        fn status(&self) -> LinkStatus {
            self.inner.status()
        }
        fn addr(&self) -> Option<PeerAddr> {
            self.inner.addr()
        }
        fn relay(&self) -> Option<String> {
            self.inner.relay()
        }
        fn relay_list(&self) -> Vec<RelayHealth> {
            let mut list = self.inner.relay_list();
            let s = lock(&self.shared);
            if let Some(r) = &s.relay {
                let online = s
                    .socket
                    .as_ref()
                    .is_some_and(|t| t.status() == LinkStatus::Online);
                let error = (s.refused.clone()).or_else(|| s.socket.as_ref()?.last_error());
                list.push(super::health(&r.url, online, error));
            }
            list
        }
        fn relay_hint(&self) -> u8 {
            self.inner.relay_hint()
        }
        fn relays_on(&self) -> bool {
            self.inner.relays_on()
        }
        fn channel(&self, name: &str) -> R<Box<dyn Transport>> {
            let primary = self.inner.channel(name)?;
            let (tx, inbox) = mpsc::sync_channel(CHANNEL_QUEUE);
            let mut s = lock(&self.shared);
            // Opening a name again replaces the old channel, as the network's own do.
            s.channels.insert(name.to_string(), tx);
            s.retag();
            Ok(Box::new(Mux {
                primary,
                shared: Arc::downgrade(&self.shared),
                name: name.to_string(),
                inbox,
                quic: HashSet::new(),
                relayed: HashSet::new(),
                members: HashSet::new(),
                out: VecDeque::new(),
            }))
        }
        fn allow(&self, k: KeyId) {
            self.inner.allow(k)
        }
        fn forbid(&self, k: &KeyId) {
            self.inner.forbid(k)
        }
        fn is_allowed(&self, k: &KeyId) -> bool {
            self.inner.is_allowed(k)
        }
        fn add_addr(&self, k: KeyId, a: PeerAddr) {
            self.inner.add_addr(k, a)
        }
        fn keep(&self, k: KeyId) {
            self.inner.keep(k)
        }
        fn unkeep(&self, k: &KeyId) {
            self.inner.unkeep(k)
        }
        fn restrict(&self, name: &str, keys: Vec<KeyId>) {
            self.inner.restrict(name, keys)
        }
        fn open_code(&self, code: &Code) -> Box<dyn CodeOpen> {
            self.inner.open_code(code)
        }
        fn next_redeem(&self) -> Option<RedeemCall> {
            self.inner.next_redeem()
        }
        fn redeem(
            &self,
            code: &Code,
            hint: Option<PeerAddr>,
            step: &RedeemStep,
        ) -> Box<dyn RedeemPoll> {
            self.inner.redeem(code, hint, step)
        }
        /// The network's links, and each member reached over the relay alone as one link on the `websocket` rung.
        fn peers(&self) -> Vec<PeerLinkView> {
            let mut v = self.inner.peers();
            if !self.shared.on.load(Ordering::SeqCst) {
                return v;
            }
            let mut s = lock(&self.shared);
            s.drain();
            for key in s.online() {
                let relayed = PeerLinkView {
                    key,
                    direct: false,
                    rung: Some(Rung::Websocket),
                    connections: 1,
                };
                match v.iter_mut().find(|p| p.key == key) {
                    Some(p) if p.connections > 0 => {}
                    Some(p) => *p = relayed,
                    None => v.push(relayed),
                }
            }
            v
        }
        fn last_error(&self) -> Option<String> {
            self.inner.last_error()
        }
        fn stats(&self) -> NetStats {
            self.inner.stats()
        }
        fn wake(&self) -> Option<Wake> {
            self.inner.wake()
        }
        fn tick(&self) {
            self.inner.tick()
        }
        fn wake_redial(&self) -> bool {
            self.inner.wake_redial()
        }
        fn mapping(&self) -> serde_json::Value {
            self.inner.mapping()
        }
        fn ws_relay(&self, relay: Option<WsRelay>) {
            let mut s = lock(&self.shared);
            if s.relay == relay {
                return;
            }
            let link = |r: &Option<WsRelay>| r.as_ref().map(|r| (r.url.clone(), r.room.clone()));
            if link(&s.relay) != link(&relay) {
                // Another relay or room (or none): the old socket closes as it drops.
                s.socket = None;
                s.refused = None;
                s.present.clear();
                if let Some(r) = &relay {
                    let opts = WsOptions {
                        wake: self.inner.wake(),
                        ..WsOptions::default()
                    };
                    match WsTransport::connect(&r.url, &r.room, &self.id, opts) {
                        Ok(t) => s.socket = Some(t),
                        Err(why) => s.refused = Some(why),
                    }
                }
            }
            s.members = relay
                .iter()
                .flat_map(|r| r.members.iter().copied())
                .collect();
            s.relay = relay;
            s.retag();
            // Channels see the new members (and lose the old) on their next read.
            self.shared.on.store(s.relay.is_some(), Ordering::SeqCst);
            if let Some(w) = self.inner.wake() {
                w.notify();
            }
        }
    }

    /// One channel on both paths. Presence is the union of the two: a member is up while either path has it.
    struct Mux {
        primary: Box<dyn Transport>,
        shared: Weak<Shared>,
        name: String,
        inbox: mpsc::Receiver<Received>,
        /// Members the network has a connection to.
        quic: HashSet<KeyId>,
        /// Members the relay has in the room, as this channel last read the shared state.
        relayed: HashSet<KeyId>,
        /// The relay's members as last read: a frame from anyone else (revoked since it was queued) is dropped.
        members: HashSet<KeyId>,
        out: VecDeque<Received>,
    }

    impl Mux {
        fn up(&self, k: &KeyId) -> bool {
            self.quic.contains(k) || self.relayed.contains(k)
        }

        fn on_primary(&mut self, r: Received) {
            match r {
                Received::Link(LinkEvent::PeerUp(k)) => {
                    let was = self.up(&k);
                    self.quic.insert(k);
                    if !was {
                        self.out.push_back(Received::Link(LinkEvent::PeerUp(k)));
                    }
                }
                Received::Link(LinkEvent::PeerDown(k)) => {
                    self.quic.remove(&k);
                    if !self.up(&k) {
                        self.out.push_back(Received::Link(LinkEvent::PeerDown(k)));
                    }
                }
                // The relay still carries it: nothing waits on a redial.
                Received::Link(LinkEvent::PeerDegraded(k)) if self.relayed.contains(&k) => {}
                Received::Link(LinkEvent::Down) => {
                    self.quic.clear();
                    self.out.push_back(Received::Link(LinkEvent::Down));
                }
                r => self.out.push_back(r),
            }
        }

        /// Who the relay has up now, read from the shared state (after taking what the socket has), as this
        /// channel's changes. True when it queued one.
        fn sync_relay(&mut self) -> bool {
            let shared = self.shared.upgrade();
            let on = shared.as_ref().is_some_and(|s| s.on.load(Ordering::SeqCst));
            if !on && self.relayed.is_empty() && self.members.is_empty() {
                return false;
            }
            let (now, members) = match shared.filter(|_| on) {
                Some(shared) => {
                    let mut s = lock(&shared);
                    s.drain();
                    (s.online().collect::<HashSet<_>>(), s.members.clone())
                }
                None => Default::default(),
            };
            self.members = members;
            let before = self.out.len();
            let gone: Vec<KeyId> = self.relayed.difference(&now).copied().collect();
            for k in gone {
                self.relayed.remove(&k);
                if !self.up(&k) {
                    self.out.push_back(Received::Link(LinkEvent::PeerDown(k)));
                }
            }
            for k in now {
                let was = self.up(&k);
                if self.relayed.insert(k) && !was {
                    self.out.push_back(Received::Link(LinkEvent::PeerUp(k)));
                }
            }
            self.out.len() > before
        }

        /// Over the relay, when no QUIC connection to `k` is up and the relay has it now. `None`: not carried there.
        fn relay_send(&self, k: &KeyId, bytes: &[u8]) -> Option<Result<(), TransportError>> {
            // Only a sealed frame goes on the relay; anything else stays on the network's own path.
            if self.quic.contains(k)
                || !self.relayed.contains(k)
                || bytes.len() > MAX_SEALED_BYTES
                || !bytes.starts_with(PREFIX.as_bytes())
            {
                return None;
            }
            let shared = self.shared.upgrade()?;
            let mut s = lock(&shared);
            if !s.members.contains(k) || !s.present.contains(k) {
                return None;
            }
            let room = s.relay.as_ref()?.room.clone();
            let framed = [tag(&room, &self.name).as_bytes(), bytes].concat();
            match s.socket.as_mut()?.send(&Route::Peer(*k), framed) {
                Ok(()) => Some(Ok(())),
                Err(TransportError::Full) => Some(Err(TransportError::Full)),
                // Gone meanwhile: the network's own path takes it.
                Err(_) => None,
            }
        }
    }

    impl Transport for Mux {
        fn local(&self) -> KeyId {
            self.primary.local()
        }

        fn send(&mut self, to: &Route, bytes: Vec<u8>) -> Result<(), TransportError> {
            if let Route::Peer(k) = to {
                if let Some(sent) = self.relay_send(k, &bytes) {
                    return sent;
                }
            }
            self.primary.send(to, bytes)
        }

        fn try_recv(&mut self) -> Option<Received> {
            loop {
                if let Some(r) = self.out.pop_front() {
                    return Some(r);
                }
                if let Some(r) = self.primary.try_recv() {
                    self.on_primary(r);
                    continue;
                }
                if self.sync_relay() {
                    continue;
                }
                match self.inbox.try_recv() {
                    Ok(Received::Frame { from, bytes }) if self.members.contains(&from) => {
                        return Some(Received::Frame { from, bytes });
                    }
                    Ok(_) => {}
                    Err(_) => return None,
                }
            }
        }

        fn status(&self) -> LinkStatus {
            self.primary.status()
        }

        fn wake(&self) -> Option<Wake> {
            self.primary.wake()
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn relay_addresses_are_wss_anywhere_and_ws_only_to_this_computer() {
        assert_eq!(
            ws_url_allowed("wss://relay.example/").unwrap(),
            "wss://relay.example"
        );
        assert_eq!(
            ws_url_allowed(" ws://127.0.0.1:8787 ").unwrap(),
            "ws://127.0.0.1:8787"
        );
        assert_eq!(ws_url_allowed("ws://[::1]:9").unwrap(), "ws://[::1]:9");
        for bad in [
            "ws://relay.example",
            "ws://192.168.1.5:80",
            "https://relay.example",
            "wss://user:pw@relay.example",
            "wss://relay.example/?room=1",
            "wss://",
        ] {
            assert!(ws_url_allowed(bad).is_err(), "{bad}");
        }
        assert!(is_ws("WSS://x") && is_ws("ws://127.0.0.1") && !is_ws("https://x"));
    }

    #[test]
    fn an_account_server_is_its_own_relay_under_the_same_rule() {
        assert_eq!(
            from_account("https://nova-connect.example.workers.dev/").as_deref(),
            Some("wss://nova-connect.example.workers.dev")
        );
        assert_eq!(
            from_account("http://127.0.0.1:8080").as_deref(),
            Some("ws://127.0.0.1:8080")
        );
        assert_eq!(from_account("http://id.example.com"), None);
        assert_eq!(from_account(""), None);
    }

    #[test]
    fn a_circle_has_one_room_and_its_id_stays_off_the_relay() {
        let room = room_for("circle-root");
        assert_eq!(room, room_for("circle-root"));
        assert_ne!(room, room_for("another"));
        assert!(seq_relay_room_ok(&room) && !room.contains("circle"));
    }

    #[cfg(feature = "peers")]
    #[test]
    fn a_relays_error_is_cut_to_two_hundred_characters() {
        let h = health("wss://relay.example", false, Some("x".repeat(500)));
        assert_eq!(h.state, "unreachable");
        assert_eq!(h.error.unwrap().chars().count(), MAX_ERROR);
        let ok = health("wss://relay.example", true, Some("old".into()));
        assert_eq!((ok.state, ok.error), ("connected", None));
    }

    /// Relays off (`seq-node --relays off`, or the person's setting): the network has no WebSocket relay at all, so
    /// a relay set or named by the account is never opened. Positive control: with relays on it is.
    #[cfg(feature = "peers")]
    #[test]
    fn relays_off_opens_no_websocket_relay_whatever_is_set() {
        use crate::peers::machine::{PeersSettings, RelaysSetting};
        use crate::peers::net::{OfflineNet, WsRelay};
        let id = seq_peer::id::Identity::from_seed(&[4; 32]);
        let relay = WsRelay {
            url: "ws://127.0.0.1:9".into(),
            room: room_for("c"),
            members: vec![seq_peer::id::Identity::from_seed(&[5; 32]).key()],
        };
        let shown = |relays: RelaysSetting| {
            let s = PeersSettings {
                relays,
                ..PeersSettings::default()
            };
            let net = with_relay(Box::new(OfflineNet(id.key())), &id, &s);
            net.ws_relay(Some(relay.clone()));
            net.relay_list().iter().any(|r| r.url == relay.url)
        };
        assert!(!shown(RelaysSetting::Off));
        assert!(shown(RelaysSetting::Public));
    }

    /// Two computers in one room on a real seq-relay, each with no other path, and a burst of more frames than a
    /// channel holds.
    #[cfg(feature = "peers")]
    mod burst {
        use super::super::{room_for, WsNet};
        use crate::peers::net::{Net, OfflineNet, WsRelay};
        use seq_peer::id::{Identity, KeyId};
        use seq_peer::transport::{LinkEvent, Received, Route, Transport, TransportError};
        use std::time::{Duration, Instant};

        const FRAMES: usize = super::super::socket::CHANNEL_QUEUE + 64;

        fn relay() -> String {
            let (tx, rx) = std::sync::mpsc::channel();
            std::thread::spawn(move || {
                let rt = tokio::runtime::Builder::new_current_thread()
                    .enable_all()
                    .build()
                    .unwrap();
                rt.block_on(async {
                    let l = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
                    tx.send(l.local_addr().unwrap()).unwrap();
                    let cfg = seq_relay::Config {
                        queue: 4096,
                        frames_per_sec: 10_000,
                        ..seq_relay::Config::default()
                    };
                    seq_relay::serve(l, cfg).await.unwrap();
                });
            });
            format!("ws://{}", rx.recv().unwrap())
        }

        fn net(id: &Identity, url: &str, members: Vec<KeyId>) -> WsNet {
            let n = WsNet::new(Box::new(OfflineNet(id.key())), id);
            n.ws_relay(Some(WsRelay {
                url: url.into(),
                room: room_for("burst"),
                members,
            }));
            n
        }

        /// What `ch` gives until `done` says so (at most 10 s).
        fn read_until(
            ch: &mut dyn Transport,
            mut done: impl FnMut(&[Received]) -> bool,
        ) -> Vec<Received> {
            let end = Instant::now() + Duration::from_secs(10);
            let mut got = vec![];
            while !done(&got) {
                match ch.try_recv() {
                    Some(r) => got.push(r),
                    None => {
                        assert!(Instant::now() < end, "gave only {got:?}");
                        std::thread::sleep(Duration::from_millis(5));
                    }
                }
            }
            got
        }

        fn has(got: &[Received], ev: LinkEvent) -> bool {
            got.iter().any(|r| *r == Received::Link(ev.clone()))
        }

        /// B holds `FRAMES` frames from A in its channel (more than it keeps), taken off the socket.
        fn burst() -> (WsNet, WsNet, Box<dyn Transport>, KeyId, KeyId) {
            let url = relay();
            let (ia, ib) = (Identity::from_seed(&[6; 32]), Identity::from_seed(&[7; 32]));
            let (ka, kb) = (ia.key(), ib.key());
            let (a, b) = (net(&ia, &url, vec![kb]), net(&ib, &url, vec![ka]));
            let mut ca = a.channel("x").unwrap();
            let mut cb = b.channel("x").unwrap();
            read_until(&mut *ca, |g| has(g, LinkEvent::PeerUp(kb)));
            read_until(&mut *cb, |g| has(g, LinkEvent::PeerUp(ka)));
            for i in 0..FRAMES {
                loop {
                    match ca.send(&Route::Peer(kb), format!("s1.{i}").into_bytes()) {
                        Ok(()) => break,
                        Err(TransportError::Full) => std::thread::sleep(Duration::from_millis(1)),
                        Err(e) => panic!("frame {i}: {e:?}"),
                    }
                }
            }
            // B's network takes everything off its socket (as the status read does) while nobody reads the channel.
            for _ in 0..50 {
                let _ = b.peers();
                std::thread::sleep(Duration::from_millis(20));
            }
            (a, b, cb, ka, kb)
        }

        #[test]
        fn a_burst_past_the_channel_queue_never_loses_a_presence_change() {
            let (a, b, mut cb, ka, _) = burst();
            drop(a);
            let end = Instant::now() + Duration::from_secs(10);
            while b.peers().iter().any(|p| p.key == ka) {
                assert!(Instant::now() < end, "the relay never said A left");
                std::thread::sleep(Duration::from_millis(10));
            }
            let got = read_until(&mut *cb, |g| has(g, LinkEvent::PeerDown(ka)));
            let frames = got
                .iter()
                .filter(|r| matches!(r, Received::Frame { .. }))
                .count();
            assert!(frames <= super::super::socket::CHANNEL_QUEUE, "{frames}");
        }

        #[test]
        fn frames_queued_before_a_revocation_are_dropped_with_it() {
            let (_a, b, mut cb, ka, _) = burst();
            b.ws_relay(Some(WsRelay {
                url: b.relay_list()[0].url.clone(),
                room: room_for("burst"),
                members: vec![],
            }));
            let got = read_until(&mut *cb, |g| has(g, LinkEvent::PeerDown(ka)));
            let mut rest = vec![];
            while let Some(r) = cb.try_recv() {
                rest.push(r);
            }
            assert!(
                !got.iter()
                    .chain(&rest)
                    .any(|r| matches!(r, Received::Frame { .. })),
                "a revoked computer's frame was given: {} after",
                rest.len()
            );
        }
    }

    fn seq_relay_room_ok(r: &str) -> bool {
        (32..=64).contains(&r.len()) && r.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
    }
}
