//! Slice 4: the client speaks TLS to a relay behind a TLS front (what Caddy does in a deployment), with a test CA made
//! in the test. Taps on both sides of the front show what the network sees (TLS records) and what the relay sees (the
//! WebSocket frames inside). Loopback only; no other network, account or token.
use seq_peer::id::Identity;
use seq_peer::member::{MemberEvent, MemberSession};
use seq_peer::prompt::VecSink;
use seq_peer::roster::{invite_hash, MemberOp};
use seq_peer::transport::{LinkStatus, Transport};
use seq_peer::ws::{WsOptions, WsTransport};
use seq_peer::{ChatSpec, Consent, HostSession, Policy};
use seq_relay::{serve, Config};
use sequence_core::group::{AgentOrigin, ChatMember};
use std::net::SocketAddr;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};

const ROOM: &str = "6fa1c0ffee6fa1c0ffee6fa1c0ffee00";

fn now() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_millis() as i64
}

type Rec = Arc<Mutex<Vec<u8>>>;

/// What one side of a proxy saw, both directions.
#[derive(Default, Clone)]
struct Tap {
    up: Rec,
    down: Rec,
}

impl Tap {
    fn all(&self) -> Vec<u8> {
        let mut v = self.up.lock().unwrap().clone();
        v.extend(self.down.lock().unwrap().iter());
        v
    }
    fn down_text(&self) -> String {
        String::from_utf8_lossy(&self.down.lock().unwrap()).into_owned()
    }
}

fn contains(hay: &[u8], needle: &[u8]) -> bool {
    hay.windows(needle.len()).any(|w| w == needle)
}

async fn pipe<R: AsyncRead + Unpin, W: AsyncWrite + Unpin>(mut r: R, mut w: W, rec: Rec) {
    let mut buf = vec![0u8; 16 * 1024];
    loop {
        let n = match r.read(&mut buf).await {
            Ok(0) | Err(_) => break,
            Ok(n) => n,
        };
        rec.lock().unwrap().extend_from_slice(&buf[..n]);
        if w.write_all(&buf[..n]).await.is_err() {
            break;
        }
    }
    let _ = w.shutdown().await;
}

/// A certificate authority made for this test, and a server certificate it signed for `names`.
struct Pki {
    ca_der: Vec<u8>,
    cert_der: Vec<u8>,
    key_der: Vec<u8>,
}

fn pki(names: &[&str]) -> Pki {
    use rcgen::{
        BasicConstraints, CertificateParams, DnType, ExtendedKeyUsagePurpose, IsCa, Issuer,
        KeyPair, KeyUsagePurpose,
    };
    let ca_key = KeyPair::generate().unwrap();
    let mut ca = CertificateParams::new(Vec::<String>::new()).unwrap();
    ca.is_ca = IsCa::Ca(BasicConstraints::Unconstrained);
    ca.distinguished_name
        .push(DnType::CommonName, "Sequence test CA");
    ca.key_usages = vec![
        KeyUsagePurpose::KeyCertSign,
        KeyUsagePurpose::CrlSign,
        KeyUsagePurpose::DigitalSignature,
    ];
    let ca_cert = ca.self_signed(&ca_key).unwrap();
    let issuer = Issuer::from_params(&ca, &ca_key);
    let key = KeyPair::generate().unwrap();
    let mut leaf =
        CertificateParams::new(names.iter().map(|s| s.to_string()).collect::<Vec<_>>()).unwrap();
    leaf.extended_key_usages = vec![ExtendedKeyUsagePurpose::ServerAuth];
    let cert = leaf.signed_by(&key, &issuer).unwrap();
    Pki {
        ca_der: ca_cert.der().to_vec(),
        cert_der: cert.der().to_vec(),
        key_der: key.serialize_der(),
    }
}

fn acceptor(p: &Pki) -> tokio_rustls::TlsAcceptor {
    use rustls::pki_types::{CertificateDer, PrivateKeyDer, PrivatePkcs8KeyDer};
    let provider = Arc::new(rustls::crypto::ring::default_provider());
    let cfg = rustls::ServerConfig::builder_with_provider(provider)
        .with_protocol_versions(&[&rustls::version::TLS13])
        .unwrap()
        .with_no_client_auth()
        .with_single_cert(
            vec![CertificateDer::from(p.cert_der.clone())],
            PrivateKeyDer::Pkcs8(PrivatePkcs8KeyDer::from(p.key_der.clone())),
        )
        .unwrap();
    tokio_rustls::TlsAcceptor::from(Arc::new(cfg))
}

struct Net {
    /// The address clients use (the raw tap in front of the TLS front), or the plain relay.
    front: SocketAddr,
    relay: SocketAddr,
    /// Between a client and the TLS front: what anyone on the network sees.
    wire: Tap,
    /// Between the TLS front and the relay: what the relay sees.
    relay_side: Tap,
}

/// relay (plain, loopback) <- TLS front (records what the relay gets) <- raw tap (records the TLS records).
fn start(p: Option<&Pki>) -> Net {
    let (tx, rx) = std::sync::mpsc::channel();
    let acc = p.map(acceptor);
    std::thread::spawn(move || {
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        rt.block_on(async move {
            let relay = TcpListener::bind("127.0.0.1:0").await.unwrap();
            let relay_addr = relay.local_addr().unwrap();
            tokio::spawn(serve(relay, Config::default()));
            let relay_side = Tap::default();
            let tls = TcpListener::bind("127.0.0.1:0").await.unwrap();
            let tls_addr = tls.local_addr().unwrap();
            let rs = relay_side.clone();
            tokio::spawn(async move {
                loop {
                    let Ok((tcp, _)) = tls.accept().await else {
                        return;
                    };
                    let (acc, rs) = (acc.clone(), rs.clone());
                    tokio::spawn(async move {
                        let Ok(back) = TcpStream::connect(relay_addr).await else {
                            return;
                        };
                        let (br, bw) = back.into_split();
                        match acc {
                            Some(acc) => {
                                let Ok(s) = acc.accept(tcp).await else { return };
                                let (cr, cw) = tokio::io::split(s);
                                tokio::spawn(pipe(cr, bw, rs.up.clone()));
                                pipe(br, cw, rs.down.clone()).await;
                            }
                            None => {
                                let (cr, cw) = tcp.into_split();
                                tokio::spawn(pipe(cr, bw, rs.up.clone()));
                                pipe(br, cw, rs.down.clone()).await;
                            }
                        }
                    });
                }
            });
            let wire = Tap::default();
            let raw = TcpListener::bind("127.0.0.1:0").await.unwrap();
            let raw_addr = raw.local_addr().unwrap();
            let w = wire.clone();
            tokio::spawn(async move {
                loop {
                    let Ok((tcp, _)) = raw.accept().await else {
                        return;
                    };
                    let w = w.clone();
                    tokio::spawn(async move {
                        let Ok(back) = TcpStream::connect(tls_addr).await else {
                            return;
                        };
                        let (cr, cw) = tcp.into_split();
                        let (br, bw) = back.into_split();
                        tokio::spawn(pipe(cr, bw, w.up.clone()));
                        pipe(br, cw, w.down.clone()).await;
                    });
                }
            });
            tx.send(Net {
                front: raw_addr,
                relay: relay_addr,
                wire,
                relay_side,
            })
            .unwrap();
            std::future::pending::<()>().await;
        });
    });
    rx.recv().unwrap()
}

fn team_ca(p: &Pki) -> WsOptions {
    WsOptions {
        system_roots: false,
        extra_roots_der: vec![p.ca_der.clone()],
        ..WsOptions::default()
    }
}

fn wait_online(t: &WsTransport) {
    let end = Instant::now() + Duration::from_secs(10);
    while t.status() != LinkStatus::Online {
        assert!(
            Instant::now() < end,
            "never came online: {:?}",
            t.last_error()
        );
        std::thread::sleep(Duration::from_millis(5));
    }
}

/// Stays offline for `ms` and says why. (The addresses are 127.0.0.1: Windows takes about two seconds to refuse a
/// connection to ::1, which `localhost` tries first.)
fn never_online(t: &WsTransport, ms: u64) -> String {
    let end = Instant::now() + Duration::from_millis(ms);
    while Instant::now() < end {
        assert_ne!(t.status(), LinkStatus::Online, "it must not come online");
        std::thread::sleep(Duration::from_millis(10));
    }
    t.last_error().unwrap_or_default()
}

#[test]
fn two_machines_chat_over_tls_and_the_network_sees_only_tls_records() {
    let p = pki(&["localhost", "127.0.0.1"]);
    let net = start(Some(&p));
    let url = format!("wss://localhost:{}", net.front.port());
    let alex = Identity::from_seed(&[11; 32]);
    let ana_id = Identity::from_seed(&[12; 32]);
    let mut host = HostSession::open(
        alex.clone(),
        &Consent::acknowledge(&alex, now()),
        ChatSpec::new("c-tls", "Editor", "alex", "Alex"),
        Policy::default(),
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
            code_hash: invite_hash("join-over-tls"),
            expires_at: now() + 3_600_000,
            // An invite waits for a yes unless it is auto-accept (owner decision Oct 23 2026); this test is about
            // what happens after the join, so its invite is auto-accept.
            auto_accept: true,
        },
        now(),
    )
    .unwrap();
    let mut ht = WsTransport::connect(&url, ROOM, &alex, team_ca(&p)).unwrap();
    let mut hsink = VecSink::default();
    wait_online(&ht);
    let mut ana = MemberSession::new(
        ana_id.clone(),
        "ana",
        "Ana",
        "c-tls",
        alex.key(),
        Some("join-over-tls".into()),
        Policy::default(),
    );
    let mut at = WsTransport::connect(&url, ROOM, &ana_id, team_ca(&p)).unwrap();
    let mut asink = VecSink::default();
    wait_online(&at);
    let mut seen = vec![];
    let mut sent = false;
    let end = Instant::now() + Duration::from_secs(15);
    while hsink.0.is_empty() {
        assert!(Instant::now() < end, "the prompt never arrived");
        host.pump(&mut ht, &mut hsink, now());
        ana.pump(&mut at, &mut asink, now());
        if !sent && ana.roster().is_some_and(|r| r.person("ana").is_some()) {
            ana.send_text(
                "purple elephant: @claude look at the failing test",
                &["claude".to_string()],
                now(),
            )
            .unwrap();
            sent = true;
        }
        seen.extend(ana.take_events());
        std::thread::sleep(Duration::from_millis(3));
    }
    assert_eq!(hsink.0[0].from, "ana");
    assert!(seen
        .iter()
        .any(|e| matches!(e, MemberEvent::Welcome { .. })));
    // Behind the front, the relay sees the WebSocket frames: the challenge and the forwarded envelopes.
    let inside = net.relay_side.down_text();
    assert!(
        inside.contains("challenge"),
        "positive control: the tap works"
    );
    assert!(
        inside.contains("purple elephant"),
        "slice 4 alone: the relay can read envelopes"
    );
    // On the network, between the machines and the front: only TLS records.
    let wire = net.wire.all();
    assert!(wire.len() > 1_000, "traffic went through the tap");
    for needle in [
        &b"purple elephant"[..],
        b"challenge",
        b"\"t\":\"hello\"",
        b"join-over-tls",
        ROOM.as_bytes(),
        alex.key().to_hex().as_bytes(),
    ] {
        assert!(
            !contains(&wire, needle),
            "{} is visible on the wire",
            String::from_utf8_lossy(needle)
        );
    }
    assert_eq!(
        wire[0], 0x16,
        "the first byte on the wire is a TLS handshake record"
    );
}

#[test]
fn a_relay_certificate_nobody_vouches_for_is_refused() {
    let p = pki(&["localhost", "127.0.0.1"]);
    let net = start(Some(&p));
    let id = Identity::from_seed(&[13; 32]);
    // Only the roots this computer trusts: the test CA is not among them.
    let t = WsTransport::connect(
        &format!("wss://127.0.0.1:{}", net.front.port()),
        ROOM,
        &id,
        WsOptions::default(),
    )
    .unwrap();
    let why = never_online(&t, 3_000);
    assert!(
        why.contains("TLS") && why.to_lowercase().contains("certificate"),
        "{why}"
    );
    assert!(net.relay_side.all().is_empty(), "nothing reached the relay");
    // Positive control: the same address with the team's CA comes online.
    let ok = WsTransport::connect(
        &format!("wss://127.0.0.1:{}", net.front.port()),
        ROOM,
        &id,
        team_ca(&p),
    )
    .unwrap();
    wait_online(&ok);
}

#[test]
fn a_certificate_for_another_name_is_refused() {
    let p = pki(&["relay.other.test"]);
    let net = start(Some(&p));
    let id = Identity::from_seed(&[14; 32]);
    let t = WsTransport::connect(
        &format!("wss://127.0.0.1:{}", net.front.port()),
        ROOM,
        &id,
        team_ca(&p),
    )
    .unwrap();
    let why = never_online(&t, 3_000);
    assert!(
        why.contains("TLS") && why.to_lowercase().contains("certificate"),
        "{why}"
    );
    assert!(net.relay_side.all().is_empty());
}

#[test]
fn wss_never_falls_back_to_plain_text() {
    // A plain relay where TLS is expected: the TLS handshake fails, and the client never speaks WebSocket in clear.
    let net = start(None);
    let id = Identity::from_seed(&[15; 32]);
    let p = pki(&["localhost", "127.0.0.1"]);
    let t = WsTransport::connect(
        &format!("wss://127.0.0.1:{}", net.relay.port()),
        ROOM,
        &id,
        team_ca(&p),
    )
    .unwrap();
    let why = never_online(&t, 3_000);
    assert!(!why.is_empty(), "it says why");
    // Plain ws:// to this machine still works (a relay on the same computer, tests).
    let local = WsTransport::connect(
        &format!("ws://127.0.0.1:{}", net.relay.port()),
        ROOM,
        &id,
        WsOptions::default(),
    )
    .unwrap();
    wait_online(&local);
}

#[test]
fn with_sealing_the_relay_sees_routing_ids_and_ciphertext_only() {
    // The same chat as the first test (whose relay side read "purple elephant": the control), now sealed.
    let p = pki(&["localhost", "127.0.0.1"]);
    let net = start(Some(&p));
    let url = format!("wss://127.0.0.1:{}", net.front.port());
    let alex = Identity::from_seed(&[21; 32]);
    let ana_id = Identity::from_seed(&[22; 32]);
    let mut host = HostSession::open(
        alex.clone(),
        &Consent::acknowledge(&alex, now()),
        ChatSpec::new("c-sealed", "Skunkworks", "alex", "Alex"),
        Policy::default(),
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
            code_hash: invite_hash("sealed-invite-code"),
            expires_at: now() + 3_600_000,
            // An invite waits for a yes unless it is auto-accept (owner decision Oct 23 2026); this test is about
            // what happens after the join, so its invite is auto-accept.
            auto_accept: true,
        },
        now(),
    )
    .unwrap();
    let mut ht = seq_peer::ws::connect_sealed(&url, ROOM, &alex, team_ca(&p)).unwrap();
    let mut hsink = VecSink::default();
    wait_online(ht.inner());
    let mut ana = MemberSession::new(
        ana_id.clone(),
        "ana",
        "Ana",
        "c-sealed",
        alex.key(),
        Some("sealed-invite-code".into()),
        Policy::default(),
    );
    let mut at = seq_peer::ws::connect_sealed(&url, ROOM, &ana_id, team_ca(&p)).unwrap();
    let mut asink = VecSink::default();
    wait_online(at.inner());
    let mut sent = false;
    let end = Instant::now() + Duration::from_secs(15);
    while hsink.0.is_empty() {
        assert!(Instant::now() < end, "the prompt never arrived");
        host.pump(&mut ht, &mut hsink, now());
        ana.pump(&mut at, &mut asink, now());
        if !sent && ana.roster().is_some_and(|r| r.person("ana").is_some()) {
            ana.send_text(
                "purple elephant: @claude look at the failing test",
                &["claude".to_string()],
                now(),
            )
            .unwrap();
            sent = true;
        }
        std::thread::sleep(Duration::from_millis(3));
    }
    assert!(
        hsink.0[0].text.contains("purple elephant"),
        "it arrived whole"
    );
    assert!(ht.has_session(&ana_id.key()) && at.has_session(&alex.key()));
    // What the relay forwarded: its own protocol, the routing ids, and sealed frames.
    let relay = net.relay_side.down_text();
    assert!(relay.contains("challenge") && relay.contains("\"t\":\"recv\""));
    assert!(relay.contains(&ana_id.key().to_hex()) && relay.contains(&alex.key().to_hex()));
    assert!(
        relay.contains("\"data\":\"s1."),
        "the data is sealed frames"
    );
    for secret in [
        "purple elephant",
        "failing test",
        "sealed-invite-code",
        "Skunkworks",
        r#"\"name\":\"Ana\""#,
        "c-sealed",
    ] {
        assert!(!relay.contains(secret), "the relay can read {secret:?}");
    }
    // And the network outside the TLS front sees not even the routing ids.
    let wire = net.wire.all();
    assert!(!contains(&wire, ana_id.key().to_hex().as_bytes()));
}
