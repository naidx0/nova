//! The app's mailbox client ([`Mailboxes`]) for the Worker in `deploy/mailbox` (protocol `seq-mailbox/1`): the list
//! and drops over HTTPS, pickup over a WebSocket that stays open while the app runs, so new mail arrives at once and
//! nothing polls. It runs on its own thread with a small current-thread tokio runtime; the pump hands it commands and
//! takes its events, and it rings the pump's wake when one is ready.
//!
//! Certificates are checked by the platform verifier (the OS's own trust, as reqwest's): there is no switch to turn
//! that off. Plain `http://`/`ws://` goes only to this computer (`seq_peer::mailbox::valid_url`: a local test Worker).
//! Every reply is read up to a cap, so a hostile address cannot fill memory.
use super::mailbox::{BoxError, BoxEvent, Mailboxes};
use futures_util::{SinkExt, StreamExt};
use seq_peer::id::{Identity, KeyId};
use seq_peer::mailbox::{self as mb, Drop, FromBox, Refusal, SignedList, ToBox};
use seq_peer::transport::Wake;
use sequence_core::sync::Mutex;
use std::collections::VecDeque;
use std::sync::Arc;
use std::time::Duration;
use tokio::sync::mpsc;
use tokio_websockets::{ClientBuilder, Connector, Limits, Message};

/// One HTTP call, or one step of the WebSocket's start.
const STEP: Duration = Duration::from_secs(20);
/// A ping on an idle socket: Cloudflare closes connections that carry nothing, and the Worker answers this one
/// without waking (hibernation's auto-response).
const PING_EVERY: Duration = Duration::from_secs(30);
/// Nothing heard for this long (not even a pong): the socket is gone.
const SILENT: Duration = Duration::from_secs(75);
const BACKOFF_MIN: Duration = Duration::from_secs(2);
const BACKOFF_MAX: Duration = Duration::from_secs(300);
/// An HTTP reply is a short JSON line.
const MAX_REPLY: usize = 64 * 1024;
/// A mail message is at most 64 items or 768 KiB of base64, or one item of up to 1.5 MB.
const MAX_MESSAGE: usize = 4 * 1024 * 1024;

enum Cmd {
    List {
        t: u64,
        url: String,
        owner: KeyId,
        list: SignedList,
    },
    Drop {
        t: u64,
        url: String,
        owner: KeyId,
        d: Drop,
    },
    Wipe {
        t: u64,
        url: String,
        id: Identity,
    },
    Sub(Option<(String, Identity)>),
    Ack(Vec<String>),
}

#[derive(Default)]
struct Shared {
    events: VecDeque<BoxEvent>,
    wake: Option<Wake>,
}

#[derive(Clone, Default)]
struct Out(Arc<Mutex<Shared>>);

impl Out {
    fn push(&self, ev: BoxEvent) {
        let mut s = self.0.lock().unwrap_or_else(|e| e.into_inner());
        s.events.push_back(ev);
        if let Some(w) = &s.wake {
            w.notify();
        }
    }
}

/// The real mailbox client. Dropping it stops its thread and closes the socket.
pub struct MailboxNet {
    tx: mpsc::UnboundedSender<Cmd>,
    out: Out,
    next: u64,
}

impl MailboxNet {
    pub fn start() -> Result<MailboxNet, String> {
        let _ = rustls::crypto::ring::default_provider().install_default();
        let http = reqwest::Client::builder()
            .timeout(STEP)
            .connect_timeout(STEP)
            .redirect(reqwest::redirect::Policy::none())
            .build()
            .map_err(|e| format!("no HTTP client: {e}"))?;
        let ws = Connector::new().map_err(|e| format!("no TLS for the mailbox: {e}"))?;
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .map_err(|e| e.to_string())?;
        let (tx, rx) = mpsc::unbounded_channel();
        let out = Out::default();
        let o = out.clone();
        std::thread::Builder::new()
            .name("peer-mailbox".into())
            .spawn(move || rt.block_on(run(http, Arc::new(ws), rx, o)))
            .map_err(|e| e.to_string())?;
        Ok(MailboxNet { tx, out, next: 0 })
    }

    fn ticket(&mut self) -> u64 {
        self.next += 1;
        self.next
    }

    fn send(&self, c: Cmd) {
        // The thread ends only when this handle is dropped.
        let _ = self.tx.send(c);
    }
}

impl Mailboxes for MailboxNet {
    fn put_list(&mut self, url: &str, owner: KeyId, list: SignedList) -> u64 {
        let t = self.ticket();
        self.send(Cmd::List {
            t,
            url: url.into(),
            owner,
            list,
        });
        t
    }

    fn drop_to(&mut self, url: &str, owner: KeyId, d: Drop) -> u64 {
        let t = self.ticket();
        self.send(Cmd::Drop {
            t,
            url: url.into(),
            owner,
            d,
        });
        t
    }

    fn subscribe(&mut self, to: Option<(String, Identity)>) {
        self.send(Cmd::Sub(to));
    }

    fn ack(&mut self, ids: Vec<String>) {
        self.send(Cmd::Ack(ids));
    }

    fn wipe(&mut self, url: &str, id: Identity) -> u64 {
        let t = self.ticket();
        self.send(Cmd::Wipe {
            t,
            url: url.into(),
            id,
        });
        t
    }

    fn take(&mut self) -> Vec<BoxEvent> {
        let mut s = self.out.0.lock().unwrap_or_else(|e| e.into_inner());
        s.events.drain(..).collect()
    }

    fn set_wake(&mut self, w: Wake) {
        let mut s = self.out.0.lock().unwrap_or_else(|e| e.into_inner());
        if s.wake.is_none() && !s.events.is_empty() {
            w.notify();
        }
        s.wake = Some(w);
    }
}

/// `https://host` → `https://host/m/<owner>/<route>` (or `wss://` for the socket).
fn route(url: &str, owner: &KeyId, route: &str, ws: bool) -> Result<String, BoxError> {
    if !mb::valid_url(url) {
        return Err(BoxError::Unreachable("not a mailbox address".into()));
    }
    let base = url.trim_end_matches('/');
    let base = if ws {
        match base.split_once("://") {
            Some(("https", rest)) => format!("wss://{rest}"),
            Some(("http", rest)) => format!("ws://{rest}"),
            _ => return Err(BoxError::Unreachable("not a mailbox address".into())),
        }
    } else {
        base.to_string()
    };
    Ok(format!("{base}/m/{}/{route}", owner.to_hex()))
}

async fn run(
    http: reqwest::Client,
    ws: Arc<Connector>,
    mut rx: mpsc::UnboundedReceiver<Cmd>,
    out: Out,
) {
    // The subscription runs beside the commands; its acks go to it.
    let mut sub: Option<(
        tokio::task::JoinHandle<()>,
        mpsc::UnboundedSender<Vec<String>>,
    )> = None;
    while let Some(c) = rx.recv().await {
        match c {
            Cmd::List {
                t,
                url,
                owner,
                list,
            } => {
                let body = serde_json::json!({ "list": list.list, "sig": list.sig }).to_string();
                let result = call(
                    &http,
                    reqwest::Method::PUT,
                    route(&url, &owner, "allow", false),
                    body,
                )
                .await;
                out.push(BoxEvent::Done { ticket: t, result });
            }
            Cmd::Drop { t, url, owner, d } => {
                let body = serde_json::to_string(&d).unwrap_or_default();
                let result = call(
                    &http,
                    reqwest::Method::POST,
                    route(&url, &owner, "drop", false),
                    body,
                )
                .await;
                out.push(BoxEvent::Done { ticket: t, result });
            }
            Cmd::Wipe { t, url, id } => {
                let result = wipe(&ws, &url, &id).await;
                out.push(BoxEvent::Done { ticket: t, result });
            }
            Cmd::Sub(to) => {
                if let Some((h, _)) = sub.take() {
                    h.abort();
                }
                if let Some((url, id)) = to {
                    let (atx, arx) = mpsc::unbounded_channel();
                    let h = tokio::spawn(subscribe(ws.clone(), url, id, arx, out.clone()));
                    sub = Some((h, atx));
                }
            }
            Cmd::Ack(ids) => {
                // With the socket down they are lost; the mail comes again and the sessions drop the repeat.
                if let Some((_, atx)) = &sub {
                    let _ = atx.send(ids);
                }
            }
        }
    }
    if let Some((h, _)) = sub {
        h.abort();
    }
}

/// One HTTP call: `Ok` on 200, else the Worker's refusal or why it could not be reached.
async fn call(
    http: &reqwest::Client,
    method: reqwest::Method,
    url: Result<String, BoxError>,
    body: String,
) -> Result<(), BoxError> {
    let url = url?;
    let resp = http
        .request(method, &url)
        .header("content-type", "application/json")
        .body(body)
        .send()
        .await
        .map_err(|e| {
            BoxError::Unreachable(if e.is_timeout() {
                "timeout".into()
            } else {
                "offline".into()
            })
        })?;
    let status = resp.status().as_u16();
    let text = read_capped(resp).await.unwrap_or_default();
    if status == 200 {
        return Ok(());
    }
    let code = serde_json::from_str::<serde_json::Value>(&text)
        .ok()
        .and_then(|v| v["error"].as_str().map(String::from))
        .unwrap_or_default();
    Err(match code.as_str() {
        "not_owner" => BoxError::NotOwner,
        "stale" => BoxError::Stale,
        c => match Refusal::from_code(c) {
            Some(r) => BoxError::Refused(r),
            None => BoxError::Unreachable(format!("http {status}")),
        },
    })
}

async fn read_capped(mut resp: reqwest::Response) -> Option<String> {
    let mut buf = Vec::new();
    while let Ok(Some(chunk)) = resp.chunk().await {
        if buf.len() + chunk.len() > MAX_REPLY {
            return None;
        }
        buf.extend_from_slice(&chunk);
    }
    String::from_utf8(buf).ok()
}

type Socket =
    tokio_websockets::WebSocketStream<tokio_websockets::MaybeTlsStream<tokio::net::TcpStream>>;

fn text(m: &ToBox) -> Message {
    Message::text(serde_json::to_string(m).unwrap_or_default())
}

fn parse(m: &Message) -> Option<FromBox> {
    serde_json::from_str(m.as_text()?).ok()
}

/// Connect to the owner's socket and answer the challenge with the owner's signature: the socket after `ready`.
async fn open(ws: &Connector, url: &str, id: &Identity) -> Result<Socket, String> {
    let at = route(url, &id.key(), "ws", true).map_err(|e| e.why())?;
    let builder = ClientBuilder::new()
        .uri(&at)
        .map_err(|_| "not a mailbox address".to_string())?
        .connector(ws)
        .limits(Limits::default().max_payload_len(Some(MAX_MESSAGE)));
    let (mut s, _) = tokio::time::timeout(STEP, builder.connect())
        .await
        .map_err(|_| "timeout".to_string())?
        .map_err(|e| match e {
            tokio_websockets::Error::Upgrade(_) => "no_mailbox".to_string(),
            _ => "offline".to_string(),
        })?;
    let Some(FromBox::Challenge { nonce, .. }) = next(&mut s).await? else {
        return Err("not a mailbox".into());
    };
    let sig = mb::pickup_sig(id, &nonce);
    s.send(text(&ToBox::Auth { sig }))
        .await
        .map_err(|_| "closed".to_string())?;
    match next(&mut s).await? {
        Some(FromBox::Ready) => Ok(s),
        Some(FromBox::Error { code }) => Err(code),
        _ => Err("not a mailbox".into()),
    }
}

/// The socket's next message, within [`STEP`].
async fn next(s: &mut Socket) -> Result<Option<FromBox>, String> {
    match tokio::time::timeout(STEP, s.next()).await {
        Ok(Some(Ok(m))) => Ok(parse(&m)),
        Ok(_) => Err("closed".into()),
        Err(_) => Err("timeout".into()),
    }
}

/// This machine's mail, for as long as the app runs: connect, take, ack; reconnect with backoff when it drops.
async fn subscribe(
    ws: Arc<Connector>,
    url: String,
    id: Identity,
    mut acks: mpsc::UnboundedReceiver<Vec<String>>,
    out: Out,
) {
    let mut backoff = BACKOFF_MIN;
    // A failed connect is told once, until one succeeds.
    let mut told = false;
    loop {
        match open(&ws, &url, &id).await {
            Ok(mut s) => {
                backoff = BACKOFF_MIN;
                out.push(BoxEvent::Link {
                    up: true,
                    why: None,
                });
                // Acks for a socket that is gone are stale: the next connection hands that mail again.
                while acks.try_recv().is_ok() {}
                let why = pump(&mut s, &mut acks, &out).await;
                let _ = s.close().await;
                out.push(BoxEvent::Link {
                    up: false,
                    why: Some(why),
                });
                told = true;
            }
            Err(why) => {
                if !told {
                    out.push(BoxEvent::Link {
                        up: false,
                        why: Some(why),
                    });
                    told = true;
                }
            }
        }
        tokio::time::sleep(backoff).await;
        backoff = (backoff * 2).min(BACKOFF_MAX);
    }
}

/// One live socket: mail in, acks and pings out. Why it ended.
async fn pump(
    s: &mut Socket,
    acks: &mut mpsc::UnboundedReceiver<Vec<String>>,
    out: &Out,
) -> String {
    let mut ping = tokio::time::interval(PING_EVERY);
    ping.tick().await;
    let mut heard = tokio::time::Instant::now();
    loop {
        tokio::select! {
            m = s.next() => match m {
                Some(Ok(m)) => {
                    heard = tokio::time::Instant::now();
                    if m.is_close() {
                        return m.as_close().map(|(_, r)| r.to_string()).filter(|r| !r.is_empty())
                            .unwrap_or_else(|| "closed".into());
                    }
                    match parse(&m) {
                        Some(FromBox::Mail { items }) if !items.is_empty() => out.push(BoxEvent::Mail(items)),
                        Some(FromBox::Error { code }) => return code,
                        _ => {}
                    }
                }
                Some(Err(_)) | None => return "closed".into(),
            },
            ids = acks.recv() => match ids {
                Some(ids) => {
                    // The Worker takes at most 4096 ids a message.
                    for chunk in ids.chunks(1024) {
                        if s.send(text(&ToBox::Ack { ids: chunk.to_vec() })).await.is_err() {
                            return "closed".into();
                        }
                    }
                }
                None => return "stopped".into(),
            },
            _ = ping.tick() => {
                if heard.elapsed() > SILENT {
                    return "timeout".into();
                }
                if s.send(text(&ToBox::Ping)).await.is_err() {
                    return "closed".into();
                }
            }
        }
    }
}

/// Delete this machine's list and mail at `url`: over its own socket, after the challenge.
async fn wipe(ws: &Connector, url: &str, id: &Identity) -> Result<(), BoxError> {
    let mut s = match open(ws, url, id).await {
        Ok(s) => s,
        // Nothing is kept there: nothing to wipe.
        Err(why) if why == "no_mailbox" => return Ok(()),
        Err(why) => return Err(BoxError::Unreachable(why)),
    };
    s.send(text(&ToBox::Wipe))
        .await
        .map_err(|_| BoxError::Unreachable("closed".into()))?;
    // The Worker closes the socket once it is wiped.
    let _ = tokio::time::timeout(STEP, async { while let Some(Ok(_)) = s.next().await {} }).await;
    Ok(())
}
