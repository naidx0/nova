use crate::{
    Identity, Invitation, Invited, Peer,
    access::{ACTIVE, Access, Change, Live},
    dial::{self, parse},
    exchange::{Handle, Unpaired, Verifier, binding, refused},
    log::Log,
    wire::{self, ALPN, CONTINUE, OPEN, PAIR, READY, RESUME, SINGLE, gone},
};
use iroh::{
    Endpoint, EndpointAddr, EndpointId, RelayMap, RelayMode, RelayUrl, SecretKey, TransportAddr, Watcher,
    address_lookup::memory::MemoryLookup,
    endpoint::{
        Builder, Connection, Incoming, IncomingAddr, PathEvent, PathStats, QuicTransportConfig, RecvStream,
        RelayStatus, SendStream, Side, presets,
    },
};
use n0_future::StreamExt as _;
use nova_link::{Later, Stream};
use nova_model::ThingId;
use std::{
    collections::{BTreeSet, VecDeque},
    io,
    net::SocketAddr,
    pin::Pin,
    sync::{Arc, Mutex, MutexGuard, atomic::Ordering},
    task::{Context, Poll},
    time::{Duration, SystemTime},
};
use tokio::{
    io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt, ReadBuf},
    sync::{broadcast, mpsc},
    task::{JoinHandle, JoinSet},
    time::{Instant, timeout},
};

/// For a relay to answer somebody new. Shorter than the engine waits, so that it hears a no and not nothing.
const ANSWERS: Duration = Duration::from_secs(8);
/// To say what one wants. A pairing that has begun may take as long as the other side waits for it.
const ASKS: Duration = Duration::from_secs(60);
/// So long after our answer a greeting is done, also far away.
const HEARD: Duration = Duration::from_millis(500);
/// For the relay to bring a call that came on a direct way.
const BRINGS: Duration = Duration::from_secs(2);
/// The kit sends the first packet of a call again after one second, and after two more.
const AGAIN: Duration = Duration::from_millis(900);
/// After so long a silence it is another call. One of those packets can get lost.
const ANOTHER: Duration = Duration::from_millis(3500);

const REFUSED: &str = "its request was refused";
/// How long until a relay that is gone is asked again: each second for two minutes, then less and less.
fn again(gone: Duration) -> Duration {
    Duration::from_secs(match gone.as_secs() {
        ..120 => 1,
        120..1800 => 5,
        _ => 30,
    })
}

#[derive(Clone)]
pub struct Device {
    endpoint: Endpoint,
    relays: RelayMap,
    access: Arc<Access>,
    failed: Arc<Failed>,
    /// Who just said that it is awake.
    awake: broadcast::Sender<EndpointId>,
    /// Where the devices of a test find each other, which have no relay.
    book: Option<MemoryLookup>,
}

impl Identity {
    /// Open a normal device without publishing addresses. Either end may replace the default relays.
    pub async fn online(self, relays: RelayMode) -> io::Result<Device> {
        self.bind(Endpoint::builder(presets::Minimal), relays).await
    }

    /// Also used for a private network, or a machine on which only a relay is allowed.
    pub async fn bind(self, builder: Builder, relays: RelayMode) -> io::Result<Device> {
        let map = relays.relay_map();
        let endpoint = builder
            .secret_key(self.record.key.clone())
            .alpns(vec![ALPN.to_vec(), SINGLE.to_vec()])
            .relay_mode(relays)
            .transport_config(dial::limits().build())
            .bind()
            .await
            .map_err(gone)?;
        Ok(Device {
            endpoint,
            relays: map,
            access: Access::new(self),
            failed: Arc::default(),
            awake: broadcast::channel(64).0,
            book: None,
        })
    }
}

/// In which networks it is. Without the ports: some routers give another one each time somebody looks.
fn places(addr: &EndpointAddr) -> BTreeSet<TransportAddr> {
    let place = |it: &TransportAddr| match it {
        TransportAddr::Ip(at) => TransportAddr::Ip(SocketAddr::new(at.ip(), 0)),
        other => other.clone(),
    };
    addr.addrs.iter().map(place).collect()
}

impl Device {
    pub fn id(&self) -> EndpointId {
        self.endpoint.id()
    }
    pub fn sockets(&self) -> Vec<SocketAddr> {
        self.endpoint.bound_sockets()
    }
    pub async fn wait_online(&self) {
        self.endpoint.online().await;
    }
    pub async fn close(&self) {
        self.endpoint.close().await;
    }
    pub fn path(&self, id: EndpointId) -> io::Result<Option<crate::Path>> {
        self.access.path(id)
    }

    pub fn relays(&self) -> usize {
        self.relays.len()
    }

    pub(crate) fn urls(&self) -> Vec<RelayUrl> {
        self.relays.urls()
    }

    /// For tests without a relay: also what it opens beside itself is found by this book.
    #[doc(hidden)]
    pub fn in_book(mut self, book: &MemoryLookup) -> Self {
        self.book = Some(book.clone());
        self
    }

    /// An end of its own under another key, for a moment. Only through the relay, so nobody learns where this computer is.
    pub(crate) async fn aside(
        &self,
        key: SecretKey,
        alpns: Vec<Vec<u8>>,
        limits: QuicTransportConfig,
    ) -> io::Result<Endpoint> {
        let relays = RelayMode::Custom(self.relays.clone());
        let end = Endpoint::builder(presets::Minimal).secret_key(key).alpns(alpns).transport_config(limits);
        let end = end.relay_mode(relays).clear_ip_transports();
        let Some(book) = &self.book else {
            if self.relays.is_empty() {
                return Err(io::ErrorKind::Unsupported.into());
            }
            return end.bind().await.map_err(gone);
        };
        let end = end.bind_addr("127.0.0.1:0").map_err(gone)?.address_lookup(book.clone());
        let end = end.bind().await.map_err(gone)?;
        let all = end.bound_sockets().into_iter();
        book.set_endpoint_info(all.fold(EndpointAddr::new(end.id()), EndpointAddr::with_ip_addr));
        Ok(end)
    }

    pub(crate) fn open(&self) -> io::Result<Option<(u64, String)>> {
        self.access.open(self.id())
    }

    /// Whether a relay answers now. It is asked as somebody new: the line this device holds may be from before the
    /// network went, and looks open until somebody writes on it.
    pub async fn relay_answers(&self) -> io::Result<bool> {
        let relays = RelayMode::Custom(self.relays.clone());
        let asks = Endpoint::builder(presets::Minimal).clear_ip_transports().relay_mode(relays).bind().await;
        let asks = asks.map_err(gone)?;
        let answers = timeout(ANSWERS, asks.online()).await.is_ok();
        asks.close().await;
        Ok(answers)
    }

    pub fn devices(&self) -> io::Result<Vec<Peer>> {
        self.access.peers()
    }
    pub fn invited(&self) -> io::Result<(u64, Invited)> {
        self.access.invited()
    }
    pub fn guests(&self) -> io::Result<Vec<(EndpointId, ThingId)>> {
        self.access.guests()
    }
    pub async fn remove(&self, id: EndpointId) -> io::Result<()> {
        let own = self.is_own(id)?;
        self.access.change(Change::Remove(id)).await?;
        if own {
            // One that is off now keeps its row until its person takes that away too.
            let device = self.clone();
            tokio::spawn(async move { timeout(ANSWERS, device.tells(id, wire::REMOVED)).await });
        }
        Ok(())
    }

    /// One of the person's own, not a guest.
    fn is_own(&self, id: EndpointId) -> io::Result<bool> {
        Ok(self.devices()?.iter().any(|p| p.id == id) && !self.guests()?.iter().any(|(guest, _)| *guest == id))
    }

    /// A fresh offer replaces the previous one. It lasts ten minutes or three login attempts.
    pub async fn invite(&self) -> io::Result<Invitation> {
        self.reserve_invite(None)?.await
    }

    /// A guest invitation lasts three minutes or three login attempts.
    pub async fn invite_thread(&self, thread: ThingId) -> io::Result<Invitation> {
        self.reserve_invite(Some(thread))?.await
    }

    pub(crate) fn reserve_invite(
        &self,
        thread: Option<ThingId>,
    ) -> io::Result<impl Future<Output = io::Result<Invitation>> + '_> {
        let request = self.access.cancel()?;
        Ok(async move {
            let (verifier, digits) = tokio::task::spawn_blocking(Verifier::register).await.map_err(gone)??;
            self.access.offer(request, self.id(), verifier, digits, thread)
        })
    }

    pub fn cancel(&self) -> io::Result<()> {
        self.access.cancel().map(drop)
    }

    /// The first window can use the very stream on which the host accepted its proof.
    pub async fn pair(&self, link: &str, digits: &str) -> io::Result<Road> {
        let (host, id) = parse(link, digits)?;
        if host == self.id() {
            return Err(refused(()));
        }
        self.enter(host, Some((id, digits))).await
    }

    /// A host that proved the digits but whose last reply or local write may have been lost.
    pub fn pending(&self) -> io::Result<Vec<EndpointId>> {
        self.access.pending()
    }

    /// Retry an interrupted pairing. This can only use an existing host grant.
    pub async fn resume_pair(&self, host: EndpointId) -> io::Result<Road> {
        if !self.pending()?.contains(&host) {
            return Err(refused(()));
        }
        self.enter(host, None).await
    }

    async fn enter(&self, host: EndpointId, offer: Option<(Handle, &str)>) -> io::Result<Road> {
        let prepare = |again: bool| async move {
            if !again {
                self.access.change(Change::Prepare(host)).await?;
            } else if !self.pending()?.contains(&host) {
                return Err(refused(()));
            }
            Ok(())
        };
        let (peer, to, from) = dial::enter(&self.endpoint, &self.relays, host, offer, prepare).await?;
        self.confirm(peer, to, from).await
    }

    async fn confirm(&self, peer: Connection, to: SendStream, from: RecvStream) -> io::Result<Road> {
        let host = peer.remote_id();
        self.learns(&peer);
        self.access.change(Change::Remember(host)).await?;
        let live = self.access.attach(peer, false)?;
        let first = Some(self.checked(live, from, to));
        Ok(Road { device: self.clone(), host, first: Arc::new(Mutex::new(first)) })
    }

    pub fn road(&self, host: EndpointId) -> io::Result<Road> {
        if !self.devices()?.iter().any(|p| p.id == host && p.outgoing) {
            return Err(io::ErrorKind::PermissionDenied.into());
        }
        Ok(Road { device: self.clone(), host, first: Arc::default() })
    }

    /// What becomes of its lines is told there from now on, in words that name nobody.
    pub fn logs_to(&self, to: nova_link::Says) {
        self.access.log.to(to);
    }

    fn checked(&self, live: Arc<Live>, from: RecvStream, to: SendStream) -> Checked {
        let progress = (!self.relays.is_empty())
            .then(|| Progress::new(live.peer.clone(), self.failed.clone(), self.access.log.clone()));
        Checked { live, from, to, progress }
    }

    /// This computer goes to sleep, or the engine ends. Who is connected hears it at once, and nobody has to find out by
    /// waiting. It takes no time: what has to be sent is on its way when this returns or a moment later.
    pub fn leaves(&self) {
        self.access.leave();
    }

    /// It is awake again. What was open before is asked at once, all that are looked for are dialled at once, and the
    /// person's own computers hear of it.
    pub async fn back(&self) {
        self.access.back();
        for peer in self.devices().unwrap_or_default().into_iter().filter(|p| p.outgoing) {
            let _ = self.awake.send(peer.id);
        }
        self.comes_back().await;
    }

    /// Whether this computer takes its own way out for open.
    fn is_up(&self) -> bool {
        self.relays.is_empty() || dial::seems(&self.endpoint)
    }

    /// Whether it is, asked for real. Without any relay there is nobody to ask, and its own address stays when the way out is
    /// gone, so then nobody knows. One that was given other ways than sockets takes those for good.
    async fn works(&self) -> bool {
        if self.relays.is_empty() { self.endpoint.bound_sockets().is_empty() } else { dial::any(&self.relays).await }
    }

    // On startup, tell our own paired computers once. Guests never receive a presence signal.
    async fn tells(&self, id: EndpointId, what: u8) -> io::Result<()> {
        self.says(dial::half(&self.endpoint, self.relays.urls(), id).await?, id, what).await
    }

    async fn says(&self, peer: Connection, id: EndpointId, what: u8) -> io::Result<()> {
        self.access.meets(&peer);
        let (mut to, _from) = peer.open_bi().await.map_err(gone)?;
        // Paired again meanwhile.
        if what == wire::REMOVED && self.is_own(id)? {
            return Ok(());
        }
        to.write_u8(what).await?;
        peer.closed().await;
        Ok(())
    }

    /// The network may be back. When the relay was gone it is asked at once, and those who look for this computer hear of it.
    /// Whether it was there.
    pub async fn look(&self) -> bool {
        let there = dial::anew(&self.endpoint, &self.relays, &dial::Broke::default()).await;
        if there.is_empty() {
            return false;
        }
        self.access.retire_relayed();
        // A word to nobody opens the new line, also where there is nobody to tell, so that others find this computer. The
        // kit meanwhile lets go of the old way: a word to somebody in the same moment would still take it, and be lost.
        let nobody = dial::half(&self.endpoint, there.clone(), SecretKey::generate().public());
        let _ = timeout(Duration::from_millis(50), nobody).await;
        let mut told = JoinSet::new();
        for id in self.access.own_windows().unwrap_or_default() {
            let (device, there) = (self.clone(), there.clone());
            told.spawn(timeout(ANSWERS, async move {
                // The word goes at once: until the greeting is whole another line may take over, and it would be lost.
                device.says(dial::half(&device.endpoint, there, id).await?, id, wire::AWAKE).await
            }));
        }
        told.join_all().await;
        true
    }

    /// It is in a network again, after sleep or somewhere else. The other ones still go to where it was, and what is open here
    /// may be dead: nobody would know before the next question on it.
    pub async fn comes_back(&self) {
        // It said goodbye, and is there again only when it is awake.
        if self.access.leaves() {
            return;
        }
        let mut all = JoinSet::new();
        for peer in self.devices().unwrap_or_default() {
            let device = self.clone();
            all.spawn(async move { drop(device.access.wake_readers(peer.id).await) });
        }
        // With another line to the relay they hear it over that one.
        if !self.look().await {
            for id in self.access.own_windows().unwrap_or_default() {
                let device = self.clone();
                all.spawn(async move { drop(timeout(ANSWERS, device.tells(id, wire::AWAKE)).await) });
            }
        }
        all.join_all().await;
    }

    /// The way to the relay can go while the addresses here stay as they are: the router is there, the internet is not. The
    /// kit then asks less and less often, and nobody finds this computer until it does. While there is a line this waits.
    async fn stays_found(&self) {
        let mut relay = self.endpoint.home_relay_status();
        let there = |all: &Vec<RelayStatus>| all.iter().any(RelayStatus::is_connected);
        loop {
            // The relay may have gone before this task first ran, including at startup after sleep.
            while there(&relay.get()) {
                if relay.updated().await.is_err() {
                    return;
                }
            }
            let mut gone = tokio::time::Instant::now();
            while !there(&relay.get()) {
                tokio::time::sleep(again(gone.elapsed())).await;
                if !self.look().await {
                    continue;
                }
                // Until the usual line is back nobody says when the way goes once more.
                while !there(&relay.get()) && dial::any(&self.relays).await {
                    tokio::time::sleep(Duration::from_secs(1)).await;
                }
                dial::lost();
                gone = tokio::time::Instant::now();
            }
        }
    }

    async fn reopen(&self, host: EndpointId) -> io::Result<Connection> {
        let mut anew = self.access.anew.subscribe();
        let mut network = self.endpoint.watch_addr();
        let before = places(&network.get());
        let (mut moved, mut freed) = (false, false);
        loop {
            if self.access.astray(host) {
                tokio::time::sleep(crate::access::FORGETS).await;
            }
            {
                let attempt = dial::reopen(&self.endpoint, &self.relays, host, &self.access.broke);
                let late = tokio::time::sleep(dial::SPARE);
                tokio::pin!(attempt, late);
                loop {
                    tokio::select! {
                        biased;
                        result = &mut attempt => return result.inspect(|line| self.learns(line)),
                        () = &mut late, if !freed => {
                            freed = dial::seems(&self.endpoint);
                            if freed {
                                self.access.frees(host);
                            } else {
                                // The direct way is all there is now. The relay may come back while this call waits.
                                late.as_mut().reset(Instant::now() + Duration::from_secs(1));
                            }
                        }
                        Ok(id) = anew.recv() => if id == host { break },
                        Ok(addr) = network.updated(), if !moved => if places(&addr) != before && !addr.addrs.is_empty() {
                            moved = true;
                            break;
                        },
                    }
                }
            }
            // The call that ends here also kept the old address.
            tokio::time::sleep(crate::access::FORGETS).await;
        }
    }

    pub fn door(&self) -> Door {
        let (queue, ready) = mpsc::channel(8);
        let device = self.clone();
        let online = dial::seems(&device.endpoint);
        let task = tokio::spawn(async move {
            let mut announcements = JoinSet::new();
            if !device.relays.is_empty() {
                let device = device.clone();
                announcements.spawn(async move {
                    device.stays_found().await;
                    Ok(Ok(()))
                });
            }
            if let Ok(peers) = device.access.own_windows() {
                for id in peers {
                    let device = device.clone();
                    announcements.spawn(async move { timeout(ANSWERS, device.tells(id, wire::AWAKE)).await });
                }
            }
            let mut waiting = JoinSet::new();
            let mut known = JoinSet::new();
            let mut network = device.endpoint.watch_addr();
            let mut before = places(&network.get());
            let mut relay = device.endpoint.home_relay_status();
            let stands = |all: &Vec<RelayStatus>| all.iter().any(RelayStatus::is_connected);
            // A line present when the door opened may have gone before this task got its first turn.
            let ready = stands(&relay.get());
            let mut stood = (online || ready).then_some(ready);
            let back = tokio::sync::watch::Sender::new(());
            let mut next = VecDeque::new();
            loop {
                while waiting.len() < 16
                    && let Some(incoming) = next.pop_front()
                {
                    let (device, queue, mut back) = (device.clone(), queue.clone(), back.subscribe());
                    waiting.spawn(timeout(dial::JOIN_LIMIT, async move {
                        device.receives(incoming, &queue, &mut back).await
                    }));
                }
                tokio::select! {
                    Ok(all) = relay.updated() => {
                        let now = stands(&all);
                        // Even the first usual line can take a greeting away from a spare.
                        if now && stood != Some(true) {
                            back.send_replace(());
                        }
                        if now && stood == Some(false) {
                            for id in device.access.own_windows().unwrap_or_default() {
                                let device = device.clone();
                                announcements.spawn(async move { timeout(ANSWERS, device.tells(id, wire::AWAKE)).await });
                            }
                        }
                        stood = if now { Some(true) } else { stood.map(|_| false) };
                    }
                    Some(_) = announcements.join_next(), if !announcements.is_empty() => {}
                    // Another network, or the same one again after the lid was closed. Without any there is nothing to ask.
                    Ok(addr) = network.updated() => if std::mem::replace(&mut before, places(&addr)) != places(&addr) && !addr.addrs.is_empty() {
                        let device = device.clone();
                        announcements.spawn(async move { timeout(ANSWERS, async { device.comes_back().await; Ok(()) }).await });
                    },
                    Some(_) = known.join_next(), if !known.is_empty()=>{}
                    Some(done) = waiting.join_next(), if !waiting.is_empty()=>{
                        if let Ok(Ok(Some(peer))) = done && known.len() < ACTIVE {
                            let (device,queue)=(device.clone(),queue.clone());
                            known.spawn(async move { device.more(peer, queue).await });
                        }
                    }
                    incoming=device.endpoint.accept(), if next.len()<16=>{
                        let Some(incoming)=incoming else{break};
                        let way=TransportAddr::from(incoming.remote_addr());
                        // At once, also when there is no place: what the relay brings of this call until then would go with it.
                        if device.failed.leaves(&way,dial::seems(&device.endpoint),||device.access.goes_on(&way)){
                            incoming.ignore();
                        } else {
                            next.push_back(incoming);
                        }
                    }
                }
            }
        });
        Door { task, ready }
    }

    async fn receives(
        &self,
        incoming: Incoming,
        queue: &mpsc::Sender<Checked>,
        back: &mut tokio::sync::watch::Receiver<()>,
    ) -> Option<Connection> {
        // The relay sends everything over the usual line once that is back, and the kit takes nothing from another line before the
        // greeting is done. To let go of it tells who calls at once.
        let beside = matches!(incoming.remote_addr(), IncomingAddr::Relay { url, .. } if url.query().is_some());
        let peer = tokio::select! {
            peer = timeout(ASKS, self.greets(incoming)) => peer.ok()??,
            Ok(()) = back.changed(), if beside => return None,
        };
        self.access.meets(&peer);
        // To drop the line without a no lets the other side try again.
        let stream = match self.accept(peer.clone()).await? {
            Ok(stream) => stream,
            Err(error) => {
                if peer.close_reason().is_none() {
                    let spent = Unpaired::of(&error) == Some(Unpaired::Spent);
                    self.access.log.because(&peer, REFUSED);
                    peer.close(1u32.into(), if spent { wire::SPENT } else { b"" });
                }
                return None;
            }
        };
        queue.send(stream).await.ok()?;
        (peer.alpn() == ALPN).then_some(peer)
    }

    /// Who calls on a direct way and hears nothing of the answer calls again, and that call has to come over the relay. A slow
    /// way is not given up for that: it counts as good as soon as the greeting is done.
    async fn greets(&self, incoming: Incoming) -> Option<Connection> {
        if self.relays.is_empty() {
            return incoming.await.ok();
        }
        let (way, began) = (TransportAddr::from(incoming.remote_addr()), SystemTime::now());
        let (mut greeting, mut missed) = (std::pin::pin!(incoming.into_future()), None);
        let peer = tokio::select! {
            biased;
            peer = &mut greeting => peer,
            () = tokio::time::sleep(HEARD), if !way.is_relay() => {
                // When this computer slept in between, that says nothing of the way.
                if began.elapsed().is_ok_and(|it| it < 6 * HEARD) {
                    missed = Some(self.failed.doubts(&way));
                }
                greeting.await
            }
        };
        let peer = peer.ok()?;
        self.failed.works(&way);
        // It was only far away.
        self.failed.missed().retain(|at| Some(*at) != missed);
        self.failed.came(peer.remote_id());
        self.learns(&peer);
        Some(peer)
    }

    /// The kit opens a way of a line only after a full packet went there and a full one came back. Whatever was noted of it is over
    /// then, also by who opened the line. This does not hold the line.
    fn learns(&self, line: &Connection) {
        if self.relays.is_empty() {
            return;
        }
        let (failed, weak, mut ways) = (self.failed.clone(), line.weak_handle(), line.path_events());
        let all =
            |failed: &Failed, line: &Connection| line.paths().iter().for_each(|it| failed.works(it.remote_addr()));
        all(&failed, line);
        tokio::spawn(async move {
            while let Some(event) = ways.next().await {
                match event {
                    PathEvent::Opened { remote_addr, .. } => failed.works(&remote_addr),
                    // More came than was heard.
                    PathEvent::Lagged { .. } => weak.upgrade().iter().for_each(|line| all(&failed, line)),
                    _ => {}
                }
            }
        });
    }

    /// Who may not come in hears why.
    fn lets_in(&self, peer: &Connection) -> io::Result<Arc<Live>> {
        self.access.attach(peer.clone(), true).inspect_err(|error| {
            if error.kind() == io::ErrorKind::PermissionDenied {
                self.access.log.because(peer, "that computer has no access here");
                peer.close(wire::NO_ENTRY.into(), b"");
            }
        })
    }

    // Every later stream gets its own grant check. Never accept a new pairing here.
    async fn more(&self, peer: Connection, queue: mpsc::Sender<Checked>) {
        while let Ok((to, mut from)) = peer.accept_bi().await {
            if !matches!(timeout(Duration::from_secs(10), from.read_u8()).await, Ok(Ok(OPEN))) {
                self.access.log.because(&peer, REFUSED);
                peer.close(1u32.into(), b"");
                return;
            }
            let Ok(live) = self.lets_in(&peer) else { return };
            if queue.send(self.checked(live, from, to)).await.is_err() {
                return;
            }
        }
    }

    /// Nothing for who did not say in time what they want.
    async fn accept(&self, peer: Connection) -> Option<io::Result<Checked>> {
        let asks = async {
            let (to, mut from) = peer.accept_bi().await.map_err(gone)?;
            let request = from.read_u8().await?;
            let mut id = [0u8; 16];
            if matches!(request, PAIR | CONTINUE) {
                from.read_exact(&mut id).await.map_err(gone)?;
            }
            Ok((to, from, request, id))
        };
        Some(match timeout(ASKS, asks).await.ok()? {
            Ok((to, from, request, id)) => self.answer(peer, to, from, request, id).await,
            Err(error) => Err(error),
        })
    }

    async fn answer(
        &self,
        peer: Connection,
        mut to: SendStream,
        mut from: RecvStream,
        request: u8,
        id: [u8; 16],
    ) -> io::Result<Checked> {
        match request {
            wire::AWAKE => {
                let id = peer.remote_id();
                if self.devices()?.iter().any(|p| p.id == id && p.outgoing) {
                    self.access.stand(id).here();
                    let _ = self.awake.send(id);
                    self.access.wake_readers(id).await?;
                }
                return Err(refused(()));
            }
            // Whoever took this computer away has no use for a way back, and gets none.
            wire::REMOVED => {
                let id = peer.remote_id();
                if self.is_own(id)? {
                    self.access.change(Change::Remove(id)).await?;
                }
                return Err(refused(()));
            }
            OPEN | RESUME => {}
            PAIR | CONTINUE => {
                // Who names no open invitation goes here, before anybody waits for them.
                if self.access.needs_proof(peer.remote_id(), id)? || request == PAIR {
                    if request == CONTINUE {
                        to.write_u8(PAIR).await?;
                    }
                    let binding = binding(&peer, self.id(), peer.remote_id(), id)?;
                    let (pending, response) = self.access.challenge(id, &wire::read(&mut from).await?, &binding)?;
                    wire::send(&mut to, &response).await?;
                    pending.verify(&wire::read(&mut from).await?, &binding)?;
                    self.access.change(Change::Allow(peer.remote_id(), id)).await?;
                }
            }
            _ => return Err(refused(())),
        }
        let live = if request == OPEN { self.lets_in(&peer) } else { self.access.attach(peer.clone(), true) }?;
        if request != OPEN {
            to.write_u8(READY).await?;
            if from.read_u8().await? != OPEN {
                return Err(refused(()));
            }
        }
        Ok(self.checked(live, from, to))
    }
}

#[derive(Clone)]
pub struct Road {
    device: Device,
    host: EndpointId,
    first: Arc<Mutex<Option<Checked>>>,
}

impl nova_link::Road for Road {
    fn last_read(&self) -> Option<std::time::Instant> {
        self.device.access.last_read(self.host).map(tokio::time::Instant::into_std)
    }

    fn welcome_in(&self) -> Duration {
        crate::dial::WELCOME
    }

    fn patience(&self) -> Duration {
        crate::dial::PATIENCE
    }

    fn gone(&self) -> Later<'_, ()> {
        Box::pin(async {
            let (device, stand) = (&self.device, self.device.access.stand(self.host));
            stand.gone(|| device.access.heard(self.host), || device.is_up(), || device.works()).await;
        })
    }

    fn calls(&self) -> Later<'_, ()> {
        let mut awake = self.device.awake.subscribe();
        Box::pin(async move {
            loop {
                match awake.recv().await {
                    Ok(id) if id != self.host => {}
                    Err(broadcast::error::RecvError::Closed) => std::future::pending().await,
                    _ => return,
                }
            }
        })
    }

    fn dial(&self) -> Later<'_, io::Result<Box<dyn Stream>>> {
        Box::pin(async move {
            if let Some(stream) = self.first.lock().map_err(gone)?.take() {
                stream.live.check()?;
                return Ok(Box::new(stream) as Box<dyn Stream>);
            }
            if !self.device.devices()?.iter().any(|p| p.id == self.host && p.outgoing) {
                return Err(io::ErrorKind::PermissionDenied.into());
            }
            let peer = match self.device.access.reuse(self.host)? {
                Some(peer) => peer,
                None => self.device.reopen(self.host).await?,
            };
            // It can be cut on the way, from here or from there.
            let live = self.device.access.attach(peer.clone(), false)?;
            let (mut to, from) = peer.open_bi().await.map_err(|error| live.why(gone(error)))?;
            to.write_u8(OPEN).await.map_err(|error| live.why(error))?;
            Ok(Box::new(self.device.checked(live, from, to)) as Box<dyn Stream>)
        })
    }
}

pub struct Door {
    task: JoinHandle<()>,
    ready: mpsc::Receiver<Checked>,
}

impl Drop for Door {
    fn drop(&mut self) {
        self.task.abort();
    }
}

impl nova_link::Door for Door {
    fn next(&mut self) -> Later<'_, io::Result<Box<dyn Stream>>> {
        Box::pin(async {
            loop {
                let granted = self.admit().await?;
                if granted.thread.is_none() {
                    return Ok(granted.stream);
                }
            }
        })
    }

    fn admit(&mut self) -> Later<'_, io::Result<nova_link::Accepted>> {
        Box::pin(async {
            while let Some(stream) = self.ready.recv().await {
                let live = stream.live.clone();
                if live.check().is_ok() {
                    return Ok(nova_link::Accepted {
                        stream: Box::new(stream),
                        thread: live.thread,
                        who: Some(live.peer.remote_id().to_string()),
                        active: Box::new(move || live.check().is_ok()),
                    });
                }
            }
            Err(gone(()))
        })
    }
}

/// A close alone can still leave data buffered at this end.
struct Checked {
    progress: Option<Progress>,
    live: Arc<Live>,
    from: RecvStream,
    to: SendStream,
}

impl AsyncRead for Checked {
    fn poll_read(mut self: Pin<&mut Self>, cx: &mut Context<'_>, buf: &mut ReadBuf<'_>) -> Poll<io::Result<()>> {
        self.live.check()?;
        let before = buf.filled().len();
        let result = AsyncRead::poll_read(Pin::new(&mut self.from), cx, buf);
        if buf.filled().len() > before
            && let Some(watch) = &self.live.watch
        {
            watch.read();
        }
        if result.is_ready() && self.live.peer.side() == Side::Client && self.live.peer.alpn() == ALPN {
            self.live.answered.store(buf.filled().len() > before, Ordering::Release);
        }
        result.map_err(|error| self.live.why(error))
    }
}

impl Checked {
    /// One that is forbidden never ends as if all had been said: the kit would do that by itself.
    fn cuts(&mut self) -> io::Result<()> {
        self.live.check().inspect_err(|_| {
            let _ = (self.to.reset(wire::NO_ENTRY.into()), self.from.stop(wire::NO_ENTRY.into()));
        })
    }
}

// Keep a working connection for a quick reopen. Live grants already have a hard bound.
impl Drop for Checked {
    fn drop(&mut self) {
        let _ = self.cuts();
        if self.live.answered.load(Ordering::Acquire)
            && self.live.peer.close_reason().is_none()
            && let Ok(runtime) = tokio::runtime::Handle::try_current()
        {
            let live = self.live.clone();
            runtime.spawn(async move {
                let _ = timeout(Duration::from_secs(5), live.reused.notified()).await;
            });
        }
    }
}

impl AsyncWrite for Checked {
    fn poll_write(mut self: Pin<&mut Self>, cx: &mut Context<'_>, buf: &[u8]) -> Poll<io::Result<usize>> {
        self.live.check()?;
        let result = AsyncWrite::poll_write(Pin::new(&mut self.to), cx, buf);
        if let Some(progress) = &self.progress
            && matches!(result,Poll::Ready(Ok(n)) if n!=0)
        {
            progress.written.notify_one();
        }
        result.map_err(|error| self.live.why(error))
    }
    fn poll_flush(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<io::Result<()>> {
        self.live.check()?;
        AsyncWrite::poll_flush(Pin::new(&mut self.to), cx)
    }
    fn poll_shutdown(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<io::Result<()>> {
        self.cuts()?;
        AsyncWrite::poll_shutdown(Pin::new(&mut self.to), cx)
    }
}

// QUIC probes may still pass while everything large enough to carry a word is lost.
// Check only after writes, only on a direct path. No extra traffic or timer at rest.
struct Progress {
    written: Arc<tokio::sync::Notify>,
    worker: JoinHandle<()>,
}
impl Drop for Progress {
    fn drop(&mut self) {
        self.worker.abort();
    }
}
impl Progress {
    fn new(peer: Connection, failed: Arc<Failed>, log: Arc<Log>) -> Self {
        let written = Arc::new(tokio::sync::Notify::new());
        let signal = written.clone();
        let worker = tokio::spawn(async move {
            let looks = || {
                let ways = peer.paths();
                let way = ways.iter().find(|it| it.is_selected() && !it.is_relay());
                (peer.stats(), way.map(|it| (it.remote_addr().clone(), it.stats())))
            };
            loop {
                signal.notified().await;
                let mut last = looks();
                loop {
                    tokio::time::sleep(Duration::from_secs(2)).await;
                    let now = looks();
                    let frames = now.0.frame_tx.stream.saturating_sub(last.0.frame_tx.stream);
                    if frames == 0 {
                        break;
                    }
                    let silent = now.0.frame_rx.stream == last.0.frame_rx.stream;
                    let lost = match (&last.1, &now.1) {
                        (Some((before, then)), Some((way, now))) if before == way && silent => lost(then, now),
                        _ => 0,
                    };
                    match &now.1 {
                        Some((way, _)) if frames >= 3 && lost >= 3 => {
                            failed.mark(way, peer.remote_id());
                            log.ends(&peer, "large packets got lost on the direct way");
                            return;
                        }
                        // Far away too few packets go in two seconds to tell. They count together with the next ones.
                        Some(_) if lost > 0 => {}
                        _ => last = now,
                    }
                }
            }
        });
        Self { written, worker }
    }
}

/// How many packets with words got lost on one way, when they were at least half of all that was sent there. To find out how large
/// they may be there the kit also tries some of 1,200 to 1,452 bytes. What it loses of those are no words: that way takes smaller
/// ones only, as with a VPN, and all words arrive.
fn lost(then: &PathStats, now: &PathStats) -> u64 {
    let since = |it: fn(&PathStats) -> u64| it(now).saturating_sub(it(then));
    let tries = since(|it| it.lost_plpmtud_probes);
    let words = since(|it| it.lost_packets).saturating_sub(tries);
    let missing = since(|it| it.lost_bytes).saturating_sub(1452 * tries);
    let arrived = since(|it| it.sent_bytes).saturating_sub(since(|it| it.lost_bytes));
    let arrived = arrived.saturating_sub(1200 * since(|it| it.sent_plpmtud_probes).saturating_sub(tries));
    if missing >= arrived { words } else { 0 }
}

/// A direct way on which calls are left to the relay for now, or to another way. A call can still reach us first there, and answered
/// there it would hang.
struct Bad {
    way: TransportAddr,
    /// Whose it is. Who did not finish its greeting did not say.
    who: Option<EndpointId>,
    /// When it counts again by itself, and how long that is this time. Where an answer got lost it has to work first.
    ends: Option<(Instant, Duration)>,
    /// Nobody missed anything there. Somebody did elsewhere, and may come here next.
    guess: bool,
    /// The first and the last packet of a call there that is left to others.
    since: Option<(Instant, Instant)>,
}

#[derive(Default)]
struct Failed {
    ways: Mutex<VecDeque<Bad>>,
    /// When answers got lost a moment ago, or greetings were not done in time.
    missed: Mutex<Vec<Instant>>,
}

impl Failed {
    fn ways(&self) -> MutexGuard<'_, VecDeque<Bad>> {
        self.ways.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Who missed an answer has called again by then.
    fn missed(&self) -> MutexGuard<'_, Vec<Instant>> {
        let mut all = self.missed.lock().unwrap_or_else(|e| e.into_inner());
        all.retain(|at| at.elapsed() < dial::SPARE + BRINGS);
        all
    }

    /// An answer got lost there.
    fn mark(&self, way: &TransportAddr, who: EndpointId) {
        self.missed().push(Instant::now());
        self.adds(Bad { way: way.clone(), who: Some(who), ends: None, guess: false, since: None });
    }

    /// A greeting there was not done in time. Whoever called can have left in that moment. So the way counts again by itself.
    fn doubts(&self, way: &TransportAddr) -> Instant {
        let now = Instant::now();
        self.missed().push(now);
        self.for_a_while(way, false);
        now
    }

    /// Each time a little later.
    fn for_a_while(&self, way: &TransportAddr, guess: bool) {
        const LONGEST: Duration = Duration::from_secs(300);
        let before = self.ways().iter().find(|it| it.way == *way).map(|it| it.ends);
        let lasts = match before {
            Some(None) => return,
            Some(Some((end, lasted))) if end.elapsed() < LONGEST => (2 * lasted).min(LONGEST),
            _ => Duration::from_secs(20),
        };
        let ends = Some((Instant::now() + lasts, lasts));
        self.adds(Bad { way: way.clone(), who: None, ends, guess, since: None });
    }

    fn adds(&self, bad: Bad) {
        let mut ways = self.ways();
        ways.retain(|it| it.way != bad.way);
        if ways.len() >= 64 {
            // What got lost says more than a greeting that was not done.
            match ways.iter().position(|it| it.ends.is_some()) {
                Some(at) => drop(ways.remove(at)),
                None if bad.ends.is_some() => return,
                None => drop(ways.pop_front()),
            }
        }
        ways.push_back(bad);
    }

    fn works(&self, way: &TransportAddr) {
        self.ways().retain(|it| it.way != *way);
    }

    /// That one is here now, by whichever way. What is left of that call on its other ways comes to nobody, and its next call there
    /// is another one.
    fn came(&self, who: EndpointId) {
        self.ways().iter_mut().filter(|it| it.who == Some(who)).for_each(|it| it.since = None);
    }

    /// The same call comes over the relay as well, or on another way, a moment later. Who still calls here after that has only this
    /// way, and is let in. `relay` is whether the usual line to it is there, and `stands` whether a line goes this way already.
    fn leaves(&self, way: &TransportAddr, relay: bool, stands: impl FnOnce() -> bool) -> bool {
        let is_bad = |it: &Bad| it.way == *way && it.ends.is_none_or(|(end, _)| Instant::now() < end);
        // Who just missed our answer calls again, and that call can come first on another of their addresses.
        let missed = relay && !way.is_relay() && !self.missed().is_empty();
        if missed && !self.ways().iter().any(is_bad) && !stands() {
            self.for_a_while(way, true);
        }
        let (mut ways, now) = (self.ways(), Instant::now());
        let Some(bad) = ways.iter_mut().find(|it| is_bad(it)) else { return false };
        let first = bad.since.filter(|(_, last)| now - *last < ANOTHER).map_or(now, |(first, _)| first);
        let leaves = now - first < if relay && !bad.guess { BRINGS } else { AGAIN };
        // They can have begun more than one in the same moment. Where an answer got lost one of them is enough.
        bad.since = (leaves || bad.guess).then_some((first, now));
        leaves
    }
}

#[cfg(test)]
#[path = "versions_test.rs"]
mod versions;
