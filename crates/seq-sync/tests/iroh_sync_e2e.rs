//! The sync channel between real endpoints on this machine (127.0.0.1, relays off, no lookup services: nothing leaves
//! the machine and no internet is needed). Each computer is its own `IrohNode` keyed by its machine key, with a store
//! of its own; the memory op log goes over the `sync` channel, sealed end to end, kept to the device circle.
//! Covered (MEMORY-SYNC S7 gate): 1,000 operations each way converge to equal exports; a connection dropped mid-offer
//! resumes with 0 duplicates; a stranger is refused at the handshake and a friend let in for chats gets nothing on the
//! sync channel; a chain signed by a removed device is dropped; a device-only note appears in no frame (a scan of every
//! frame sent, above sealing; the control with the flag off finds it).
use seq_peer::circle::Circle;
use seq_peer::id::{Identity, KeyId};
use seq_peer::iroh::{IrohChannel, IrohNode, IrohOptions, Relays};
use seq_peer::transport::{LinkStatus, PeerAddr, Received, Route, Transport, TransportError};
use seq_peer::Sealed;
use seq_sync::{Config, Engine, Keys, Members, SyncState, CHANNEL};
use sequence_core::memlayers::{Layer, MemOpts, Place, Who};
use sequence_core::sync::Mutex;
use sequence_core::Store;
use std::sync::Arc;
use std::time::{Duration, Instant};

fn opts() -> IrohOptions {
    IrohOptions {
        relays: Relays::Off,
        bind: Some("127.0.0.1:0".parse().unwrap()),
        redial_min: Duration::from_millis(100),
        redial_max: Duration::from_millis(800),
        ..IrohOptions::default()
    }
}

/// Every frame sent, recorded in plaintext above the sealing layer: what any peer could ever read.
struct Recorded {
    inner: Sealed<IrohChannel>,
    sent: Arc<Mutex<Vec<u8>>>,
}

impl Transport for Recorded {
    fn local(&self) -> KeyId {
        self.inner.local()
    }
    fn send(&mut self, to: &Route, bytes: Vec<u8>) -> Result<(), TransportError> {
        let copy = bytes.clone();
        self.inner.send(to, bytes)?;
        self.sent.lock().unwrap().extend_from_slice(&copy);
        Ok(())
    }
    fn try_recv(&mut self) -> Option<Received> {
        self.inner.try_recv()
    }
    fn status(&self) -> LinkStatus {
        self.inner.status()
    }
}

struct Pc {
    id: Identity,
    node: IrohNode,
    store: Store,
    eng: Engine,
    t: Recorded,
    members: Box<dyn Members>,
    sent: Arc<Mutex<Vec<u8>>>,
}

impl Pc {
    fn new(seed: u8, cfg: Config) -> Pc {
        let id = Identity::from_seed(&[seed; 32]);
        let node = IrohNode::start(&id, opts()).unwrap();
        assert!(
            wait(10, || node.status() == LinkStatus::Online
                && node.addr().is_some()),
            "the endpoint did not bind: {:?}",
            node.last_error()
        );
        let sent = Arc::new(Mutex::new(vec![]));
        let t = Recorded {
            inner: Sealed::new(node.channel(CHANNEL).unwrap(), id.clone()),
            sent: sent.clone(),
        };
        Pc {
            eng: Engine::new(id.clone(), SyncState::default(), cfg),
            store: Store::memory_db().unwrap(),
            members: Box::new(Keys::default()),
            id,
            node,
            t,
            sent,
        }
    }

    fn key(&self) -> KeyId {
        self.id.key()
    }

    fn addr(&self) -> PeerAddr {
        self.node.addr().unwrap()
    }

    /// The sync channel is kept to these computers (the circle's members, as the app keeps it).
    fn circle(&mut self, members: Box<dyn Members>, keys: &[KeyId]) {
        self.node.restrict(CHANNEL, keys.iter().copied());
        self.members = members;
    }

    fn pump(&mut self) {
        self.eng.pump(&mut self.t, &self.store, &*self.members);
    }

    fn device(&self) -> String {
        self.store.mem_device().unwrap()
    }

    fn held(&self, of: &Pc) -> i64 {
        self.store
            .mem_vector()
            .unwrap()
            .get(&of.device())
            .copied()
            .unwrap_or(0)
    }

    fn export(&self) -> String {
        serde_json::to_string(&self.store.mem_export().unwrap()).unwrap()
    }

    fn texts(&self) -> Vec<String> {
        self.store
            .mem_export()
            .unwrap()
            .entries
            .into_iter()
            .map(|e| e.text)
            .collect()
    }

    fn remember(&mut self, text: &str, local_only: bool) {
        let opts = MemOpts {
            local_only,
            ..MemOpts::default()
        };
        self.store
            .mem_remember(
                &Who::Person("me".into()),
                &Place::default(),
                Layer::Person,
                text,
                &opts,
            )
            .unwrap();
        self.eng.nudge();
    }

    fn notes(&mut self, n: usize, tag: &str) {
        for i in 0..n {
            self.remember(&format!("{tag}: note number {i} of {n}"), false);
        }
    }

    fn frames(&self) -> String {
        String::from_utf8_lossy(&self.sent.lock().unwrap()).into_owned()
    }
}

/// Two computers find each other (as the app does for circle members: allowed, address known, kept).
fn meet(a: &Pc, b: &Pc) {
    a.node.allow(b.key());
    b.node.allow(a.key());
    a.node.add_addr(b.key(), b.addr());
    b.node.add_addr(a.key(), a.addr());
    a.node.keep(b.key());
    b.node.keep(a.key());
}

fn keys(of: &[&Pc]) -> Keys {
    Keys {
        members: of.iter().map(|p| p.key()).collect(),
        devices: of.iter().map(|p| (p.device(), p.key())).collect(),
        ..Keys::default()
    }
}

/// Run `step` until it says done, up to `secs` seconds.
fn wait(secs: u64, mut step: impl FnMut() -> bool) -> bool {
    let end = Instant::now() + Duration::from_secs(secs);
    while Instant::now() < end {
        if step() {
            return true;
        }
        std::thread::sleep(Duration::from_millis(2));
    }
    false
}

/// What each computer saw, for a wait that ran out: its sync, its sealing layer and its endpoint.
fn said(pcs: &[&mut Pc]) {
    for (i, p) in pcs.iter().enumerate() {
        eprintln!(
            "pc {i}: settled {} {:?} {:?}; seal {:?}; node {:?}",
            p.eng.settled(),
            p.eng.stats(),
            p.eng.last_error(),
            p.t.inner.stats(),
            p.node.stats()
        );
    }
}

/// Pump everyone until `done` holds (whatever is still in flight), up to `secs` seconds.
fn step(pcs: &mut [&mut Pc], secs: u64, mut done: impl FnMut(&[&mut Pc]) -> bool) -> bool {
    let ok = wait(secs, || {
        for p in pcs.iter_mut() {
            p.pump();
        }
        done(pcs)
    });
    if !ok {
        said(pcs);
    }
    ok
}

/// Pump everyone until `done` and nothing is left to send, acknowledge or apply, up to `secs` seconds.
fn run(pcs: &mut [&mut Pc], secs: u64, mut done: impl FnMut(&[&mut Pc]) -> bool) -> bool {
    let ok = wait(secs, || {
        for p in pcs.iter_mut() {
            p.pump();
        }
        done(pcs) && pcs.iter().all(|p| p.eng.settled())
    });
    if !ok {
        said(pcs);
    }
    ok
}

#[test]
fn a_thousand_operations_each_way_converge_to_equal_exports() {
    let cfg = Config::default();
    let (mut a, mut b) = (Pc::new(11, cfg), Pc::new(12, cfg));
    let t = Instant::now();
    a.notes(1000, "laptop");
    b.notes(1000, "studio");
    let wrote = t.elapsed();
    let both = keys(&[&a, &b]);
    a.circle(Box::new(both.clone()), &[b.key()]);
    b.circle(Box::new(both), &[a.key()]);
    meet(&a, &b);
    let t = Instant::now();
    assert!(
        run(&mut [&mut a, &mut b], 120, |p| p[0].held(p[1]) == 1000
            && p[1].held(p[0]) == 1000),
        "no convergence: {:?} {:?} / {:?} {:?}",
        a.eng.stats(),
        a.eng.last_error(),
        b.eng.stats(),
        b.eng.last_error()
    );
    let took = t.elapsed();
    assert_eq!(a.texts().len(), 2000);
    assert!(a.export() == b.export(), "equal exports");
    let (sa, sb) = (a.eng.stats(), b.eng.stats());
    // A Hello is asked for again when the other's has not come within `ask_ms`, which a loaded runner's timing
    // decides. Each repeat replaces a round, and what was in flight of the old one arrives stale: on either side at most
    // a window of batches (its own repeat) or of receipts (the other's). With no repeat, nothing is stale.
    // A side's hellos are its first, one per `ask_ms` it went unanswered, and one answer to each of the other's: at most
    // 2 + 2 per `ask_ms` elapsed, so hello after hello does not widen its own allowance.
    let most = 2 + 2 * (took.as_millis() as u64 / cfg.ask_ms as u64);
    assert!(
        sa.hellos <= most && sb.hellos <= most,
        "hellos a {} b {} in {took:?}, at most {most}",
        sa.hellos,
        sb.hellos
    );
    let repeats = sa.hellos.saturating_sub(1) + sb.hellos.saturating_sub(1);
    for p in [&a, &b] {
        let s = p.eng.stats();
        assert_eq!(
            (s.ops_in, s.ops_applied, s.ops_dup),
            (1000, 1000, 0),
            "{s:?}"
        );
        assert_eq!(
            (s.refused, s.errors),
            (0, 0),
            "{s:?} {:?}",
            p.eng.last_error()
        );
        assert!(
            s.stale <= repeats * cfg.window as u64,
            "{} stale frames for {repeats} repeated hellos: {s:?}",
            s.stale
        );
    }
    eprintln!(
        "converged: 1,000 operations each way in {took:?} (writing 2,000 notes took {wrote:?}); frames out a {} b {}; \
         frame bytes (plaintext, before sealing) a {} b {}; export {} bytes; hellos a {} b {}, stale a {} b {}",
        sa.frames_out,
        sb.frames_out,
        a.frames().len(),
        b.frames().len(),
        a.export().len(),
        sa.hellos,
        sb.hellos,
        sa.stale,
        sb.stale
    );
}

#[test]
fn a_drop_mid_batch_resumes_with_no_duplicates() {
    let cfg = Config {
        batch_ops: 50,
        window: 2,
        ..Config::default()
    };
    let (mut a, mut b) = (Pc::new(21, cfg), Pc::new(22, cfg));
    a.notes(1000, "laptop");
    let both = keys(&[&a, &b]);
    a.circle(Box::new(both.clone()), &[b.key()]);
    b.circle(Box::new(both), &[a.key()]);
    meet(&a, &b);
    assert!(
        step(&mut [&mut a, &mut b], 60, |p| p[1].eng.stats().ops_in
            >= 200),
        "the offer never got going: laptop {:?} {:?} connected {}; studio {:?} {:?} connected {}",
        a.eng.stats(),
        a.eng.last_error(),
        a.node.connected(&b.key()),
        b.eng.stats(),
        b.eng.last_error(),
        b.node.connected(&a.key())
    );
    let arrived = b.eng.stats().ops_in;
    assert!(
        arrived < 1000,
        "the drop is mid-offer ({arrived} of 1,000 arrived)"
    );
    // The connection drops (both ends hear it); each keeps the other, so it is dialed again.
    b.node.drop_peer(&a.key());
    assert!(step(&mut [&mut a, &mut b], 10, |p| !p[1]
        .node
        .connected(&p[0].key())
        || p[1].eng.stats().hellos >= 2));
    assert!(
        run(&mut [&mut a, &mut b], 60, |p| p[1].held(p[0]) == 1000),
        "no resume: {:?} {:?}",
        b.eng.stats(),
        b.eng.last_error()
    );
    let s = b.eng.stats();
    assert_eq!(s.ops_dup, 0, "nothing arrived twice: {s:?}");
    assert_eq!(s.ops_in, 1000, "every operation arrived once: {s:?}");
    assert_eq!(s.ops_applied, 1000);
    assert!(s.hellos >= 2, "a second round resumed it: {s:?}");
    assert_eq!(a.export(), b.export());
    eprintln!("drop after {arrived} of 1,000 operations: resumed, {s:?}");
}

#[test]
fn a_stranger_is_refused_at_the_handshake_and_a_friend_gets_nothing_on_the_sync_channel() {
    let (mut a, mut b) = (
        Pc::new(31, Config::default()),
        Pc::new(32, Config::default()),
    );
    let (mut stranger, mut friend) = (
        Pc::new(33, Config::default()),
        Pc::new(34, Config::default()),
    );
    a.notes(5, "laptop");
    let both = keys(&[&a, &b]);
    a.circle(Box::new(both.clone()), &[b.key()]);
    b.circle(Box::new(both), &[a.key()]);
    meet(&a, &b);
    // The stranger and the friend both believe the laptop is in their circle and try to sync with it.
    for p in [&mut stranger, &mut friend] {
        let mine = keys(&[&*p]);
        let mut with_a = mine.clone();
        with_a.members.insert(a.key());
        let ak = a.key();
        p.circle(Box::new(with_a), &[ak]);
        p.node.allow(a.key());
        p.node.add_addr(a.key(), a.addr());
        p.node.keep(a.key());
        p.notes(2, "outsider");
    }
    // The laptop lets the friend in, for chats only.
    a.node.allow(friend.key());
    friend.node.add_addr(a.key(), a.addr());
    assert!(run(
        &mut [&mut a, &mut b, &mut stranger, &mut friend],
        60,
        |p| {
            p[1].held(p[0]) == 5
                && p[0].node.stats().refused >= 1
                && p[0].node.stats().channel_refused >= 1
                && p[0].node.connected(&p[3].key())
        }
    ));
    assert!(
        !a.node.connected(&stranger.key()),
        "closed at the handshake"
    );
    let st = a.node.stats();
    assert!(st.refused >= 1 && st.channel_refused >= 1, "{st:?}");
    assert_eq!(
        a.eng.stats().refused,
        0,
        "nothing of theirs reached the engine"
    );
    assert!(
        stranger.texts().len() == 2 && friend.texts().len() == 2,
        "only their own notes"
    );
    assert_eq!(
        friend.eng.stats().frames_in,
        0,
        "the laptop sent the friend nothing on sync"
    );
    assert!(!a.texts().iter().any(|t| t.starts_with("outsider")));
    assert_eq!(b.texts().len(), 5, "control: the circle syncs");
}

#[test]
fn a_chain_signed_by_a_removed_device_is_dropped() {
    let (mut a, mut b, mut r) = (
        Pc::new(41, Config::default()),
        Pc::new(42, Config::default()),
        Pc::new(43, Config::default()),
    );
    // One circle: the laptop founded it and added the studio and an old phone, then removed the phone. The studio has
    // not heard of the removal yet.
    let mut c = Circle::found(&a.id, "Laptop", 1);
    c.add(&a.id, b.key(), "Studio", 2).unwrap();
    c.add(&a.id, r.key(), "Old phone", 3).unwrap();
    for p in [&a, &b, &r] {
        assert!(c.bind(&p.id, &p.device(), 3).unwrap());
    }
    let before = c.clone();
    assert!(c.remove(&a.id, &r.key(), vec![], 4).unwrap());
    assert!(c.was_removed(&r.key()) && before.is_member(&r.key()));
    let (ak, bk, rk) = (a.key(), b.key(), r.key());
    a.circle(Box::new(c), &[bk]);
    b.circle(Box::new(before.clone()), &[ak, rk]);
    r.circle(Box::new(before), &[bk]);
    meet(&a, &b);
    meet(&b, &r);
    r.notes(20, "old phone");
    b.notes(5, "studio");
    assert!(run(&mut [&mut a, &mut b, &mut r], 60, |p| {
        p[1].held(p[2]) == 20 && p[0].held(p[1]) == 5 && p[0].eng.stats().refused >= 1
    }));
    assert_eq!(a.held(&r), 0, "the removed device's chain was dropped");
    assert!(!a.texts().iter().any(|t| t.starts_with("old phone")));
    assert_eq!(
        a.texts().len(),
        5,
        "control: the studio's own chain came through"
    );
    assert!(
        a.eng.last_error().unwrap().contains("removed device"),
        "{:?}",
        a.eng.last_error()
    );
    assert!(
        !a.node.connected(&r.key()),
        "the removed device itself is not let in"
    );
}

#[test]
fn a_device_only_note_appears_in_no_frame() {
    for local_only in [true, false] {
        let seed = if local_only { 51 } else { 53 };
        let (mut a, mut b) = (
            Pc::new(seed, Config::default()),
            Pc::new(seed + 1, Config::default()),
        );
        let both = keys(&[&a, &b]);
        a.circle(Box::new(both.clone()), &[b.key()]);
        b.circle(Box::new(both), &[a.key()]);
        a.remember("The wifi is slow", false);
        a.remember("Private: the spare key is under the mat", local_only);
        a.remember("Private: the spare key moved to the shed", local_only);
        meet(&a, &b);
        let n = if local_only { 1 } else { 3 };
        assert!(run(&mut [&mut a, &mut b], 60, |p| p[1].texts().len() == n));
        let frames = a.frames();
        assert!(
            frames.contains("The wifi is slow"),
            "control: a shared note travels"
        );
        assert_eq!(
            frames.contains("spare key"),
            !local_only,
            "a device-only note is in no frame; with the flag off it is (local_only {local_only})"
        );
        assert!(!b.texts().iter().any(|t| t.contains("spare key")) || !local_only);
    }
}
