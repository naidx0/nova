use super::*;
use seq_peer::transport::LinkStatus;
use sequence_core::memlayers::{Layer, MemOpts, Place, Who};
use sequence_core::sync::Mutex;
use sequence_core::Store;
use std::sync::Arc;

/// Machines joined by links a test makes and cuts; every frame sent is recorded (plaintext: these tests do not seal).
#[derive(Default)]
struct World {
    queues: HashMap<KeyId, VecDeque<Received>>,
    links: HashSet<(KeyId, KeyId)>,
    sent: Vec<(KeyId, KeyId, Vec<u8>)>,
    /// A slow link: each frame arrives this many ms of the test clock after it was sent, in order, and none is lost.
    delay: i64,
    held: VecDeque<(i64, KeyId, Received)>,
}

thread_local! {
    static NOW: std::cell::Cell<i64> = const { std::cell::Cell::new(1_000_000) };
}

/// The test clock (ms): it moves only when a test says, so timing against `ask_ms` is exact on any machine.
fn test_now() -> i64 {
    NOW.with(|c| c.get())
}

fn tick(ms: i64) {
    NOW.with(|c| c.set(c.get() + ms));
}

/// Devices whose engines read the test clock.
fn clocked(w: &Wire, n: u8, cfg: Config) -> Vec<Dev> {
    let mut d = devs(w, n, cfg);
    for x in d.iter_mut() {
        x.eng.set_clock(test_now);
    }
    d
}

#[derive(Clone, Default)]
struct Wire(Arc<Mutex<World>>);

fn pair(a: KeyId, b: KeyId) -> (KeyId, KeyId) {
    (a.min(b), a.max(b))
}

impl Wire {
    fn w(&self) -> std::sync::MutexGuard<'_, World> {
        self.0.lock().unwrap()
    }

    fn end(&self, k: KeyId) -> End {
        self.w().queues.entry(k).or_default();
        End { k, w: self.clone() }
    }

    fn link(&self, a: KeyId, b: KeyId) {
        let mut w = self.w();
        if w.links.insert(pair(a, b)) {
            w.queues
                .entry(a)
                .or_default()
                .push_back(Received::Link(LinkEvent::PeerUp(b)));
            w.queues
                .entry(b)
                .or_default()
                .push_back(Received::Link(LinkEvent::PeerUp(a)));
        }
    }

    /// The connection drops: what was in flight between the two is lost.
    fn cut(&self, a: KeyId, b: KeyId) {
        let mut w = self.w();
        if !w.links.remove(&pair(a, b)) {
            return;
        }
        for (me, other) in [(a, b), (b, a)] {
            let q = w.queues.entry(me).or_default();
            q.retain(|r| !matches!(r, Received::Frame { from, .. } if *from == other));
            q.push_back(Received::Link(LinkEvent::PeerDown(other)));
        }
    }

    /// `me` is told its dial to `other` is unhealthy; the link itself stays up.
    fn degrade(&self, me: KeyId, other: KeyId) {
        self.w()
            .queues
            .entry(me)
            .or_default()
            .push_back(Received::Link(LinkEvent::PeerDegraded(other)));
    }

    /// What `from` sent that `to` has not read is lost, and the connection stays up.
    fn lose(&self, from: KeyId, to: KeyId) {
        let mut w = self.w();
        let q = w.queues.entry(to).or_default();
        q.retain(|r| !matches!(r, Received::Frame { from: f, .. } if *f == from));
    }

    fn quiet(&self) -> bool {
        let w = self.w();
        w.held.is_empty() && w.queues.values().all(|q| q.is_empty())
    }

    /// Every frame sent so far, decoded.
    fn frames(&self) -> Vec<(KeyId, KeyId, Frame)> {
        self.w()
            .sent
            .iter()
            .map(|(a, b, f)| (*a, *b, crate::json_from_slice(f).unwrap()))
            .collect()
    }

    fn bytes(&self) -> Vec<u8> {
        self.w()
            .sent
            .iter()
            .flat_map(|(_, _, f)| f.clone())
            .collect()
    }

    /// Put a frame on the wire as `from` (a forger).
    fn inject(&self, from: KeyId, to: KeyId, f: &Frame) {
        let bytes = crate::json_to_vec(f).unwrap();
        self.w()
            .queues
            .entry(to)
            .or_default()
            .push_back(Received::Frame { from, bytes });
    }
}

struct End {
    k: KeyId,
    w: Wire,
}

impl Transport for End {
    fn local(&self) -> KeyId {
        self.k
    }
    fn send(&mut self, to: &Route, bytes: Vec<u8>) -> Result<(), TransportError> {
        let Route::Peer(to) = to else {
            return Err(TransportError::Closed);
        };
        let mut w = self.w.w();
        if !w.links.contains(&pair(self.k, *to)) {
            return Err(TransportError::Offline);
        }
        w.sent.push((self.k, *to, bytes.clone()));
        let f = Received::Frame {
            from: self.k,
            bytes,
        };
        if w.delay == 0 {
            w.queues.entry(*to).or_default().push_back(f);
        } else {
            let due = test_now() + w.delay;
            w.held.push_back((due, *to, f));
        }
        Ok(())
    }
    fn try_recv(&mut self) -> Option<Received> {
        let mut w = self.w.w();
        let now = test_now();
        while w.held.front().is_some_and(|(due, ..)| *due <= now) {
            if let Some((_, to, f)) = w.held.pop_front() {
                w.queues.entry(to).or_default().push_back(f);
            }
        }
        w.queues.get_mut(&self.k)?.pop_front()
    }
    fn status(&self) -> LinkStatus {
        LinkStatus::Online
    }
}

struct Dev {
    id: Identity,
    store: Store,
    eng: Engine,
    t: End,
    members: Keys,
}

impl Dev {
    fn key(&self) -> KeyId {
        self.id.key()
    }
    fn pump(&mut self) -> Pumped {
        self.eng.pump(&mut self.t, &self.store, &self.members)
    }
    fn device(&self) -> String {
        self.store.mem_device().unwrap()
    }
    fn export(&self) -> String {
        crate::json_to_string(&self.store.mem_export().unwrap()).unwrap()
    }
    fn texts(&self) -> Vec<String> {
        let mut v: Vec<String> = self
            .store
            .mem_export()
            .unwrap()
            .entries
            .into_iter()
            .map(|e| e.text)
            .collect();
        v.sort();
        v
    }
}

fn small() -> Config {
    Config {
        batch_bytes: 1 << 20,
        batch_ops: 5,
        window: 2,
        ..Config::default()
    }
}

/// Devices of one person, each in the others' circle, each named there with its own device id.
fn devs(w: &Wire, n: u8, cfg: Config) -> Vec<Dev> {
    let ids: Vec<Identity> = (1..=n).map(|i| Identity::from_seed(&[i; 32])).collect();
    let stores: Vec<Store> = ids.iter().map(|_| Store::memory_db().unwrap()).collect();
    let keys = Keys {
        members: ids.iter().map(|i| i.key()).collect(),
        devices: ids
            .iter()
            .zip(&stores)
            .map(|(i, s)| (s.mem_device().unwrap(), i.key()))
            .collect(),
        ..Keys::default()
    };
    ids.into_iter()
        .zip(stores)
        .map(|(id, store)| Dev {
            t: w.end(id.key()),
            eng: Engine::new(id.clone(), SyncState::default(), cfg),
            store,
            members: keys.clone(),
            id,
        })
        .collect()
}

fn remember(s: &Store, text: &str, local_only: bool) {
    let opts = MemOpts {
        local_only,
        ..MemOpts::default()
    };
    s.mem_remember(
        &Who::Person("me".into()),
        &Place::default(),
        Layer::Person,
        text,
        &opts,
    )
    .unwrap();
}

fn notes(d: &mut Dev, n: usize, tag: &str) {
    for i in 0..n {
        remember(&d.store, &format!("{tag} note number {i}"), false);
    }
    d.eng.nudge();
}

/// Pump everyone until nothing moves (bounded).
fn settle(w: &Wire, devs: &mut [Dev]) {
    for _ in 0..10_000 {
        for d in devs.iter_mut() {
            d.pump();
        }
        if w.quiet() && devs.iter().all(|d| d.eng.settled()) {
            return;
        }
    }
    let why: Vec<String> = devs
        .iter()
        .map(|d| {
            format!(
                "{:?} settled {} err {:?}",
                d.eng.stats(),
                d.eng.settled(),
                d.eng.last_error()
            )
        })
        .collect();
    panic!("did not settle (quiet {}): {why:#?}", w.quiet());
}

#[test]
fn two_devices_take_each_others_notes_and_end_with_the_same_export() {
    let w = Wire::default();
    let mut d = devs(&w, 2, small());
    notes(&mut d[0], 40, "laptop");
    notes(&mut d[1], 30, "studio");
    w.link(d[0].key(), d[1].key());
    settle(&w, &mut d);
    assert_eq!(d[0].texts().len(), 70);
    assert_eq!(
        d[0].export(),
        d[1].export(),
        "the same notes, history and ids"
    );
    for x in &d {
        let s = x.eng.stats();
        assert_eq!(
            (s.ops_dup, s.refused, s.errors),
            (0, 0, 0),
            "{s:?} {:?}",
            x.eng.last_error()
        );
    }
    assert_eq!(d[1].eng.stats().ops_applied, 40);
    assert_eq!(d[0].eng.stats().ops_applied, 30);
    // Batches of 5 ending at a signed head; a whole offer is applied in one call.
    let ops: Vec<usize> = w
        .frames()
        .into_iter()
        .filter_map(|(a, _, f)| match f {
            Frame::Ops { ops, .. } if a == d[0].key() => Some(ops.len()),
            _ => None,
        })
        .collect();
    assert_eq!(ops, vec![5; 8]);
    // A note made later goes over on its own, by the log's nudge.
    remember(&d[1].store, "A later note", false);
    d[1].eng.nudge();
    settle(&w, &mut d);
    assert!(d[0].texts().contains(&"A later note".to_string()));
    assert_eq!(d[0].export(), d[1].export());
    assert_eq!(d[0].eng.stats().ops_dup, 0);
}

/// A dial that turns unhealthy keeps the computer in the circle (frames stay queued), unlike a drop, which parts it:
/// the open rounds survive and a later note still crosses without a new link.
#[test]
fn a_degraded_peer_stays_up_and_keeps_its_rounds_unlike_a_dropped_one() {
    let w = Wire::default();
    // An idle pump renews synced_at. Compare the full peer records at the same instant.
    let mut d = clocked(&w, 2, small());
    w.link(d[0].key(), d[1].key());
    settle(&w, &mut d);
    let before = d[0].eng.peers();
    w.degrade(d[0].key(), d[1].key());
    w.degrade(d[1].key(), d[0].key());
    settle(&w, &mut d);
    assert_eq!(d[0].eng.peers(), before, "a degraded dial parts nothing");
    notes(&mut d[0], 3, "after degraded");
    settle(&w, &mut d);
    assert_eq!(d[1].texts().len(), 3, "still up: the notes crossed");
    assert_eq!(d[0].export(), d[1].export());

    w.cut(d[0].key(), d[1].key());
    settle(&w, &mut d);
    notes(&mut d[0], 1, "after drop");
    settle(&w, &mut d);
    assert_eq!(d[1].texts().len(), 3, "a drop parts it: nothing crosses");
}

/// `n` notes written on each of two computers one at a time, each synced before the next: the steps SQLite ran on
/// both computers for the syncs (the writes themselves not counted) and the bytes the syncs put on the wire.
fn one_at_a_time(n: usize) -> (u64, usize) {
    let w = Wire::default();
    let mut d = devs(&w, 2, Config::default());
    w.link(d[0].key(), d[1].key());
    settle(&w, &mut d);
    let (mut steps, mut bytes) = (0, 0);
    for i in 0..n {
        for k in 0..2 {
            remember(&d[k].store, &format!("note {i} from {k}"), false);
            d[k].eng.nudge();
            let sent = w.w().sent.len();
            let counted: Vec<_> = d
                .iter_mut()
                .map(|dev| dev.store.count_steps().unwrap())
                .collect();
            settle(&w, &mut d);
            steps += counted.iter().map(|c| c.get()).sum::<u64>();
            bytes += w.w().sent[sent..]
                .iter()
                .map(|(_, _, f)| f.len())
                .sum::<usize>();
        }
    }
    assert_eq!(d[0].texts().len(), 2 * n);
    assert_eq!(d[0].export(), d[1].export());
    assert_eq!(d[1].eng.stats().ops_applied, n as u64);
    (steps, bytes)
}

/// Notes written one at a time, each synced before the next, both ways: each take folds onto the receiver's tables
/// (it was a full rebuild per take, about 13 s for 400). The cost is counted, not timed, since a slow runner's CPU
/// time reached a fixed budget with the fold working: 200 notes each way cost ten times what 20 do, in SQLite steps
/// and in bytes on the wire. Anything a sync reads in full (a rebuild, one row-reading scan of the log on either side)
/// adds a square. The counts are exact (within a step and 0.2% of bytes, run to run), so the bounds sit close: measured
/// ratios 9.94 (steps) and 10.05 (bytes), 7,091 to 7,132 steps and 1,382 to 1,388 bytes an exchange (both computers);
/// the ceiling catches the same work done twice at both sizes. SQLite counts a bare `count(*)` in one step, unseen.
#[test]
fn two_hundred_notes_each_way_one_at_a_time_cost_ten_times_twenty() {
    const STEPS_AN_EXCHANGE: u64 = 7_500;
    const BYTES_AN_EXCHANGE: usize = 1_500;
    let wall = std::time::Instant::now();
    let (steps20, bytes20) = one_at_a_time(20);
    let (steps, bytes) = one_at_a_time(200);
    println!("20 each way: {steps20} steps, {bytes20} bytes; 200: {steps} steps, {bytes} bytes");
    // Raise a ceiling only for work each exchange now does on purpose (a SQLite upgrade, a new query or trigger per
    // exchange, a new field in every frame), to the new count plus the same margin; anything else is work done twice.
    for (exchanges, steps, bytes) in [(40, steps20, bytes20), (400, steps, bytes)] {
        assert!(
            steps < STEPS_AN_EXCHANGE * exchanges as u64,
            "{steps} steps for {exchanges} exchanges, over the ceiling of {STEPS_AN_EXCHANGE} an exchange: raise it only \
             for work each exchange does on purpose (a SQLite upgrade, a new query or trigger per exchange)"
        );
        assert!(
            bytes < BYTES_AN_EXCHANGE * exchanges,
            "{bytes} bytes for {exchanges} exchanges, over the ceiling of {BYTES_AN_EXCHANGE} an exchange: raise it only \
             for a new field in every frame"
        );
    }
    assert!(
        steps * 10 < 103 * steps20,
        "{steps} steps for 200 against {steps20} for 20"
    );
    assert!(
        bytes * 10 < 103 * bytes20,
        "{bytes} bytes for 200 against {bytes20} for 20"
    );
    // A hang guard only, far above any runner: the cost is the counts above.
    assert!(
        wall.elapsed() < std::time::Duration::from_secs(60),
        "{:?}",
        wall.elapsed()
    );
}

/// A chain taken in many small batches keeps only the heads a batch must end at (it kept one per batch, without end),
/// and a computer that never met the chain's device still gets it whole through this one, in batches within budget.
#[test]
fn kept_heads_stay_bounded_over_many_batches_and_still_pass_the_chain_on() {
    let w = Wire::default();
    let mut d = devs(&w, 3, small());
    w.link(d[0].key(), d[1].key());
    for i in 0..60 {
        remember(&d[0].store, &format!("note {i}"), false);
        d[0].eng.nudge();
        settle(&w, &mut d);
    }
    let laptop = d[0].device();
    assert_eq!(d[1].store.mem_vector().unwrap()[&laptop], 60);
    let kept = d[1].eng.state().heads[&laptop].clone();
    // Two kept heads in a row span more than one batch (5 operations): at most 2 per 5, never one per batch taken.
    assert!(kept.len() <= 2 * 60 / 5 + 1, "{}", kept.len());
    assert!(kept
        .windows(2)
        .all(|p| p[1].head.head.seq - p[0].head.head.seq <= 5));
    assert_eq!(kept.last().unwrap().head.head.seq, 60);
    w.cut(d[0].key(), d[1].key());
    w.link(d[1].key(), d[2].key());
    settle(&w, &mut d);
    assert_eq!(d[2].export(), d[0].export());
    let sizes: Vec<usize> = w
        .frames()
        .into_iter()
        .filter_map(|(a, b, f)| match f {
            Frame::Ops { ops, head, .. } if a == d[1].key() && b == d[2].key() => {
                assert_eq!(head.key, d[0].key().to_hex());
                Some(ops.len())
            }
            _ => None,
        })
        .collect();
    assert!(sizes.iter().all(|n| *n <= 2 * 5), "{sizes:?}");
    assert_eq!(sizes.iter().sum::<usize>(), 60);
    // The default budget keeps one head for 60 single notes.
    let w = Wire::default();
    let mut d = devs(&w, 2, Config::default());
    w.link(d[0].key(), d[1].key());
    for i in 0..60 {
        remember(&d[0].store, &format!("note {i}"), false);
        d[0].eng.nudge();
        settle(&w, &mut d);
    }
    assert_eq!(d[1].eng.state().heads[&d[0].device()].len(), 1);
}

/// The Devices page's line for each computer: busy while an offer is in flight, in sync with a time once nothing is,
/// stuck once what it sent is refused, and the time kept after it leaves.
#[test]
fn the_sync_with_each_computer_says_whether_it_is_busy_stuck_or_in_sync() {
    let w = Wire::default();
    let mut d = devs(&w, 2, small());
    notes(&mut d[0], 20, "laptop");
    let (laptop, studio) = (d[0].key(), d[1].key());
    assert!(d[1].eng.peers().is_empty(), "never met");
    w.link(laptop, studio);
    for _ in 0..3 {
        d[0].pump();
        d[1].pump();
    }
    let mid = d[0].eng.peers();
    assert_eq!(mid.len(), 1);
    assert!(mid[0].key == studio && mid[0].status == PeerSyncStatus::Busy);
    settle(&w, &mut d);
    let done = d[1].eng.peers()[0].clone();
    assert!(
        done.status == PeerSyncStatus::Synced && done.synced_at.is_some(),
        "{done:?}"
    );
    // A batch it refuses: stuck until something from it is taken.
    let round = round_of(&w, laptop, studio);
    let mut ops = d[0].store.mem_ops_since(&d[0].device(), 0).unwrap();
    ops.truncate(2);
    let head = Head {
        device: d[0].device(),
        seq: 2,
        hash: ops[1].hash.clone(),
    }
    .sign(&studio.to_hex(), |m| d[1].id.sign(m));
    w.inject(
        laptop,
        studio,
        &Frame::Ops {
            round,
            ops,
            head,
            more: false,
        },
    );
    d[1].pump();
    assert_eq!(d[1].eng.peers()[0].status, PeerSyncStatus::Stuck);
    w.cut(laptop, studio);
    settle(&w, &mut d);
    let gone = d[1].eng.peers()[0].clone();
    assert_eq!(gone.status, PeerSyncStatus::Offline, "{gone:?}");
    assert!(gone.synced_at >= done.synced_at && gone.synced_at.is_some());
}

/// Every combination of the three facts has one name, so a page cannot pick its own winner. A status is read from the
/// facts on each pump and any status can follow any other, so this table is the machine, not a list of moves.
#[test]
fn each_combination_of_the_sync_facts_has_one_status() {
    use PeerSyncStatus::{Busy, Offline, Stuck, Synced};
    // (open, busy, stuck) -> status, word on the Devices page.
    let table = [
        ((false, false, false), Offline, None),
        ((false, true, false), Offline, None), // half a round with work queued has no name of its own
        ((true, false, false), Synced, Some("synced")),
        ((true, true, false), Busy, Some("syncing")),
        ((false, false, true), Stuck, Some("stuck")),
        ((false, true, true), Stuck, Some("stuck")),
        ((true, false, true), Stuck, Some("stuck")),
        ((true, true, true), Stuck, Some("stuck")),
    ];
    // Derived, not counted: a repeated row cannot stand in for a missing combination.
    let every: BTreeSet<(bool, bool, bool)> = (0..8u8)
        .map(|n| (n & 4 != 0, n & 2 != 0, n & 1 != 0))
        .collect();
    let listed: BTreeSet<(bool, bool, bool)> = table.iter().map(|r| r.0).collect();
    assert_eq!(listed, every, "the table covers every combination");
    assert_eq!(table.len(), every.len(), "and names each one once");
    for ((open, busy, stuck), status, word) in table {
        assert_eq!(
            PeerSyncStatus::of(open, busy, stuck),
            status,
            "{open} {busy} {stuck}"
        );
        assert_eq!(status.word(), word, "{status:?}");
    }
}

#[test]
fn a_round_is_waiting_until_the_other_computers_hello_comes() {
    let w = Wire::default();
    let mut d = devs(&w, 2, small());
    w.link(d[0].key(), d[1].key());
    d[0].pump();
    assert!(
        d[0].eng.waiting(),
        "its Hello went, the other's has not come"
    );
    assert!(d[0].eng.settled(), "nothing to send or apply");
    d[1].pump();
    d[0].pump();
    assert!(!d[0].eng.waiting() && !d[1].eng.waiting());
    // A computer outside the circle never keeps it waiting.
    let x = Identity::from_seed(&[9; 32]).key();
    w.link(d[0].key(), x);
    d[0].pump();
    assert!(!d[0].eng.waiting());
}

#[test]
fn a_cut_connection_resumes_from_the_vector_with_nothing_sent_twice() {
    let w = Wire::default();
    let mut d = devs(&w, 2, small());
    notes(&mut d[0], 60, "laptop");
    w.link(d[0].key(), d[1].key());
    let mut steps = 0;
    while d[1].eng.stats().ops_in < 10 {
        d[0].pump();
        d[1].pump();
        steps += 1;
        assert!(steps < 100);
    }
    let got = d[1].eng.stats().ops_in;
    assert!(got < 60, "cut mid-offer ({got} of 60 arrived)");
    w.cut(d[0].key(), d[1].key());
    d[1].pump();
    // What arrived is applied when the connection drops, so the vector says it is held.
    let held = d[1].store.mem_vector().unwrap()[&d[0].device()];
    assert_eq!(held as u64, got, "everything that arrived was applied");
    d[0].pump();
    w.link(d[0].key(), d[1].key());
    settle(&w, &mut d);
    let s = d[1].eng.stats();
    assert_eq!(s.ops_dup, 0, "nothing sent twice: {s:?}");
    assert_eq!(s.ops_in, 60, "{s:?}");
    assert_eq!(s.ops_applied, 60);
    assert_eq!(d[0].export(), d[1].export());
    // The second round started where the first stopped.
    let first: Vec<i64> = w
        .frames()
        .into_iter()
        .filter_map(|(_, _, f)| match f {
            Frame::Ops { ops, .. } => Some(ops[0].seq),
            _ => None,
        })
        .collect();
    assert!(first.windows(2).all(|p| p[1] > p[0]), "{first:?}");
}

#[test]
fn a_note_kept_on_one_device_is_in_no_frame() {
    for local_only in [true, false] {
        let w = Wire::default();
        let mut d = devs(&w, 2, small());
        remember(&d[0].store, "The wifi is slow", false);
        remember(
            &d[0].store,
            "Private: the spare key is under the mat",
            local_only,
        );
        d[0].eng.nudge();
        w.link(d[0].key(), d[1].key());
        settle(&w, &mut d);
        let bytes = String::from_utf8_lossy(&w.bytes()).into_owned();
        assert!(
            bytes.contains("The wifi is slow"),
            "control: a shared note travels"
        );
        assert_eq!(
            bytes.contains("spare key"),
            !local_only,
            "a device-only note is in no frame; with the flag off it is (local_only {local_only})"
        );
        assert_eq!(d[1].texts().len(), if local_only { 1 } else { 2 });
    }
}

#[test]
fn a_chain_passes_through_a_third_computer_with_its_signatures() {
    let w = Wire::default();
    let mut d = devs(&w, 3, small());
    notes(&mut d[0], 12, "laptop");
    notes(&mut d[2], 7, "phone");
    // The laptop and the phone are never online together: the studio carries both ways.
    w.link(d[0].key(), d[1].key());
    w.link(d[1].key(), d[2].key());
    settle(&w, &mut d);
    assert_eq!(d[2].texts().len(), 19);
    assert_eq!(d[0].export(), d[2].export());
    assert_eq!(d[1].export(), d[2].export());
    let laptop = d[0].device();
    // The laptop's chain came signed by the laptop, through the studio: every batch the studio sent of that chain ends
    // at a laptop head (the circle names the laptop's device id with its key alone).
    let mut passed = 0;
    for (from, to, f) in w.frames() {
        if let Frame::Ops { ops, head, .. } = f {
            if from == d[1].key() && to == d[2].key() && ops[0].device == laptop {
                assert_eq!(head.key, d[0].key().to_hex());
                passed += 1;
            }
        }
    }
    assert_eq!(passed, 3);
    assert_eq!(
        d[1].eng.take_state().map(|s| s.heads[&laptop].len()),
        Some(3)
    );
}

/// The round `to` opened with `from` (its last Hello to it).
/// A frame can be lost while the connection stays up (the transport promises no delivery). The computer whose Hello
/// was lost looks whole to itself; the other one has a round open and none from it, and asks.
#[test]
fn a_lost_hello_is_asked_for_again_and_the_notes_arrive() {
    let w = Wire::default();
    let cfg = Config {
        ask_ms: 30,
        ..small()
    };
    let mut d = devs(&w, 2, cfg);
    notes(&mut d[0], 3, "laptop");
    let (laptop, studio) = (d[0].key(), d[1].key());
    w.link(laptop, studio);
    d[1].pump();
    w.lose(studio, laptop);
    let asks = |w: &Wire| {
        let all = w.frames();
        let ask = |f: &(KeyId, KeyId, Frame)| matches!(f.2, Frame::Hello { again: true, .. });
        all.iter().filter(|f| ask(f)).count()
    };
    for _ in 0..5 {
        d[0].pump();
        d[1].pump();
    }
    assert!(
        d[1].texts().is_empty() && asks(&w) == 0,
        "not asked before its time"
    );
    // While the other computer is silent it is asked once per `ask_ms`, not on every pass.
    let silent = std::time::Instant::now();
    for _ in 0..40 {
        std::thread::sleep(std::time::Duration::from_millis(3));
        d[0].pump();
    }
    let (n, ms) = (asks(&w), silent.elapsed().as_millis() as usize);
    assert!(n >= 1 && (n - 1) * 30 <= ms, "{n} asks in {ms} ms");
    let until = std::time::Instant::now() + std::time::Duration::from_secs(5);
    while d[1].texts().len() < 3 && std::time::Instant::now() < until {
        std::thread::sleep(std::time::Duration::from_millis(5));
        d[0].pump();
        d[1].pump();
    }
    assert_eq!(d[1].texts().len(), 3, "{:?}", d[0].eng.stats());
    // Asked by the computer that missed the Hello, and only while it was missing.
    let from_laptop = w
        .frames()
        .iter()
        .all(|(a, _, f)| !matches!(f, Frame::Hello { again: true, .. }) || *a == laptop);
    let asked = asks(&w);
    assert!(from_laptop && asked >= 1, "{asked}");
    std::thread::sleep(std::time::Duration::from_millis(60));
    settle(&w, &mut d);
    assert_eq!(asks(&w), asked, "both rounds are open: nothing more to ask");
}

/// A batch or its receipt lost while the connection stays up left the round waiting on it for good: the sender's window
/// never moved and nothing asked again, so the notes never arrived and the sync never settled. A round with something in
/// flight and no receipt for `ask_ms` is asked again, and the notes arrive once, with nothing applied twice.
#[test]
fn a_lost_batch_or_receipt_is_asked_for_again_and_the_notes_arrive() {
    for lost_receipt in [false, true] {
        let w = Wire::default();
        let cfg = Config {
            ask_ms: 30,
            ..small()
        };
        let mut d = clocked(&w, 2, cfg);
        notes(&mut d[0], 3, "laptop");
        let (laptop, studio) = (d[0].key(), d[1].key());
        w.link(laptop, studio);
        let batch = |w: &Wire| {
            w.frames()
                .iter()
                .any(|(a, _, f)| *a == laptop && matches!(f, Frame::Ops { .. }))
        };
        for _ in 0..50 {
            d[0].pump();
            if batch(&w) {
                break;
            }
            d[1].pump();
        }
        assert!(batch(&w), "control: the batch went");
        if lost_receipt {
            d[1].pump();
            w.lose(studio, laptop);
            assert_eq!(d[1].texts().len(), 3, "control: the batch arrived");
        } else {
            w.lose(laptop, studio);
        }
        for _ in 0..1000 {
            if d[1].texts().len() == 3 && d.iter().all(|x| x.eng.settled()) {
                break;
            }
            tick(5);
            d[0].pump();
            d[1].pump();
        }
        let s = d[1].eng.stats();
        assert_eq!(d[1].texts().len(), 3, "lost receipt {lost_receipt}: {s:?}");
        assert!(
            d.iter().all(|x| x.eng.settled()),
            "lost receipt {lost_receipt}: {:?} / {s:?}",
            d[0].eng.stats()
        );
        assert_eq!(
            (s.ops_in, s.ops_dup, s.ops_applied),
            (3, 0, 3),
            "each arrived once: {s:?}"
        );
        let asks = w
            .frames()
            .iter()
            .filter(|(a, _, f)| *a == laptop && matches!(f, Frame::Hello { again: true, .. }))
            .count();
        assert_eq!(asks, 1, "lost receipt {lost_receipt}: asked once");
    }
}

/// A slow link that loses nothing: every frame arrives, in order, a round trip (50 ms) later than `ask_ms` (30). The first
/// slow receipt is asked about once; that ask doubles the wait for the next past the round trip, so the transfer finishes
/// instead of asking again behind its own batches for good, and what the ask made stale is at most a window. On the test
/// clock, so a busy machine cannot stretch a round trip past the doubled wait.
#[test]
fn a_slow_link_that_loses_nothing_is_asked_about_once_and_finishes() {
    let w = Wire::default();
    let cfg = Config {
        ask_ms: 30,
        ..small()
    };
    w.w().delay = 25;
    let mut d = clocked(&w, 2, cfg);
    notes(&mut d[0], 20, "laptop");
    let (laptop, studio) = (d[0].key(), d[1].key());
    w.link(laptop, studio);
    for _ in 0..10_000 {
        if d[1].texts().len() == 20 && w.quiet() && d.iter().all(|x| x.eng.settled()) {
            break;
        }
        tick(1);
        d[0].pump();
        d[1].pump();
    }
    let (a, b) = (d[0].eng.stats(), d[1].eng.stats());
    assert_eq!(d[1].texts().len(), 20, "laptop {a:?} studio {b:?}");
    assert!(
        d.iter().all(|x| x.eng.settled()),
        "laptop {a:?} studio {b:?}"
    );
    let asks = w
        .frames()
        .iter()
        .filter(|(f, _, x)| *f == laptop && matches!(x, Frame::Hello { again: true, .. }))
        .count();
    assert_eq!(
        asks, 1,
        "one ask, for the first receipt slower than ask_ms: laptop {a:?} studio {b:?}"
    );
    assert!(
        a.stale <= cfg.window as u64 && b.stale <= cfg.window as u64,
        "laptop {a:?} studio {b:?}"
    );
    assert_eq!(b.ops_dup, 0, "{b:?}");
}

fn round_of(w: &Wire, from: KeyId, to: KeyId) -> u64 {
    w.frames()
        .into_iter()
        .filter_map(|(a, b, f)| match f {
            Frame::Hello { round, .. } if a == to && b == from => Some(round),
            _ => None,
        })
        .next_back()
        .unwrap()
}

#[test]
fn a_chain_signed_by_another_members_key_is_refused() {
    let w = Wire::default();
    let mut d = devs(&w, 3, small());
    notes(&mut d[0], 3, "laptop");
    w.link(d[0].key(), d[2].key());
    w.link(d[1].key(), d[2].key());
    settle(&w, &mut d);
    // The studio (a member) signs a head over the laptop's chain with an extra operation of its own making.
    let laptop = d[0].device();
    let mut ops = d[0].store.mem_ops_since(&laptop, 0).unwrap();
    let mut forged = ops[2].clone();
    forged.seq = 4;
    forged.prev_hash = ops[2].hash.clone();
    forged.hash = "f".repeat(64);
    ops.push(forged.clone());
    let head = Head {
        device: laptop.clone(),
        seq: 4,
        hash: forged.hash.clone(),
    }
    .sign(&d[1].key().to_hex(), |m| d[1].id.sign(m));
    let round = round_of(&w, d[1].key(), d[2].key());
    w.inject(
        d[1].key(),
        d[2].key(),
        &Frame::Ops {
            round,
            ops,
            head,
            more: false,
        },
    );
    d[2].pump();
    let s = d[2].eng.stats();
    assert_eq!(s.refused, 1, "{s:?}");
    assert!(d[2]
        .eng
        .last_error()
        .unwrap()
        .contains("another device's key"));
    assert_eq!(d[2].store.mem_vector().unwrap()[&laptop], 3);
}

/// A member signs heads for a device id the receiver has not seen a chain of yet: the circle names that id with
/// another key (or with none), so nothing is taken. (Before, the first key to sign a head for an id was pinned to it.)
#[test]
fn a_member_claiming_another_devices_id_is_refused_before_that_device_was_ever_seen() {
    let w = Wire::default();
    let mut d = devs(&w, 3, small());
    notes(&mut d[0], 3, "laptop");
    let laptop = d[0].device();
    let ops = d[0].store.mem_ops_since(&laptop, 0).unwrap();
    // The phone has never heard from the laptop; the studio (taken over) claims the laptop's chain as its own.
    w.link(d[1].key(), d[2].key());
    settle(&w, &mut d);
    let last = ops[ops.len() - 1].clone();
    let forged = Frame::Ops {
        round: round_of(&w, d[1].key(), d[2].key()),
        head: Head {
            device: laptop.clone(),
            seq: last.seq,
            hash: last.hash.clone(),
        }
        .sign(&d[1].key().to_hex(), |m| d[1].id.sign(m)),
        ops,
        more: false,
    };
    w.inject(d[1].key(), d[2].key(), &forged);
    d[2].pump();
    assert!(d[2]
        .eng
        .last_error()
        .unwrap()
        .contains("another device's key"));
    assert!(d[2].texts().is_empty());
    // A device id the circle does not name at all is refused too.
    d[2].members.devices.remove(&laptop);
    w.inject(d[1].key(), d[2].key(), &forged);
    d[2].pump();
    assert!(d[2].eng.last_error().unwrap().contains("not in the circle"));
    assert_eq!(d[2].eng.stats().refused, 2);
    assert!(d[2].texts().is_empty());
    // Control: once the circle names the laptop's device with the laptop's key, its chain comes through the studio.
    w.link(d[0].key(), d[1].key());
    settle(&w, &mut d);
    assert!(
        d[2].texts().is_empty(),
        "the phone's circle does not name it yet"
    );
    let k = d[0].key();
    d[2].members.devices.insert(laptop.clone(), k);
    settle(&w, &mut d);
    assert_eq!(
        d[2].texts().len(),
        3,
        "asked again once the circle named it"
    );
    assert_eq!(d[2].export(), d[0].export());
}

/// A removed computer's chain counts up to the operation its removal names: what it made before is taken (passed on by
/// a member that has not heard of the removal), what it made after is refused, and a run of its operations that does
/// not reach that operation is refused (its hash is what checks them).
#[test]
fn a_removed_devices_operations_count_up_to_its_removals_mark_and_no_further() {
    let w = Wire::default();
    let mut d = devs(&w, 5, small());
    let (laptop, phone) = (0, 2);
    notes(&mut d[laptop], 4, "before");
    let device = d[laptop].device();
    // The studio holds the laptop's chain up to seq 4 when it removes it: that is the mark.
    w.link(d[0].key(), d[1].key());
    settle(&w, &mut d);
    let held = d[1].store.mem_ops_since(&device, 0).unwrap();
    let mark = (4, held[3].hash.clone());
    // The laptop writes on; the home computer, not yet told, takes all 7.
    w.cut(d[0].key(), d[1].key());
    settle(&w, &mut d);
    notes(&mut d[laptop], 3, "after");
    w.link(d[0].key(), d[3].key());
    settle(&w, &mut d);
    assert_eq!(d[3].texts().len(), 7);
    w.cut(d[0].key(), d[3].key());
    settle(&w, &mut d);
    let gone = d[laptop].key();
    let mut told = d[phone].members.clone();
    told.removed.insert(gone);
    told.marks.insert(device.clone(), mark);
    // Control: a run that stops short of the mark is refused, even though every operation in it is real.
    d[phone].members = told.clone();
    w.link(d[3].key(), d[phone].key());
    d[phone].pump();
    let round = round_of(&w, d[3].key(), d[phone].key());
    w.inject(
        d[3].key(),
        d[phone].key(),
        &Frame::Ops {
            round,
            ops: held[..3].to_vec(),
            head: Head {
                device: device.clone(),
                seq: 3,
                hash: held[2].hash.clone(),
            }
            .sign(&gone.to_hex(), |m| d[laptop].id.sign(m)),
            more: false,
        },
    );
    d[phone].pump();
    assert!(d[phone]
        .eng
        .last_error()
        .unwrap()
        .contains("does not reach its mark"));
    assert!(!d[phone].store.mem_vector().unwrap().contains_key(&device));
    // The home computer (not told) offers all 7: the phone takes the 4 before the mark.
    settle(&w, &mut d);
    let mut texts = d[phone].texts();
    texts.retain(|t| t.starts_with("before") || t.starts_with("after"));
    assert_eq!(
        texts,
        [
            "before note number 0",
            "before note number 1",
            "before note number 2",
            "before note number 3"
        ]
    );
    assert_eq!(d[phone].store.mem_vector().unwrap()[&device], 4);
    assert!(d[phone]
        .eng
        .last_error()
        .unwrap()
        .contains("made after its removal"));
    // Told too, the home computer passes the chain on to the tablet only up to the mark (cut anywhere, checked by it).
    d[3].members = told.clone();
    d[4].members = told;
    w.link(d[3].key(), d[4].key());
    settle(&w, &mut d);
    assert_eq!(d[4].store.mem_vector().unwrap()[&device], 4);
    let ends: Vec<i64> = w
        .frames()
        .into_iter()
        .filter_map(|(a, b, f)| match f {
            Frame::Ops { ops, .. }
                if a == d[3].key() && b == d[4].key() && ops[0].device == device =>
            {
                Some(ops[ops.len() - 1].seq)
            }
            _ => None,
        })
        .collect();
    assert!(!ends.is_empty() && ends.iter().all(|s| *s <= 4), "{ends:?}");
    assert_eq!(d[4].eng.stats().refused, 0, "{:?}", d[4].eng.last_error());
}

#[test]
fn a_chain_signed_by_a_removed_device_is_dropped() {
    let w = Wire::default();
    let mut d = devs(&w, 3, small());
    notes(&mut d[0], 4, "old laptop");
    notes(&mut d[1], 2, "studio");
    // The phone's circle removed the old laptop; the studio has not heard yet and passes its chain on.
    let gone = d[0].key();
    d[2].members.removed.insert(gone);
    w.link(d[0].key(), d[1].key());
    w.link(d[1].key(), d[2].key());
    settle(&w, &mut d);
    assert_eq!(d[1].texts().len(), 6, "the studio holds both");
    assert_eq!(
        d[2].texts(),
        ["studio note number 0", "studio note number 1"],
        "the phone takes the studio's own chain only"
    );
    let s = d[2].eng.stats();
    assert!(s.refused >= 1, "{s:?}");
    assert!(d[2].eng.last_error().unwrap().contains("removed device"));
    assert!(!d[2]
        .store
        .mem_vector()
        .unwrap()
        .contains_key(&d[0].device()));
}

#[test]
fn a_computer_outside_the_circle_gets_nothing_and_is_refused() {
    let w = Wire::default();
    let mut d = devs(&w, 2, small());
    notes(&mut d[0], 3, "laptop");
    // A friend's computer: connected (for chats), not in the circle.
    let friend = d[1].key();
    d[0].members.members.remove(&friend);
    w.link(d[0].key(), friend);
    settle(&w, &mut d);
    assert!(d[1].texts().is_empty());
    assert!(
        w.frames().iter().all(|(a, _, _)| *a != d[0].key()),
        "nothing goes to a computer outside the circle"
    );
    assert!(d[0].eng.stats().refused >= 1, "its Hello is refused");
    assert!(d[0].eng.syncing().is_empty());
}

/// What a person reads of a computer's threads: each thread's name, kind, icon, colour, pin, archive and settled mark,
/// the Pilot whose DM it is, and its messages (in any order: two computers that both wrote to one DM took each other's
/// in the order they came).
type Chat = (
    String,
    String,
    String,
    Option<String>,
    bool,
    bool,
    Option<i64>,
    Option<String>,
    Vec<String>,
);

fn chats(s: &Store) -> Vec<Chat> {
    let marks = s.thread_marks().unwrap();
    let mut v: Vec<_> = s
        .threads()
        .unwrap()
        .into_iter()
        .map(|t| {
            let mark = marks.get(&t.id).cloned().unwrap_or_default();
            let mut said: Vec<String> = s
                .messages(t.id, 0, 1000)
                .unwrap()
                .into_iter()
                .map(|m| m.body)
                .collect();
            said.sort();
            (
                t.title,
                t.kind,
                t.topic,
                mark.color,
                t.pinned,
                t.archived,
                mark.settled_at,
                s.dm_teammate(t.id).unwrap(),
                said,
            )
        })
        .collect();
    v.sort();
    v
}

/// A DM opened here, as `seq_shell::dm::open` makes one.
fn open_dm(s: &Store, pilot: &str, name: &str) -> i64 {
    let t = s.create_thread(name, "codex", None).unwrap();
    s.set_kv(&format!("teammate.{pilot}.dm"), &t.to_string())
        .unwrap();
    s.set_kv(&sequence_core::teammates::dm_thread_key(t), pilot)
        .unwrap();
    t
}

/// A person's threads, a Pilot's DM and what was done to them on the PC were not on the Mac. Two computers that
/// both wrote end with the same threads, messages, DMs and thread state, through the engine and the wire, each
/// operation applied once; a rename made later goes over on its own.
#[test]
fn two_computers_end_with_the_same_threads_messages_dms_and_thread_state() {
    let w = Wire::default();
    let mut d = devs(&w, 2, small());
    // This test is the thread-sync contract. A fresh store leaves backfill off so a device link
    // does not copy every thread, so these two stores turn that scan on.
    d[0].store.set_auto_thread_backfill(true);
    d[1].store.set_auto_thread_backfill(true);
    let donny: sequence_core::teammates::Teammate = serde_json::from_value(
        serde_json::json!({"id": "shipper", "name": "Donny", "agent": "codex"}),
    )
    .unwrap();
    for x in &d {
        x.store.put_teammate(&donny).unwrap();
    }
    let (pc, mac) = (&d[0].store, &d[1].store);
    let plan = pc.create_thread("New chat", "claude", None).unwrap();
    for say in ["plan the launch", "first draft", "ship it"] {
        pc.add_message(plan, "user", "text", say).unwrap();
    }
    pc.rename_thread(plan, "Launch plan").unwrap();
    pc.set_thread_topic(plan, "plan").unwrap();
    pc.set_thread_color(plan, Some("sky")).unwrap();
    pc.set_thread_settled(plan, true, 1_800_000_000_000)
        .unwrap();
    let dm = open_dm(pc, "shipper", "Donny");
    pc.add_message(dm, "user", "text", "hi Donny, from the PC")
        .unwrap();
    let ch = pc
        .create_thread_as("Studio site", "claude", None, "project", None)
        .unwrap();
    pc.add_message(ch, "user", "text", "hi").unwrap();
    let mine = open_dm(mac, "shipper", "Donny");
    mac.add_message(mine, "user", "text", "hi Donny, from the Mac")
        .unwrap();
    let food = mac.create_thread("Groceries", "codex", None).unwrap();
    mac.add_message(food, "user", "text", "milk").unwrap();
    mac.set_thread_pinned(food, true).unwrap();
    for x in d.iter_mut() {
        x.eng.nudge();
    }
    w.link(d[0].key(), d[1].key());
    settle(&w, &mut d);

    let pc_view = chats(&d[0].store);
    assert_eq!(pc_view, chats(&d[1].store), "the same threads on both");
    let titles: Vec<&str> = pc_view.iter().map(|c| c.0.as_str()).collect();
    assert_eq!(
        titles,
        ["Donny", "Groceries", "Launch plan", "Studio site"],
        "one Donny DM, not one per computer"
    );
    let donny_dm = &pc_view[0];
    assert_eq!(donny_dm.7.as_deref(), Some("shipper"));
    assert_eq!(
        donny_dm.8,
        ["hi Donny, from the Mac", "hi Donny, from the PC"]
    );
    assert_eq!(pc_view[2].6, Some(1_800_000_000_000), "settled on both");
    assert_eq!(pc_view[3].1, "project", "a channel on both");
    for x in &d {
        let s = x.eng.stats();
        assert_eq!(
            (s.ops_dup, s.refused, s.errors),
            (0, 0, 0),
            "{s:?} {:?}",
            x.eng.last_error()
        );
    }

    // The Mac renames and unsettles the plan later: the PC follows by the store's own nudge.
    let on_mac = d[1]
        .store
        .threads()
        .unwrap()
        .into_iter()
        .find(|t| t.title == "Launch plan")
        .unwrap()
        .id;
    d[1].store.rename_thread(on_mac, "Launch plan v2").unwrap();
    d[1].store.set_thread_settled(on_mac, false, 0).unwrap();
    d[1].eng.nudge();
    settle(&w, &mut d);
    assert_eq!(chats(&d[0].store), chats(&d[1].store));
    let back = d[0].store.thread(plan).unwrap().unwrap();
    assert_eq!(back.title, "Launch plan v2");
    assert_eq!(d[0].store.thread_marks().unwrap()[&plan].settled_at, None);
}
