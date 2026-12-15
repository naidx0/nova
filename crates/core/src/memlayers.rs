//! Layered memory (docs/plans/PLAN-memory-and-bots.md): every entry has an owner (a person, an AI teammate or a bot) and
//! a layer (person, workspace, project, chat, bot), and a reader gets only what its seat may see.
//!
//! - A **person**'s own layer travels with them: it is read in every workspace they are a member of, and by nobody else.
//! - A **teammate** lives in one workspace (its home). Its entries carry that home and are read only by that teammate,
//!   sitting in that workspace; outside it the teammate sees none of its memory and cannot write any.
//! - A **bot** is homed in one workspace or is cross-workspace. It reads its own layer wherever it may run, and work memory
//!   (a person's, a workspace's, a project's or a chat's) only through a grant the person gives and can take back.
//! - Work layers (workspace, project, chat) written by people are shared with the readers of that place, in that workspace.
//!
//! Recall is deterministic and budgeted ([`Store::mem_recall`]): pinned first, then the entries the query ranks (porter
//! full text over topic, text and aliases, as the chat notes rank; within the tie band the newest leads), then the newest
//! few, as many as fit the token budget, each with the reason it was picked; stale and superseded entries and those that
//! did not fit are reported as skipped, never given. Text is redacted of secrets before it is stored.
use crate::store::{now, Store};
use rusqlite::{params, OptionalExtension, TransactionBehavior};
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};

/// Why a guest's write to a workspace's memory is refused.
pub(crate) const GUEST: &str = "A guest reads this workspace's memory and cannot change it.";

/// The live entry a write would repeat: same owner, layer, home and text (any case). Indexed by `mem_entries_same`.
pub(crate) const SAME_TEXT: &str = "SELECT id FROM mem_entries WHERE owner_kind=?1 AND owner_id=?2 AND layer=?3 AND layer_key=?4
                 AND home IS ?5 AND lower(text)=lower(?6) AND deleted_at IS NULL AND superseded_by IS NULL";

/// The tables, created with the rest of the schema on open (`IF NOT EXISTS`: an older database picks them up, an older
/// build ignores them).
pub(crate) const SCHEMA: &str = r#"
CREATE TABLE IF NOT EXISTS mem_entries(
  id INTEGER PRIMARY KEY, owner_kind TEXT NOT NULL, owner_id TEXT NOT NULL, layer TEXT NOT NULL, layer_key TEXT NOT NULL,
  home TEXT, text TEXT NOT NULL, kind TEXT NOT NULL DEFAULT '', source TEXT NOT NULL DEFAULT '',
  pinned INTEGER NOT NULL DEFAULT 0, uses INTEGER NOT NULL DEFAULT 0, version INTEGER NOT NULL DEFAULT 1,
  created_at INTEGER NOT NULL, updated_at INTEGER NOT NULL, valid_until INTEGER, deleted_at INTEGER, superseded_by INTEGER, reviewed INTEGER NOT NULL DEFAULT 1,
  topic TEXT NOT NULL DEFAULT '', aliases TEXT NOT NULL DEFAULT '', uid TEXT NOT NULL DEFAULT '', origin TEXT NOT NULL DEFAULT '',
  local_only INTEGER NOT NULL DEFAULT 0);
CREATE INDEX IF NOT EXISTS mem_entries_key ON mem_entries(layer_key, layer);
CREATE INDEX IF NOT EXISTS mem_entries_owner ON mem_entries(owner_kind, owner_id);
-- Every write asks for the same live text in its layer and for forgotten entries past retention; without these each
-- write scans the whole table, so a store of n entries takes n^2 to fill.
CREATE INDEX IF NOT EXISTS mem_entries_same ON mem_entries(owner_kind, owner_id, layer, layer_key, lower(text));
CREATE INDEX IF NOT EXISTS mem_entries_deleted ON mem_entries(deleted_at) WHERE deleted_at IS NOT NULL;
CREATE TABLE IF NOT EXISTS mem_history(
  id INTEGER PRIMARY KEY, entry_id INTEGER NOT NULL, version INTEGER NOT NULL, op TEXT NOT NULL, text TEXT NOT NULL,
  by TEXT NOT NULL, at INTEGER NOT NULL);
CREATE INDEX IF NOT EXISTS mem_history_entry ON mem_history(entry_id, id);
CREATE TABLE IF NOT EXISTS mem_grants(
  bot TEXT NOT NULL, layer TEXT NOT NULL, layer_key TEXT NOT NULL, granted_by TEXT NOT NULL, granted_at INTEGER NOT NULL,
  PRIMARY KEY(bot, layer, layer_key));
CREATE TABLE IF NOT EXISTS mem_homes(kind TEXT NOT NULL, id TEXT NOT NULL, home TEXT, PRIMARY KEY(kind, id));
CREATE TABLE IF NOT EXISTS mem_temporary(chat INTEGER PRIMARY KEY);
-- What each Pilot may do on each side ('' Personal, else a workspace id); no row is Auto (read and write).
CREATE TABLE IF NOT EXISTS mem_access(
  scope TEXT NOT NULL, pilot TEXT NOT NULL, can_read INTEGER NOT NULL, can_write INTEGER NOT NULL,
  PRIMARY KEY(scope, pilot));
CREATE TABLE IF NOT EXISTS mem_team_outbox(
  id INTEGER PRIMARY KEY, chat TEXT NOT NULL, topic TEXT NOT NULL DEFAULT '', text TEXT NOT NULL,
  queued_at INTEGER NOT NULL);
CREATE TABLE IF NOT EXISTS mem_recalls(
  thread_id INTEGER NOT NULL, turn_at INTEGER NOT NULL, n INTEGER NOT NULL, uid TEXT NOT NULL, why TEXT NOT NULL,
  PRIMARY KEY(thread_id, turn_at, n));
CREATE TABLE IF NOT EXISTS mem_ops(
  device TEXT NOT NULL, seq INTEGER NOT NULL, hlc INTEGER NOT NULL, uid TEXT NOT NULL, kind TEXT NOT NULL,
  parent TEXT NOT NULL, body TEXT NOT NULL, body_hash TEXT NOT NULL, prev_hash TEXT NOT NULL, hash TEXT NOT NULL,
  PRIMARY KEY(device, seq));
CREATE INDEX IF NOT EXISTS mem_ops_uid ON mem_ops(uid, hlc);
CREATE INDEX IF NOT EXISTS mem_ops_hlc ON mem_ops(hlc);
CREATE TABLE IF NOT EXISTS sync_uids(kind TEXT NOT NULL, local TEXT NOT NULL, uid TEXT NOT NULL, PRIMARY KEY(kind, local));
CREATE INDEX IF NOT EXISTS sync_uids_uid ON sync_uids(kind, uid);
CREATE TABLE IF NOT EXISTS mem_vec(uid TEXT NOT NULL, model TEXT NOT NULL, dim INTEGER NOT NULL, vec BLOB NOT NULL,
  PRIMARY KEY(uid, model));
-- Who asked memory what (requests.rs): bounded by age and count.
CREATE TABLE IF NOT EXISTS mem_requests(
  id INTEGER PRIMARY KEY, at INTEGER NOT NULL, asker_kind TEXT NOT NULL, asker TEXT NOT NULL, query TEXT NOT NULL,
  hits INTEGER NOT NULL, remote INTEGER NOT NULL DEFAULT 0, kind TEXT NOT NULL, via TEXT NOT NULL, note TEXT,
  thread INTEGER, notes TEXT);
CREATE INDEX IF NOT EXISTS mem_requests_at ON mem_requests(at);
"#;

/// The full-text index the recall ranks with (schema 39): the chat notes' tokenizer and columns (topic as the key), kept
/// by triggers. A use count changes on every recall, so only a change of topic, text or aliases touches the index.
const FTS: &str = r#"
CREATE VIRTUAL TABLE IF NOT EXISTS mem_fts USING fts5(topic, text, aliases, content='mem_entries', content_rowid='id', tokenize='porter unicode61');
CREATE TRIGGER IF NOT EXISTS mem_fts_ai AFTER INSERT ON mem_entries BEGIN
  INSERT INTO mem_fts(rowid,topic,text,aliases) VALUES(new.id,new.topic,new.text,new.aliases);
END;
CREATE TRIGGER IF NOT EXISTS mem_fts_ad AFTER DELETE ON mem_entries BEGIN
  INSERT INTO mem_fts(mem_fts,rowid,topic,text,aliases) VALUES('delete',old.id,old.topic,old.text,old.aliases);
END;
CREATE TRIGGER IF NOT EXISTS mem_fts_au AFTER UPDATE OF topic,text,aliases ON mem_entries BEGIN
  INSERT INTO mem_fts(mem_fts,rowid,topic,text,aliases) VALUES('delete',old.id,old.topic,old.text,old.aliases);
  INSERT INTO mem_fts(rowid,topic,text,aliases) VALUES(new.id,new.topic,new.text,new.aliases);
END;
INSERT INTO mem_fts(mem_fts) VALUES('rebuild');
CREATE TRIGGER IF NOT EXISTS mem_uid AFTER INSERT ON mem_entries WHEN new.uid='' BEGIN
  UPDATE mem_entries SET uid=lower(hex(randomblob(16))) WHERE id=new.id;
END;
UPDATE mem_entries SET uid=lower(hex(randomblob(16))) WHERE uid='';
CREATE INDEX IF NOT EXISTS mem_entries_uid ON mem_entries(uid);
"#;

/// A Pilot's own memory (`teammate_memory`) moves into its layers: a global entry to its own layer, a folder's or a
/// workspace's to that place with no home (read by that Pilot only, wherever it sits there), each with its uses,
/// times, the chat it was learned in as its origin, and a create row; then the old table is emptied, so a forgotten
/// note has no second copy.
const MOVE_MATES: &str = r#"
INSERT OR IGNORE INTO mem_homes(kind,id,home) SELECT DISTINCT 'teammate', teammate, NULL FROM teammate_memory;
INSERT INTO mem_entries(owner_kind,owner_id,layer,layer_key,home,text,kind,source,uses,created_at,updated_at,origin)
SELECT 'teammate', teammate,
  CASE WHEN scope='global' THEN 'bot' WHEN scope LIKE 'project:%' THEN 'project' ELSE 'workspace' END,
  CASE WHEN scope='global' THEN teammate WHEN scope LIKE 'workspace:%' THEN substr(scope, 11) ELSE scope END,
  NULL, text, 'note', 'teammate_memory', uses, created_at, updated_at,
  CASE WHEN source_chat IS NULL THEN '' ELSE json_object('kind','chat','ref',CAST(source_chat AS TEXT),
    'label',IFNULL('# ' || (SELECT title FROM threads WHERE id=source_chat),'')) END
FROM teammate_memory ORDER BY id;
INSERT INTO mem_history(entry_id,version,op,text,by,at)
  SELECT id, 1, 'create', text, 'teammate:' || owner_id, created_at FROM mem_entries
  WHERE source='teammate_memory' AND id NOT IN (SELECT entry_id FROM mem_history);
DELETE FROM teammate_memory;
"#;

/// Schema 39, inside the store's migration: the columns from S1 and S2 (for a database from before them), the index
/// rebuilt from every entry, a uid for every entry, and the Pilots' memory moved in.
pub(crate) fn upgrade(conn: &rusqlite::Connection) -> rusqlite::Result<()> {
    for (col, decl) in [
        ("topic", "TEXT NOT NULL DEFAULT ''"),
        ("aliases", "TEXT NOT NULL DEFAULT ''"),
        ("uid", "TEXT NOT NULL DEFAULT ''"),
        ("origin", "TEXT NOT NULL DEFAULT ''"),
        ("local_only", "INTEGER NOT NULL DEFAULT 0"),
    ] {
        if !conn
            .prepare(&format!(
                "SELECT 1 FROM pragma_table_info('mem_entries') WHERE name='{col}'"
            ))?
            .exists([])?
        {
            conn.execute_batch(&format!("ALTER TABLE mem_entries ADD COLUMN {col} {decl}"))?;
        }
    }
    conn.execute_batch(FTS)?;
    conn.execute_batch(MOVE_MATES)
}

/// The longest entry, in characters.
pub const MAX_TEXT: usize = 2000;
/// The most a bot's memory puts into one turn or one search, pinned notes included.
pub const BOT_NOTES_TOKENS: usize = 2000;
/// The most unreviewed notes (written by a run, not yet accepted by a person) a bot is given; the oldest are left out.
pub const UNREVIEWED_MAX: usize = 20;
/// The most tokens of unreviewed notes one recall gives, on top of nothing the trusted ones needed.
pub const UNREVIEWED_TOKENS: usize = 500;
/// Entries a recall gives only because they are new, when the words matched something else.
pub const RECENT_MAX: usize = 5;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Layer {
    Person,
    Workspace,
    Project,
    Chat,
    Bot,
}

impl Layer {
    pub fn as_str(self) -> &'static str {
        match self {
            Layer::Person => "person",
            Layer::Workspace => "workspace",
            Layer::Project => "project",
            Layer::Chat => "chat",
            Layer::Bot => "bot",
        }
    }
    pub fn parse(s: &str) -> Option<Layer> {
        [
            Layer::Person,
            Layer::Workspace,
            Layer::Project,
            Layer::Chat,
            Layer::Bot,
        ]
        .into_iter()
        .find(|l| l.as_str() == s)
    }
}

/// Who owns or reads a memory.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(tag = "kind", content = "id", rename_all = "lowercase")]
pub enum Who {
    Person(String),
    Teammate(String),
    Bot(String),
}

impl Who {
    pub fn kind(&self) -> &'static str {
        match self {
            Who::Person(_) => "person",
            Who::Teammate(_) | Who::Bot(_) => "teammate",
        }
    }
    pub fn id(&self) -> &str {
        match self {
            Who::Person(s) | Who::Teammate(s) | Who::Bot(s) => s,
        }
    }
    fn from_parts(kind: &str, id: String) -> Who {
        match kind {
            "teammate" => Who::Teammate(id),
            "bot" => Who::Bot(id),
            _ => Who::Person(id),
        }
    }
    fn label(&self) -> String {
        match self {
            Who::Bot(id) => format!("bot:{id}"),
            _ => format!("{}:{}", self.kind(), self.id()),
        }
    }
}

/// Where a reader or writer sits: a workspace, and inside it a project folder and a chat.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Place {
    #[serde(default)]
    pub workspace: Option<String>,
    #[serde(default)]
    pub project: Option<String>,
    #[serde(default)]
    pub chat: Option<i64>,
    /// The peer chat whose shared brain this thread belongs to (S10); set from the task's remote binding.
    #[serde(default)]
    pub team: Option<String>,
}

impl Place {
    pub fn workspace(ws: &str) -> Place {
        Place {
            workspace: Some(ws.into()),
            ..Place::default()
        }
    }
    pub fn chat(ws: &str, chat: i64) -> Place {
        Place {
            workspace: Some(ws.into()),
            chat: Some(chat),
            ..Place::default()
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MemEntry {
    pub id: i64,
    pub owner: Who,
    pub layer: Layer,
    pub key: String,
    /// The workspace the entry lives in; `None` for one that travels (a person's own layer, a cross-workspace bot's).
    pub home: Option<String>,
    pub text: String,
    pub kind: String,
    pub source: String,
    pub pinned: bool,
    pub uses: i64,
    pub version: i64,
    pub created_at: i64,
    pub updated_at: i64,
    /// After this time the entry is stale: kept and listed, never recalled.
    pub valid_until: Option<i64>,
    pub deleted_at: Option<i64>,
    pub superseded_by: Option<i64>,
    /// False for a note a run wrote until a person accepts it ([`Store::mem_review`]); recalled only as unverified.
    #[serde(default = "yes")]
    pub reviewed: bool,
    /// A short noun phrase the writer gives ("Pricing"); ranked like a chat note's key.
    #[serde(default)]
    pub topic: String,
    /// Other words to find the entry by ([`crate::recall::clean_aliases`]).
    #[serde(default)]
    pub aliases: String,
    /// 128 bits in hex, the same on every device (an id is this store's own).
    #[serde(default)]
    pub uid: String,
    #[serde(default)]
    pub origin: Origin,
    /// Kept on this device only: never sent to another (the sync op log skips it).
    #[serde(default)]
    pub local_only: bool,
}

/// Evidence travels with the existing SQLite origin JSON and its sync operations.
/// HEAD is provenance. Only the bytes decide freshness, including uncommitted edits.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CodeAnchor {
    pub repo: String,
    pub commit: String,
    pub path: String,
    pub content_hash: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub symbol: Option<String>,
}

impl CodeAnchor {
    fn hash(repo: &str, path: &str) -> Option<String> {
        use std::io::Read;
        use std::path::{Component, Path};
        const MAX: u64 = 2 * 1024 * 1024;
        let root = Path::new(repo);
        let relative = Path::new(path);
        if !root.is_absolute()
            || relative.components().any(
                |c| !matches!(c, Component::Normal(n) if !n.to_string_lossy().starts_with('.')),
            )
        {
            return None;
        }
        let root = root.canonicalize().ok()?;
        let file = root.join(relative).canonicalize().ok()?;
        if !file.starts_with(&root) || !file.is_file() {
            return None;
        }
        let mut bytes = Vec::new();
        std::fs::File::open(file)
            .ok()?
            .take(MAX + 1)
            .read_to_end(&mut bytes)
            .ok()?;
        (bytes.len() <= MAX as usize).then(|| crate::proof::sha256_hex(&bytes))
    }

    pub fn capture(repo: &str, path: &str, symbol: Option<String>) -> Option<Self> {
        let content_hash = Self::hash(repo, path)?;
        let commit = crate::worktree::git_with(
            std::path::Path::new(repo),
            &["rev-parse", "--verify", "HEAD"],
            std::time::Duration::from_secs(2),
            &[],
            256,
        )
        .ok()
        .filter(|o| o.success())
        .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_owned())
        .unwrap_or_default();
        Some(Self {
            repo: crate::store::project_key(repo),
            commit,
            path: path.into(),
            content_hash,
            symbol,
        })
    }
}

impl MemEntry {
    pub fn needs_recheck(&self) -> bool {
        let Some(a) = &self.origin.anchor else {
            return false;
        };
        let Some(repo) = self
            .key
            .strip_prefix("project:")
            .filter(|_| self.layer == Layer::Project)
        else {
            return true;
        };
        repo != a.repo || CodeAnchor::hash(repo, &a.path).as_ref() != Some(&a.content_hash)
    }
}

/// Where an entry came from, set by the harness (never by an agent's arguments): what a "From your brain" card names.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Origin {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub anchor: Option<CodeAnchor>,
    /// chat, channel, dm, thread, doc, session, import or manual; empty when unknown.
    #[serde(default)]
    pub kind: String,
    /// The message, chat, doc or session it came from.
    #[serde(default, rename = "ref")]
    pub reference: String,
    /// What the card shows: "# nova-pricing", "DM", "Pricing v2 doc".
    #[serde(default)]
    pub label: String,
}

impl Origin {
    pub(crate) fn of(json: &str) -> Origin {
        crate::json_from_str(json).unwrap_or_default()
    }
    pub(crate) fn json(&self) -> String {
        if *self == Origin::default() {
            String::new()
        } else {
            crate::json_to_string(self).unwrap_or_default()
        }
    }
}

fn yes() -> bool {
    true
}

/// Add `reviewed` to a database from before it: every note it holds was written or kept by a person, so it is trusted.
pub(crate) fn add_reviewed(conn: &rusqlite::Connection) -> rusqlite::Result<()> {
    let column = |name: &str| -> rusqlite::Result<bool> {
        conn.prepare("SELECT 1 FROM pragma_table_info('mem_entries') WHERE name=?1")?
            .exists([name])
    };
    // A device sync folds onto the tables note by note, by uid. The column is there from schema 39 on; a store from
    // before it is upgraded after this runs, and `upgrade` makes the index once it has added the column.
    if column("uid")? {
        conn.execute_batch("CREATE INDEX IF NOT EXISTS mem_entries_uid ON mem_entries(uid)")?;
    }
    let has = || column("reviewed");
    if has()? {
        return Ok(());
    }
    match conn
        .execute_batch("ALTER TABLE mem_entries ADD COLUMN reviewed INTEGER NOT NULL DEFAULT 1")
    {
        Err(_) if has()? => Ok(()),
        r => r,
    }
}

/// Optional parts of a write.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct MemOpts {
    pub kind: String,
    pub source: String,
    pub pinned: bool,
    pub valid_until: Option<i64>,
    pub topic: String,
    pub aliases: String,
    pub origin: Origin,
    pub local_only: bool,
    /// Words someone else wrote (an imported mail): kept unverified, as a run's note is, until the person accepts it.
    pub unreviewed: bool,
}

/// One recalled entry and why it was given.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Pick {
    pub entry: MemEntry,
    pub why: String,
}

/// One visible entry that was not given, and why.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Skip {
    pub id: i64,
    pub reason: String,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Recall {
    pub picked: Vec<Pick>,
    pub skipped: Vec<Skip>,
    /// The unpinned entries the query's words ranked in, best first, given or not.
    #[serde(default)]
    pub matched: Vec<i64>,
    /// The entries linked to the matched ones by a rare word (ticket 574, [`crate::recall::bridge_follow`]), in order.
    #[serde(default)]
    pub linked: Vec<i64>,
}

/// A visible entry without its text: every field sight, ranking, skip and budget decisions read, plus `len` —
/// the text's byte length, so the budget cost stays `len/4` exactly as [`crate::context::estimate_tokens`] has it.
/// The text itself loads once, only for entries a recall gives (ticket 1555).
struct Meta {
    e: MemEntry,
    len: usize,
}

/// What one seat may read: computed once per call, then applied to each candidate ([`Sight::sees`]).
#[derive(Debug, Default)]
struct Sight {
    person: Option<String>,
    teammate: Option<String>,
    bot: Option<String>,
    /// The workspace whose work layers the seat reads.
    home: Option<String>,
    /// The work places (layer and key) the seat sits in.
    places: Vec<(Layer, String)>,
    /// Places a bot was granted.
    grants: Vec<(Layer, String)>,
}

impl Sight {
    fn sees(&self, e: &MemEntry) -> bool {
        let granted = self
            .grants
            .iter()
            .any(|(l, k)| *l == e.layer && *k == e.key);
        // A note homed where the seat sits belongs to this place's layers; a home-less one (a project or chat
        // outside every workspace) belongs only to a seat at that same place.
        let here = e.home == self.home
            && self
                .places
                .iter()
                .any(|(l, k)| *l == e.layer && *k == e.key);
        match (&e.owner, e.layer) {
            (Who::Person(p), Layer::Person) => {
                self.person.as_deref() == Some(p.as_str()) || granted
            }
            (Who::Bot(b), Layer::Bot) => self.bot.as_deref() == Some(b.as_str()),
            (Who::Teammate(t), Layer::Bot) => self.bot.as_deref() == Some(t.as_str()),
            // A Pilot's own note about a place (no home): its alone, wherever it sits in that place.
            (Who::Teammate(t), _) if e.home.is_none() => {
                (self.bot.as_ref() == Some(t) || self.teammate.as_ref() == Some(t))
                    && self
                        .places
                        .iter()
                        .any(|(l, k)| *l == e.layer && *k == e.key)
            }
            // A peer chat's brain (home-less chat-layer notes a person wrote): visible wherever the chat is a
            // place. A home-bearing local chat note still wants the same home — chat ids repeat across workspaces.
            (Who::Person(_), Layer::Chat) => {
                (self.bot.is_none()
                    && (e.home.is_none() || e.home == self.home)
                    && self
                        .places
                        .iter()
                        .any(|(l, k)| *l == e.layer && *k == e.key))
                    || granted
            }
            (Who::Person(_), _) => (self.bot.is_none() && here) || granted,
            (Who::Teammate(t), _) => self.teammate.as_deref() == Some(t.as_str()) && here,
            _ => false,
        }
    }
    fn keys(&self) -> Vec<String> {
        let mut v: Vec<String> = self.person.iter().chain(self.bot.iter()).cloned().collect();
        v.extend(
            self.places
                .iter()
                .chain(self.grants.iter())
                .map(|(_, k)| k.clone()),
        );
        v.sort();
        v.dedup();
        v
    }
}

/// A query's vector on its way ([`Store::embed_early`]), with the embedder and vector cache it is for.
struct EarlyQuery {
    x: std::sync::Arc<dyn crate::memembed::Embedder>,
    cache: std::sync::Arc<crate::sync::Mutex<crate::memembed::Vectors>>,
    vec: std::thread::JoinHandle<Option<Vec<f32>>>,
}

fn db(e: rusqlite::Error) -> String {
    e.to_string()
}

/// The layers a `memory_read`/`memory_write` scope names: `personal` the person's own, `agent` the
/// place's work layers, `workspace`/`team` the shared brain, `bot` its own; `None` asks for them
/// all. An unknown scope names no layer.
pub fn scope_layers(scope: Option<&str>) -> Vec<Layer> {
    match scope {
        Some("personal") => vec![Layer::Person],
        Some("agent") => vec![Layer::Project, Layer::Chat],
        Some("workspace") | Some("team") => vec![Layer::Workspace],
        Some("bot") => vec![Layer::Bot],
        Some(_) => vec![],
        None => vec![Layer::Person, Layer::Project, Layer::Chat, Layer::Workspace],
    }
}

/// The text as stored: one line of single spaces, secrets replaced, or why it cannot be kept.
pub fn clean(text: &str) -> Result<String, String> {
    let t = text.split_whitespace().collect::<Vec<_>>().join(" ");
    if t.is_empty() {
        return Err("Say what to remember.".into());
    }
    if t.chars().count() > MAX_TEXT {
        return Err(format!("Keep a memory to {MAX_TEXT} characters."));
    }
    Ok(crate::proof::redact(&t))
}

/// The words of a query that can match: three letters or more, not stop words, lower case, each once.
pub fn query_words(query: &str) -> Vec<String> {
    let mut v: Vec<String> = query
        .split(|c: char| !c.is_alphanumeric())
        .map(str::to_lowercase)
        .filter(|w| w.chars().count() >= 3 && !crate::recall::is_stop_word(w))
        .collect();
    v.sort();
    v.dedup();
    v
}

pub(crate) const COLS: &str = "id, owner_kind, owner_id, layer, layer_key, home, text, kind, source, pinned, uses, version, created_at, updated_at, valid_until, deleted_at, superseded_by, reviewed, topic, aliases, uid, origin, local_only";

pub(crate) fn row(r: &rusqlite::Row<'_>) -> rusqlite::Result<MemEntry> {
    let kind: String = r.get(1)?;
    let layer: String = r.get(3)?;
    Ok(MemEntry {
        id: r.get(0)?,
        owner: Who::from_parts(&kind, r.get(2)?),
        layer: Layer::parse(&layer).unwrap_or(Layer::Chat),
        key: r.get(4)?,
        home: r.get(5)?,
        text: r.get(6)?,
        kind: r.get(7)?,
        source: r.get(8)?,
        pinned: r.get::<_, i64>(9)? != 0,
        uses: r.get(10)?,
        version: r.get(11)?,
        created_at: r.get(12)?,
        updated_at: r.get(13)?,
        valid_until: r.get(14)?,
        deleted_at: r.get(15)?,
        superseded_by: r.get(16)?,
        reviewed: r.get::<_, i64>(17)? != 0,
        topic: r.get(18)?,
        aliases: r.get(19)?,
        uid: r.get(20)?,
        origin: Origin::of(&r.get::<_, String>(21)?),
        local_only: r.get::<_, i64>(22)? != 0,
    })
}

/// A topic and aliases as stored: the topic one line of at most 80 characters, the aliases as the chat notes keep them,
/// both redacted like the text.
fn clean_words(o: &MemOpts) -> (String, String) {
    let t: String = o.topic.split_whitespace().collect::<Vec<_>>().join(" ");
    (
        crate::proof::redact(&t.chars().take(80).collect::<String>()),
        crate::proof::redact(&crate::recall::clean_aliases(&o.aliases)),
    )
}

impl Store {
    /// Record where a teammate or a bot lives: a teammate needs one workspace; a bot one workspace or `None`
    /// (cross-workspace). A person has no home: they are in every workspace they are a member of.
    pub fn mem_set_home(&self, who: &Who, home: Option<&str>) -> Result<(), String> {
        match (who, home) {
            (Who::Person(_), _) => return Err("A person is not homed in one workspace.".into()),
            (Who::Teammate(_), None) => return Err("A teammate lives in one workspace.".into()),
            _ => {}
        }
        let sql = if matches!(who, Who::Bot(_)) {
            "INSERT INTO mem_homes(kind,id,home) VALUES(?1,?2,?3)
             ON CONFLICT(kind,id) DO UPDATE SET home=excluded.home
             WHERE NOT EXISTS(SELECT 1 FROM teammates WHERE id=excluded.id)"
        } else {
            "INSERT INTO mem_homes(kind,id,home) VALUES(?1,?2,?3) ON CONFLICT(kind,id) DO UPDATE SET home=excluded.home"
        };
        self.conn
            .execute(sql, params![who.kind(), who.id(), home])
            .map_err(db)?;
        Ok(())
    }

    /// A registered Pilot without a local assignment has personal memory but no workspace membership.
    /// An unregistered identity still needs an explicit home record.
    pub fn mem_home(&self, who: &Who) -> Result<Option<String>, String> {
        let row: Option<Option<String>> = self
            .conn
            .query_row(
                "SELECT home FROM mem_homes WHERE kind=?1 AND id=?2",
                params![who.kind(), who.id()],
                |r| r.get(0),
            )
            .optional()
            .map_err(db)?;
        if let Some(home) = row {
            return Ok(home);
        }
        if let Who::Teammate(id) = who {
            if self
                .conn
                .prepare_cached("SELECT 1 FROM teammates WHERE id=?1")
                .and_then(|mut s| s.exists([id]))
                .map_err(db)?
            {
                return Ok(None);
            }
        }
        Err(format!("{} {} has no home recorded.", who.kind(), who.id()))
    }

    /// Whether person `p` may add to and change workspace `ws`'s shared memory: a member who may run Pilots there, not a
    /// guest (a guest's Pilots read it).
    fn may_add(&self, ws: &str, p: &str) -> bool {
        self.role_in(Some(&crate::workspaces::member_key(ws)), p)
            .may_run()
    }

    fn is_member(&self, ws: &str, person: &str) -> Result<bool, String> {
        Ok(self
            .member(&crate::workspaces::member_key(ws), person)
            .map_err(|e| format!("{e:?}"))?
            .is_some())
    }

    /// The workspace a seat's work layers are in, after checking the seat may sit there.
    fn seat_workspace(&self, who: &Who, place: &Place) -> Result<Option<String>, String> {
        let Some(ws) = place.workspace.clone() else {
            return Ok(None);
        };
        match who {
            Who::Person(p) => {
                // The person on this computer ("me") owns the store's workspaces, as `role_in` rules; a named
                // person must be a member.
                if p != "me" && !self.is_member(&ws, p)? {
                    return Err(format!("{p} is not a member of workspace {ws}."));
                }
            }
            Who::Teammate(t) => {
                let home = self.mem_home(who)?;
                if home.as_deref() != Some(ws.as_str()) {
                    return Err(format!(
                        "Teammate {t} lives in workspace {}, not {ws}.",
                        home.unwrap_or_default()
                    ));
                }
            }
            Who::Bot(b) => {
                if let Some(h) = self.mem_home(who)? {
                    if h != ws {
                        return Err(format!("Bot {b} runs only in workspace {h}, not {ws}."));
                    }
                }
            }
        }
        Ok(Some(ws))
    }
    /// The granted places of one reader (a bot's or a teammate's id).
    fn grants_of(&self, id: &str) -> Result<Vec<(Layer, String)>, String> {
        let mut st = self
            .conn
            .prepare_cached("SELECT layer, layer_key FROM mem_grants WHERE bot=?1")
            .map_err(db)?;
        let granted: Vec<(Layer, String)> = st
            .query_map([id], |r| {
                Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?))
            })
            .map_err(db)?
            .filter_map(|r| r.ok())
            .filter_map(|(l, k)| Layer::parse(&l).map(|l| (l, k)))
            .collect();
        Ok(granted)
    }

    /// The work places a place names, in the order workspace, project, chat.
    fn places_of(ws: &str, place: &Place) -> Vec<(Layer, String)> {
        let mut v = vec![(Layer::Workspace, ws.to_string())];
        if let Some(p) = crate::matememory::project_scope(place.project.as_deref()) {
            v.push((Layer::Project, p));
        }
        if let Some(c) = place.chat {
            v.push((Layer::Chat, c.to_string()));
        }
        v
    }

    fn sight(&self, who: &Who, place: &Place) -> Result<Sight, String> {
        let ws = self.seat_workspace(who, place)?;
        let mut s = Sight::default();
        match who {
            Who::Person(p) => s.person = Some(p.clone()),
            Who::Teammate(t) => {
                // A teammate reads only inside its home, which seat_workspace checked; with no place it reads nothing.
                self.mem_home(who)?;
                s.grants = self.grants_of(t)?;
                s.teammate = Some(t.clone());
            }
            Who::Bot(b) => {
                self.mem_home(who)?;
                s.bot = Some(b.clone());
                s.grants = self.grants_of(b)?;
            }
        }
        if let Some(ws) = ws {
            s.places = Self::places_of(&ws, place);
            s.home = Some(ws);
        } else {
            // No workspace here: the place's own project and chat still hold home-less notes.
            if let Some(k) = crate::matememory::project_scope(place.project.as_deref()) {
                s.places.push((Layer::Project, k));
            }
            if let Some(c) = place.chat {
                s.places.push((Layer::Chat, c.to_string()));
            }
        }
        // A peer chat's shared brain sits at its own chat-layer place whatever workspace the seat is in.
        if let Some(t) = &place.team {
            s.places.push((Layer::Chat, t.clone()));
        }
        // A Pilot in a folder also sits in that folder and in every workspace linking it, for its own notes there.
        if let (Who::Bot(_), Some(f)) = (who, place.project.as_deref()) {
            let mut more: Vec<(Layer, String)> = crate::matememory::project_scope(Some(f))
                .map(|k| (Layer::Project, k))
                .into_iter()
                .collect();
            more.extend(
                self.workspaces_of_project(f)
                    .unwrap_or_default()
                    .into_iter()
                    .map(|w| (Layer::Workspace, w)),
            );
            for p in more {
                if !s.places.contains(&p) {
                    s.places.push(p);
                }
            }
        }
        Ok(s)
    }

    /// The layer key and home a write by `who` at `place` into `layer` gets, or why it may not write there.
    pub(crate) fn target(
        &self,
        who: &Who,
        place: &Place,
        layer: Layer,
    ) -> Result<(String, Option<String>), String> {
        let ws = self.seat_workspace(who, place)?;
        match (layer, who) {
            (Layer::Person, Who::Person(p)) => Ok((p.clone(), None)),
            (Layer::Person, _) => Err("Only a person keeps a person memory.".into()),
            (Layer::Bot, Who::Bot(b)) => Ok((b.clone(), self.mem_home(who)?)),
            (Layer::Bot, _) => Err("Only a bot keeps a bot memory.".into()),
            (_, Who::Bot(_)) => Err("A bot keeps only its own memory.".into()),
            (_, Who::Person(p)) if ws.as_deref().is_some_and(|w| !self.may_add(w, p)) => {
                Err(GUEST.into())
            }
            (layer, _) => {
                let key = match &ws {
                    Some(w) => Self::places_of(w, place)
                        .into_iter()
                        .find(|(l, _)| *l == layer)
                        .map(|(_, k)| k),
                    // A work layer outside every workspace keeps a home-less note at this place only.
                    None => match layer {
                        Layer::Project => {
                            crate::matememory::project_scope(place.project.as_deref())
                        }
                        Layer::Chat => place.chat.map(|c| c.to_string()),
                        _ => None,
                    },
                }
                .ok_or_else(|| format!("This place has no {}.", layer.as_str()))?;
                Ok((key, ws))
            }
        }
    }

    /// Keep `text` for `who` in `layer` at `place`. The same text again by the same owner in the same place is the same
    /// entry (made newer), not a second one; new text on a topic the owner already has a note on there replaces that
    /// note (update on write, MEMORY-SYNC S3: kept in history, never given again). The entry, the replaced one and their
    /// history rows are written in one transaction. Nothing is kept in a temporary chat.
    pub fn mem_remember(
        &self,
        who: &Who,
        place: &Place,
        layer: Layer,
        text: &str,
        opts: &MemOpts,
    ) -> Result<MemEntry, String> {
        if let Some(c) = place
            .chat
            .filter(|c| self.mem_is_temporary(*c).unwrap_or(true))
        {
            return Err(format!("Chat {c} is temporary: nothing is remembered."));
        }
        let (key, home) = self.target(who, place, layer)?;
        if let Some(a) = &opts.origin.anchor {
            if layer != Layer::Project || key.strip_prefix("project:") != Some(a.repo.as_str()) {
                return Err("Code evidence must belong to this project.".into());
            }
        }
        let text = clean(text)?;
        let (topic, aliases) = clean_words(opts);
        self.mem_room(text.len())?;
        let at = now();
        // A bot's note from a run is untrusted until a person accepts it; the source is set by the harness, never the agent.
        let reviewed =
            !(matches!(who, Who::Bot(_)) && opts.source.starts_with("run:")) && !opts.unreviewed;
        let tx = rusqlite::Transaction::new_unchecked(&self.conn, TransactionBehavior::Immediate)
            .map_err(db)?;
        let same: Option<i64> = tx
            .query_row(
                SAME_TEXT,
                params![who.kind(), who.id(), layer.as_str(), key, home, text],
                |r| r.get(0),
            )
            .optional()
            .map_err(db)?;
        let id = match same {
            Some(id) => {
                tx.execute(
                    "UPDATE mem_entries SET updated_at=?2, pinned=max(pinned, ?3),
                     topic=CASE WHEN ?4='' THEN topic ELSE ?4 END, aliases=CASE WHEN ?5='' THEN aliases ELSE ?5 END, origin=COALESCE(?6,origin) WHERE id=?1",
                    params![id, at, opts.pinned as i64, topic, aliases, opts.origin.anchor.as_ref().map(|_|opts.origin.json())],
                )
                .map_err(db)?;
                oplog::log(&tx, id, "touch", &who.label(), at).map_err(db)?;
                id
            }
            None => {
                tx.execute(
                    "INSERT INTO mem_entries(owner_kind,owner_id,layer,layer_key,home,text,kind,source,pinned,created_at,updated_at,valid_until,reviewed,topic,aliases,origin,local_only)
                     VALUES(?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?10,?11,?12,?13,?14,?15,?16)",
                    params![who.kind(), who.id(), layer.as_str(), key, home, text, opts.kind, opts.source,
                        opts.pinned as i64, at, opts.valid_until, reviewed as i64, topic, aliases, opts.origin.json(),
                        opts.local_only as i64],
                )
                .map_err(db)?;
                let id = tx.last_insert_rowid();
                oplog::log(&tx, id, "create", &who.label(), at).map_err(db)?;
                let old: Vec<i64> = tx
                    .prepare(
                        "SELECT id FROM mem_entries WHERE owner_kind=?1 AND owner_id=?2 AND layer=?3 AND layer_key=?4
                         AND home IS ?5 AND ?6!='' AND lower(topic)=lower(?6) AND id!=?7 AND deleted_at IS NULL
                         AND superseded_by IS NULL AND (?8=1 OR reviewed=0)",
                    )
                    .and_then(|mut st| {
                        st.query_map(params![who.kind(), who.id(), layer.as_str(), key, home, topic, id, reviewed as i64], |r| r.get(0))?
                            .collect()
                    })
                    .map_err(db)?;
                for o in old {
                    tx.execute(
                        "UPDATE mem_entries SET superseded_by=?2 WHERE id=?1",
                        params![o, id],
                    )
                    .map_err(db)?;
                    oplog::log(&tx, o, "supersede", &who.label(), at).map_err(db)?;
                }
                id
            }
        };
        tx.commit().map_err(db)?;
        let e = self
            .mem_entry(id)?
            .ok_or_else(|| "The memory was not kept.".to_string())?;
        if let Some(x) = self.embedder() {
            crate::memembed::embed_entry(&self.conn, x.as_ref(), &e);
        }
        Ok(e)
    }

    /// Keep an agent's memory write (`memory_write`, a streamed memory event) for the seat `thread_id`
    /// resolves to, at the layer the scope names: `personal` the person's own, `bot` its own, `workspace`
    /// or `team` the shared brain, and anything else this run's project, its chat, or — neither — the
    /// person's. `key` leads the text and is the topic, so a same-key write supersedes. The run is the
    /// source and the chat the origin; the seat itself rules what it may write (a bot keeps only its own).
    pub fn mem_remember_scoped(
        &self,
        thread_id: i64,
        scope: &str,
        key: &str,
        body: &str,
        aliases: Option<&str>,
        run_id: &str,
    ) -> Result<MemEntry, String> {
        let (who, place) = self.mem_brain_seat(thread_id);
        let layer = match scope {
            "personal" => Layer::Person,
            "bot" => Layer::Bot,
            "workspace" | "team" => Layer::Workspace,
            _ if place.project.is_some() => Layer::Project,
            _ if place.chat.is_some() => Layer::Chat,
            _ => Layer::Person,
        };
        self.mem_may_write_in(thread_id, layer, &place)?;
        let title = self.thread(thread_id).ok().flatten().map(|t| t.title);
        let opts = MemOpts {
            kind: "note".into(),
            source: format!("run:{run_id}"),
            topic: key.trim().to_string(),
            aliases: aliases.unwrap_or_default().to_string(),
            origin: Origin {
                anchor: None,
                kind: "chat".into(),
                reference: thread_id.to_string(),
                label: title.map(|t| format!("# {t}")).unwrap_or_default(),
            },
            ..Default::default()
        };
        let before = self.mem_last_id();
        let e = self.mem_remember(&who, &place, layer, body, &opts)?;
        self.mem_log_write(thread_id, &e, before);
        Ok(e)
    }

    /// One entry by id, deleted or not.
    pub fn mem_entry(&self, id: i64) -> Result<Option<MemEntry>, String> {
        self.conn
            .query_row(
                &format!("SELECT {COLS} FROM mem_entries WHERE id=?1"),
                [id],
                row,
            )
            .optional()
            .map_err(db)
    }

    /// One entry by uid, deleted or not.
    pub fn mem_by_uid(&self, uid: &str) -> Result<Option<MemEntry>, String> {
        self.conn
            .query_row(
                &format!("SELECT {COLS} FROM mem_entries WHERE uid=?1"),
                [uid],
                row,
            )
            .optional()
            .map_err(db)
    }

    /// Make chat `chat` temporary (it neither reads nor writes notes) or ordinary again.
    pub fn mem_set_temporary(&self, chat: i64, on: bool) -> Result<(), String> {
        let sql = if on {
            "INSERT OR IGNORE INTO mem_temporary(chat) VALUES(?1)"
        } else {
            "DELETE FROM mem_temporary WHERE chat=?1"
        };
        self.conn.execute(sql, [chat]).map(|_| ()).map_err(db)
    }

    pub fn mem_is_temporary(&self, chat: i64) -> Result<bool, String> {
        self.conn
            .prepare_cached("SELECT 1 FROM mem_temporary WHERE chat=?1")
            .and_then(|mut st| st.exists([chat]))
            .map_err(db)
    }

    /// The place an entry was written at, so a person can change it from where it lives.
    pub fn mem_place_of(&self, e: &MemEntry) -> Place {
        Place {
            workspace: e.home.clone(),
            project: (e.layer == Layer::Project)
                .then(|| e.key.strip_prefix("project:").map(str::to_string))
                .flatten(),
            chat: (e.layer == Layer::Chat)
                .then(|| e.key.parse().ok())
                .flatten(),
            // A non-numeric chat key is a peer chat's brain (S10), not a local chat row.
            team: (e.layer == Layer::Chat && e.key.parse::<i64>().is_err()).then(|| e.key.clone()),
        }
    }

    /// An entry as the Memory page and a card draw it.
    pub fn mem_note(&self, e: MemEntry) -> Note {
        let workspace = self.mem_side(e.layer, e.home.as_deref());
        let added_by = self
            .conn
            .query_row(
                "SELECT by FROM mem_history WHERE entry_id=?1 AND op='create' ORDER BY id LIMIT 1",
                [e.id],
                |r| r.get::<_, String>(0),
            )
            .ok()
            .and_then(|by| {
                let (kind, id) = by.split_once(':')?;
                Some(Who::from_parts(kind, id.to_string()))
            })
            .unwrap_or_else(|| e.owner.clone());
        let (from_turn, from_pilot) = match crate::memfacts::provenance(&e.source) {
            Some((Some(crate::memfacts::FactLine::Id(id)), p)) => {
                (self.mem_source_written_here(&e).then_some(id), p)
            }
            Some((Some(crate::memfacts::FactLine::Uid(uid)), p)) => {
                (self.message_with_uid(&uid).ok().flatten(), p)
            }
            Some((None, p)) => (None, p),
            None => (None, None),
        };
        Note {
            stale: e.needs_recheck(),
            source_label: source_label(&e.origin),
            pilot: match &e.owner {
                Who::Person(_) => None,
                Who::Teammate(t) | Who::Bot(t) => Some(t.clone()),
            },
            scope: if workspace.is_some() {
                "workspace"
            } else {
                "personal"
            },
            workspace,
            added_by,
            found: None,
            found_in: None,
            from_turn,
            from_pilot,
            entry: e,
        }
    }

    /// Every entry an owner keeps, deleted ones included, newest first (the People and Bots pages list these).
    pub fn mem_owned(&self, owner: &Who) -> Result<Vec<MemEntry>, String> {
        let mut st = self
            .conn
            .prepare(&format!(
                "SELECT {COLS} FROM mem_entries WHERE owner_kind=?1 AND owner_id=?2 ORDER BY updated_at DESC, id DESC"
            ))
            .map_err(db)?;
        let rows = st
            .query_map(params![owner.kind(), owner.id()], row)
            .map_err(db)?;
        rows.collect::<rusqlite::Result<_>>().map_err(db)
    }

    /// Let bot `bot` read the memory of one place `by` sits in: their own person layer, or a workspace, project or chat
    /// of a workspace they are a member of. Taken back with [`Store::mem_revoke`].
    pub fn mem_grant(
        &self,
        by: &str,
        bot: &str,
        place: &Place,
        layer: Layer,
    ) -> Result<(), String> {
        let (key, _) = self.target(&Who::Person(by.into()), place, layer)?;
        if layer == Layer::Bot {
            return Err("A bot's own memory is not granted.".into());
        }
        self.conn
            .execute(
                "INSERT OR REPLACE INTO mem_grants(bot,layer,layer_key,granted_by,granted_at) VALUES(?1,?2,?3,?4,?5)",
                params![bot, layer.as_str(), key, by, now()],
            )
            .map_err(db)?;
        Ok(())
    }
    /// Take back the grant `by` gave `bot` for `layer` at `place`; `false` when there was none. Like
    /// [`Store::mem_revoke_granted`], a person takes back only grants they gave.
    pub fn mem_revoke(
        &self,
        by: &str,
        bot: &str,
        place: &Place,
        layer: Layer,
    ) -> Result<bool, String> {
        let (key, _) = self.target(&Who::Person(by.into()), place, layer)?;
        Ok(self
            .conn
            .execute(
                "DELETE FROM mem_grants WHERE bot=?1 AND layer=?2 AND layer_key=?3 AND granted_by=?4",
                params![bot, layer.as_str(), key, by],
            )
            .map_err(db)?
            > 0)
    }
    /// Take back one grant `by` gave, named by the row a page lists: bot, layer and its key. A person
    /// takes back only grants they gave.
    pub fn mem_revoke_granted(
        &self,
        by: &str,
        bot: &str,
        layer: Layer,
        layer_key: &str,
    ) -> Result<bool, String> {
        Ok(self
            .conn
            .execute(
                "DELETE FROM mem_grants WHERE bot=?1 AND layer=?2 AND layer_key=?3 AND granted_by=?4",
                params![bot, layer.as_str(), layer_key, by],
            )
            .map_err(db)?
            > 0)
    }

    /// Every grant person `by` gave, so a page can show and take each back.
    pub fn mem_grants(&self, by: &str) -> Result<Vec<MemGrant>, String> {
        let mut st = self
            .conn
            .prepare("SELECT bot,layer,layer_key,granted_by,granted_at FROM mem_grants WHERE granted_by=?1 ORDER BY bot,layer,layer_key")
            .map_err(db)?;
        let rows = st
            .query_map([by], |r| {
                Ok(MemGrant {
                    bot: r.get(0)?,
                    layer: r.get(1)?,
                    layer_key: r.get(2)?,
                    granted_by: r.get(3)?,
                    granted_at: r.get(4)?,
                })
            })
            .map_err(db)?;
        rows.collect::<rusqlite::Result<_>>().map_err(db)
    }

    fn keyed(sight: &Sight) -> Option<(Vec<String>, String)> {
        let keys = sight.keys();
        if keys.is_empty() {
            return None;
        }
        let marks = (1..=keys.len())
            .map(|i| format!("?{i}"))
            .collect::<Vec<_>>()
            .join(",");
        Some((keys, marks))
    }

    /// One pass over the seat's rows (ticket 1555): the live entries it may read without their text — sight,
    /// ranking, skip and budget decisions never read it, and the text loads only for the entries given — and the
    /// superseded or expired ones as skips, oldest id first. `len` is the text's byte length, so the budget cost
    /// stays `len/4` — exactly [`crate::context::estimate_tokens`].
    fn mem_scan(&self, sight: &Sight, at: i64) -> Result<(Vec<Meta>, Vec<Skip>), String> {
        let Some((keys, marks)) = Self::keyed(sight) else {
            return Ok((vec![], vec![]));
        };
        let cols = COLS.replace(" text,", " '' AS text,");
        let mut st = self
            .conn
            .prepare(&format!(
                "SELECT {cols}, length(CAST(text AS BLOB)) FROM mem_entries WHERE deleted_at IS NULL \
                 AND layer_key IN ({marks}) ORDER BY id"
            ))
            .map_err(db)?;
        let args: Vec<rusqlite::types::Value> = keys.into_iter().map(Into::into).collect();
        let mut live = vec![];
        let mut hidden = vec![];
        for m in st
            .query_map(rusqlite::params_from_iter(args), |r| {
                Ok(Meta {
                    e: row(r)?,
                    len: r.get::<_, i64>(23)? as usize,
                })
            })
            .map_err(db)?
        {
            let m = m.map_err(db)?;
            if !sight.sees(&m.e) {
                continue;
            }
            if m.e.superseded_by.is_some() || m.e.valid_until.is_some_and(|v| v <= at) {
                hidden.push(Skip {
                    reason: if m.e.superseded_by.is_some() {
                        "superseded"
                    } else {
                        "stale"
                    }
                    .into(),
                    id: m.e.id,
                });
            } else {
                if m.e.needs_recheck() {
                    hidden.push(Skip {
                        id: m.e.id,
                        reason: "needs_recheck".into(),
                    });
                    continue;
                }
                live.push(m);
            }
        }
        Ok((live, hidden))
    }

    /// The ids of `live` the full-text `terms` rank in, best first, as the chat notes rank ([`crate::recall`]): bm25 over
    /// topic, text and aliases (5, 1, 2), a match under [`crate::recall::MATCH_FLOOR`] of the best left out, and within
    /// [`crate::recall::TIE_BAND`] of the best the person's entries, then other trusted ones, then unreviewed, each
    /// newest first. Below the band bm25 order stays. A superseded entry the terms match ranks the live entry that
    /// replaced it (the newest correction wins), never itself.
    fn mem_ranked(&self, terms: &str, live: &[&MemEntry]) -> Result<Vec<i64>, String> {
        let by_id: HashMap<i64, &MemEntry> = live.iter().map(|e| (e.id, *e)).collect();
        let mut st = self
            .conn
            .prepare_cached("SELECT mem_fts.rowid, bm25(mem_fts,5.0,1.0,2.0) AS score, e.superseded_by FROM mem_fts
                 JOIN mem_entries e ON e.id=mem_fts.rowid WHERE mem_fts MATCH ?1 AND e.deleted_at IS NULL ORDER BY score, e.id")
            .map_err(db)?;
        let found: Vec<(i64, f64, Option<i64>)> = st
            .query_map([terms], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))
            .map_err(db)?
            .collect::<rusqlite::Result<_>>()
            .map_err(db)?;
        let mut rows: Vec<(&MemEntry, f64)> = vec![];
        let mut seen = std::collections::HashSet::new();
        for (mut id, score, mut next) in found {
            // A chain of corrections is short; the bound only guards a cycle an import could make.
            for _ in 0..16 {
                let Some(n) = next else { break };
                id = n;
                next = self
                    .conn
                    .query_row(
                        "SELECT superseded_by FROM mem_entries WHERE id=?1",
                        [n],
                        |r| r.get(0),
                    )
                    .optional()
                    .map_err(db)?
                    .flatten();
            }
            if let Some(e) = by_id.get(&id).filter(|_| seen.insert(id)) {
                rows.push((e, score));
            }
        }
        // bm25 is negative, the best first.
        let best = rows.first().map_or(0.0, |r| r.1);
        rows.retain(|(_, s)| *s <= best * crate::recall::MATCH_FLOOR);
        let band = rows
            .iter()
            .take_while(|(_, s)| *s <= best * crate::recall::TIE_BAND)
            .count();
        let tier = |e: &MemEntry| match (&e.owner, e.reviewed) {
            (Who::Person(_), _) => 0,
            (_, true) => 1,
            _ => 2,
        };
        rows[..band].sort_by_key(|(e, _)| (tier(e), std::cmp::Reverse((e.updated_at, e.id))));
        Ok(rows.into_iter().map(|(e, _)| e.id).collect())
    }

    /// The entries of `live` whose stored vector is within [`crate::memembed::COSINE_FLOOR`] of the query's vector,
    /// best first. Empty with no embedder set or when it gives no vector: the recall is then exactly the lexical one.
    /// Only `live` can rank: the seat never hears of an entry it may not read, by vector any more than by word.
    /// Starts embedding `query` on its own thread, so the model's round trip (10 to 17 ms to a local Ollama) runs while
    /// the caller scans and ranks by words; [`Store::mem_semantic`] waits for it. `None` with no embedder set.
    fn embed_early(&self, query: &str) -> Option<EarlyQuery> {
        let (x, cache) = self.embedder_and_vectors()?;
        let (model, q) = (x.clone(), query.to_string());
        let vec = std::thread::spawn(move || model.embed(&[q]).and_then(|v| v.into_iter().next()));
        Some(EarlyQuery { x, cache, vec })
    }

    fn mem_semantic(
        &self,
        early: Option<EarlyQuery>,
        live: &[&MemEntry],
    ) -> Result<Vec<i64>, String> {
        let Some(EarlyQuery { x, cache, vec }) = early else {
            return Ok(vec![]);
        };
        let Some(q) = vec.join().ok().flatten() else {
            return Ok(vec![]);
        };
        if live.is_empty() {
            return Ok(vec![]);
        }
        let by_uid: HashMap<&str, i64> = live.iter().map(|e| (e.uid.as_str(), e.id)).collect();
        let uids: HashSet<&str> = by_uid.keys().copied().collect();
        let mut found: Vec<(i64, f32)> = vec![];
        let floor = x.floor();
        crate::memembed::with_vectors(&self.conn, &cache, x.model(), &uids, |uid, v| {
            if v.len() != q.len() {
                return;
            }
            let c = crate::memembed::cosine(&q, v);
            if c >= floor {
                if let Some(&id) = by_uid.get(uid) {
                    found.push((id, c));
                }
            }
        })?;
        crate::sort::by(&mut found, &|a, b| b.1.total_cmp(&a.1).then(a.0.cmp(&b.0)));
        Ok(found.into_iter().map(|(id, _)| id).collect())
    }

    /// The entries of `live` [`crate::recall::bridge_follow`] links to `seeds` (the ranked ids, best first), each with
    /// its words. Only `live` (what the seat sees) can be a candidate, as in [`Store::mem_ranked`].
    fn mem_linked(
        &self,
        query: &str,
        seeds: &[i64],
        live: &[&MemEntry],
    ) -> Result<Vec<(i64, Vec<String>)>, String> {
        let by_id: HashMap<i64, ()> = live.iter().map(|e| (e.id, ())).collect();
        // Only the first BRIDGE_SEEDS ranked entries seed the second query; load just their texts.
        let seed_ids: Vec<i64> = seeds
            .iter()
            .copied()
            .take(crate::recall::BRIDGE_SEEDS)
            .collect();
        let seed_text: HashMap<i64, String> = if seed_ids.is_empty() {
            HashMap::new()
        } else {
            let list = seed_ids
                .iter()
                .map(i64::to_string)
                .collect::<Vec<_>>()
                .join(",");
            let mut st = self
                .conn
                .prepare(&format!(
                    "SELECT id, text FROM mem_entries WHERE id IN ({list})"
                ))
                .map_err(db)?;
            let mut m = HashMap::new();
            for r in st
                .query_map([], |r| Ok((r.get::<_, i64>(0)?, r.get::<_, String>(1)?)))
                .map_err(db)?
            {
                let (id, t) = r.map_err(db)?;
                m.insert(id, t);
            }
            m
        };
        let texts: Vec<(i64, &str)> = seed_ids
            .iter()
            .filter_map(|id| seed_text.get(id).map(|t| (*id, t.as_str())))
            .collect();
        let common =
            |w: &[&String]| crate::recall::common_words(&self.conn, "mem_fts", w).map_err(db);
        crate::recall::bridge_follow(query, &texts, common, |terms| {
            // Ids first, in bm25 order, and text only for the candidates kept: the 48-word query matches most of a
            // large store, and reading every match's text before the sort cost more than the rest of the recall
            // (20 of 36 ms at 3,800 notes).
            let mut st = self
                .conn
                .prepare_cached("SELECT mem_fts.rowid FROM mem_fts JOIN mem_entries e ON e.id=mem_fts.rowid
                     WHERE mem_fts MATCH ?1 AND e.deleted_at IS NULL AND e.superseded_by IS NULL ORDER BY bm25(mem_fts,5.0,1.0,2.0), e.id")
                .map_err(db)?;
            let mut ids = vec![];
            for r in st.query_map([terms], |r| r.get::<_, i64>(0)).map_err(db)? {
                let id = r.map_err(db)?;
                if by_id.contains_key(&id) && !seeds.contains(&id) {
                    ids.push(id);
                }
                if ids.len() as i64 >= crate::recall::CANDIDATES_MAX {
                    break;
                }
            }
            let mut text = self.mem_texts(ids.iter().copied())?;
            Ok(ids
                .into_iter()
                .map(|id| (id, text.remove(&id).unwrap_or_default()))
                .collect())
        })
    }

    /// The texts of `ids`, in one query — called only for entries a recall is about to give (ticket 1555).
    fn mem_texts(&self, ids: impl Iterator<Item = i64>) -> Result<HashMap<i64, String>, String> {
        let list: Vec<String> = ids.map(|i| i.to_string()).collect();
        if list.is_empty() {
            return Ok(HashMap::new());
        }
        let mut st = self
            .conn
            .prepare(&format!(
                "SELECT id, text FROM mem_entries WHERE id IN ({})",
                list.join(",")
            ))
            .map_err(db)?;
        let mut out = HashMap::new();
        for r in st
            .query_map([], |r| Ok((r.get::<_, i64>(0)?, r.get::<_, String>(1)?)))
            .map_err(db)?
        {
            let (id, t) = r.map_err(db)?;
            out.insert(id, t);
        }
        Ok(out)
    }

    /// The words of each of `ids` that `terms` matched, as the entry writes them (stems and aliases included), lower
    /// case and sorted.
    fn mem_matched_words(
        &self,
        terms: &str,
        ids: &[i64],
    ) -> Result<HashMap<i64, Vec<String>>, String> {
        let list: Vec<String> = ids.iter().map(i64::to_string).collect();
        let mut st = self
            .conn
            .prepare(&format!(
                "SELECT rowid, highlight(mem_fts,0,char(1),char(2)) || ' ' || highlight(mem_fts,1,char(1),char(2)) || ' ' ||
                 highlight(mem_fts,2,char(1),char(2)) FROM mem_fts WHERE mem_fts MATCH ?1 AND rowid IN ({})",
                list.join(",")
            ))
            .map_err(db)?;
        let mut out = HashMap::new();
        for r in st
            .query_map([terms], |r| {
                Ok((r.get::<_, i64>(0)?, r.get::<_, String>(1)?))
            })
            .map_err(db)?
        {
            let (id, marked) = r.map_err(db)?;
            let mut words: Vec<String> = marked
                .split('\u{1}')
                .skip(1)
                .filter_map(|s| s.split('\u{2}').next())
                .flat_map(|s| s.split(|c: char| !c.is_alphanumeric()))
                .filter(|w| !w.is_empty())
                .map(str::to_lowercase)
                .collect();
            words.sort();
            words.dedup();
            out.insert(id, words);
        }
        Ok(out)
    }

    /// What `who` at `place` is given for `query` within `tokens` (estimated, [`crate::context::estimate_tokens`]):
    /// pinned entries (newest first), then those the query ranks ([`Store::mem_ranked`]: the newest correction wins
    /// within the tie band; how often an entry was used never ranks it), then up to [`RECENT_MAX`] of the newest others.
    /// Each pick says why; stale, superseded, unrelated and over-budget entries are listed as skipped. The picked ones
    /// count as used once more.
    pub fn mem_recall(
        &self,
        who: &Who,
        place: &Place,
        query: &str,
        tokens: usize,
    ) -> Result<Recall, String> {
        if place
            .chat
            .is_some_and(|c| self.mem_is_temporary(c).unwrap_or(true))
        {
            return Ok(Recall::default());
        }
        let sight = self.sight(who, place)?;
        let early = self.embed_early(query);
        let at = now();
        let terms = crate::recall::fts_terms(query);
        let (mut live, hidden) = self.mem_scan(&sight, at)?;
        let mut out = Recall {
            skipped: hidden,
            ..Recall::default()
        };
        let refs: Vec<&MemEntry> = live.iter().map(|m| &m.e).collect();
        let word_ranked = match &terms {
            Some(t) => self.mem_ranked(t, &refs)?,
            None => vec![],
        };
        // The semantic channel (an embedder set with [`Store::mem_set_embedder`]): cosine over the visible entries'
        // vectors, fused with the word ranking; with none set this is `word_ranked` and nothing else changes.
        let semantic = self.mem_semantic(early, &refs)?;
        let semantic_ranked: HashSet<i64> = semantic.iter().copied().collect();
        let ranked = if semantic.is_empty() {
            word_ranked
        } else {
            crate::memembed::fuse(&word_ranked, &semantic)
        };
        let rank: HashMap<i64, usize> = ranked.iter().enumerate().map(|(i, id)| (*id, i)).collect();
        // Linked entries rank after every matched one and before the recent ones (ticket 574).
        let linked = match &terms {
            Some(_) => self.mem_linked(query, &ranked, &refs)?,
            None => vec![],
        };
        let link: HashMap<i64, (usize, String)> = linked
            .iter()
            .enumerate()
            .map(|(i, (id, w))| (*id, (ranked.len() + i, w.join(", "))))
            .collect();
        let key = |m: &Meta| {
            let e = &m.e;
            let r = rank.get(&e.id).or(link.get(&e.id).map(|l| &l.0)).copied();
            let group = if e.pinned {
                0
            } else if rank.contains_key(&e.id) {
                1
            } else if r.is_some() {
                2
            } else {
                3
            };
            (
                group,
                r.filter(|_| !e.pinned),
                std::cmp::Reverse((e.updated_at, e.id)),
            )
        };
        live.sort_by_cached_key(key);
        out.matched = live
            .iter()
            .filter(|m| !m.e.pinned && rank.contains_key(&m.e.id))
            .map(|m| m.e.id)
            .collect();
        out.linked = linked.iter().map(|(id, _)| *id).collect();
        let (trusted, mut doubtful): (Vec<_>, Vec<_>) =
            live.into_iter().partition(|m| m.e.reviewed);
        // Unreviewed notes: the newest few, within their own smaller budget, after the trusted ones took theirs.
        crate::sort::by_key(&mut doubtful, |m| {
            std::cmp::Reverse((m.e.updated_at, m.e.id))
        });
        let extra = doubtful.split_off(doubtful.len().min(UNREVIEWED_MAX));
        for m in extra {
            out.skipped.push(Skip {
                id: m.e.id,
                reason: "unverified over cap".into(),
            });
        }
        crate::sort::by_key(&mut doubtful, key);
        let mut given: Vec<(Meta, bool, bool)> = vec![];
        let mut left = tokens;
        for (list, unverified) in [(trusted, false), (doubtful, true)] {
            let mut budget = if unverified {
                left.min(UNREVIEWED_TOKENS)
            } else {
                left
            };
            let before = budget;
            let mut recent = 0;
            for m in list {
                let plain =
                    !m.e.pinned && !rank.contains_key(&m.e.id) && !link.contains_key(&m.e.id);
                if plain && terms.is_some() && recent >= RECENT_MAX {
                    out.skipped.push(Skip {
                        id: m.e.id,
                        reason: "not related".into(),
                    });
                    continue;
                }
                // `m.len` is the text's byte length: `estimate_tokens(&e.text)` is `len/4` exactly.
                let cost = m.len.div_ceil(4) + 4;
                if cost > budget {
                    out.skipped.push(Skip {
                        id: m.e.id,
                        reason: "over budget".into(),
                    });
                    continue;
                }
                budget -= cost;
                if plain {
                    recent += 1;
                }
                given.push((m, unverified, plain));
            }
            left -= before - budget;
        }
        // Text loads once, only for the entries given.
        let texts = self.mem_texts(given.iter().map(|(m, ..)| m.e.id))?;
        for (m, ..) in &mut given {
            m.e.text = texts.get(&m.e.id).cloned().unwrap_or_default();
        }
        let hit_ids: Vec<i64> = given
            .iter()
            .filter(|(m, ..)| rank.contains_key(&m.e.id))
            .map(|(m, ..)| m.e.id)
            .collect();
        let mut words = match &terms {
            Some(t) if !hit_ids.is_empty() => self.mem_matched_words(t, &hit_ids)?,
            _ => HashMap::new(),
        };
        for (m, unverified, plain) in given {
            let e = m.e;
            let mut why = vec![format!("{} layer", e.layer.as_str())];
            if unverified {
                why.push("unverified".into());
            }
            if e.pinned {
                why.push("pinned".into());
            }
            if rank.contains_key(&e.id) {
                why.push(
                    match (words.remove(&e.id), semantic_ranked.contains(&e.id)) {
                        (Some(w), true) => format!("matched {}; semantic", w.join(", ")),
                        (Some(w), false) => format!("matched {}", w.join(", ")),
                        (None, true) => "semantic match".into(),
                        (None, false) => "matched the note it replaces".into(),
                    },
                );
            }
            if let Some((_, w)) = link.get(&e.id).filter(|_| !rank.contains_key(&e.id)) {
                why.push(format!("linked via {w}"));
            }
            if plain {
                why.push("recent".into());
            }
            out.picked.push(Pick {
                why: why.join("; "),
                entry: e,
            });
        }
        if !out.picked.is_empty() {
            let list = out
                .picked
                .iter()
                .map(|p| p.entry.id.to_string())
                .collect::<Vec<_>>()
                .join(",");
            self.conn
                .execute(
                    &format!("UPDATE mem_entries SET uses=uses+1 WHERE id IN ({list})"),
                    [],
                )
                .map_err(db)?;
        }
        Ok(out)
    }

    /// Every live note the seat sees that `query` matches, ranked as [`Store::mem_recall`] ranks — or all
    /// of them, newest first, when the query names nothing. A `memory_read`/`memory_query` page, not a
    /// turn's pack: no lane caps ([`UNREVIEWED_MAX`], [`RECENT_MAX`]); each row is `(entry, unverified)`
    /// so the reader can mark unreviewed notes.
    pub fn mem_search(
        &self,
        who: &Who,
        place: &Place,
        query: &str,
    ) -> Result<Vec<(MemEntry, bool)>, String> {
        self.mem_search_page(who, place, query, |_| true, usize::MAX)
    }

    /// [`Store::mem_search`] cut to the first `limit` entries `keep` takes, in the same order. Text loads only for
    /// those, not for every match a broad query finds (at 3,800 notes a warm 20-result search went from 19.8 to
    /// 16.8 ms p50).
    pub fn mem_search_page(
        &self,
        who: &Who,
        place: &Place,
        query: &str,
        keep: impl Fn(&MemEntry) -> bool,
        limit: usize,
    ) -> Result<Vec<(MemEntry, bool)>, String> {
        let (found, _) = self.mem_find(who, place, query, keep, limit)?;
        Ok(found.into_iter().map(|(e, u, _)| (e, u)).collect())
    }

    /// [`Store::mem_search_page`] for a Pilot's (or a person's) memory search, kept in the request log
    /// ([`Store::mem_requests`]) under `asker`: its words, the notes that came back, what found them and the chat
    /// (`thread`) it was run from.
    #[allow(clippy::too_many_arguments)]
    pub fn mem_search_as(
        &self,
        asker: &Asker,
        thread: Option<i64>,
        who: &Who,
        place: &Place,
        query: &str,
        keep: impl Fn(&MemEntry) -> bool,
        limit: usize,
    ) -> Result<Vec<(MemEntry, bool)>, String> {
        let (found, kind) = self.mem_find(who, place, query, keep, limit)?;
        // The log is a record for the page: a search still answers when it cannot be kept.
        let uids: Vec<String> = found.iter().map(|(e, ..)| e.uid.clone()).collect();
        let _ = self.mem_log_request(asker, thread, query, &uids, 0, kind, "search");
        Ok(found.into_iter().map(|(e, u, _)| (e, u)).collect())
    }

    /// [`Store::mem_search_page`] with what found each hit (words, meaning or both) and what found them all.
    pub fn mem_find(
        &self,
        who: &Who,
        place: &Place,
        query: &str,
        keep: impl Fn(&MemEntry) -> bool,
        limit: usize,
    ) -> Result<Finds, String> {
        if place
            .chat
            .is_some_and(|c| self.mem_is_temporary(c).unwrap_or(true))
        {
            return Ok((vec![], MatchKind::None));
        }
        let sight = self.sight(who, place)?;
        let terms = crate::recall::fts_terms(query);
        let (live, _) = self.mem_scan(&sight, now())?;
        let refs: Vec<&MemEntry> = live.iter().map(|m| &m.e).collect();
        let fused = match &terms {
            Some(t) => Fused::new(
                self.mem_ranked(t, &refs)?,
                self.mem_semantic(self.embed_early(query), &refs)?,
            ),
            None => Fused::default(),
        };
        let order: HashMap<i64, usize> = fused
            .order
            .iter()
            .enumerate()
            .map(|(i, id)| (*id, i))
            .collect();
        let mut metas: Vec<Meta> = live
            .into_iter()
            .filter(|m| (terms.is_none() || order.contains_key(&m.e.id)) && keep(&m.e))
            .collect();
        crate::sort::by_key(&mut metas, |m| {
            (
                order.get(&m.e.id).copied().unwrap_or(usize::MAX),
                std::cmp::Reverse((m.e.updated_at, m.e.id)),
            )
        });
        metas.truncate(limit);
        let texts = self.mem_texts(metas.iter().map(|m| m.e.id))?;
        let kind = fused.summary(metas.iter().map(|m| m.e.id));
        let found = metas
            .into_iter()
            .map(|mut m| {
                let unverified = !m.e.reviewed;
                m.e.text = texts.get(&m.e.id).cloned().unwrap_or_default();
                let k = fused.kind(m.e.id);
                (m.e, unverified, k)
            })
            .collect();
        Ok((found, kind))
    }

    /// The seat's candidates for a turn's memory block, in [`Store::mem_recall`]'s order (pinned, matched,
    /// linked, then recent), trusted first and the unverified lane last: `(entry, why, unverified)` where `why`
    /// is the flat reader's word for the pick. The trusted list keeps at most [`crate::recall::CANDIDATES_MAX`]
    /// and the lane [`UNREVIEWED_MAX`]; text loads only for the entries returned (ticket 1556, the turn's read
    /// cutover).
    pub(crate) fn mem_turn_candidates(
        &self,
        who: &Who,
        place: &Place,
        prompt: &str,
    ) -> Result<TurnCandidates, String> {
        if place
            .chat
            .is_some_and(|c| self.mem_is_temporary(c).unwrap_or(true))
        {
            return Ok((vec![], Fused::default()));
        }
        let sight = self.sight(who, place)?;
        let terms = crate::recall::fts_terms(prompt);
        let (mut live, _) = self.mem_scan(&sight, now())?;
        let refs: Vec<&MemEntry> = live.iter().map(|m| &m.e).collect();
        let word_ranked = match &terms {
            Some(t) => self.mem_ranked(t, &refs)?,
            None => vec![],
        };
        let semantic = self.mem_semantic(self.embed_early(prompt), &refs)?;
        let fused = Fused::new(word_ranked, semantic);
        let ranked = fused.order.clone();
        let rank: HashMap<i64, usize> = ranked.iter().enumerate().map(|(i, id)| (*id, i)).collect();
        let linked = match &terms {
            Some(_) => self.mem_linked(prompt, &ranked, &refs)?,
            None => vec![],
        };
        let link: HashMap<i64, usize> = linked
            .iter()
            .enumerate()
            .map(|(i, (id, _))| (*id, ranked.len() + i))
            .collect();
        crate::sort::by_key(&mut live, |m| {
            let e = &m.e;
            let r = rank.get(&e.id).or(link.get(&e.id)).copied();
            let group = if e.pinned {
                0
            } else if rank.contains_key(&e.id) {
                1
            } else if r.is_some() {
                2
            } else {
                3
            };
            (
                group,
                r.filter(|_| !e.pinned),
                std::cmp::Reverse((e.updated_at, e.id)),
            )
        });
        let (trusted, mut doubtful): (Vec<_>, Vec<_>) =
            live.into_iter().partition(|m| m.e.reviewed);
        crate::sort::by_key(&mut doubtful, |m| {
            std::cmp::Reverse((m.e.updated_at, m.e.id))
        });
        doubtful.truncate(UNREVIEWED_MAX);
        let why = |m: &Meta, unverified: bool| -> &'static str {
            if unverified {
                "unverified"
            } else if m.e.pinned {
                "pinned"
            } else if rank.contains_key(&m.e.id) {
                "match"
            } else if link.contains_key(&m.e.id) {
                "linked"
            } else {
                "recent"
            }
        };
        let mut out: Vec<(Meta, bool)> = vec![];
        for (list, unverified, cap) in [
            (trusted, false, crate::recall::CANDIDATES_MAX as usize),
            (doubtful, true, UNREVIEWED_MAX),
        ] {
            let mut recent = 0;
            for m in list {
                if out.iter().filter(|(_, u)| *u == unverified).count() >= cap {
                    break;
                }
                let plain =
                    !m.e.pinned && !rank.contains_key(&m.e.id) && !link.contains_key(&m.e.id);
                if plain && terms.is_some() && recent >= RECENT_MAX {
                    continue;
                }
                if plain {
                    recent += 1;
                }
                out.push((m, unverified));
            }
        }
        let texts = self.mem_texts(out.iter().map(|(m, _)| m.e.id))?;
        let found = out
            .into_iter()
            .map(|(mut m, unverified)| {
                let w = why(&m, unverified);
                m.e.text = texts.get(&m.e.id).cloned().unwrap_or_default();
                (m.e, w, unverified)
            })
            .collect();
        Ok((found, fused))
    }

    /// The seat a run's shared-brain calls sit in, and where they sit: the thread's bot when it is a
    /// bot's, else the person (`"me"` — a chat or teammate run works for them). The place is the
    /// thread's project, the first workspace linking it, and its chat.
    pub fn mem_brain_seat(&self, thread_id: i64) -> (Who, Place) {
        let who = self
            .bot_of_thread(thread_id)
            .map(|(b, _)| Who::Bot(b))
            .unwrap_or_else(|| Who::Person("me".into()));
        let tags = self.memory_tags_for_thread(thread_id).unwrap_or_default();
        let workspace = tags.project.as_deref().and_then(|p| {
            self.workspaces_of_project(p)
                .ok()
                .and_then(|v| v.into_iter().next())
        });
        let team = self.mem_team_chat(thread_id);
        (
            who,
            Place {
                workspace,
                project: tags.project,
                chat: tags.chat,
                team,
            },
        )
    }

    /// The peer chat `thread_id` is bound to (S10): the remote task's chat, when there is one.
    pub fn mem_team_chat(&self, thread_id: i64) -> Option<String> {
        self.conn
            .query_row(
                "SELECT chat_id FROM remote_tasks WHERE thread_id=?1 AND chat_id IS NOT NULL LIMIT 1",
                [thread_id],
                |r| r.get(0),
            )
            .optional()
            .ok()
            .flatten()
    }

    /// Apply one team note delivered in host order (S10): every machine keeps the same brain under `Layer::Chat`
    /// keyed by the peer chat; a repeated `uid` materializes once. Returns false on a replay.
    pub fn mem_team_note(
        &self,
        chat: &str,
        uid: &str,
        by: &str,
        topic: &str,
        text: &str,
        at: i64,
    ) -> Result<bool, String> {
        let dup: Option<i64> = self
            .conn
            .query_row(
                "SELECT id FROM mem_entries WHERE uid=?1 AND layer='chat' AND layer_key=?2 AND deleted_at IS NULL",
                params![uid, chat],
                |r| r.get(0),
            )
            .optional()
            .map_err(db)?;
        if dup.is_some() {
            return Ok(false);
        }
        self.conn
            .execute(
                "INSERT INTO mem_entries(owner_kind,owner_id,layer,layer_key,home,text,kind,source,reviewed,created_at,updated_at,topic,uid,origin,local_only)
                 VALUES('person',?1,'chat',?2,NULL,?3,'note','team',1,?4,?4,?5,?6,'',0)",
                params![by, chat, text, at, topic, uid],
            )
            .map_err(db)?;
        Ok(true)
    }

    /// Queue a note this machine owes its peer chat; sent when the chat's session is live (offline stays queued).
    pub fn mem_team_queue(
        &self,
        chat: &str,
        topic: &str,
        text: &str,
        at: i64,
    ) -> Result<i64, String> {
        self.conn
            .execute(
                "INSERT INTO mem_team_outbox(chat,topic,text,queued_at) VALUES(?1,?2,?3,?4)",
                params![chat, topic, text, at],
            )
            .map_err(db)?;
        let id = self.conn.last_insert_rowid();
        // A writer in another process (the seqd harness) cannot reach the app's pump notify: leave a
        // sentinel next to the store that the pump's file watcher wakes on. Best-effort — the pump also
        // checks the outbox on a bounded timer while it is non-empty.
        if let Some(db) = self.db_path() {
            let _ = std::fs::write(format!("{db}.team-outbox"), b"");
        }
        Ok(id)
    }

    /// The notes `chat` still owes, oldest first: `(id, topic, text)`.
    pub fn mem_team_pending(&self, chat: &str) -> Result<Vec<(i64, String, String)>, String> {
        let mut st = self
            .conn
            .prepare_cached("SELECT id,topic,text FROM mem_team_outbox WHERE chat=?1 ORDER BY id")
            .map_err(db)?;
        let v = st
            .query_map([chat], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))
            .map_err(db)?
            .collect::<rusqlite::Result<Vec<_>>>()
            .map_err(db)?;
        Ok(v)
    }

    /// The queued note went out (ordered by the host from now on).
    pub fn mem_team_sent(&self, id: i64) -> Result<(), String> {
        self.conn
            .execute("DELETE FROM mem_team_outbox WHERE id=?1", [id])
            .map_err(db)?;
        Ok(())
    }
}

mod durable;
pub use durable::*;
mod dream;
pub(crate) use dream::{migrate as dream_migrate, SCHEMA as DREAM_SCHEMA};
pub use dream::{Dream, DreamAsk, DreamItem, DreamSettings, ASK_LEAD, ASK_NOTES, UNUSED_DAYS};
pub(crate) mod oplog;
pub use oplog::{
    git_remote_identity, project_key, project_repo, Head, Logged, MemOp, Provenance, SignedHead,
    ThreadOwner,
};
mod snapshot;
pub use snapshot::{SigCheck, SignedSnapshot, Snapshot, Trust, SNAPSHOT_EVERY};
mod page;
pub use page::*;
mod access;
pub use access::{Access, AccessRow, AUTO};
mod requests;
pub(crate) use requests::Fused;

/// What [`Store::mem_find`] gives: each hit with whether it is the asker's own and what found it, then what found
/// them all.
pub type Finds = (Vec<(MemEntry, bool, MatchKind)>, MatchKind);
/// What [`Store::mem_turn_candidates`] gives: each candidate with its layer's name and whether it matched, and the
/// ranking that found them.
pub(crate) type TurnCandidates = (Vec<(MemEntry, &'static str, bool)>, Fused);
pub(crate) use requests::upgrade as requests_upgrade;
pub use requests::{
    Asker, MatchKind, Request, RequestNote, DM_PLACE, REQUESTS_DAYS, REQUESTS_MAX,
    REQUEST_NOTES_MAX, REQUEST_WORDS_MAX,
};

#[cfg(test)]
mod tests;
