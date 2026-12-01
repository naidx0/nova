//! The relay server: one task per connection, a room table behind a mutex, bounded queues everywhere.
use crate::proto::{hex, valid_room, verify_hello, FromRelay, ToRelay, MAX_FRAME, PROTO};
use futures_util::{SinkExt, StreamExt};
use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::mpsc;
use tokio_tungstenite::tungstenite::protocol::WebSocketConfig;
use tokio_tungstenite::tungstenite::Message;

#[derive(Debug, Clone, Copy)]
pub struct Config {
    pub max_rooms: usize,
    pub max_peers_per_room: usize,
    pub max_connections: usize,
    /// Frames queued toward one connection; a slow reader loses frames past this (sessions resend).
    pub queue: usize,
    /// Frames a connection may send per second, with a burst of twice that.
    pub frames_per_sec: u32,
    /// The WebSocket upgrade must finish within this, before the connection counts as a client.
    pub handshake_timeout: Duration,
    pub hello_timeout: Duration,
    /// A connection with no frame for this long is closed (clients ping every 30 s).
    pub idle_timeout: Duration,
    /// Envelopes held for one offline key (the blind mailbox): sealed bytes the relay cannot read.
    pub mailbox_per_key: usize,
    /// Held envelopes across one room's keys.
    pub mailbox_per_room: usize,
    /// An envelope held this long is dropped on the next touch (lazy expiry; sessions resend).
    pub mail_ttl: Duration,
}

impl Default for Config {
    fn default() -> Config {
        Config {
            max_rooms: 1024,
            max_peers_per_room: 64,
            max_connections: 4096,
            queue: 256,
            frames_per_sec: 200,
            handshake_timeout: Duration::from_secs(10),
            hello_timeout: Duration::from_secs(10),
            idle_timeout: Duration::from_secs(120),
            mailbox_per_key: 64,
            mailbox_per_room: 2048,
            mail_ttl: Duration::from_secs(7 * 24 * 3600),
        }
    }
}

struct Peer {
    tx: mpsc::Sender<Message>,
    conn: u64,
}

/// One held envelope: the sender's key and the opaque data, exactly as the send frame carried them.
struct Mail {
    from: String,
    data: String,
    at: Instant,
}

#[derive(Default)]
struct State {
    rooms: HashMap<String, HashMap<String, Peer>>,
    /// The mailbox: `(room, key)` -> the sealed envelopes that key is owed, oldest first.
    mail: HashMap<(String, String), std::collections::VecDeque<Mail>>,
    next_conn: u64,
    connections: usize,
}

type Shared = Arc<Mutex<State>>;

fn lock(s: &Shared) -> std::sync::MutexGuard<'_, State> {
    s.lock().unwrap_or_else(|e| e.into_inner())
}

fn json(m: &FromRelay) -> Message {
    Message::text(serde_json::to_string(m).unwrap_or_default())
}

/// Accept connections until the listener fails.
pub async fn serve(listener: TcpListener, cfg: Config) -> std::io::Result<()> {
    let state: Shared = Arc::default();
    loop {
        let (stream, _) = listener.accept().await?;
        {
            let mut st = lock(&state);
            if st.connections >= cfg.max_connections {
                continue;
            }
            st.connections += 1;
        }
        let st = state.clone();
        tokio::spawn(async move {
            let _ = stream.set_nodelay(true);
            handle(stream, st.clone(), cfg).await;
            lock(&st).connections -= 1;
        });
    }
}

/// The envelopes `key` is owed in `room`, with expired ones dropped. Emptied boxes leave the map.
fn drain_mail(s: &mut State, room: &str, key: &str, cfg: &Config) -> Vec<Mail> {
    let box_ = (room.to_string(), key.to_string());
    let Some(mut q) = s.mail.remove(&box_) else {
        return vec![];
    };
    while q.front().is_some_and(|m| m.at.elapsed() > cfg.mail_ttl) {
        q.pop_front();
    }
    q.into()
}

/// Register `key` in `room`; returns the envelopes the mailbox held for it. A newer connection for the same
/// key replaces the older one.
fn join(
    st: &Shared,
    room: &str,
    key: &str,
    tx: mpsc::Sender<Message>,
    cfg: &Config,
) -> Result<(u64, Vec<String>, Vec<Mail>), &'static str> {
    let mut s = lock(st);
    let conn = s.next_conn;
    s.next_conn += 1;
    let rooms = s.rooms.len();
    if !s.rooms.contains_key(room) && rooms >= cfg.max_rooms {
        return Err("too_many_rooms");
    }
    let r = s.rooms.entry(room.to_string()).or_default();
    if !r.contains_key(key) && r.len() >= cfg.max_peers_per_room {
        return Err("room_full");
    }
    let peers: Vec<String> = r.keys().filter(|k| *k != key).cloned().collect();
    let up = json(&FromRelay::Peer {
        key: key.into(),
        up: true,
    });
    for (k, p) in r.iter() {
        if k != key {
            let _ = p.tx.try_send(up.clone());
        }
    }
    r.insert(key.to_string(), Peer { tx, conn });
    let owed = drain_mail(&mut s, room, key, cfg);
    Ok((conn, peers, owed))
}

fn leave(st: &Shared, room: &str, key: &str, conn: u64) {
    let mut s = lock(st);
    let Some(r) = s.rooms.get_mut(room) else {
        return;
    };
    if r.get(key).is_some_and(|p| p.conn == conn) {
        r.remove(key);
        let down = json(&FromRelay::Peer {
            key: key.into(),
            up: false,
        });
        for p in r.values() {
            let _ = p.tx.try_send(down.clone());
        }
    }
    if r.is_empty() {
        s.rooms.remove(room);
    }
}

fn forward(st: &Shared, room: &str, from: &str, to: Option<&str>, data: String, cfg: &Config) {
    let msg = json(&FromRelay::Recv {
        from: from.into(),
        data: data.clone(),
    });
    let mut s = lock(st);
    let Some(r) = s.rooms.get(room) else {
        return;
    };
    match to {
        Some(k) => {
            if let Some(p) = r.get(k) {
                let _ = p.tx.try_send(msg);
                return;
            }
            // Offline: the blind mailbox holds the sealed envelope until the key's next join (S10). Mail to a
            // key never in the room still waits for it — only members' keys ever send, and the bytes stay
            // unread here either way.
            let room_full = s
                .mail
                .iter()
                .filter(|((rm, _), _)| rm == room)
                .map(|(_, q)| q.len())
                .sum::<usize>()
                >= cfg.mailbox_per_room;
            let full = {
                let box_ = (room.to_string(), k.to_string());
                let q = s.mail.entry(box_).or_default();
                while q.front().is_some_and(|m| m.at.elapsed() > cfg.mail_ttl) {
                    q.pop_front();
                }
                if q.len() >= cfg.mailbox_per_key || room_full {
                    true
                } else {
                    q.push_back(Mail {
                        from: from.into(),
                        data,
                        at: Instant::now(),
                    });
                    false
                }
            };
            if full {
                if let Some(p) = s.rooms.get(room).and_then(|r| r.get(from)) {
                    let _ = p.tx.try_send(json(&FromRelay::Error {
                        code: "mailbox_full".into(),
                    }));
                }
            }
        }
        None => {
            for (k, p) in r {
                if k != from {
                    let _ = p.tx.try_send(msg.clone());
                }
            }
        }
    }
}

async fn handle(stream: TcpStream, st: Shared, cfg: Config) {
    let ws_cfg = WebSocketConfig::default()
        .max_message_size(Some(MAX_FRAME))
        .max_frame_size(Some(MAX_FRAME));
    let upgrade = tokio_tungstenite::accept_async_with_config(stream, Some(ws_cfg));
    let Ok(Ok(ws)) = tokio::time::timeout(cfg.handshake_timeout, upgrade).await else {
        return;
    };
    let (mut sink, mut stream) = ws.split();
    let mut nonce = [0u8; 16];
    if getrandom::fill(&mut nonce).is_err() {
        return;
    }
    let nonce = hex(&nonce);
    let challenge = FromRelay::Challenge {
        nonce: nonce.clone(),
        proto: PROTO.into(),
    };
    if sink.send(json(&challenge)).await.is_err() {
        return;
    }
    let first = tokio::time::timeout(cfg.hello_timeout, stream.next()).await;
    let hello = match first {
        Ok(Some(Ok(Message::Text(t)))) => serde_json::from_str::<ToRelay>(t.as_str()).ok(),
        _ => None,
    };
    let Some(ToRelay::Hello { room, key, sig }) = hello else {
        let _ = sink
            .send(json(&FromRelay::Error {
                code: "hello".into(),
            }))
            .await;
        return;
    };
    if !valid_room(&room) || !verify_hello(&room, &key, &sig, &nonce) {
        let _ = sink
            .send(json(&FromRelay::Error {
                code: "auth".into(),
            }))
            .await;
        return;
    }
    let (tx, mut rx) = mpsc::channel::<Message>(cfg.queue.max(1));
    let (conn, peers, owed) = match join(&st, &room, &key, tx.clone(), &cfg) {
        Ok(x) => x,
        Err(code) => {
            let _ = sink
                .send(json(&FromRelay::Error { code: code.into() }))
                .await;
            return;
        }
    };
    if sink.send(json(&FromRelay::Ready { peers })).await.is_err() {
        leave(&st, &room, &key, conn);
        return;
    }
    // The mailbox pays out first: everything the key was owed goes down the same queue live frames use.
    for m in owed {
        let _ = tx
            .try_send(json(&FromRelay::Recv {
                from: m.from,
                data: m.data,
            }))
            .ok();
    }
    drop(tx); // a live clone here would keep a replaced connection's writer open
    let writer = tokio::spawn(async move {
        while let Some(m) = rx.recv().await {
            if sink.send(m).await.is_err() {
                break;
            }
        }
        let _ = sink.close().await;
    });
    let rate = f64::from(cfg.frames_per_sec.max(1));
    let (mut tokens, mut at) = (rate * 2.0, Instant::now());
    loop {
        let next = tokio::time::timeout(cfg.idle_timeout, stream.next()).await;
        let msg = match next {
            Ok(Some(Ok(m))) => m,
            _ => break,
        };
        let text = match msg {
            Message::Text(t) => t,
            Message::Close(_) => break,
            _ => continue,
        };
        let now = Instant::now();
        tokens = (tokens + now.duration_since(at).as_secs_f64() * rate).min(rate * 2.0);
        at = now;
        if tokens < 1.0 {
            // Over the rate: dropped (the sender's session resends what matters).
            continue;
        }
        tokens -= 1.0;
        match serde_json::from_str::<ToRelay>(text.as_str()) {
            Ok(ToRelay::Send { to, data }) => forward(&st, &room, &key, to.as_deref(), data, &cfg),
            Ok(ToRelay::Ping) => {}
            _ => {}
        }
    }
    leave(&st, &room, &key, conn);
    // The room no longer holds this connection's sender; once forwards in flight drain, the writer ends.
    writer.abort();
}
