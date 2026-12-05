//! Port mapping for the iroh transport (feature `iroh`, off unless the person turns it on): ask the home router to
//! forward a UDP port to this machine's endpoint, so a friend behind a strict router can reach it directly instead of
//! through a relay. docs/PEER-CHATS-PLAN.md section 10d has the assessment; in short:
//!
//! - **NAT-PMP (RFC 6886) and PCP (RFC 6887) only**, to the default gateway's UDP port 5351: two fixed-size
//!   exchanges, each answer checked (from the gateway's address and port, the right opcode and version, a success
//!   result, PCP's 96-bit nonce, the port asked for). No UPnP: no multicast on the LAN, no HTTP or XML from whatever
//!   answers, and no router that grants only a permanent mapping.
//! - **A short lease**: 10 minutes asked, renewed at half the lease granted (never more often than every 30 s), so a
//!   crash or a power cut leaves the port open for minutes, not hours.
//! - **Removed when it is no longer wanted**: [`PortMap::stop`] (the switch goes off, the settings change, the app
//!   exits) and dropping a [`PortMap`] ask the router to delete the mapping (lifetime 0); a [`Mapper`] waits for that
//!   at most [`STOP_WAIT`].
//! - The port is the endpoint's own, a random high one the system chose; the router may give another outside.
//!
//! The mapping makes the endpoint reachable by anyone on the internet while it lasts; every connection still proves
//! its machine key in the QUIC handshake and a machine not on the allow list is closed right after it (see
//! `iroh.rs`, which also validates new addresses with a QUIC Retry and limits handshakes per address).
use sequence_core::sync::Mutex;
use std::net::{Ipv4Addr, SocketAddrV4, UdpSocket};
use std::sync::{mpsc, Arc};
use std::time::{Duration, Instant};

/// The lifetime asked of the router, in seconds.
pub const LEASE_SECS: u32 = 600;
/// Never renew more often than this, whatever the router grants.
pub const MIN_RENEW: Duration = Duration::from_secs(30);
/// After a failure: wait this long, doubling up to [`MAX_BACKOFF`].
pub const FIRST_BACKOFF: Duration = Duration::from_secs(60);
pub const MAX_BACKOFF: Duration = Duration::from_secs(15 * 60);
/// How long stopping waits for the router to delete the mapping.
pub const STOP_WAIT: Duration = Duration::from_secs(1);
/// The NAT-PMP and PCP server port.
pub const SERVER_PORT: u16 = 5351;
/// How long one request waits for its answer, and how many times it is sent.
const RECV_TIMEOUT: Duration = Duration::from_millis(250);
const TRIES: usize = 2;

/// Which protocol made a mapping, and what deleting it needs.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum How {
    Pcp { nonce: [u8; 12] },
    NatPmp,
}

/// A mapping the router granted: `external` forwards to this machine's `internal` UDP port for `lifetime` seconds.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Lease {
    pub external: SocketAddrV4,
    pub internal: u16,
    pub lifetime: u32,
    pub how: How,
}

/// The router, behind a trait so tests use a fake one (no test sends a packet to a real router).
pub trait Gateway: Send {
    /// Map UDP `internal` for `lifetime` seconds, asking for the external port `external` (0: any). A renewal passes
    /// the lease it renews.
    fn map(
        &mut self,
        internal: u16,
        external: u16,
        lifetime: u32,
        renew: Option<&Lease>,
    ) -> Result<Lease, String>;
    /// Delete a mapping (lifetime 0).
    fn unmap(&mut self, lease: &Lease) -> Result<(), String>;
}

impl<G: Gateway + ?Sized> Gateway for Box<G> {
    fn map(
        &mut self,
        internal: u16,
        external: u16,
        lifetime: u32,
        renew: Option<&Lease>,
    ) -> Result<Lease, String> {
        (**self).map(internal, external, lifetime, renew)
    }
    fn unmap(&mut self, lease: &Lease) -> Result<(), String> {
        (**self).unmap(lease)
    }
}

/// One mapping's life: asked for, renewed, withdrawn after a failure, removed at the end. Pure logic over a
/// [`Gateway`], driven by [`PortMap::step`] with the time; [`Mapper`] runs it on its own thread.
pub struct PortMap<G: Gateway> {
    gw: G,
    internal: u16,
    lease: Option<Lease>,
    next: Instant,
    backoff: Duration,
    stopped: bool,
    last_error: Option<String>,
}

impl<G: Gateway> PortMap<G> {
    pub fn new(gw: G, internal: u16, now: Instant) -> PortMap<G> {
        PortMap {
            gw,
            internal,
            lease: None,
            next: now,
            backoff: FIRST_BACKOFF,
            stopped: false,
            last_error: None,
        }
    }

    /// Do what is due at `now` (map, renew, retry) and say where this machine is reachable now (`None`: no mapping).
    pub fn step(&mut self, now: Instant) -> Option<SocketAddrV4> {
        if self.stopped || now < self.next {
            return self.external();
        }
        let ask = self.lease.map_or(self.internal, |l| l.external.port());
        match self
            .gw
            .map(self.internal, ask, LEASE_SECS, self.lease.as_ref())
        {
            Ok(l) if l.internal == self.internal && l.lifetime > 0 => {
                // Renew at half of what was granted, but never later than half of what was asked.
                let life = l.lifetime.min(LEASE_SECS);
                self.next = now + (Duration::from_secs(u64::from(life)) / 2).max(MIN_RENEW);
                self.backoff = FIRST_BACKOFF;
                self.last_error = None;
                if let Some(old) = self.lease.filter(|o| o.external != l.external) {
                    // The router moved the mapping: the old one goes.
                    let _ = self.gw.unmap(&old);
                }
                self.lease = Some(l);
            }
            Ok(_) => self.fail(now, "the router granted a different mapping".into()),
            Err(e) => self.fail(now, e),
        }
        self.external()
    }

    fn fail(&mut self, now: Instant, why: String) {
        // Whatever the router still holds is deleted, and nothing is published until a mapping works again.
        if let Some(old) = self.lease.take() {
            let _ = self.gw.unmap(&old);
        }
        self.last_error = Some(why);
        self.next = now + self.backoff;
        self.backoff = (self.backoff * 2).min(MAX_BACKOFF);
    }

    /// Where this machine is reachable through the router now.
    pub fn external(&self) -> Option<SocketAddrV4> {
        self.lease.map(|l| l.external)
    }

    pub fn next_due(&self) -> Instant {
        self.next
    }

    pub fn last_error(&self) -> Option<&str> {
        self.last_error.as_deref()
    }

    /// Delete the mapping (once) and do nothing more.
    pub fn stop(&mut self) {
        self.stopped = true;
        if let Some(l) = self.lease.take() {
            let _ = self.gw.unmap(&l);
        }
    }
}

impl<G: Gateway> Drop for PortMap<G> {
    fn drop(&mut self) {
        self.stop();
    }
}

/// What a [`Mapper`] reports: the external address (none while there is no mapping) and why the last try failed.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct MapState {
    pub external: Option<SocketAddrV4>,
    pub last_error: Option<String>,
}

/// A [`PortMap`] on its own thread. Dropping it (or [`Mapper::stop`]) deletes the mapping, waiting for the router at
/// most [`STOP_WAIT`].
pub struct Mapper {
    stop: Option<mpsc::Sender<()>>,
    done: Option<mpsc::Receiver<()>>,
    state: Arc<Mutex<MapState>>,
}

impl Mapper {
    pub fn start(gw: Box<dyn Gateway>, internal: u16) -> Result<Mapper, String> {
        let (stop_tx, stop_rx) = mpsc::channel::<()>();
        let (done_tx, done_rx) = mpsc::channel::<()>();
        let state = Arc::new(Mutex::new(MapState::default()));
        let st = state.clone();
        std::thread::Builder::new()
            .name("seq-peer-portmap".into())
            .spawn(move || {
                let mut pm = PortMap::new(gw, internal, Instant::now());
                loop {
                    let external = pm.step(Instant::now());
                    if let Ok(mut s) = st.lock() {
                        s.external = external;
                        s.last_error = pm.last_error().map(String::from);
                    }
                    let wait = pm.next_due().saturating_duration_since(Instant::now());
                    match stop_rx.recv_timeout(wait.max(Duration::from_millis(10))) {
                        Err(mpsc::RecvTimeoutError::Timeout) => {}
                        Ok(()) | Err(mpsc::RecvTimeoutError::Disconnected) => break,
                    }
                }
                pm.stop();
                if let Ok(mut s) = st.lock() {
                    s.external = None;
                }
                let _ = done_tx.send(());
            })
            .map_err(|e| e.to_string())?;
        Ok(Mapper {
            stop: Some(stop_tx),
            done: Some(done_rx),
            state,
        })
    }

    pub fn state(&self) -> MapState {
        self.state.lock().map(|s| s.clone()).unwrap_or_default()
    }

    /// Delete the mapping now and wait for it (at most [`STOP_WAIT`]; after that the lease runs out by itself).
    pub fn stop(&mut self) {
        if let Some(s) = self.stop.take() {
            let _ = s.send(());
        }
        if let Some(d) = self.done.take() {
            let _ = d.recv_timeout(STOP_WAIT);
        }
    }
}

impl Drop for Mapper {
    fn drop(&mut self) {
        self.stop();
    }
}

// ----------------------------------------------------------------------------------------------------------------
// The protocols.

const PCP_VERSION: u8 = 2;
const PCP_MAP: u8 = 1;
const UDP: u8 = 17;
const NAT_PMP_VERSION: u8 = 0;

fn mapped_v6(ip: Ipv4Addr) -> [u8; 16] {
    let mut b = [0u8; 16];
    b[10] = 0xff;
    b[11] = 0xff;
    b[12..].copy_from_slice(&ip.octets());
    b
}

fn v4_of_mapped(b: &[u8]) -> Option<Ipv4Addr> {
    (b.len() == 16 && b[..10].iter().all(|x| *x == 0) && b[10] == 0xff && b[11] == 0xff)
        .then(|| Ipv4Addr::new(b[12], b[13], b[14], b[15]))
}

/// A PCP MAP request (RFC 6887 sections 7.1 and 11.1): 60 bytes.
pub fn pcp_map_request(
    client: Ipv4Addr,
    nonce: &[u8; 12],
    internal: u16,
    external: u16,
    lifetime: u32,
    external_ip: Ipv4Addr,
) -> Vec<u8> {
    let mut b = Vec::with_capacity(60);
    b.push(PCP_VERSION);
    b.push(PCP_MAP); // R = 0: a request
    b.extend_from_slice(&[0, 0]);
    b.extend_from_slice(&lifetime.to_be_bytes());
    b.extend_from_slice(&mapped_v6(client));
    b.extend_from_slice(nonce);
    b.push(UDP);
    b.extend_from_slice(&[0, 0, 0]);
    b.extend_from_slice(&internal.to_be_bytes());
    b.extend_from_slice(&external.to_be_bytes());
    b.extend_from_slice(&mapped_v6(external_ip));
    b
}

/// The answer to [`pcp_map_request`], checked: a MAP response for this nonce, protocol and port, with success.
pub fn pcp_map_response(
    b: &[u8],
    nonce: &[u8; 12],
    internal: u16,
) -> Result<(SocketAddrV4, u32), String> {
    if b.len() < 60 {
        return Err("a PCP answer that is too short".into());
    }
    if b[0] != PCP_VERSION {
        return Err("the router does not speak PCP".into());
    }
    if b[1] != 0x80 | PCP_MAP {
        return Err("not a PCP MAP answer".into());
    }
    if b[3] != 0 {
        return Err(format!(
            "the router refused the mapping (PCP result {})",
            b[3]
        ));
    }
    let lifetime = u32::from_be_bytes([b[4], b[5], b[6], b[7]]);
    let p = &b[24..60];
    if &p[..12] != nonce {
        return Err("a PCP answer for another request".into());
    }
    if p[12] != UDP || u16::from_be_bytes([p[16], p[17]]) != internal {
        return Err("a PCP answer for another mapping".into());
    }
    let port = u16::from_be_bytes([p[18], p[19]]);
    let ip = v4_of_mapped(&p[20..36]).ok_or("the router answered with no IPv4 address")?;
    if port == 0 || ip.is_unspecified() {
        return Err("the router answered with no address".into());
    }
    Ok((SocketAddrV4::new(ip, port), lifetime))
}

/// A NAT-PMP UDP mapping request (RFC 6886 section 3.3): 12 bytes. Lifetime 0 with external port 0 deletes it.
pub fn nat_pmp_map_request(internal: u16, external: u16, lifetime: u32) -> Vec<u8> {
    let mut b = vec![NAT_PMP_VERSION, 1, 0, 0];
    b.extend_from_slice(&internal.to_be_bytes());
    b.extend_from_slice(&external.to_be_bytes());
    b.extend_from_slice(&lifetime.to_be_bytes());
    b
}

/// The answer to [`nat_pmp_map_request`], checked: `(external port, lifetime)`.
pub fn nat_pmp_map_response(b: &[u8], internal: u16) -> Result<(u16, u32), String> {
    if b.len() < 16 || b[0] != NAT_PMP_VERSION || b[1] != 128 + 1 {
        return Err("not a NAT-PMP mapping answer".into());
    }
    let result = u16::from_be_bytes([b[2], b[3]]);
    if result != 0 {
        return Err(format!(
            "the router refused the mapping (NAT-PMP result {result})"
        ));
    }
    if u16::from_be_bytes([b[8], b[9]]) != internal {
        return Err("a NAT-PMP answer for another mapping".into());
    }
    let port = u16::from_be_bytes([b[10], b[11]]);
    let lifetime = u32::from_be_bytes([b[12], b[13], b[14], b[15]]);
    Ok((port, lifetime))
}

/// The answer to NAT-PMP's external address request (`[0, 0]`).
pub fn nat_pmp_address_response(b: &[u8]) -> Result<Ipv4Addr, String> {
    if b.len() < 12 || b[0] != NAT_PMP_VERSION || b[1] != 128 {
        return Err("not a NAT-PMP address answer".into());
    }
    if b[2] != 0 || b[3] != 0 {
        return Err("the router has no external address for this machine".into());
    }
    let ip = Ipv4Addr::new(b[8], b[9], b[10], b[11]);
    if ip.is_unspecified() {
        return Err("the router has no external address for this machine".into());
    }
    Ok(ip)
}

/// The home router (the default gateway) over NAT-PMP and PCP: PCP first, NAT-PMP when the router does not speak it.
pub struct Router {
    gateway: Ipv4Addr,
    pcp: Option<bool>,
}

impl Router {
    /// The default gateway this machine uses, if it is a private IPv4 address.
    pub fn discover() -> Result<Router, String> {
        let r = netwatch::interfaces::HomeRouter::new().ok_or("no home router found")?;
        let std::net::IpAddr::V4(gateway) = r.gateway else {
            return Err("the home router has no IPv4 address".into());
        };
        if !gateway.is_private() {
            return Err("the gateway is not a home router".into());
        }
        Ok(Router { gateway, pcp: None })
    }

    /// One request and its answer, from the gateway's server port only (anything else on the socket is dropped).
    fn ask(&self, req: &[u8]) -> Result<(Vec<u8>, Ipv4Addr), String> {
        let s = UdpSocket::bind((Ipv4Addr::UNSPECIFIED, 0)).map_err(|e| e.to_string())?;
        let to = SocketAddrV4::new(self.gateway, SERVER_PORT);
        s.connect(to).map_err(|e| e.to_string())?;
        s.set_read_timeout(Some(RECV_TIMEOUT))
            .map_err(|e| e.to_string())?;
        let client = match s.local_addr().map_err(|e| e.to_string())?.ip() {
            std::net::IpAddr::V4(ip) => ip,
            _ => return Err("no IPv4 address toward the router".into()),
        };
        let mut buf = [0u8; 1100];
        for _ in 0..TRIES {
            s.send(req).map_err(|e| e.to_string())?;
            // A connected socket only receives from the gateway's port.
            match s.recv(&mut buf) {
                Ok(n) => return Ok((buf[..n].to_vec(), client)),
                Err(e)
                    if matches!(
                        e.kind(),
                        std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut
                    ) => {}
                Err(e) => return Err(e.to_string()),
            }
        }
        Err("the router did not answer".into())
    }

    fn client_ip(&self) -> Result<Ipv4Addr, String> {
        let s = UdpSocket::bind((Ipv4Addr::UNSPECIFIED, 0)).map_err(|e| e.to_string())?;
        s.connect(SocketAddrV4::new(self.gateway, SERVER_PORT))
            .map_err(|e| e.to_string())?;
        match s.local_addr().map_err(|e| e.to_string())?.ip() {
            std::net::IpAddr::V4(ip) => Ok(ip),
            _ => Err("no IPv4 address toward the router".into()),
        }
    }

    fn pcp(
        &self,
        internal: u16,
        external: u16,
        lifetime: u32,
        renew: Option<&Lease>,
    ) -> Result<Lease, String> {
        let nonce = match renew.map(|l| l.how) {
            Some(How::Pcp { nonce }) => nonce,
            _ => {
                let mut n = [0u8; 12];
                getrandom::fill(&mut n).map_err(|e| e.to_string())?;
                n
            }
        };
        let client = self.client_ip()?;
        let ext_ip = renew.map_or(Ipv4Addr::UNSPECIFIED, |l| *l.external.ip());
        let req = pcp_map_request(client, &nonce, internal, external, lifetime, ext_ip);
        let (b, _) = self.ask(&req)?;
        let (ext, life) = pcp_map_response(&b, &nonce, internal)?;
        Ok(Lease {
            external: ext,
            internal,
            lifetime: life,
            how: How::Pcp { nonce },
        })
    }

    fn nat_pmp(&self, internal: u16, external: u16, lifetime: u32) -> Result<Lease, String> {
        let (b, _) = self.ask(&[NAT_PMP_VERSION, 0])?;
        let ip = nat_pmp_address_response(&b)?;
        let (b, _) = self.ask(&nat_pmp_map_request(internal, external, lifetime))?;
        let (port, life) = nat_pmp_map_response(&b, internal)?;
        if port == 0 {
            return Err("the router answered with no port".into());
        }
        Ok(Lease {
            external: SocketAddrV4::new(ip, port),
            internal,
            lifetime: life,
            how: How::NatPmp,
        })
    }
}

impl Gateway for Router {
    fn map(
        &mut self,
        internal: u16,
        external: u16,
        lifetime: u32,
        renew: Option<&Lease>,
    ) -> Result<Lease, String> {
        if self.pcp != Some(false) {
            match self.pcp(internal, external, lifetime, renew) {
                Ok(l) => {
                    self.pcp = Some(true);
                    return Ok(l);
                }
                Err(e) if self.pcp == Some(true) => return Err(e),
                Err(_) => self.pcp = Some(false),
            }
        }
        self.nat_pmp(internal, external, lifetime)
    }

    fn unmap(&mut self, lease: &Lease) -> Result<(), String> {
        match lease.how {
            How::Pcp { nonce } => {
                let req = pcp_map_request(
                    self.client_ip()?,
                    &nonce,
                    lease.internal,
                    lease.external.port(),
                    0,
                    *lease.external.ip(),
                );
                self.ask(&req).map(|_| ())
            }
            How::NatPmp => self
                .ask(&nat_pmp_map_request(lease.internal, 0, 0))
                .map(|_| ()),
        }
    }
}

/// The home router, found on first use (on the mapper's own thread) and again after a request fails (the machine may
/// have moved to another network); a mapping is deleted at the router that granted it.
#[derive(Default)]
pub struct HomeRouter {
    router: Option<Router>,
    before: Option<Router>,
}

impl Gateway for HomeRouter {
    fn map(
        &mut self,
        internal: u16,
        external: u16,
        lifetime: u32,
        renew: Option<&Lease>,
    ) -> Result<Lease, String> {
        if self.router.is_none() {
            self.router = Some(Router::discover()?);
        }
        let Some(r) = self.router.as_mut() else {
            return Err("no home router found".into());
        };
        let got = r.map(internal, external, lifetime, renew);
        if got.is_err() {
            self.before = self.router.take();
        }
        got
    }

    fn unmap(&mut self, lease: &Lease) -> Result<(), String> {
        match self.router.as_mut().or(self.before.as_mut()) {
            Some(r) => r.unmap(lease),
            None => Ok(()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[derive(Debug, Clone, PartialEq, Eq)]
    enum Call {
        Map {
            internal: u16,
            external: u16,
            lifetime: u32,
            renew: bool,
        },
        Unmap(SocketAddrV4),
    }

    /// A router in memory: records every call, grants what it is told to.
    #[derive(Clone, Default)]
    struct Fake {
        calls: Arc<Mutex<Vec<Call>>>,
        grant: Arc<Mutex<Option<(u16, u32)>>>,
    }

    impl Fake {
        fn granting(port: u16, lifetime: u32) -> Fake {
            let f = Fake::default();
            *f.grant.lock().unwrap() = Some((port, lifetime));
            f
        }
        fn calls(&self) -> Vec<Call> {
            self.calls.lock().unwrap().clone()
        }
        fn unmaps(&self) -> usize {
            self.calls()
                .iter()
                .filter(|c| matches!(c, Call::Unmap(_)))
                .count()
        }
    }

    const EXT: Ipv4Addr = Ipv4Addr::new(203, 0, 113, 7);

    impl Gateway for Fake {
        fn map(
            &mut self,
            internal: u16,
            external: u16,
            lifetime: u32,
            renew: Option<&Lease>,
        ) -> Result<Lease, String> {
            self.calls.lock().unwrap().push(Call::Map {
                internal,
                external,
                lifetime,
                renew: renew.is_some(),
            });
            let (port, life) = (*self.grant.lock().unwrap()).ok_or("no answer")?;
            Ok(Lease {
                external: SocketAddrV4::new(EXT, port),
                internal,
                lifetime: life,
                how: How::NatPmp,
            })
        }
        fn unmap(&mut self, lease: &Lease) -> Result<(), String> {
            self.calls.lock().unwrap().push(Call::Unmap(lease.external));
            Ok(())
        }
    }

    #[test]
    fn a_mapping_is_asked_for_ten_minutes_renewed_at_half_and_removed_when_stopped() {
        let f = Fake::granting(51000, LEASE_SECS);
        let t0 = Instant::now();
        let mut pm = PortMap::new(f.clone(), 50123, t0);
        assert_eq!(pm.step(t0), Some(SocketAddrV4::new(EXT, 51000)));
        assert_eq!(
            f.calls(),
            vec![Call::Map {
                internal: 50123,
                external: 50123,
                lifetime: 600,
                renew: false
            }],
            "its own port is asked for, for ten minutes"
        );
        // Nothing until half the lease.
        assert!(pm.step(t0 + Duration::from_secs(299)).is_some());
        assert_eq!(f.calls().len(), 1);
        pm.step(t0 + Duration::from_secs(300));
        assert_eq!(
            f.calls()[1],
            Call::Map {
                internal: 50123,
                external: 51000,
                lifetime: 600,
                renew: true
            }
        );
        pm.stop();
        pm.stop();
        assert_eq!(f.unmaps(), 1, "deleted once");
        assert_eq!(pm.external(), None);
        // Stopped: nothing more, ever.
        assert_eq!(pm.step(t0 + Duration::from_secs(10_000)), None);
        drop(pm);
        assert_eq!(f.calls().len(), 3);
    }

    #[test]
    fn dropping_a_mapping_removes_it_from_the_router() {
        let f = Fake::granting(51000, LEASE_SECS);
        let t0 = Instant::now();
        let mut pm = PortMap::new(f.clone(), 50123, t0);
        pm.step(t0);
        drop(pm);
        assert_eq!(
            f.calls().last(),
            Some(&Call::Unmap(SocketAddrV4::new(EXT, 51000)))
        );
        // Negative control: nothing mapped, nothing to remove.
        let g = Fake::default();
        let mut pm = PortMap::new(g.clone(), 50123, t0);
        assert_eq!(pm.step(t0), None);
        drop(pm);
        assert_eq!(g.unmaps(), 0);
    }

    #[test]
    fn a_long_grant_is_renewed_as_if_short_and_a_tiny_one_not_in_a_loop() {
        let f = Fake::granting(51000, 7200);
        let t0 = Instant::now();
        let mut pm = PortMap::new(f.clone(), 50123, t0);
        pm.step(t0);
        assert_eq!(pm.next_due(), t0 + Duration::from_secs(300));
        *f.grant.lock().unwrap() = Some((51000, 4));
        pm.step(t0 + Duration::from_secs(300));
        assert_eq!(pm.next_due(), t0 + Duration::from_secs(300) + MIN_RENEW);
    }

    #[test]
    fn a_failure_withdraws_the_address_deletes_the_old_mapping_and_backs_off() {
        let f = Fake::granting(51000, LEASE_SECS);
        let t0 = Instant::now();
        let mut pm = PortMap::new(f.clone(), 50123, t0);
        assert!(pm.step(t0).is_some());
        *f.grant.lock().unwrap() = None;
        let t1 = t0 + Duration::from_secs(300);
        assert_eq!(pm.step(t1), None, "never published after a failed renewal");
        assert_eq!(f.unmaps(), 1);
        assert_eq!(pm.last_error(), Some("no answer"));
        assert_eq!(pm.next_due(), t1 + FIRST_BACKOFF);
        pm.step(t1 + FIRST_BACKOFF);
        assert_eq!(pm.next_due(), t1 + FIRST_BACKOFF + FIRST_BACKOFF * 2);
        // The router answers again: mapped again, backoff reset.
        *f.grant.lock().unwrap() = Some((51001, LEASE_SECS));
        let t2 = pm.next_due();
        assert_eq!(pm.step(t2), Some(SocketAddrV4::new(EXT, 51001)));
        assert_eq!(pm.last_error(), None);
    }

    #[test]
    fn a_moved_mapping_deletes_the_old_one() {
        let f = Fake::granting(51000, LEASE_SECS);
        let t0 = Instant::now();
        let mut pm = PortMap::new(f.clone(), 50123, t0);
        pm.step(t0);
        *f.grant.lock().unwrap() = Some((52000, LEASE_SECS));
        assert_eq!(
            pm.step(t0 + Duration::from_secs(300)),
            Some(SocketAddrV4::new(EXT, 52000))
        );
        assert_eq!(f.calls()[2], Call::Unmap(SocketAddrV4::new(EXT, 51000)));
    }

    #[test]
    fn the_mapper_thread_publishes_the_address_and_removes_the_mapping_on_exit() {
        let f = Fake::granting(51000, LEASE_SECS);
        let mut m = Mapper::start(Box::new(f.clone()), 50123).unwrap();
        let t = Instant::now();
        while m.state().external.is_none() && t.elapsed() < Duration::from_secs(5) {
            std::thread::sleep(Duration::from_millis(5));
        }
        assert_eq!(m.state().external, Some(SocketAddrV4::new(EXT, 51000)));
        m.stop();
        assert_eq!(f.unmaps(), 1, "removed before stop returns");
        assert_eq!(m.state().external, None);
        drop(m);
        assert_eq!(f.unmaps(), 1);
    }

    #[test]
    fn pcp_requests_and_answers_are_checked_field_by_field() {
        let nonce = [7u8; 12];
        let client = Ipv4Addr::new(192, 168, 1, 20);
        let req = pcp_map_request(client, &nonce, 50123, 50123, 600, Ipv4Addr::UNSPECIFIED);
        assert_eq!(req.len(), 60);
        assert_eq!(&req[..4], &[2, 1, 0, 0]);
        assert_eq!(&req[4..8], &600u32.to_be_bytes());
        assert_eq!(&req[8..24], &mapped_v6(client));
        assert_eq!(&req[24..36], &nonce);
        assert_eq!(req[36], 17);
        assert_eq!(&req[40..44], &[0xc3, 0xcb, 0xc3, 0xcb]);
        assert_eq!(&req[44..60], &mapped_v6(Ipv4Addr::UNSPECIFIED));
        // The router's answer: the same payload with the assigned address, R set, success.
        let mut ans = req.clone();
        ans[1] = 0x81;
        ans[2] = 0;
        ans[3] = 0;
        ans[4..8].copy_from_slice(&300u32.to_be_bytes());
        ans[42..44].copy_from_slice(&51000u16.to_be_bytes());
        ans[44..60].copy_from_slice(&mapped_v6(EXT));
        assert_eq!(
            pcp_map_response(&ans, &nonce, 50123),
            Ok((SocketAddrV4::new(EXT, 51000), 300))
        );
        let bad = |f: &dyn Fn(&mut Vec<u8>)| {
            let mut b = ans.clone();
            f(&mut b);
            pcp_map_response(&b, &nonce, 50123).is_err()
        };
        assert!(bad(&|b| b[0] = 0), "not PCP");
        assert!(bad(&|b| b[1] = 1), "a request, not an answer");
        assert!(bad(&|b| b[3] = 2), "refused");
        assert!(bad(&|b| b[24] ^= 1), "another nonce");
        assert!(bad(&|b| b[36] = 6), "TCP");
        assert!(bad(&|b| b[41] ^= 1), "another port");
        assert!(bad(&|b| b[42..44].copy_from_slice(&[0, 0])), "no port");
        assert!(bad(&|b| b[44..60].copy_from_slice(&[0; 16])), "not IPv4");
        assert!(bad(&|b| b.truncate(59)), "short");
    }

    #[test]
    fn nat_pmp_requests_and_answers_are_checked() {
        assert_eq!(
            nat_pmp_map_request(50123, 50123, 600),
            vec![0, 1, 0, 0, 0xc3, 0xcb, 0xc3, 0xcb, 0, 0, 2, 0x58]
        );
        assert_eq!(nat_pmp_map_request(50123, 0, 0)[6..], [0, 0, 0, 0, 0, 0]);
        let mut ans = vec![0, 129, 0, 0, 0, 0, 0, 9, 0xc3, 0xcb, 0xc7, 0x38];
        ans.extend_from_slice(&600u32.to_be_bytes());
        assert_eq!(nat_pmp_map_response(&ans, 50123), Ok((51000, 600)));
        assert!(nat_pmp_map_response(&ans, 50124).is_err(), "another port");
        let mut refused = ans.clone();
        refused[3] = 2;
        assert!(nat_pmp_map_response(&refused, 50123).is_err());
        assert!(nat_pmp_map_response(&ans[..15], 50123).is_err());
        let addr = [0, 128, 0, 0, 0, 0, 0, 9, 203, 0, 113, 7];
        assert_eq!(nat_pmp_address_response(&addr), Ok(EXT));
        assert!(nat_pmp_address_response(&[0, 128, 0, 3, 0, 0, 0, 9, 0, 0, 0, 0]).is_err());
        assert!(nat_pmp_address_response(&[0, 129, 0, 0, 0, 0, 0, 9, 203, 0, 113, 7]).is_err());
    }
}
