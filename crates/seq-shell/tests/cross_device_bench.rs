//! Cross-device benchmark over the real seq-peer and seq-shell paths (in-process transport only, no real network or
//! accounts). Its times are wall clock and move with the machine's load; say the load with any number quoted.
//!
//! Measures:
//!   (a) connect: link to watch ready and first delta delivered;
//!   (b) stream latency: 600 deltas host -> watcher (p50, p95, p99) and wire bytes per delta (payload vs framing);
//!   (c) reconnect: drop transport mid-stream, restore it, time to resumed stream, zero lost or duplicated deltas;
//!   (d) catch-up: watcher offline while 2,000 deltas happen, then reconnects: time, wire bytes, and whether the host
//!       replayed individual batches or sent a compact snapshot.
//!
//! Without `SEQ_BENCH` (the test suite) the live stream in (b) is 50 deltas and D2 has 600 text deltas, so the run
//! stays short; the numbers to quote come from the full run:
//!   SEQ_BENCH=1 cargo nextest run --locked -p seq-shell --test shell_suite -E 'test(cross_device_bench)' --no-capture
use seq_peer::code::Code;
use seq_peer::codes::RedeemStep;
use seq_peer::id::{Identity, KeyId};
use seq_peer::member::MemberSession;
use seq_peer::prompt::VecSink;
use seq_peer::roster::MemberOp;
use seq_peer::transport::{
    LinkStatus, MemHub, PeerAddr, Received, RelayHealth, Route, Transport, TransportError, Wake,
};
use seq_peer::{ChatSpec, Consent, HostSession, Policy, Sealed};
use seq_shell::live::Live;
use seq_shell::peers::commands::{now_ms, Peers, PeersApp};
use seq_shell::peers::env::{self, EnvHandle, RootsOf, Side, OFF};
use seq_shell::peers::machine::{Machine, NetFactory};
use seq_shell::peers::net::{
    CodeOpen, MemNetwork, Net, NetStats, PeerLinkView, RedeemCall, RedeemPoll, Tap,
};
use seq_shell::peers::testing::MemVault;
use sequence_core::approval::{ApprovalHub, Mode};
use sequence_core::envapi::Roots;
use sequence_core::group::{AgentOrigin, ChatMember};
use sequence_core::sync::Mutex;
use sequence_core::{AgentEvent, StepKind, StepStatus, Store};
use serde_json::Value;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};
use tokio::sync::mpsc;

const WAIT: Duration = Duration::from_secs(15);
const T0: i64 = 1_792_600_000_000;

// ---------------------------------------------------------------------------
// Wire-byte counting transport and Net wrappers (sit directly below Sealed).

#[derive(Default)]
struct WireCounter {
    tx_bytes: AtomicU64,
    tx_frames: AtomicU64,
    rx_bytes: AtomicU64,
    rx_frames: AtomicU64,
}

impl WireCounter {
    fn reset(&self) {
        self.tx_bytes.store(0, Ordering::SeqCst);
        self.tx_frames.store(0, Ordering::SeqCst);
        self.rx_bytes.store(0, Ordering::SeqCst);
        self.rx_frames.store(0, Ordering::SeqCst);
    }

    fn snap(&self) -> (u64, u64, u64, u64) {
        (
            self.tx_bytes.load(Ordering::SeqCst),
            self.tx_frames.load(Ordering::SeqCst),
            self.rx_bytes.load(Ordering::SeqCst),
            self.rx_frames.load(Ordering::SeqCst),
        )
    }
}

struct CountingTransport<T: Transport> {
    inner: T,
    counter: Arc<WireCounter>,
}

impl<T: Transport> Transport for CountingTransport<T> {
    fn local(&self) -> KeyId {
        self.inner.local()
    }

    fn send(&mut self, to: &Route, bytes: Vec<u8>) -> Result<(), TransportError> {
        let n = bytes.len() as u64;
        let res = self.inner.send(to, bytes);
        if res.is_ok() {
            self.counter.tx_bytes.fetch_add(n, Ordering::SeqCst);
            self.counter.tx_frames.fetch_add(1, Ordering::SeqCst);
        }
        res
    }

    fn try_recv(&mut self) -> Option<Received> {
        let got = self.inner.try_recv();
        if let Some(Received::Frame { ref bytes, .. }) = got {
            self.counter
                .rx_bytes
                .fetch_add(bytes.len() as u64, Ordering::SeqCst);
            self.counter.rx_frames.fetch_add(1, Ordering::SeqCst);
        }
        got
    }

    fn status(&self) -> LinkStatus {
        self.inner.status()
    }

    fn wake(&self) -> Option<Wake> {
        self.inner.wake()
    }
}

struct BoxedTransport(Box<dyn Transport>);

impl Transport for BoxedTransport {
    fn local(&self) -> KeyId {
        self.0.local()
    }
    fn send(&mut self, to: &Route, bytes: Vec<u8>) -> Result<(), TransportError> {
        self.0.send(to, bytes)
    }
    fn try_recv(&mut self) -> Option<Received> {
        self.0.try_recv()
    }
    fn status(&self) -> LinkStatus {
        self.0.status()
    }
    fn wake(&self) -> Option<Wake> {
        self.0.wake()
    }
}

struct CountingNet<N: Net> {
    inner: N,
    counter: Arc<WireCounter>,
}

impl<N: Net> Net for CountingNet<N> {
    fn key(&self) -> KeyId {
        self.inner.key()
    }
    fn status(&self) -> LinkStatus {
        self.inner.status()
    }
    fn addr(&self) -> Option<PeerAddr> {
        self.inner.addr()
    }
    fn relay(&self) -> Option<String> {
        self.inner.relay()
    }
    fn relay_list(&self) -> Vec<RelayHealth> {
        self.inner.relay_list()
    }
    fn relay_hint(&self) -> u8 {
        self.inner.relay_hint()
    }
    fn relays_on(&self) -> bool {
        self.inner.relays_on()
    }
    fn channel(&self, name: &str) -> Result<Box<dyn Transport>, String> {
        let inner = BoxedTransport(self.inner.channel(name)?);
        Ok(Box::new(CountingTransport {
            inner,
            counter: self.counter.clone(),
        }))
    }
    fn allow(&self, k: KeyId) {
        self.inner.allow(k);
    }
    fn forbid(&self, k: &KeyId) {
        self.inner.forbid(k);
    }
    fn is_allowed(&self, k: &KeyId) -> bool {
        self.inner.is_allowed(k)
    }
    fn add_addr(&self, k: KeyId, a: PeerAddr) {
        self.inner.add_addr(k, a);
    }
    fn keep(&self, k: KeyId) {
        self.inner.keep(k);
    }
    fn unkeep(&self, k: &KeyId) {
        self.inner.unkeep(k);
    }
    fn restrict(&self, name: &str, keys: Vec<KeyId>) {
        self.inner.restrict(name, keys);
    }
    fn open_code(&self, code: &Code) -> Box<dyn CodeOpen> {
        self.inner.open_code(code)
    }
    fn next_redeem(&self) -> Option<RedeemCall> {
        self.inner.next_redeem()
    }
    fn redeem(
        &self,
        code: &Code,
        hint: Option<PeerAddr>,
        step: &RedeemStep,
    ) -> Box<dyn RedeemPoll> {
        self.inner.redeem(code, hint, step)
    }
    fn peers(&self) -> Vec<PeerLinkView> {
        self.inner.peers()
    }
    fn last_error(&self) -> Option<String> {
        self.inner.last_error()
    }
    fn stats(&self) -> NetStats {
        self.inner.stats()
    }
    fn wake(&self) -> Option<Wake> {
        self.inner.wake()
    }
    fn tick(&self) {
        self.inner.tick();
    }
    fn mapping(&self) -> Value {
        self.inner.mapping()
    }
}

fn pct(samples: &[f64], p: f64) -> f64 {
    assert!(!samples.is_empty());
    let mut v = samples.to_vec();
    v.sort_by(|a, b| a.partial_cmp(b).unwrap());
    v[((v.len() as f64 * p).ceil() as usize).clamp(1, v.len()) - 1]
}

fn delta_chunk(i: usize) -> String {
    format!("d{i:04} payload chunk ")
}

fn step_done(i: usize) -> AgentEvent {
    AgentEvent::Step {
        place: None,
        kind: StepKind::Read,
        label: "Read".into(),
        target: format!("src/f{i}.rs"),
        status: StepStatus::Done,
        id: Some(format!("toolu_{i}")),
        detail: None,
        added: None,
        removed: None,
        patch: None,
        exit_code: None,
        output_hash: None,
        duration_ms: None,
        output: None,
        output_bytes: None,
        tool: None,
        result: None,
    }
}

// ---------------------------------------------------------------------------
// Part 1: Full seq-shell own-computers env + watch + Live::pump + Sealed path.

#[derive(Default)]
struct BenchWindow {
    events: Mutex<Vec<(Instant, i64, AgentEvent)>>,
}

impl seq_shell::Events for BenchWindow {
    fn emit(&self, topic: &str, payload: Value) {
        if topic != "thread://event" {
            return;
        }
        let Some(copy) = payload["thread_id"].as_i64() else {
            return;
        };
        let Ok(ev) = serde_json::from_value::<AgentEvent>(payload["event"].clone()) else {
            return;
        };
        self.events.lock().unwrap().push((Instant::now(), copy, ev));
    }
}

impl BenchWindow {
    fn text_after_last_done(&self, copy: i64) -> String {
        let evs = self.events.lock().unwrap();
        let mine: Vec<&AgentEvent> = evs
            .iter()
            .filter(|(_, c, _)| *c == copy)
            .map(|(_, _, e)| e)
            .collect();
        let mut end = mine.len();
        while end > 0 && matches!(mine[end - 1], AgentEvent::Done { .. }) {
            end -= 1;
        }
        let start = mine[..end]
            .iter()
            .rposition(|e| matches!(e, AgentEvent::Done { .. }))
            .map_or(0, |i| i + 1);
        let mut out = String::new();
        for e in &mine[start..end] {
            if let AgentEvent::Text { delta, .. } = e {
                out.push_str(delta);
            }
        }
        out
    }

    fn text_arrivals(&self, copy: i64) -> Vec<(Instant, usize)> {
        let evs = self.events.lock().unwrap();
        evs.iter()
            .filter(|(_, c, _)| *c == copy)
            .filter_map(|(at, _, e)| match e {
                AgentEvent::Text { delta, .. } => Some((*at, delta.len())),
                _ => None,
            })
            .collect()
    }

    fn clear(&self) {
        self.events.lock().unwrap().clear();
    }
}

struct Pc {
    peers: Peers,
    store: Arc<Mutex<Store>>,
    key: KeyId,
    home: PathBuf,
    wire: Arc<WireCounter>,
    tap: Tap,
    _dir: tempfile::TempDir,
}

fn counting_mem(net: &MemNetwork, counter: Arc<WireCounter>) -> NetFactory {
    let net = net.clone();
    Box::new(move |id, _| {
        Ok(Box::new(CountingNet {
            inner: net.join(id.key()),
            counter: counter.clone(),
        }) as Box<dyn Net>)
    })
}

fn pc(name: &str, net: &MemNetwork) -> Pc {
    let dir = tempfile::tempdir().unwrap();
    let wire = Arc::new(WireCounter::default());
    let tap: Tap = Arc::new(Mutex::new(vec![]));
    let mut m = Machine::open(
        &dir.path().join("peers"),
        &MemVault::default(),
        name,
        counting_mem(net, wire.clone()),
        now_ms(),
    )
    .unwrap();
    m.set_device_name(name);
    let key = m.key();
    let home = dir.path().join("home");
    std::fs::create_dir_all(&home).unwrap();
    Pc {
        peers: Arc::new(PeersApp::on(m)),
        store: Arc::new(Mutex::new(
            Store::open(dir.path().join("sequence.db")).unwrap(),
        )),
        key,
        home,
        wire,
        tap,
        _dir: dir,
    }
}

fn roots_of(home: &Path) -> RootsOf {
    let home = home.to_path_buf();
    Box::new(move |_: &Store| Roots::new(Some(&home), &[], &[]))
}

fn form_circle(studio: &Pc, laptop: &Pc) {
    let mut now = now_ms();
    let code = studio
        .peers
        .with(|m| {
            m.acknowledge(now)?;
            Ok(m.device_code(now)?.link)
        })
        .unwrap();
    laptop
        .peers
        .with(|m| {
            m.acknowledge(now)?;
            m.redeem_blocking(&code, true, now, || {
                let _ = studio.peers.with(|s| {
                    let _ = s.pump(now);
                    Ok(())
                });
            })?;
            Ok(())
        })
        .unwrap();
    let pump_pair = |at: i64| {
        let _ = studio.peers.with(|m| {
            let _ = m.pump(at);
            Ok(())
        });
        let _ = laptop.peers.with(|m| {
            let _ = m.pump(at);
            Ok(())
        });
    };
    while studio
        .peers
        .with(|m| Ok(m.pending_joins().is_empty()))
        .unwrap()
    {
        now += 20;
        pump_pair(now);
    }
    let req = studio
        .peers
        .with(|m| {
            Ok(m.pending_joins()[0]["request"]
                .as_str()
                .unwrap()
                .to_string())
        })
        .unwrap();
    studio
        .peers
        .with(|m| m.approve_join(&req, true, now))
        .unwrap();
    while laptop
        .peers
        .with(|m| Ok(m.device_list().confirm.is_empty()))
        .unwrap()
    {
        now += 20;
        pump_pair(now);
    }
    let confirm_key = laptop
        .peers
        .with(|m| Ok(m.device_list().confirm[0].request.clone()))
        .unwrap();
    laptop
        .peers
        .with(|m| m.confirm_pairing(&confirm_key, true, now))
        .unwrap();
    while studio
        .peers
        .with(|m| Ok(m.answering_keys().is_empty()))
        .unwrap()
        || laptop
            .peers
            .with(|m| Ok(m.answering_keys().is_empty()))
            .unwrap()
    {
        now += 20;
        pump_pair(now);
    }
    for p in [studio, laptop] {
        p.peers
            .with(|m| {
                m.set_tap(p.tap.clone())?;
                Ok(())
            })
            .unwrap();
    }
}

fn sync_stores(from: &Pc, to: &Pc) {
    let (device, ops) = {
        let s = from.store.lock().unwrap();
        let d = s.mem_device().unwrap();
        let ops = s.mem_ops_since(&d, 0).unwrap();
        (d, ops)
    };
    let s = to.store.lock().unwrap();
    s.mem_apply(&ops).unwrap();
    let key = from.key.to_hex();
    s.key_thread_owners(|d| (d == device).then(|| key.clone()))
        .unwrap();
    drop(s);
    if let Some(env) = to.peers.env() {
        env.synced();
    }
}

fn make_thread(p: &Pc) -> (i64, String) {
    let s = p.store.lock().unwrap();
    let t = s
        .create_thread("Cross-device bench", "claude", None)
        .unwrap();
    s.add_message(t, "user", "text", "bench run").unwrap();
    s.log_linked_conversations().unwrap();
    let uid = s.sync_uid("thread", &t.to_string()).unwrap();
    (t, uid)
}

fn copy_of(p: &Pc, uid: &str) -> i64 {
    p.store
        .lock()
        .unwrap()
        .thread_with_uid(uid)
        .unwrap()
        .expect("synced thread copy exists")
}

fn engine_for(p: &Pc, env: &EnvHandle, t: i64) -> Arc<Live> {
    let dir = p._dir.path().to_path_buf();
    let live = Live::new_in(
        p.store.clone(),
        ApprovalHub::new(Mode::Auto).0,
        Default::default(),
        PathBuf::new(),
        PathBuf::new(),
        Arc::new(seq_shell::NoEvents),
        dir.clone(),
        dir,
        Box::new(Vec::new),
    );
    p.store.lock().unwrap().set_status(t, "running").unwrap();
    env.attach(Side::of(&live));
    live
}

fn window_for(env: &EnvHandle) -> Arc<BenchWindow> {
    let w = Arc::new(BenchWindow::default());
    env.attach(Side {
        taps: Arc::default(),
        events: w.clone(),
        waiting: Box::new(Vec::new),
    });
    w
}

async fn until(what: &str, mut done: impl FnMut() -> bool) {
    let end = Instant::now() + WAIT;
    while !done() {
        assert!(Instant::now() < end, "timed out: {what}");
        tokio::time::sleep(Duration::from_millis(1)).await;
    }
}

/// Inspect plaintext `env` push frames on `tap` since `start_idx`: returns (plain_bytes, push_frames, batches, snapshots).
fn inspect_env_pushes(tap: &Tap, start_idx: usize) -> (u64, u64, u64, u64) {
    let frames = tap.lock().unwrap();
    let mut plain_bytes = 0u64;
    let mut push_frames = 0u64;
    let mut batches = 0u64;
    let mut snapshots = 0u64;
    for (ch, raw) in &frames[start_idx..] {
        if ch != seq_peer::env::CHANNEL {
            continue;
        }
        plain_bytes += raw.len() as u64;
        if let Ok(v) = serde_json::from_slice::<Value>(raw) {
            if v["t"] == "push" {
                push_frames += 1;
                if let Some(bs) = v["item"]["batches"].as_array() {
                    batches += bs.len() as u64;
                }
                if v["item"]["snapshot"].is_object() {
                    snapshots += 1;
                }
            }
        }
    }
    (plain_bytes, push_frames, batches, snapshots)
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn cross_device_bench_env_live() {
    let net = MemNetwork::new();
    let (studio, laptop) = (pc("Studio", &net), pc("Laptop", &net));
    let (t, uid) = make_thread(&studio);
    sync_stores(&studio, &laptop);
    let lc = copy_of(&laptop, &uid);

    // (a) Connect: pair circle, then link env channel -> watch served -> first delta delivered.
    let t_pair = Instant::now();
    form_circle(&studio, &laptop);
    let pair_ms = t_pair.elapsed().as_secs_f64() * 1000.0;
    studio.wire.reset();
    laptop.wire.reset();

    let t_connect = Instant::now();
    let host_env = env::spawn(
        studio.store.clone(),
        studio.peers.clone(),
        roots_of(&studio.home),
    )
    .expect("host env spawned");
    let live = engine_for(&studio, &host_env, t);
    let watch_env = env::spawn(
        laptop.store.clone(),
        laptop.peers.clone(),
        roots_of(&laptop.home),
    )
    .expect("watcher env spawned");
    let win = window_for(&watch_env);
    let _hold = watch_env.watch_thread(lc);
    until("watch served", || {
        host_env.watched.load(Ordering::SeqCst) == 1
    })
    .await;
    let connect_watch_ms = t_connect.elapsed().as_secs_f64() * 1000.0;

    let (tx, rx) = mpsc::channel(4096);
    let run = live.pump(t, "claude".into(), rx, |_| true, |_| {});
    let first_word = "first-hello ";
    tx.send(AgentEvent::Text {
        delta: first_word.into(),
        phase: None,
    })
    .await
    .unwrap();
    until("first delta delivered", || {
        win.text_after_last_done(lc) == first_word
    })
    .await;
    let connect_first_ms = t_connect.elapsed().as_secs_f64() * 1000.0;
    let (c_tx_b, c_tx_f, _, _) = studio.wire.snap();
    let (w_tx_b, w_tx_f, _, _) = laptop.wire.snap();
    println!(
        "BENCH env connect: pair={pair_ms:.2} ms watch_ready={connect_watch_ms:.2} ms first_delta={connect_first_ms:.2} ms host_wire={c_tx_b} B ({c_tx_f} f) watcher_wire={w_tx_b} B ({w_tx_f} f)"
    );

    // (b) Per-delta latency and wire overhead: 600 deltas paced at 5 ms (~200 tok/s); 50 in the test suite.
    let full = std::env::var_os("SEQ_BENCH").is_some();
    let n_deltas = if full { 600 } else { 50 };
    // Wait briefly for any initial shell/first-delta acks to settle, then snapshot counters.
    tokio::time::sleep(Duration::from_millis(60)).await;
    studio.wire.reset();
    laptop.wire.reset();
    let tap_start = studio.tap.lock().unwrap().len();
    win.clear();

    let mut sent_at = Vec::with_capacity(n_deltas);
    let mut end_offsets = Vec::with_capacity(n_deltas);
    let mut expected_b = String::new();
    let mut payload_bytes = 0usize;

    let t_stream = Instant::now();
    for i in 0..n_deltas {
        let chunk = delta_chunk(i);
        payload_bytes += chunk.len();
        expected_b.push_str(&chunk);
        end_offsets.push(expected_b.len());
        sent_at.push(Instant::now());
        tx.send(AgentEvent::Text {
            delta: chunk,
            phase: None,
        })
        .await
        .unwrap();
        tokio::time::sleep(Duration::from_millis(5)).await;
    }
    until("all deltas delivered", || {
        win.text_after_last_done(lc) == expected_b
    })
    .await;
    let stream_total_ms = t_stream.elapsed().as_secs_f64() * 1000.0;
    let want_all = format!("{first_word}{expected_b}");

    let arrivals = win.text_arrivals(lc);
    let mut lat_ms = Vec::with_capacity(n_deltas);
    let mut recv_bytes = 0usize;
    let mut idx = 0usize;
    for (at, len) in arrivals {
        recv_bytes += len;
        while idx < n_deltas && recv_bytes >= end_offsets[idx] {
            let d = at.saturating_duration_since(sent_at[idx]);
            lat_ms.push(d.as_secs_f64() * 1000.0);
            idx += 1;
        }
    }
    assert_eq!(lat_ms.len(), n_deltas, "measured every delta");
    let (p50, p95, p99, max_ms) = (
        pct(&lat_ms, 0.50),
        pct(&lat_ms, 0.95),
        pct(&lat_ms, 0.99),
        pct(&lat_ms, 1.0),
    );
    let (wire_tx_b, wire_tx_f, _, _) = studio.wire.snap();
    let (ack_tx_b, ack_tx_f, _, _) = laptop.wire.snap();
    let (plain_b, push_f, push_batches, push_snaps) = inspect_env_pushes(&studio.tap, tap_start);
    let bytes_per_delta = wire_tx_b as f64 / n_deltas as f64;
    let overhead_bytes = wire_tx_b.saturating_sub(payload_bytes as u64);
    println!(
        "BENCH env stream({n_deltas} deltas, 5ms pacing): wall={stream_total_ms:.1} ms p50={p50:.2} ms p95={p95:.2} ms p99={p99:.2} ms max={max_ms:.2} ms | payload={payload_bytes} B plain_json={plain_b} B wire_tx={wire_tx_b} B ({wire_tx_f} f, {push_f} pushes, {push_batches} batches, {push_snaps} snaps) wire_ack={ack_tx_b} B ({ack_tx_f} f) | wire/delta={bytes_per_delta:.1} B framing_overhead={overhead_bytes} B ({:.2}x)",
        wire_tx_b as f64 / payload_bytes as f64
    );

    // (c) Reconnect mid-stream: drop link, emit 100 deltas while offline, mend, emit 100 more.
    net.cut(laptop.key, studio.key);
    until("watcher sees off", || {
        watch_env.live_status(lc).as_deref() == Some(OFF)
    })
    .await;
    let mut want_c = want_all.clone();
    let mut offline_c = String::new();
    for i in 0..100usize {
        let chunk = format!("off-{i:03} ");
        offline_c.push_str(&chunk);
        want_c.push_str(&chunk);
        tx.send(AgentEvent::Text {
            delta: chunk,
            phase: None,
        })
        .await
        .unwrap();
    }
    let last_off_marker = "off-099 ";
    until("host stored offline deltas", || {
        let s = studio.store.lock().unwrap();
        s.messages(t, 0, 20)
            .unwrap()
            .iter()
            .any(|m| m.body.contains(last_off_marker))
    })
    .await;

    studio.wire.reset();
    let tap_c = studio.tap.lock().unwrap().len();
    let t_mend = Instant::now();
    assert!(net.mend(laptop.key, studio.key));
    until("first resumed delta arrives", || {
        win.text_after_last_done(lc).contains("off-000 ")
    })
    .await;
    let resume_first_ms = t_mend.elapsed().as_secs_f64() * 1000.0;
    until("all 100 offline deltas caught up", || {
        win.text_after_last_done(lc) == want_c
    })
    .await;
    let resume_caught_ms = t_mend.elapsed().as_secs_f64() * 1000.0;
    for i in 0..100usize {
        let chunk = format!("post-{i:03} ");
        want_c.push_str(&chunk);
        tx.send(AgentEvent::Text {
            delta: chunk,
            phase: None,
        })
        .await
        .unwrap();
    }
    until("post-reconnect stream complete", || {
        win.text_after_last_done(lc) == want_c
    })
    .await;
    let got_c = win.text_after_last_done(lc);
    assert_eq!(got_c, want_c, "reconnect lost or duplicated deltas");
    let (rc_wire_b, rc_wire_f, _, _) = studio.wire.snap();
    let (_, rc_pushes, rc_batches, rc_snaps) = inspect_env_pushes(&studio.tap, tap_c);
    println!(
        "BENCH env reconnect(100 offline + 100 post): first_resumed={resume_first_ms:.2} ms caught_up={resume_caught_ms:.2} ms wire={rc_wire_b} B ({rc_wire_f} f, {rc_pushes} pushes, {rc_batches} batches, {rc_snaps} snaps)"
    );

    // (d) Catch-up after sleep: watcher offline while 2,000 deltas happen.
    // Sub-case D1: 2,000 text deltas + 200 step boundaries (~201 batches, below keep=512).
    net.cut(laptop.key, studio.key);
    until("watcher off for D1", || {
        watch_env.live_status(lc).as_deref() == Some(OFF)
    })
    .await;
    let mut want_d1 = want_c.clone();
    let mut d1_payload = 0usize;
    for i in 0..2000usize {
        let chunk = format!("d1-{i:04} sleep chunk ");
        d1_payload += chunk.len();
        want_d1.push_str(&chunk);
        tx.send(AgentEvent::Text {
            delta: chunk,
            phase: None,
        })
        .await
        .unwrap();
        if (i + 1).is_multiple_of(10) {
            tx.send(step_done(i / 10)).await.unwrap();
        }
    }
    until("host stored D1 deltas", || {
        let s = studio.store.lock().unwrap();
        s.messages(t, 0, 20)
            .unwrap()
            .iter()
            .any(|m| m.body.contains("d1-1999 sleep chunk "))
    })
    .await;
    studio.wire.reset();
    laptop.wire.reset();
    let tap_d1 = studio.tap.lock().unwrap().len();
    let t_d1 = Instant::now();
    assert!(net.mend(laptop.key, studio.key));
    until("D1 caught up", || win.text_after_last_done(lc) == want_d1).await;
    let d1_ms = t_d1.elapsed().as_secs_f64() * 1000.0;
    let (d1_wire_b, d1_wire_f, _, _) = studio.wire.snap();
    let (d1_plain_b, d1_pushes, d1_batches, d1_snaps) = inspect_env_pushes(&studio.tap, tap_d1);
    let d1_mode = if d1_snaps > 0 { "snapshot" } else { "batches" };
    println!(
        "BENCH env catchup D1(2000 deltas / 200 steps): time={d1_ms:.2} ms mode={d1_mode} payload={d1_payload} B plain={d1_plain_b} B wire={d1_wire_b} B ({d1_wire_f} f, {d1_pushes} pushes, {d1_batches} batches, {d1_snaps} snaps)"
    );

    // Sub-case D2: 2,000 text deltas (600 in the test suite) + 600 step boundaries (~601 batches, above keep=512).
    let d2_n = if full { 2000 } else { 600 };
    net.cut(laptop.key, studio.key);
    until("watcher off for D2", || {
        watch_env.live_status(lc).as_deref() == Some(OFF)
    })
    .await;
    let mut want_d2 = want_d1.clone();
    let mut d2_payload = 0usize;
    for i in 0..d2_n {
        let chunk = format!("d2-{i:04} sleep chunk ");
        d2_payload += chunk.len();
        want_d2.push_str(&chunk);
        tx.send(AgentEvent::Text {
            delta: chunk,
            phase: None,
        })
        .await
        .unwrap();
        if i < 600 {
            tx.send(step_done(1000 + i)).await.unwrap();
        }
    }
    until("host stored D2 deltas", || {
        let s = studio.store.lock().unwrap();
        s.messages(t, 0, 20)
            .unwrap()
            .iter()
            .any(|m| m.body.contains(&format!("d2-{:04} sleep chunk ", d2_n - 1)))
    })
    .await;
    studio.wire.reset();
    laptop.wire.reset();
    let tap_d2 = studio.tap.lock().unwrap().len();
    let t_d2 = Instant::now();
    assert!(net.mend(laptop.key, studio.key));
    until("D2 caught up", || win.text_after_last_done(lc) == want_d2).await;
    let d2_ms = t_d2.elapsed().as_secs_f64() * 1000.0;
    // Allow any duplicate reconnect resend in flight to finish so wire totals reflect all frames sent.
    tokio::time::sleep(Duration::from_millis(80)).await;
    let (d2_wire_b, d2_wire_f, _, _) = studio.wire.snap();
    let (d2_plain_b, d2_pushes, d2_batches, d2_snaps) = inspect_env_pushes(&studio.tap, tap_d2);
    let d2_mode = if d2_snaps > 0 { "snapshot" } else { "batches" };
    println!(
        "BENCH env catchup D2({d2_n} deltas / 600 steps): time={d2_ms:.2} ms mode={d2_mode} payload={d2_payload} B plain={d2_plain_b} B wire={d2_wire_b} B ({d2_wire_f} f, {d2_pushes} pushes, {d2_batches} batches, {d2_snaps} snaps)"
    );

    tx.send(AgentEvent::Done {
        summary: String::new(),
    })
    .await
    .unwrap();
    drop(tx);
    run.await.unwrap().unwrap();
}

// ---------------------------------------------------------------------------
// Part 2: seq-peer HostSession <-> MemberSession with SignedEnvelope + Sealed.

struct PeerSide<S> {
    s: S,
    t: Sealed<CountingTransport<seq_peer::transport::MemTransport>>,
    wire: Arc<WireCounter>,
    sink: VecSink,
}

#[test]
fn cross_device_bench_peer_session() {
    let hub = MemHub::new(4096);
    let host_id = Identity::from_seed(&[11; 32]);
    let member_id = Identity::from_seed(&[22; 32]);

    let host_wire = Arc::new(WireCounter::default());
    let mem_wire = Arc::new(WireCounter::default());

    let mut now = T0;

    // (a) Connect: open HostSession + MemberSession -> Welcome -> first delta delivered.
    let t_conn = Instant::now();
    let mut host_s = HostSession::open(
        host_id.clone(),
        &Consent::acknowledge(&host_id, now),
        ChatSpec::new("bench-chat", "Bench", "alex", "Alex"),
        Policy::default(),
        now,
    )
    .unwrap();
    host_s
        .local_op(
            MemberOp::AddAgent {
                member: ChatMember::agent(
                    "claude",
                    "claude",
                    "claude",
                    AgentOrigin::AddedBy { by: "alex".into() },
                ),
                attribution: None,
            },
            now,
        )
        .unwrap();
    host_s
        .local_op(
            MemberOp::AddKnown {
                id: "bo".into(),
                name: "Bo".into(),
                key: member_id.key(),
                access: None,
            },
            now,
        )
        .unwrap();
    let mut mem_s = MemberSession::new(
        member_id.clone(),
        "bo",
        "Bo",
        "bench-chat",
        host_id.key(),
        None,
        Policy::default(),
    );
    mem_s
        .set_consent(Consent::acknowledge(&member_id, now))
        .unwrap();

    let mut host = PeerSide {
        s: host_s,
        t: Sealed::new(
            CountingTransport {
                inner: hub.connect(host_id.key()),
                counter: host_wire.clone(),
            },
            host_id.clone(),
        ),
        wire: host_wire.clone(),
        sink: VecSink::default(),
    };
    let mut mem = PeerSide {
        s: mem_s,
        t: Sealed::new(
            CountingTransport {
                inner: hub.connect(member_id.key()),
                counter: mem_wire.clone(),
            },
            member_id.clone(),
        ),
        wire: mem_wire.clone(),
        sink: VecSink::default(),
    };

    let pump_both = |h: &mut PeerSide<HostSession>, m: &mut PeerSide<MemberSession>, t: i64| {
        h.s.pump(&mut h.t, &mut h.sink, t);
        m.s.pump(&mut m.t, &mut m.sink, t);
    };

    for _ in 0..32 {
        pump_both(&mut host, &mut mem, now);
        if mem.s.roster().is_some_and(|r| r.person("bo").is_some()) {
            break;
        }
    }
    assert!(mem.s.roster().is_some_and(|r| r.person("bo").is_some()));
    let welcome_ms = t_conn.elapsed().as_secs_f64() * 1000.0;
    host.s
        .agent_event(
            "r1",
            "claude",
            AgentEvent::Text {
                delta: "hello ".into(),
                phase: None,
            },
            now,
        )
        .unwrap();
    for _ in 0..16 {
        pump_both(&mut host, &mut mem, now);
        if mem.s.stream("r1").is_some_and(|r| r.text() == "hello ") {
            break;
        }
    }
    assert_eq!(mem.s.stream("r1").unwrap().text(), "hello ");
    let conn_first_ms = t_conn.elapsed().as_secs_f64() * 1000.0;
    let (hw_b, hw_f, _, _) = host.wire.snap();
    let (mw_b, mw_f, _, _) = mem.wire.snap();
    println!(
        "BENCH peer_session connect: welcome={welcome_ms:.2} ms first_delta={conn_first_ms:.2} ms host_wire={hw_b} B ({hw_f} f) member_wire={mw_b} B ({mw_f} f)"
    );

    // (b) 600 deltas: (b1) 5 ms synthetic spacing (batched 50 ms windows), (b2) 50 ms spacing (1 delta/batch).
    for (label, step_ms, run_id) in [
        ("batched_5ms", 5i64, "r_b1"),
        ("per_delta_50ms", 50i64, "r_b2"),
    ] {
        host.wire.reset();
        mem.wire.reset();
        let n = 600usize;
        let mut expected = String::new();
        let mut payload_bytes = 0usize;
        let mut lat_us = Vec::with_capacity(n);
        let t_start = Instant::now();
        for i in 0..n {
            let chunk = delta_chunk(i);
            payload_bytes += chunk.len();
            expected.push_str(&chunk);
            now += step_ms;
            let t0 = Instant::now();
            host.s
                .agent_event(
                    run_id,
                    "claude",
                    AgentEvent::Text {
                        delta: chunk,
                        phase: None,
                    },
                    now,
                )
                .unwrap();
            pump_both(&mut host, &mut mem, now);
            pump_both(&mut host, &mut mem, now);
            lat_us.push(t0.elapsed().as_secs_f64() * 1_000_000.0);
        }
        now += 100;
        for _ in 0..32 {
            pump_both(&mut host, &mut mem, now);
            if mem.s.stream(run_id).is_some_and(|r| r.text() == expected) {
                break;
            }
        }
        assert_eq!(mem.s.stream(run_id).unwrap().text(), expected);
        let wall_ms = t_start.elapsed().as_secs_f64() * 1000.0;
        let (tx_b, tx_f, _, _) = host.wire.snap();
        let (ack_b, ack_f, _, _) = mem.wire.snap();
        println!(
            "BENCH peer_session stream({label}, 600 deltas): wall={wall_ms:.2} ms cpu_p50={:.1} us cpu_p95={:.1} us cpu_p99={:.1} us | payload={payload_bytes} B wire_tx={tx_b} B ({tx_f} f) wire_ack={ack_b} B ({ack_f} f) | wire/delta={:.1} B ({:.2}x)",
            pct(&lat_us, 0.50),
            pct(&lat_us, 0.95),
            pct(&lat_us, 0.99),
            tx_b as f64 / n as f64,
            tx_b as f64 / payload_bytes as f64
        );
    }

    // (c) Reconnect mid-stream (drop transport after 100 deltas, emit 100 offline, restore, emit 100 more).
    let mut expected_c = String::new();
    for i in 0..100usize {
        let chunk = format!("pre-{i:03} ");
        expected_c.push_str(&chunk);
        now += 50;
        host.s
            .agent_event(
                "r_c",
                "claude",
                AgentEvent::Text {
                    delta: chunk,
                    phase: None,
                },
                now,
            )
            .unwrap();
        pump_both(&mut host, &mut mem, now);
        pump_both(&mut host, &mut mem, now);
    }
    assert_eq!(mem.s.stream("r_c").unwrap().text(), expected_c);
    let applied_before = mem.s.stream("r_c").unwrap().applied();
    let upto_before = mem.s.stream("r_c").unwrap().upto();

    hub.disconnect(member_id.key());
    pump_both(&mut host, &mut mem, now);
    for i in 0..100usize {
        let chunk = format!("off-{i:03} ");
        expected_c.push_str(&chunk);
        now += 50;
        host.s
            .agent_event(
                "r_c",
                "claude",
                AgentEvent::Text {
                    delta: chunk,
                    phase: None,
                },
                now,
            )
            .unwrap();
        host.s.pump(&mut host.t, &mut host.sink, now);
    }

    host.wire.reset();
    let t_rec = Instant::now();
    mem.t = Sealed::new(
        CountingTransport {
            inner: hub.connect(member_id.key()),
            counter: mem_wire.clone(),
        },
        member_id.clone(),
    );
    for _ in 0..64 {
        pump_both(&mut host, &mut mem, now);
        if mem.s.stream("r_c").is_some_and(|r| r.text() == expected_c) {
            break;
        }
    }
    let rec_ms = t_rec.elapsed().as_secs_f64() * 1000.0;
    assert_eq!(mem.s.stream("r_c").unwrap().text(), expected_c);
    for i in 0..100usize {
        let chunk = format!("post-{i:03} ");
        expected_c.push_str(&chunk);
        now += 50;
        host.s
            .agent_event(
                "r_c",
                "claude",
                AgentEvent::Text {
                    delta: chunk,
                    phase: None,
                },
                now,
            )
            .unwrap();
        pump_both(&mut host, &mut mem, now);
        pump_both(&mut host, &mut mem, now);
    }
    assert_eq!(mem.s.stream("r_c").unwrap().text(), expected_c);
    let applied_after = mem.s.stream("r_c").unwrap().applied();
    let upto_after = mem.s.stream("r_c").unwrap().upto();
    let (rc_b, rc_f, _, _) = host.wire.snap();
    println!(
        "BENCH peer_session reconnect(100 offline + 100 post): catchup={rec_ms:.2} ms wire={rc_b} B ({rc_f} f) upto_delta={} applied_batches={}",
        upto_after - upto_before,
        applied_after - applied_before
    );

    // (d) Catch-up after sleep: member offline while 2,000 deltas happen.
    // D1: 10 ms spacing -> ~400 batches (< keep=512); D2: 20 ms spacing -> ~800 batches (> keep=512).
    for (label, step_ms, run_id) in [
        ("400_batches", 10i64, "r_d1"),
        ("800_batches", 20i64, "r_d2"),
    ] {
        now += 100;
        host.s
            .agent_event(
                run_id,
                "claude",
                AgentEvent::Text {
                    delta: "start ".into(),
                    phase: None,
                },
                now,
            )
            .unwrap();
        for _ in 0..16 {
            pump_both(&mut host, &mut mem, now);
            if mem.s.stream(run_id).is_some_and(|r| r.text() == "start ") {
                break;
            }
        }
        assert_eq!(mem.s.stream(run_id).unwrap().text(), "start ");
        let applied_start = mem.s.stream(run_id).unwrap().applied();

        hub.disconnect(member_id.key());
        pump_both(&mut host, &mut mem, now);

        let mut want = String::from("start ");
        let mut payload = 0usize;
        for i in 0..2000usize {
            let chunk = delta_chunk(i);
            payload += chunk.len();
            want.push_str(&chunk);
            now += step_ms;
            host.s
                .agent_event(
                    run_id,
                    "claude",
                    AgentEvent::Text {
                        delta: chunk,
                        phase: None,
                    },
                    now,
                )
                .unwrap();
            host.s.pump(&mut host.t, &mut host.sink, now);
        }
        now += 100;
        host.s.pump(&mut host.t, &mut host.sink, now);

        host.wire.reset();
        mem.wire.reset();
        let t_cu = Instant::now();
        mem.t = Sealed::new(
            CountingTransport {
                inner: hub.connect(member_id.key()),
                counter: mem_wire.clone(),
            },
            member_id.clone(),
        );
        let mut rounds = 0u64;
        for _ in 0..512 {
            rounds += 1;
            pump_both(&mut host, &mut mem, now);
            if mem.s.stream(run_id).is_some_and(|r| r.text() == want) {
                break;
            }
        }
        let cu_ms = t_cu.elapsed().as_secs_f64() * 1000.0;
        let stream = mem.s.stream(run_id).unwrap();
        assert_eq!(stream.text(), want);
        let applied_diff = stream.applied() - applied_start;
        let (cu_b, cu_f, _, _) = host.wire.snap();
        let mode = if applied_diff == 0 {
            "snapshot"
        } else {
            "batches"
        };
        println!(
            "BENCH peer_session catchup({label}, 2000 deltas): time={cu_ms:.2} ms rounds={rounds} mode={mode} applied_batches={applied_diff} payload={payload} B wire={cu_b} B ({cu_f} f)"
        );
    }
}
