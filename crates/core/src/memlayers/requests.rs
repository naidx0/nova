//! Who asked memory what: one row per turn's recall and per memory search a Pilot runs ([`Store::mem_requests`]), the
//! Memory page's Requests and its Overview counts. Bounded: rows older than [`REQUESTS_DAYS`] go, and at most
//! [`REQUESTS_MAX`] stay. The words are the asker's, redacted and cut as a note's would be. A row also says which chat
//! it came from and which notes it read, so the page can show what each action touched
//! ([`Store::mem_request_notes`]). Also here: a note's use count when the person opens it.
use super::*;

/// How long a request row is kept.
pub const REQUESTS_DAYS: i64 = 30;
/// The most request rows kept.
pub const REQUESTS_MAX: i64 = 1000;
/// The most characters of a request's words kept.
pub const REQUEST_WORDS_MAX: usize = 200;
/// What a row from a Pilot's direct messages says it came from (its Pilot is the asker).
pub const DM_PLACE: &str = "Direct message";
/// The most notes a read's row names (its count stays whole).
pub const REQUEST_NOTES_MAX: usize = 20;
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
/// and whether it was a turn's recall (`turn`), a search (`search`), or a Pilot's write: a new note (`write`), the same
/// words kept again (`keep`), or a note that replaced older ones on its topic (`update`). A write names its note's uid,
/// a read the notes it gave (`notes`, the first [`REQUEST_NOTES_MAX`]). `thread` is the chat the action came from and
/// `place` that chat's name as it stands now: a channel as `#name`, a Pilot's direct messages as [`DM_PLACE`] (none
/// once the chat is deleted). `unverified` says the note a write made still waits for a person to accept it.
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
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub note: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub thread: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub place: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub notes: Vec<String>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub unverified: bool,
}

/// One note a request read or wrote, as it stands now: `gone` once it was forgotten or replaced, and for a change
/// (`update`) the words it replaced.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RequestNote {
    pub uid: String,
    pub topic: String,
    pub text: String,
    pub gone: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub before: Option<String>,
}

/// Old stores: the request log's `note` column (a write's note uid), its `thread` and `notes` columns (the chat a row
/// came from, the notes a read gave), and its `source` column (where an import's notes came from), added on open.
pub(crate) fn upgrade(conn: &rusqlite::Connection) -> rusqlite::Result<()> {
    for (name, kind) in [
        ("note", "TEXT"),
        ("thread", "INTEGER"),
        ("notes", "TEXT"),
        ("source", "TEXT"),
    ] {
        let has = conn
            .prepare("SELECT 1 FROM pragma_table_info('mem_requests') WHERE name=?1")?
            .exists([name])?;
        if !has {
            conn.execute_batch(&format!(
                "ALTER TABLE mem_requests ADD COLUMN {name} {kind}"
            ))?;
        }
    }
    Ok(())
}

impl Store {
    /// Keep one read ([`Request`]) and prune past [`REQUESTS_DAYS`] and [`REQUESTS_MAX`]: `found` is every note it
    /// gave, by uid (the row counts them all and names the first [`REQUEST_NOTES_MAX`]), `thread` the chat it came
    /// from. The words are redacted and cut to [`REQUEST_WORDS_MAX`] characters.
    #[allow(clippy::too_many_arguments)]
    pub fn mem_log_request(
        &self,
        asker: &Asker,
        thread: Option<i64>,
        query: &str,
        found: &[String],
        remote: usize,
        kind: MatchKind,
        via: &str,
    ) -> Result<(), String> {
        let named = &found[..found.len().min(REQUEST_NOTES_MAX)];
        let notes = (!named.is_empty()).then(|| named.join(" "));
        self.mem_log(
            asker,
            thread,
            query,
            (found.len(), remote),
            kind,
            via,
            (None, notes.as_deref()),
            None,
        )
    }

    /// Keep one import ([`Request`] with `via: "import"`): the person brought `written` notes in from `source` (its
    /// name, "Gmail"), picked by `query`. The row counts them all, names the first [`REQUEST_NOTES_MAX`], and says the
    /// source where a chat's name stands.
    pub fn mem_log_import(
        &self,
        source: &str,
        query: &str,
        written: &[String],
    ) -> Result<(), String> {
        let named = &written[..written.len().min(REQUEST_NOTES_MAX)];
        let notes = (!named.is_empty()).then(|| named.join(" "));
        let me = Asker::of(&Who::Person("me".into()), None);
        self.mem_log(
            &me,
            None,
            query,
            (written.len(), 0),
            MatchKind::None,
            "import",
            (None, notes.as_deref()),
            Some(source),
        )
    }

    /// One row: `hits` is the notes it gave and how many of them memory sources added, `touched` a write's note and a
    /// read's notes, `source` an import's.
    #[allow(clippy::too_many_arguments)]
    fn mem_log(
        &self,
        asker: &Asker,
        thread: Option<i64>,
        query: &str,
        (hits, remote): (usize, usize),
        kind: MatchKind,
        via: &str,
        (note, notes): (Option<&str>, Option<&str>),
        source: Option<&str>,
    ) -> Result<(), String> {
        let words: String = crate::proof::redact(query.trim())
            .chars()
            .take(REQUEST_WORDS_MAX)
            .collect();
        let at = now();
        self.conn
            .execute(
                "INSERT INTO mem_requests(at,asker_kind,asker,query,hits,remote,kind,via,note,thread,notes,source) VALUES(?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?12)",
                params![at, asker.kind, asker.id, words, hits as i64, remote as i64, kind.as_str(), via, note, thread, notes, source],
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

    /// The newest note's id, before a write: a write that returns a note at or under it kept an old one
    /// ([`Store::mem_log_write`]).
    pub fn mem_last_id(&self) -> i64 {
        self.conn
            .query_row("SELECT IFNULL(max(id), 0) FROM mem_entries", [], |r| {
                r.get(0)
            })
            .unwrap_or(0)
    }

    /// A Pilot's (or a run's) write `e` from thread `thread_id`, in the log beside the reads: `keep` when the same words
    /// were kept again (`e` is not newer than `before`, [`Store::mem_last_id`]), `update` when it replaced older notes on its topic, else `write`. A record for the page: the
    /// write stands when it cannot be kept.
    pub fn mem_log_write(&self, thread_id: i64, e: &MemEntry, before: i64) {
        let (who, _) = self.mem_brain_seat(thread_id);
        let pilot = self.mem_pilot_of_thread(thread_id);
        let replaced = self
            .conn
            .query_row(
                "SELECT EXISTS(SELECT 1 FROM mem_entries WHERE superseded_by=?1)",
                [e.id],
                |r| r.get::<_, bool>(0),
            )
            .unwrap_or(false);
        let via = if e.id <= before {
            "keep"
        } else if replaced {
            "update"
        } else {
            "write"
        };
        let words = if e.topic.is_empty() {
            e.text.clone()
        } else {
            format!("{}: {}", e.topic, e.text)
        };
        let asker = Asker::of(&who, pilot.as_deref());
        let _ = self.mem_log(
            &asker,
            Some(thread_id),
            &words,
            (1, 0),
            MatchKind::None,
            via,
            (Some(&e.uid), None),
            None,
        );
    }

    /// The notes request `id` read or wrote, as `by` sees them now ([`RequestNote`]): a write's note (with the words
    /// a change replaced), a read's notes in the order they were given. A note purged since, or one the page does not
    /// show `by`, is left out.
    pub fn mem_request_notes(&self, by: &str, id: i64) -> Result<Vec<RequestNote>, String> {
        let row: Option<(String, Option<String>, Option<String>)> = self
            .conn
            .query_row(
                "SELECT via, note, notes FROM mem_requests WHERE id=?1",
                [id],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
            )
            .optional()
            .map_err(db)?;
        let Some((via, note, notes)) = row else {
            return Ok(vec![]);
        };
        let notes = notes.unwrap_or_default();
        let mut out = Vec::new();
        for uid in note
            .iter()
            .map(String::as_str)
            .chain(notes.split_whitespace())
        {
            let Some(e) = self.mem_by_uid(uid)?.filter(|e| self.page_shows(by, e)) else {
                continue;
            };
            let before = if via == "update" {
                self.conn
                    .query_row(
                        "SELECT text FROM mem_entries WHERE superseded_by=?1 ORDER BY id DESC LIMIT 1",
                        [e.id],
                        |r| r.get(0),
                    )
                    .optional()
                    .map_err(db)?
            } else {
                None
            };
            out.push(RequestNote {
                uid: uid.to_string(),
                gone: e.deleted_at.is_some() || e.superseded_by.is_some(),
                topic: e.topic,
                text: e.text,
                before,
            });
        }
        Ok(out)
    }

    /// The newest `limit` requests, newest first.
    pub fn mem_requests(&self, limit: usize) -> Result<Vec<Request>, String> {
        let mut st = self
            .conn
            .prepare_cached("SELECT r.id,r.at,r.asker_kind,r.asker,r.query,r.hits,r.remote,r.kind,r.via,r.note,r.thread,r.notes,t.title,t.kind,EXISTS(SELECT 1 FROM app_kv k WHERE k.key='dm.thread.'||r.thread AND k.value<>''),EXISTS(SELECT 1 FROM mem_entries e WHERE e.uid=r.note AND e.reviewed=0 AND e.deleted_at IS NULL AND e.superseded_by IS NULL),r.source FROM mem_requests r LEFT JOIN threads t ON t.id=r.thread ORDER BY r.at DESC, r.id DESC LIMIT ?1")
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
                    note: r.get(9)?,
                    thread: r.get(10)?,
                    notes: r
                        .get::<_, Option<String>>(11)?
                        .unwrap_or_default()
                        .split_whitespace()
                        .map(str::to_string)
                        .collect(),
                    place: r.get::<_, Option<String>>(16)?.or(r
                        .get::<_, Option<String>>(12)?
                        .and_then(|title| {
                            let channel =
                                r.get::<_, Option<String>>(13).ok()? == Some("project".into());
                            match (r.get::<_, bool>(14).ok()?, channel) {
                                (true, _) => Some(DM_PLACE.to_string()),
                                (_, true) => {
                                    Some(format!("#{}", title.trim_start_matches(['#', ' '])))
                                }
                                _ => Some(title).filter(|t| !t.is_empty()),
                            }
                        })),
                    unverified: r.get(15)?,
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
