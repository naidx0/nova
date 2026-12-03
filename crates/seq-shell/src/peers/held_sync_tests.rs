//! The memory sync on a server holds back what the rest of the server holds back (`Machine::sync_members`): a computer
//! the account added that the person has not seen. Three throwaway profiles on the in-memory network, each with its
//! own chat store and its own sync thread, as `sync::spawn` runs them.
use crate::peers::commands::{now_ms, Peers, PeersApp};
use crate::peers::machine::{Machine, NetFactory};
use crate::peers::net::{MemNetwork, Net};
use crate::peers::sync::{spawn, SyncHandle};
use crate::peers::testing::MemVault;
use crate::Events;
use seq_peer::circle::{Circle, Via};
use seq_peer::id::{Identity, KeyId};
use sequence_core::memlayers::{Layer, MemOpts, Place, Who};
use sequence_core::Store;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

struct Quiet;

impl Events for Quiet {
    fn emit(&self, _: &str, _: serde_json::Value) {}
}

struct Pc {
    peers: Peers,
    store: Arc<Mutex<Store>>,
    key: KeyId,
    dir: PathBuf,
}

impl Pc {
    fn new(tag: &str, net: &MemNetwork) -> Pc {
        let dir = std::env::temp_dir().join(format!("seq-held-sync-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let net = net.clone();
        let factory: NetFactory =
            Box::new(move |id, _| Ok(Box::new(net.join(id.key())) as Box<dyn Net>));
        let m = Machine::open(&dir, &MemVault::default(), "Rae", factory, now_ms()).unwrap();
        let key = m.key();
        Pc {
            peers: Arc::new(PeersApp::on(m)),
            store: Arc::new(Mutex::new(Store::open(dir.join("sequence.db")).unwrap())),
            key,
            dir,
        }
    }

    fn id(&self) -> Identity {
        self.peers.with_quiet(|m| Ok(m.identity().clone())).unwrap()
    }

    fn device(&self) -> String {
        self.store.lock().unwrap().mem_device().unwrap()
    }

    fn remember(&self, text: &str) -> String {
        let s = self.store.lock().unwrap();
        let place = Place::default();
        let who = Who::Person("me".into());
        (s.mem_remember(&who, &place, Layer::Person, text, &MemOpts::default()))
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
}

impl Drop for Pc {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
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

/// Until no sync thread has made a pass for `quiet`.
fn quiet(hs: &[SyncHandle], quiet: Duration) {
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

/// A server opens no memory sync with a computer it holds back and takes none of that computer's notes, whether they
/// come from it or are passed on by the studio, which syncs with both. Once the person sees the laptop the server
/// takes its notes, the ones made while it waited included: nothing is lost. The server's own notes still reach the
/// laptop through the studio; that is the circle's sync on a computer with a screen, which holds nobody back.
#[test]
fn a_server_syncs_no_memory_with_a_computer_it_holds_back_until_it_is_seen() {
    let net = MemNetwork::new();
    let studio = Pc::new("studio", &net);
    let server = Pc::new("server", &net);
    let laptop = Pc::new("laptop", &net);
    // The studio, with a screen, founds the circle, links the server by a typed code and the laptop by the account.
    let mut c = Circle::found(&studio.id(), "Studio", 1);
    c.add(&studio.id(), server.key, "Server", 2).unwrap();
    c.add_as(&studio.id(), laptop.key, "Laptop", Via::Account, false, 2)
        .unwrap();
    for p in [&studio, &server, &laptop] {
        assert!(c.bind(&p.id(), &p.device(), 2).unwrap());
    }
    for (p, headless) in [(&studio, false), (&server, true), (&laptop, false)] {
        p.peers
            .with_quiet(|m| {
                m.set_headless(headless);
                assert!(m.social.set_circle(c.entries()));
                m.go_online()?;
                m.sync_links();
                Ok(())
            })
            .unwrap();
    }
    assert!((server.peers.with_quiet(|m| Ok(m.held_back(&laptop.key)))).unwrap());
    let from_studio = studio.remember("The spare key is in the shed");
    let from_server = server.remember("The nightly build runs at two");
    let from_laptop = laptop.remember("The laptop's charger is in the car");
    let hs: Vec<SyncHandle> = [&studio, &server, &laptop]
        .iter()
        .map(|p| spawn(p.store.clone(), Arc::new(Quiet), p.peers.clone()).unwrap())
        .collect();
    assert!(wait(10, || studio.has(&from_laptop) && studio.has(&from_server)));
    assert!(
        wait(10, || server.has(&from_studio)),
        "control: the server syncs with the studio"
    );
    assert!(wait(10, || laptop.has(&from_studio) && laptop.has(&from_server)));
    quiet(&hs, Duration::from_millis(300));
    assert!(
        !server.has(&from_laptop),
        "held back: not from the laptop, not passed on by the studio"
    );
    assert!(
        hs[1].stats().refused > 0,
        "the laptop asked the server and was refused"
    );
    let later = laptop.remember("Written while it waited");
    assert!(wait(10, || studio.has(&later)));
    // The person says the laptop is theirs (on the server, as its `seen` command does).
    assert!((server
        .peers
        .with_quiet(|m| Ok(m.see(&laptop.key, now_ms()))))
    .unwrap());
    assert!(
        wait(10, || server.has(&from_laptop) && server.has(&later)),
        "seen: every note the laptop made reaches the server"
    );
}
