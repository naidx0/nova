//! A search between two real endpoints on this machine (127.0.0.1, relays off: nothing leaves the machine). The host holds
//! a corpus with a private channel; the asker is a member of the circle (all tags) and a stranger on the same node is
//! kept off the channel by the node itself. The question and the answer travel sealed over iroh.
use seq_corpus_net::{Allow, Answer, Endpoint, Local, CHANNEL};
use seq_peer::id::Identity;
use seq_peer::iroh::{IrohNode, IrohOptions, Relays};
use seq_peer::transport::{LinkStatus, Transport};
use seq_peer::Sealed;
use sequence_core::corpus::{Adapter, CorpusStore, Document, Pull};
use sequence_core::sync::Mutex;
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

fn doc(id: &str, title: &str, acl: &str, text: &str) -> Document {
    Document {
        ext_id: id.into(),
        title: title.into(),
        author: String::new(),
        ts: 1,
        url: String::new(),
        acl: acl.into(),
        text: text.into(),
    }
}

fn wait(secs: u64, mut f: impl FnMut() -> bool) -> bool {
    let end = Instant::now() + Duration::from_secs(secs);
    while Instant::now() < end {
        if f() {
            return true;
        }
        std::thread::sleep(Duration::from_millis(2));
    }
    false
}

fn start(seed: u8) -> (Identity, IrohNode) {
    let id = Identity::from_seed(&[seed; 32]);
    let node = IrohNode::start(&id, opts()).unwrap();
    assert!(
        wait(10, || node.status() == LinkStatus::Online
            && node.addr().is_some()),
        "the endpoint did not bind: {:?}",
        node.last_error()
    );
    (id, node)
}

#[test]
fn a_circle_computer_searches_the_hosts_corpus_over_sealed_iroh_and_a_stranger_cannot() {
    let (host_id, host) = start(11);
    let (me_id, me) = start(12);
    let (stranger_id, stranger) = start(13);

    let mut store = CorpusStore::memory().unwrap();
    store
        .sync(
            &Docs(vec![
                doc(
                    "a",
                    "Refund policy",
                    "",
                    "Refunds are paid within five days.",
                ),
                doc(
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
    let backend = Local {
        store: Mutex::new(store),
        embedder: None,
    };

    // The channel is kept to the circle: the host lets in me and nobody else.
    host.restrict(CHANNEL, [me_id.key()]);
    me.restrict(CHANNEL, [host_id.key()]);
    host.allow(me_id.key());
    me.allow(host_id.key());
    host.add_addr(me_id.key(), me.addr().unwrap());
    me.add_addr(host_id.key(), host.addr().unwrap());
    host.keep(me_id.key());
    me.keep(host_id.key());

    let mut ht = Sealed::new(host.channel(CHANNEL).unwrap(), host_id.clone());
    let mut mt = Sealed::new(me.channel(CHANNEL).unwrap(), me_id.clone());
    let mut allow = Allow::default();
    allow.all.insert(me_id.key());
    let (mut he, mut me_e) = (Endpoint::new(), Endpoint::new());

    let mut asked = None;
    let mut answer = None;
    let ok = wait(20, || {
        he.pump(&mut ht, &backend, &allow);
        me_e.pump(&mut mt, &backend, &Allow::default());
        if asked.is_none() {
            asked = me_e
                .search(&mut mt, host_id.key(), "refund budget", 800)
                .ok();
        }
        if let Some(id) = asked {
            answer = me_e.take(id).or(answer.take());
        }
        answer.is_some()
    });
    assert!(
        ok,
        "no answer over iroh: {:?} / {:?}",
        host.last_error(),
        me.last_error()
    );
    match answer.unwrap() {
        Answer::Hits { hits, .. } => {
            let titles: Vec<&str> = hits.iter().map(|h| h.title.as_str()).collect();
            assert!(
                titles.contains(&"Leads notes") && titles.contains(&"Refund policy"),
                "{titles:?}"
            );
            assert!(
                hits.iter().all(|h| !h.from.is_empty()),
                "the asker marks who answered"
            );
        }
        other => panic!("{other:?}"),
    }
    assert_eq!(he.stats().served, 1);

    // A stranger on the same node: the node refuses its frames on this channel, so the host serves nothing more.
    let mut st = Sealed::new(stranger.channel(CHANNEL).unwrap(), stranger_id.clone());
    stranger.add_addr(host_id.key(), host.addr().unwrap());
    stranger.keep(host_id.key());
    let mut se = Endpoint::new();
    let _ = se.search(&mut st, host_id.key(), "refund budget", 800);
    for _ in 0..300 {
        he.pump(&mut ht, &backend, &allow);
        se.pump(&mut st, &backend, &Allow::default());
        std::thread::sleep(Duration::from_millis(5));
    }
    assert_eq!(
        he.stats().served,
        1,
        "the stranger's question was never served"
    );
    let _ = st.status();
}
