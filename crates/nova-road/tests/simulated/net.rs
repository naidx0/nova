//! Below QUIC. Only datagrams and their routes live here.
use iroh::{
    Endpoint, EndpointAddr, EndpointId, SecretKey, TransportAddr,
    address_lookup::memory::MemoryLookup,
    endpoint::{
        presets,
        transports::{CustomEndpoint, CustomSender, CustomTransport, RecvInfo, Transmit},
    },
};
use iroh_base::CustomAddr;
use n0_watcher::{Direct, Watchable};
use std::{
    collections::BTreeMap,
    io,
    sync::{Arc, Mutex, MutexGuard},
    task::{Context, Poll},
    time::Duration,
};
use tokio::{sync::mpsc, time::Instant};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Router {
    Open,
    Strict,
    NoUdp,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Day {
    pub delay: u64,
    pub loss: u64,
    pub rate: u64,
    pub break_for: Duration,
    pub router: [Router; 2],
    pub relay: Option<u64>,
}

/// SplitMix64, for reproducible faults only. Device identities always use the OS.
#[derive(Debug)]
struct Dice(u64);

impl Dice {
    fn below(&mut self, n: u64) -> u64 {
        self.0 = self.0.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        (z ^ (z >> 31)) % n
    }
}

impl Day {
    pub fn new(seed: u64) -> Self {
        let mut dice = Dice(seed);
        let delay = match dice.below(12) {
            0 => 1,
            1 => 600,
            2..=6 => 2 + dice.below(75),
            _ => 77 + dice.below(523),
        };
        let loss = if dice.below(4) == 0 { 0 } else { dice.below(31) };
        let rate = (64_000u64 << dice.below(15)).min(1_000_000_000);
        let break_for = Duration::from_secs(1 << dice.below(15));
        let router = std::array::from_fn(|_| match dice.below(3) {
            0 => Router::Open,
            1 => Router::Strict,
            _ => Router::NoUdp,
        });
        let relay = match dice.below(8) {
            0 => None,
            1 => Some(200 + dice.below(300)),
            _ => Some(5 + dice.below(70)),
        };
        Self { delay, loss, rate, break_for, router, relay }
    }

    pub fn direct(&self) -> bool {
        self.router.contains(&Router::Open) && !self.router.contains(&Router::NoUdp)
    }
}

pub const MARK: &[u8] = b"copper-mango-718";
pub use nova_road::ALPN;
pub const SLOTS: usize = 4096;
const KIND: u64 = 0x20;

#[derive(Default, Clone, Copy, Debug)]
pub struct Count {
    pub bytes: usize,
    pub packets: usize,
    pub relay: usize,
    pub dropped: usize,
    pub doubled: usize,
    pub delayed: usize,
    pub peak: usize,
    pub readable: bool,
    #[cfg(test)]
    pub small: usize,
    #[cfg(test)]
    pub large: usize,
    #[cfg(test)]
    pub damaged: usize,
}

#[derive(Debug)]
struct Packet {
    from: CustomAddr,
    data: Box<[u8]>,
}

#[derive(Debug)]
struct Node {
    id: EndpointId,
    addrs: Watchable<Vec<CustomAddr>>,
    send: mpsc::Sender<Packet>,
    free: Instant,
}

#[derive(Debug)]
struct State {
    day: Day,
    dice: Dice,
    nodes: BTreeMap<u8, Node>,
    cut: bool,
    fixed: bool,
    #[cfg(test)]
    late: Vec<Duration>,
    #[cfg(test)]
    stopped: Option<u8>,
    #[cfg(test)]
    silent: Option<u8>,
    #[cfg(test)]
    damage: Option<(u8, usize)>,
    epoch: u64,
    count: Count,
}

#[derive(Clone, Debug)]
pub struct Net {
    inner: Arc<Mutex<State>>,
    book: MemoryLookup,
}

fn address(node: u8, version: u8) -> CustomAddr {
    CustomAddr::from_parts(KIND, &[node, version])
}

#[cfg(test)]
impl State {
    // Change a bounded number of packets after transit. Count what the receiver actually gets.
    fn in_transit(&mut self, mut packet: Packet) -> Packet {
        if let Some((source, left)) = &mut self.damage
            && *left > 0
            && packet.from.data()[0] == *source
            && packet.data.len() > 48
        {
            let at = packet.data.len() / 2;
            packet.data[at] ^= 1;
            *left -= 1;
            self.count.damaged += 1;
        }
        packet
    }
}

impl Net {
    pub fn new(seed: u64, day: Day) -> Self {
        let state = State {
            day,
            dice: Dice(seed ^ 0xa593_c47b),
            nodes: BTreeMap::new(),
            cut: false,
            fixed: false,
            #[cfg(test)]
            late: Vec::new(),
            #[cfg(test)]
            stopped: None,
            #[cfg(test)]
            silent: None,
            #[cfg(test)]
            damage: None,
            epoch: 0,
            count: Count::default(),
        };
        Self { inner: Arc::new(Mutex::new(state)), book: MemoryLookup::new() }
    }

    fn state(&self) -> MutexGuard<'_, State> {
        self.inner.lock().expect("private network")
    }

    #[cfg(test)]
    pub fn fixed(&self, delay: u64) {
        let mut state = self.state();
        state.fixed = true;
        state.day.delay = delay;
    }

    #[cfg(test)]
    pub fn take_lateness(&self) -> Vec<Duration> {
        std::mem::take(&mut self.state().late)
    }

    pub fn count(&self) -> Count {
        self.state().count
    }

    pub fn send_unsealed(&self) {
        let port = self.port(4, SecretKey::generate().public());
        port.packet(&address(0, 0), MARK);
    }

    #[cfg(test)]
    pub fn stop_large(&self, source: u8) {
        self.state().stopped = Some(source);
    }

    #[cfg(test)]
    pub fn stop_sending(&self, source: u8) {
        self.state().silent = Some(source);
    }

    #[cfg(test)]
    pub fn resume_large(&self) {
        self.state().stopped = None;
    }

    #[cfg(test)]
    pub fn damage_next(&self, source: u8, packets: usize) {
        self.state().damage = Some((source, packets));
    }

    pub fn cut(&self) {
        let mut state = self.state();
        state.cut = true;
        state.epoch += 1;
        for node in state.nodes.values_mut() {
            node.free = Instant::now();
        }
    }

    pub fn restore(&self) {
        let mut state = self.state();
        state.cut = false;
        #[cfg(test)]
        {
            state.silent = None;
        }
        state.day.relay.get_or_insert(35);
    }

    fn port(&self, at: u8, id: EndpointId) -> Port {
        let (send, recv) = mpsc::channel(SLOTS);
        let addr = address(at, 0);
        let addrs = Watchable::new(vec![addr.clone()]);
        self.state().nodes.insert(at, Node { id, addrs: addrs.clone(), send, free: Instant::now() });
        self.book.set_endpoint_info(EndpointAddr::from_parts(id, [TransportAddr::Custom(addr)]));
        Port { net: self.clone(), at, addrs, recv: Arc::new(Mutex::new(recv)) }
    }

    pub fn move_node(&self, at: u8) {
        let state = self.state();
        let node = &state.nodes[&at];
        let addr = address(at, node.addrs.get()[0].data()[1].wrapping_add(1));
        let _ = node.addrs.set(vec![addr.clone()]);
        self.book.set_endpoint_info(EndpointAddr::from_parts(node.id, [TransportAddr::Custom(addr)]));
    }

    pub fn builder(&self, at: u8, id: EndpointId) -> iroh::endpoint::Builder {
        let port = self.port(at, id);
        Endpoint::builder(presets::Minimal)
            .clear_ip_transports()
            .clear_relay_transports()
            .add_custom_transport(Arc::new(port))
            .address_lookup(self.book.clone())
    }

    pub async fn endpoint(&self, at: u8, key: SecretKey) -> Endpoint {
        self.builder(at, key.public())
            .secret_key(key)
            .alpns(vec![ALPN.to_vec()])
            .bind()
            .await
            .expect("private endpoint")
    }
}

#[derive(Clone, Debug)]
struct Port {
    net: Net,
    at: u8,
    addrs: Watchable<Vec<CustomAddr>>,
    recv: Arc<Mutex<mpsc::Receiver<Packet>>>,
}

impl Port {
    fn addr(&self) -> CustomAddr {
        self.addrs.get()[0].clone()
    }

    fn packet(&self, to: &CustomAddr, data: &[u8]) {
        let mut state = self.net.state();
        state.count.packets += 1;
        let fixed = state.fixed;
        #[cfg(test)]
        if state.silent == Some(self.at) {
            state.count.bytes += data.len();
            state.count.dropped += 1;
            return;
        }
        #[cfg(test)]
        let one_way = state.stopped == Some(self.at) && state.day.direct();
        let State { day, dice, nodes, cut, epoch, count, .. } = &mut *state;
        count.bytes += data.len();
        let relay = !day.direct();
        if relay {
            count.relay += data.len();
        }
        count.readable |= data.windows(MARK.len()).any(|part| part == MARK);
        #[cfg(test)]
        if one_way {
            if data.len() > 48 {
                count.large += 1;
                count.dropped += 1;
                return;
            }
            count.small += 1;
        }
        let Some(target) = nodes.get(&to.data()[0]) else { return };
        if *cut || relay && day.relay.is_none() || target.addrs.get()[0] != *to {
            count.dropped += 1;
            return;
        }
        let send = target.send.clone();
        let Some(source) = nodes.get_mut(&self.at) else { return };
        let transfer = (data.len() as u64 * 8_000_000).div_ceil(day.rate);
        source.free = source.free.max(Instant::now()) + Duration::from_micros(transfer);
        if dice.below(100) < day.loss {
            count.dropped += 1;
            return;
        }
        let delay = day.delay + if relay { day.relay.unwrap_or_default() } else { 0 };
        let extra = if !fixed && dice.below(17) == 0 {
            count.delayed += 1;
            delay
        } else {
            0
        };
        let jitter = if fixed { 0 } else { dice.below(1 + delay / 4) };
        let due = source.free + Duration::from_millis(delay + extra + jitter);
        let double = !fixed && dice.below(23) == 0;
        count.doubled += usize::from(double);
        for i in 0..=u64::from(double) {
            // Reserve before spawning. Even an hour of silence can never leave more than SLOTS packets in flight.
            let Ok(slot) = send.clone().try_reserve_owned() else {
                count.dropped += 1;
                return;
            };
            count.peak = count.peak.max(SLOTS - send.capacity());
            let packet = Packet { from: self.addr(), data: data.into() };
            let (net, sent, dst) = (self.net.clone(), *epoch, to.clone());
            tokio::spawn(async move {
                tokio::time::sleep_until(due + Duration::from_millis(i * 3)).await;
                let mut state = net.state();
                if state.epoch == sent && state.nodes[&dst.data()[0]].addrs.get()[0] == dst {
                    #[cfg(test)]
                    let packet = state.in_transit(packet);
                    #[cfg(test)]
                    if fixed {
                        state.late.push(due.elapsed());
                    }
                    slot.send(packet);
                } else {
                    state.count.dropped += 1;
                }
            });
        }
    }
}

impl CustomTransport for Port {
    fn bind(&self) -> io::Result<Box<dyn CustomEndpoint>> {
        Ok(Box::new(self.clone()))
    }
}

impl CustomSender for Port {
    fn is_valid_send_addr(&self, addr: &CustomAddr) -> bool {
        addr.id() == KIND && addr.data().len() == 2
    }
    fn poll_send(
        &self,
        _: &mut Context<'_>,
        to: &CustomAddr,
        _: Option<&CustomAddr>,
        msg: &Transmit<'_>,
    ) -> Poll<io::Result<()>> {
        let size = msg.segment_size.unwrap_or(msg.contents.len()).max(1);
        for packet in msg.contents.chunks(size) {
            self.packet(to, packet);
        }
        Poll::Ready(Ok(()))
    }
}

impl CustomEndpoint for Port {
    fn watch_local_addrs(&self) -> Direct<Vec<CustomAddr>> {
        self.addrs.watch()
    }
    fn create_sender(&self) -> Arc<dyn CustomSender> {
        Arc::new(self.clone())
    }
    fn poll_recv(
        &mut self,
        cx: &mut Context<'_>,
        buf: &mut [io::IoSliceMut<'_>],
        meta: &mut [noq_udp::RecvMeta],
        info: &mut [RecvInfo],
    ) -> Poll<io::Result<usize>> {
        let mut recv = self.recv.lock().expect("private socket");
        let Some(packet) = std::task::ready!(recv.poll_recv(cx)) else {
            return Poll::Ready(Err(io::ErrorKind::BrokenPipe.into()));
        };
        let n = packet.data.len();
        if buf.is_empty() || n > buf[0].len() {
            return Poll::Ready(Err(io::ErrorKind::InvalidData.into()));
        }
        buf[0][..n].copy_from_slice(&packet.data);
        info[0] = RecvInfo::new(packet.from, Some(self.addr()));
        meta[0].len = n;
        meta[0].stride = n;
        Poll::Ready(Ok(1))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_seed_owns_a_bad_day() {
        let days: Vec<_> = (0..1000).map(Day::new).collect();
        assert_eq!(days, (0..1000).map(Day::new).collect::<Vec<_>>());
        assert!(days.iter().all(|d| (1..=600).contains(&d.delay)
            && d.loss <= 30
            && (64_000..=1_000_000_000).contains(&d.rate)
            && d.break_for.as_secs() >= 1));
        for test in [
            |d: &Day| d.delay == 1,
            |d: &Day| d.delay == 600,
            |d: &Day| d.loss == 0,
            |d: &Day| d.loss == 30,
            |d: &Day| d.rate == 64_000,
            |d: &Day| d.rate == 1_000_000_000,
            |d: &Day| d.break_for.as_secs() >= 7200,
            |d: &Day| d.router.contains(&Router::Strict),
            |d: &Day| d.router.contains(&Router::NoUdp),
            |d: &Day| d.relay.is_none(),
            |d: &Day| d.relay.is_some_and(|ms| ms > 200),
        ] {
            assert!(days.iter().any(test), "a fault never happens");
        }
    }
    #[tokio::test(start_paused = true)]
    async fn a_real_encrypted_reply_takes_four_crossings_and_the_relay_sees_no_words() {
        let day = Day { delay: 40, loss: 0, rate: 64_000, router: [Router::NoUdp; 2], relay: Some(20), ..Day::new(1) };
        let net = Net::new(1, day);
        let host = net.endpoint(0, SecretKey::generate()).await;
        let near = net.endpoint(1, SecretKey::generate()).await;
        assert!(host.bound_sockets().is_empty());
        let start = Instant::now();
        let wait = async {
            tokio::join!(
                async {
                    let c = host.accept().await.unwrap().await.unwrap();
                    assert_eq!(c.remote_id(), near.id());
                    let (mut w, mut r) = c.accept_bi().await.unwrap();
                    let value = r.read_to_end(100).await.unwrap();
                    assert_eq!(value, MARK);
                    w.write_all(&value).await.unwrap();
                    w.finish().unwrap();
                    c.closed().await;
                },
                async {
                    let c = near.connect(host.id(), ALPN).await.unwrap();
                    let (mut w, mut r) = c.open_bi().await.unwrap();
                    w.write_all(MARK).await.unwrap();
                    w.finish().unwrap();
                    assert_eq!(r.read_to_end(100).await.unwrap(), MARK);
                    let took = start.elapsed();
                    c.close(0u32.into(), b"");
                    took
                }
            )
            .1
        };
        let took = tokio::time::timeout(Duration::from_secs(20), wait).await.unwrap();
        assert!(took >= Duration::from_millis(240), "{took:?}");
        let count = net.count();
        assert!(count.relay > 2400);
        assert_eq!(count.bytes, count.relay);
        assert!(!count.readable);
        assert!(net.count().peak <= SLOTS);
        tokio::join!(host.close(), near.close());
    }

    #[tokio::test(start_paused = true)]
    async fn a_dead_relay_stops_a_strict_pair_and_a_moved_address_stops_old_packets() {
        let day =
            Day { delay: 5, loss: 0, rate: 1_000_000_000, router: [Router::Strict; 2], relay: None, ..Day::new(8) };
        let net = Net::new(1, day);
        let a = net.port(0, SecretKey::generate().public());
        let b = net.port(1, SecretKey::generate().public());
        let old = b.addr();
        a.packet(&old, MARK);
        assert_eq!(net.count().dropped, 1);
        net.restore();
        net.move_node(1);
        a.packet(&old, MARK);
        assert_eq!(net.count().dropped, 2);
        a.packet(&b.addr(), MARK);
        let packet = tokio::time::timeout(Duration::from_secs(2), async {
            std::future::poll_fn(|cx| b.recv.lock().unwrap().poll_recv(cx)).await
        })
        .await
        .unwrap()
        .unwrap();
        assert_eq!(&*packet.data, MARK);
        assert!(net.count().readable, "the plaintext control must be caught");
        net.cut();
        a.packet(&b.addr(), MARK);
        assert_eq!(net.count().dropped, 3);
    }

    #[tokio::test(start_paused = true)]
    async fn one_way_for_ten_minutes_but_small_probes_still_pass() {
        let net = Net::new(71, Day { router: [Router::Open; 2], ..crate::play::clear() });
        let a = net.port(0, SecretKey::generate().public());
        let b = net.port(1, SecretKey::generate().public());
        let body = [42; 96];
        let probe = [37; 20];
        let next = |port: Port| async move {
            tokio::time::timeout(
                Duration::from_secs(1),
                std::future::poll_fn(|cx| port.recv.lock().expect("queue").poll_recv(cx)),
            )
            .await
            .expect("packet due")
            .expect("packet")
            .data
        };
        net.stop_large(0);
        for _ in 0..2 {
            a.packet(&b.addr(), &body);
            b.packet(&a.addr(), &body);
            a.packet(&b.addr(), &probe);
            assert_eq!(next(a.clone()).await.as_ref(), &body);
            assert_eq!(next(b.clone()).await.as_ref(), &probe);
            tokio::time::sleep(Duration::from_secs(300)).await;
        }
        assert_eq!(net.count().dropped, 2);
        assert_eq!(net.count().large, 2);
        assert_eq!(net.count().small, 2);
        net.resume_large();
        a.packet(&b.addr(), &body);
        assert_eq!(next(b).await.as_ref(), &body);
    }

    #[tokio::test(start_paused = true)]
    async fn one_bit_of_one_packet_is_damaged_in_transit() {
        let net = Net::new(1, crate::play::clear());
        let a = net.port(0, SecretKey::generate().public());
        let b = net.port(1, SecretKey::generate().public());
        let original = [42u8; 100];
        net.damage_next(0, 1);
        for bits in [1, 0] {
            a.packet(&b.addr(), &original);
            let received = std::future::poll_fn(|cx| b.recv.lock().unwrap().poll_recv(cx)).await.unwrap();
            assert_eq!(received.data.len(), original.len());
            let errors: u32 = received.data.iter().zip(original).map(|(a, b)| (a ^ b).count_ones()).sum();
            assert_eq!(errors, bits);
        }
        assert_eq!(net.count().damaged, 1);
        assert_eq!(net.count().dropped, 0);
    }
}
