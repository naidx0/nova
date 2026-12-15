//! The app's network (feature `peers`): `seq_peer::iroh::IrohNode`, one endpoint per machine keyed by the machine key.
//! QUIC with hole punching; n0's public relays only so two machines can meet (or the team's own, or none); no DNS
//! lookup and no LAN discovery unless the person turns them on; strangers closed at the handshake. Every frame the
//! glue sends is sealed for its one recipient before it gets here (iroh only moves ciphertext). The endpoint asks for
//! the same UDP port at every start ([`seq_peer::iroh::home_ports`]), so its other computers' remembered addresses still
//! reach it.
use super::machine::{PeersSettings, RelaysSetting, R};
use super::net::{CodeOpen, Net, NetStats, PeerLinkView, RedeemCall, RedeemPoll};
use seq_peer::code::Code;
use seq_peer::codes::RedeemStep;
use seq_peer::id::{Identity, KeyId};
use seq_peer::iroh::{CodeHandle, IrohNode, IrohOptions, Redeeming, Relays};
use seq_peer::transport::{LinkStatus, PeerAddr, Transport, Wake};

pub struct IrohNet {
    node: IrohNode,
    relays_on: bool,
    #[cfg(feature = "testing")]
    pub local_pair: Option<LocalPair>,
}

/// The endpoint's options for the machine `key` from the person's settings: the most private that still works unless
/// they chose more. `outbox` is the profile-scoped directory for the durable per-peer outbound queue.
pub fn options(key: &KeyId, s: &PeersSettings, outbox: std::path::PathBuf) -> IrohOptions {
    IrohOptions {
        relays: match &s.relays {
            RelaysSetting::Public => Relays::Public,
            RelaysSetting::Off => Relays::Off,
            RelaysSetting::Custom(v) => Relays::Custom(v.clone()),
        },
        lan_discovery: s.lan_discovery,
        dns_discovery: s.dns_discovery,
        accept_strangers: false,
        port_mapping: s.port_mapping,
        ports: seq_peer::iroh::home_ports(key).to_vec(),
        outbox_dir: Some(outbox),
        ..IrohOptions::default()
    }
}

impl IrohNet {
    pub fn start(id: &Identity, s: &PeersSettings, outbox: &std::path::Path) -> R<IrohNet> {
        IrohNet::start_tuned(id, s, outbox, |_| {})
    }

    /// [`IrohNet::start`] with `tune` seeing the options first (seq-node's hook), so every start reads a debug run's
    /// relay root.
    pub fn start_tuned(
        id: &Identity,
        s: &PeersSettings,
        outbox: &std::path::Path,
        tune: impl FnOnce(&mut IrohOptions),
    ) -> R<IrohNet> {
        s.check()?;
        let mut o = options(&id.key(), s, outbox.to_path_buf());
        tune(&mut o);
        // A debug run's relay on this machine: only its root is trusted (seq-peer refuses it for any relay that is not
        // on loopback), and the endpoint binds loopback alone.
        #[cfg(all(debug_assertions, feature = "local-relay-ca"))]
        let o = match super::relay_root::read(
            std::env::var_os(super::relay_root::VAR).as_deref(),
            std::env::var_os(seq_vault::DEBUG_PROFILE_VAR).as_deref(),
        )? {
            Some(root) => IrohOptions {
                // A private relay cut must also cut the link when both apps share a host.
                relay_only: o.relay_only || std::env::var_os("SEQUENCE_TEST_RELAY_ONLY").is_some(),
                relay_ca_der: vec![root],
                bind: Some(std::net::SocketAddr::from((
                    std::net::Ipv4Addr::LOCALHOST,
                    0,
                ))),
                ..o
            },
            None => o,
        };
        IrohNet::with_options(id, o)
    }

    /// An endpoint with these options (tests: bound to 127.0.0.1, relays off).
    pub fn with_options(id: &Identity, o: IrohOptions) -> R<IrohNet> {
        let relays_on = !o.relays.list().is_empty();
        Ok(IrohNet {
            node: IrohNode::start(id, o)?,
            relays_on,
            #[cfg(feature = "testing")]
            local_pair: None,
        })
    }

    /// Snapshot of LAN peers currently discovered via mDNS (empty when disabled).
    pub fn nearby_peers(&self) -> Vec<seq_peer::iroh::NearbyPeer> {
        self.node.nearby_peers()
    }

    /// Reset dial backoffs and immediately probe degraded/kept peers after OS sleep/wake or Wi-Fi roam.
    pub fn wake_redial(&self) {
        self.node.wake_redial()
    }

    /// Order-independent 6-digit SAS verification code (`"NNN NNN"`) for pairing with `peer`.
    pub fn sas_code_for(&self, peer: &KeyId) -> String {
        seq_peer::id::sas_code_for_keys(&self.node.key(), peer)
    }
}

/// Without a relay the example must convey the code endpoint's ephemeral port directly.
#[cfg(feature = "testing")]
#[derive(Clone, Default)]
pub struct LocalPair {
    pub port: Option<u16>,
    open: std::sync::Arc<std::sync::OnceLock<std::sync::Weak<CodeHandle>>>,
}

#[cfg(feature = "testing")]
impl LocalPair {
    pub fn bound_port(&self) -> R<Option<u16>> {
        let Some(handle) = self.open.get().and_then(|h| h.upgrade()) else {
            return Ok(None);
        };
        let Some(addr) = handle.addr() else {
            return Ok(None);
        };
        addr?
            .direct
            .iter()
            .filter_map(|a| a.parse::<std::net::SocketAddr>().ok())
            .find(|a| a.ip().is_loopback())
            .map(|a| Some(a.port()))
            .ok_or_else(|| "No loopback address".into())
    }
}

struct Open(std::sync::Arc<CodeHandle>);
impl CodeOpen for Open {
    fn rendezvous(&self) -> KeyId {
        self.0.rendezvous()
    }
}

struct Asking(Redeeming);
impl RedeemPoll for Asking {
    fn poll(&mut self) -> Option<Result<seq_peer::codes::RedeemReply, String>> {
        self.0.poll().cloned()
    }
}

impl Net for IrohNet {
    fn key(&self) -> KeyId {
        self.node.key()
    }
    fn status(&self) -> LinkStatus {
        self.node.status()
    }
    fn wake(&self) -> Option<Wake> {
        Some(self.node.wake())
    }
    fn wake_redial(&self) -> bool {
        self.node.wake_redial();
        true
    }
    fn addr(&self) -> Option<PeerAddr> {
        self.node.addr()
    }
    fn relay_hint(&self) -> u8 {
        self.node.relay_hint()
    }
    fn relays_on(&self) -> bool {
        self.relays_on
    }
    fn channel(&self, name: &str) -> R<Box<dyn Transport>> {
        Ok(Box::new(self.node.channel(name)?))
    }
    fn allow(&self, k: KeyId) {
        self.node.allow(k)
    }
    fn forbid(&self, k: &KeyId) {
        self.node.forbid(k)
    }
    fn is_allowed(&self, k: &KeyId) -> bool {
        self.node.is_allowed(k)
    }
    fn add_addr(&self, k: KeyId, a: PeerAddr) {
        self.node.add_addr(k, a)
    }
    fn keep(&self, k: KeyId) {
        self.node.keep(k)
    }
    fn unkeep(&self, k: &KeyId) {
        self.node.unkeep(k)
    }
    fn restrict(&self, name: &str, keys: Vec<KeyId>) {
        self.node.restrict(name, keys)
    }
    fn open_code(&self, code: &Code) -> Box<dyn CodeOpen> {
        let handle = std::sync::Arc::new(self.node.open_code(code));
        #[cfg(feature = "testing")]
        if let Some(pair) = &self.local_pair {
            let _ = pair.open.set(std::sync::Arc::downgrade(&handle));
        }
        Box::new(Open(handle))
    }
    fn next_redeem(&self) -> Option<RedeemCall> {
        let call = self.node.next_redeem()?;
        let (rendezvous, from, step) = (call.rendezvous, call.from, call.step.clone());
        Some(RedeemCall {
            rendezvous,
            from,
            step,
            answer: Box::new(move |r| call.answer(r)),
        })
    }
    fn redeem(
        &self,
        code: &Code,
        hint: Option<PeerAddr>,
        step: &RedeemStep,
    ) -> Box<dyn RedeemPoll> {
        #[cfg(feature = "testing")]
        let hint = hint.or_else(|| {
            self.local_pair.as_ref()?.port.map(|port| PeerAddr {
                relay: None,
                direct: vec![format!("127.0.0.1:{port}")],
            })
        });
        Box::new(Asking(self.node.redeem(code, hint, step)))
    }
    fn relay_list(&self) -> Vec<seq_peer::transport::RelayHealth> {
        self.node.relays()
    }
    fn peers(&self) -> Vec<PeerLinkView> {
        self.node
            .peers()
            .into_iter()
            .map(|p| PeerLinkView {
                key: p.key,
                direct: p.direct,
                rung: p.rung,
                connections: p.connections,
            })
            .collect()
    }
    fn last_error(&self) -> Option<String> {
        self.node.last_error()
    }
    fn mapping(&self) -> serde_json::Value {
        match self.node.mapping() {
            Some(m) => serde_json::json!({
                "external": m.external.map(|e| e.to_string()),
                "last_error": m.last_error,
            }),
            None => serde_json::Value::Null,
        }
    }
    fn stats(&self) -> NetStats {
        let s = self.node.stats();
        NetStats {
            frames_in: s.frames_in,
            frames_out: s.frames_out,
            dropped_in: s.dropped_in,
            refused: s.refused,
            dials: s.dials,
            dial_failures: s.dial_failures,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The endpoint asks for the same port on every start (its key's home ports), so the addresses this computer's
    /// others remember still reach it after a restart.
    #[test]
    fn the_endpoint_asks_for_its_keys_own_port_on_every_start() {
        let key = Identity::from_seed(&[3; 32]).key();
        let outbox = std::path::PathBuf::from("profile/peers/outbox");
        let o = options(&key, &PeersSettings::default(), outbox.clone());
        assert_eq!(o.ports, seq_peer::iroh::home_ports(&key).to_vec());
        assert_eq!(o.bind, None, "on every interface");
        assert_eq!(
            o.outbox_dir,
            Some(outbox),
            "the durable outbox lives inside the profile's peers folder"
        );
    }

    #[test]
    fn the_default_options_are_the_most_private_that_still_connect_friends() {
        let key = Identity::from_seed(&[3; 32]).key();
        let outbox = std::path::PathBuf::from("profile/peers/outbox");
        let o = options(&key, &PeersSettings::default(), outbox.clone());
        assert_eq!(o.relays, Relays::Public);
        assert!(!o.lan_discovery && !o.dns_discovery && !o.accept_strangers);
        assert!(
            !o.port_mapping,
            "no port is mapped unless the person turns it on"
        );
        let on = options(
            &key,
            &PeersSettings {
                port_mapping: true,
                ..PeersSettings::default()
            },
            outbox.clone(),
        );
        assert!(on.port_mapping && !on.accept_strangers);
        let off = options(
            &key,
            &PeersSettings {
                relays: RelaysSetting::Off,
                ..PeersSettings::default()
            },
            outbox,
        );
        assert_eq!(off.relays, Relays::Off);
    }

    #[test]
    fn iroh_net_starts_cleanly_with_default_lan_discovery_enabled() {
        let id = Identity::from_seed(&[9; 32]);
        let opts = IrohOptions {
            relays: Relays::Off,
            bind: Some("127.0.0.1:0".parse().unwrap()),
            ..IrohOptions::default()
        };
        assert!(
            opts.lan_discovery,
            "IrohOptions::default() enables lan_discovery"
        );
        let net = IrohNet::with_options(&id, opts).expect("IrohNet starts with lan_discovery");
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
        while net.status() != LinkStatus::Online && std::time::Instant::now() < deadline {
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        assert_eq!(net.status(), LinkStatus::Online, "{:?}", net.last_error());
    }

    #[test]
    fn iroh_net_exposes_nearby_peers_wake_redial_and_sas() {
        let id = Identity::from_seed(&[10; 32]);
        let peer = Identity::from_seed(&[11; 32]).key();
        let opts = IrohOptions {
            relays: Relays::Off,
            bind: Some("127.0.0.1:0".parse().unwrap()),
            lan_discovery: false,
            dns_discovery: false,
            ..IrohOptions::default()
        };
        let net = IrohNet::with_options(&id, opts).expect("IrohNet starts");
        assert!(net.nearby_peers().is_empty());
        assert_eq!(
            net.sas_code_for(&peer),
            seq_peer::id::sas_code_for_keys(&id.key(), &peer)
        );
        net.wake_redial();
        assert!(<IrohNet as Net>::wake_redial(&net));
    }

    #[test]
    fn iroh_net_api_peer_sas_code_and_wake_redial() {
        let dir = tempfile::tempdir().unwrap();
        let peer_dir = dir.path().join("peers");
        let vault = crate::peers::testing::MemVault::default();
        let factory: super::super::machine::NetFactory = Box::new(|id, _| {
            let opts = IrohOptions {
                relays: Relays::Off,
                bind: Some("127.0.0.1:0".parse().unwrap()),
                lan_discovery: false,
                dns_discovery: false,
                ..IrohOptions::default()
            };
            Ok(Box::new(IrohNet::with_options(id, opts)?) as Box<dyn Net>)
        });
        let mut m = super::super::machine::Machine::open(
            &peer_dir,
            &vault,
            "Ana Ruiz",
            factory,
            1_700_000_000_000,
        )
        .expect("Machine opens with IrohNet");
        // Machine starts offline until acknowledged, at which point it invokes `factory` to start IrohNet.
        m.acknowledge(1_700_000_000_000)
            .expect("Machine starts IrohNet on acknowledge");
        let my_key = m.key();
        let peer = Identity::from_seed(&[12; 32]).key();

        let store = std::sync::Arc::new(sequence_core::sync::Mutex::new(
            sequence_core::Store::memory_db().unwrap(),
        ));
        let hub = sequence_core::approval::ApprovalHub::new(sequence_core::approval::Mode::Auto).0;
        let live = crate::live::Live::new_in(
            store.clone(),
            hub.clone(),
            Default::default(),
            std::path::PathBuf::new(),
            std::path::PathBuf::new(),
            std::sync::Arc::new(crate::NoEvents),
            dir.path().to_path_buf(),
            dir.path().to_path_buf(),
            Box::new(Vec::new),
        );
        assert!(live
            .peers
            .set(std::sync::Arc::new(super::super::commands::PeersApp::on(m)))
            .is_ok());
        let api = crate::Api {
            store,
            trace_db_path: None,
            hub,
            socket: std::path::PathBuf::new(),
            runs: Default::default(),
            events: std::sync::Arc::new(crate::NoEvents),
            live: Default::default(),
        };
        assert!(api.live.set(live).is_ok());

        assert_eq!(
            api.peer_sas_code(peer.to_hex()).unwrap(),
            seq_peer::sas_code_for_keys(&my_key, &peer)
        );
        assert!(api.peer_wake_redial().unwrap());
    }
}
