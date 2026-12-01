//! Two computers of one circle on the in-memory network: the one with no corpus asks, the other answers from its own.
use super::*;
use crate::peers::commands::{now_ms, PeersApp};
use crate::peers::machine::{Machine, NetFactory};
use crate::peers::net::{MemNetwork, Net};
use crate::peers::testing::MemVault;
use seq_peer::circle::Circle;
use seq_peer::social::Friend;
use sequence_core::corpus::{Adapter, Document, Pull};

struct Docs(Vec<Document>);
impl Adapter for Docs {
    fn kind(&self) -> &'static str {
        "test"
    }
    fn pull(&self, _: &str) -> Result<Pull, String> {
        Ok(Pull {
            docs: self.0.clone(),
            cursor: String::new(),
            more: false,
        })
    }
}

struct Pc {
    peers: Peers,
    dir: PathBuf,
}

impl Pc {
    fn new(tag: &str, net: &MemNetwork) -> Pc {
        let dir =
            std::env::temp_dir().join(format!("seq-corpus-glue-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let net = net.clone();
        let factory: NetFactory =
            Box::new(move |id, _| Ok(Box::new(net.join(id.key())) as Box<dyn Net>));
        let m = Machine::open(&dir, &MemVault::default(), "Max", factory, now_ms()).unwrap();
        Pc {
            peers: Arc::new(PeersApp::on(m)),
            dir,
        }
    }
    fn device(&self) -> String {
        self.peers
            .with_quiet(|m| {
                Ok(m.identity()
                    .key()
                    .0
                    .iter()
                    .map(|b| format!("{b:02x}"))
                    .collect())
            })
            .unwrap()
    }
}

impl Drop for Pc {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

fn circle(pcs: &[&Pc]) {
    let id = |p: &Pc| p.peers.with_quiet(|m| Ok(m.identity().clone())).unwrap();
    let first = id(pcs[0]);
    let mut c = Circle::found(&first, "Laptop", 1);
    for p in &pcs[1..] {
        let k = p.peers.with_quiet(|m| Ok(m.key())).unwrap();
        c.add(&first, k, "Studio", 2).unwrap();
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

fn put_corpus(dir: &std::path::Path) {
    let mut s = CorpusStore::open(corpus::db_path(dir)).unwrap();
    let d = |id: &str, title: &str, acl: &str, text: &str| Document {
        ext_id: id.into(),
        title: title.into(),
        author: String::new(),
        ts: 1,
        url: String::new(),
        acl: acl.into(),
        text: text.into(),
    };
    s.sync(
        &Docs(vec![
            d(
                "a",
                "Refund policy",
                "",
                "Refunds are paid within five days.",
            ),
            d(
                "b",
                "Leads notes",
                "slack:leads",
                "Refund budget cut by half.",
            ),
        ]),
        "company",
        "",
        "",
        1,
    )
    .unwrap();
}

#[test]
fn a_computer_with_no_corpus_finds_what_another_computer_of_the_circle_holds() {
    let net = MemNetwork::new();
    let (host, me) = (Pc::new("host", &net), Pc::new("me", &net));
    circle(&[&host, &me]);
    put_corpus(&host.dir);
    let hh = spawn(host.dir.clone(), host.peers.clone()).unwrap();
    let mh = spawn(me.dir.clone(), me.peers.clone()).unwrap();
    // The asker holds nothing itself: what it gets came over the channel from the host, every tag (it is the circle).
    let end = Instant::now() + Duration::from_secs(20);
    let mut titles: Vec<String> = vec![];
    while Instant::now() < end && titles.len() < 2 {
        let hits = mh
            .search_circle("refund budget", 800, Duration::from_secs(3))
            .unwrap();
        titles = hits.iter().map(|h| h.title.clone()).collect();
        std::thread::sleep(Duration::from_millis(50));
    }
    titles.sort();
    assert_eq!(titles, ["Leads notes", "Refund policy"], "{titles:?}");
    assert!(hh.served.load(SeqCst) >= 1, "the host answered");
    // The asker's own corpus file was never created by asking.
    assert!(!corpus::db_path(&me.dir).exists());
}

/// A computer outside the circle, granted tags on the host's corpus: it asks the host over the channel and gets only
/// what its grant says; revoked, it is refused.
#[test]
fn a_granted_teammate_reads_only_its_tags_and_a_revoked_one_is_refused() {
    let net = MemNetwork::new();
    let (host, guest) = (Pc::new("host2", &net), Pc::new("guest", &net));
    // Each keeps its own circle of one; the guest is not in the host's.
    circle(&[&host]);
    circle(&[&guest]);
    put_corpus(&host.dir);
    // The guest's channel reaches the host the way a chat does: the host is its friend.
    let host_key = host.peers.with_quiet(|m| Ok(m.key())).unwrap();
    guest
        .peers
        .with_quiet(|m| {
            m.social.add_friend(Friend {
                key: host_key,
                person_id: "p".into(),
                name: "H".into(),
                since: 1,
                addr: None,
            });
            Ok(())
        })
        .unwrap();
    let guest_key = guest.peers.with_quiet(|m| Ok(m.key())).unwrap();
    let grant = |tags: &[String]| {
        let s = CorpusStore::open(corpus::db_path(&host.dir)).unwrap();
        s.set_grant(&guest_key.to_hex(), tags).unwrap();
    };
    grant(&[]);
    for p in [&host, &guest] {
        p.peers
            .with_quiet(|m| {
                m.go_online()?;
                m.sync_links();
                Ok(())
            })
            .unwrap();
    }
    let hh = spawn(host.dir.clone(), host.peers.clone()).unwrap();
    let gh = spawn(guest.dir.clone(), guest.peers.clone()).unwrap();
    // The host rebuilds what a key may read once per serve pass, so a grant change reaches the answer one pass
    // late: ask until the titles match the grant now in force, not merely until anything non-empty comes back
    // (the first answer after a grant change can be the last grant's).
    let titles = |w: Duration, want: &[&str]| -> Vec<String> {
        let end = Instant::now() + w;
        let want: Vec<String> = want.iter().map(|s| s.to_string()).collect();
        loop {
            let mut t: Vec<String> = gh
                .search_host(host_key, "refund", 800, Duration::from_secs(2))
                .unwrap()
                .iter()
                .map(|h| h.title.clone())
                .collect();
            t.sort();
            if t == want || Instant::now() >= end {
                return t;
            }
            std::thread::sleep(Duration::from_millis(50));
        }
    };
    // An empty grant is the public documents: "Leads notes" stays out until its tag is granted.
    assert_eq!(
        titles(Duration::from_secs(15), &["Refund policy"]),
        ["Refund policy"]
    );
    grant(&["slack:leads".to_string()]);
    assert_eq!(
        titles(Duration::from_secs(15), &["Leads notes", "Refund policy"]),
        ["Leads notes", "Refund policy"]
    );
    // Revoked: the channel still reaches it, the grant is what answered.
    CorpusStore::open(corpus::db_path(&host.dir))
        .unwrap()
        .revoke_grant(&guest_key.to_hex())
        .unwrap();
    assert!(titles(Duration::from_secs(15), &[]).is_empty());
    assert!(
        hh.served.load(SeqCst) >= 1,
        "the host answered while granted"
    );
}

#[test]
fn a_computer_alone_answers_from_its_own_corpus_and_a_lone_empty_one_answers_nothing() {
    let net = MemNetwork::new();
    let solo = Pc::new("solo", &net);
    circle(&[&solo]);
    let h = spawn(solo.dir.clone(), solo.peers.clone()).unwrap();
    assert!(h
        .search_circle("refund", 500, Duration::from_millis(300))
        .unwrap()
        .is_empty());
    put_corpus(&solo.dir);
    let hits = h
        .search_circle("refund", 500, Duration::from_millis(300))
        .unwrap();
    assert_eq!(hits.len(), 2, "{hits:?}");
}
