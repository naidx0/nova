use super::*;
use crate::peers::commands::{now_ms, PeersApp};
use crate::peers::machine::{Machine, NetFactory};
use crate::peers::net::{MemNetwork, Net};
use crate::peers::testing::MemVault;
use seq_peer::circle::Circle;
use seq_peer::id::KeyId;
use sequence_core::memlayers::{Layer, MemOpts, Place, Who};
use std::path::PathBuf;
use std::time::Instant;

#[derive(Default)]
struct Heard(Mutex<Vec<(String, serde_json::Value)>>);

impl Events for Heard {
    fn emit(&self, topic: &str, payload: serde_json::Value) {
        self.0.lock().unwrap().push((topic.into(), payload));
    }
}

/// One throwaway profile: a peer store and a chat store in a temp folder, a key in memory (never the OS store).
struct Pc {
    peers: Peers,
    store: Arc<Mutex<Store>>,
    heard: Arc<Heard>,
    key: KeyId,
    dir: PathBuf,
}

impl Pc {
    fn new(tag: &str, factory: NetFactory) -> Pc {
        let dir = std::env::temp_dir().join(format!("seq-sync-glue-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let m = Machine::open(&dir, &MemVault::default(), "Rae", factory, now_ms()).unwrap();
        let key = m.key();
        Pc {
            peers: Arc::new(PeersApp::on(m)),
            store: Arc::new(Mutex::new(Store::open(dir.join("sequence.db")).unwrap())),
            heard: Arc::default(),
            key,
            dir,
        }
    }

    fn remember(&self, text: &str) -> String {
        self.store
            .lock()
            .unwrap()
            .mem_remember(
                &Who::Person("me".into()),
                &Place::default(),
                Layer::Person,
                text,
                &MemOpts::default(),
            )
            .unwrap()
            .uid
    }

    fn has(&self, uid: &str) -> bool {
        self.store
            .lock()
            .unwrap()
            .mem_by_uid(uid)
            .unwrap()
            .is_some()
    }

    /// Only the iroh idle measurement reads it.
    #[cfg(feature = "peers")]
    fn held(&self) -> i64 {
        self.store
            .lock()
            .unwrap()
            .mem_vector()
            .unwrap()
            .values()
            .sum()
    }

    fn device(&self) -> String {
        self.store.lock().unwrap().mem_device().unwrap()
    }

    fn heard_changed(&self, uid: &str) -> bool {
        self.heard.0.lock().unwrap().iter().any(|(t, v)| {
            t == "memory://changed"
                && v["uids"]
                    .as_array()
                    .is_some_and(|u| u.iter().any(|x| x == uid))
        })
    }

    /// Only the iroh idle measurement reads it.
    #[cfg(feature = "peers")]
    fn net<T>(&self, f: impl FnOnce(&dyn Net) -> T) -> T {
        self.peers.with_quiet(|m| Ok(f(&*m.net))).unwrap()
    }
}

impl Drop for Pc {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

fn mem(net: &MemNetwork) -> NetFactory {
    let net = net.clone();
    Box::new(move |id, _| Ok(Box::new(net.join(id.key())) as Box<dyn Net>))
}

/// The first computer founds the circle and admits the others, and each names its device id there (as its sync does
/// once the pump shares it; these tests run no pump); each starts its network with the circle known.
fn circle(pcs: &[&Pc]) {
    let id = |p: &Pc| p.peers.with_quiet(|m| Ok(m.identity().clone())).unwrap();
    let first = id(pcs[0]);
    let mut c = Circle::found(&first, "Laptop", 1);
    for p in &pcs[1..] {
        c.add(&first, p.key, "Studio", 2).unwrap();
    }
    for p in pcs {
        assert!(c.bind(&id(p), &p.device(), 2).unwrap());
    }
    for p in pcs {
        p.peers
            .with_quiet(|m| {
                assert!(m.social.set_circle(c.entries()));
                m.go_online()?;
                m.sync_links();
                Ok(())
            })
            .unwrap();
    }
}

fn wait(secs: u64, mut done: impl FnMut() -> bool) -> bool {
    let end = Instant::now() + Duration::from_secs(secs);
    while Instant::now() < end {
        if done() {
            return true;
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    false
}

/// Until no pass has run for `quiet`.
fn quiet(hs: &[&SyncHandle], quiet: Duration) {
    let mut last = (
        Instant::now(),
        hs.iter().map(|h| h.passes()).collect::<Vec<_>>(),
    );
    assert!(wait(30, || {
        let now: Vec<u64> = hs.iter().map(|h| h.passes()).collect();
        if now != last.1 {
            last = (Instant::now(), now);
        }
        last.0.elapsed() >= quiet
    }));
}

#[test]
fn a_late_device_binding_wakes_sync_to_retry_the_refused_notes() {
    let net = MemNetwork::new();
    let home = Pc::new("late-home", mem(&net));
    let laptop = Pc::new("late-laptop", mem(&net));
    circle(&[&home, &laptop]);
    // Restart from the circle just before the laptop named its log. Both keys are already members.
    let entries = home
        .peers
        .with_quiet(|m| {
            let all = m.social.circle().unwrap().entries().to_vec();
            assert!(m.social.set_circle(&all[..all.len() - 1]));
            assert_eq!(m.circle_keys(), [laptop.key]);
            assert!(m
                .social
                .circle()
                .unwrap()
                .device_key(&laptop.device())
                .is_none());
            Ok(all)
        })
        .unwrap();
    let uid = laptop.remember("written during restart");
    let a = spawn(home.store.clone(), home.heard.clone(), home.peers.clone()).unwrap();
    let b = spawn(
        laptop.store.clone(),
        laptop.heard.clone(),
        laptop.peers.clone(),
    )
    .unwrap();
    assert!(wait(10, || a.stats().refused > 0));
    quiet(&[&a, &b], Duration::from_millis(300));
    assert!(!home.has(&uid));
    let wake = home.peers.wake();
    let before = wake.generation();
    home.peers
        .with_pump(|m| {
            assert!(m.social.set_circle(&entries));
            assert_eq!(m.circle_keys(), [laptop.key]);
            Ok(())
        })
        .unwrap();
    assert_ne!(wake.generation(), before, "the binding must wake sync");
    assert!(wait(10, || home.has(&uid)), "{:?}", a.stats());
}

#[test]
fn a_note_remembered_on_one_computer_appears_on_the_other_on_events_only() {
    let net = MemNetwork::new();
    let (a, b) = (Pc::new("mem-a", mem(&net)), Pc::new("mem-b", mem(&net)));
    circle(&[&a, &b]);
    let early = b.remember("Written before the sync started");
    let ha = spawn(a.store.clone(), a.heard.clone(), a.peers.clone()).unwrap();
    let hb = spawn(b.store.clone(), b.heard.clone(), b.peers.clone()).unwrap();
    assert!(wait(10, || a.has(&early)), "{:?}", ha.stats());
    assert!(
        wait(10, || a.heard_changed(&early)),
        "the Memory page hears it"
    );
    // Written here, nobody told: the store's hook wakes the sync, the network wakes the other.
    let uid = a.remember("The spare key is in the shed");
    assert!(
        wait(10, || b.has(&uid)),
        "{:?} {:?}",
        ha.stats(),
        hb.stats()
    );
    assert!(wait(5, || b.heard_changed(&uid)));
    let (sa, sb) = (ha.stats(), hb.stats());
    assert_eq!(
        (sa.ops_dup, sb.ops_dup, sa.refused, sb.refused),
        (0, 0, 0, 0),
        "{sa:?} {sb:?}"
    );
    // With nothing to sync, no pass runs: no timer.
    quiet(&[&ha, &hb], Duration::from_millis(300));
    let before = (ha.passes(), hb.passes());
    // wait: the claim is that no timer runs a pass, so real time has to pass with nothing to sync (the thread waits on events only)
    std::thread::sleep(Duration::from_millis(1500));
    assert_eq!(
        (ha.passes(), hb.passes()),
        before,
        "idle: no pass without an event"
    );
    // What it keeps in the peer store for the next run: the heads it passes the other's chain on with (each device's
    // key is the circle's, which the peer store keeps too).
    let kept = a.peers.with_quiet(|m| m.sync_state()).unwrap();
    assert!(kept.heads.get(&b.device()).is_some_and(|h| !h.is_empty()));
}

/// A fresh store leaves thread backfill off, so the log a device link offers has no `thread` op.
/// This is the same `Store::open` a linked computer uses (`Pc::new`); `mem_ops_since` is the read
/// the device sync makes.
#[test]
fn linking_a_device_adds_no_thread_mem_ops() {
    static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    let n = NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let dir = std::env::temp_dir().join(format!("seq-link-no-thread-{}-{n}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let s = Store::open(dir.join("sequence.db")).unwrap();
    assert!(!s.auto_thread_backfill());
    s.create_thread("Private before linking", "claude", None)
        .unwrap();
    let dev = s.mem_device().unwrap();
    let ops = s.mem_ops_since(&dev, 0).unwrap();
    assert!(
        !ops.iter().any(|o| o.kind == "thread"),
        "linking would offer a thread op: {ops:?}"
    );
    drop(s);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn linked_conversations_keep_their_project_and_settlement_without_copying_empty_threads() {
    let net = MemNetwork::new();
    let (a, b) = (Pc::new("state-a", mem(&net)), Pc::new("state-b", mem(&net)));
    let folder = a.dir.join("work");
    std::fs::create_dir_all(folder.join(".git")).unwrap();
    std::fs::write(
        folder.join(".git/config"),
        "[remote \"origin\"]\nurl = https://example.org/team/app.git\n",
    )
    .unwrap();
    let (id, draft) = {
        let s = a.store.lock().unwrap();
        assert!(!s.auto_thread_backfill());
        let draft = s.create_thread("Empty draft", "claude", None).unwrap();
        let id = s
            .create_thread_as("Review", "codex", None, "chat", folder.to_str())
            .unwrap();
        s.add_message(id, "user", "text", "check").unwrap();
        s.set_thread_settled(id, true, now_ms()).unwrap();
        // An existing profile may have replayed the messages before joining a circle.
        s.mem_rebuild().unwrap();
        (id, draft)
    };
    circle(&[&a, &b]);
    let ha = spawn(a.store.clone(), a.heard.clone(), a.peers.clone()).unwrap();
    let hb = spawn(b.store.clone(), b.heard.clone(), b.peers.clone()).unwrap();
    let received = || {
        let s = b.store.lock().unwrap();
        let t = s
            .threads()
            .unwrap()
            .into_iter()
            .find(|t| t.title == "Review")?;
        let owner = s.thread_owner(t.id).unwrap()?;
        let settled = s
            .thread_marks()
            .unwrap()
            .get(&t.id)
            .is_some_and(|m| m.settled_at.is_some());
        Some((t.id, owner, settled))
    };
    assert!(wait(10, || received().is_some()));
    quiet(&[&ha, &hb], Duration::from_millis(300));
    let (copy, owner, settled) = received().unwrap();
    assert!(settled, "history must not return as active work");
    assert_eq!(owner.key, Some(a.key.to_hex()));
    assert_eq!(owner.project.as_deref(), Some("git:example.org/team/app"));
    assert_eq!(b.store.lock().unwrap().threads().unwrap().len(), 1);
    a.store
        .lock()
        .unwrap()
        .set_thread_settled(id, false, now_ms())
        .unwrap();
    assert!(wait(10, || received()
        .is_some_and(|(t, _, done)| t == copy && !done)));
    quiet(&[&ha, &hb], Duration::from_millis(300));
    assert_eq!(
        b.store.lock().unwrap().messages(copy, 0, 10).unwrap().len(),
        1
    );
    let receiver = b.device();
    assert!(
        !b.store
            .lock()
            .unwrap()
            .mem_ops_since(&receiver, 0)
            .unwrap()
            .iter()
            .any(|op| op.kind == "thread"),
        "the receiver must not echo a copy"
    );
    {
        let s = a.store.lock().unwrap();
        s.set_thread_pinned(draft, true).unwrap();
        s.add_message(draft, "user", "text", "ready").unwrap();
    }
    assert!(wait(10, || b
        .store
        .lock()
        .unwrap()
        .threads()
        .unwrap()
        .iter()
        .any(|t| t.title == "Empty draft" && t.pinned)));
}

/// A thread made on one computer is held on the other with the key of the computer that owns it, as the circle names
/// that computer's device.
#[test]
fn a_thread_from_the_other_computer_keeps_that_computers_key() {
    let net = MemNetwork::new();
    let (a, b) = (Pc::new("own-a", mem(&net)), Pc::new("own-b", mem(&net)));
    circle(&[&a, &b]);
    {
        let mut s = a.store.lock().unwrap();
        // The owner key is carried on the thread op. Linking no longer backfills threads, so this
        // store turns that scan on.
        s.set_auto_thread_backfill(true);
        let t = s.create_thread("Fix the build", "claude", None).unwrap();
        s.add_message(t, "user", "text", "fix it").unwrap();
    }
    let ha = spawn(a.store.clone(), a.heard.clone(), a.peers.clone()).unwrap();
    let hb = spawn(b.store.clone(), b.heard.clone(), b.peers.clone()).unwrap();
    let owner = || {
        let s = b.store.lock().unwrap();
        let copy = s
            .threads()
            .unwrap()
            .into_iter()
            .find(|t| t.title == "Fix the build")?;
        s.thread_owner(copy.id).unwrap()
    };
    assert!(
        wait(10, || owner().is_some()),
        "{:?} {:?}",
        ha.stats(),
        hb.stats()
    );
    assert!(
        wait(10, || owner().and_then(|o| o.key) == Some(a.key.to_hex())),
        "{:?}",
        owner()
    );
}

/// Removing a computer takes its threads off the other's list and the other's threads off its own; linking it again
/// brings both back. Control: before the removal each lists the other's.
#[test]
fn a_removed_computer_s_threads_leave_and_come_back_when_it_links_again() {
    let net = MemNetwork::new();
    let (a, b) = (Pc::new("drop-a", mem(&net)), Pc::new("drop-b", mem(&net)));
    circle(&[&a, &b]);
    for (pc, title) in [(&a, "On the laptop"), (&b, "On the studio")] {
        let mut s = pc.store.lock().unwrap();
        // These threads are supposed to travel and come back after a removal. Linking no longer
        // backfills threads, so each store turns that scan on.
        s.set_auto_thread_backfill(true);
        let t = s.create_thread(title, "claude", None).unwrap();
        s.add_message(t, "user", "text", "hello").unwrap();
    }
    let ha = spawn(a.store.clone(), a.heard.clone(), a.peers.clone()).unwrap();
    let hb = spawn(b.store.clone(), b.heard.clone(), b.peers.clone()).unwrap();
    let lists = |pc: &Pc, title: &str| {
        let s = pc.store.lock().unwrap();
        s.threads().unwrap().iter().any(|t| t.title == title)
    };
    assert!(
        wait(10, || lists(&a, "On the studio")
            && lists(&b, "On the laptop")),
        "control: {:?} {:?}",
        ha.stats(),
        hb.stats()
    );
    let id = a.peers.with_quiet(|m| Ok(m.identity().clone())).unwrap();
    let kept = a
        .peers
        .with_quiet(|m| Ok(m.social.circle().unwrap().clone()))
        .unwrap();
    let mut out = kept.clone();
    assert!(out.remove(&id, &b.key, vec![], 3).unwrap());
    a.peers
        .with(|m| {
            assert!(m.social.set_circle(out.entries()));
            m.sync_links();
            Ok(())
        })
        .unwrap();
    b.peers
        .with(|m| {
            m.social.drop_circle();
            m.sync_links();
            Ok(())
        })
        .unwrap();
    assert!(
        wait(10, || !lists(&a, "On the studio")),
        "the removed computer's thread stayed"
    );
    assert!(
        wait(10, || !lists(&b, "On the laptop")),
        "the removed computer kept its copy"
    );
    assert!(
        lists(&a, "On the laptop") && lists(&b, "On the studio"),
        "an own thread left"
    );
    let mut back = out.clone();
    back.add(&id, b.key, "Studio", 4).unwrap();
    for pc in [&a, &b] {
        pc.peers
            .with(|m| {
                assert!(m.social.set_circle(back.entries()));
                m.sync_links();
                Ok(())
            })
            .unwrap();
    }
    assert!(
        wait(10, || lists(&a, "On the studio")),
        "linked again, its thread did not come back"
    );
    assert!(
        wait(10, || lists(&b, "On the laptop")),
        "linked again, the copy did not come back"
    );
}

/// A host chosen in the settings of one computer is the host there and on the other as soon as the sync brings the
/// setting, and so is a move.
/// Control: none before.
#[test]
fn a_host_chosen_on_one_computer_is_the_host_on_the_other() {
    let net = MemNetwork::new();
    let (a, b) = (Pc::new("host-a", mem(&net)), Pc::new("host-b", mem(&net)));
    circle(&[&a, &b]);
    let _ha = spawn(a.store.clone(), a.heard.clone(), a.peers.clone()).unwrap();
    let _hb = spawn(b.store.clone(), b.heard.clone(), b.peers.clone()).unwrap();
    let host_on = |pc: &Pc| pc.peers.with_quiet(|m| Ok(m.device_host())).unwrap();
    assert_eq!(host_on(&b), None, "control");
    for (on, to) in [(&a, a.key), (&b, b.key), (&a, a.key)] {
        on.store
            .lock()
            .unwrap()
            .app_settings_set(None, &serde_json::json!({ "device_host": to.to_hex() }))
            .unwrap();
        let other = if std::ptr::eq(on, &a) { &b } else { &a };
        assert!(
            wait(10, || host_on(other) == Some(to)),
            "{:?}",
            host_on(other)
        );
        assert!(
            wait(10, || host_on(on) == Some(to)),
            "a change here: {:?}",
            host_on(on)
        );
    }
}

#[test]
fn a_computer_removed_from_the_circle_gets_no_more_notes() {
    let net = MemNetwork::new();
    let (a, b) = (Pc::new("rm-a", mem(&net)), Pc::new("rm-b", mem(&net)));
    circle(&[&a, &b]);
    let ha = spawn(a.store.clone(), a.heard.clone(), a.peers.clone()).unwrap();
    let _hb = spawn(b.store.clone(), b.heard.clone(), b.peers.clone()).unwrap();
    let first = a.remember("Before the removal");
    assert!(
        wait(10, || b.has(&first)),
        "{:?} {:?} {:?}",
        ha.stats(),
        _hb.stats(),
        ha.passes()
    );
    // The laptop removes the studio: the sync channel is the circle's, so nothing more goes to it.
    let id = a.peers.with_quiet(|m| Ok(m.identity().clone())).unwrap();
    a.peers
        .with(|m| {
            let mut c = m.social.circle().unwrap().clone();
            assert!(c.remove(&id, &b.key, vec![], 3).unwrap());
            assert!(m.social.set_circle(c.entries()));
            m.sync_links();
            Ok(())
        })
        .unwrap();
    let later = a.remember("After the removal");
    assert!(wait(5, || ha.passes() > 0 && ha.stats().frames_out > 0));
    // Both syncs have handled whatever went out (no pass for 300 ms) before the removed computer is looked at.
    quiet(&[&ha, &_hb], Duration::from_millis(300));
    assert!(!b.has(&later), "a removed computer receives nothing new");
    assert!(a.has(&later));
}

/// The S7 idle measurement: two throwaway profiles on real iroh endpoints bound to 127.0.0.1 with relays off. After
/// both hold every note, a quiet window of five seconds: the sync makes no pass and sends no frame, and the process
/// CPU time over it is printed (run alone for a clean number: `cargo test -p seq-shell --features peers idle_on_two`).
#[cfg(feature = "peers")]
#[test]
fn idle_on_two_loopback_profiles_costs_nothing_here() {
    use crate::peers::iroh_net::IrohNet;
    use seq_peer::iroh::{IrohOptions, Relays};
    let loopback = || -> NetFactory {
        Box::new(|id, _| {
            let o = IrohOptions {
                relays: Relays::Off,
                bind: Some("127.0.0.1:0".parse().unwrap()),
                redial_min: Duration::from_millis(100),
                redial_max: Duration::from_millis(800),
                ..IrohOptions::default()
            };
            Ok(Box::new(IrohNet::with_options(id, o)?) as Box<dyn Net>)
        })
    };
    let (a, b) = (Pc::new("iroh-a", loopback()), Pc::new("iroh-b", loopback()));
    circle(&[&a, &b]);
    // The app learns where the other computer is sealed (a code, the social frames); here, from each endpoint.
    assert!(wait(10, || a.net(|n| n.addr()).is_some()
        && b.net(|n| n.addr()).is_some()));
    let (aa, ba) = (a.net(|n| n.addr()).unwrap(), b.net(|n| n.addr()).unwrap());
    assert!(
        aa.direct
            .iter()
            .chain(&ba.direct)
            .all(|d| d.starts_with("127.0.0.1:")),
        "{aa:?} {ba:?}"
    );
    a.net(|n| {
        n.add_addr(b.key, ba.clone());
        n.keep(b.key)
    });
    b.net(|n| {
        n.add_addr(a.key, aa.clone());
        n.keep(a.key)
    });
    let ha = spawn(a.store.clone(), a.heard.clone(), a.peers.clone()).unwrap();
    let hb = spawn(b.store.clone(), b.heard.clone(), b.peers.clone()).unwrap();
    let t = Instant::now();
    for i in 0..200 {
        a.remember(&format!("laptop note {i}"));
        b.remember(&format!("studio note {i}"));
    }
    assert!(
        wait(60, || a.held() == 400 && b.held() == 400),
        "{:?} {:?}",
        ha.stats(),
        hb.stats()
    );
    let synced = t.elapsed();
    quiet(&[&ha, &hb], Duration::from_millis(500));
    let passes = (ha.passes(), hb.passes());
    let frames = (a.net(|n| n.stats()), b.net(|n| n.stats()));
    let (cpu, wall) = (cpu_ms(), Instant::now());
    eprintln!("process CPU so far {cpu} ms");
    // wait: the S7 idle measurement is five seconds of real time on two real loopback endpoints, by design
    std::thread::sleep(Duration::from_secs(5));
    let (cpu, wall) = (cpu_ms() - cpu, wall.elapsed());
    let after = (a.net(|n| n.stats()), b.net(|n| n.stats()));
    eprintln!(
        "idle over {wall:?}: sync passes {} and {}, frames out {} and {}, frames in {} and {}, process CPU {cpu} ms \
         (two profiles, 400 notes each after the sync, which took {synced:?}; {} and {} passes before)",
        ha.passes() - passes.0,
        hb.passes() - passes.1,
        after.0.frames_out - frames.0.frames_out,
        after.1.frames_out - frames.1.frames_out,
        after.0.frames_in - frames.0.frames_in,
        after.1.frames_in - frames.1.frames_in,
        passes.0,
        passes.1,
    );
    assert_eq!((ha.passes(), hb.passes()), passes, "no pass while idle");
    assert_eq!(
        (after.0.frames_out, after.1.frames_out),
        (frames.0.frames_out, frames.1.frames_out),
        "no frame while idle"
    );
}

/// This process's CPU time (user and kernel), in milliseconds.
#[cfg(feature = "peers")]
fn cpu_ms() -> u64 {
    #[cfg(windows)]
    {
        use windows::Win32::Foundation::FILETIME;
        use windows::Win32::System::Threading::{GetCurrentProcess, GetProcessTimes};
        let (mut c, mut e, mut k, mut u) = (
            FILETIME::default(),
            FILETIME::default(),
            FILETIME::default(),
            FILETIME::default(),
        );
        let ft = |f: FILETIME| ((f.dwHighDateTime as u64) << 32) | f.dwLowDateTime as u64;
        // SAFETY: the pseudo-handle of this process and four FILETIMEs owned here.
        let ok = unsafe { GetProcessTimes(GetCurrentProcess(), &mut c, &mut e, &mut k, &mut u) };
        match ok {
            Ok(()) => (ft(k) + ft(u)) / 10_000,
            Err(_) => 0,
        }
    }
    #[cfg(not(windows))]
    {
        0
    }
}

/// #1060: the sync thread folds memory tables that were never folded once at boot and signs a snapshot with this
/// machine's key; after a reopen the folded tables are kept, and that snapshot, under the trust the shell builds, loads
/// with only the operations after it folded and the full replay's tables. Another machine's key is not trusted for it.
#[test]
fn boot_loads_memory_from_the_snapshot_and_folds_only_the_tail() {
    use sequence_core::memlayers::SNAPSHOT_EVERY;
    let dir = tempfile::tempdir().unwrap();
    let id = Identity::from_seed(&[7; 32]);
    let open = || Mutex::new(Store::open(dir.path().join("sequence.db")).unwrap());
    let note = |s: &Mutex<Store>, t: &str| {
        s.lock()
            .unwrap()
            .mem_remember(
                &Who::Person("me".into()),
                &Place::default(),
                Layer::Person,
                t,
                &MemOpts::default(),
            )
            .unwrap();
    };
    let s = open();
    for i in 0..SNAPSHOT_EVERY + 20 {
        note(&s, &format!("note {i}"));
    }
    // First boot: the tables were never folded, so the whole log is, once; then a snapshot is signed.
    assert_eq!(load_memory(&s, &id), Some(SNAPSHOT_EVERY + 20));
    assert!(snapshot_memory(&s, &id));
    for i in 0..5 {
        note(&s, &format!("tail {i}"));
    }
    assert!(
        !snapshot_memory(&s, &id),
        "the next waits for SNAPSHOT_EVERY more"
    );
    drop(s);
    let s = open();
    assert_eq!(load_memory(&s, &id), None, "folded tables are kept at boot");
    let s = s.lock().unwrap();
    let kept = s.mem_export().unwrap();
    assert_eq!(
        own_trust(&id, |t| s.mem_load(t)).unwrap(),
        5,
        "only the operations after the snapshot"
    );
    assert_eq!(s.mem_export().unwrap(), kept);
    s.mem_rebuild().unwrap();
    assert_eq!(
        s.mem_export().unwrap(),
        kept,
        "the same tables as the full replay"
    );
    let peer = Identity::from_seed(&[8; 32]);
    assert_eq!(
        own_trust(&peer, |t| s.mem_load(t)).unwrap(),
        SNAPSHOT_EVERY + 25,
        "a snapshot this machine's key did not sign gives a full replay"
    );
}

#[test]
fn desktop_profile_upgrade_only_repairs_the_matching_peer_name() {
    use serde_json::json;
    for (old, expected) in [("A/B", "Me"), ("Willow", "Willow"), ("C/D", "C/D")] {
        let mut m = Machine::with_db(
            crate::peers::store::PeerDb::memory().unwrap(),
            &MemVault::default(),
            "Aster",
            mem(&MemNetwork::new()),
            1,
        )
        .unwrap();
        m.set_profile(old, "available", Some("Drawing"), None, 2)
            .unwrap();
        let peers = Arc::new(PeersApp::on(m));
        let store = Mutex::new(Store::memory_db().unwrap());
        store
            .lock()
            .unwrap()
            .set_kv(
                "desktop.preferences",
                &json!({"profile":{"name":"A/B"}}).to_string(),
            )
            .unwrap();
        let check = |name: &str| {
            name_peers(&store, &peers).unwrap();
            peers
                .with_quiet(|m| {
                    assert_eq!(m.me().name, name);
                    assert_eq!(m.social.profile().name, name);
                    assert_eq!(m.social.profile().activity.as_deref(), Some("Drawing"));
                    Ok(())
                })
                .unwrap();
        };
        check(expected);
        for (p, name) in [(json!({"name":"River"}), "River"), (json!({}), expected)] {
            store
                .lock()
                .unwrap()
                .save_desktop_preferences(&json!({"profile":p}))
                .unwrap();
            check(name);
        }
        check(expected);
    }
}
