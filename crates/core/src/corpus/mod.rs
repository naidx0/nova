//! The company corpus (docs/plans, `~/dev/lanes/central-brain-plan.md` slice 2): what a team's sources hold (meeting
//! transcripts, chat history, documents, tables), imported into a separate `corpus.db` and searched on demand. One
//! pipeline for every source:
//!
//! ```text
//! Adapter.pull(cursor) -> Document* -> redact -> put_doc (hash: unchanged = no work) -> chunks + full text index
//!                      -> summarize_pending (gloss + summary) -> embed_pending (vectors) -> search
//! ```
//!
//! - An [`Adapter`] knows one source and nothing else: it turns what the source holds into [`Document`]s and a cursor.
//!   File adapters (a folder, Zoom/Teams/Meet WebVTT transcripts, a Slack export) need no credentials; a live adapter
//!   over the person's own connectors fits the same trait.
//! - Importing twice changes nothing: a document is keyed by (source, external id) and skipped when its hash is
//!   unchanged. Secrets are redacted before anything is stored.
//! - Access is a tag on each document (`""` = everyone in the space). A [`Reader`] holds the tags its seat may read, and
//!   every query filters by them in SQL, so a chunk the seat may not read is never loaded, ranked or counted.
//! - Nothing here calls a model or the network. A [`summarize::Summarizer`] and a [`crate::memembed::Embedder`] are
//!   given in; with neither, search is the full-text ranking alone.
pub mod adapters;
pub mod auto;
pub mod chunk;
pub mod ingest;
pub mod query;
pub mod store;
pub mod summarize;

pub use ingest::Report;
pub use query::{DocFull, Found, Hit};
pub use store::CorpusStore;

use std::path::{Path, PathBuf};

/// The corpus database file in the data folder, beside the store.
pub const CORPUS_DB: &str = "corpus.db";

pub fn db_path(data: &Path) -> PathBuf {
    data.join(CORPUS_DB)
}

/// The document fields a connector source's `map` may fill from each item the tool answers
/// (`{"map": {"title": "subject"}}` puts the item's `subject` in `title`): `id` is the external id,
/// `ts` milliseconds since 1970 or an RFC 3339 time. Any other key is refused, not half applied.
pub const MAP_FIELDS: &[&str] = &["id", "title", "author", "ts", "url", "acl", "text"];

/// One thing a source holds: a meeting, a channel's day, a file, a table's page.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Document {
    /// Stable id inside its source (a relative path, `slack:<channel>:<date>`): the same id replaces the old version.
    pub ext_id: String,
    pub title: String,
    /// Who wrote or spoke it, comma separated, as the source names them.
    pub author: String,
    /// Milliseconds since 1970 of the thing itself (the meeting, the day), 0 when unknown.
    pub ts: i64,
    /// Where the person can open it, or `""`.
    pub url: String,
    /// Who may read it: `""` for everyone in the space, else a tag the [`Reader`] must hold. Empty falls back to the
    /// source's own tag.
    pub acl: String,
    pub text: String,
}

/// One page of a pull.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Pull {
    pub docs: Vec<Document>,
    /// Where the next pull starts; stored with the source once the page is kept.
    pub cursor: String,
    /// True when another page waits.
    pub more: bool,
}

/// A source. `pull` is called with the stored cursor (`""` the first time) until a page says `more: false`.
pub trait Adapter {
    fn kind(&self) -> &'static str;
    fn pull(&self, cursor: &str) -> Result<Pull, String>;
}

/// The access tags a seat holds. A document is readable when its tag is empty or in `tags`.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Reader {
    pub tags: Vec<String>,
}

impl Reader {
    pub fn new<I: IntoIterator<Item = S>, S: Into<String>>(tags: I) -> Self {
        Reader {
            tags: tags.into_iter().map(Into::into).collect(),
        }
    }
    pub fn may_read(&self, acl: &str) -> bool {
        acl.is_empty() || self.tags.iter().any(|t| t == acl)
    }
}

/// Token estimate used for every budget here: four bytes a token, rounded up.
pub fn tokens(text: &str) -> usize {
    text.len().div_ceil(4)
}
