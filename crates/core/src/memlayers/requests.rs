//! Who asked memory what: one row per turn's recall and per memory search a Pilot runs ([`Store::mem_requests`]), the
//! Memory page's Requests and its Overview counts. Bounded: rows older than [`REQUESTS_DAYS`] go, and at most
//! [`REQUESTS_MAX`] stay. The words are the asker's, redacted and cut as a note's would be. Also here: a note's use
//! count when the person opens it.
use super::*;

/// How long a request row is kept.
pub const REQUESTS_DAYS: i64 = 30;
/// The most request rows kept.
pub const REQUESTS_MAX: i64 = 1000;
/// The most characters of a request's words kept.
pub const REQUEST_WORDS_MAX: usize = 200;
const DAY_MS: i64 = 86_400_000;

/// Which channel found a hit, or a request's hits: the words (bm25 over FTS5), the meaning (cosine over vectors), or
/// both. `None` when nothing matched.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum MatchKind {
    Keyword,
    Vector,
    Both,
    None,
}

impl MatchKind {
    pub fn of(word: bool, vector: bool) -> MatchKind {
        match (word, vector) {
            (true, true) => MatchKind::Both,
            (true, false) => MatchKind::Keyword,
            (false, true) => MatchKind::Vector,
            (false, false) => MatchKind::None,
        }
    }
    pub fn as_str(self) -> &'static str {
        match self {
            MatchKind::Keyword => "keyword",
            MatchKind::Vector => "vector",
            MatchKind::Both => "both",
            MatchKind::None => "none",
        }
    }
}

/// The ranking a query gives: the ids best first (the word and meaning rankings fused when both ran), and which
/// channel found each.
#[derive(Debug, Default)]
pub(crate) struct Fused {
    pub(crate) order: Vec<i64>,
    word: HashSet<i64>,
    vector: HashSet<i64>,
}

impl Fused {
    pub(crate) fn new(word: Vec<i64>, vector: Vec<i64>) -> Fused {
        let order = if vector.is_empty() {
            word.clone()
        } else {
            crate::memembed::fuse(&word, &vector)
        };
        Fused {
            order,
            word: word.into_iter().collect(),
            vector: vector.into_iter().collect(),
        }
    }
    pub(crate) fn kind(&self, id: i64) -> MatchKind {
        MatchKind::of(self.word.contains(&id), self.vector.contains(&id))
    }
    /// What the request's hits came from, over the ids `given`.
    pub(crate) fn summary(&self, given: impl IntoIterator<Item = i64>) -> MatchKind {
        let (mut w, mut v) = (false, false);
        for id in given {
            w |= self.word.contains(&id);
            v |= self.vector.contains(&id);
        }
        MatchKind::of(w, v)
    }
}

/// Who asked: a Pilot (`pilot`), a person or a bot, by id.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Asker {
    pub kind: String,
    pub id: String,
}

impl Asker {
    /// The asker a seat is, or the Pilot it runs as.
    pub fn of(who: &Who, pilot: Option<&str>) -> Asker {
        let (kind, id) = match (pilot, who) {
            (Some(p), _) => ("pilot", p),
            (None, Who::Teammate(t)) => ("pilot", t.as_str()),
            (None, Who::Bot(b)) => ("bot", b.as_str()),
            (None, Who::Person(p)) => ("person", p.as_str()),
        };
        Asker {
            kind: kind.into(),
            id: id.into(),
        }
    }
}

/// One request: who asked, their words, when, how many notes came back (and how many from memory sources), what found them,
/// and whether it was a turn's recall (`turn`) or a search (`search`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Request {
    pub id: i64,
    pub at: i64,
    pub asker: Asker,
    pub query: String,
    pub hits: i64,
    pub remote: i64,
    pub kind: MatchKind,
    pub via: String,
}

impl Store {
    /// Keep one request ([`Request`]) and prune past [`REQUESTS_DAYS`] and [`REQUESTS_MAX`]. The words are redacted
    /// and cut to [`REQUEST_WORDS_MAX`] characters.
    pub fn mem_log_request(
        &self,
        asker: &Asker,
        query: &str,
        hits: usize,
        remote: usize,
        kind: MatchKind,
        via: &str,
    ) -> Result<(), String> {
        let words: String = crate::proof::redact(query.trim())
            .chars()
            .take(REQUEST_WORDS_MAX)
            .collect();
        let at = now();
        self.conn
            .execute(
                "INSERT INTO mem_requests(at,asker_kind,asker,query,hits,remote,kind,via) VALUES(?1,?2,?3,?4,?5,?6,?7,?8)",
                params![at, asker.kind, asker.id, words, hits as i64, remote as i64, kind.as_str(), via],
            )
            .map_err(db)?;
        self.conn
            .execute(
                "DELETE FROM mem_requests WHERE at < ?1 OR id <= (SELECT id FROM mem_requests ORDER BY id DESC LIMIT 1 OFFSET ?2)",
                params![at - REQUESTS_DAYS * DAY_MS, REQUESTS_MAX],
            )
            .map_err(db)?;
        Ok(())
    }

    /// The newest `limit` requests, newest first.
    pub fn mem_requests(&self, limit: usize) -> Result<Vec<Request>, String> {
        let mut st = self
            .conn
            .prepare_cached("SELECT id,at,asker_kind,asker,query,hits,remote,kind,via FROM mem_requests ORDER BY at DESC, id DESC LIMIT ?1")
            .map_err(db)?;
        let rows = st
            .query_map([limit as i64], |r| {
                let kind: String = r.get(7)?;
                Ok(Request {
                    id: r.get(0)?,
                    at: r.get(1)?,
                    asker: Asker {
                        kind: r.get(2)?,
                        id: r.get(3)?,
                    },
                    query: r.get(4)?,
                    hits: r.get(5)?,
                    remote: r.get(6)?,
                    kind: serde_json::from_value(Value::String(kind)).unwrap_or(MatchKind::None),
                    via: r.get(8)?,
                })
            })
            .map_err(db)?
            .collect::<rusqlite::Result<_>>()
            .map_err(db)?;
        Ok(rows)
    }

    /// A note the person opened counts as used once more: the same count a recall into a turn adds to.
    pub fn mem_note_opened(&self, id: i64) -> Result<(), String> {
        self.conn
            .execute("UPDATE mem_entries SET uses=uses+1 WHERE id=?1", [id])
            .map_err(db)?;
        Ok(())
    }

    /// Whether the semantic channel is on for this store (an embedder is set): recall then fuses meaning with words.
    pub fn mem_vectors_on(&self) -> bool {
        self.embedder().is_some()
    }
}

use serde_json::Value;
