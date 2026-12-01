//! One brain across computers (`~/dev/lanes/central-brain-plan.md` slice 3): a computer asks another computer's corpus a
//! question and gets the best passages back, without the corpus ever being copied.
//!
//! In plain words: the team's always-on computer (or any of a person's computers) holds the big `corpus.db`. Another
//! computer sends it a search over the `corpus` channel, sealed end to end like every channel of the peer node. The host
//! looks up what the asker's key may read ([`Access`]), runs the search under exactly those tags, and sends back at most
//! the token budget of passages with their citations. A key it has no grant for is told so and gets nothing. A reply is
//! taken only from the computer the question went to, for a question still waiting; anything else is dropped.
//!
//! The engine is a plain state machine over a [`seq_peer::transport::Transport`] (the app's is a sealed iroh channel,
//! [`CHANNEL`], kept to the circle or the team by `IrohNode::restrict`); the app pumps it on network events.
use seq_peer::id::KeyId;
use seq_peer::transport::{Received, Route, Transport, TransportError};
use sequence_core::corpus::{CorpusStore, DocFull, Found, Hit, Reader};
use sequence_core::memembed::Embedder;
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

/// The channel the engine runs on (members only on the node: `IrohNode::restrict`).
pub const CHANNEL: &str = "corpus";
/// A question with no answer after this long is given up.
pub const TIMEOUT: Duration = Duration::from_secs(20);
/// Token budget limits a question may ask for, and the bytes of a document one `Read` returns.
pub const BUDGET_MIN: usize = 100;
pub const BUDGET_MAX: usize = 4000;
pub const READ_PAGE: usize = 64 * 1024;
/// Questions waiting at once (an answer lost to a dropped link must not grow the table forever).
const PENDING_MAX: usize = 256;
/// Bytes of one frame a receiver parses.
const FRAME_MAX: usize = 512 * 1024;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct WireHit {
    pub doc_id: i64,
    pub source: String,
    pub title: String,
    pub author: String,
    pub ts: i64,
    pub url: String,
    pub summary: String,
    pub text: String,
    pub score: f64,
    pub why: String,
    /// The computer that answered (its key in hex), set by the asker, never by the wire.
    #[serde(default, skip_serializing)]
    pub from: String,
}

impl From<&Hit> for WireHit {
    fn from(h: &Hit) -> Self {
        WireHit {
            doc_id: h.doc_id,
            source: h.source.clone(),
            title: h.title.clone(),
            author: h.author.clone(),
            ts: h.ts,
            url: h.url.clone(),
            summary: h.summary.clone(),
            text: h.text.clone(),
            score: h.score,
            why: h.why.to_string(),
            from: String::new(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct WireDoc {
    pub id: i64,
    pub source: String,
    pub title: String,
    pub author: String,
    pub ts: i64,
    pub url: String,
    pub summary: String,
    /// The slice of the text asked for.
    pub text: String,
    /// Bytes of the whole text, so the asker knows whether to ask for the next page.
    pub total: usize,
}

/// One frame on the channel (JSON inside the sealed envelope).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "t", rename_all = "snake_case")]
pub enum Frame {
    Search {
        id: u64,
        q: String,
        budget: usize,
    },
    Hits {
        id: u64,
        hits: Vec<WireHit>,
        left_out: usize,
        semantic: bool,
    },
    Read {
        id: u64,
        doc: i64,
        offset: usize,
    },
    Doc {
        id: u64,
        doc: Option<WireDoc>,
    },
    /// The asker's key has no grant, or the question was malformed.
    Refused {
        id: u64,
        why: String,
    },
}

/// What a computer may read of this corpus.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Grant {
    /// Every tag in use (the person's own computers).
    All,
    /// These tags and the public documents (a teammate, a bot).
    Tags(Vec<String>),
}

pub trait Access {
    /// `None`: this key may ask nothing.
    fn grant(&self, key: &KeyId) -> Option<Grant>;
}

/// A fixed table: the app builds it from the device circle (`all`) and the team's grants (`tags`).
#[derive(Debug, Clone, Default)]
pub struct Allow {
    pub all: HashSet<KeyId>,
    pub tags: HashMap<KeyId, Vec<String>>,
}

impl Access for Allow {
    fn grant(&self, key: &KeyId) -> Option<Grant> {
        if self.all.contains(key) {
            Some(Grant::All)
        } else {
            self.tags.get(key).cloned().map(Grant::Tags)
        }
    }
}

/// What a host answers from. [`Local`] is the app's: a corpus store and the embedder the machine has.
pub trait Backend {
    fn search(&self, q: &str, reader: &Reader, budget: usize) -> Result<Found, String>;
    fn read(&self, id: i64, reader: &Reader) -> Result<Option<DocFull>, String>;
    fn all_tags(&self) -> Vec<String>;
}

pub struct Local {
    pub store: Mutex<CorpusStore>,
    pub embedder: Option<Arc<dyn Embedder>>,
}

impl Backend for Local {
    fn search(&self, q: &str, reader: &Reader, budget: usize) -> Result<Found, String> {
        let s = self.store.lock().unwrap_or_else(|e| e.into_inner());
        s.search(q, reader, self.embedder.as_deref(), budget)
            .map_err(|e| e.to_string())
    }
    fn read(&self, id: i64, reader: &Reader) -> Result<Option<DocFull>, String> {
        let s = self.store.lock().unwrap_or_else(|e| e.into_inner());
        s.read_doc(id, reader).map_err(|e| e.to_string())
    }
    fn all_tags(&self) -> Vec<String> {
        let s = self.store.lock().unwrap_or_else(|e| e.into_inner());
        s.all_tags().unwrap_or_default()
    }
}

/// What came back for a question.
#[derive(Debug, Clone, PartialEq)]
pub enum Answer {
    Hits {
        hits: Vec<WireHit>,
        left_out: usize,
        semantic: bool,
    },
    Doc(Option<WireDoc>),
    Refused(String),
    TimedOut,
}

#[derive(Debug)]
struct Pending {
    to: KeyId,
    at: Instant,
}

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct Stats {
    pub served: u64,
    pub refused: u64,
    pub dropped: u64,
}

/// Both ends on one channel: it answers what other computers ask and collects what it asked itself.
#[derive(Debug, Default)]
pub struct Endpoint {
    next: u64,
    pending: HashMap<u64, Pending>,
    done: HashMap<u64, Answer>,
    stats: Stats,
}

fn send(t: &mut dyn Transport, to: KeyId, f: &Frame) -> Result<(), TransportError> {
    let bytes = crate::json_to_vec(f).map_err(|_| TransportError::TooLarge)?;
    t.send(&Route::Peer(to), bytes)
}

fn hex(k: &KeyId) -> String {
    k.0.iter().map(|b| format!("{b:02x}")).collect()
}

impl Endpoint {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn stats(&self) -> Stats {
        self.stats
    }

    /// Ask `host` for the best passages for `q`, at most `budget` tokens of them. Returns the question's id.
    pub fn search(
        &mut self,
        t: &mut dyn Transport,
        host: KeyId,
        q: &str,
        budget: usize,
    ) -> Result<u64, TransportError> {
        self.ask(t, host, |id| Frame::Search {
            id,
            q: q.to_string(),
            budget: budget.clamp(BUDGET_MIN, BUDGET_MAX),
        })
    }

    /// Ask `host` for a document of its corpus, from byte `offset` of its text.
    pub fn read(
        &mut self,
        t: &mut dyn Transport,
        host: KeyId,
        doc: i64,
        offset: usize,
    ) -> Result<u64, TransportError> {
        self.ask(t, host, |id| Frame::Read { id, doc, offset })
    }

    fn ask(
        &mut self,
        t: &mut dyn Transport,
        host: KeyId,
        frame: impl FnOnce(u64) -> Frame,
    ) -> Result<u64, TransportError> {
        if self.pending.len() >= PENDING_MAX {
            return Err(TransportError::Full);
        }
        self.next += 1;
        let id = self.next;
        send(t, host, &frame(id))?;
        self.pending.insert(
            id,
            Pending {
                to: host,
                at: Instant::now(),
            },
        );
        Ok(id)
    }

    /// The answer to question `id`, once it is in (taken: asking again gives `None`).
    pub fn take(&mut self, id: u64) -> Option<Answer> {
        self.done.remove(&id)
    }

    /// Give up on questions older than `after`: each becomes [`Answer::TimedOut`].
    pub fn expire(&mut self, after: Duration) {
        let late: Vec<u64> = self
            .pending
            .iter()
            .filter(|(_, p)| p.at.elapsed() >= after)
            .map(|(id, _)| *id)
            .collect();
        for id in late {
            self.pending.remove(&id);
            self.done.insert(id, Answer::TimedOut);
        }
    }

    /// Read what arrived: answer other computers' questions from `backend` under `access`, and file the replies to ours.
    pub fn pump(&mut self, t: &mut dyn Transport, backend: &dyn Backend, access: &dyn Access) {
        while let Some(r) = t.try_recv() {
            let Received::Frame { from, bytes } = r else {
                continue;
            };
            if bytes.len() > FRAME_MAX {
                self.stats.dropped += 1;
                continue;
            }
            let Ok(frame) = crate::json_from_slice::<Frame>(&bytes) else {
                self.stats.dropped += 1;
                continue;
            };
            match frame {
                Frame::Search { id, q, budget } => {
                    let reply = self.serve(from, access, backend, |reader| {
                        match backend.search(&q, reader, budget.clamp(BUDGET_MIN, BUDGET_MAX)) {
                            Ok(f) => Frame::Hits {
                                id,
                                hits: f.hits.iter().map(WireHit::from).collect(),
                                left_out: f.left_out,
                                semantic: f.semantic,
                            },
                            Err(e) => Frame::Refused { id, why: e },
                        }
                    });
                    let reply = reply.unwrap_or(Frame::Refused {
                        id,
                        why: "this computer may not search that corpus".into(),
                    });
                    let _ = send(t, from, &reply);
                }
                Frame::Read { id, doc, offset } => {
                    let reply = self.serve(from, access, backend, |reader| {
                        match backend.read(doc, reader) {
                            Ok(d) => Frame::Doc {
                                id,
                                doc: d.map(|d| page(d, offset)),
                            },
                            Err(e) => Frame::Refused { id, why: e },
                        }
                    });
                    let reply = reply.unwrap_or(Frame::Refused {
                        id,
                        why: "this computer may not read that corpus".into(),
                    });
                    let _ = send(t, from, &reply);
                }
                Frame::Hits {
                    id,
                    mut hits,
                    left_out,
                    semantic,
                } => {
                    if self.accept(id, &from) {
                        let who = hex(&from);
                        for h in &mut hits {
                            h.from.clone_from(&who);
                        }
                        self.done.insert(
                            id,
                            Answer::Hits {
                                hits,
                                left_out,
                                semantic,
                            },
                        );
                    }
                }
                Frame::Doc { id, doc } => {
                    if self.accept(id, &from) {
                        self.done.insert(id, Answer::Doc(doc));
                    }
                }
                Frame::Refused { id, why } => {
                    if self.accept(id, &from) {
                        self.done.insert(id, Answer::Refused(why));
                    }
                }
            }
        }
        self.expire(TIMEOUT);
    }

    /// The reader `from` is granted, and `f` run under it; `None` when it has no grant.
    fn serve(
        &mut self,
        from: KeyId,
        access: &dyn Access,
        backend: &dyn Backend,
        f: impl FnOnce(&Reader) -> Frame,
    ) -> Option<Frame> {
        let reader = match access.grant(&from)? {
            Grant::All => Reader::new(backend.all_tags()),
            Grant::Tags(t) => Reader::new(t),
        };
        self.stats.served += 1;
        Some(f(&reader))
    }

    /// A reply counts only for a question still waiting, from the computer it was sent to.
    fn accept(&mut self, id: u64, from: &KeyId) -> bool {
        match self.pending.get(&id) {
            Some(p) if p.to == *from => {
                self.pending.remove(&id);
                true
            }
            _ => {
                self.stats.dropped += 1;
                false
            }
        }
    }
}

/// `d` from byte `offset`, at most [`READ_PAGE`] bytes, cut on a character boundary.
fn page(d: DocFull, offset: usize) -> WireDoc {
    let total = d.text.len();
    let mut start = offset.min(total);
    while !d.text.is_char_boundary(start) {
        start += 1;
    }
    let mut end = (start + READ_PAGE).min(total);
    while !d.text.is_char_boundary(end) {
        end -= 1;
    }
    WireDoc {
        id: d.id,
        source: d.source,
        title: d.title,
        author: d.author,
        ts: d.ts,
        url: d.url,
        summary: d.summary,
        text: d.text[start..end].to_string(),
        total,
    }
}

/// One ranked list out of several (this computer's corpus and each host's answer): reciprocal-rank fusion over the lists,
/// the same passage found twice kept once, cut to `budget` tokens.
pub fn merge(lists: Vec<Vec<WireHit>>, budget: usize) -> Vec<WireHit> {
    let mut score: HashMap<(String, String, i64), (f64, WireHit)> = HashMap::new();
    for list in lists {
        for (rank, h) in list.into_iter().enumerate() {
            let key = (h.source.clone(), h.title.clone(), h.ts);
            let add = 1.0 / (60.0 + rank as f64 + 1.0);
            score
                .entry(key)
                .and_modify(|e| e.0 += add)
                .or_insert((add, h));
        }
    }
    let mut all: Vec<(f64, WireHit)> = score.into_values().collect();
    all.sort_by(|a, b| b.0.total_cmp(&a.0).then(a.1.title.cmp(&b.1.title)));
    let mut spent = 0;
    let mut out = vec![];
    for (_, h) in all {
        let cost =
            sequence_core::corpus::tokens(&h.text) + sequence_core::corpus::tokens(&h.summary) + 24;
        if spent + cost > budget && !out.is_empty() {
            break;
        }
        spent += cost;
        out.push(h);
    }
    out
}

#[allow(dead_code)] // some crates only call it under a feature or a test
pub(crate) fn json_to_string<T: serde::Serialize + ?Sized>(t: &T) -> serde_json::Result<String> {
    serde_json::to_string(&serde_json::to_value(t)?)
}

#[allow(dead_code)] // some crates only call it under a feature or a test
pub(crate) fn json_to_vec<T: serde::Serialize + ?Sized>(t: &T) -> serde_json::Result<Vec<u8>> {
    serde_json::to_vec(&serde_json::to_value(t)?)
}

#[allow(dead_code)] // some crates only call it under a feature or a test
pub(crate) fn json_to_vec_pretty<T: serde::Serialize + ?Sized>(
    t: &T,
) -> serde_json::Result<Vec<u8>> {
    serde_json::to_vec_pretty(&serde_json::to_value(t)?)
}

#[allow(dead_code)] // some crates only call it under a feature or a test
pub(crate) fn json_to_string_pretty<T: serde::Serialize + ?Sized>(
    t: &T,
) -> serde_json::Result<String> {
    serde_json::to_string_pretty(&serde_json::to_value(t)?)
}

#[allow(dead_code)] // some crates only call it under a feature or a test
pub(crate) fn json_from_slice<T: serde::de::DeserializeOwned>(b: &[u8]) -> serde_json::Result<T> {
    serde_json::from_value(serde_json::from_slice(b)?)
}

#[cfg(test)]
mod tests;
