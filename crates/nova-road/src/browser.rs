//! One browser profile serves one host. The tab never listens for incoming windows.
use crate::{
    dial,
    exchange::refused,
    stands::Stand,
    wire::{self, OPEN, gone},
};
use iroh::{
    Endpoint, EndpointId, RelayMap, RelayMode, SecretKey,
    endpoint::{Builder, Connection, RecvStream, SendStream, WeakConnectionHandle, presets},
};
#[cfg(target_arch = "wasm32")]
use n0_future::time::{Instant, sleep};
use serde::{Deserialize, Serialize};
use std::{
    io,
    sync::{Arc, Mutex},
    time::Duration,
};
#[cfg(not(target_arch = "wasm32"))]
use tokio::time::{Instant, sleep};
use tokio::{
    io::{AsyncRead, AsyncWriteExt, ReadBuf},
    sync::Notify,
};
use zeroize::Zeroizing;

#[derive(Serialize, Deserialize)]
struct Profile {
    version: u8,
    key: SecretKey,
    host: EndpointId,
    pending: bool,
}
impl Profile {
    async fn save(&self, store: &impl AsyncFn(&[u8]) -> io::Result<()>) -> io::Result<()> {
        let mut slot = Zeroizing::new([0u8; 128]);
        store(postcard::to_slice(self, &mut *slot).map_err(gone)?).await
    }
}

pub struct Reader(RecvStream, dial::Watch, Connection);

impl AsyncRead for Reader {
    fn poll_read(
        mut self: std::pin::Pin<&mut Self>,
        cx: &mut std::task::Context<'_>,
        buf: &mut ReadBuf<'_>,
    ) -> std::task::Poll<io::Result<()>> {
        let before = buf.filled().len();
        let result = AsyncRead::poll_read(std::pin::Pin::new(&mut self.0), cx, buf);
        if buf.filled().len() > before {
            self.1.read();
        }
        result.map_err(|error| wire::why(&self.2, error))
    }
}

type Streams = (Reader, SendStream);

#[derive(Default)]
struct End {
    /// Nothing: the next dial makes one.
    endpoint: Option<Endpoint>,
    /// When it was made in the place of another, until it has reached the computer.
    anew: Option<Instant>,
}

#[derive(Clone)]
pub struct Browser {
    end: Arc<tokio::sync::Mutex<End>>,
    /// The endpoint is let go. All dials drop theirs.
    over: Arc<Notify>,
    key: SecretKey,
    mode: RelayMode,
    relays: RelayMap,
    host: EndpointId,
    first: Arc<Mutex<Option<Streams>>>,
    broke: Arc<dial::Broke>,
    /// The line that is in use, or was.
    line: Arc<Mutex<Option<WeakConnectionHandle>>>,
    stand: Arc<Stand>,
}

async fn bind(builder: Builder, key: &SecretKey, relays: &RelayMode) -> io::Result<Endpoint> {
    let builder = builder.secret_key(key.clone()).relay_mode(relays.clone()).transport_config(dial::limits().build());
    builder.bind().await.map_err(gone)
}

fn watch(peer: &Connection, broke: &Arc<dial::Broke>) -> dial::Watch {
    let broke = broke.clone();
    dial::watch(peer, move |_| broke.now())
}

/// Whether the line is what failed, and not what was asked for. The page tries that again by itself.
pub(crate) fn is_cut(why: &io::Error) -> bool {
    use io::ErrorKind::*;
    matches!(why.kind(), TimedOut | ConnectionReset | ConnectionAborted | NotConnected | BrokenPipe | UnexpectedEof)
}

impl Browser {
    /// Open a single writer over the browser's protected store. A failed read is never a fresh profile.
    pub async fn open(
        builder: Builder,
        relays: RelayMode,
        saved: Option<&[u8]>,
        input: Option<(&str, &str)>,
        store: impl AsyncFn(&[u8]) -> io::Result<()>,
    ) -> io::Result<Self> {
        let request = match input {
            Some((link, digits)) => Some((dial::parse(link, digits)?, digits)),
            None => None,
        };
        let mut profile = if let Some(bytes) = saved {
            let (old, rest) = postcard::take_from_bytes::<Profile>(bytes).map_err(refused)?;
            if old.version != 1
                || !rest.is_empty()
                || old.key.public() == old.host
                || request.is_some_and(|((host, _), _)| !old.pending || old.host != host)
            {
                return Err(refused(()));
            }
            old
        } else {
            let ((host, _), _) = request.ok_or_else(|| refused(()))?;
            Profile { version: 1, key: SecretKey::generate(), host, pending: true }
        };
        let host = profile.host;
        let map = relays.relay_map();
        let endpoint = bind(builder, &profile.key, &relays).await?;
        let (broke, stand) = (Arc::new(dial::Broke::default()), Arc::new(Stand::default()));
        let mut line = None;
        let first = if profile.pending {
            let offer = request.map(|((_, id), digits)| (id, digits));
            let (now, store) = (&profile, &store);
            let prepare = |again| async move { if again { Ok(()) } else { now.save(store).await } };
            let (peer, to, from) = dial::enter(&endpoint, &map, host, offer, prepare).await?;
            profile.pending = false;
            profile.save(store).await?;
            line = Some(peer.weak_handle());
            stand.listens(&peer);
            Some((Reader(from, watch(&peer, &broke), peer), to))
        } else {
            None
        };
        Ok(Self {
            end: Arc::new(tokio::sync::Mutex::new(End { endpoint: Some(endpoint), anew: None })),
            over: Arc::default(),
            key: profile.key,
            mode: relays,
            relays: map,
            host,
            first: Arc::new(Mutex::new(first)),
            broke,
            line: Arc::new(Mutex::new(line)),
            stand,
        })
    }

    #[cfg(target_arch = "wasm32")]
    async fn works(&self) -> bool {
        for relay in self.relays.urls::<Vec<_>>() {
            if dial::answers(&relay).await {
                return true;
            }
        }
        false
    }

    /// Ends once it is certain that the computer is away. While the phone itself has no net nobody knows that.
    #[cfg(target_arch = "wasm32")]
    pub async fn gone(&self) {
        let line = || self.line.lock().ok().and_then(|it| it.as_ref()?.upgrade());
        let heard = || line().map_or(0, |it| it.stats().udp_rx.bytes);
        let up = || self.end.try_lock().is_ok_and(|it| it.endpoint.as_ref().is_some_and(dial::seems));
        self.stand.gone(heard, up, || self.works()).await
    }

    async fn endpoint(&self) -> io::Result<Endpoint> {
        let mut end = self.end.lock().await;
        if end.endpoint.is_none() {
            end.endpoint = Some(bind(Endpoint::builder(presets::Minimal), &self.key, &self.mode).await?);
        }
        end.endpoint.clone().ok_or_else(|| gone(()))
    }

    /// Somebody looks. While the relay is gone nothing comes over the line, though it takes seconds until it is known to be
    /// dead. It ends now, and the next dial asks the relay at once.
    #[cfg(target_arch = "wasm32")]
    pub(crate) fn looks(&self) {
        if self.end.try_lock().is_ok_and(|it| it.endpoint.as_ref().is_some_and(|it| !dial::seems(it)))
            && let Some(peer) = self.line.lock().ok().and_then(|it| it.as_ref()?.upgrade())
        {
            peer.close(0u32.into(), b"");
        }
    }

    /// Until this endpoint is let go. The kit asks a relay that was gone less and less often, up to 26 seconds apart, and
    /// nothing from outside ends that wait. A new one with the same key asks at once. Nobody calls a browser, so nothing else
    /// goes with the old one. It has to be gone before the next is made: the relay sends only to the line that came last.
    async fn renew(&self, now: &Endpoint) {
        loop {
            if !dial::seems(now) || self.broke.lately() {
                for relay in self.relays.urls::<Vec<_>>() {
                    if dial::answers(&relay).await && self.lets_go().await {
                        return;
                    }
                }
            }
            sleep(dial::SPARE).await;
        }
    }

    async fn lets_go(&self) -> bool {
        let mut end = self.end.lock().await;
        // On a slow relay it gets its time.
        if end.anew.is_some_and(|at| at.elapsed() < Duration::from_secs(10)) {
            return false;
        }
        *end = End { endpoint: None, anew: Some(Instant::now()) };
        self.broke.over();
        self.over.notify_waiters();
        true
    }

    pub async fn streams(&self) -> io::Result<Streams> {
        if let Some(streams) = self.first.lock().map_err(gone)?.take() {
            return Ok(streams);
        }
        let peer = loop {
            let over = self.over.notified();
            let endpoint = self.endpoint().await?;
            tokio::select! {
                biased;
                () = over => {}
                () = self.renew(&endpoint) => {}
                ready = dial::redial(&endpoint, &self.relays, self.host) => break ready?,
            }
        };
        *self.line.lock().map_err(gone)? = Some(peer.weak_handle());
        // It worked, so the next break begins from the start.
        self.end.lock().await.anew = None;
        let (mut to, from) = peer.open_bi().await.map_err(gone)?;
        to.write_u8(OPEN).await?;
        self.stand.here();
        self.stand.listens(&peer);
        Ok((Reader(from, watch(&peer, &self.broke), peer), to))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Identity, control::Temporary};
    use iroh::{Endpoint, EndpointAddr, address_lookup::memory::MemoryLookup, endpoint::presets};
    use nova_link::Door as _;
    use std::{cell::RefCell, sync::Arc, time::Duration};
    use tokio::{io::AsyncReadExt, time::timeout};
    use zeroize::Zeroizing;

    #[tokio::test]
    async fn the_tab_cannot_gain_access_from_an_unfinished_write_alone() {
        let book = MemoryLookup::new();
        let route = || {
            Endpoint::builder(presets::Minimal)
                .clear_ip_transports()
                .bind_addr("127.0.0.1:0")
                .expect("private socket")
                .address_lookup(book.clone())
        };
        let host = Identity::open(Arc::new(Temporary::default()))
            .expect("test key")
            .bind(route(), RelayMode::Disabled)
            .await
            .expect("test host");
        let mut door = host.door();
        book.set_endpoint_info(EndpointAddr::new(host.id()).with_ip_addr(host.sockets()[0]));
        let offer = host.invite().await.expect("temporary offer");
        let input = Some((offer.link(), offer.digits()));
        let saved = RefCell::new(None::<Zeroizing<Vec<u8>>>);
        let blocked = async |_: &[u8]| -> io::Result<()> { Err(io::ErrorKind::PermissionDenied.into()) };
        assert!(Browser::open(route(), RelayMode::Disabled, None, None, blocked).await.is_err());
        assert!(Browser::open(route(), RelayMode::Disabled, Some(b"unknown"), input, blocked).await.is_err());
        assert!(Browser::open(route(), RelayMode::Disabled, None, input, blocked).await.is_err());
        assert!(host.devices().expect("list").is_empty());
        let once = async |bytes: &[u8]| -> io::Result<()> {
            if saved.borrow().is_some() {
                return Err(io::ErrorKind::PermissionDenied.into());
            }
            saved.replace(Some(Zeroizing::new(bytes.to_vec())));
            Ok(())
        };
        assert!(Browser::open(route(), RelayMode::Disabled, None, input, once).await.is_err());
        let peers = host.devices().expect("list");
        assert_eq!(peers.len(), 1, "the host must have accepted before the last write");
        let id = peers[0].id;
        let pending = saved.take().expect("prepared before sending final proof");
        drop(offer);
        let save = async |bytes: &[u8]| -> io::Result<()> {
            saved.replace(Some(Zeroizing::new(bytes.to_vec())));
            Ok(())
        };
        let reopened =
            Browser::open(route(), RelayMode::Disabled, Some(&pending), None, save).await.expect("existing grant");
        assert!(reopened.key.public() == id);
        let done = saved.take().expect("confirmed");
        for (n, window) in [
            reopened,
            Browser::open(route(), RelayMode::Disabled, Some(&done), None, blocked).await.expect("paired window"),
        ]
        .into_iter()
        .enumerate()
        {
            assert!(window.key.public() == id);
            let (_in, mut out) = window.streams().await.expect("checked stream");
            out.write_all(b"word").await.expect("send");
            timeout(Duration::from_secs(3), async {
                loop {
                    let mut stream = door.next().await.expect("host stream");
                    let mut buf = [0; 4];
                    if stream.read_exact(&mut buf).await.is_ok() {
                        assert_eq!(buf, *b"word", "visit {n}");
                        break;
                    }
                }
            })
            .await
            .expect("host received the word");
            window.endpoint().await.expect("endpoint").close().await;
        }
        host.remove(id).await.expect("remove");
        let denied = Browser::open(route(), RelayMode::Disabled, Some(&done), None, blocked)
            .await
            .expect("the phone still has its saved pairing");
        let (mut reader, _writer) = denied.streams().await.expect("an open route");
        let error = timeout(Duration::from_secs(2), reader.read_u8())
            .await
            .expect("the host answered")
            .expect_err("no data after removal");
        assert_eq!(
            nova_link::Refusal::notice(&error),
            Some(nova_model::Down::Bye {
                words: "The other computer refused the connection. Ask for a new code.".into()
            })
        );
        denied.endpoint().await.expect("endpoint").close().await;
        assert!(Browser::open(route(), RelayMode::Disabled, Some(&pending), None, save).await.is_err());
        assert!(saved.borrow().is_none() && host.devices().expect("list").is_empty());
        host.close().await;
    }

    /// The phone reads its old line only after the new one stands.
    #[tokio::test]
    async fn a_goodbye_on_the_line_before_says_nothing_of_the_one_that_works() {
        let book = MemoryLookup::new();
        let route = || {
            Endpoint::builder(presets::Minimal)
                .clear_ip_transports()
                .bind_addr("127.0.0.1:0")
                .expect("private socket")
                .address_lookup(book.clone())
        };
        let host = Identity::open(Arc::new(Temporary::default()))
            .expect("test key")
            .bind(route(), RelayMode::Disabled)
            .await
            .expect("test host");
        let _door = host.door();
        book.set_endpoint_info(EndpointAddr::new(host.id()).with_ip_addr(host.sockets()[0]));
        let offer = host.invite().await.expect("temporary offer");
        let input = Some((offer.link(), offer.digits()));
        let phone =
            Browser::open(route(), RelayMode::Disabled, None, input, async |_: &[u8]| Ok(())).await.expect("in");
        let is_away = async || {
            let away = phone.stand.gone(|| 0, || false, || std::future::ready(false));
            timeout(Duration::from_millis(100), away).await.is_ok()
        };
        let (mut old, _to) = phone.streams().await.expect("a line");
        assert!(!is_away().await);
        host.leaves();
        timeout(Duration::from_secs(20), old.2.closed()).await.expect("it goes");
        assert!(is_away().await, "it said so");
        host.back().await;
        let _new = timeout(Duration::from_secs(20), phone.streams()).await.expect("in time").expect("a new line");
        assert!(!is_away().await, "it answers");
        assert!(old.read_u8().await.is_err());
        assert!(!is_away().await, "that was said on the line before");
        phone.endpoint().await.expect("endpoint").close().await;
        host.close().await;
    }

    /// A phone tries a cut line again by itself, and what is wrong with the code or with its own store is not that.
    #[tokio::test]
    async fn only_a_cut_line_is_one_to_try_again() {
        let book = MemoryLookup::new();
        let route = || {
            Endpoint::builder(presets::Minimal)
                .clear_ip_transports()
                .bind_addr("127.0.0.1:0")
                .expect("private socket")
                .address_lookup(book.clone())
        };
        let host = Identity::open(Arc::new(Temporary::default()))
            .expect("test key")
            .bind(route(), RelayMode::Disabled)
            .await
            .expect("test host");
        let _door = host.door();
        book.set_endpoint_info(EndpointAddr::new(host.id()).with_ip_addr(host.sockets()[0]));
        let offer = host.invite().await.expect("temporary offer");
        let why = async |digits: &str, store: &dyn Fn() -> io::Result<()>| {
            let input = Some((offer.link(), digits));
            Browser::open(route(), RelayMode::Disabled, None, input, async |_: &[u8]| store())
                .await
                .err()
                .expect("no road")
        };
        let full = why(offer.digits(), &|| Err(io::Error::other("no room"))).await;
        assert!(!is_cut(&full), "its own store: {full:?}");
        let wrong = if offer.digits() == "123456" { "654321" } else { "123456" };
        let refused = why(wrong, &|| Ok(())).await;
        assert!(!is_cut(&refused), "digits of another: {refused:?}");
        for kind in [io::ErrorKind::TimedOut, io::ErrorKind::ConnectionReset, io::ErrorKind::ConnectionAborted] {
            assert!(is_cut(&kind.into()), "{kind}");
        }
        host.close().await;
    }
}
