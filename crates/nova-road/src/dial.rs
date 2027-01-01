//! Both kinds of window use the same offer, connection and retry rules.
use crate::{
    exchange::{Handle, Unpaired, refused},
    wire::{self, ALPN, gone},
};
use iroh::{
    Endpoint, EndpointAddr, EndpointId, RelayMap, RelayUrl,
    endpoint::{
        ConnectError, ConnectOptions, ConnectingError, Connection, ConnectionError, QuicTransportConfig,
        QuicTransportConfigBuilder, RecvStream, SendStream,
    },
};
#[cfg(not(target_arch = "wasm32"))]
use n0_future::StreamExt as _;
#[cfg(target_arch = "wasm32")]
use n0_future::time::{Instant, sleep, timeout};
use std::{
    io,
    sync::{Arc, Mutex},
    time::Duration,
};
#[cfg(not(target_arch = "wasm32"))]
use tokio::{
    io::AsyncReadExt as _,
    time::{Instant, sleep, timeout},
};

// A slow relay can take more than ten seconds to return the first frame.
pub(crate) const WELCOME: Duration = Duration::from_secs(30);
/// A line that is back so soon was never away for the person who looks.
pub(crate) const PATIENCE: Duration = Duration::from_secs(2);
/// So long a line has at least to answer when it is asked whether it is still good. It can have become slower in just that
/// moment, or its first packets get lost in a new network.
const ANSWERS: Duration = Duration::from_millis(500);
/// After so long a dial gets a second one beside it.
pub(crate) const SPARE: Duration = Duration::from_secs(3);
pub(crate) const JOIN_LIMIT: Duration = Duration::from_secs(180);
pub(crate) const PREFIX: &str = "nova://join/#";

pub(crate) fn six(digits: &str) -> io::Result<()> {
    let six = digits.len() == 6 && digits.bytes().all(|b| b.is_ascii_digit());
    if six { Ok(()) } else { Err(refused(())) }
}

pub(crate) fn parse(link: &str, digits: &str) -> io::Result<(EndpointId, Handle)> {
    let (host, id) = link.strip_prefix(PREFIX).and_then(|v| v.split_once('.')).ok_or_else(|| refused(()))?;
    six(digits)?;
    if host.len() != 64 || id.len() != 32 || !id.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Err(refused(()));
    }
    Ok((host.parse().map_err(refused)?, u128::from_str_radix(id, 16).map_err(refused)?.to_be_bytes()))
}

pub fn limits() -> QuicTransportConfigBuilder {
    // Without `ack_frequency_config`: with it the line fails once the other end has given up its last path (noq#807).
    QuicTransportConfig::builder()
        .max_concurrent_bidi_streams(8u32.into())
        .max_concurrent_uni_streams(0u32.into())
        // An empty datagram asks QUIC for an acknowledgement without opening another stream.
        .datagram_receive_buffer_size(Some(64))
        .receive_window((1u32 << 20).into())
        // A megabyte in flight can bury the next reply on an uplink that takes seconds to drain.
        .send_window(64 << 10)
}

// Only new bytes read by a window count here. Retransmissions to the old
// address can keep the QUIC packet counters moving after the host moves.
#[derive(Clone)]
pub(crate) struct Watch {
    last: Arc<Mutex<Instant>>,
    wake: Arc<tokio::sync::Notify>,
}

impl Watch {
    #[cfg(not(target_arch = "wasm32"))]
    pub(crate) fn last_read(&self) -> Option<Instant> {
        self.last.lock().ok().map(|last| *last)
    }

    #[cfg(not(target_arch = "wasm32"))]
    pub fn wake(&self) {
        self.wake.notify_one();
    }

    pub fn read(&self) {
        if let Ok(mut last) = self.last.lock() {
            *last = Instant::now();
        }
    }
}

pub(crate) fn watch(peer: &Connection, stale: impl FnOnce(&Connection) + Send + 'static) -> Watch {
    let reader = Watch { last: Arc::new(Mutex::new(Instant::now())), wake: Arc::default() };
    if peer.max_datagram_size().is_none() {
        return reader; // Earlier hosts do not accept datagrams.
    }
    let weak = peer.weak_handle();
    let reads = Arc::downgrade(&reader.last);
    let signal = reader.wake.clone();
    let watch = async move {
        let deadline = Duration::from_millis(4500);
        let active = Duration::from_secs(1);
        let mut next = Instant::now() + active;
        let mut confirmed = None;
        let mut pending = None;
        loop {
            let wake = match pending {
                Some((until, retry, _, _)) => next.min(until).min(retry),
                None => next,
            };
            let awake = tokio::select! {
                () = sleep(wake.saturating_duration_since(Instant::now())) => false,
                () = signal.notified() => true,
            };
            let Some(read) = reads.upgrade() else { return };
            let Ok(last) = read.lock().map(|last| *last) else { return };
            let Some(peer) = weak.upgrade() else { return };
            if peer.close_reason().is_some() {
                return;
            }
            let now = Instant::now();
            let path = peer.paths().iter().find(|p| p.is_selected()).map(|p| (p.id(), p.rtt()));
            let selected = path.map(|(id, _)| id);
            let rtt = path.map_or(Duration::from_secs(1), |(_, rtt)| rtt);
            let stats = peer.stats();
            let acks = stats.frame_rx.acks + stats.frame_rx.path_acks;
            // A paired host just called us. It may have restarted, or only changed networks.
            // Give the old line a chance to answer without extending an earlier deadline.
            if awake {
                let until = now + (2 * rtt).max(ANSWERS);
                let until = pending.map_or(until, |(end, _, _, _)| until.min(end));
                pending = Some((until, now, confirmed.or(selected), acks));
            }
            if let Some((until, retry, route, before)) = pending {
                // Incoming words alone do not prove that a press can get back on this path.
                if selected == route && acks != before {
                    confirmed = route;
                    pending = None;
                } else if now >= until {
                    stale(&peer);
                    peer.close(0u32.into(), b"");
                    return;
                } else if now >= retry {
                    // Unreliable datagrams can be lost several times in a row while the path still works.
                    if peer.send_datagram(Default::default()).is_err() {
                        return;
                    }
                    let step = (rtt / 3).clamp(Duration::from_millis(25), Duration::from_millis(500));
                    pending = Some((until, now + step, route, before));
                }
            }
            if now < next {
                continue;
            }
            // Under heavy loss, a congested peer only sends ACKs on backed-off PTO probes.
            let factor = if stats.lost_packets.saturating_mul(10) > stats.sent_packets { 20 } else { 8 };
            let wait = (factor * rtt).max(Duration::from_millis(500));
            let quiet = deadline - Duration::from_millis(500);
            let interval = if last.elapsed() < 3 * deadline { active } else { quiet };
            if pending.is_none() {
                // The clock keeps ticking even if one datagram is lost. Never move the first unanswered deadline.
                let retry = (2 * rtt).max(Duration::from_millis(100));
                pending = Some((now + wait.max(deadline - interval), now + retry, confirmed.or(selected), acks));
                if peer.send_datagram(Default::default()).is_err() {
                    return;
                }
            }
            next = now + interval;
        }
    };
    #[cfg(not(target_arch = "wasm32"))]
    tokio::spawn(watch);
    #[cfg(target_arch = "wasm32")]
    wasm_bindgen_futures::spawn_local(watch);
    reader
}

/// Whether the other end still answers on a line that nobody reads on. It is asked once, and nothing goes on at rest.
#[cfg(not(target_arch = "wasm32"))]
pub(crate) async fn answers_on(peer: &Connection) -> bool {
    if peer.max_datagram_size().is_none() {
        return true; // An earlier one cannot be asked.
    }
    let acks = || {
        let rx = peer.stats().frame_rx;
        rx.acks + rx.path_acks
    };
    let rtt = peer.paths().iter().find(|p| p.is_selected()).map_or(Duration::from_secs(1), |p| p.rtt());
    let (before, until) = (acks(), Instant::now() + (2 * rtt).max(ANSWERS));
    while peer.close_reason().is_none() && Instant::now() < until {
        // One of them can be lost on a way that is good.
        if peer.send_datagram(Default::default()).is_err() {
            return true;
        }
        sleep((rtt / 3).clamp(Duration::from_millis(25), Duration::from_millis(500))).await;
        if acks() != before {
            return true;
        }
    }
    false
}

/// Whoever is left behind in the middle of the greeting calls again at once.
pub(crate) async fn call(endpoint: &Endpoint, relays: &RelayMap, host: EndpointId) -> io::Result<Connection> {
    loop {
        match by(endpoint, relays.urls::<Vec<_>>(), host).await {
            Err(error) if error.kind() == LEFT_BEHIND => {}
            other => return other,
        }
    }
}

const LEFT_BEHIND: io::ErrorKind = io::ErrorKind::Interrupted;

/// The kit gives a connection to who calls when their own half of the greeting is done. Whether the other half is, too, only
/// the host's word says, one way there and back later. When the host's usual line comes back in between, the last of the
/// greeting goes there and the kit throws it away: the host then lets go of the connection, and a new one goes the usual way.
async fn greeted(peer: &Connection) -> io::Result<()> {
    while peer.stats().frame_rx.handshake_done == 0 {
        match peer.close_reason() {
            None => sleep(Duration::from_millis(5)).await,
            // A no, and whoever uses the connection hears which.
            Some(ConnectionError::ApplicationClosed(it)) if it.error_code.into_inner() != 0 => return Ok(()),
            Some(ConnectionError::ApplicationClosed(_) | ConnectionError::ConnectionClosed(_)) => {
                return Err(LEFT_BEHIND.into());
            }
            Some(other) => return Err(io::Error::from(other).kind().into()),
        }
    }
    Ok(())
}

/// When a line of ours last went silent. The kit asks its relay every 15 seconds and waits 5, and nothing public makes it ask
/// sooner (`network_change` ends where no address changed). So for that long its word that the relay is there counts for nothing.
#[derive(Default)]
pub(crate) struct Broke(Mutex<Option<Instant>>);

impl Broke {
    pub fn now(&self) {
        if let Ok(mut at) = self.0.lock() {
            *at = Some(Instant::now());
        }
    }

    #[cfg(any(test, target_arch = "wasm32"))]
    pub fn over(&self) {
        if let Ok(mut at) = self.0.lock() {
            *at = None;
        }
    }

    pub fn lately(&self) -> bool {
        self.0.lock().is_ok_and(|at| at.is_some_and(|at| at.elapsed() < Duration::from_secs(20)))
    }
}

/// The page counts its open sockets. The kit calls a new relay connected only after its report on the network, long after
/// the first words came over it.
#[cfg(target_arch = "wasm32")]
pub(crate) fn seems(_: &Endpoint) -> bool {
    use wasm_bindgen::prelude::*;
    #[wasm_bindgen]
    extern "C" {
        #[wasm_bindgen(js_namespace = globalThis, js_name = novaConnected)]
        fn connected() -> bool;
    }
    connected()
}

/// The kit takes its relay for there.
#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn seems(endpoint: &Endpoint) -> bool {
    use iroh::Watcher as _;
    endpoint.home_relay_status().get().iter().any(iroh::endpoint::RelayStatus::is_connected)
}

/// Two dials at once ask by one name. The relay sends only to the line that came last, and a connection that began on the
/// one before it hears nothing more.
#[cfg(not(target_arch = "wasm32"))]
const LASTS: Duration = Duration::from_secs(10);
#[cfg(not(target_arch = "wasm32"))]
static NAME: Mutex<(Option<Instant>, u32)> = Mutex::new((None, 0));

/// The line of the last name is lost as well. The kit waits with it as long as with any other, so the next one has a new name.
#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn lost() {
    NAME.lock().unwrap_or_else(|e| e.into_inner()).0 = None;
}

/// Whether any of them is there.
#[cfg(not(target_arch = "wasm32"))]
pub(crate) async fn any(relays: &RelayMap) -> bool {
    let all = relays.urls::<Vec<_>>();
    !first_and_soon(all.iter().map(async |url| answers(url).await.then_some(()))).await.is_empty()
}

/// The kit asks a relay that was gone less and less often, up to 26 seconds apart, and nothing from outside ends that wait.
/// Under another name it is another relay to the kit, and that one is asked at once. The line under the first name comes by
/// itself later, and the kit leaves the other one after a minute in which nothing was said on it.
///
/// While the kit takes a dead line for a good one it sends there whatever is for somebody it met on it, under any name. Only
/// a word to nobody it knows makes it open the new line, and what comes after goes the new way too.
#[cfg(not(target_arch = "wasm32"))]
pub(crate) async fn anew(endpoint: &Endpoint, relays: &RelayMap, broke: &Broke) -> Vec<RelayUrl> {
    // The kit goes on trying every name it was given for a computer, so where somebody opens and says nothing they must not pile up.
    const NAMES: u32 = 4;
    let was = seems(endpoint);
    if was && !broke.lately() {
        return vec![];
    }
    let name = || {
        let mut last = NAME.lock().unwrap_or_else(|e| e.into_inner());
        match *last {
            (Some(at), name) if at.elapsed() < LASTS => name,
            (_, name) => {
                *last = (Some(Instant::now()), (name + 1) % NAMES);
                last.1
            }
        }
    };
    let all = relays.urls::<Vec<_>>();
    let said = first_and_soon(all.iter().map(async |url| answers(url).await.then_some(url))).await;
    // The line came back by itself meanwhile. Another one would take it away again from who is on it already.
    if !was && seems(endpoint) {
        return vec![];
    }
    let mut there = vec![];
    for url in said {
        let mut url = (**url).clone();
        url.set_query(Some(&format!("again={}", name())));
        there.push(RelayUrl::from(url));
    }
    if was && !there.is_empty() {
        let nobody = half(endpoint, there.clone(), iroh::SecretKey::generate().public());
        let _ = timeout(Duration::from_millis(50), nobody).await;
    }
    there
}

/// What is said by the first one with an answer, and by those who have theirs soon after. All are asked at once: one that is
/// silent holds up nobody.
#[cfg(not(target_arch = "wasm32"))]
async fn first_and_soon<T>(asked: impl Iterator<Item = impl Future<Output = Option<T>>>) -> Vec<T> {
    const SOON: Duration = Duration::from_millis(200);
    let mut asked = asked.collect::<n0_future::FuturesUnordered<_>>();
    let (mut said, mut until) = (vec![], None::<Instant>);
    loop {
        let next = asked.next();
        let next = match until {
            None => next.await,
            Some(at) => timeout(at.saturating_duration_since(Instant::now()), next).await.ok().flatten(),
        };
        match next {
            None => return said,
            Some(None) => {}
            Some(Some(it)) => {
                said.push(it);
                until.get_or_insert_with(|| Instant::now() + SOON);
            }
        }
    }
}

#[cfg(not(target_arch = "wasm32"))]
async fn call_anew(endpoint: &Endpoint, relays: &RelayMap, host: EndpointId, broke: &Broke) -> io::Result<Connection> {
    let there = anew(endpoint, relays, broke).await;
    if there.is_empty() { std::future::pending().await } else { by(endpoint, there, host).await }
}

/// Whether somebody opens the door there and leaves it open. Without this look each try would leave a line behind that goes
/// on trying.
#[cfg(not(target_arch = "wasm32"))]
pub(crate) async fn answers(relay: &RelayUrl) -> bool {
    let (Some(host), Some(port)) = (relay.host_str(), relay.port_or_known_default()) else { return false };
    let host = host.trim_matches(['[', ']']);
    let door = timeout(Duration::from_millis(1500), tokio::net::TcpStream::connect((host, port))).await;
    let Ok(Ok(mut door)) = door else { return false };
    // Who is there waits for the first word.
    timeout(Duration::from_millis(50), door.read_u8()).await.is_err()
}

#[cfg(target_arch = "wasm32")]
pub(crate) async fn answers(relay: &RelayUrl) -> bool {
    use wasm_bindgen::prelude::*;
    #[wasm_bindgen]
    extern "C" {
        #[wasm_bindgen(js_namespace = globalThis, js_name = novaAnswers)]
        async fn asks(relay: &str) -> JsValue;
    }
    // What the browser gives stays on this thread, and a dial may not.
    let (tell, told) = tokio::sync::oneshot::channel();
    let relay = relay.to_string();
    wasm_bindgen_futures::spawn_local(async move { _ = tell.send(asks(&relay).await.is_truthy()) });
    told.await.unwrap_or(false)
}

async fn by(endpoint: &Endpoint, relays: Vec<RelayUrl>, host: EndpointId) -> io::Result<Connection> {
    let peer = half(endpoint, relays, host).await?;
    greeted(&peer).await?;
    Ok(peer)
}

/// As soon as something can be said on it. Whether the other one keeps the connection is not known yet.
pub(crate) async fn half(endpoint: &Endpoint, relays: Vec<RelayUrl>, host: EndpointId) -> io::Result<Connection> {
    let mut addr = EndpointAddr::new(host);
    for url in relays {
        addr = addr.with_relay_url(url);
    }
    let connect = async {
        // An earlier ping from the caller usually reaches the other end before it sends its own.
        let config = limits().default_path_keep_alive_interval(Duration::from_millis(4700)).build();
        let options =
            ConnectOptions::new().with_transport_config(config).with_additional_alpns(vec![wire::SINGLE.to_vec()]);
        let pending = endpoint.connect_with_opts(addr, ALPN, options).await?;
        Ok::<_, ConnectError>(pending.await?)
    };
    connect.await.map_err(|error| match error {
        ConnectError::Connecting { source: ConnectingError::ConnectionError { source, .. }, .. }
        | ConnectError::Connection { source, .. } => io::Error::from(source).kind().into(),
        _ => gone(()),
    })
}

// The first handshake can be waiting several seconds between packets when the host comes back.
// Keep it for slow lines. Only the winner opens a stream or presents a pairing proof.
pub(crate) async fn redial(endpoint: &Endpoint, relays: &RelayMap, host: EndpointId) -> io::Result<Connection> {
    tokio::select! {
        biased;
        ready = call(endpoint, relays, host) => ready,
        Ok(peer) = async {
            sleep(SPARE).await;
            call(endpoint, relays, host).await
        } => Ok(peer),
    }
}

/// Not for a browser: a connection without direct paths hears nothing more once another line of its own comes to the relay.
#[cfg(not(target_arch = "wasm32"))]
pub(crate) async fn reopen(
    endpoint: &Endpoint,
    relays: &RelayMap,
    host: EndpointId,
    broke: &Broke,
) -> io::Result<Connection> {
    let open = async || {
        let peer = half(endpoint, relays.urls(), host).await?;
        // A direct path has no competing relay to steal the last packet of the greeting.
        if !peer.paths().iter().any(|path| path.is_selected() && !path.is_relay()) {
            match greeted(&peer).await {
                Err(error) if error.kind() == LEFT_BEHIND => return call(endpoint, relays, host).await,
                result => result?,
            }
        }
        Ok(peer)
    };
    tokio::select! {
        biased;
        ready = open() => ready,
        Ok(peer) = async {
            // After silence the first handshake can be between its one and three second retries.
            // Stagger the same single spare so its first retry falls inside that gap.
            sleep(if broke.lately() { Duration::from_millis(650) } else { SPARE }).await;
            open().await
        } => Ok(peer),
        Ok(peer) = call_anew(endpoint, relays, host, broke) => Ok(peer),
        Ok(peer) = async {
            sleep(SPARE).await;
            call_anew(endpoint, relays, host, broke).await
        } => Ok(peer),
    }
}

// A lost QUIC handshake used no digits. The join deadline still bounds the whole call.
async fn reach(endpoint: &Endpoint, relays: &RelayMap, host: EndpointId) -> io::Result<Connection> {
    loop {
        match redial(endpoint, relays, host).await {
            Err(error) if matches!(error.kind(), io::ErrorKind::TimedOut | io::ErrorKind::ConnectionReset) => {
                sleep(Duration::from_millis(200)).await;
            }
            other => return other,
        }
    }
}

pub(crate) async fn enter<F: Future<Output = io::Result<()>>>(
    endpoint: &Endpoint,
    relays: &RelayMap,
    host: EndpointId,
    offer: Option<(Handle, &str)>,
    prepare: impl Fn(bool) -> F,
) -> io::Result<(Connection, SendStream, RecvStream)> {
    timeout(JOIN_LIMIT, async {
        let mut prepared = offer.is_none();
        loop {
            let peer = reach(endpoint, relays, host).await?;
            let result = if let Some((id, digits)) = offer {
                let again = prepared;
                let save = async {
                    prepare(again).await?;
                    prepared = true;
                    Ok(())
                };
                wire::join(&peer, endpoint.id(), id, digits, again, save).await
            } else {
                wire::resume(&peer).await
            };
            match result {
                Ok((to, from)) => return Ok((peer, to, from)),
                // Only the host knows whether the final proof arrived.
                // Never retry a refusal or a wrong code.
                Err(error) => {
                    let retry = match peer.close_reason() {
                        Some(ConnectionError::TimedOut | ConnectionError::Reset) => true,
                        Some(ConnectionError::ApplicationClosed(close))
                            if offer.is_some() && close.reason == wire::SPENT =>
                        {
                            return Err(Unpaired::Spent.into());
                        }
                        // It says no, and not why. What is pending stays: the proof may have gone out.
                        Some(ConnectionError::ApplicationClosed(close))
                            if offer.is_some() && close.error_code.into_inner() == 1 =>
                        {
                            return Err(refused(()));
                        }
                        // A slow path can outlast the wait for the proof or for Hello.
                        // Only an ordinary close is retryable. A refusal ends the call.
                        Some(ConnectionError::ApplicationClosed(close)) if close.error_code.into_inner() != 0 => {
                            let said = error.kind() == io::ErrorKind::PermissionDenied;
                            return Err(if said {
                                error
                            } else {
                                io::Error::new(io::ErrorKind::ConnectionRefused, error)
                            });
                        }
                        Some(ConnectionError::ApplicationClosed(_)) => true,
                        _ => false,
                    };
                    if !retry || error.kind() == io::ErrorKind::PermissionDenied {
                        return Err(error);
                    }
                }
            }
        }
    })
    .await
    .map_err(|_| io::ErrorKind::TimedOut)?
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Where that is set, the line fails as soon as the other end has given up its last path, and the whole engine ends with
    /// it: https://github.com/n0-computer/noq/issues/807
    #[test]
    fn nobody_is_asked_to_acknowledge_more_often() {
        let quiet = |it: QuicTransportConfigBuilder| format!("{:?}", it.build()).contains("ack_frequency_config: None");
        assert!(!quiet(limits().ack_frequency_config(Some(Default::default()))), "this look finds nothing");
        assert!(quiet(limits()));
    }

    #[tokio::test(start_paused = true)]
    async fn a_silent_relay_holds_up_nobody() {
        let asks = |all: &'static [(u64, bool)]| {
            first_and_soon(all.iter().map(async |(after, yes)| {
                sleep(Duration::from_millis(*after)).await;
                yes.then_some(*after)
            }))
        };
        let began = Instant::now();
        assert_eq!(asks(&[(1500, true), (100, true), (20, false), (250, true), (400, true)]).await, [100, 250]);
        assert_eq!(began.elapsed(), Duration::from_millis(300));
        // Nobody there: all have to say so first.
        let began = Instant::now();
        assert!(asks(&[(1500, false), (20, false)]).await.is_empty());
        assert_eq!(began.elapsed(), Duration::from_millis(1500));
    }
}
