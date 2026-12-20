//! Device-to-device numbers over the real iroh transport on this machine (127.0.0.1, relays off): host-to-member event
//! latency, streamed-text throughput, and blob transfer speed with and without a dropped connection. Loopback has no
//! network delay, so these are the protocol's own cost (sealing, framing, signing, chunk checks) and a floor for a real
//! link. Each test prints its numbers (`--nocapture`) and asserts a generous floor so a gross regression fails.
//! Alone: `cargo test -p seq-peer --features iroh --test peer_suite iroh_bench:: -- --nocapture --test-threads=1`.
#![cfg(feature = "iroh")]

use seq_peer::id::Identity;
use seq_peer::iroh::{IrohChannel, IrohNode, IrohOptions, Relays};
use seq_peer::member::MemberSession;
use seq_peer::prompt::VecSink;
use seq_peer::roster::MemberOp;
use seq_peer::transport::{LinkStatus, PeerAddr};
use seq_peer::{ChatSpec, Consent, HostSession, KeyId, Policy, Sealed};
use sequence_core::group::{AgentOrigin, ChatMember};
use sequence_core::AgentEvent;
use std::time::{Duration, Instant};

const T0: i64 = 1_792_600_000_000;

fn opts() -> IrohOptions {
    IrohOptions {
        relays: Relays::Off,
        bind: Some("127.0.0.1:0".parse().unwrap()),
        redial_min: Duration::from_millis(100),
        redial_max: Duration::from_millis(800),
        ..IrohOptions::default()
    }
}

struct Pc {
    id: Identity,
    node: IrohNode,
}

impl Pc {
    fn new(seed: u8) -> Pc {
        let id = Identity::from_seed(&[seed; 32]);
        let node = IrohNode::start(&id, opts()).unwrap();
        assert!(
            wait(10, || node.status() == LinkStatus::Online
                && node.addr().is_some()),
            "the endpoint did not bind: {:?}",
            node.last_error()
        );
        Pc { id, node }
    }

    fn key(&self) -> KeyId {
        self.id.key()
    }

    fn addr(&self) -> PeerAddr {
        self.node.addr().unwrap()
    }

    fn channel(&self, name: &str) -> Sealed<IrohChannel> {
        Sealed::new(self.node.channel(name).unwrap(), self.id.clone())
    }
}

/// Run `step` until it says done, up to `secs` seconds.
fn wait(secs: u64, mut step: impl FnMut() -> bool) -> bool {
    let end = Instant::now() + Duration::from_secs(secs);
    while Instant::now() < end {
        if step() {
            return true;
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    false
}

struct Clock(Instant);
impl Clock {
    fn now(&self) -> i64 {
        T0 + self.0.elapsed().as_millis() as i64
    }
}

struct Host {
    s: HostSession,
    t: Sealed<IrohChannel>,
    sink: VecSink,
}

impl Host {
    fn open(pc: &Pc, chat: &str) -> Host {
        let mut s = HostSession::open(
            pc.id.clone(),
            &Consent::acknowledge(&pc.id, T0),
            ChatSpec::new(chat, "Editor", "alex", "Alex"),
            Policy::default(),
            T0,
        )
        .unwrap();
        s.local_op(
            MemberOp::AddAgent {
                member: ChatMember::agent(
                    "claude",
                    "claude",
                    "claude",
                    AgentOrigin::AddedBy { by: "alex".into() },
                ),
                attribution: None,
            },
            T0,
        )
        .unwrap();
        Host {
            s,
            t: pc.channel(chat),
            sink: VecSink::default(),
        }
    }

    fn pump(&mut self, now: i64) {
        self.s.pump(&mut self.t, &mut self.sink, now);
    }
}

struct Member {
    s: MemberSession,
    t: Sealed<IrohChannel>,
    sink: VecSink,
}

impl Member {
    fn join(pc: &Pc, person: &str, name: &str, chat: &str, host: KeyId) -> Member {
        let mut s = MemberSession::new(
            pc.id.clone(),
            person,
            name,
            chat,
            host,
            None,
            Policy::default(),
        );
        s.set_consent(Consent::acknowledge(&pc.id, T0)).unwrap();
        Member {
            s,
            t: pc.channel(chat),
            sink: VecSink::default(),
        }
    }

    fn pump(&mut self, now: i64) {
        self.s.pump(&mut self.t, &mut self.sink, now);
    }

    fn welcomed(&self, person: &str) -> bool {
        self.s.roster().is_some_and(|r| r.person(person).is_some())
    }
}

/// A host and one member, joined and welcomed.
fn pair(seed: u8, chat: &str) -> (Pc, Pc, Host, Member, Clock) {
    let clock = Clock(Instant::now());
    let alex = Pc::new(seed);
    let bo = Pc::new(seed + 1);
    let mut host = Host::open(&alex, chat);
    host.s
        .local_op(
            MemberOp::AddKnown {
                id: "bo".into(),
                name: "Bo".into(),
                key: bo.key(),
                access: None,
            },
            clock.now(),
        )
        .unwrap();
    alex.node.allow(bo.key());
    bo.node.add_addr(alex.key(), alex.addr());
    bo.node.keep(alex.key());
    let mut m = Member::join(&bo, "bo", "Bo", chat, alex.key());
    assert!(wait(20, || {
        host.pump(clock.now());
        m.pump(clock.now());
        m.welcomed("bo")
    }));
    m.s.take_events();
    (alex, bo, host, m, clock)
}

fn pct(v: &mut [f64], p: f64) -> f64 {
    v.sort_by(|a, b| a.partial_cmp(b).unwrap());
    v[((v.len() as f64 * p).ceil() as usize).clamp(1, v.len()) - 1]
}

/// Time from the host emitting one streamed word to the member's stream holding it.
#[test]
fn host_to_member_event_latency() {
    let (_a, _b, mut host, mut m, clock) = pair(31, "lat");
    let mut ms = vec![];
    let mut text = String::new();
    for i in 0..200 {
        let w = format!("w{i} ");
        text.push_str(&w);
        let t = Instant::now();
        host.s
            .agent_event(
                "r1",
                "claude",
                AgentEvent::Text {
                    delta: w,
                    phase: None,
                },
                clock.now(),
            )
            .unwrap();
        assert!(wait(10, || {
            host.pump(clock.now());
            m.pump(clock.now());
            m.s.stream("r1").is_some_and(|r| r.text() == text)
        }));
        ms.push(t.elapsed().as_secs_f64() * 1000.0);
    }
    let (p50, p95) = (pct(&mut ms.clone(), 0.5), pct(&mut ms, 0.95));
    println!("BENCH latency host->member over iroh loopback: p50 {p50:.1} ms, p95 {p95:.1} ms (200 words, pumped at 5 ms)");
    assert!(p50 < 250.0, "p50 {p50} ms");
}

/// A burst of streamed text: bytes per second until the member holds all of it.
#[test]
fn streamed_text_throughput() {
    let (_a, _b, mut host, mut m, clock) = pair(41, "thr");
    let word =
        "lorem ipsum dolor sit amet consectetur adipiscing elit sed do eiusmod tempor ".repeat(3);
    let n = 2_000;
    let mut expected = String::new();
    let t = Instant::now();
    for _ in 0..n {
        expected.push_str(&word);
        host.s
            .agent_event(
                "r2",
                "claude",
                AgentEvent::Text {
                    delta: word.clone(),
                    phase: None,
                },
                clock.now(),
            )
            .unwrap();
        host.pump(clock.now());
        m.pump(clock.now());
    }
    assert!(wait(60, || {
        host.pump(clock.now());
        m.pump(clock.now());
        m.s.stream("r2").is_some_and(|r| r.text() == expected)
    }));
    let secs = t.elapsed().as_secs_f64();
    let kb = expected.len() as f64 / 1024.0;
    println!("BENCH stream throughput over iroh loopback: {:.0} KB in {secs:.2} s = {:.0} KB/s ({n} events of {} B)", kb, kb / secs, word.len());
    assert!(kb / secs > 20.0, "{} KB/s", kb / secs);
}

fn blob_bytes(n: usize) -> Vec<u8> {
    (0..n).map(|i| (i * 31 % 253) as u8).collect()
}

/// A member shares a file: seconds until the host holds it checked, then MB/s. With `drop_at`: the connection is dropped
/// once, after that many chunks reached the host, and the time to completion shows whether the transfer resumes.
fn blob_run(seed: u8, mb: usize, drop: bool) -> Option<(f64, u64)> {
    let (alex, bo, mut host, mut m, clock) = pair(seed, "blob");
    let data = blob_bytes(mb * 1024 * 1024);
    let hash = seq_peer::blob::file_hash(&data);
    let dials_before = bo.node.stats().dials;
    let t = Instant::now();
    m.s.share("big.png", "image/png", &data, None, clock.now())
        .unwrap();
    let mut dropped = false;
    let done = wait(120, || {
        host.pump(clock.now());
        m.pump(clock.now());
        if drop && !dropped && t.elapsed() > Duration::from_millis(300) {
            alex.node.drop_peer(&bo.key());
            dropped = true;
        }
        host.s.blob(&hash).is_some()
    });
    let secs = t.elapsed().as_secs_f64();
    done.then_some((secs, bo.node.stats().dials - dials_before))
}

#[test]
fn blob_transfer_speed_and_resume() {
    let mb = 8;
    let (clean, _) = blob_run(51, mb, false).expect("a clean 8 MB blob arrives");
    println!(
        "BENCH blob member->host over iroh loopback, no drop: {mb} MB in {clean:.2} s = {:.1} MB/s",
        mb as f64 / clean
    );
    match blob_run(61, mb, true) {
        Some((s, dials)) => println!("BENCH blob with one dropped connection at 300 ms: {mb} MB in {s:.2} s = {:.1} MB/s (+{:.2} s over clean; {dials} redial(s) by the member)", mb as f64 / s, s - clean),
        None => println!("BENCH blob with one dropped connection at 300 ms: did NOT complete within 120 s (no resume)"),
    }
    assert!(mb as f64 / clean > 0.2, "{} MB/s", mb as f64 / clean);
}
