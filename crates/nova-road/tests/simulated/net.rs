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
pub const SLOTS: usize = 128;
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
    #[cfg(test)]
    sent: Instant,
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
    /// From these nothing arrives that is larger than so many bytes.
    #[cfg(test)]
    stopped: (Vec<u8>, usize),
    /// The second way lets everything through and is so many milliseconds longer.
    #[cfg(test)]
    longer: Option<u64>,
    #[cfg(test)]
    silent: Option<u8>,
    #[cfg(test)]
    damage: Option<(u8, usize)>,
    #[cfg(test)]
    held: Instant,
    #[cfg(test)]
    forgets: Option<(u8, Duration)>,
    epoch: u64,
    count: Count,
}

#[derive(Clone, Debug)]
pub struct Net {
    inner: Arc<Mutex<State>>,
    book: MemoryLookup,
}

/// The version of each second address. Nobody moves so often.
const SECOND: u8 = 200;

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
            stopped: Default::default(),
            #[cfg(test)]
            longer: None,
            #[cfg(test)]
            silent: None,
            #[cfg(test)]
            damage: None,
            #[cfg(test)]
            held: Instant::now(),
            #[cfg(test)]
            forgets: None,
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

    // Only gap.rs uses this and `resume_large`. Both conditions on one line would warn in nova-play, which builds this file
    // too and has no such feature.
    #[cfg(test)]
    #[cfg(feature = "relay-test")]
    pub fn stop_large(&self, sources: &[u8]) {
        self.stop_over(sources, 48);
    }

    /// The same, and not on the second way. That one is a little longer, so a call is heard first where its answer gets lost.
    #[cfg(test)]
    #[cfg(feature = "relay-test")]
    pub fn stop_large_on_the_first(&self, sources: &[u8]) {
        self.stop_large(sources);
        self.state().longer = Some(5);
    }

    #[cfg(test)]
    #[cfg(feature = "relay-test")]
    pub fn stop_over(&self, sources: &[u8], bytes: usize) {
        self.state().stopped = (sources.to_vec(), bytes);
    }

    #[cfg(test)]
    pub fn stop_sending(&self, source: u8) {
        self.state().silent = Some(source);
    }

    #[cfg(test)]
    #[cfg(feature = "relay-test")]
    pub fn resume_large(&self) {
        self.state().stopped.0.clear();
    }

    #[cfg(test)]
    pub fn damage_next(&self, source: u8, packets: usize) {
        self.state().damage = Some((source, packets));
    }

    #[cfg(test)]
    pub fn weather(&self, delay: u64, loss: u64) {
        let mut state = self.state();
        (state.day.delay, state.day.loss) = (delay, loss);
    }

    /// One of the two is so busy that nothing of it runs for this long. What is on its way comes after that, late and whole.
    #[cfg(test)]
    pub fn hold(&self, time: Duration) {
        self.state().held = Instant::now() + time;
    }

    /// The router of this one lets nothing in once it has sent nothing for so long.
    #[cfg(test)]
    pub fn forgets(&self, at: u8, after: Duration) {
        self.state().forgets = Some((at, after));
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
        // Whoever starts anew is where it was, or where it was moved to meanwhile.
        let was = self.state().nodes.get(&at).map(|node| node.addrs.get()[0].clone());
        let addr = was.unwrap_or_else(|| address(at, 0));
        let addrs = Watchable::new(vec![addr.clone()]);
        self.state().nodes.insert(
            at,
            Node {
                id,
                addrs: addrs.clone(),
                send,
                free: Instant::now(),
                #[cfg(test)]
                sent: Instant::now(),
            },
        );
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

    /// This one can be reached on a second direct way as well, as with two kinds of addresses or a VPN.
    #[cfg(test)]
    #[cfg(feature = "relay-test")]
    pub fn two_ways(&self, at: u8) {
        let state = self.state();
        let node = &state.nodes[&at];
        let all = vec![node.addrs.get()[0].clone(), address(at, SECOND)];
        let _ = node.addrs.set(all.clone());
        self.book.set_endpoint_info(EndpointAddr::from_parts(node.id, all.into_iter().map(TransportAddr::Custom)));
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

    /// Where this one is on the way that leads to `other`.
    fn beside(&self, other: &CustomAddr) -> CustomAddr {
        let all = self.addrs.get();
        all.iter().find(|it| it.data()[1] == other.data()[1]).unwrap_or(&all[0]).clone()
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
        let longer = state.longer.filter(|_| to.data()[1] == SECOND);
        #[cfg(test)]
        let one_way =
            (state.stopped.0.contains(&self.at) && state.day.direct() && longer.is_none()).then_some(state.stopped.1);
        #[cfg(test)]
        let (held, forgets) = (state.held, state.forgets);
        let State { day, dice, nodes, cut, epoch, count, .. } = &mut *state;
        count.bytes += data.len();
        let relay = !day.direct();
        if relay {
            count.relay += data.len();
        }
        count.readable |= data.windows(MARK.len()).any(|part| part == MARK);
        #[cfg(test)]
        if let Some(bytes) = one_way {
            if data.len() > bytes {
                count.large += 1;
                count.dropped += 1;
                return;
            }
            count.small += 1;
        }
        let Some(target) = nodes.get(&to.data()[0]) else { return };
        if *cut || relay && day.relay.is_none() || !target.addrs.get().contains(to) {
            count.dropped += 1;
            return;
        }
        #[cfg(test)]
        if forgets.is_some_and(|(at, after)| at == to.data()[0] && target.sent.elapsed() > after) {
            count.dropped += 1;
            return;
        }
        let send = target.send.clone();
        let Some(source) = nodes.get_mut(&self.at) else { return };
        #[cfg(test)]
        {
            source.sent = Instant::now();
        }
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
        #[cfg(test)]
        let due = due.max(held) + Duration::from_millis(longer.unwrap_or_default());
        let double = !fixed && dice.below(23) == 0;
        count.doubled += usize::from(double);
        for i in 0..=u64::from(double) {
            // Reserve before spawning. Even an hour of silence can never leave more than SLOTS packets in flight.
            let Ok(slot) = send.clone().try_reserve_owned() else {
                count.dropped += 1;
                return;
            };
            count.peak = count.peak.max(SLOTS - send.capacity());
            let packet = Packet { from: self.beside(to), data: data.into() };
            let (net, sent, dst) = (self.net.clone(), *epoch, to.clone());
            tokio::spawn(async move {
                tokio::time::sleep_until(due + Duration::from_millis(i * 3)).await;
                let mut state = net.state();
                if state.epoch == sent && state.nodes[&dst.data()[0]].addrs.get().contains(&dst) {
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
        let here = self.beside(&packet.from);
        info[0] = RecvInfo::new(packet.from, Some(here));
        meta[0].len = n;
        meta[0].stride = n;
        Poll::Ready(Ok(1))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test(start_paused = true)]
    async fn a_moved_address_stops_old_packets_and_a_plain_word_is_noticed() {
        let net = Net::new(1, crate::play::clear());
        let a = net.port(0, SecretKey::generate().public());
        let b = net.port(1, SecretKey::generate().public());
        let old = b.addr();
        net.move_node(1);
        a.packet(&old, MARK);
        assert_eq!(net.count().dropped, 1);
        assert!(net.count().readable, "the plaintext control must be caught");
    }
}
