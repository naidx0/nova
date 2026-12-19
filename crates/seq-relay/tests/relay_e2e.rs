//! Two machines chat through a real relay on localhost: each has a WebSocket to the relay, the relay sits in between
//! and forwards signed envelopes it cannot forge. Loopback only; no other network, account or token.
use ed25519_dalek::{Signer, SigningKey};
use futures_util::{SinkExt, StreamExt};
use seq_peer::id::Identity;
use seq_peer::member::{MemberEvent, MemberSession};
use seq_peer::prompt::VecSink;
use seq_peer::roster::{invite_hash, MemberOp};
use seq_peer::transport::{LinkStatus, Transport};
use seq_peer::ws::{WsOptions, WsTransport};
use seq_peer::{ChatSpec, Consent, HostEvent, HostSession, Policy};
use seq_relay::proto::{auth_bytes, hex, FromRelay, ToRelay};
use seq_relay::{serve, Config};
use sequence_core::group::{AgentOrigin, ChatMember};
use sequence_core::AgentEvent;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
use tokio_tungstenite::tungstenite::Message;

const ROOM: &str = "5eb63bbbe01eeed093cb22bb8f5acdc3";

fn now() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_millis() as i64
}

/// A relay on 127.0.0.1 with an OS-chosen port, on its own thread.
fn start_relay() -> String {
    let (tx, rx) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        rt.block_on(async {
            let l = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
            tx.send(l.local_addr().unwrap()).unwrap();
            serve(l, Config::default()).await.unwrap();
        });
    });
    format!("ws://{}", rx.recv().unwrap())
}

struct Machine {
    t: WsTransport,
    sink: VecSink,
}

fn online(t: &WsTransport) {
    let end = Instant::now() + Duration::from_secs(10);
    while t.status() != LinkStatus::Online {
        assert!(Instant::now() < end, "never came online");
        std::thread::sleep(Duration::from_millis(5));
    }
}

type Members<'a, 'b> = [(&'a mut MemberSession, &'b mut Machine)];

/// Pump host and members until `done` says so (at most 15 s).
fn spin(
    host: &mut HostSession,
    hm: &mut Machine,
    members: &mut Members,
    what: &str,
    mut done: impl FnMut(&mut HostSession, &mut Machine, &mut Members) -> bool,
) {
    let end = Instant::now() + Duration::from_secs(15);
    loop {
        host.pump(&mut hm.t, &mut hm.sink, now());
        for (s, m) in members.iter_mut() {
            s.pump(&mut m.t, &mut m.sink, now());
        }
        if done(host, hm, members) {
            return;
        }
        assert!(Instant::now() < end, "timed out waiting for: {what}");
        std::thread::sleep(Duration::from_millis(3));
    }
}

fn texts(evs: &[MemberEvent]) -> Vec<String> {
    evs.iter()
        .filter_map(|e| match e {
            MemberEvent::Message { text, .. } => Some(text.clone()),
            _ => None,
        })
        .collect()
}

#[test]
fn two_machines_behind_a_relay_join_prompt_stream_and_resume() {
    let url = start_relay();
    let alex = Identity::from_seed(&[11; 32]);
    let ana_id = Identity::from_seed(&[12; 32]);
    let mut host = HostSession::open(
        alex.clone(),
        &Consent::acknowledge(&alex, now()),
        ChatSpec::new("c-relay", "Editor", "alex", "Alex"),
        Policy::allow_prompts(),
        now(),
    )
    .unwrap();
    host.local_op(
        MemberOp::AddAgent {
            member: ChatMember::agent(
                "claude",
                "Claude",
                "claude",
                AgentOrigin::AddedBy { by: "alex".into() },
            ),
            attribution: None,
        },
        now(),
    )
    .unwrap();
    host.local_op(
        MemberOp::Invite {
            code_hash: invite_hash("join-me"),
            expires_at: now() + 3_600_000,
            // An invite waits for a yes unless it is auto-accept; this test is about
            // what happens after the join, so its invite is auto-accept.
            auto_accept: true,
        },
        now(),
    )
    .unwrap();
    let mut hm = Machine {
        t: WsTransport::connect(&url, ROOM, &alex, WsOptions::default()).unwrap(),
        sink: VecSink::default(),
    };
    online(&hm.t);
    let mut ana = MemberSession::new(
        ana_id.clone(),
        "ana",
        "Ana",
        "c-relay",
        alex.key(),
        Some("join-me".into()),
        Policy::default(),
    );
    let mut am = Machine {
        t: WsTransport::connect(&url, ROOM, &ana_id, WsOptions::default()).unwrap(),
        sink: VecSink::default(),
    };

    // Join with the invite.
    spin(
        &mut host,
        &mut hm,
        &mut [(&mut ana, &mut am)],
        "the friend joins",
        |h, _, _| h.roster().person("ana").is_some(),
    );
    spin(
        &mut host,
        &mut hm,
        &mut [(&mut ana, &mut am)],
        "the friend has the roster",
        |_, _, m| m[0].0.roster().is_some_and(|r| r.person("ana").is_some()),
    );

    // Her message prompts the owner's agent on the owner's machine and plan.
    ana.send_text(
        "@claude can you look at the failing test?",
        &["claude".to_string()],
        now(),
    )
    .unwrap();
    spin(
        &mut host,
        &mut hm,
        &mut [(&mut ana, &mut am)],
        "the prompt reaches the host",
        |_, h, _| !h.sink.0.is_empty(),
    );
    let p = hm.sink.0[0].clone();
    assert_eq!(
        (p.agent.as_str(), p.from.as_str(), p.billed_to.as_str()),
        ("claude", "ana", "alex")
    );
    assert!(p.text.contains("<peer-message") && p.text.contains("failing test"));

    // The owner's agent answers as a stream; she sees every word once.
    let mut want = String::new();
    for i in 0..120 {
        let w = format!("w{i} ");
        want.push_str(&w);
        host.agent_event(
            "r1",
            "claude",
            AgentEvent::Text {
                delta: w,
                phase: None,
            },
            now(),
        )
        .unwrap();
        host.pump(&mut hm.t, &mut hm.sink, now());
        ana.pump(&mut am.t, &mut am.sink, now());
    }
    host.agent_done("r1");
    spin(
        &mut host,
        &mut hm,
        &mut [(&mut ana, &mut am)],
        "the stream finishes",
        |_, _, m| m[0].0.stream("r1").is_some_and(|r| r.finished()),
    );
    assert_eq!(ana.stream("r1").unwrap().text(), want);

    // She drops off; the chat goes on; she comes back and gets exactly what she missed.
    ana.take_events();
    drop(am);
    // Let the relay tell the host she is gone.
    for _ in 0..60 {
        host.pump(&mut hm.t, &mut hm.sink, now());
        std::thread::sleep(Duration::from_millis(5));
    }
    for t in [
        "while you were away 1",
        "while you were away 2",
        "while you were away 3",
    ] {
        host.local_text(t, &[], &mut hm.sink, now()).unwrap();
        host.pump(&mut hm.t, &mut hm.sink, now());
    }
    let mut am = Machine {
        t: WsTransport::connect(&url, ROOM, &ana_id, WsOptions::default()).unwrap(),
        sink: VecSink::default(),
    };
    let mut seen = vec![];
    spin(
        &mut host,
        &mut hm,
        &mut [(&mut ana, &mut am)],
        "she catches up",
        |_, _, m| {
            seen.extend(texts(&m[0].0.take_events()));
            seen.iter()
                .filter(|t| t.starts_with("while you were away"))
                .count()
                >= 3
        },
    );
    std::thread::sleep(Duration::from_millis(200));
    host.pump(&mut hm.t, &mut hm.sink, now());
    ana.pump(&mut am.t, &mut am.sink, now());
    seen.extend(texts(&ana.take_events()));
    let away: Vec<&String> = seen
        .iter()
        .filter(|t| t.starts_with("while you were away"))
        .collect();
    assert_eq!(
        away,
        [
            "while you were away 1",
            "while you were away 2",
            "while you were away 3"
        ],
        "each once, in order"
    );

    // A stranger who only knows the room id is held as a join request and can prompt nothing.
    let eve_id = Identity::from_seed(&[13; 32]);
    let mut eve = MemberSession::new(
        eve_id.clone(),
        "eve",
        "Eve",
        "c-relay",
        alex.key(),
        None,
        Policy::default(),
    );
    let mut em = Machine {
        t: WsTransport::connect(&url, ROOM, &eve_id, WsOptions::default()).unwrap(),
        sink: VecSink::default(),
    };
    host.take_events();
    let mut asked = false;
    spin(
        &mut host,
        &mut hm,
        &mut [(&mut ana, &mut am), (&mut eve, &mut em)],
        "the stranger is held",
        |h, _, _| {
            asked |= h
                .take_events()
                .iter()
                .any(|e| matches!(e, HostEvent::JoinRequest { id, .. } if id == "eve"));
            asked
        },
    );
    assert!(eve.roster().is_none());
    assert_eq!(hm.sink.0.len(), 1, "no new prompt ran");
}

// The relay on its own, with raw clients.

type Ws =
    tokio_tungstenite::WebSocketStream<tokio_tungstenite::MaybeTlsStream<tokio::net::TcpStream>>;
type Tx = futures_util::stream::SplitSink<Ws, Message>;
type Rx = futures_util::stream::SplitStream<Ws>;

async fn raw(url: &str) -> (Tx, Rx, String) {
    let (ws, _) = tokio_tungstenite::connect_async(url).await.unwrap();
    let (sink, mut stream) = ws.split();
    let Some(Ok(Message::Text(t))) = stream.next().await else {
        panic!("no challenge")
    };
    let FromRelay::Challenge { nonce, .. } = serde_json::from_str(t.as_str()).unwrap() else {
        panic!("{t}")
    };
    (sink, stream, nonce)
}

fn hello(sk: &SigningKey, room: &str, nonce: &str) -> Message {
    let h = ToRelay::Hello {
        room: room.into(),
        key: hex(&sk.verifying_key().to_bytes()),
        sig: hex(&sk.sign(&auth_bytes(room, nonce)).to_bytes()),
    };
    Message::text(serde_json::to_string(&h).unwrap())
}

async fn next_frame(s: &mut Rx, ms: u64) -> Option<FromRelay> {
    match tokio::time::timeout(Duration::from_millis(ms), s.next()).await {
        Ok(Some(Ok(Message::Text(t)))) => serde_json::from_str(t.as_str()).ok(),
        _ => None,
    }
}

async fn local_relay() -> String {
    let l = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("ws://{}", l.local_addr().unwrap());
    tokio::spawn(serve(l, Config::default()));
    url
}

#[tokio::test]
async fn a_hello_with_a_wrong_signature_or_room_is_refused() {
    let url = local_relay().await;
    let sk = SigningKey::from_bytes(&[1; 32]);
    let (mut s, mut r, nonce) = raw(&url).await;
    // Signed for another nonce: a replay.
    s.send(hello(&sk, ROOM, &format!("{nonce}x")))
        .await
        .unwrap();
    assert_eq!(
        next_frame(&mut r, 2000).await,
        Some(FromRelay::Error {
            code: "auth".into()
        })
    );
    let (mut s, mut r, nonce) = raw(&url).await;
    s.send(hello(&sk, "short", &nonce)).await.unwrap();
    assert_eq!(
        next_frame(&mut r, 2000).await,
        Some(FromRelay::Error {
            code: "auth".into()
        })
    );
    // Positive control: the right signature joins.
    let (mut s, mut r, nonce) = raw(&url).await;
    s.send(hello(&sk, ROOM, &nonce)).await.unwrap();
    assert_eq!(
        next_frame(&mut r, 2000).await,
        Some(FromRelay::Ready { peers: vec![] })
    );
}

#[tokio::test]
async fn frames_reach_only_the_key_they_name_and_never_another_room() {
    let url = local_relay().await;
    let keys: Vec<SigningKey> = (1..=4).map(|n| SigningKey::from_bytes(&[n; 32])).collect();
    let hexk = |i: usize| hex(&keys[i].verifying_key().to_bytes());
    let other_room = "ab".repeat(16);
    let mut conns = vec![];
    for (i, k) in keys.iter().enumerate() {
        let (mut s, mut r, nonce) = raw(&url).await;
        let room = if i == 3 { other_room.as_str() } else { ROOM };
        s.send(hello(k, room, &nonce)).await.unwrap();
        assert!(matches!(
            next_frame(&mut r, 2000).await,
            Some(FromRelay::Ready { .. })
        ));
        conns.push((s, r));
    }
    // Drain the "peer up" notices.
    for (_, r) in conns.iter_mut() {
        while next_frame(r, 150).await.is_some() {}
    }
    let send = |to: Option<String>, data: &str| {
        Message::text(
            serde_json::to_string(&ToRelay::Send {
                to,
                data: data.into(),
            })
            .unwrap(),
        )
    };
    conns[0].0.send(send(Some(hexk(1)), "for b")).await.unwrap();
    assert_eq!(
        next_frame(&mut conns[1].1, 2000).await,
        Some(FromRelay::Recv {
            from: hexk(0),
            data: "for b".into()
        })
    );
    assert_eq!(
        next_frame(&mut conns[2].1, 300).await,
        None,
        "c does not see b's frame"
    );
    conns[0].0.send(send(None, "for the room")).await.unwrap();
    for i in [1, 2] {
        assert_eq!(
            next_frame(&mut conns[i].1, 2000).await,
            Some(FromRelay::Recv {
                from: hexk(0),
                data: "for the room".into()
            })
        );
    }
    assert_eq!(
        next_frame(&mut conns[0].1, 300).await,
        None,
        "not echoed to the sender"
    );
    assert_eq!(
        next_frame(&mut conns[3].1, 300).await,
        None,
        "another room hears nothing"
    );
    // A key in another room cannot be reached from this one.
    conns[0]
        .0
        .send(send(Some(hexk(3)), "across rooms"))
        .await
        .unwrap();
    assert_eq!(next_frame(&mut conns[3].1, 300).await, None);
}

#[tokio::test]
async fn a_newer_connection_for_a_key_replaces_the_old_and_peers_hear_it() {
    let url = local_relay().await;
    let a = SigningKey::from_bytes(&[7; 32]);
    let b = SigningKey::from_bytes(&[8; 32]);
    let (mut sa, mut ra, n) = raw(&url).await;
    sa.send(hello(&a, ROOM, &n)).await.unwrap();
    next_frame(&mut ra, 2000).await.unwrap();
    let (mut sb, mut rb, n) = raw(&url).await;
    sb.send(hello(&b, ROOM, &n)).await.unwrap();
    assert_eq!(
        next_frame(&mut rb, 2000).await,
        Some(FromRelay::Ready {
            peers: vec![hex(&a.verifying_key().to_bytes())]
        })
    );
    assert_eq!(
        next_frame(&mut ra, 2000).await,
        Some(FromRelay::Peer {
            key: hex(&b.verifying_key().to_bytes()),
            up: true
        })
    );
    // b connects again: the old b is closed, a hears b come up again (not go down).
    let (mut sb2, mut rb2, n) = raw(&url).await;
    sb2.send(hello(&b, ROOM, &n)).await.unwrap();
    next_frame(&mut rb2, 2000).await.unwrap();
    let send = Message::text(
        serde_json::to_string(&ToRelay::Send {
            to: Some(hex(&b.verifying_key().to_bytes())),
            data: "hi".into(),
        })
        .unwrap(),
    );
    sa.send(send).await.unwrap();
    let mut got_new = false;
    for _ in 0..5 {
        if let Some(FromRelay::Recv { data, .. }) = next_frame(&mut rb2, 500).await {
            got_new = data == "hi";
            break;
        }
    }
    assert!(got_new, "frames go to the newest connection");
    // The old connection gets nothing more and is closed by the relay.
    let mut old_closed = false;
    for _ in 0..10 {
        match tokio::time::timeout(Duration::from_millis(300), rb.next()).await {
            Ok(None) | Ok(Some(Err(_))) | Ok(Some(Ok(Message::Close(_)))) => {
                old_closed = true;
                break;
            }
            Ok(Some(Ok(Message::Text(t)))) => {
                assert!(!t.as_str().contains("\"recv\""), "old connection got {t}")
            }
            _ => {}
        }
    }
    assert!(old_closed);
}
