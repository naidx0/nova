//! WebSocket client transport to a `seq-relay` (feature `ws`; `wss://` with feature `tls`).
//!
//! The socket lives on its own thread with a small current-thread tokio runtime; the session talks to it through
//! bounded channels, so [`Transport`] stays non-blocking: a full outgoing queue is `TransportError::Full`
//! (backpressure), a lost connection is `LinkEvent::Down`, and the thread reconnects with backoff, announcing
//! `LinkEvent::Up` and the peers in the room once the relay accepts the challenge again. Dropping the transport
//! closes the connection.
//!
//! TLS (slice 4): `wss://` runs over rustls with the ring provider, TLS 1.3 only, and certificate verification
//! always on: the relay's certificate must chain to a root this computer trusts (its own certificate store, the same
//! roots the browser uses) or to a root the team gives ([`WsOptions::extra_roots_der`], for a relay with its own CA;
//! with [`WsOptions::system_roots`] off, only that), and name the host in the address. There is no switch to turn
//! verification off. Plain `ws://` is accepted only to this machine (loopback) unless the caller
//! says so explicitly ([`WsOptions::allow_plain_remote`]). TLS hides what travels between a machine and the
//! relay from the network in between; the sealing above this layer ([`crate::seal`], [`connect_sealed`]) hides the
//! contents from the relay itself.
use crate::id::{hex, Identity, KeyId};
use crate::seal::MAX_SEALED_BYTES;
use crate::transport::{LinkEvent, LinkStatus, Received, Route, Transport, TransportError};
use futures_util::{SinkExt, StreamExt};
use seq_relay::proto::{auth_bytes, valid_room, FromRelay, ToRelay, MAX_FRAME};
use sequence_core::sync::Mutex;
use std::net::IpAddr;
use std::sync::atomic::{AtomicU8, Ordering};
use std::sync::{mpsc, Arc};
use std::time::Duration;
use tokio::io::{AsyncRead, AsyncWrite};
use tokio_tungstenite::tungstenite::http::Uri;
use tokio_tungstenite::tungstenite::protocol::WebSocketConfig;
use tokio_tungstenite::tungstenite::Message;
use tokio_tungstenite::WebSocketStream;

/// Bytes a caller may put in front of a sealed frame to route it on the far side (a channel's tag), on top of
/// [`MAX_SEALED_BYTES`]. The relay's [`MAX_FRAME`] leaves room for it.
pub const ROUTE_HEAD: usize = 64;
/// Longest reason [`WsTransport::last_error`] keeps.
pub const MAX_ERROR: usize = 200;

const ONLINE: u8 = 0;
const CONNECTING: u8 = 1;
const OFFLINE: u8 = 2;

#[derive(Debug, Clone)]
pub struct WsOptions {
    /// Frames waiting to go out before `send` says `Full`.
    pub out_queue: usize,
    /// Frames received and not yet taken before new ones are dropped (the sessions resend).
    pub in_queue: usize,
    pub backoff_min: Duration,
    pub backoff_max: Duration,
    pub keepalive: Duration,
    /// Notified when a frame or a link change arrives, so a pump that waits on it reads at once.
    pub wake: Option<crate::transport::Wake>,
    /// `wss://`: trust the roots in this computer's certificate store. On by default; off pins the relay to
    /// [`WsOptions::extra_roots_der`].
    pub system_roots: bool,
    /// `wss://`: more roots, DER encoded (a team's own CA for a self-hosted relay).
    pub extra_roots_der: Vec<Vec<u8>>,
    /// Allow plain `ws://` to a host that is not this machine. Off: a relay elsewhere needs `wss://`.
    pub allow_plain_remote: bool,
}

impl Default for WsOptions {
    fn default() -> WsOptions {
        WsOptions {
            out_queue: 256,
            in_queue: 4096,
            backoff_min: Duration::from_millis(200),
            backoff_max: Duration::from_secs(15),
            keepalive: Duration::from_secs(30),
            wake: None,
            system_roots: true,
            extra_roots_der: vec![],
            allow_plain_remote: false,
        }
    }
}

enum Cmd {
    Send { to: Option<String>, data: String },
}

/// Where a relay is: `ws(s)://host[:port][/path]`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Target {
    pub url: String,
    pub tls: bool,
    /// Without brackets for an IPv6 address.
    pub host: String,
    pub port: u16,
}

/// True for `localhost` and loopback addresses: the only hosts plain `ws://` goes to by default.
pub fn is_loopback(host: &str) -> bool {
    host.eq_ignore_ascii_case("localhost")
        || host.parse::<IpAddr>().is_ok_and(|ip| ip.is_loopback())
}

impl Target {
    pub fn parse(url: &str) -> Result<Target, String> {
        let uri: Uri = url
            .parse()
            .map_err(|e| format!("not a relay address: {e}"))?;
        let tls = match uri.scheme_str() {
            Some("wss") => true,
            Some("ws") => false,
            _ => return Err("the relay address starts with ws:// or wss://".into()),
        };
        let host = uri
            .host()
            .ok_or("the relay address has no host")?
            .trim_start_matches('[')
            .trim_end_matches(']')
            .to_string();
        if host.is_empty() || uri.authority().is_some_and(|a| a.as_str().contains('@')) {
            return Err("the relay address has no host, or has a user name in it".into());
        }
        let port = uri.port_u16().unwrap_or(if tls { 443 } else { 80 });
        Ok(Target {
            url: url.to_string(),
            tls,
            host,
            port,
        })
    }
}

#[cfg(feature = "tls")]
type Tls = Arc<rustls::ClientConfig>;
#[cfg(not(feature = "tls"))]
type Tls = ();

/// The TLS client settings: TLS 1.3 with the ring provider, the given roots, verification on.
#[cfg(feature = "tls")]
pub fn tls_config(opts: &WsOptions) -> Result<Arc<rustls::ClientConfig>, String> {
    use rustls::pki_types::CertificateDer;
    let mut roots = rustls::RootCertStore::empty();
    if opts.system_roots {
        // A certificate the store has that rustls cannot use is skipped; the relay's must still chain to one it can.
        for cert in rustls_native_certs::load_native_certs().certs {
            let _ = roots.add(cert);
        }
    }
    for der in &opts.extra_roots_der {
        roots
            .add(CertificateDer::from(der.clone()))
            .map_err(|e| format!("not a usable root certificate: {e}"))?;
    }
    if roots.is_empty() {
        return Err("no root certificate to check the relay against".into());
    }
    let provider = Arc::new(rustls::crypto::ring::default_provider());
    let cfg = rustls::ClientConfig::builder_with_provider(provider)
        .with_protocol_versions(&[&rustls::version::TLS13])
        .map_err(|e| e.to_string())?
        .with_root_certificates(roots)
        .with_no_client_auth();
    Ok(Arc::new(cfg))
}

pub struct WsTransport {
    /// Dropped with the transport: the socket thread stops at once, even mid-connect or mid-handshake.
    _stop: tokio::sync::oneshot::Sender<()>,
    key: KeyId,
    out: tokio::sync::mpsc::Sender<Cmd>,
    inbox: mpsc::Receiver<Received>,
    status: Arc<AtomicU8>,
    last_error: Arc<Mutex<Option<String>>>,
}

impl WsTransport {
    /// Connect to `url` (`wss://host[:port]`, or `ws://` to this machine) and join `room` as `id`.
    /// Returns at once; the link comes up in the background. Refuses at once what can never be safe: `wss://`
    /// without the TLS feature, plain `ws://` to another machine (unless allowed), a bad root.
    pub fn connect(
        url: &str,
        room: &str,
        id: &Identity,
        opts: WsOptions,
    ) -> Result<WsTransport, String> {
        if !valid_room(room) {
            return Err("a room id is 32 to 64 lowercase hex characters".into());
        }
        let target = Target::parse(url)?;
        let tls: Option<Tls> = if target.tls {
            #[cfg(feature = "tls")]
            {
                Some(tls_config(&opts)?)
            }
            #[cfg(not(feature = "tls"))]
            {
                // Fail closed rather than fall back to plain text.
                return Err(
                    "wss:// needs the TLS client (the `tls` feature), which is not built in".into(),
                );
            }
        } else {
            if !is_loopback(&target.host) && !opts.allow_plain_remote {
                return Err(
                    "plain ws:// goes only to this machine: use wss:// for a relay elsewhere"
                        .into(),
                );
            }
            None
        };
        let (stop, stopped) = tokio::sync::oneshot::channel::<()>();
        let (out_tx, out_rx) = tokio::sync::mpsc::channel(opts.out_queue.max(1));
        let (in_tx, in_rx) = mpsc::sync_channel(opts.in_queue.max(1));
        let status = Arc::new(AtomicU8::new(CONNECTING));
        let last_error = Arc::new(Mutex::new(None));
        let (room, id2, st, err) = (
            room.to_string(),
            id.clone(),
            status.clone(),
            last_error.clone(),
        );
        std::thread::Builder::new()
            .name("seq-peer-ws".into())
            .spawn(move || {
                let Ok(rt) = tokio::runtime::Builder::new_current_thread()
                    .enable_all()
                    .build()
                else {
                    st.store(OFFLINE, Ordering::SeqCst);
                    return;
                };
                let link = Link {
                    target,
                    tls,
                    room,
                    id: id2,
                    opts,
                    status: st,
                    last_error: err,
                };
                rt.block_on(async {
                    tokio::select! {
                        biased;
                        _ = stopped => {}
                        _ = run(link, out_rx, in_tx) => {}
                    }
                });
            })
            .map_err(|e| e.to_string())?;
        Ok(WsTransport {
            _stop: stop,
            key: id.key(),
            out: out_tx,
            inbox: in_rx,
            status,
            last_error,
        })
    }

    /// Why the last connection attempt failed (a refused certificate, no route, a refused hello), if it did.
    pub fn last_error(&self) -> Option<String> {
        self.last_error
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clone()
    }
}

/// What the socket thread needs.
struct Link {
    target: Target,
    tls: Option<Tls>,
    room: String,
    id: Identity,
    opts: WsOptions,
    status: Arc<AtomicU8>,
    last_error: Arc<Mutex<Option<String>>>,
}

impl Link {
    fn wake(&self) {
        if let Some(w) = &self.opts.wake {
            w.notify();
        }
    }

    fn failed(&self, why: String) -> End {
        // The relay's own words (a refusal code) are untrusted and may be a whole frame long.
        let why = why.chars().take(MAX_ERROR).collect();
        *self.last_error.lock().unwrap_or_else(|e| e.into_inner()) = Some(why);
        End::Lost { ready: false }
    }
}

enum End {
    /// The transport was dropped.
    Closed,
    /// The connection failed or dropped; `ready` if it had joined the room.
    Lost { ready: bool },
}

async fn run(
    link: Link,
    mut out: tokio::sync::mpsc::Receiver<Cmd>,
    inbox: mpsc::SyncSender<Received>,
) {
    let mut backoff = link.opts.backoff_min;
    loop {
        link.status.store(CONNECTING, Ordering::SeqCst);
        match connect_once(&link, &mut out, &inbox).await {
            End::Closed => {
                link.status.store(OFFLINE, Ordering::SeqCst);
                return;
            }
            End::Lost { ready } => {
                link.status.store(OFFLINE, Ordering::SeqCst);
                if ready {
                    let _ = inbox.try_send(Received::Link(LinkEvent::Down));
                    link.wake();
                    backoff = link.opts.backoff_min;
                }
            }
        }
        // Wait before trying again; frames sent meanwhile are refused by `send` (Offline), so nothing is queued.
        let wait = tokio::time::sleep(backoff);
        tokio::pin!(wait);
        loop {
            tokio::select! {
                _ = &mut wait => break,
                c = out.recv() => if c.is_none() { return },
            }
        }
        backoff = (backoff * 2).min(link.opts.backoff_max);
    }
}

fn text(m: &ToRelay) -> Message {
    Message::text(crate::json_to_string(m).unwrap_or_default())
}

const STEP: Duration = Duration::from_secs(10);

/// One connection: TCP, then TLS for `wss://` (verified), then the WebSocket handshake, then the room.
async fn connect_once(
    link: &Link,
    out: &mut tokio::sync::mpsc::Receiver<Cmd>,
    inbox: &mpsc::SyncSender<Received>,
) -> End {
    let addr = (link.target.host.as_str(), link.target.port);
    let tcp = match tokio::time::timeout(STEP, tokio::net::TcpStream::connect(addr)).await {
        Ok(Ok(s)) => s,
        Ok(Err(e)) => return link.failed(format!("cannot reach the relay: {e}")),
        Err(_) => return link.failed("the relay did not answer".into()),
    };
    let _ = tcp.set_nodelay(true);
    #[cfg(feature = "tls")]
    if let Some(cfg) = &link.tls {
        let Ok(name) = rustls::pki_types::ServerName::try_from(link.target.host.clone()) else {
            return link.failed("the relay's host is not a name a certificate can carry".into());
        };
        let tls = tokio_rustls::TlsConnector::from(cfg.clone());
        let stream = match tokio::time::timeout(STEP, tls.connect(name, tcp)).await {
            Ok(Ok(s)) => s,
            Ok(Err(e)) => return link.failed(format!("TLS with the relay failed: {e}")),
            Err(_) => return link.failed("TLS with the relay timed out".into()),
        };
        return socket(link, stream, out, inbox).await;
    }
    #[cfg(not(feature = "tls"))]
    let _ = &link.tls;
    socket(link, tcp, out, inbox).await
}

// One deadline per handshake step, even if a newer relay sends optional messages.
async fn handshake_frame(
    stream: &mut (impl futures_util::Stream<Item = tokio_tungstenite::tungstenite::Result<Message>>
              + Unpin),
) -> Option<FromRelay> {
    tokio::time::timeout(STEP, async {
        loop {
            match stream.next().await?.ok()? {
                Message::Ping(_) | Message::Pong(_) => continue,
                Message::Text(t) => match crate::json_from_str(&t).ok()? {
                    FromRelay::Unknown => continue,
                    frame => return Some(frame),
                },
                _ => return None,
            }
        }
    })
    .await
    .ok()
    .flatten()
}

async fn socket<S: AsyncRead + AsyncWrite + Unpin>(
    link: &Link,
    stream: S,
    out: &mut tokio::sync::mpsc::Receiver<Cmd>,
    inbox: &mpsc::SyncSender<Received>,
) -> End {
    let cfg = WebSocketConfig::default()
        .max_message_size(Some(MAX_FRAME))
        .max_frame_size(Some(MAX_FRAME));
    let hs =
        tokio_tungstenite::client_async_with_config(link.target.url.as_str(), stream, Some(cfg));
    let ws: WebSocketStream<S> = match tokio::time::timeout(STEP, hs).await {
        Ok(Ok((ws, _))) => ws,
        Ok(Err(e)) => return link.failed(format!("the relay refused the WebSocket: {e}")),
        Err(_) => return link.failed("the WebSocket handshake timed out".into()),
    };
    let (mut sink, mut stream) = ws.split();
    let Some(FromRelay::Challenge { nonce, .. }) = handshake_frame(&mut stream).await else {
        return link.failed("the relay sent no challenge".into());
    };
    let hello = ToRelay::Hello {
        room: link.room.clone(),
        key: link.id.key().to_hex(),
        sig: hex(&link.id.sign(&auth_bytes(&link.room, &nonce))),
    };
    if !matches!(
        tokio::time::timeout(STEP, sink.send(text(&hello))).await,
        Ok(Ok(()))
    ) {
        return link.failed("the relay did not take the hello".into());
    }
    let peers = match handshake_frame(&mut stream).await {
        Some(FromRelay::Ready { peers }) => peers,
        Some(FromRelay::Error { code }) => {
            return link.failed(format!("the relay refused: {code}"))
        }
        _ => return link.failed("the relay did not let this machine in".into()),
    };
    *link.last_error.lock().unwrap_or_else(|e| e.into_inner()) = None;
    link.status.store(ONLINE, Ordering::SeqCst);
    let _ = inbox.try_send(Received::Link(LinkEvent::Up));
    for p in peers.iter().filter_map(|p| KeyId::from_hex(p)) {
        let _ = inbox.try_send(Received::Link(LinkEvent::PeerUp(p)));
    }
    link.wake();
    let mut keepalive = tokio::time::interval(link.opts.keepalive);
    keepalive.tick().await;
    loop {
        tokio::select! {
            m = stream.next() => match m {
                Some(Ok(Message::Text(t))) => match crate::json_from_str::<FromRelay>(t.as_str()) {
                    Ok(FromRelay::Recv { from, data }) => {
                        if let Some(from) = KeyId::from_hex(&from) {
                            let _ = inbox.try_send(Received::Frame { from, bytes: data.into_bytes() });
                            link.wake();
                        }
                    }
                    Ok(FromRelay::Peer { key, up }) => {
                        if let Some(k) = KeyId::from_hex(&key) {
                            let ev = if up { LinkEvent::PeerUp(k) } else { LinkEvent::PeerDown(k) };
                            let _ = inbox.try_send(Received::Link(ev));
                            link.wake();
                        }
                    }
                    _ => {}
                },
                Some(Ok(Message::Close(_))) | Some(Err(_)) | None => return End::Lost { ready: true },
                Some(Ok(_)) => {}
            },
            c = out.recv() => match c {
                None => {
                    let _ = sink.close().await;
                    return End::Closed;
                }
                Some(Cmd::Send { to, data }) => {
                    if sink.send(text(&ToRelay::Send { to, data })).await.is_err() {
                        return End::Lost { ready: true };
                    }
                }
            },
            _ = keepalive.tick() => {
                if sink.send(text(&ToRelay::Ping)).await.is_err() {
                    return End::Lost { ready: true };
                }
            }
        }
    }
}

impl Transport for WsTransport {
    fn local(&self) -> KeyId {
        self.key
    }

    fn send(&mut self, to: &Route, bytes: Vec<u8>) -> Result<(), TransportError> {
        if self.status.load(Ordering::SeqCst) != ONLINE {
            return Err(TransportError::Offline);
        }
        if bytes.len() > MAX_SEALED_BYTES + ROUTE_HEAD {
            return Err(TransportError::TooLarge);
        }
        let data = String::from_utf8(bytes).map_err(|_| TransportError::TooLarge)?;
        let to = match to {
            Route::Peer(k) => Some(k.to_hex()),
            Route::Room => None,
        };
        self.out
            .try_send(Cmd::Send { to, data })
            .map_err(|e| match e {
                tokio::sync::mpsc::error::TrySendError::Full(_) => TransportError::Full,
                tokio::sync::mpsc::error::TrySendError::Closed(_) => TransportError::Closed,
            })
    }

    fn try_recv(&mut self) -> Option<Received> {
        self.inbox.try_recv().ok()
    }

    fn status(&self) -> LinkStatus {
        match self.status.load(Ordering::SeqCst) {
            ONLINE => LinkStatus::Online,
            CONNECTING => LinkStatus::Connecting,
            _ => LinkStatus::Offline,
        }
    }
}

/// The transport the app uses: a relay connection with every envelope sealed end to end ([`crate::seal`]).
pub fn connect_sealed(
    url: &str,
    room: &str,
    id: &Identity,
    opts: WsOptions,
) -> Result<crate::seal::Sealed<WsTransport>, String> {
    let ws = WsTransport::connect(url, room, id, opts)?;
    Ok(crate::seal::Sealed::new(ws, id.clone()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn relay_addresses_parse_and_plain_text_goes_only_to_this_machine() {
        let t = Target::parse("wss://relay.example.com/peer").unwrap();
        assert_eq!(
            (t.tls, t.host.as_str(), t.port),
            (true, "relay.example.com", 443)
        );
        let t = Target::parse("ws://[::1]:7878").unwrap();
        assert_eq!((t.tls, t.host.as_str(), t.port), (false, "::1", 7878));
        assert!(Target::parse("http://relay.example.com").is_err());
        assert!(Target::parse("wss://user:pw@relay.example.com").is_err());
        assert!(is_loopback("localhost") && is_loopback("127.0.0.1") && is_loopback("::1"));
        assert!(!is_loopback("192.168.1.5") && !is_loopback("relay.example.com"));
        let id = Identity::from_seed(&[1; 32]);
        let room = "ab".repeat(16);
        let err = WsTransport::connect("ws://192.0.2.1:7878", &room, &id, WsOptions::default())
            .err()
            .unwrap();
        assert!(err.contains("wss://"), "{err}");
        // Positive control: allowed on purpose, it connects in the background.
        let opts = WsOptions {
            allow_plain_remote: true,
            backoff_min: Duration::from_secs(60),
            ..WsOptions::default()
        };
        assert!(WsTransport::connect("ws://192.0.2.1:7878", &room, &id, opts).is_ok());
    }

    #[tokio::test]
    async fn relay_extensions_do_not_end_setup_or_override_a_refusal() {
        for refused in [false, true] {
            let link = Link {
                target: Target::parse("ws://127.0.0.1/").unwrap(),
                tls: None,
                room: "ab".repeat(16),
                id: Identity::from_seed(&[2; 32]),
                opts: WsOptions::default(),
                status: Arc::new(AtomicU8::new(CONNECTING)),
                last_error: Default::default(),
            };
            let (client, server) = tokio::io::duplex(8192);
            let (_tx, mut out) = tokio::sync::mpsc::channel(1);
            let (inbox, events) = mpsc::sync_channel(8);
            let relay = async {
                let mut ws = tokio_tungstenite::accept_async(server).await.unwrap();
                let extra = Message::text(r#"{"t":"capabilities","version":"0.3.11"}"#);
                ws.send(extra.clone()).await.unwrap();
                ws.send(Message::text(
                    r#"{"t":"challenge","nonce":"00","proto":"seq-relay/1","extra":true}"#,
                ))
                .await
                .unwrap();
                let Some(Ok(Message::Text(hello))) = ws.next().await else {
                    return;
                };
                let ToRelay::Hello { room, key, sig } = crate::json_from_str(&hello).unwrap()
                else {
                    panic!("expected hello");
                };
                assert!(seq_relay::proto::verify_hello(&room, &key, &sig, "00"));
                ws.send(extra).await.unwrap();
                if refused {
                    ws.send(Message::text(r#"{"t":"error","code":"auth"}"#))
                        .await
                        .unwrap();
                }
                ws.send(Message::text(r#"{"t":"ready","peers":[]}"#))
                    .await
                    .unwrap();
            };
            let (end, ()) = tokio::join!(socket(&link, client, &mut out, &inbox), relay);
            assert_eq!(matches!(end, End::Lost { ready: true }), !refused);
            assert_eq!(
                matches!(events.try_recv(), Ok(Received::Link(LinkEvent::Up))),
                !refused
            );
            if refused {
                assert_eq!(
                    link.last_error.lock().unwrap().as_deref(),
                    Some("the relay refused: auth")
                );
            }
        }
    }

    /// A relay that refuses with a reason a whole frame long: what is kept of it is short.
    #[test]
    fn a_relays_long_refusal_is_kept_short() {
        let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        l.set_nonblocking(true).unwrap();
        let port = l.local_addr().unwrap().port();
        std::thread::spawn(move || {
            let rt = tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()
                .unwrap();
            rt.block_on(async move {
                let l = tokio::net::TcpListener::from_std(l).unwrap();
                let (tcp, _) = l.accept().await.unwrap();
                let mut ws = tokio_tungstenite::accept_async(tcp).await.unwrap();
                let challenge = FromRelay::Challenge {
                    nonce: "00".repeat(16),
                    proto: "seq-relay/1".into(),
                };
                let send = |m: &FromRelay| Message::text(crate::json_to_string(m).unwrap());
                ws.send(send(&challenge)).await.unwrap();
                let _hello = ws.next().await;
                let code = "x".repeat(500);
                ws.send(send(&FromRelay::Error { code })).await.unwrap();
                let _ = ws.next().await;
            });
        });
        let opts = WsOptions {
            backoff_min: Duration::from_secs(60),
            ..WsOptions::default()
        };
        let id = Identity::from_seed(&[2; 32]);
        let t = WsTransport::connect(
            &format!("ws://127.0.0.1:{port}"),
            &"ab".repeat(16),
            &id,
            opts,
        )
        .unwrap();
        let end = std::time::Instant::now() + Duration::from_secs(10);
        let why = loop {
            if let Some(why) = t.last_error() {
                break why;
            }
            assert!(std::time::Instant::now() < end, "never refused");
            std::thread::sleep(Duration::from_millis(10));
        };
        assert!(why.starts_with("the relay refused: xxx"), "{why}");
        assert_eq!(why.chars().count(), MAX_ERROR);
    }

    /// A relay that takes the connection and never answers the handshake: dropping the transport (sign-out, the
    /// address cleared, relays off) closes it at once, long before the handshake would time out.
    #[test]
    fn dropping_the_transport_ends_a_stalled_handshake_at_once() {
        use std::io::Read;
        let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let port = l.local_addr().unwrap().port();
        let id = Identity::from_seed(&[3; 32]);
        let t = WsTransport::connect(
            &format!("ws://127.0.0.1:{port}"),
            &"ab".repeat(16),
            &id,
            WsOptions::default(),
        )
        .unwrap();
        let (mut c, _) = l.accept().unwrap();
        c.set_read_timeout(Some(Duration::from_millis(50))).unwrap();
        // The upgrade request arrives, and is never answered.
        let mut buf = [0u8; 4096];
        let end = std::time::Instant::now() + Duration::from_secs(5);
        let got = loop {
            match c.read(&mut buf) {
                Ok(n) if n > 0 => break n,
                _ => assert!(std::time::Instant::now() < end, "no upgrade request"),
            }
        };
        assert!(buf[..got].starts_with(b"GET "));
        let dropped = std::time::Instant::now();
        drop(t);
        loop {
            match c.read(&mut buf) {
                Ok(0) => break,
                Ok(_) => {}
                Err(e)
                    if matches!(
                        e.kind(),
                        std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut
                    ) => {}
                Err(_) => break,
            }
            assert!(
                dropped.elapsed() < Duration::from_secs(3),
                "the connection outlived its transport"
            );
        }
    }

    #[cfg(not(feature = "tls"))]
    #[test]
    fn wss_without_the_tls_feature_is_refused_not_downgraded() {
        let id = Identity::from_seed(&[1; 32]);
        let err = WsTransport::connect(
            "wss://relay.example.com",
            &"ab".repeat(16),
            &id,
            WsOptions::default(),
        )
        .err()
        .unwrap();
        assert!(err.contains("TLS"), "{err}");
    }

    #[cfg(feature = "tls")]
    #[test]
    fn tls_needs_a_root_and_refuses_junk_roots() {
        let none = WsOptions {
            system_roots: false,
            ..WsOptions::default()
        };
        assert!(tls_config(&none).is_err(), "no roots, no TLS");
        let junk = WsOptions {
            system_roots: false,
            extra_roots_der: vec![b"not a certificate".to_vec()],
            ..WsOptions::default()
        };
        assert!(tls_config(&junk).is_err());
        assert!(tls_config(&WsOptions::default()).is_ok());
    }
}
