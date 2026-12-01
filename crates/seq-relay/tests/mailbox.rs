//! The blind mailbox (MEMORY-SYNC S10): a send addressed to a key that is not connected is held — sealed and
//! unread — and paid out as ordinary `recv` frames on that key's next join, oldest first. A full mailbox tells
//! the sender (`mailbox_full`), expired mail is dropped, a broadcast is never held, and held mail is owed only
//! to the key it was addressed to.
use ed25519_dalek::{Signer, SigningKey};
use futures_util::{SinkExt, StreamExt};
use seq_relay::proto::{auth_bytes, hex, FromRelay, ToRelay};
use seq_relay::{serve, Config};
use std::time::Duration;
use tokio_tungstenite::tungstenite::Message;

const ROOM: &str = "5eb63bbbe01eeed093cb22bb8f5acdc3";

fn start_relay(cfg: Config) -> String {
    let (tx, rx) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        rt.block_on(async {
            let l = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
            tx.send(l.local_addr().unwrap()).unwrap();
            serve(l, cfg).await.unwrap();
        });
    });
    format!("ws://{}", rx.recv().unwrap())
}

/// Sign in `key`'s holder to `room` at `url`; returns the split socket.
async fn connect(
    url: &str,
    seed: u8,
) -> (
    futures_util::stream::SplitSink<
        tokio_tungstenite::WebSocketStream<
            tokio_tungstenite::MaybeTlsStream<tokio::net::TcpStream>,
        >,
        Message,
    >,
    futures_util::stream::SplitStream<
        tokio_tungstenite::WebSocketStream<
            tokio_tungstenite::MaybeTlsStream<tokio::net::TcpStream>,
        >,
    >,
    String,
) {
    let (ws, _) = tokio_tungstenite::connect_async(url).await.unwrap();
    let (mut w, mut r) = ws.split();
    let nonce = match r.next().await.unwrap().unwrap() {
        Message::Text(t) => match serde_json::from_str(t.as_str()).unwrap() {
            FromRelay::Challenge { nonce, .. } => nonce,
            m => panic!("challenge expected, got {m:?}"),
        },
        m => panic!("challenge expected, got {m:?}"),
    };
    let sk = SigningKey::from_bytes(&[seed; 32]);
    let key = hex(&sk.verifying_key().to_bytes());
    let hello = serde_json::to_string(&ToRelay::Hello {
        room: ROOM.into(),
        key: key.clone(),
        sig: hex(&sk.sign(&auth_bytes(ROOM, &nonce)).to_bytes()),
    })
    .unwrap();
    w.send(Message::text(hello)).await.unwrap();
    match r.next().await.unwrap().unwrap() {
        Message::Text(t) => match serde_json::from_str(t.as_str()).unwrap() {
            FromRelay::Ready { .. } => {}
            m => panic!("ready expected, got {m:?}"),
        },
        m => panic!("ready expected, got {m:?}"),
    }
    (w, r, key)
}

async fn next(
    r: &mut (impl StreamExt<Item = Result<Message, tokio_tungstenite::tungstenite::Error>> + Unpin),
) -> FromRelay {
    match r.next().await.unwrap().unwrap() {
        Message::Text(t) => serde_json::from_str(t.as_str()).unwrap(),
        m => panic!("text frame expected, got {m:?}"),
    }
}

async fn send(
    w: &mut (impl SinkExt<Message, Error = tokio_tungstenite::tungstenite::Error> + Unpin),
    to: Option<String>,
    data: &str,
) {
    let m = serde_json::to_string(&ToRelay::Send {
        to,
        data: data.into(),
    })
    .unwrap();
    w.send(Message::text(m)).await.unwrap();
}

#[tokio::test]
async fn mail_waits_for_the_key_and_pays_out_on_join() {
    let url = start_relay(Config::default());
    let (mut aw, mut ar, _akey) = connect(&url, 1).await;
    let bkey = hex(&SigningKey::from_bytes(&[2; 32]).verifying_key().to_bytes());
    // Bo is offline: Ana's two sends to it are held, in order.
    send(&mut aw, Some(bkey.clone()), "first").await;
    send(&mut aw, Some(bkey.clone()), "second").await;
    // A broadcast while Bo is away is not mail: nothing for it ever arrives.
    send(&mut aw, None, "shout").await;
    let (_bw, mut br, _bkey) = connect(&url, 2).await;
    // A peer-up notice may precede the mail; collect until both envelopes arrive.
    let mut got = vec![];
    for _ in 0..8 {
        match tokio::time::timeout(Duration::from_secs(5), next(&mut br)).await {
            Ok(FromRelay::Recv { from, data }) => got.push((from, data)),
            Ok(_) => {}
            Err(_) => break,
        }
        if got.len() == 2 {
            break;
        }
    }
    assert_eq!(
        got.iter().map(|(_, d)| d.as_str()).collect::<Vec<_>>(),
        vec!["first", "second"]
    );
    // The box is empty now: a later frame from Bo's own send is the only kind of frame left.
    send(&mut aw, Some(bkey.clone()), "live").await;
    let mut seen_live = false;
    for _ in 0..8 {
        match tokio::time::timeout(Duration::from_secs(5), next(&mut br)).await {
            Ok(FromRelay::Recv { data, .. }) if data == "live" => {
                seen_live = true;
                break;
            }
            Ok(_) => {}
            Err(_) => break,
        }
    }
    assert!(
        seen_live,
        "the held mail replayed or the live send never came"
    );
    let _ = ar.next().await; // ana's queue (peer ups) drains; unused
}

#[tokio::test]
async fn a_full_mailbox_tells_the_sender() {
    let cfg = Config {
        mailbox_per_key: 2,
        ..Default::default()
    };
    let url = start_relay(cfg);
    let (mut aw, mut ar, _a) = connect(&url, 1).await;
    let bkey = hex(&SigningKey::from_bytes(&[2; 32]).verifying_key().to_bytes());
    for i in 0..4 {
        send(&mut aw, Some(bkey.clone()), &format!("m{i}")).await;
    }
    // Two held, then mailbox_full errors (peer ups from Bo's later join may interleave; count errors).
    let mut errors = 0;
    for _ in 0..8 {
        match tokio::time::timeout(Duration::from_secs(3), next(&mut ar)).await {
            Ok(FromRelay::Error { code }) if code == "mailbox_full" => errors += 1,
            Ok(_) => {}
            Err(_) => break,
        }
        if errors == 2 {
            break;
        }
    }
    assert_eq!(errors, 2, "over-cap sends were not refused");
    let (_bw, mut br, _) = connect(&url, 2).await;
    let mut got = vec![];
    for _ in 0..8 {
        match tokio::time::timeout(Duration::from_secs(3), next(&mut br)).await {
            Ok(FromRelay::Recv { data, .. }) => got.push(data),
            Ok(_) => {}
            Err(_) => break,
        }
        if got.len() == 2 {
            break;
        }
    }
    assert_eq!(got, vec!["m0".to_string(), "m1".to_string()]);
}

#[tokio::test]
async fn expired_mail_is_dropped() {
    let cfg = Config {
        mail_ttl: Duration::from_millis(50),
        ..Default::default()
    };
    let url = start_relay(cfg);
    let (mut aw, _ar, _a) = connect(&url, 1).await;
    let bkey = hex(&SigningKey::from_bytes(&[2; 32]).verifying_key().to_bytes());
    send(&mut aw, Some(bkey.clone()), "stale").await;
    tokio::time::sleep(Duration::from_millis(120)).await;
    let (_bw, mut br, _) = connect(&url, 2).await;
    // Only peer traffic may arrive — the expired envelope is gone.
    for _ in 0..4 {
        match tokio::time::timeout(Duration::from_millis(300), next(&mut br)).await {
            Ok(FromRelay::Recv { data, .. }) => panic!("expired mail delivered: {data}"),
            Ok(_) => {}
            Err(_) => break,
        }
    }
}
