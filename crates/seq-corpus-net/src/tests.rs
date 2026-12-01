use super::*;
use seq_peer::id::Identity;
use seq_peer::transport::MemHub;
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

fn doc(id: &str, title: &str, acl: &str, text: &str) -> Document {
    Document {
        ext_id: id.into(),
        title: title.into(),
        author: String::new(),
        ts: 7,
        url: String::new(),
        acl: acl.into(),
        text: text.into(),
    }
}

fn host_backend() -> Local {
    let mut s = CorpusStore::memory().unwrap();
    s.sync(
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
                "Refund budget cut by half, keep quiet.",
            ),
            doc("c", "Long", "", &"refund detail line\n".repeat(8000)),
        ]),
        "src",
        "",
        "",
        1,
    )
    .unwrap();
    Local {
        store: Mutex::new(s),
        embedder: None,
    }
}

struct Net {
    hub: MemHub,
    host: (KeyId, seq_peer::transport::MemTransport, Endpoint),
    me: (KeyId, seq_peer::transport::MemTransport, Endpoint),
    backend: Local,
}

fn key(n: u8) -> KeyId {
    Identity::from_seed(&[n; 32]).key()
}

fn net() -> Net {
    let hub = MemHub::new(64);
    let (h, m) = (key(1), key(2));
    let ht = hub.connect(h);
    let mt = hub.connect(m);
    Net {
        hub,
        host: (h, ht, Endpoint::new()),
        me: (m, mt, Endpoint::new()),
        backend: host_backend(),
    }
}

impl Net {
    /// Run both ends until the asker has its answer.
    fn answer(&mut self, id: u64, access: &dyn Access) -> Answer {
        for _ in 0..50 {
            self.host.2.pump(&mut self.host.1, &self.backend, access);
            self.me
                .2
                .pump(&mut self.me.1, &self.backend, &Allow::default());
            if let Some(a) = self.me.2.take(id) {
                return a;
            }
        }
        panic!("no answer");
    }
}

fn titles(a: &Answer) -> Vec<String> {
    match a {
        Answer::Hits { hits, .. } => hits.iter().map(|h| h.title.clone()).collect(),
        other => panic!("not hits: {other:?}"),
    }
}

#[test]
fn a_circle_computer_gets_everything_and_a_tagged_one_only_its_tags() {
    let mut n = net();
    let mut allow = Allow::default();
    allow.all.insert(n.me.0);
    let id =
        n.me.2
            .search(&mut n.me.1, n.host.0, "refund budget", 800)
            .unwrap();
    let t = titles(&n.answer(id, &allow));
    assert!(t.contains(&"Leads notes".to_string()), "{t:?}");

    let mut allow = Allow::default();
    allow.tags.insert(n.me.0, vec![]);
    let id =
        n.me.2
            .search(&mut n.me.1, n.host.0, "refund budget", 800)
            .unwrap();
    let t = titles(&n.answer(id, &allow));
    assert!(
        !t.contains(&"Leads notes".to_string()) && t.contains(&"Refund policy".to_string()),
        "{t:?}"
    );

    let mut allow = Allow::default();
    allow.tags.insert(n.me.0, vec!["slack:leads".into()]);
    let id =
        n.me.2
            .search(&mut n.me.1, n.host.0, "refund budget", 800)
            .unwrap();
    assert!(titles(&n.answer(id, &allow)).contains(&"Leads notes".to_string()));
}

#[test]
fn a_computer_with_no_grant_is_refused_and_nothing_is_served() {
    let mut n = net();
    let id = n.me.2.search(&mut n.me.1, n.host.0, "refund", 800).unwrap();
    match n.answer(id, &Allow::default()) {
        Answer::Refused(why) => assert!(why.contains("may not")),
        other => panic!("{other:?}"),
    }
    assert_eq!(n.host.2.stats().served, 0);
    let id = n.me.2.read(&mut n.me.1, n.host.0, 1, 0).unwrap();
    assert!(matches!(
        n.answer(id, &Allow::default()),
        Answer::Refused(_)
    ));
}

#[test]
fn a_private_document_cannot_be_read_by_id_without_its_tag() {
    let mut n = net();
    let leads = {
        let s = n.backend.store.lock().unwrap();
        let r = Reader::new(s.all_tags().unwrap());
        s.search("keep quiet", &r, None, 500).unwrap().hits[0].doc_id
    };
    let mut allow = Allow::default();
    allow.tags.insert(n.me.0, vec![]);
    let id = n.me.2.read(&mut n.me.1, n.host.0, leads, 0).unwrap();
    assert_eq!(n.answer(id, &allow), Answer::Doc(None));
    allow.all.insert(n.me.0);
    let id = n.me.2.read(&mut n.me.1, n.host.0, leads, 0).unwrap();
    match n.answer(id, &allow) {
        Answer::Doc(Some(d)) => assert!(d.text.contains("keep quiet")),
        other => panic!("{other:?}"),
    }
}

#[test]
fn a_long_document_is_read_in_pages_that_join_back_whole() {
    let mut n = net();
    let mut allow = Allow::default();
    allow.all.insert(n.me.0);
    let long = {
        let s = n.backend.store.lock().unwrap();
        let r = Reader::default();
        s.search("detail line", &r, None, 500).unwrap().hits[0].doc_id
    };
    let (mut text, mut offset) = (String::new(), 0);
    loop {
        let id = n.me.2.read(&mut n.me.1, n.host.0, long, offset).unwrap();
        let Answer::Doc(Some(d)) = n.answer(id, &allow) else {
            panic!("no page")
        };
        assert!(d.text.len() <= READ_PAGE);
        text.push_str(&d.text);
        offset += d.text.len();
        if offset >= d.total {
            break;
        }
    }
    assert_eq!(text.matches("refund detail line").count(), 8000);
}

#[test]
fn a_reply_from_another_computer_or_for_no_question_is_dropped() {
    let mut n = net();
    let stranger = key(9);
    let st = n.hub.connect(stranger);
    let mut st = st;
    let id = n.me.2.search(&mut n.me.1, n.host.0, "refund", 800).unwrap();
    // The stranger answers the question it overheard the id of: it was not asked.
    let forged = Frame::Hits {
        id,
        hits: vec![],
        left_out: 0,
        semantic: false,
    };
    send(&mut st, n.me.0, &forged).unwrap();
    // And a reply for an id nobody asked.
    let unasked = Frame::Doc { id: 999, doc: None };
    send(&mut n.host.1, n.me.0, &unasked).unwrap();
    n.me.2.pump(&mut n.me.1, &n.backend, &Allow::default());
    assert!(
        n.me.2.take(id).is_none(),
        "the forged reply must not answer it"
    );
    assert_eq!(n.me.2.stats().dropped, 2);
    // The real answer still lands afterwards.
    let mut allow = Allow::default();
    allow.all.insert(n.me.0);
    assert!(matches!(n.answer(id, &allow), Answer::Hits { .. }));
}

#[test]
fn a_question_nobody_answers_times_out_and_garbage_is_ignored() {
    let mut n = net();
    let id = n.me.2.search(&mut n.me.1, n.host.0, "refund", 800).unwrap();
    n.me.2.expire(Duration::ZERO);
    assert_eq!(n.me.2.take(id), Some(Answer::TimedOut));
    n.hub.disconnect(n.host.0);
    assert!(
        n.me.2.search(&mut n.me.1, n.host.0, "x", 800).is_err(),
        "offline host"
    );
    let h2 = n.hub.connect(n.host.0);
    n.host.1 = h2;
    let mut bad = n.hub.connect(key(8));
    bad.send(&Route::Peer(n.host.0), b"not json".to_vec())
        .unwrap();
    n.host.2.pump(&mut n.host.1, &n.backend, &Allow::default());
    assert_eq!(n.host.2.stats().dropped, 1);
}

#[test]
fn the_budget_a_question_asks_is_clamped() {
    let mut n = net();
    let mut allow = Allow::default();
    allow.all.insert(n.me.0);
    let id =
        n.me.2
            .search(&mut n.me.1, n.host.0, "refund", 10_000_000)
            .unwrap();
    let Answer::Hits { hits, .. } = n.answer(id, &allow) else {
        panic!()
    };
    let cost: usize = hits
        .iter()
        .map(|h| sequence_core::corpus::tokens(&h.text) + 24)
        .sum();
    assert!(cost <= BUDGET_MAX + 24 * 2, "{cost}");
}

#[test]
fn merging_lists_fuses_ranks_dedupes_and_respects_the_budget() {
    let h = |t: &str, text: &str| WireHit {
        doc_id: 1,
        source: "s".into(),
        title: t.into(),
        author: String::new(),
        ts: 1,
        url: String::new(),
        summary: String::new(),
        text: text.into(),
        score: 0.0,
        why: "words".into(),
        from: String::new(),
    };
    let a = vec![h("A", "x"), h("B", "x"), h("C", "x")];
    let b = vec![h("B", "x"), h("D", "x")];
    let m = merge(vec![a.clone(), b], 10_000);
    let order: Vec<&str> = m.iter().map(|x| x.title.as_str()).collect();
    assert_eq!(order[0], "B", "found by both lists: first");
    assert_eq!(order.len(), 4, "B is kept once");
    let tight = merge(vec![a], 30);
    assert_eq!(tight.len(), 1, "one hit always fits, a second does not");
}
