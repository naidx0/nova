//! The company corpus across the person's computers: the computer that holds
//! `corpus.db` answers searches from the others, and any computer can ask all of them at once.
//!
//! Two threads, both started once the peer node runs ([`spawn`]):
//! - **serve and ask** (`peer-corpus`): runs `seq_corpus_net::Endpoint` on the sealed `corpus` channel, which the node
//!   keeps to the device circle (`Machine::sync_links`). A circle computer may read every tag of this corpus; nobody
//!   else may ask. It also carries the questions [`CorpusHandle::search_circle`] sends out. It runs on events only (the
//!   network, a question from this computer) and waits with no timer while idle.
//! - **keep current** (`corpus-sync`): every [`SYNC_EVERY`] it pulls the registered sources, summarizes what is new and
//!   embeds what has no vector (`CorpusStore::sync_all`), on its own database connection so a long import never holds up
//!   an answer. With no source registered it does nothing.
use super::commands::Peers;
use super::sync::bridge;
use crate::R;
use seq_corpus_net::{merge, Allow, Answer, Endpoint, Local, WireHit, BUDGET_MAX};
use seq_peer::id::KeyId;
use seq_peer::transport::Transport;
use sequence_core::corpus::{
    self,
    summarize::{Extractive, Or},
    CorpusStore, Reader,
};
use sequence_core::memembed::Embedder;
use std::collections::VecDeque;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering::SeqCst};
use std::sync::mpsc::{channel, Sender};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

/// How often the registered sources are pulled.
pub const SYNC_EVERY: Duration = Duration::from_secs(600);
/// While a question of this computer is out, the thread looks again after this long.
const BUSY: Duration = Duration::from_millis(100);

/// Who may read this corpus over the channel: a circle computer gets every tag (the same person), a computer the
/// owner granted tags to (`corpus_grant` rows in this corpus) gets exactly them, and nobody else gets a grant. A
/// granted key that is also in the circle keeps `All`.
fn access(circle: &[KeyId], backend: Option<&Local>) -> Allow {
    let mut allow = Allow {
        all: circle.iter().copied().collect(),
        ..Allow::default()
    };
    if let Some(b) = backend {
        for (k, tags) in b
            .store
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .corpus_grants()
            .unwrap_or_default()
        {
            if let Some(key) = KeyId::from_hex(&k) {
                if !allow.all.contains(&key) {
                    allow.tags.insert(key, tags);
                }
            }
        }
    }
    allow
}

struct Ask {
    hosts: Vec<KeyId>,
    q: String,
    budget: usize,
    reply: Sender<Vec<(KeyId, Answer)>>,
}

struct Waiting {
    ids: Vec<(KeyId, u64)>,
    got: Vec<(KeyId, Answer)>,
    reply: Sender<Vec<(KeyId, Answer)>>,
    until: Instant,
}

/// What the corpus threads did, and how to ask.
#[derive(Clone)]
pub struct CorpusHandle {
    data: PathBuf,
    peers: Peers,
    asks: Arc<Mutex<VecDeque<Ask>>>,
    /// Passes the serve thread made.
    pub passes: Arc<AtomicU64>,
    /// Questions from other computers it answered.
    pub served: Arc<AtomicU64>,
}

impl CorpusHandle {
    /// Search this computer's corpus and every other computer of the circle it answers at once (on a server, not one
    /// the person has not seen yet), fused and cut to `budget` tokens. A computer that does not answer within `wait`
    /// is left out; the answer says nothing about it.
    pub fn search_circle(&self, q: &str, budget: usize, wait: Duration) -> R<Vec<WireHit>> {
        let budget = budget.clamp(100, BUDGET_MAX);
        let hosts = self.peers.with_quiet(|m| Ok(m.answering_keys()))?;
        let (tx, rx) = channel();
        if !hosts.is_empty() {
            self.asks
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .push_back(Ask {
                    hosts,
                    q: q.to_string(),
                    budget,
                    reply: tx,
                });
            self.peers.wake().notify();
        } else {
            drop(tx);
        }
        let mut lists = vec![];
        if let Some(local) = local_search(&self.data, q, budget) {
            lists.push(local);
        }
        if let Ok(answers) = rx.recv_timeout(wait) {
            for (_, a) in answers {
                if let Answer::Hits { hits, .. } = a {
                    lists.push(hits);
                }
            }
        }
        Ok(merge(lists, budget))
    }

    /// Ask one computer's corpus: a team host this seat's key has a grant on, reached over the corpus channel. Its
    /// answer comes back as its own list (no local merge: the question went to that host alone).
    pub fn search_host(
        &self,
        host: KeyId,
        q: &str,
        budget: usize,
        wait: Duration,
    ) -> R<Vec<WireHit>> {
        let budget = budget.clamp(100, BUDGET_MAX);
        let (tx, rx) = channel();
        self.asks
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .push_back(Ask {
                hosts: vec![host],
                q: q.to_string(),
                budget,
                reply: tx,
            });
        self.peers.wake().notify();
        let mut hits = vec![];
        if let Ok(answers) = rx.recv_timeout(wait) {
            for (_, a) in answers {
                if let Answer::Hits { hits: h, .. } = a {
                    hits = h;
                }
            }
        }
        Ok(hits)
    }
}

/// This computer's own answer, when it holds a corpus (every tag: the person reading their own).
fn local_search(data: &std::path::Path, q: &str, budget: usize) -> Option<Vec<WireHit>> {
    let db = corpus::db_path(data);
    if !db.is_file() {
        return None;
    }
    let s = CorpusStore::open(&db).ok()?;
    let reader = Reader::new(s.all_tags().ok()?);
    let embedder = seq_providers::embed_ollama::OllamaEmbedder::detect();
    let found = s
        .search(
            q,
            &reader,
            embedder.as_ref().map(|e| e as &dyn Embedder),
            budget,
        )
        .ok()?;
    Some(found.hits.iter().map(WireHit::from).collect())
}

/// Start both corpus threads for a running peer node. `None` when peer chats are off.
pub fn spawn(data: PathBuf, peers: Peers) -> Option<CorpusHandle> {
    if !peers.running() {
        return None;
    }
    let handle = CorpusHandle {
        data: data.clone(),
        peers: peers.clone(),
        asks: Arc::default(),
        passes: Arc::default(),
        served: Arc::default(),
    };
    let h = handle.clone();
    std::thread::Builder::new()
        .name("peer-corpus".into())
        .spawn(move || serve(h))
        .ok()?;
    let d = data;
    std::thread::Builder::new()
        .name("corpus-sync".into())
        .spawn(move || keep_current(&d))
        .ok()?;
    Some(handle)
}

fn serve(h: CorpusHandle) {
    let wake = h.peers.wake();
    let gen = Arc::new(AtomicU64::new(u64::MAX));
    let mut chan: Option<(u64, Box<dyn Transport>)> = None;
    let mut ep = Endpoint::new();
    let mut waiting: Vec<Waiting> = vec![];
    let mut backend: Option<Local> = None;
    loop {
        let seen = wake.generation();
        let have = chan.as_ref().map(|c| c.0);
        // The channel and the circle's keys, read together under the machine's lock.
        let state = h.peers.with_quiet(|m| {
            let fresh = match Some(m.net_gen()) == have {
                true => None,
                false => Some(m.corpus_channel()?),
            };
            Ok((fresh, m.answering_keys()))
        });
        let Ok((fresh, circle)) = state else {
            // The node is not up (yet): look again on the next event.
            wake.wait(seen, Some(Duration::from_secs(5)));
            continue;
        };
        if let Some((g, t, w)) = fresh {
            ep = Endpoint::new();
            waiting.clear();
            gen.store(g, SeqCst);
            if let Some(w) = w {
                bridge(w, h.peers.wake(), g, gen.clone());
            }
            chan = Some((g, t));
        }
        let db = corpus::db_path(&h.data);
        if backend.is_none() && db.is_file() {
            if let Ok(s) = CorpusStore::open(&db) {
                backend = Some(Local {
                    store: Mutex::new(s),
                    embedder: seq_providers::embed_ollama::OllamaEmbedder::detect()
                        .map(|e| Arc::new(e) as Arc<dyn Embedder>),
                });
            }
        }
        if let Some((_, t)) = chan.as_mut() {
            let access = access(&circle, backend.as_ref());
            // A computer with no corpus still answers, with nothing to find.
            let empty = Local {
                store: Mutex::new(CorpusStore::memory().expect("in-memory corpus")),
                embedder: None,
            };
            let served_before = ep.stats().served;
            ep.pump(&mut **t, backend.as_ref().unwrap_or(&empty), &access);
            h.served
                .fetch_add(ep.stats().served - served_before, SeqCst);
            // New questions of this computer.
            let asks: Vec<Ask> = h
                .asks
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .drain(..)
                .collect();
            for a in asks {
                let mut ids = vec![];
                for host in &a.hosts {
                    if let Ok(id) = ep.search(&mut **t, *host, &a.q, a.budget) {
                        ids.push((*host, id));
                    }
                }
                waiting.push(Waiting {
                    ids,
                    got: vec![],
                    reply: a.reply,
                    until: Instant::now() + seq_corpus_net::TIMEOUT,
                });
            }
            for w in &mut waiting {
                w.ids.retain(|(host, id)| match ep.take(*id) {
                    Some(a) => {
                        w.got.push((*host, a));
                        false
                    }
                    None => true,
                });
            }
            waiting.retain(|w| {
                let done = w.ids.is_empty() || Instant::now() >= w.until;
                if done {
                    let _ = w.reply.send(w.got.clone());
                }
                !done
            });
        }
        h.passes.fetch_add(1, SeqCst);
        wake.wait(seen, (!waiting.is_empty()).then_some(BUSY));
    }
}

/// Pull the registered sources now and then. The store is opened for each round and dropped after it.
fn keep_current(data: &std::path::Path) {
    loop {
        let db = corpus::db_path(data);
        if db.is_file() {
            if let Ok(mut s) = CorpusStore::open(&db) {
                if s.sources().is_ok_and(|v| !v.is_empty()) {
                    let embedder = seq_providers::embed_ollama::OllamaEmbedder::detect();
                    let writer = seq_providers::ollama_summary::OllamaSummarizer::detect();
                    let now = jiff::Timestamp::now().as_millisecond();
                    let emb = embedder.as_ref().map(|e| e as &dyn Embedder);
                    // Live sources resolve their connector rows and secrets where the app keeps them.
                    let rows = {
                        let db = data.join("sequence.db");
                        if !db.is_file() {
                            vec![]
                        } else {
                            seq_mcp::plugins::runnable(
                                sequence_core::Store::open_read_only(&db)
                                    .and_then(|s| s.connectors())
                                    .unwrap_or_default(),
                            )
                        }
                    };
                    let _ = match writer {
                        Some(m) => s.sync_all_live(
                            None,
                            &Or(m, Extractive),
                            emb,
                            &rows,
                            &crate::connectors::Vault,
                            now,
                        ),
                        None => s.sync_all_live(
                            None,
                            &Extractive,
                            emb,
                            &rows,
                            &crate::connectors::Vault,
                            now,
                        ),
                    };
                }
            }
        }
        // wait: the corpus is pulled on a real timer by design (every SYNC_EVERY).
        std::thread::sleep(SYNC_EVERY);
    }
}

#[cfg(test)]
mod tests;
