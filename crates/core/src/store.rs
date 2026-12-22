//! SQLite store (rusqlite, WAL): threads, messages, harness-owned memory, usage counters.
//! Memory belongs to the harness, not to any one CLI, so every agent sees the same facts.
use crate::artifacts::{Artifact, ArtifactMeta};
use crate::event::AgentEvent;
use crate::group::{self, AgentOrigin, Attribution, ChatMember, MemberKind};
use crate::memlayers::ThreadOwner;
pub use crate::threadstatus::{status_move, ThreadStatus};
use rusqlite::{params, Connection, OptionalExtension, Transaction};
use serde::Serialize;
use serde_json::Value;
use std::path::Path;

const KEEP_REMOTE_TASK_HISTORY: i64 = 256;

pub type Result<T> = rusqlite::Result<T>;

/// A selection from the local composer's thread picker, identified by room UUID.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, serde::Deserialize)]
pub struct ThreadMention {
    pub thread_uid: String,
}

/// Only the local send path or a replay of its stored selections can supply chips.
#[derive(Clone, Copy)]
pub enum PromptOrigin<'a> {
    Composer(&'a [ThreadMention]),
    Guest(&'a str),
    Other(Option<&'a str>),
}

impl<'a> PromptOrigin<'a> {
    pub fn author(self) -> Option<&'a str> {
        match self {
            Self::Composer(_) => None,
            Self::Guest(name) => Some(name),
            Self::Other(author) => author,
        }
    }
}

/// A Pilot's recent work, opened by artifact key or by local coding thread.
pub enum PilotOutput {
    Artifact {
        thread_id: i64,
        key: String,
        title: String,
        version: i64,
    },
    Task {
        thread_id: i64,
        title: String,
        status: String,
    },
}

#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct Thread {
    pub id: i64,
    pub title: String,
    pub agent: String,
    pub status: String,
    pub parent_id: Option<i64>,
    pub updated_at: i64,
    /// One of [`THREAD_KINDS`]: "chat" (the default), "project" (an orchestrator session: a lead that plans and starts side
    /// threads), "member" (one agent's runs inside a group chat), "automation" (an unattended run) or "handoff" (the
    /// exchange of a Pilot and the peer it handed work to, a child of the channel: `groupchat::Handoff`).
    pub kind: String,
    /// The project folder the thread works in, when it was recorded.
    pub project: Option<String>,
    /// What the work is, one of `naming::TOPICS` ("chat" by default): the chat's icon. Set once after the first turn, or by the person.
    pub topic: String,
    /// Set by the lead's `thread_archive` or by the idle timer; a message to the thread clears it. The sidebar folds an
    /// archived side thread into its hidden group.
    pub archived: bool,
    /// Pinned by the person: the sidebar lists it first. Archiving does not clear it.
    pub pinned: bool,
    /// The head of the newest agent text message (at most 200 characters), for the rail's second line; `None` before the
    /// agent has said anything.
    pub preview: Option<String>,
    /// A writing side thread's own git worktree while it has one (polish 3.1); absent otherwise.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub worktree: Option<ThreadWorktree>,
}

/// A thread's settled time and colour ([`Store::thread_marks`]); kept off [`Thread`], which many callers build.
#[derive(Debug, Clone, Default, Serialize, PartialEq)]
pub struct ThreadMark {
    /// When the person settled it (ms); `None` while it is not settled.
    pub settled_at: Option<i64>,
    /// A `project_look::PROJECT_COLORS` name.
    pub color: Option<String>,
}

/// A writing side thread's git worktree as its row shows it: the branch and the folder the thread works in.
#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct ThreadWorktree {
    pub branch: String,
    pub path: String,
}

/// Durable association between a linked-computer ask and its local child thread. `pending` means no authoritative
/// terminal receipt has been committed; `completed` / `failed` are written atomically with the child terminal events;
/// `unknown` is the fail-closed restart state when the remote result was not confirmed.
#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct RemoteTask {
    pub task_id: String,
    pub thread_id: i64,
    pub parent_id: i64,
    pub agent: String,
    pub title: String,
    pub state: String,
    pub terminal_outcome: Option<String>,
    pub peer_key: Option<String>,
    pub chat_id: Option<String>,
    pub run_id: Option<String>,
    pub message_id: Option<String>,
}

/// Authoritative terminal outcome for a linked-computer task.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RemoteTaskOutcome {
    Completed,
    Failed,
    Stopped,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RemoteTaskState {
    Pending,
    Completed,
    Failed,
    Stopped,
    Unknown,
    LegacyCompleted,
    LegacyFailed,
}

impl RemoteTaskState {
    pub fn parse(state: &str, outcome: Option<&str>) -> std::result::Result<Self, String> {
        match (state, outcome) {
            ("pending", None) => Ok(Self::Pending),
            ("completed", Some("completed")) => Ok(Self::Completed),
            ("failed", Some("failed")) => Ok(Self::Failed),
            ("failed", Some("stopped")) => Ok(Self::Stopped),
            ("unknown", None) => Ok(Self::Unknown),
            ("completed", None) => Ok(Self::LegacyCompleted),
            ("failed", None) => Ok(Self::LegacyFailed),
            _ => Err(format!("invalid remote task state: {state}, {outcome:?}")),
        }
    }

    pub fn matches_outcome(self, outcome: RemoteTaskOutcome) -> bool {
        matches!(
            (self, outcome),
            (
                Self::Completed | Self::LegacyCompleted,
                RemoteTaskOutcome::Completed
            ) | (Self::Failed | Self::LegacyFailed, RemoteTaskOutcome::Failed)
                | (Self::Stopped, RemoteTaskOutcome::Stopped)
        )
    }
}

impl From<RemoteTaskOutcome> for RemoteTaskState {
    fn from(outcome: RemoteTaskOutcome) -> Self {
        match outcome {
            RemoteTaskOutcome::Completed => Self::Completed,
            RemoteTaskOutcome::Failed => Self::Failed,
            RemoteTaskOutcome::Stopped => Self::Stopped,
        }
    }
}

/// How one turn of a thread went (wave 16, plan slice 8): see [`Store::turn_outcomes`].
#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct TurnOutcome {
    pub started_at: i64,
    pub ended_at: Option<i64>,
    pub steps: i64,
    /// finished | failed | stopped | open
    pub result: String,
    /// When the turn asked the person for an approval (ms), oldest first.
    pub asks: Vec<i64>,
}

/// The kinds a thread can have. Anything else is refused, so a typo never makes a thread vanish from every list.
pub const THREAD_KINDS: &[&str] = &[
    "chat",
    "project",
    "member",
    "automation",
    "handoff",
    "channel",
];

/// A project: a folder the agents work in, as the person added it. `id` is the folder's normalized path.
#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct ProjectRow {
    pub id: String,
    pub name: String,
    pub path: String,
    pub created_at: i64,
    /// The glyph the person picked for it (`project_look::PROJECT_GLYPHS`); `None` draws two letters of its name.
    pub icon: Option<String>,
    /// The colour the person picked (`project_look::PROJECT_COLORS`); `None` takes one from its name.
    pub color: Option<String>,
    /// The tile's style: `Some("plain")` draws the glyph or letters in the colour on no fill; `None` is the filled tile.
    pub style: Option<String>,
}

fn kind_ok(kind: &str) -> Result<()> {
    if THREAD_KINDS.contains(&kind) {
        Ok(())
    } else {
        Err(rusqlite::Error::InvalidParameterName(format!(
            "unknown thread kind {kind:?}"
        )))
    }
}

fn topic_ok(topic: &str) -> Result<()> {
    if crate::naming::is_topic(topic) {
        Ok(())
    } else {
        Err(rusqlite::Error::InvalidParameterName(format!(
            "unknown chat topic {topic:?}"
        )))
    }
}

/// The retired bots engine's tables (ticket 549): kept so old stores still open and the rows stay
/// readable; nothing writes them outside this file's migrations.
const BOTS_SCHEMA: &str = r#"
CREATE TABLE IF NOT EXISTS bots(id TEXT PRIMARY KEY, def TEXT NOT NULL, created_at INTEGER NOT NULL, updated_at INTEGER NOT NULL);
CREATE TABLE IF NOT EXISTS bot_runs(
  id INTEGER PRIMARY KEY AUTOINCREMENT, bot TEXT NOT NULL, occurrence TEXT NOT NULL, status TEXT NOT NULL, checked INTEGER NOT NULL DEFAULT 0,
  remembered INTEGER NOT NULL DEFAULT 0, proposed INTEGER NOT NULL DEFAULT 0, note TEXT NOT NULL DEFAULT '',
  started_at INTEGER NOT NULL, ended_at INTEGER, UNIQUE(bot, occurrence));
CREATE TABLE IF NOT EXISTS bot_proposals(
  id INTEGER PRIMARY KEY, bot TEXT NOT NULL, run_id INTEGER NOT NULL, fact_key TEXT NOT NULL, title TEXT NOT NULL,
  detail TEXT NOT NULL, action TEXT NOT NULL, url TEXT, state TEXT NOT NULL DEFAULT 'pending', created_at INTEGER NOT NULL,
  decided_at INTEGER, decided_by TEXT, done_at INTEGER, note TEXT NOT NULL DEFAULT '', UNIQUE(bot, fact_key));
CREATE TABLE IF NOT EXISTS bot_actions(proposal_id INTEGER PRIMARY KEY, thread_id INTEGER, started_at INTEGER NOT NULL);
CREATE TABLE IF NOT EXISTS bot_outward(proposal_id INTEGER PRIMARY KEY, plan TEXT NOT NULL, updated_at INTEGER NOT NULL);
"#;

const THREAD_COLS: &str = "id,title,agent,status,parent_id,updated_at,kind,project,topic,archived,pinned,(SELECT substr(m.body,1,200) FROM messages m WHERE m.thread_id=threads.id AND m.role='agent' AND m.kind='text' ORDER BY m.id DESC LIMIT 1),worktree,CASE WHEN worktree<>'' THEN (SELECT p.bot||char(31)||p.id FROM bot_actions a JOIN bot_proposals p ON p.id=a.proposal_id WHERE a.thread_id=threads.id) END";
pub(crate) fn pending_linked_child(c: &Connection, id: i64) -> rusqlite::Result<bool> {
    c.prepare_cached(
        "SELECT 1 FROM sync_threads_dirty d JOIN threads t ON t.id=d.id
         WHERE d.id=?1 AND t.parent_id IS NOT NULL AND t.imported IS NULL
         AND NOT EXISTS (SELECT 1 FROM sync_thread_owner WHERE id=d.id)",
    )?
    .exists([id])
}

pub(crate) fn linked_conversations(c: &Connection) -> rusqlite::Result<Vec<i64>> {
    // Keep a copy's edits across replays of the same operation, even after its dirty flag goes.
    c.execute(
        "UPDATE sync_thread_owner SET local_base_hash=(
           SELECT hash FROM mem_ops WHERE kind='thread' AND uid=(
             SELECT uid FROM sync_uids WHERE kind='thread' AND local=CAST(sync_thread_owner.id AS TEXT)
           ) ORDER BY hlc DESC, device DESC, seq DESC LIMIT 1
         ) WHERE id IN (SELECT id FROM sync_threads_dirty)",
        [],
    )?;
    // Imported history and copies owned elsewhere are never ours to publish.
    c.execute(
        "DELETE FROM sync_threads_dirty WHERE EXISTS (SELECT 1 FROM sync_thread_owner o WHERE o.id=sync_threads_dirty.id)
         OR EXISTS (SELECT 1 FROM threads t WHERE t.id=sync_threads_dirty.id AND t.imported IS NOT NULL)",
        [],
    )?;
    c.prepare_cached(
        "SELECT d.id FROM sync_threads_dirty d WHERE EXISTS
         (SELECT 1 FROM messages m WHERE m.thread_id=d.id AND m.uid IS NOT NULL AND m.uid!='')
         ORDER BY d.id",
    )?
    .query_map([], |r| r.get(0))?
    .collect()
}

/// Set once this computer's synced chats were marked to be offered again ([`project_keys_on_open`]).
const PROJECT_KEYS_RESENT: &str = "sync.thread_project_keys";

/// The chats this computer owns that already synced: not imported, no copy of another computer's chat, no Pilot's DM
/// (every computer's own, and never with a project), and a `thread` op in the log.
const OWNED_SYNCED: &str = "SELECT t.id FROM threads t
  JOIN sync_uids u ON u.kind='thread' AND u.local=CAST(t.id AS TEXT)
  WHERE t.imported IS NULL
    AND NOT EXISTS(SELECT 1 FROM sync_thread_owner o WHERE o.id=t.id)
    AND NOT EXISTS(SELECT 1 FROM app_kv k WHERE k.key='dm.thread.'||t.id)
    AND EXISTS(SELECT 1 FROM mem_ops m WHERE m.uid=u.uid AND m.kind='thread')";

/// Once per computer, as its store opens: an older build sent a chat's project as memory's key for its folder, or none
/// when the folder came after the chat's first sync, and nothing sent it again until another edit. Each chat this
/// computer owns that already synced is marked, its project to be worked out afresh; one whose project is unchanged logs
/// nothing. Read first, so an up-to-date store opens without the write lock. The marks and the flag share one
/// savepoint: a stop between them leaves neither, and the next open does it all.
fn project_keys_on_open(c: &Connection) -> Result<()> {
    if c.prepare("SELECT 1 FROM app_kv WHERE key=?1 AND value='2'")?
        .exists([PROJECT_KEYS_RESENT])?
    {
        return Ok(());
    }
    let open = Savepoint::new(c, "project_keys_on_open")?;
    c.execute(
        &format!("DELETE FROM sync_thread_project WHERE id IN ({OWNED_SYNCED})"),
        [],
    )?;
    c.execute(
        &format!("INSERT OR IGNORE INTO sync_threads_dirty(id) {OWNED_SYNCED}"),
        [],
    )?;
    c.execute(
        "INSERT OR REPLACE INTO app_kv(key,value) VALUES(?1,'2')",
        [PROJECT_KEYS_RESENT],
    )?;
    open.release()
}

/// Never close a cycle, even when two linked computers sent contradictory parent links.
pub(crate) fn would_cycle(c: &Connection, child: i64, parent: i64) -> rusqlite::Result<bool> {
    c.prepare_cached(
        "WITH RECURSIVE ancestry(id) AS (
            SELECT ?2 UNION SELECT t.parent_id FROM threads t JOIN ancestry a ON t.id=a.id
            WHERE t.parent_id IS NOT NULL
         )
         SELECT 1 FROM ancestry WHERE id=?1",
    )?
    .exists([child, parent])
}

// A missing row must never mean local when the sidebar predates an unlink or deletion.
const THREAD_ROUTES: &str = "SELECT t.id, o.device, o.project, o.key, o.guess IS NULL,
    CASE WHEN o.id IS NULL THEN r.room_uid ELSE
      (SELECT uid FROM sync_uids WHERE kind='thread' AND local=CAST(t.id AS TEXT)) END, o.project_leaf
    FROM threads t LEFT JOIN sync_thread_owner o ON o.id=t.id
    LEFT JOIN rooms r ON r.thread_id=t.id WHERE o.dropped IS NULL";

pub struct ThreadRoute {
    pub owner: Option<ThreadOwner>,
    /// Local room UUID or, on a copy, its portable thread UID.
    pub preview_uid: Option<String>,
}

fn thread_route_row(r: &rusqlite::Row<'_>) -> rusqlite::Result<(i64, ThreadRoute)> {
    let owner = match r.get(1)? {
        Some(device) => Some(ThreadOwner {
            device,
            project: r.get(2)?,
            project_leaf: r.get(6)?,
            key: r.get(3)?,
            confirmed: r.get(4)?,
        }),
        None => None,
    };
    Ok((
        r.get(0)?,
        ThreadRoute {
            owner,
            preview_uid: r.get(5)?,
        },
    ))
}

fn thread_row(r: &rusqlite::Row) -> Result<Thread> {
    Ok(Thread {
        id: r.get(0)?,
        title: r.get(1)?,
        agent: r.get(2)?,
        status: r.get(3)?,
        parent_id: r.get(4)?,
        updated_at: r.get(5)?,
        kind: r.get(6)?,
        project: r.get(7)?,
        topic: r.get(8)?,
        archived: r.get::<_, i64>(9)? != 0,
        pinned: r.get::<_, i64>(10)? != 0,
        preview: r.get(11)?,
        worktree: r
            .get::<_, Option<String>>(12)?
            .filter(|path| !path.is_empty())
            .map(|path| {
                // An approved bot chat's worktree is named for the bot and the proposal, any other for the thread.
                let name = r
                    .get::<_, Option<String>>(13)
                    .ok()
                    .flatten()
                    .and_then(|k| {
                        let (bot, id) = k.split_once('\x1f')?;
                        Some(crate::worktree::bot_key(bot, id.parse().ok()?))
                    })
                    .unwrap_or_else(|| r.get::<_, i64>(0).unwrap_or_default().to_string());
                // The branch git has checked out there (made under the prefix in force then), else `seq/<name>`.
                ThreadWorktree {
                    branch: crate::worktree::branch_at(std::path::Path::new(&path))
                        .unwrap_or_else(|| format!("{}{name}", crate::worktree::BRANCH_PREFIX)),
                    path,
                }
            }),
    })
}
#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct Message {
    pub id: i64,
    pub thread_id: i64,
    pub role: String,
    pub kind: String,
    pub body: String,
    pub created_at: i64,
    /// The turn that wrote the row: its run's id (`run_messages`), so a reader groups a turn's rows by it. `None` for a
    /// row no run wrote (a thread tool's, an older writer's). Filled by the thread page reads ([`Store::messages`],
    /// [`Store::messages_before`]) and a run's own read; the prompt-history reads leave it out.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub run_id: Option<String>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct RunProofStep {
    pub msg_id: i64,
    pub doc: String,
    pub tool_id: Option<String>,
    pub agent: String,
    pub model: String,
    pub exit_code: Option<i32>,
    pub output_sha256: Option<String>,
    pub duration_ms: Option<u64>,
    pub output_bytes: Option<u64>,
    pub output: Option<String>,
    pub stored_sha256: Option<String>,
    pub cut: bool,
    pub at: i64,
}

#[derive(Debug, Clone, PartialEq)]
pub struct RunProofSnapshot {
    pub run_id: String,
    pub thread_id: i64,
    pub messages: Vec<Message>,
    pub proofs: Vec<RunProofStep>,
    pub artifacts: Vec<Artifact>,
}
/// A document everyone in a chat edits: `state` is its CRDT (merged, opaque here), `text` what it reads as.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct SharedDoc {
    pub uid: String,
    pub chat: String,
    pub title: String,
    /// "markdown" today; sheets and slides later.
    pub kind: String,
    #[serde(skip)]
    pub state: Vec<u8>,
    pub text: String,
    pub updated_at: i64,
}

fn shared_doc_row(r: &rusqlite::Row) -> rusqlite::Result<SharedDoc> {
    Ok(SharedDoc {
        uid: r.get(0)?,
        chat: r.get(1)?,
        title: r.get(2)?,
        kind: r.get(3)?,
        state: r.get(4)?,
        text: r.get(5)?,
        updated_at: r.get(6)?,
    })
}

#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct MemoryItem {
    pub id: i64,
    pub scope: String,
    pub key: String,
    pub body: String,
    pub source_agent: String,
    pub updated_at: i64,
    /// A pinned note is sent with every turn, before anything the prompt matched.
    pub pinned: bool,
    /// The project folder the note belongs to; `None`: no project (stored as the empty project), and [`MemoryItem::origin`]
    /// says which turns see it. A key is unique per scope and project (schema 12): two projects each keep their own note
    /// under one key.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub project: Option<String>,
    /// The chat (top-level thread) the note was written in or tagged to (D4, schema 9); `None`: no chat.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub chat: Option<i64>,
    /// The thread (a chat or one of its sub-agent threads) the note was written in or tagged to (D4, schema 9).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub thread: Option<i64>,
    /// What the note is (schema 21); `None` for free text, as every note from before is.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub kind: Option<NoteKind>,
    /// Where the note belongs, which decides the turns given it (schema 24, UI wave 2 slice 15).
    pub origin: NoteOrigin,
}
/// Where a memory note belongs (UI wave 2, slice 15), which decides the turns given it ([`Store::recall_for_reader`]): a
/// turn gets its own project's notes, its own chat's, and the person's global notes, never another project's (so never
/// another workspace's) and never a note saved before notes recorded where they belong.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum NoteOrigin {
    /// A project folder's note: given to turns working in that folder (in any workspace linking it).
    Project,
    /// Written in a chat with no project folder: given to that chat's turns and its side threads'.
    Chat,
    /// The person's note for every agent (saved with no project, chat or thread): given to every turn.
    Global,
    /// Saved before notes recorded where they belong (store schema 23 and older, no project, chat or thread): kept and
    /// listed, given to no turn. Saving it again for every agent makes it [`NoteOrigin::Global`].
    BeforeWorkspaces,
}
/// What a structured note is: a fact, a decision, a preference of the person, or something still to do.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, serde::Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum NoteKind {
    Fact,
    Decision,
    Preference,
    Todo,
}
impl NoteKind {
    pub fn as_str(self) -> &'static str {
        match self {
            NoteKind::Fact => "fact",
            NoteKind::Decision => "decision",
            NoteKind::Preference => "preference",
            NoteKind::Todo => "todo",
        }
    }
    /// The kind a word names, in any case; `None` for anything else (stored as free text).
    pub fn parse(s: &str) -> Option<NoteKind> {
        [
            NoteKind::Fact,
            NoteKind::Decision,
            NoteKind::Preference,
            NoteKind::Todo,
        ]
        .into_iter()
        .find(|k| k.as_str().eq_ignore_ascii_case(s.trim()))
    }
}
/// A note to write with [`Store::remember_note`]: the free-text fields every note has, its kind when it has one, and the
/// project, chat and thread it belongs to (D4).
#[derive(Debug, Clone, PartialEq)]
pub struct NewNote<'a> {
    pub scope: &'a str,
    pub key: &'a str,
    pub body: &'a str,
    pub source_agent: &'a str,
    pub kind: Option<NoteKind>,
    pub tags: MemoryTags,
}
/// Where a memory note belongs: a project folder, a chat, a thread. Every part is optional; an
/// empty project is no project. As a reader ([`Store::recall_for_reader`]) it is the project folder a turn works in and
/// its chat; the thread is not used. Chat and thread are also tags a person or an agent can filter recall by
/// ([`Store::recall_filtered`]).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, serde::Deserialize)]
pub struct MemoryTags {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub project: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub chat: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub thread: Option<i64>,
}
/// A memory note a turn was given, and why: `pinned`, `match` (the prompt's words ranked it in) or `recent`.
#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct Recalled {
    #[serde(flatten)]
    pub item: MemoryItem,
    /// Where it came from, by name (slice 15).
    #[serde(flatten)]
    pub source: NoteSource,
    pub why: String,
    /// Whether the context budget had room for it. A note that did not fit was recalled but not sent.
    pub packed: bool,
}
impl Recalled {
    /// Whether the turn read it from memory, which is what a "From your brain" card shows (T51: the card
    /// was on every reply): a note sent because the request's words matched it. A pinned or merely recent note rides
    /// along on every turn, and a line said in this chat (`said/<message id>`) is the transcript, not memory.
    pub fn read_from_memory(&self) -> bool {
        self.packed
            && self.why == "match"
            && !(self.item.scope == "chat" && self.item.key.starts_with("said/"))
    }
}
/// Where a note came from, by name, for "Memory given to this turn" (slice 15): its project's name and the workspace
/// linking that project. Each is absent for a note of no project (a chat's or a global note: see
/// [`MemoryItem::origin`]) and when no workspace links the project.
#[derive(Debug, Clone, Default, Serialize, PartialEq)]
pub struct NoteSource {
    /// The name the person gave the project in the project list, else its folder's name.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub project_name: Option<String>,
    /// The workspace linking the project; of several, the one it was linked into first.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub workspace_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub workspace_name: Option<String>,
}
#[derive(Debug, Clone, Serialize, PartialEq, Default)]
pub struct Usage {
    pub agent: String,
    pub runs: i64,
    pub input_tokens: i64,
    pub output_tokens: i64,
    pub cache_read_tokens: i64,
    /// Tokens written to the prompt cache (schema 22; 0 for usage stored before).
    pub cache_creation_tokens: i64,
}

/// Where a thread's last context ([`Store::thread_context`]) is kept.
fn context_key(thread_id: i64) -> String {
    format!("thread.context.{thread_id}")
}

/// The tokens of one usage event as `usage_events` keeps them (`add_usage_tokens`).
#[derive(Debug, Clone, Copy)]
struct UsageTokens {
    prompt: u64,
    cache_read: u64,
    output: u64,
}

/// What one thread's runs used, from the provider's own usage report. Tokens are every prompt token the run sent (fresh,
/// cached and cache writes) and the output; `cost_micro_usd` is millionths of a US dollar and `None` when no provider
/// reported a cost, never a guess.
#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct ThreadSpend {
    pub input_tokens: i64,
    pub output_tokens: i64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cost_micro_usd: Option<i64>,
}

#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct Chat {
    pub id: String,
    pub title: String,
    pub created_at: i64,
    /// What the work is (`naming::TOPICS`), kept by a group chat too: a research chat with many teammates stays a research chat.
    pub topic: String,
}
/// Tokens of one billed person in one group chat. `billed_to` is "" for unattributed usage.
#[derive(Debug, Clone, Serialize, PartialEq, Default)]
pub struct ChatUsage {
    pub billed_to: String,
    /// The account scope the runs pinned (the agent member's pin; "": the scope chain resolved it).
    pub account: String,
    pub runs: i64,
    pub input_tokens: i64,
    pub output_tokens: i64,
    pub cache_read_tokens: i64,
}
/// One tool approval from the thread history, paired with the decision when one was recorded.
#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct AuditRow {
    pub thread_id: i64,
    pub thread: String,
    pub agent: String,
    pub label: String,
    /// "allow" | "allow_always" | "deny"; `None` while the approval is still waiting.
    pub decision: Option<String>,
    /// When the approval was asked, Unix milliseconds.
    pub at: i64,
}

/// FTS5 MATCH expression for free text: each word becomes a quoted prefix term, all required.
/// `None` when the text has no word characters.
fn fts_match(q: &str) -> Option<String> {
    let terms: Vec<String> = q
        .split(|c: char| !c.is_alphanumeric())
        .filter(|w| !w.is_empty())
        .map(|w| format!("\"{w}\"*"))
        .collect();
    (!terms.is_empty()).then(|| terms.join(" "))
}

const MEMORY_COLS: &str = "m.id,m.scope,m.key,m.body,m.source_agent,m.updated_at,m.pinned,m.project,m.chat_id,m.thread_id,m.kind,m.is_global";
fn memory_row(r: &rusqlite::Row) -> Result<MemoryItem> {
    let project = r.get::<_, Option<String>>(7)?.filter(|p| !p.is_empty());
    let chat: Option<i64> = r.get(8)?;
    let thread: Option<i64> = r.get(9)?;
    // The order of [`seen_by`].
    let origin = if project.is_some() {
        NoteOrigin::Project
    } else if r.get::<_, i64>(11)? != 0 {
        NoteOrigin::Global
    } else if chat.is_some() || thread.is_some() {
        NoteOrigin::Chat
    } else {
        NoteOrigin::BeforeWorkspaces
    };
    Ok(MemoryItem {
        id: r.get(0)?,
        scope: r.get(1)?,
        key: r.get(2)?,
        body: r.get(3)?,
        source_agent: r.get(4)?,
        updated_at: r.get(5)?,
        pinned: r.get::<_, i64>(6)? != 0,
        project,
        chat,
        thread,
        kind: NoteKind::parse(&r.get::<_, String>(10)?),
        origin,
    })
}

/// The `app_kv` key that says `thread`'s current run is one another of the person's computers placed in a folder here
/// (New on another computer): each start of its agent checks that folder is one this computer still shares. It goes
/// with its thread ([`Store::discard_thread`]), so a thread given the same id later never inherits it.
pub fn placed_run_key(thread: i64) -> String {
    format!("placed_run:{thread}")
}

/// The linked computer thread `thread` runs on (Run here, New on another computer): its key; empty is this computer.
pub fn run_on_key(thread: i64) -> String {
    format!("run_on:{thread}")
}

/// The folder thread `thread` was started in on a linked computer: that computer's key and the path there,
/// tab-separated. A path on that computer: this computer never reads it.
pub fn run_on_folder_key(thread: i64) -> String {
    format!("run_on_folder:{thread}")
}

/// The repository that folder is a checkout of, as that computer reported it (`git:host/owner/repo`).
pub fn run_on_repo_key(thread: i64) -> String {
    format!("run_on_repo:{thread}")
}

/// Where a thread started on a linked computer works there ([`run_on_folder_key`]).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RunOnProject {
    /// That computer's key.
    pub device: String,
    /// The folder there.
    pub folder: String,
    /// Its project key: the repository that computer reported, else the folder's path hash. Never read from this
    /// computer's disk.
    pub project: String,
}

pub(crate) fn run_on_project_in(c: &Connection, thread: i64) -> Result<Option<RunOnProject>> {
    let kv = |key: String| -> Result<Option<String>> {
        c.prepare_cached("SELECT value FROM app_kv WHERE key=?1")?
            .query_row([key], |r| r.get(0))
            .optional()
    };
    let Some((device, folder)) = kv(run_on_folder_key(thread))?.and_then(|v| {
        v.split_once('\t')
            .map(|(k, f)| (k.to_string(), f.to_string()))
    }) else {
        return Ok(None);
    };
    let project = (kv(run_on_repo_key(thread))?)
        .filter(|r| r.starts_with("git:"))
        .unwrap_or_else(|| crate::memlayers::path_key(&folder));
    Ok(Some(RunOnProject {
        device,
        folder,
        project,
    }))
}

/// A project folder as one comparable key: `\\?\` dropped, back slashes as forward slashes, no trailing slash, and on
/// Windows lower case (ASCII, as SQLite's `lower`). A turn's folder is resolved with `canonicalize` (on Windows
/// `\\?\C:\...`) while its thread, and the notes written in it, keep the folder as it was picked (`C:\...`): both are one
/// project. [`project_key_sql`] is the same in SQL.
pub fn project_key(folder: &str) -> String {
    let f = folder
        .strip_prefix(r"\\?\")
        .unwrap_or(folder)
        .replace('\\', "/");
    let f = f.trim_end_matches('/');
    if cfg!(windows) {
        f.to_ascii_lowercase()
    } else {
        f.to_string()
    }
}

/// [`project_key`] of the SQL text `col`.
pub(crate) fn project_key_sql(col: &str) -> String {
    let k = format!(
        r"rtrim(replace(CASE WHEN substr({col},1,4)='\\?\' THEN substr({col},5) ELSE {col} END,'\','/'),'/')"
    );
    if cfg!(windows) {
        format!("lower({k})")
    } else {
        k
    }
}

/// Who reads memory, as the SQL rule takes it: the [`project_key`] of the reader's folder and the reader's chat.
struct Reader {
    project: Option<String>,
    chat: Option<i64>,
}

impl Reader {
    fn of(tags: &MemoryTags) -> Reader {
        Reader {
            project: tags
                .project
                .as_deref()
                .map(project_key)
                .filter(|k| !k.is_empty()),
            chat: tags.chat,
        }
    }
}

/// The memory rule in SQL (slice 15) for a reader whose [`Reader`] fields are the parameters `?p` (project key, NULL: no
/// project) and `?c` (chat, NULL: none): a project's note only in that project, a global note everywhere, a chat's note
/// only in that chat. A note from before workspaces matches nothing. A turn's automatic recall
/// ([`Store::recall_for_reader`]) and a memory read ([`Store::recall_in_project`]) both use it.
fn seen_by(p: u8, c: u8) -> String {
    format!(
        "(CASE WHEN m.project<>'' THEN {}=?{p} WHEN m.is_global<>0 THEN 1 ELSE m.chat_id=?{c} END)",
        project_key_sql("m.project")
    )
}

/// [`seen_by`] when `?r` is set; with `?r` NULL every note (a list, not a reader).
fn seen_or_all(r: u8, p: u8, c: u8) -> String {
    format!("(?{r} IS NULL OR {})", seen_by(p, c))
}

/// Whether a note written with these tags is the person's global note: no project, no chat, no thread.
fn untagged(tags: &MemoryTags) -> bool {
    tags.project.as_deref().is_none_or(str::is_empty)
        && tags.chat.is_none()
        && tags.thread.is_none()
}

/// What a memory upsert sets on a note already under its scope, project and key besides its text: a write with tags moves
/// the note to them (its chat, thread and whether it is global); one with no tag is a save again and leaves them as they
/// are, so an edit or an Undo never turns a chat's note, or one from before workspaces, into a global note (polish 3).
fn moves_to(tags: &MemoryTags) -> &'static str {
    if untagged(tags) {
        ""
    } else {
        ", chat_id=excluded.chat_id, thread_id=excluded.thread_id, is_global=excluded.is_global"
    }
}

/// The one note a call that names a scope and key but no project addresses, now that a key is unique per scope and
/// project: the global note, or, when there is none, the only note with that key. A key two projects hold and no
/// global note: none (name the project with the `_in` form).
const SCOPE_KEY_NOTE: &str = "(SELECT id FROM memory WHERE scope=?1 AND key=?2 AND (project='' OR (SELECT count(*) FROM memory WHERE scope=?1 AND key=?2)=1) ORDER BY project<>'' LIMIT 1)";

/// The `updated_at` a memory upsert sets: the note's time moves only when its text changes. A rewrite with the same
/// text (an agent restating what it knows) is not news: it must not make the note "recent" and move the turn's memory
/// block ([`crate::recall`]).
const SAME_TEXT_KEEPS_TIME: &str =
    "updated_at=CASE WHEN body=excluded.body THEN updated_at ELSE excluded.updated_at END";

/// The `aliases` a memory upsert leaves: the same text keeps them, new text clears them (they were the other words for
/// the old text; ticket 60). An agent's own aliases are set after the upsert ([`Store::remember_agent_note_aliased`]).
const SAME_TEXT_KEEPS_ALIASES: &str =
    "aliases=CASE WHEN body=excluded.body THEN aliases ELSE '' END";

/// Who archived a thread. A finished sub-thread was archived with no one asking, so every archive
/// now says who did it, in the store (`archive_log`, [`Store::archive_sources`]) and on the app's `thread://archived`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ArchiveSource {
    /// The idle sweep (`team::sweep_idle`): a finished side thread idle for the saved minutes.
    Sweep,
    /// A lead's `thread_archive` tool.
    Tool,
    /// The person: the sidebar's Archive, its Undo, or Settings' restore.
    Menu,
}

impl ArchiveSource {
    /// The word the log and the event carry: "sweep", "mcp" or "menu".
    pub fn word(self) -> &'static str {
        match self {
            ArchiveSource::Sweep => "sweep",
            ArchiveSource::Tool => "mcp",
            ArchiveSource::Menu => "menu",
        }
    }
}

/// A local continuation points into the original transcript. No prompt, output or account is copied.
#[derive(Debug, PartialEq, Eq)]
pub struct RunCheckpoint {
    pub run: String,
    pub prompt: i64,
    pub last: i64,
    pub completed: Option<i64>,
    pub side: crate::context_handoff::Side,
    pub project: String,
    pub work: String,
}

/// A streamed text batch that another writer on the same store must commit before its own message.
pub trait PendingText: Send + Sync {
    fn write(&self, store: &Store, thread_id: i64) -> Result<()>;
}

pub struct Store {
    pub(crate) conn: Connection,
    /// Per-thread JSONL run log beside the database (`{parent}/runlogs`). `None` for an in-memory store.
    pub(crate) runlog: Option<std::path::PathBuf>,
    /// Told after a chat-screen write ([`crate::changes`]); `None` until a shell sets one.
    pub(crate) hook: Option<crate::changes::ChangeHook>,
    /// Coalesces [`crate::changes::Change::Messages`] over a stream.
    pub(crate) message_tell: crate::changes::MessageTell,
    pub(crate) pending_text:
        std::cell::RefCell<std::collections::HashMap<i64, std::sync::Weak<dyn PendingText>>>,
    /// Automation run ids this process's workers own in this store; shared so a worker token can
    /// release its run without the store lock.
    pub(crate) workers: std::sync::Arc<crate::sync::Mutex<std::collections::HashSet<i64>>>,
    /// The run this store serves shows its own steps in the thread its tools act in ([`threadtools::ENV_STEPS_HERE`]).
    ///
    /// [`threadtools::ENV_STEPS_HERE`]: crate::threadtools::ENV_STEPS_HERE
    pub(crate) steps_here: bool,
    /// When true (default in standalone core tests), local threads backfill into sync oplogs automatically.
    /// Peer mode sets this to false so linked machines do not duplicate local threads unasked.
    pub(crate) auto_thread_backfill: bool,
    /// Where connector launch specs are kept ([`crate::connectors::Spec`]): `None` is this process's credential store
    /// ([`crate::connectors::use_keychain`]); an in-memory store has a map of its own.
    pub(crate) specs: Option<std::sync::Arc<dyn crate::connectors::Secrets + Send + Sync>>,
}

/// Who made artifact `a` (a row of `artifacts a`), as two columns: the member that posted last before it was made (a
/// Pilot's name), then the agent its turn ran on (the turn's "who" marker). The thread's agent stands in for neither.
macro_rules! output_by {
    () => {
        "(SELECT COALESCE(cm.name, m.author) FROM messages m LEFT JOIN chat_members cm ON cm.chat_id='n'||m.thread_id AND cm.id=m.author
             WHERE m.thread_id=a.thread_id AND m.role='assistant' AND m.author IS NOT NULL AND m.created_at<=a.created_at ORDER BY m.id DESC LIMIT 1),
            (SELECT json_extract(w.body,'$.agent') FROM messages w
             WHERE w.thread_id=a.thread_id AND w.kind='who' AND w.created_at<=a.created_at
               AND json_extract(w.body,'$.agent') NOT LIKE 'tm:%'
               AND NOT EXISTS (SELECT 1 FROM messages u WHERE u.thread_id=w.thread_id AND u.role='user' AND u.id>w.id AND u.created_at<=a.created_at)
             ORDER BY w.id DESC LIMIT 1)"
    };
}

pub(crate) fn now() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}

/// The columns of the `memory` table as schema 12 writes it: a key is unique per scope and project, and the empty project
/// is no project. `is_global` (schema 24) marks a note of no project the person keeps for every agent; one of no
/// project, chat or thread without it is from before workspaces ([`NoteOrigin`]). A macro, so the table [`SCHEMA`]
/// makes and the one the version 12 step rebuilds an older table into are the same text.
macro_rules! memory_columns {
    () => {
        "id INTEGER PRIMARY KEY, scope TEXT NOT NULL, key TEXT NOT NULL, body TEXT NOT NULL,
  source_agent TEXT NOT NULL DEFAULT '', updated_at INTEGER NOT NULL, pinned INTEGER NOT NULL DEFAULT 0,
  project TEXT NOT NULL DEFAULT '', chat_id INTEGER, thread_id INTEGER, kind TEXT NOT NULL DEFAULT '',
  is_global INTEGER NOT NULL DEFAULT 0, aliases TEXT NOT NULL DEFAULT '',
  UNIQUE(scope, project, key)"
    };
}

const SCHEMA: &str = concat!(
    r#"
PRAGMA journal_mode=WAL;
PRAGMA synchronous=NORMAL;
PRAGMA foreign_keys=ON;
CREATE TABLE IF NOT EXISTS threads(
  id INTEGER PRIMARY KEY, title TEXT NOT NULL, agent TEXT NOT NULL, status TEXT NOT NULL DEFAULT 'idle',
  parent_id INTEGER REFERENCES threads(id), created_at INTEGER NOT NULL, updated_at INTEGER NOT NULL);
CREATE INDEX IF NOT EXISTS threads_parent ON threads(parent_id);
CREATE TABLE IF NOT EXISTS sync_waiting_parent(child INTEGER PRIMARY KEY REFERENCES threads(id) ON DELETE CASCADE, parent TEXT NOT NULL);
CREATE INDEX IF NOT EXISTS sync_waiting_parent_uid ON sync_waiting_parent(parent);
-- A receipt survives manual discard. Undo checks the vendor key too, since thread ids can be reused.
CREATE TABLE IF NOT EXISTS import_receipts(
  key TEXT PRIMARY KEY, batch TEXT NOT NULL, file_key TEXT NOT NULL, thread INTEGER NOT NULL,
  project TEXT NOT NULL, created_project INTEGER, at INTEGER NOT NULL);
CREATE INDEX IF NOT EXISTS import_batch ON import_receipts(batch);
CREATE TABLE IF NOT EXISTS messages(
  id INTEGER PRIMARY KEY, thread_id INTEGER NOT NULL REFERENCES threads(id) ON DELETE CASCADE,
  role TEXT NOT NULL, kind TEXT NOT NULL, body TEXT NOT NULL, created_at INTEGER NOT NULL, uid TEXT);
CREATE INDEX IF NOT EXISTS messages_thread ON messages(thread_id, id);
-- The room preview looks up the latest text even when the new row is a tool step.
CREATE INDEX IF NOT EXISTS messages_thread_text ON messages(thread_id, id) WHERE kind='text';
CREATE INDEX IF NOT EXISTS messages_teammate ON messages(thread_id, id) WHERE kind='teammate';
CREATE INDEX IF NOT EXISTS messages_handoff ON messages(created_at) WHERE kind='handoff';
CREATE TABLE IF NOT EXISTS session_folders(
  thread_id INTEGER PRIMARY KEY REFERENCES threads(id) ON DELETE CASCADE, folder TEXT NOT NULL);
CREATE TABLE IF NOT EXISTS run_messages(
  run_id TEXT NOT NULL, thread_id INTEGER NOT NULL REFERENCES threads(id) ON DELETE CASCADE,
  msg_id INTEGER NOT NULL REFERENCES messages(id) ON DELETE CASCADE,
  PRIMARY KEY(run_id, thread_id, msg_id));
CREATE INDEX IF NOT EXISTS run_messages_thread ON run_messages(thread_id, run_id, msg_id);
-- A row's run by the row's id (the reply binding's triggers, `reply_uid_of`, the sweep's fold): without it each lookup
-- read the whole table, once per streamed piece. Older stores gain it on open.
CREATE INDEX IF NOT EXISTS run_messages_msg ON run_messages(msg_id, run_id);
-- Discard grants inferred from text by earlier builds. They have no proof of a picker selection.
DROP TABLE IF EXISTS thread_mentions;
CREATE TABLE IF NOT EXISTS thread_chips(
  thread_id INTEGER NOT NULL REFERENCES threads(id) ON DELETE CASCADE,
  thread_uid TEXT NOT NULL REFERENCES rooms(room_uid) ON DELETE CASCADE,
  msg_id INTEGER NOT NULL REFERENCES messages(id) ON DELETE CASCADE,
  PRIMARY KEY(thread_id, thread_uid, msg_id));
CREATE INDEX IF NOT EXISTS thread_chips_target ON thread_chips(thread_uid);
CREATE INDEX IF NOT EXISTS thread_chips_msg ON thread_chips(msg_id);
CREATE TRIGGER IF NOT EXISTS run_messages_thread_guard BEFORE INSERT ON run_messages
WHEN NOT EXISTS(SELECT 1 FROM messages WHERE id=NEW.msg_id AND thread_id=NEW.thread_id)
BEGIN SELECT RAISE(ABORT, 'run message thread mismatch'); END;
CREATE TABLE IF NOT EXISTS run_checkpoints(
  thread_id INTEGER PRIMARY KEY REFERENCES threads(id) ON DELETE CASCADE,
  run TEXT NOT NULL, prompt INTEGER NOT NULL REFERENCES messages(id) ON DELETE CASCADE,
  last INTEGER NOT NULL, completed INTEGER, agent TEXT NOT NULL, model TEXT NOT NULL,
  effort TEXT, project TEXT NOT NULL, work TEXT NOT NULL);
CREATE TABLE IF NOT EXISTS remote_tasks(
  task_id TEXT PRIMARY KEY, thread_id INTEGER NOT NULL REFERENCES threads(id) ON DELETE CASCADE,
  parent_id INTEGER NOT NULL REFERENCES threads(id) ON DELETE CASCADE, agent TEXT NOT NULL, title TEXT NOT NULL,
  state TEXT NOT NULL CHECK(state IN ('pending','completed','failed','unknown')),
  created_at INTEGER NOT NULL, updated_at INTEGER NOT NULL, terminal_outcome TEXT,
  peer_key TEXT, chat_id TEXT, run_id TEXT, message_id TEXT);
CREATE TABLE IF NOT EXISTS memory("#,
    memory_columns!(),
    r#");
CREATE TABLE IF NOT EXISTS recalls(
  thread_id INTEGER NOT NULL REFERENCES threads(id) ON DELETE CASCADE, turn_at INTEGER NOT NULL, memory_id INTEGER NOT NULL,
  why TEXT NOT NULL, packed INTEGER NOT NULL DEFAULT 1, rank INTEGER NOT NULL, PRIMARY KEY(thread_id, turn_at, memory_id));
CREATE TABLE IF NOT EXISTS recall_cursors(
  thread_id INTEGER PRIMARY KEY REFERENCES threads(id) ON DELETE CASCADE, cursor TEXT NOT NULL, updated_at INTEGER NOT NULL);
CREATE TABLE IF NOT EXISTS turn_digests(
  thread_id INTEGER NOT NULL REFERENCES threads(id) ON DELETE CASCADE, turn INTEGER NOT NULL, first_msg INTEGER NOT NULL,
  line TEXT NOT NULL, created_at INTEGER NOT NULL, PRIMARY KEY(thread_id, first_msg));
CREATE TABLE IF NOT EXISTS idle_briefs(
  thread_id INTEGER PRIMARY KEY REFERENCES threads(id) ON DELETE CASCADE,
  last_msg INTEGER NOT NULL, budget INTEGER NOT NULL, brief TEXT NOT NULL);
CREATE TRIGGER IF NOT EXISTS brief_edit AFTER UPDATE OF body,role,kind,thread_id ON messages
BEGIN DELETE FROM idle_briefs WHERE thread_id IN (OLD.thread_id,NEW.thread_id); END;
CREATE TRIGGER IF NOT EXISTS brief_delete AFTER DELETE ON messages
BEGIN DELETE FROM idle_briefs WHERE thread_id=OLD.thread_id; END;
CREATE TABLE IF NOT EXISTS usage(
  agent TEXT NOT NULL, day TEXT NOT NULL, runs INTEGER NOT NULL DEFAULT 0, input_tokens INTEGER NOT NULL DEFAULT 0,
  output_tokens INTEGER NOT NULL DEFAULT 0, cache_read_tokens INTEGER NOT NULL DEFAULT 0,
  cache_creation_tokens INTEGER NOT NULL DEFAULT 0, PRIMARY KEY(agent, day));
CREATE TABLE IF NOT EXISTS artifacts(
  id INTEGER PRIMARY KEY, thread_id INTEGER NOT NULL REFERENCES threads(id) ON DELETE CASCADE, key TEXT NOT NULL,
  version INTEGER NOT NULL, title TEXT NOT NULL, path TEXT NOT NULL DEFAULT '', kind TEXT NOT NULL, language TEXT NOT NULL,
  content TEXT NOT NULL, added INTEGER NOT NULL DEFAULT 0, removed INTEGER NOT NULL DEFAULT 0, created_at INTEGER NOT NULL,
  size INTEGER NOT NULL DEFAULT 0, sha256 TEXT NOT NULL DEFAULT '', truncated INTEGER NOT NULL DEFAULT 0,
  UNIQUE(thread_id, key, version));
CREATE TABLE IF NOT EXISTS run_artifacts(
  run_id TEXT NOT NULL, thread_id INTEGER NOT NULL REFERENCES threads(id) ON DELETE CASCADE,
  artifact_id INTEGER NOT NULL REFERENCES artifacts(id) ON DELETE CASCADE,
  PRIMARY KEY(run_id, thread_id, artifact_id));
CREATE INDEX IF NOT EXISTS run_artifacts_thread ON run_artifacts(thread_id, run_id, artifact_id);
CREATE INDEX IF NOT EXISTS run_artifacts_item ON run_artifacts(thread_id, artifact_id, run_id);
CREATE INDEX IF NOT EXISTS messages_prompt_time ON messages(thread_id, created_at, id) WHERE role='user' AND kind='text';
CREATE TRIGGER IF NOT EXISTS run_artifacts_thread_guard BEFORE INSERT ON run_artifacts
WHEN NOT EXISTS(SELECT 1 FROM artifacts WHERE id=NEW.artifact_id AND thread_id=NEW.thread_id)
BEGIN SELECT RAISE(ABORT, 'run artifact thread mismatch'); END;
CREATE TABLE IF NOT EXISTS approval_rules(rule TEXT PRIMARY KEY, created_at INTEGER NOT NULL);
CREATE TABLE IF NOT EXISTS shared_docs(
  uid TEXT PRIMARY KEY, chat TEXT NOT NULL, title TEXT NOT NULL, kind TEXT NOT NULL, state BLOB NOT NULL,
  text TEXT NOT NULL, updated_at INTEGER NOT NULL);
CREATE INDEX IF NOT EXISTS shared_docs_chat ON shared_docs(chat, updated_at);
CREATE TABLE IF NOT EXISTS shared_docs_unsent(uid TEXT PRIMARY KEY);
CREATE TABLE IF NOT EXISTS project_settings(
  project TEXT PRIMARY KEY, failover INTEGER NOT NULL DEFAULT 0, updated_at INTEGER NOT NULL, failover_order TEXT);

CREATE TABLE IF NOT EXISTS chats(id TEXT PRIMARY KEY, title TEXT NOT NULL, created_at INTEGER NOT NULL);
CREATE TABLE IF NOT EXISTS chat_members(
  chat_id TEXT NOT NULL REFERENCES chats(id) ON DELETE CASCADE, id TEXT NOT NULL, kind TEXT NOT NULL, name TEXT NOT NULL,
  agent TEXT, origin_how TEXT, origin_member TEXT, added_at INTEGER NOT NULL, account TEXT,
  PRIMARY KEY(chat_id, id));
CREATE TABLE IF NOT EXISTS chat_invites(
  chat_id TEXT NOT NULL REFERENCES chats(id) ON DELETE CASCADE, member_id TEXT NOT NULL, name TEXT NOT NULL,
  invited_by TEXT NOT NULL, state TEXT NOT NULL DEFAULT 'pending', created_at INTEGER NOT NULL, sent_at INTEGER NOT NULL,
  sends INTEGER NOT NULL DEFAULT 1, decided_at INTEGER, PRIMARY KEY(chat_id, member_id));
CREATE TABLE IF NOT EXISTS chat_roles(
  chat_id TEXT NOT NULL REFERENCES chats(id) ON DELETE CASCADE, member_id TEXT NOT NULL, role TEXT NOT NULL,
  PRIMARY KEY(chat_id, member_id));
CREATE TABLE IF NOT EXISTS chat_usage(
  chat_id TEXT NOT NULL REFERENCES chats(id) ON DELETE CASCADE, billed_to TEXT NOT NULL, agent_member TEXT NOT NULL,
  day TEXT NOT NULL, runs INTEGER NOT NULL DEFAULT 0, input_tokens INTEGER NOT NULL DEFAULT 0,
  output_tokens INTEGER NOT NULL DEFAULT 0, cache_read_tokens INTEGER NOT NULL DEFAULT 0,
  account TEXT NOT NULL DEFAULT '',
  PRIMARY KEY(chat_id, billed_to, agent_member, day));
CREATE TABLE IF NOT EXISTS control_items(
  project TEXT NOT NULL, id TEXT NOT NULL, kind TEXT NOT NULL, name TEXT NOT NULL, detail TEXT NOT NULL DEFAULT '',
  agent TEXT NOT NULL DEFAULT '', enabled INTEGER NOT NULL DEFAULT 1, data TEXT NOT NULL DEFAULT '{}',
  created_at INTEGER NOT NULL, updated_at INTEGER NOT NULL, PRIMARY KEY(project, id));
CREATE TABLE IF NOT EXISTS automation_runs(
  id INTEGER PRIMARY KEY, project TEXT NOT NULL, automation_id TEXT NOT NULL, occurrence_id TEXT NOT NULL,
  scheduled_at INTEGER NOT NULL, status TEXT NOT NULL, lease_until INTEGER, started_at INTEGER NOT NULL,
  ended_at INTEGER, thread_id INTEGER, note TEXT NOT NULL DEFAULT '', item_updated_at INTEGER NOT NULL DEFAULT 0,
  item_data TEXT NOT NULL DEFAULT '{}',
  UNIQUE(project, automation_id, occurrence_id));
CREATE INDEX IF NOT EXISTS automation_runs_status ON automation_runs(status, lease_until);
CREATE INDEX IF NOT EXISTS automation_runs_item ON automation_runs(project, automation_id, id DESC);
-- The item's run bookkeeping (scheduler::RUN_BOOKKEEPING_KEYS): the newest adjudicated occurrence,
-- its outcome and its thread. Written on every terminal transition so no settle path can forget it.
CREATE TRIGGER IF NOT EXISTS automation_run_settled_insert AFTER INSERT ON automation_runs
WHEN NEW.status IN ('completed','failed','stopped','skipped') BEGIN
  UPDATE control_items SET data=CASE WHEN NEW.scheduled_at>=coalesce(json_extract(data,'$.last_run_at'),0)
    THEN json_set(data,'$.last_run_at',NEW.scheduled_at,'$.last_status',NEW.status,
      '$.last_thread',coalesce(NEW.thread_id,json_extract(data,'$.last_thread')))
    ELSE data END
  WHERE project=NEW.project AND id=NEW.automation_id AND kind='automation' AND json_valid(data);
END;
CREATE TRIGGER IF NOT EXISTS automation_run_settled_update AFTER UPDATE OF status ON automation_runs
WHEN OLD.status<>NEW.status AND NEW.status IN ('completed','failed','stopped','skipped') BEGIN
  UPDATE control_items SET data=CASE WHEN NEW.scheduled_at>=coalesce(json_extract(data,'$.last_run_at'),0)
    THEN json_set(data,'$.last_run_at',NEW.scheduled_at,'$.last_status',NEW.status,
      '$.last_thread',coalesce(NEW.thread_id,json_extract(data,'$.last_thread')))
    ELSE data END
  WHERE project=NEW.project AND id=NEW.automation_id AND kind='automation' AND json_valid(data);
END;
CREATE TABLE IF NOT EXISTS gates(
  project TEXT NOT NULL, id TEXT NOT NULL, name TEXT NOT NULL, event TEXT NOT NULL, branch TEXT NOT NULL,
  command TEXT NOT NULL, timeout_secs INTEGER NOT NULL DEFAULT 120, blocking INTEGER NOT NULL DEFAULT 1,
  enabled INTEGER NOT NULL DEFAULT 1, run_on_settle INTEGER NOT NULL DEFAULT 0,
  created_at INTEGER NOT NULL, updated_at INTEGER NOT NULL, PRIMARY KEY(project, id));
CREATE TABLE IF NOT EXISTS gate_runs(
  id INTEGER PRIMARY KEY, project TEXT NOT NULL, gate_id TEXT NOT NULL, gate_name TEXT NOT NULL, event TEXT NOT NULL,
  branch TEXT NOT NULL, sha TEXT NOT NULL DEFAULT '', command TEXT NOT NULL, exit_code INTEGER, outcome TEXT NOT NULL,
  blocked INTEGER NOT NULL DEFAULT 0, duration_ms INTEGER NOT NULL DEFAULT 0, output TEXT NOT NULL DEFAULT '',
  source TEXT NOT NULL DEFAULT 'hook', at INTEGER NOT NULL);
CREATE INDEX IF NOT EXISTS gate_runs_project ON gate_runs(project, at DESC);
CREATE TABLE IF NOT EXISTS settle_summaries(
  thread_id INTEGER NOT NULL REFERENCES threads(id) ON DELETE CASCADE, run_id TEXT NOT NULL,
  body TEXT NOT NULL, created_at INTEGER NOT NULL, PRIMARY KEY(thread_id, run_id));
CREATE INDEX IF NOT EXISTS settle_summaries_thread ON settle_summaries(thread_id, created_at DESC);
CREATE TABLE IF NOT EXISTS thread_spend(
  thread_id INTEGER PRIMARY KEY REFERENCES threads(id) ON DELETE CASCADE, input_tokens INTEGER NOT NULL DEFAULT 0,
  output_tokens INTEGER NOT NULL DEFAULT 0, cost_micro_usd INTEGER, updated_at INTEGER NOT NULL);
CREATE TABLE IF NOT EXISTS usage_events(
  id INTEGER PRIMARY KEY, run_id TEXT, thread_id INTEGER NOT NULL REFERENCES threads(id) ON DELETE CASCADE,
  ts INTEGER NOT NULL, cost_micro_usd INTEGER);
CREATE INDEX IF NOT EXISTS usage_events_run ON usage_events(run_id);
CREATE INDEX IF NOT EXISTS usage_events_thread ON usage_events(thread_id, ts);
CREATE TABLE IF NOT EXISTS proof_steps(
  thread_id INTEGER NOT NULL REFERENCES threads(id) ON DELETE CASCADE, msg_id INTEGER NOT NULL, doc TEXT NOT NULL DEFAULT '',
  tool_id TEXT, agent TEXT NOT NULL DEFAULT '', model TEXT NOT NULL DEFAULT '', exit_code INTEGER, output_sha256 TEXT,
  duration_ms INTEGER, output_bytes INTEGER, output TEXT, stored_sha256 TEXT, cut INTEGER NOT NULL DEFAULT 0,
  at INTEGER NOT NULL, PRIMARY KEY(thread_id, msg_id));
CREATE INDEX IF NOT EXISTS proof_steps_doc ON proof_steps(thread_id, doc);
CREATE TABLE IF NOT EXISTS handoffs(
  id INTEGER PRIMARY KEY, from_thread INTEGER NOT NULL, to_thread INTEGER NOT NULL REFERENCES threads(id) ON DELETE CASCADE,
  stage TEXT NOT NULL DEFAULT '', body TEXT NOT NULL, depth INTEGER NOT NULL DEFAULT 0,
  state TEXT NOT NULL DEFAULT 'pending', claim TEXT, claimed_at INTEGER, created_at INTEGER NOT NULL, delivered_at INTEGER);
CREATE INDEX IF NOT EXISTS handoffs_to ON handoffs(to_thread, state, id);
CREATE TABLE IF NOT EXISTS handoff_stages(
  root INTEGER NOT NULL, stage TEXT NOT NULL, owner INTEGER NOT NULL, PRIMARY KEY(root, stage));
CREATE TABLE IF NOT EXISTS drafts(route TEXT PRIMARY KEY, body TEXT NOT NULL, updated_at INTEGER NOT NULL);
CREATE TABLE IF NOT EXISTS run_steps(
  thread_id INTEGER NOT NULL REFERENCES threads(id) ON DELETE CASCADE, key TEXT NOT NULL, run_id TEXT NOT NULL,
  result TEXT, at INTEGER NOT NULL, PRIMARY KEY(thread_id, key));
CREATE TABLE IF NOT EXISTS teammates(id TEXT PRIMARY KEY, profile TEXT NOT NULL, created_at INTEGER NOT NULL, updated_at INTEGER NOT NULL);
CREATE TABLE IF NOT EXISTS routine_runs(
  id INTEGER PRIMARY KEY, teammate TEXT NOT NULL, trigger TEXT NOT NULL, status TEXT NOT NULL, thread_id INTEGER,
  note TEXT NOT NULL DEFAULT '', started_at INTEGER NOT NULL, ended_at INTEGER, rev TEXT);
CREATE INDEX IF NOT EXISTS routine_runs_teammate ON routine_runs(teammate, id DESC);
-- A routine keeps its newest 50 ended runs (`teammates::ROUTINE_RUNS_KEPT`), pruned whenever one ends.
CREATE TRIGGER IF NOT EXISTS routine_runs_kept AFTER UPDATE OF ended_at ON routine_runs WHEN new.ended_at IS NOT NULL
BEGIN DELETE FROM routine_runs WHERE teammate=new.teammate AND ended_at IS NOT NULL AND id NOT IN (
  SELECT id FROM routine_runs WHERE teammate=new.teammate AND ended_at IS NOT NULL ORDER BY id DESC LIMIT 50); END;
CREATE TRIGGER IF NOT EXISTS routine_runs_kept_ended AFTER INSERT ON routine_runs WHEN new.ended_at IS NOT NULL
BEGIN DELETE FROM routine_runs WHERE teammate=new.teammate AND ended_at IS NOT NULL AND id NOT IN (
  SELECT id FROM routine_runs WHERE teammate=new.teammate AND ended_at IS NOT NULL ORDER BY id DESC LIMIT 50); END;
CREATE TABLE IF NOT EXISTS code_reviews(
  thread_id INTEGER PRIMARY KEY REFERENCES threads(id) ON DELETE CASCADE, findings TEXT NOT NULL);
CREATE TABLE IF NOT EXISTS app_kv(key TEXT PRIMARY KEY, value TEXT NOT NULL);
-- The uid a message written here is logged under, bound when it is written (a streamed reply's to its first row), so
-- its live event carries it before the log takes it (`memlayers::oplog::THREADS_SCHEMA` binds it, a reply's fold moves
-- it onto the kept row, `msg_logged` spends it).
CREATE TABLE IF NOT EXISTS sync_msg_uid(msg_id INTEGER PRIMARY KEY, uid TEXT NOT NULL);
-- 1132: `messages.id` has no AUTOINCREMENT, so deleting the newest rows lets the next insert reuse an id at or below
-- the search mark (`search::MARK`). Such a delete lowers the mark to the highest id left: nothing is indexed twice.
CREATE TRIGGER IF NOT EXISTS search_mark_follows_delete AFTER DELETE ON messages
WHEN OLD.id >= (SELECT CAST(value AS INTEGER) FROM app_kv WHERE key='search.messages')
BEGIN UPDATE app_kv SET value=MIN(CAST(value AS INTEGER), (SELECT COALESCE(MAX(id), 0) FROM messages))
  WHERE key='search.messages'; END;
CREATE TABLE IF NOT EXISTS held_approvals(
  id INTEGER PRIMARY KEY, ask_id TEXT NOT NULL, run_id TEXT NOT NULL, thread_id INTEGER, teammate TEXT NOT NULL DEFAULT '',
  tool TEXT NOT NULL, label TEXT NOT NULL, input TEXT NOT NULL DEFAULT 'null', asked_at INTEGER NOT NULL,
  deadline INTEGER NOT NULL, live INTEGER NOT NULL DEFAULT 1, state TEXT NOT NULL DEFAULT 'pending', decided_at INTEGER);
CREATE INDEX IF NOT EXISTS held_approvals_state ON held_approvals(state, id);
CREATE TABLE IF NOT EXISTS connectors(id TEXT PRIMARY KEY, profile TEXT NOT NULL, created_at INTEGER NOT NULL, updated_at INTEGER NOT NULL);
CREATE TABLE IF NOT EXISTS teammate_memory(
  id INTEGER PRIMARY KEY, teammate TEXT NOT NULL, scope TEXT NOT NULL, text TEXT NOT NULL, source_chat INTEGER,
  uses INTEGER NOT NULL DEFAULT 0, created_at INTEGER NOT NULL, updated_at INTEGER NOT NULL);
CREATE INDEX IF NOT EXISTS teammate_memory_mate ON teammate_memory(teammate, scope);
CREATE TABLE IF NOT EXISTS project_members(
  project TEXT NOT NULL, member_id TEXT NOT NULL, name TEXT NOT NULL, role TEXT NOT NULL, invited_by TEXT,
  joined_at INTEGER NOT NULL, PRIMARY KEY(project, member_id));
CREATE TABLE IF NOT EXISTS invite_links(
  code TEXT PRIMARY KEY, project TEXT NOT NULL, role TEXT NOT NULL, invited_by TEXT NOT NULL, max_uses INTEGER NOT NULL,
  uses INTEGER NOT NULL DEFAULT 0, state TEXT NOT NULL DEFAULT 'open', created_at INTEGER NOT NULL, expires_at INTEGER NOT NULL);
CREATE INDEX IF NOT EXISTS invite_links_project ON invite_links(project);
CREATE TABLE IF NOT EXISTS project_invites(
  code TEXT PRIMARY KEY, project TEXT NOT NULL, invitee TEXT NOT NULL, role TEXT NOT NULL, invited_by TEXT NOT NULL,
  state TEXT NOT NULL DEFAULT 'pending', created_at INTEGER NOT NULL, expires_at INTEGER NOT NULL, accepted_by TEXT,
  decided_at INTEGER);
CREATE INDEX IF NOT EXISTS project_invites_project ON project_invites(project, state);
CREATE TABLE IF NOT EXISTS shared_agents(
  project TEXT NOT NULL, owner TEXT NOT NULL, teammate_id TEXT NOT NULL, profile TEXT NOT NULL, shared_at INTEGER NOT NULL,
  PRIMARY KEY(project, owner, teammate_id));
CREATE TABLE IF NOT EXISTS workspaces(id TEXT PRIMARY KEY, name TEXT NOT NULL, created_at INTEGER NOT NULL, icon_id TEXT NOT NULL DEFAULT 'initial');
CREATE TABLE IF NOT EXISTS workspace_projects(workspace TEXT NOT NULL, project TEXT NOT NULL, linked_at INTEGER NOT NULL, PRIMARY KEY(workspace, project));
CREATE INDEX IF NOT EXISTS workspace_projects_project ON workspace_projects(project);
CREATE TABLE IF NOT EXISTS workspace_repos(workspace TEXT NOT NULL, repo TEXT NOT NULL, linked_at INTEGER NOT NULL, PRIMARY KEY(workspace, repo));
CREATE INDEX IF NOT EXISTS workspace_repos_repo ON workspace_repos(repo);
CREATE TABLE IF NOT EXISTS workspace_links(workspace TEXT NOT NULL, other TEXT NOT NULL, linked_at INTEGER NOT NULL, PRIMARY KEY(workspace, other));
CREATE TABLE IF NOT EXISTS workspace_teams(workspace TEXT PRIMARY KEY, team TEXT NOT NULL UNIQUE, joined INTEGER NOT NULL);
CREATE TABLE IF NOT EXISTS workspace_policies(workspace TEXT PRIMARY KEY, policy TEXT NOT NULL, updated_at INTEGER NOT NULL);
CREATE TABLE IF NOT EXISTS project_policies(folder TEXT PRIMARY KEY, policy TEXT NOT NULL, updated_at INTEGER NOT NULL);
CREATE TABLE IF NOT EXISTS archive_log(id INTEGER PRIMARY KEY, thread_id INTEGER NOT NULL, source TEXT NOT NULL, at INTEGER NOT NULL);
CREATE TABLE IF NOT EXISTS contacts(id TEXT PRIMARY KEY, name TEXT NOT NULL, relay_box TEXT, "key" TEXT, added_at INTEGER NOT NULL);
CREATE TABLE IF NOT EXISTS canvas_items(
  id INTEGER PRIMARY KEY, project TEXT NOT NULL, kind TEXT NOT NULL, title TEXT NOT NULL, body TEXT NOT NULL DEFAULT '',
  preview TEXT NOT NULL DEFAULT '', position INTEGER NOT NULL, author TEXT NOT NULL DEFAULT 'me', hidden INTEGER NOT NULL DEFAULT 0,
  created_at INTEGER NOT NULL, updated_at INTEGER NOT NULL);
CREATE INDEX IF NOT EXISTS canvas_items_project ON canvas_items(project, hidden, position);
"#
);

/// Memory full-text index (external-content FTS5 over `memory`, kept in sync by triggers).
/// Applied when `user_version` is below 3; the rebuild indexes rows that predate the table.
const MEMORY_FTS: &str = r#"
CREATE VIRTUAL TABLE IF NOT EXISTS memory_fts USING fts5(key, body, content='memory', content_rowid='id');
CREATE TRIGGER IF NOT EXISTS memory_ai AFTER INSERT ON memory BEGIN
  INSERT INTO memory_fts(rowid,key,body) VALUES(new.id,new.key,new.body);
END;
CREATE TRIGGER IF NOT EXISTS memory_ad AFTER DELETE ON memory BEGIN
  INSERT INTO memory_fts(memory_fts,rowid,key,body) VALUES('delete',old.id,old.key,old.body);
END;
CREATE TRIGGER IF NOT EXISTS memory_au AFTER UPDATE ON memory BEGIN
  INSERT INTO memory_fts(memory_fts,rowid,key,body) VALUES('delete',old.id,old.key,old.body);
  INSERT INTO memory_fts(rowid,key,body) VALUES(new.id,new.key,new.body);
END;
INSERT INTO memory_fts(memory_fts) VALUES('rebuild');
PRAGMA user_version=3;
"#;

/// Applied when `user_version` is below 27 (ticket 59): the same index with the `porter unicode61` tokenizer, which
/// stems every token of a note and of a query ("deploys", "deploying" and "deployed" are one word). Changing a
/// tokenizer means making the table again, so the triggers and the table are dropped and the rebuild indexes every
/// note under the new rule. English only: porter is an English stemmer.
const MEMORY_FTS_PORTER: &str = r#"
DROP TRIGGER IF EXISTS memory_ai;
DROP TRIGGER IF EXISTS memory_ad;
DROP TRIGGER IF EXISTS memory_au;
DROP TABLE IF EXISTS memory_fts;
CREATE VIRTUAL TABLE memory_fts USING fts5(key, body, content='memory', content_rowid='id', tokenize='porter unicode61');
CREATE TRIGGER memory_ai AFTER INSERT ON memory BEGIN
  INSERT INTO memory_fts(rowid,key,body) VALUES(new.id,new.key,new.body);
END;
CREATE TRIGGER memory_ad AFTER DELETE ON memory BEGIN
  INSERT INTO memory_fts(memory_fts,rowid,key,body) VALUES('delete',old.id,old.key,old.body);
END;
CREATE TRIGGER memory_au AFTER UPDATE ON memory BEGIN
  INSERT INTO memory_fts(memory_fts,rowid,key,body) VALUES('delete',old.id,old.key,old.body);
  INSERT INTO memory_fts(rowid,key,body) VALUES(new.id,new.key,new.body);
END;
INSERT INTO memory_fts(memory_fts) VALUES('rebuild');
"#;

/// Applied when `user_version` is below 28 (ticket 60): `memory.aliases` joins the index as its third column, so a word an
/// agent gave a note as another way to find it matches the note. Same tokenizer, same triggers with the third column, and
/// a rebuild from `memory`. Only the table is made again; no note changes. `memory_history` takes the column too, so a
/// forgotten note is restored with its aliases.
const MEMORY_FTS_ALIASES: &str = r#"
DROP TRIGGER IF EXISTS memory_ai;
DROP TRIGGER IF EXISTS memory_ad;
DROP TRIGGER IF EXISTS memory_au;
DROP TABLE IF EXISTS memory_fts;
CREATE VIRTUAL TABLE memory_fts USING fts5(key, body, aliases, content='memory', content_rowid='id', tokenize='porter unicode61');
CREATE TRIGGER memory_ai AFTER INSERT ON memory BEGIN
  INSERT INTO memory_fts(rowid,key,body,aliases) VALUES(new.id,new.key,new.body,new.aliases);
END;
CREATE TRIGGER memory_ad AFTER DELETE ON memory BEGIN
  INSERT INTO memory_fts(memory_fts,rowid,key,body,aliases) VALUES('delete',old.id,old.key,old.body,old.aliases);
END;
CREATE TRIGGER memory_au AFTER UPDATE ON memory BEGIN
  INSERT INTO memory_fts(memory_fts,rowid,key,body,aliases) VALUES('delete',old.id,old.key,old.body,old.aliases);
  INSERT INTO memory_fts(rowid,key,body,aliases) VALUES(new.id,new.key,new.body,new.aliases);
END;
INSERT INTO memory_fts(memory_fts) VALUES('rebuild');
"#;

/// The rows forgotten notes leave behind (plan slice 6, factory ticket 6): every forget ([`Store::forget_where`]) copies
/// the whole row here, every column as it was, in the transaction that deletes it, so [`Store::restore_note`] puts the
/// very note back (its id, kind, author, time, pin and place). `op` is `forget` today; edits are not kept yet.
/// `restored_at` marks a row an Undo used. A new table only, so no schema version; no trigger, so a column of `memory`
/// can still be dropped or rebuilt by a later migration.
const MEMORY_HISTORY: &str = r#"
CREATE TABLE IF NOT EXISTS memory_history(
  hist_id INTEGER PRIMARY KEY, memory_id INTEGER NOT NULL, op TEXT NOT NULL, at INTEGER NOT NULL, restored_at INTEGER,
  scope TEXT NOT NULL, key TEXT NOT NULL, body TEXT NOT NULL, source_agent TEXT NOT NULL, updated_at INTEGER NOT NULL,
  pinned INTEGER NOT NULL, project TEXT NOT NULL, chat_id INTEGER, thread_id INTEGER, kind TEXT NOT NULL,
  is_global INTEGER NOT NULL, aliases TEXT NOT NULL DEFAULT '');
CREATE INDEX IF NOT EXISTS memory_history_note ON memory_history(memory_id, hist_id);
"#;
/// The columns of a note `memory_history` keeps, as `memory` and `memory_history` both name them.
const HISTORY_COLS: &str =
    "scope,key,body,source_agent,updated_at,pinned,project,chat_id,thread_id,kind,is_global,aliases";

/// The schema version this build writes. 5: thread kind and project, and the projects table. 6: the topic of a thread and of a group chat. 7: `threads.archived`. 8: `memory.project`. 9: `memory.chat_id` and `memory.thread_id` (D4 tags).
/// 10: project members, invites and shared AI teammates (D2), `messages.author` (who said it in a group chat), and
/// `threads.location` (local or cloud). 11: workspaces and contacts. 12: a memory key is unique per scope and project
/// (`memory.project` is the empty project for a global note). 13: `invite_links`, a link anyone can use a limited number of times.
/// 17: durable linked-computer child task associations and terminal receipts. 18: opt-in settle checks and summaries.
/// 19: run-scoped message and artifact associations; legacy rows are intentionally not backfilled.
/// 20: preserve the authoritative remote terminal outcome, including intentional stops.
/// 21: `memory.kind`, what a structured note is (empty: free text). 22: `usage.cache_creation_tokens` (polish 1.10).
/// 23: `threads.worktree` and `threads.worktree_repo`, a writing side thread's git worktree (polish 3.1).
/// 24: `memory.is_global`, a note the person keeps for every agent (UI wave 2 slice 15: memory scope).
/// 25: `canvas_items`, a project's Canvas (docs/canvas-plan.md).
/// 26: `tickets` and `ticket_events`, the software factory's tickets and their history (factory slice 1).
/// 27: `memory_fts` stems with porter (ticket 59). 28: `memory.aliases`, the third column of `memory_fts` (ticket 60).
/// 31: memory owners of kind `bot` become `teammate`. 32: `tickets.acceptance`, a ticket's acceptance items.
/// 33: `tickets.factory_id`, the factory a ticket belongs to (NULL: unscoped, the app store's own).
/// 35: `threads.pinned`, a chat the person pinned to the top of the sidebar.
/// 36: the chat back ends of the Pilots redesign ([`CHAT_V36`]).
/// 37: Home and Factory back ends: `goals.due_at`, and `tickets.priority`, `pilot`, `prompt`, `spec_by`.
/// 38: the settings, search and notifications back ends ([`crate::search::SCHEMA`]: `search_docs`, `search_fts` and their
/// triggers) and `notifications` ([`crate::notify::SCHEMA`]).
/// 39: the layered memory's `topic` and `aliases` and its porter index `mem_fts` (`memlayers::upgrade`).
/// 40: the memory operation log `mem_ops` and portable ids `sync_uids`, the log replayed from `mem_history`
/// (`memlayers::oplog`, MEMORY-SYNC S5).
/// `thread_spend` (what a side thread's runs used) is a new table made on open, so it has no version of its own.
/// `drafts` (a composer's unsent text per route, 1242) is the same: a new table made on open.
/// 41: `threads.workspace` and the Personal workspace (`workspaces.personal`; spaces slice 2).
/// 42: `threads.imported` ([`IMPORTED_V42`]; 836).
/// 43: `imported_keys` and the seal on an imported thread's messages ([`IMPORTED_V43`]; 836).
/// 44: `turn_queue.who` and `threads.pr` (J1, a session prompt's requester and a session's pull request).
/// 45: `recalls.of` names the store a recalled note's id resolves in ('memory' or 'mem'; ticket 1556).
/// 46: `messages.uid`, the portable id the sync log carries to this person's other computers (S10).
/// 47: `threads.pr_state`, the pull request's last read state ('open', 'draft', 'merged', 'closed'), so a PR icon in
///    the session row and the PR pane draw before `gh pr view` answers.
/// 48: `projects.icon` and `projects.color`, the look a person picks for a project (plan section 14, P1).
/// `project_policies` (a folder's own run policy: ceiling and ask-before words) is a table made on open, so it has no
/// version of its own. Full auto: nothing reads or writes it now; a row an older build stored is left as it is.
/// 50: `threads.settled_at` and `threads.color` (still-open S1, T3 Code's settled threads): when the person settled a
///    thread (a message from them written after it unsettles it, by trigger) and the colour it wears (a `project_look`
///    colour name).
/// 51: a stored Lead profile with the demo preset job is rewritten to the generic Lead job.
/// 52: `invite_links` is emptied: a join link was known only to the store that made it, and nothing makes one now.
/// 53: a thread an older build deleted, whose portable id stayed mapped to its row number, is kept as gone and the
///    mapping dropped (`memlayers::oplog::GONE_V53`).
/// 54: indexes for ranged per-page chat reads (`CHAT_RANGE_INDEXES_V54`: products by time, replies stream,
///    reactions by target message, edited step targets, card answers).
/// 55: canonical `rooms` UUIDv7 registry + `channel` kind (`rooms::SCHEMA_V55`, `rooms::TRIGGERS_V55`).
///    Members, events and `room_summary` are ensured on open (`rooms::ensure_v55_side`). Version 55 already
///    shipped `rooms` and `room_stage_tabs`, so a store stamped 55 gains the side tables without a version bump.
///    An open that already has those tables, their triggers, and a summary for every room only reads.
/// 56: `room_stage_tabs` gains `artifact_id` and a `tab_kind` check (`rooms::STAGE_TABS_V56`); the table is rebuilt
///    with every row kept (`rooms::stage_tabs_v56`).
/// 57: `thread_unsettle` becomes `thread_unsettle_after`: only a message from the person written after the settle
///    reopens a thread, so one the device sync brings in from before it leaves the thread settled.
/// 58: a routine with no access only looks. One stored before `access` existed ran with its Pilot's own access; it now
///    only looks too (`access: "read"`), and its row says so (`notice`) until the person saves it. A routine run records
///    the version of what it does (`routine_runs.rev`, `teammates::routine_rev`).
/// 59: a queued prompt's id cannot be reused while a window still holds it or a steer is retrying.
pub(crate) const SCHEMA_VERSION: i64 = 59;

/// Schema 54: indexes that bound per-page chat reads (`thread_products_in`, `thread_replies_in`,
/// `thread_reactions_in`, `edited_files_for`, `card_picks_after`) to the page's range instead of scanning the whole
/// thread.
const CHAT_RANGE_INDEXES_V54: &str = r#"
CREATE INDEX IF NOT EXISTS artifacts_thread_at ON artifacts(thread_id, created_at, id);
CREATE INDEX IF NOT EXISTS messages_thread_reply_stream ON messages(thread_id, id)
  WHERE kind='reply' OR (kind='text' AND role='user');
CREATE INDEX IF NOT EXISTS messages_thread_reaction_msg ON messages(thread_id, json_extract(body, '$.message'), id)
  WHERE kind='reaction' AND json_valid(body);
CREATE INDEX IF NOT EXISTS messages_thread_edited_target ON messages(thread_id, json_extract(body, '$.target'))
  WHERE kind='step' AND json_valid(body) AND json_extract(body, '$.kind')='edit'
    AND json_extract(body, '$.label')='Edited' AND json_extract(body, '$.target') IS NOT NULL;
CREATE INDEX IF NOT EXISTS messages_thread_card_answer ON messages(thread_id, id)
  WHERE kind='card_answer';
"#;

/// Schema 42: `threads.imported` is the key of the past session a thread was imported from (`claude:<session id>`;
/// NULL for a thread made here), one thread per key. Such a thread is read-only: no path adds a message to it.
const IMPORTED_V42: &str = "
CREATE UNIQUE INDEX IF NOT EXISTS threads_imported ON threads(imported) WHERE imported IS NOT NULL;
CREATE TRIGGER IF NOT EXISTS imported_read_only BEFORE INSERT ON messages
WHEN (SELECT imported FROM threads WHERE id=NEW.thread_id) IS NOT NULL
BEGIN SELECT RAISE(ABORT, 'This thread is an imported session: it is read-only.'); END;";

/// What every refused write to an imported thread says: the guards' sentence, also from a function that refuses first.
macro_rules! read_only {
    () => {
        "This thread is an imported session: it is read-only."
    };
}
#[derive(serde::Serialize)]
pub struct ImportBatch {
    pub batch: String,
    pub count: usize,
    pub at: i64,
}

pub const READ_ONLY: &str = read_only!();

/// The guards' refusal, from a function that must refuse before the store is touched.
fn read_only() -> rusqlite::Error {
    let code = rusqlite::ffi::Error::new(rusqlite::ffi::SQLITE_CONSTRAINT_TRIGGER);
    rusqlite::Error::SqliteFailure(code, Some(READ_ONLY.into()))
}

/// 1057: an event stored as a row of its own ends the reply streamed before it (so that reply is folded into one row).
/// A streamed piece of a reply (an agent text event row): it joins the sync log only once the fold at its reply's end
/// has run, so its write does not sweep ([`crate::memlayers::oplog::msg_pending`] holds back an open reply's rows).
fn streamed_piece(role: &str, kind: &str, body: &str) -> bool {
    role == "agent"
        && kind == "text"
        && matches!(
            crate::json_from_str::<AgentEvent>(body),
            Ok(AgentEvent::Text { .. })
        )
}

/// Fold one reply's rows of `thread_id` (a reply as [`replies`] reads it, oldest first, as `(id, body, created_at)`) into
/// the last of them, inside the caller's transaction: its words, the first row's time, the reply's uid (bound to its
/// first row) and, when search had indexed some of them already, the entry that holds them ([`crate::search::refold`]).
/// Fewer than two rows, or a row that is no text event, are left as they are.
fn fold_rows(c: &Connection, thread_id: i64, rows: &[(i64, String, i64)]) -> rusqlite::Result<()> {
    let (Some(&(first, _, started)), Some(&(last, _, _))) = (rows.first(), rows.last()) else {
        return Ok(());
    };
    if rows.len() < 2 {
        return Ok(());
    }
    // A reply's pieces never declare two phases ([`crate::memlayers::oplog::continues`]): the one they declare is its own.
    let (mut delta, mut phase) = (String::new(), None);
    let mut marked = false;
    for (_, body, _) in rows {
        match crate::json_from_str(body) {
            Ok(AgentEvent::Text { delta: d, phase: p }) => {
                marked = d.is_empty() && p.is_some();
                delta.push_str(&d);
                phase = phase.or(p.filter(|p| *p != crate::TextPhase::End));
            }
            _ => return Ok(()),
        }
    }
    let indexed: i64 = c
        .query_row(
            "SELECT value FROM app_kv WHERE key=?1",
            [crate::search::MARK],
            |r| r.get::<_, String>(0),
        )
        .optional()?
        .and_then(|v| v.parse().ok())
        .unwrap_or(0);
    if indexed >= first {
        crate::search::refold(c, thread_id, (first, last), indexed)?;
    }
    let mut body = crate::json_to_string(&AgentEvent::Text { delta, phase })
        .map_err(|e| rusqlite::Error::ToSqlConversionFailure(Box::new(e)))?;
    // A mark followed immediately by another text item must survive the fold, even
    // when one item never declares a phase. A step already separates the replies.
    if marked && c.query_row(
        "SELECT kind='text' AND role='agent' FROM messages WHERE thread_id=?1 AND id>?2 ORDER BY id LIMIT 1",
        params![thread_id, last], |r| r.get::<_, bool>(0),
    ).optional()?.unwrap_or(false) {
        body = c.query_row("SELECT json_set(?1,'$.reply_end',json('true'))", [body], |r| r.get(0))?;
    }
    c.execute(
        "UPDATE messages SET body=?2, created_at=?3 WHERE id=?1",
        params![last, body, started],
    )?;
    // The reply's uid moves from its first row to the kept one, which a reply's later piece never holds.
    c.execute(
        "UPDATE sync_msg_uid SET msg_id=?2 WHERE msg_id=?1",
        params![first, last],
    )?;
    let mut gone = c.prepare_cached("DELETE FROM messages WHERE id=?1 AND thread_id=?2")?;
    for &(id, _, _) in &rows[..rows.len() - 1] {
        gone.execute(params![id, thread_id])?;
    }
    Ok(())
}

/// Thread `thread`'s replies among its rows from `from` on, oldest first, each as its rows `(id, body, created_at)` and
/// whether a row follows it (it ended). A reply is a piece bound to its uid (it started one: the binding triggers decide
/// by writer, `oplog::continues!`) and the unbound pieces right after it; a piece with no reply before
/// it (written before uids were bound) is in none and stays as it is.
type Reply = Vec<(i64, String, i64)>;

fn replies(c: &Connection, thread: i64, from: i64) -> rusqlite::Result<Vec<(Reply, bool)>> {
    type Row = (i64, String, i64, bool, bool);
    let rows: Vec<Row> = c
        .prepare_cached(concat!(
            "SELECT m.id, m.body, m.created_at, ",
            crate::memlayers::oplog::piece!("m"),
            ", b.msg_id IS NOT NULL
             FROM messages m LEFT JOIN sync_msg_uid b ON b.msg_id=m.id WHERE m.thread_id=?1 AND m.id>=?2 ORDER BY m.id"
        ))?
        .query_map(params![thread, from], |r| {
            Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?))
        })?
        .collect::<rusqlite::Result<_>>()?;
    let (mut out, mut open) = (vec![], None::<Reply>);
    for (id, body, at, piece, bound) in rows {
        if piece && !bound {
            if let Some(r) = open.as_mut() {
                r.push((id, body, at));
            }
            continue;
        }
        if let Some(r) = open.take() {
            out.push((r, true));
        }
        if piece {
            open = Some(vec![(id, body, at)]);
        }
    }
    out.extend(open.map(|r| (r, false)));
    Ok(out)
}

/// The threads [`fold_ended_replies`] looks at: each one with a reply waiting for the log, from its first such reply's
/// first row. A reply's uid stays bound until the log takes it, so this reads the bindings (CROSS JOIN keeps them first),
/// not every message with no uid (an imported thread's never get one).
const WAITING_REPLIES: &str = concat!(
    "SELECT m.thread_id, MIN(m.id) FROM sync_msg_uid b CROSS JOIN messages m ON m.id=b.msg_id
 JOIN threads t ON t.id=m.thread_id WHERE ",
    crate::memlayers::oplog::piece!("m"),
    " AND t.imported IS NULL GROUP BY m.thread_id"
);

/// A reply that a row after it ended (a person's message mid-reply, another writer's piece, a row from another computer,
/// a bare event, a run that died) is folded into one row before the sweep logs it, as its own ending event would have
/// folded it: a watcher saw its pieces as one message under the reply's uid, and the log takes them as that one. A
/// reply is as [`replies`] reads it; a thread's trailing reply (still streaming) is left, and so are an imported
/// thread's rows and pieces from before uids were bound. Run in the caller's transaction, or in an IMMEDIATE one of its
/// own outside one (as the fold and the search indexer are).
pub(crate) fn fold_ended_replies(c: &Connection) -> rusqlite::Result<()> {
    let read = || -> rusqlite::Result<Vec<(i64, Reply)>> {
        let threads: Vec<(i64, i64)> = c
            .prepare_cached(WAITING_REPLIES)?
            .query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?
            .collect::<rusqlite::Result<_>>()?;
        let mut out = vec![];
        for (thread, from) in threads {
            for (rows, ended) in replies(c, thread, from)? {
                if ended && rows.len() > 1 {
                    out.push((thread, rows));
                }
            }
        }
        Ok(out)
    };
    let own = c.is_autocommit();
    if own && read()?.is_empty() {
        return Ok(());
    }
    let tx = if own {
        Some(Transaction::new_unchecked(
            c,
            rusqlite::TransactionBehavior::Immediate,
        )?)
    } else {
        None
    };
    // Each reply folds under a savepoint of its own: one that fails is rolled back whole and left as its streamed rows
    // (which read the same), and never fails the write that swept it.
    for (thread, rows) in read()? {
        let fold = Savepoint::new(c, "fold_reply")?;
        match fold_rows(c, thread, &rows) {
            Ok(()) => fold.release()?,
            Err(e) => {
                fold.rollback()?;
                eprintln!("sequence: thread {thread}: reply not folded: {e}");
            }
        }
    }
    if let Some(tx) = tx {
        tx.commit()?;
    }
    Ok(())
}

fn ends_reply(ev: &AgentEvent) -> bool {
    matches!(
        ev,
        AgentEvent::Thinking { .. }
            | AgentEvent::Step { .. }
            | AgentEvent::Plan { .. }
            | AgentEvent::Approval { .. }
            | AgentEvent::ApprovalResolved { .. }
            | AgentEvent::Error { .. }
            | AgentEvent::Compaction { .. }
            | AgentEvent::CompactionReading { .. }
            | AgentEvent::Widget { .. }
            | AgentEvent::Failover { .. }
            | AgentEvent::ProviderSwitch { .. }
            | AgentEvent::Paused { .. }
            | AgentEvent::Done { .. }
            | AgentEvent::Exit { .. }
    )
}

/// Schema 43. `imported_keys` holds the key of every session ever imported, also once its thread is discarded, so a
/// deleted import never comes back. And read-only is the whole thread: a message of an imported thread is not changed,
/// moved, deleted or replaced, none is moved in, and the thread keeps its key. Discarding the thread still takes its
/// messages with it: by then the thread's row is gone, so `imported_kept` finds no imported thread to refuse for.
const IMPORTED_V43: &str = concat!(
    "
CREATE TABLE IF NOT EXISTS imported_keys(key TEXT PRIMARY KEY) WITHOUT ROWID;
INSERT OR IGNORE INTO imported_keys(key) SELECT imported FROM threads WHERE imported IS NOT NULL;
CREATE TRIGGER IF NOT EXISTS imported_sealed BEFORE UPDATE ON messages
WHEN (SELECT imported FROM threads WHERE id=OLD.thread_id) IS NOT NULL
  OR (SELECT imported FROM threads WHERE id=NEW.thread_id) IS NOT NULL
BEGIN SELECT RAISE(ABORT, '",
    read_only!(),
    "'); END;
CREATE TRIGGER IF NOT EXISTS imported_kept BEFORE DELETE ON messages
WHEN (SELECT imported FROM threads WHERE id=OLD.thread_id) IS NOT NULL
BEGIN SELECT RAISE(ABORT, '",
    read_only!(),
    "'); END;
CREATE TRIGGER IF NOT EXISTS imported_not_replaced BEFORE INSERT ON messages
WHEN (SELECT t.imported FROM messages m JOIN threads t ON t.id=m.thread_id WHERE m.id=NEW.id) IS NOT NULL
BEGIN SELECT RAISE(ABORT, '",
    read_only!(),
    "'); END;
CREATE TRIGGER IF NOT EXISTS imported_stays BEFORE UPDATE OF imported ON threads
WHEN OLD.imported IS NOT NULL AND NEW.imported IS NOT OLD.imported
BEGIN SELECT RAISE(ABORT, '",
    read_only!(),
    "'); END;"
);

/// An imported thread's lines never travel, and each has a uid of its own from its import, so nothing waits for the log
/// on their account. Older builds imported them with none and bound each one for the log, which never took them: once,
/// when such a line is found as the store opens, each takes the uid it was bound (else a new one) and lets go of its
/// binding. The seal on an imported thread's messages is lifted for that one statement and put back from its schema, in
/// one savepoint. A store with no such line reads only the rows that wait for the log, and writes nothing.
fn imported_lines_named(conn: &Connection) -> Result<()> {
    let unnamed = "SELECT 1 FROM messages m JOIN threads t ON t.id=m.thread_id WHERE m.uid IS NULL AND t.imported IS NOT NULL";
    if !conn.prepare(unnamed)?.exists([])? {
        return Ok(());
    }
    let named = Savepoint::new(conn, "imported_lines_named")?;
    let done = conn.execute_batch(&format!(
        "DROP TRIGGER IF EXISTS imported_sealed;
         UPDATE messages SET uid=COALESCE((SELECT b.uid FROM sync_msg_uid b WHERE b.msg_id=messages.id),
           lower(hex(randomblob(16))))
         WHERE uid IS NULL AND (SELECT imported FROM threads WHERE id=messages.thread_id) IS NOT NULL;
         DELETE FROM sync_msg_uid WHERE (SELECT t.imported FROM messages m JOIN threads t ON t.id=m.thread_id
           WHERE m.id=sync_msg_uid.msg_id) IS NOT NULL;
         {IMPORTED_V43}"
    ));
    done?;
    named.release()
}

/// Schema 36: what the person has seen per thread (`thread_seen`; the step seeds every thread with its newest message, so
/// an upgrade lights no row), goals (`goals`; `seen_msg` is the thread's newest message when the goal last changed), the
/// durable next-turn queue (`turn_queue`) and a thread's next-turn settings (`turn_next`: resume time, model switch).
const CHAT_V36: &str = r#"
CREATE TABLE IF NOT EXISTS thread_seen(
  thread_id INTEGER PRIMARY KEY REFERENCES threads(id) ON DELETE CASCADE, last_seen_id INTEGER NOT NULL,
  seen_at INTEGER NOT NULL);
CREATE TABLE IF NOT EXISTS goals(
  id INTEGER PRIMARY KEY, thread_id INTEGER NOT NULL REFERENCES threads(id) ON DELETE CASCADE, title TEXT NOT NULL,
  steps TEXT NOT NULL DEFAULT '[]', state TEXT NOT NULL DEFAULT 'active', seen_msg INTEGER NOT NULL DEFAULT 0,
  created_at INTEGER NOT NULL, updated_at INTEGER NOT NULL);
CREATE INDEX IF NOT EXISTS goals_thread ON goals(thread_id, id);
CREATE TABLE IF NOT EXISTS turn_queue(
  id INTEGER PRIMARY KEY, thread_id INTEGER NOT NULL REFERENCES threads(id) ON DELETE CASCADE, text TEXT NOT NULL,
  position INTEGER NOT NULL, created_at INTEGER NOT NULL);
CREATE INDEX IF NOT EXISTS turn_queue_thread ON turn_queue(thread_id, position);
CREATE TABLE IF NOT EXISTS turn_next(
  thread_id INTEGER PRIMARY KEY REFERENCES threads(id) ON DELETE CASCADE, resume_at INTEGER, agent TEXT, model TEXT,
  updated_at INTEGER NOT NULL);
"#;

fn user_version(conn: &Connection) -> Result<i64> {
    conn.query_row("PRAGMA user_version", [], |r| r.get(0))
}

/// Whether `memory` is still keyed by scope and key, as schema 11 and older made it.
fn memory_keyed_by_scope_and_key(conn: &Connection) -> Result<bool> {
    let unique: Vec<String> = conn
        .prepare("SELECT name FROM pragma_index_list('memory') WHERE \"unique\"=1")?
        .query_map([], |r| r.get(0))?
        .collect::<Result<_>>()?;
    for name in unique {
        let cols: Vec<String> = conn
            .prepare("SELECT name FROM pragma_index_info(?1) ORDER BY seqno")?
            .query_map([&name], |r| r.get(0))?
            .collect::<Result<_>>()?;
        if cols == ["scope", "key"] {
            return Ok(true);
        }
    }
    Ok(false)
}

/// Two processes open one database (the app and `seqd`): wait for the other's write instead of failing, and
/// write at all only when the database is older than this build. An up-to-date database opens read-only.
/// Openers of one store file run its schema steps one at a time. Each step reads before it alters, and the switch to
/// WAL refuses a second opener outright, so two programs opening a new store at once failed ("duplicate column name",
/// "database is locked"). The lock is the OS's, on `<file>.open-lock` beside it, held until the steps end (or the
/// process does). Where that file cannot be made, or another holds it past [`OPEN_LOCK_WAIT`] (a stopped process, a
/// hung share), the steps run without it, as they did before: a start is never held longer than that.
fn init_alone(path: &Path, conn: &Connection) -> Result<()> {
    let mut name = path.file_name().unwrap_or_default().to_os_string();
    name.push(".open-lock");
    let lock = std::fs::OpenOptions::new()
        .create(true)
        .truncate(false)
        .write(true)
        .open(path.with_file_name(name));
    let end = std::time::Instant::now() + OPEN_LOCK_WAIT;
    let _held = lock.as_ref().ok().filter(|f| loop {
        match f.try_lock() {
            Ok(()) => break true,
            Err(std::fs::TryLockError::WouldBlock) if std::time::Instant::now() < end => {
                std::thread::sleep(std::time::Duration::from_millis(10))
            }
            Err(_) => break false,
        }
    });
    init(conn)
}

/// How long an opener waits for another's schema steps: the store's own busy budget (`init`).
const OPEN_LOCK_WAIT: std::time::Duration = std::time::Duration::from_secs(5);

fn init(conn: &Connection) -> Result<()> {
    conn.busy_timeout(OPEN_LOCK_WAIT)?;
    // A deleted or replaced row is zeroed, not left in a free page: a dropped memory snapshot holds every note's text,
    // purged ones included (#1060).
    conn.pragma_update(None, "secure_delete", "ON")?;
    backup_before_upgrade(conn)?;
    conn.execute_batch(SCHEMA)?;
    repair_search_mark(conn)?;
    conn.execute_batch(crate::memlayers::SCHEMA)?;
    crate::memlayers::requests_upgrade(conn)?;
    conn.execute_batch(crate::memlayers::DREAM_SCHEMA)?;
    crate::memlayers::dream_migrate(conn)?;
    conn.execute_batch(BOTS_SCHEMA)?;
    conn.execute_batch(crate::places::SCHEMA)?;
    if user_version(conn)? < SCHEMA_VERSION
        || !conn
            .prepare("SELECT 1 FROM pragma_table_info('tickets') WHERE name='board_order'")?
            .exists([])?
        || !conn
            .prepare(
                "SELECT 1 FROM sqlite_master WHERE name='bot_runs' AND sql LIKE '%AUTOINCREMENT%'",
            )?
            .exists([])?
    {
        migrate(conn)?;
    }
    // After the migration: its triggers name thread columns older stores gain there.
    conn.execute_batch(crate::memlayers::oplog::THREADS_SCHEMA)?;
    conn.execute_batch(
        "CREATE TABLE IF NOT EXISTS sync_thread_project(
           id INTEGER PRIMARY KEY REFERENCES threads(id) ON DELETE CASCADE, project TEXT NOT NULL);
         CREATE TRIGGER IF NOT EXISTS threads_sync_project AFTER UPDATE OF project ON threads
         BEGIN
           DELETE FROM sync_thread_project WHERE id=NEW.id;
           INSERT OR IGNORE INTO sync_threads_dirty(id) VALUES(NEW.id);
         END;",
    )?;
    conn.execute_batch(crate::rooms::TRIGGERS_V55)?;
    // Side tables shipped after version 55 was stamped. Read first: an up-to-date store must not take the
    // write lock. A missing table, trigger, or summary is created here.
    crate::rooms::ensure_v55_side(conn)?;
    imported_lines_named(conn)?;
    guest_me_on_open(conn)?;
    crate::memlayers::oplog::bindings_on_open(conn)?;
    // A copy's owner keeps its machine key (`ThreadOwner::key`) and whether it is only a guess from a message's writer:
    // columns older stores gain on open, and an older store's owners are read off the log once.
    crate::memlayers::oplog::owners_on_open(conn)?;
    // Once: a chat an older build synced keeps the project it sent until offered again.
    project_keys_on_open(conn)?;
    conn.execute_batch(
        "CREATE TABLE IF NOT EXISTS native_gate_queue(
           sequence INTEGER PRIMARY KEY AUTOINCREMENT,
           ticket_id INTEGER NOT NULL UNIQUE REFERENCES tickets(id),
           worktree TEXT NOT NULL CHECK(length(trim(worktree)) > 0),
           branch TEXT NOT NULL CHECK(length(trim(branch)) > 0))",
    )?;
    conn.execute_batch("CREATE TABLE IF NOT EXISTS factory_queue(
        id INTEGER PRIMARY KEY, ticket_id INTEGER NOT NULL UNIQUE REFERENCES tickets(id) ON DELETE CASCADE,
        worktree TEXT NOT NULL, branch TEXT NOT NULL)")?;
    conn.execute_batch(
        "CREATE TABLE IF NOT EXISTS factories(
           id TEXT PRIMARY KEY, workspace_id TEXT NOT NULL, project_id TEXT NOT NULL,
           name TEXT NOT NULL, ticket_source TEXT NOT NULL DEFAULT '',
           UNIQUE(workspace_id, project_id))",
    )?;
    add_failover_order(conn)?;
    add_workspace_icon(conn)?;
    crate::workspaces::place_under_parents(conn)?;
    add_chat_account(conn)?;
    add_handoffs_claimed_at(conn)?;
    add_contacts_key(conn)?;
    add_usage_tokens(conn)?;
    crate::memlayers::add_reviewed(conn)?;
    crate::notify::add_peer(conn)?;
    conn.execute_batch(MEMORY_HISTORY)?;
    conn.execute_batch(SEARCH_FOLLOWS_MESSAGE)?;
    Ok(())
}

/// 1147: a deleted message takes its search segment (keyed by the segment's first message id) with it, so its text
/// leaves search at once and a reused id never meets UNIQUE(src, ref); `search_docs_ad` clears the FTS row. Created
/// after `migrate`: below schema 38 `search_docs` does not exist yet, and SQLite checks every trigger on a RENAME.
const SEARCH_FOLLOWS_MESSAGE: &str =
    "CREATE TRIGGER IF NOT EXISTS search_docs_follow_message AFTER DELETE ON messages
BEGIN DELETE FROM search_docs WHERE src='message' AND ref=OLD.id; END;";

/// 1132: a store that hit the reused-id bug before `search_mark_follows_delete` existed has its search mark above every
/// message id, so new messages would land below it. Pull the mark down to the highest id; read first, so an up-to-date
/// store opens without a write. The value stays TEXT (the column's affinity converts the integer).
fn repair_search_mark(conn: &Connection) -> Result<()> {
    let stale: bool = conn.query_row(
        "SELECT EXISTS(SELECT 1 FROM app_kv WHERE key='search.messages'
           AND CAST(value AS INTEGER) > (SELECT COALESCE(MAX(id), 0) FROM messages))",
        [],
        |r| r.get(0),
    )?;
    if stale {
        conn.execute(
            "UPDATE app_kv SET value=MIN(CAST(value AS INTEGER), (SELECT COALESCE(MAX(id), 0) FROM messages))
             WHERE key='search.messages'",
            [],
        )?;
    }
    Ok(())
}

/// Copies of an older store kept beside it, newest version first.
const KEEP_BACKUPS: usize = 2;

/// `<file>.bak-v<version>` beside the store.
fn backup_path(db: &Path, version: i64) -> std::path::PathBuf {
    let mut name = db.file_name().unwrap_or_default().to_os_string();
    name.push(format!(".bak-v{version}"));
    db.with_file_name(name)
}

/// Before a store at an older version is upgraded, a consistent copy of it (SQLite's online backup, never a file copy)
/// goes beside it as `<file>.bak-v<N>`, and only the newest [`KEEP_BACKUPS`] such copies stay. A new store (no tables
/// yet) or one in memory has nothing to keep. When the copy cannot be made the store is not upgraded: the open fails
/// with a plain sentence and nothing in the store changed.
fn backup_before_upgrade(conn: &Connection) -> Result<()> {
    let v = user_version(conn)?;
    if v >= SCHEMA_VERSION || !conn.prepare("SELECT 1 FROM sqlite_master")?.exists([])? {
        return Ok(());
    }
    let file: String = conn.query_row(
        "SELECT file FROM pragma_database_list WHERE name='main'",
        [],
        |r| r.get(0),
    )?;
    if file.is_empty() {
        return Ok(());
    }
    let db = Path::new(&file);
    let dest = backup_path(db, v);
    // Another opener of the same old store may have put its copy there first: that copy is as good.
    let copied_by_another = || {
        Connection::open_with_flags(&dest, rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY)
            .and_then(|c| user_version(&c))
            .is_ok_and(|n| n == v)
    };
    if let Err(e) =
        write_backup(conn, &dest, v).or_else(|e| if copied_by_another() { Ok(()) } else { Err(e) })
    {
        return Err(rusqlite::Error::SqliteFailure(
            rusqlite::ffi::Error::new(rusqlite::ffi::SQLITE_CANTOPEN),
            Some(format!(
                "The store was not upgraded from version {v}: its backup {} could not be written ({e}). Nothing was changed.",
                dest.display()
            )),
        ));
    }
    let prefix = format!(
        "{}.bak-v",
        db.file_name().unwrap_or_default().to_string_lossy()
    );
    let mut kept: Vec<(i64, std::path::PathBuf)> =
        std::fs::read_dir(db.parent().unwrap_or(Path::new(".")))
            .map(|d| d.flatten().map(|e| e.path()).collect::<Vec<_>>())
            .unwrap_or_default()
            .into_iter()
            .filter_map(|p| {
                let n = p
                    .file_name()?
                    .to_str()?
                    .strip_prefix(&prefix)?
                    .parse()
                    .ok()?;
                Some((n, p))
            })
            .collect();
    crate::sort::by_key(&mut kept, |k| std::cmp::Reverse(k.0));
    for (_, old) in kept.into_iter().skip(KEEP_BACKUPS) {
        let _ = std::fs::remove_file(old);
    }
    Ok(())
}

/// The whole database at `dest` through a temporary file renamed into place, so `dest` is never half written. A store
/// another process is writing is waited for up to five seconds; one another opener upgraded past `version` meanwhile is
/// not copied (that opener kept its own copy first).
fn write_backup(conn: &Connection, dest: &Path, version: i64) -> std::result::Result<(), String> {
    use rusqlite::backup::{Backup, StepResult};
    static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    let mut tmp = dest.as_os_str().to_os_string();
    let n = NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    tmp.push(format!(".tmp-{}-{n}", std::process::id()));
    let tmp = std::path::PathBuf::from(tmp);
    let _ = std::fs::remove_file(&tmp);
    let copied = (|| -> Result<i64> {
        let mut out = Connection::open(&tmp)?;
        let b = Backup::new(conn, &mut out)?;
        let until = std::time::Instant::now() + std::time::Duration::from_secs(5);
        loop {
            match b.step(-1)? {
                StepResult::Done => {
                    drop(b);
                    return user_version(&out);
                }
                _ if std::time::Instant::now() < until => {
                    std::thread::sleep(std::time::Duration::from_millis(50))
                }
                _ => {
                    return Err(rusqlite::Error::SqliteFailure(
                        rusqlite::ffi::Error::new(rusqlite::ffi::SQLITE_BUSY),
                        None,
                    ))
                }
            }
        }
    })();
    let done = copied
        .map_err(|e| e.to_string())
        .and_then(|got| match got == version {
            true => std::fs::rename(&tmp, dest)
                .map(|()| true)
                .map_err(|e| e.to_string()),
            false => Ok(false),
        });
    if done != Ok(true) {
        let _ = std::fs::remove_file(&tmp);
    }
    done.map(drop)
}

/// The key the app's one failover switch is kept under ([`Store::failover_default`]).
pub const FAILOVER_DEFAULT: &str = "failover.default";
/// The app's backup order for a failover ([`Store::failover_backups`]): a JSON list of agent kinds.
pub const FAILOVER_BACKUPS: &str = "failover.order";
/// Whether a turn a plan limit ended runs again at the reset ([`Store::auto_resume`]): "0" is off.
pub const AUTO_RESUME: &str = "limits.auto_resume";

/// `project_settings.failover_order` (ticket 194): the user's fallback order for a project, a JSON list of agent kinds;
/// NULL is detection order. Added by its own guarded step rather than a schema version, so a database that is already
/// current gains it and no version check moves. Another process may add it first: that is not an error.
fn add_failover_order(conn: &Connection) -> Result<()> {
    let has = || -> Result<bool> {
        conn.prepare(
            "SELECT 1 FROM pragma_table_info('project_settings') WHERE name='failover_order'",
        )?
        .exists([])
    };
    if has()? {
        return Ok(());
    }
    match conn.execute_batch("ALTER TABLE project_settings ADD COLUMN failover_order TEXT") {
        Err(_) if has()? => Ok(()),
        r => r,
    }
}

fn add_workspace_icon(conn: &Connection) -> Result<()> {
    let has = || -> Result<bool> {
        conn.prepare("SELECT 1 FROM pragma_table_info('workspaces') WHERE name='icon_id'")?
            .exists([])
    };
    if has()? {
        return Ok(());
    }
    match conn
        .execute_batch("ALTER TABLE workspaces ADD COLUMN icon_id TEXT NOT NULL DEFAULT 'initial'")
    {
        Err(_) if has()? => Ok(()),
        r => r,
    }
}

/// `handoffs.claimed_at` (ticket 597): when a claim took its rows in flight, the lease `inbox::recover` reads to
/// refuse a claim whose claimer may still be alive. Same guarded-step shape as the other `add_*` columns: a current
/// database gains it without a version move, and a row from before it keeps NULL (a pre-lease claim, which recovers).
fn add_handoffs_claimed_at(conn: &Connection) -> Result<()> {
    let has = || -> Result<bool> {
        conn.prepare("SELECT 1 FROM pragma_table_info('handoffs') WHERE name='claimed_at'")?
            .exists([])
    };
    if has()? {
        return Ok(());
    }
    match conn.execute_batch("ALTER TABLE handoffs ADD COLUMN claimed_at INTEGER") {
        Err(_) if has()? => Ok(()),
        r => r,
    }
}

/// `contacts.key` (sealed member-relay envelopes): the ed25519 key on a person's card, so an envelope
/// to them is sealed to it. Same guarded-step shape as the other `add_*` columns: a current database
/// gains it without a version move, and a contact from before keeps NULL (no key on their card).
fn add_contacts_key(conn: &Connection) -> Result<()> {
    let has = || -> Result<bool> {
        conn.prepare("SELECT 1 FROM pragma_table_info('contacts') WHERE name='key'")?
            .exists([])
    };
    if has()? {
        return Ok(());
    }
    match conn.execute_batch("ALTER TABLE contacts ADD COLUMN \"key\" TEXT") {
        Err(_) if has()? => Ok(()),
        r => r,
    }
}

/// The tokens of each usage event (system design slice 12): `prompt_tokens` counts fresh, cached and cache-write prompt
/// tokens, `cache_read_tokens` the cached part of them, `output_tokens` the reply. Rows from before keep 0.
fn add_usage_tokens(conn: &Connection) -> Result<()> {
    for col in ["prompt_tokens", "cache_read_tokens", "output_tokens"] {
        let has = || -> Result<bool> {
            conn.prepare(&format!(
                "SELECT 1 FROM pragma_table_info('usage_events') WHERE name='{col}'"
            ))?
            .exists([])
        };
        if has()? {
            continue;
        }
        let add = format!("ALTER TABLE usage_events ADD COLUMN {col} INTEGER NOT NULL DEFAULT 0");
        match conn.execute_batch(&add) {
            Err(_) if has()? => {}
            r => r?,
        }
    }
    Ok(())
}

/// The account-scope pin on chat members and the scope stored per usage row (ticket 366).
fn add_chat_account(conn: &Connection) -> Result<()> {
    let has = |table: &str| -> Result<bool> {
        conn.prepare(&format!(
            "SELECT 1 FROM pragma_table_info('{table}') WHERE name='account'"
        ))?
        .exists([])
    };
    for (table, sql) in [
        (
            "chat_members",
            "ALTER TABLE chat_members ADD COLUMN account TEXT",
        ),
        (
            "chat_usage",
            "ALTER TABLE chat_usage ADD COLUMN account TEXT NOT NULL DEFAULT ''",
        ),
    ] {
        if has(table)? {
            continue;
        }
        match conn.execute_batch(sql) {
            Err(_) if has(table)? => {}
            r => r?,
        }
    }
    Ok(())
}

/// A savepoint on a shared connection (rusqlite's own needs `&mut`): dropped unreleased, by a failure or by a panic
/// unwinding through it, it rolls back and releases itself, so the connection is never left inside it.
pub(crate) struct Savepoint<'a> {
    conn: &'a Connection,
    name: &'static str,
    open: bool,
}

impl<'a> Savepoint<'a> {
    pub(crate) fn new(conn: &'a Connection, name: &'static str) -> Result<Self> {
        conn.execute_batch(&format!("SAVEPOINT {name}"))?;
        Ok(Self {
            conn,
            name,
            open: true,
        })
    }

    /// Closed only once the SQL succeeds: a failed outermost `RELEASE` (the commit) leaves the savepoint to `Drop`,
    /// which rolls it back.
    pub(crate) fn release(mut self) -> Result<()> {
        self.conn.execute_batch(&format!("RELEASE {}", self.name))?;
        self.open = false;
        Ok(())
    }

    pub(crate) fn rollback(mut self) -> Result<()> {
        self.conn
            .execute_batch(&format!("ROLLBACK TO {0}; RELEASE {0}", self.name))?;
        self.open = false;
        Ok(())
    }
}

impl Drop for Savepoint<'_> {
    fn drop(&mut self) {
        if self.open {
            let _ = self
                .conn
                .execute_batch(&format!("ROLLBACK TO {0}; RELEASE {0}", self.name));
        }
    }
}

/// Bring an older database to `SCHEMA_VERSION` inside one write transaction. The version is read again once the
/// write lock is held: another process may have migrated while this one waited, and a column added twice is an error.
fn migrate(conn: &Connection) -> Result<()> {
    let tx = Transaction::new_unchecked(conn, rusqlite::TransactionBehavior::Immediate)?;
    let run = || -> Result<()> {
        let v = user_version(conn)?;
        if v >= SCHEMA_VERSION
            && conn
                .prepare("SELECT 1 FROM pragma_table_info('tickets') WHERE name='board_order'")?
                .exists([])?
            && conn.prepare("SELECT 1 FROM sqlite_master WHERE name='bot_runs' AND sql LIKE '%AUTOINCREMENT%'")?.exists([])?
        {
            return Ok(());
        }
        if v < 3 {
            conn.execute_batch(MEMORY_FTS)?;
        }
        // Version 4: pinned notes. A database from before has no column yet.
        let has_pinned = conn
            .prepare("SELECT 1 FROM pragma_table_info('memory') WHERE name='pinned'")?
            .exists([])?;
        if !has_pinned {
            conn.execute_batch("ALTER TABLE memory ADD COLUMN pinned INTEGER NOT NULL DEFAULT 0")?;
        }
        // Version 5: thread kinds (project sessions) and folders, and the project list. Each step checks first, because a
        // migration another process stopped half way may have added some of it already.
        let has = |table: &str, col: &str| -> Result<bool> {
            conn.prepare(&format!(
                "SELECT 1 FROM pragma_table_info('{table}') WHERE name='{col}'"
            ))?
            .exists([])
        };
        if !has("threads", "kind")? {
            conn.execute_batch("ALTER TABLE threads ADD COLUMN kind TEXT NOT NULL DEFAULT 'chat'")?;
        }
        if !has("threads", "project")? {
            conn.execute_batch("ALTER TABLE threads ADD COLUMN project TEXT")?;
        }
        conn.execute_batch(
            "CREATE TABLE IF NOT EXISTS projects(id TEXT PRIMARY KEY, name TEXT NOT NULL, path TEXT NOT NULL, created_at INTEGER NOT NULL)",
        )?;
        // Version 6: what the work is (the chat's icon). Every chat from before is a plain chat until it is classified or the person says.
        if !has("threads", "topic")? {
            conn.execute_batch(
                "ALTER TABLE threads ADD COLUMN topic TEXT NOT NULL DEFAULT 'chat'",
            )?;
        }
        if !has("chats", "topic")? {
            conn.execute_batch("ALTER TABLE chats ADD COLUMN topic TEXT NOT NULL DEFAULT 'chat'")?;
        }
        // Version 7: a side thread the lead (or the idle timer) archived. Every thread from before is not archived.
        if !has("threads", "archived")? {
            conn.execute_batch(
                "ALTER TABLE threads ADD COLUMN archived INTEGER NOT NULL DEFAULT 0",
            )?;
        }
        // Version 8: the project a note belongs to. Every note from before is global (seen by every project).
        if !has("memory", "project")? {
            conn.execute_batch("ALTER TABLE memory ADD COLUMN project TEXT")?;
        }
        // Version 9 (D4): the chat and thread a note is tagged to. Every note from before has neither.
        if !has("memory", "chat_id")? {
            conn.execute_batch("ALTER TABLE memory ADD COLUMN chat_id INTEGER")?;
        }
        if !has("memory", "thread_id")? {
            conn.execute_batch("ALTER TABLE memory ADD COLUMN thread_id INTEGER")?;
        }
        // Version 10: who wrote a message in a group chat (a member id; NULL: the thread's own agent or the person, as
        // before), and where a session runs. Every thread from before runs here. The D2 tables are in SCHEMA.
        if !has("messages", "author")? {
            conn.execute_batch("ALTER TABLE messages ADD COLUMN author TEXT")?;
        }
        if !has("threads", "location")? {
            conn.execute_batch(
                "ALTER TABLE threads ADD COLUMN location TEXT NOT NULL DEFAULT 'local'",
            )?;
        }
        // Version 11: workspaces (many projects and repos each, many-to-many, and links between workspaces) and the
        // contacts list. The tables are in SCHEMA (created above for every database); nothing older changes.
        // Version 12: a memory key is unique per scope and project, so one project's write never moves another's note.
        // SQLite cannot change a table's UNIQUE constraint, so a table still keyed by scope and key is rebuilt: every row
        // is kept under its own id (the full-text index and `recalls` point at ids), a note with no project gets the
        // empty project (global), and the table's triggers and indexes are put back as they were. Dropping the old table
        // fires no trigger, so the full-text index is untouched.
        if memory_keyed_by_scope_and_key(conn)? {
            let keep: Vec<String> = conn
                .prepare(
                    "SELECT sql FROM sqlite_master WHERE tbl_name='memory' AND type IN ('index','trigger') AND sql IS NOT NULL",
                )?
                .query_map([], |r| r.get(0))?
                .collect::<Result<_>>()?;
            conn.execute_batch(concat!(
                "DROP TABLE IF EXISTS memory_v12; CREATE TABLE memory_v12(",
                memory_columns!(),
                ");
INSERT INTO memory_v12(id,scope,key,body,source_agent,updated_at,pinned,project,chat_id,thread_id)
  SELECT id,scope,key,body,source_agent,updated_at,pinned,IFNULL(project,''),chat_id,thread_id FROM memory;
DROP TABLE memory;
ALTER TABLE memory_v12 RENAME TO memory;"
            ))?;
            for sql in keep {
                conn.execute_batch(&sql)?;
            }
        }
        // Version 14: what an artifact version weighed when it was written, its hash, and whether the stored copy was cut.
        if !has("artifacts", "size")? {
            conn.execute_batch("ALTER TABLE artifacts ADD COLUMN size INTEGER NOT NULL DEFAULT 0")?;
        }
        if !has("artifacts", "sha256")? {
            conn.execute_batch("ALTER TABLE artifacts ADD COLUMN sha256 TEXT NOT NULL DEFAULT ''")?;
        }
        if !has("artifacts", "truncated")? {
            conn.execute_batch(
                "ALTER TABLE artifacts ADD COLUMN truncated INTEGER NOT NULL DEFAULT 0",
            )?;
        }
        // Version 16: preserve the automation definition at claim time so queued work cannot launch after an edit.
        if !has("automation_runs", "item_updated_at")? {
            conn.execute_batch(
                "ALTER TABLE automation_runs ADD COLUMN item_updated_at INTEGER NOT NULL DEFAULT 0",
            )?;
        }
        if !has("automation_runs", "item_data")? {
            conn.execute_batch(
                "ALTER TABLE automation_runs ADD COLUMN item_data TEXT NOT NULL DEFAULT '{}'",
            )?;
        }
        // Version 17: durable linked-computer task binding and receipt state.
        for (col, sql_type) in [
            ("peer_key", "TEXT"),
            ("chat_id", "TEXT"),
            ("run_id", "TEXT"),
            ("message_id", "TEXT"),
        ] {
            if !has("remote_tasks", col)? {
                conn.execute_batch(&format!(
                    "ALTER TABLE remote_tasks ADD COLUMN {col} {sql_type}"
                ))?;
            }
        }
        // Version 18: explicit opt-in for settle-time gate checks. Existing push/merge gates remain opt-out.
        if !has("gates", "run_on_settle")? {
            conn.execute_batch(
                "ALTER TABLE gates ADD COLUMN run_on_settle INTEGER NOT NULL DEFAULT 0",
            )?;
        }
        // Version 19: run-scoped associations. The tables and guards are in SCHEMA; legacy messages and artifacts are
        // intentionally left unassociated because their producing run cannot be recovered safely.
        // Version 20: identify a stopped remote receipt separately from a failed one while retaining failed task status.
        if !has("remote_tasks", "terminal_outcome")? {
            conn.execute_batch("ALTER TABLE remote_tasks ADD COLUMN terminal_outcome TEXT")?;
        }
        // Version 21: what a note is (fact, decision, preference, todo). Every note from before is free text ('').
        if !has("memory", "kind")? {
            conn.execute_batch("ALTER TABLE memory ADD COLUMN kind TEXT NOT NULL DEFAULT ''")?;
        }
        // Version 22 (polish 1.10): tokens written to the prompt cache. Usage stored before has none counted.
        if !has("usage", "cache_creation_tokens")? {
            conn.execute_batch(
                "ALTER TABLE usage ADD COLUMN cache_creation_tokens INTEGER NOT NULL DEFAULT 0",
            )?;
        }
        // Version 23 (polish 3.1, D2): the git worktree a writing side thread works in, and the checkout it was made from
        // and merges into. Every thread from before has none (it worked in its project folder).
        if !has("threads", "worktree")? {
            conn.execute_batch("ALTER TABLE threads ADD COLUMN worktree TEXT")?;
        }
        if !has("threads", "worktree_repo")? {
            conn.execute_batch("ALTER TABLE threads ADD COLUMN worktree_repo TEXT")?;
        }
        // Version 24 (slice 15): a note of no project is global only when written so. A note from before with no project,
        // chat or thread does not say where it was saved (the person's "Remember" did not record it), so it is from before
        // workspaces: kept and listed, given to no turn. Notes from before that name a project or a chat keep them.
        if !has("memory", "is_global")? {
            conn.execute_batch(
                "ALTER TABLE memory ADD COLUMN is_global INTEGER NOT NULL DEFAULT 0",
            )?;
        }
        // Version 25: the Canvas (`canvas_items`). The table is in SCHEMA, made on open; nothing older changes, and an
        // artifact from before is placed on its project's canvas the first time that canvas is listed.
        // Version 26 (software factory slice 1): tickets and their history. New tables only, nothing older changes.
        conn.execute_batch(crate::tickets::TICKETS_SCHEMA)?;
        // Version 27 (ticket 59): the chat index stems with porter, so "deploying" finds "deploys". The index is made again
        // and rebuilt from `memory`; no note changes.
        if v < 27 {
            conn.execute_batch(MEMORY_FTS_PORTER)?;
        }
        // Version 28 (ticket 60): the other words an agent gives a note. The column on `memory` and on `memory_history`
        // (made here when a database is older than that table, so the column can be added to the one that exists), then
        // the three-column index, rebuilt from `memory`.
        if !has("memory", "aliases")? {
            conn.execute_batch("ALTER TABLE memory ADD COLUMN aliases TEXT NOT NULL DEFAULT ''")?;
        }
        conn.execute_batch(MEMORY_HISTORY)?;
        if !has("memory_history", "aliases")? {
            conn.execute_batch(
                "ALTER TABLE memory_history ADD COLUMN aliases TEXT NOT NULL DEFAULT ''",
            )?;
        }
        if v < 28 {
            conn.execute_batch(MEMORY_FTS_ALIASES)?;
        }
        if v < 29 {
            migrate_legacy_bots(conn)?;
        }
        if !has("tickets", "board_order")? {
            conn.execute_batch(
                "ALTER TABLE tickets ADD COLUMN board_order INTEGER NOT NULL DEFAULT 0",
            )?;
            conn.execute_batch("UPDATE tickets SET board_order=id")?;
        }
        // Version 30: promote each bot to the shared teammate roster. The typed routine is kept in the
        // forward-compatible flattened profile field until the routine API consumes it.
        if v < 30 {
            let bots: Vec<(String, String, i64)> = conn
                .prepare("SELECT id, def, created_at FROM bots ORDER BY id")?
                .query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?
                .collect::<Result<_>>()?;
            for (id, definition, created_at) in bots {
                let bot: Value =
                    crate::json_from_str(&definition).map_err(|_| rusqlite::Error::InvalidQuery)?;
                let existing: Option<String> = conn
                    .query_row("SELECT profile FROM teammates WHERE id=?1", [&id], |r| {
                        r.get(0)
                    })
                    .optional()?;
                let mut profile = match existing {
                    Some(json) => crate::json_from_str::<Value>(&json)
                        .map_err(|_| rusqlite::Error::InvalidQuery)?,
                    None => serde_json::json!({
                        "id": id,
                        "name": bot["name"],
                        "role": "",
                        "color": (["#0A84FF", "#0891B2", "#0F9B8E", "#2B9963", "#529419", "#A68000", "#CC6E04", "#A0673A", "#E5484D", "#E93D82", "#CC3594", "#9A5BD0", "#6260E8", "#64748B"][created_at as usize % 14]),
                        "head": (["square", "rounded", "circle", "hexagon", "octagon", "diamond", "triangle"][created_at as usize % 7]),
                        "agent": bot["agent"].as_str().unwrap_or("claude"),
                        "model": null,
                        "effort": null,
                        "routing": null,
                        "created_at": created_at
                    }),
                };
                let object = profile
                    .as_object_mut()
                    .ok_or(rusqlite::Error::InvalidQuery)?;
                let migrated = serde_json::json!({
                    "trigger": bot["schedule"],
                    "watch": bot["sources"],
                    "may": "suggest",
                    "budget": bot["budget"],
                    "project": bot["project"],
                    "enabled": bot["enabled"]
                });
                let routines = object
                    .entry("routines")
                    .or_insert_with(|| Value::Array(Vec::new()));
                let list = routines
                    .as_array_mut()
                    .ok_or(rusqlite::Error::InvalidQuery)?;
                if !list.contains(&migrated) {
                    list.push(migrated);
                }
                let json =
                    crate::json_to_string(&profile).map_err(|_| rusqlite::Error::InvalidQuery)?;
                conn.execute(
                    "INSERT INTO teammates(id,profile,created_at,updated_at) VALUES(?1,?2,?3,?3) ON CONFLICT(id) DO UPDATE SET profile=excluded.profile,updated_at=excluded.updated_at",
                    rusqlite::params![id, json, created_at],
                )?;
            }
        }
        if v < 31 {
            conn.execute_batch(
                "UPDATE mem_entries SET owner_kind='teammate' WHERE owner_kind='bot';
                 INSERT INTO mem_homes(kind,id,home)
                   SELECT 'teammate',id,home FROM mem_homes WHERE kind='bot'
                   ON CONFLICT(kind,id) DO NOTHING;
                 DELETE FROM mem_homes WHERE kind='bot';",
            )?;
        }
        if v < 32 && !has("tickets", "acceptance")? {
            conn.execute_batch(
                "ALTER TABLE tickets ADD COLUMN acceptance TEXT NOT NULL DEFAULT '[]'",
            )?;
        }
        if v < 34 && !has("tickets", "approvals")? {
            conn.execute_batch(
                "ALTER TABLE tickets ADD COLUMN approvals TEXT NOT NULL DEFAULT '{}'",
            )?;
        }
        if v < 33 && !has("tickets", "factory_id")? {
            conn.execute_batch("ALTER TABLE tickets ADD COLUMN factory_id TEXT")?;
        }
        if !has("threads", "pinned")? {
            conn.execute_batch("ALTER TABLE threads ADD COLUMN pinned INTEGER NOT NULL DEFAULT 0")?;
        }
        if !conn
            .prepare(
                "SELECT 1 FROM sqlite_master WHERE name='bot_runs' AND sql LIKE '%AUTOINCREMENT%'",
            )?
            .exists([])?
        {
            conn.execute_batch("ALTER TABLE bot_runs RENAME TO bot_runs_old")?;
            conn.execute_batch(BOTS_SCHEMA)?;
            conn.execute_batch(
                "INSERT INTO bot_runs SELECT * FROM bot_runs_old; DROP TABLE bot_runs_old;",
            )?;
        }
        if v < 36 {
            conn.execute_batch(CHAT_V36)?;
            conn.execute(
                "INSERT OR IGNORE INTO thread_seen(thread_id,last_seen_id,seen_at)
                 SELECT m.thread_id, MAX(m.id), ?1 FROM messages m JOIN threads t ON t.id=m.thread_id
                 GROUP BY m.thread_id",
                [now()],
            )?;
        }
        for (table, col) in [
            ("goals", "due_at INTEGER"),
            ("tickets", "priority TEXT"),
            ("tickets", "captain TEXT"),
            ("tickets", "prompt TEXT"),
            ("tickets", "spec_by TEXT"),
        ] {
            let name = col.split(' ').next().unwrap_or(col);
            if v < 37 && !has(table, name)? {
                conn.execute_batch(&format!("ALTER TABLE {table} ADD COLUMN {col}"))?;
            }
        }
        if v < 38 {
            conn.execute_batch(crate::search::SCHEMA)?;
            conn.execute_batch(crate::notify::SCHEMA)?;
        }
        // `reviewed` is added on every open after this migration; a `mem_entries` from before it (schema 29) needs it
        // here, because step 40 reads every column.
        crate::memlayers::add_reviewed(conn)?;
        if v < 39 {
            crate::memlayers::upgrade(conn)?;
        }
        if v < 40 {
            crate::memlayers::oplog::synthesize(conn, true)?;
        }
        // Spaces slice 2: each thread in a workspace, and Personal.
        if !has("threads", "workspace")? {
            conn.execute_batch("ALTER TABLE threads ADD COLUMN workspace TEXT")?;
        }
        if !has("workspaces", "personal")? {
            conn.execute_batch(
                "ALTER TABLE workspaces ADD COLUMN personal INTEGER NOT NULL DEFAULT 0",
            )?;
        }
        if !has("workspaces", "personal_local")? {
            conn.execute_batch(
                "ALTER TABLE workspaces ADD COLUMN personal_local INTEGER NOT NULL DEFAULT 0",
            )?;
        }
        if v < 41 {
            crate::workspaces::upgrade(conn)?;
        }
        if !has("threads", "imported")? {
            conn.execute_batch("ALTER TABLE threads ADD COLUMN imported TEXT")?;
        }
        // J1: who asked for a queued session prompt, and the pull request a session's run opened.
        if has("turn_queue", "id")? && !has("turn_queue", "who")? {
            conn.execute_batch("ALTER TABLE turn_queue ADD COLUMN who TEXT")?;
        }
        if !has("threads", "pr")? {
            conn.execute_batch("ALTER TABLE threads ADD COLUMN pr TEXT")?;
        }
        conn.execute_batch(IMPORTED_V42)?;
        conn.execute_batch(IMPORTED_V43)?;
        // Version 45: a recalls row names the store its note id resolves in — 'memory' or 'mem' — since both
        // tables live while the flat one is the rollback path and their id sequences collide (ticket 1556).
        if !has("recalls", "of")? {
            conn.execute_batch("ALTER TABLE recalls ADD COLUMN of TEXT NOT NULL DEFAULT 'memory'")?;
        }
        // Version 46: a portable uid on every message, so the sync log carries this person's chats to their other
        // computers (S10). Rows from before get theirs when the log next opens or offers (oplog::msg_pending).
        if !has("messages", "uid")? {
            conn.execute_batch("ALTER TABLE messages ADD COLUMN uid TEXT")?;
        }
        // Version 47: the pull request's last read state, so surfaces draw it before `gh pr view` answers.
        if !has("threads", "pr_state")? {
            conn.execute_batch("ALTER TABLE threads ADD COLUMN pr_state TEXT")?;
        }
        // Version 48: the look a person picks for a project; NULL until they do (the name gives the default).
        if !has("projects", "icon")? {
            conn.execute_batch("ALTER TABLE projects ADD COLUMN icon TEXT")?;
        }
        if !has("projects", "color")? {
            conn.execute_batch("ALTER TABLE projects ADD COLUMN color TEXT")?;
        }
        // Version 49: the tile's style (a project need not wear a coloured background): 'plain' draws
        // the glyph in the colour on no fill; NULL is the filled tile.
        if !has("projects", "style")? {
            conn.execute_batch("ALTER TABLE projects ADD COLUMN style TEXT")?;
        }
        // Version 50: a settled thread and a thread's colour; the person writing to a settled thread unsettles it.
        if !has("threads", "settled_at")? {
            conn.execute_batch("ALTER TABLE threads ADD COLUMN settled_at INTEGER")?;
        }
        if !has("threads", "color")? {
            conn.execute_batch("ALTER TABLE threads ADD COLUMN color TEXT")?;
        }
        // Version 57: only a message written after the settle reopens it: one from before that arrives later (another
        // computer's, folded in by the device sync) leaves it settled. `thread_unsettle` reopened on any message.
        conn.execute_batch(
            "DROP TRIGGER IF EXISTS thread_unsettle;
             CREATE TRIGGER IF NOT EXISTS thread_unsettle_after AFTER INSERT ON messages WHEN new.role='user' BEGIN
               UPDATE threads SET settled_at=NULL WHERE id=new.thread_id AND settled_at < new.created_at; END;",
        )?;
        conn.execute_batch("CREATE UNIQUE INDEX IF NOT EXISTS messages_uid ON messages(uid)")?;
        // Version 51: Lead's first preset named the demo's topics and Pilots. Only the exact legacy job is
        // rewritten; a job the person edited is theirs.
        if v < 51 {
            conn.execute(
                "UPDATE teammates SET profile=json_set(profile,'$.job',?1) WHERE id='lead' AND json_extract(profile,'$.job')=?2",
                params![crate::pilots::LEAD_JOB, crate::pilots::LEGACY_LEAD_JOB],
            )?;
        }
        // Version 52: join links go; a row made before would still admit through a code nobody else knows.
        if v < 52 {
            conn.execute_batch("DELETE FROM invite_links")?;
        }
        // Version 53: a thread an older build deleted is kept as gone, and its portable id's mapping goes.
        if v < 53 {
            conn.execute_batch(crate::memlayers::oplog::GONE_V53)?;
        }
        // Version 54: indexes for ranged per-page chat reads.
        if v < 54 {
            conn.execute_batch(CHAT_RANGE_INDEXES_V54)?;
        }
        if !has("threads", "created_at")? {
            conn.execute_batch(
                "ALTER TABLE threads ADD COLUMN created_at INTEGER NOT NULL DEFAULT 0",
            )?;
            conn.execute_batch("UPDATE threads SET created_at = COALESCE(updated_at, 0)")?;
        }
        if v < 55 {
            conn.execute_batch(crate::rooms::SCHEMA_V55)?;
            crate::rooms::backfill_conn(conn)?;
        }
        // Version 56: `room_stage_tabs` names the artifact a tab shows and checks its kind.
        if v < 56 {
            crate::rooms::stage_tabs_v56(conn)?;
        }
        // Version 58: a routine run records the version of what it does (`teammates::routine_rev`).
        if !has("routine_runs", "rev")? {
            conn.execute_batch("ALTER TABLE routine_runs ADD COLUMN rev TEXT")?;
        }
        // Version 58: a routine with no access only looks. One stored before the field ran with its Pilot's access,
        // which nobody chose for it: it only looks too, and says so until the person saves it (fail closed).
        if v < 58 {
            conn.execute(
                "UPDATE teammates SET profile=json_set(profile,'$.routine.access','read','$.routine.notice',?1)
                 WHERE CASE WHEN json_valid(profile) THEN json_type(profile,'$.routine')='object'
                   AND json_type(profile,'$.routine.access') IS NULL ELSE 0 END",
                [crate::teammates::ACCESS_NOTICE],
            )?;
        }
        if v < 59 {
            // Keep existing ids: pending origins, permission modes and open windows refer to them.
            conn.execute_batch(
                "ALTER TABLE turn_queue RENAME TO turn_queue_old;
                 CREATE TABLE turn_queue(
                   id INTEGER PRIMARY KEY AUTOINCREMENT, thread_id INTEGER NOT NULL REFERENCES threads(id) ON DELETE CASCADE,
                   text TEXT NOT NULL, position INTEGER NOT NULL, created_at INTEGER NOT NULL, who TEXT);
                 INSERT INTO turn_queue(id,thread_id,text,position,created_at,who)
                   SELECT id,thread_id,text,position,created_at,who FROM turn_queue_old;
                 DROP TABLE turn_queue_old;
                 CREATE INDEX turn_queue_thread ON turn_queue(thread_id, position);",
            )?;
        }
        conn.execute_batch(&format!("PRAGMA user_version={SCHEMA_VERSION}"))?;
        Ok(())
    };
    run()?;
    tx.commit()
}

/// A guest a shared thread kept as "me" (any case or spaces) before peers' ids were reserved (`seq_peer::peer_person_id`)
/// is "me-2" from now on: its member in the thread's chat, its lines there and its kept-line mark. Found by that mark
/// (`share:line:<thread>:<id>`, which only a guest's kept line sets), so the owner's own "me" elsewhere stays; once
/// renamed nothing is found again, so it runs on every open at the cost of one indexed read.
pub(crate) fn guest_me_on_open(conn: &Connection) -> Result<()> {
    let marks: Vec<(String, String)> = conn
        .prepare("SELECT key, value FROM app_kv WHERE key LIKE 'share:line:%'")?
        .query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?
        .collect::<Result<_>>()?;
    for (key, value) in marks {
        let Some((thread, from)) = key
            .strip_prefix("share:line:")
            .and_then(|r| r.split_once(':'))
        else {
            continue;
        };
        if !from.trim().eq_ignore_ascii_case("me") {
            continue;
        }
        let tx = Transaction::new_unchecked(conn, rusqlite::TransactionBehavior::Immediate)?;
        tx.execute(
            "UPDATE OR IGNORE chat_members SET id='me-2' WHERE chat_id=?1 AND id=?2 AND kind='person'",
            params![format!("n{thread}"), from],
        )?;
        tx.execute(
            "UPDATE messages SET author='me-2' WHERE thread_id=?1 AND author=?2",
            params![thread, from],
        )?;
        tx.execute("DELETE FROM app_kv WHERE key=?1", [&key])?;
        tx.execute(
            "INSERT OR REPLACE INTO app_kv(key, value) VALUES(?1, ?2)",
            params![format!("share:line:{thread}:me-2"), value],
        )?;
        tx.commit()?;
    }
    Ok(())
}

/// The shape a `bots` row held while the engine existed; the migration reads only these fields.
#[derive(serde::Deserialize)]
struct LegacyBot {
    name: String,
    #[serde(default)]
    agent: Option<String>,
    schedule: serde_json::Value,
    sources: Vec<String>,
    budget: crate::scheduler::Budget,
    #[serde(default)]
    project: Option<String>,
    enabled: bool,
}

fn migrate_legacy_bots(conn: &Connection) -> Result<()> {
    let bots: Vec<(String, String, i64)> = conn
        .prepare("SELECT id, def, created_at FROM bots ORDER BY id")?
        .query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?
        .collect::<Result<_>>()?;
    for (id, json, created_at) in bots {
        if conn
            .prepare("SELECT 1 FROM teammates WHERE id=?1")?
            .exists([&id])?
        {
            continue;
        }
        let bot: LegacyBot = crate::json_from_str(&json).map_err(|e| {
            rusqlite::Error::FromSqlConversionFailure(0, rusqlite::types::Type::Text, Box::new(e))
        })?;
        let profile = serde_json::json!({
            "id": id,
            "name": bot.name,
            "role": "",
            "color": "#0A84FF",
            "head": "square",
            "agent": bot.agent.unwrap_or_else(|| "claude".into()),
            "model": null,
            "effort": null,
            "routing": null,
            "routines": [{
                "trigger": bot.schedule,
                "watch": bot.sources,
                "may": "suggest",
                "budget": bot.budget,
                "project": bot.project,
                "enabled": bot.enabled
            }],
            "created_at": created_at
        });
        conn.execute(
            "INSERT INTO teammates(id,profile,created_at,updated_at) VALUES(?1,?2,?3,?3)",
            rusqlite::params![id, profile.to_string(), created_at],
        )?;
    }
    Ok(())
}

const ARTIFACT_COLS: &str = "SELECT id,thread_id,key,version,title,path,kind,language,content,added,removed,size,sha256,truncated FROM artifacts";

fn artifact_row(r: &rusqlite::Row<'_>) -> Result<Artifact> {
    Ok(Artifact {
        id: r.get(0)?,
        thread_id: r.get(1)?,
        key: r.get(2)?,
        version: r.get(3)?,
        title: r.get(4)?,
        path: r.get(5)?,
        kind: r.get(6)?,
        language: r.get(7)?,
        content: r.get(8)?,
        added: r.get(9)?,
        removed: r.get(10)?,
        size: r.get(11)?,
        sha256: r.get(12)?,
        truncated: r.get(13)?,
    })
}

fn artifact_meta_row(r: &rusqlite::Row<'_>) -> Result<ArtifactMeta> {
    Ok(ArtifactMeta {
        id: r.get(0)?,
        thread_id: r.get(1)?,
        key: r.get(2)?,
        version: r.get(3)?,
        title: r.get(4)?,
        path: r.get(5)?,
        kind: r.get(6)?,
        language: r.get(7)?,
        added: r.get(8)?,
        removed: r.get(9)?,
        size: r.get(10)?,
        sha256: r.get(11)?,
        truncated: r.get(12)?,
    })
}

#[allow(clippy::too_many_arguments)]
fn add_artifact_in(
    conn: &Connection,
    thread_id: i64,
    key: &str,
    title: &str,
    path: &str,
    kind: &str,
    language: &str,
    content: &str,
    require_full_identity: bool,
) -> Result<Artifact> {
    for (name, value, max) in [
        ("artifact key", key, crate::artifacts::MAX_KEY_BYTES),
        ("artifact path", path, crate::artifacts::MAX_PATH_BYTES),
        ("artifact title", title, crate::artifacts::MAX_TITLE_BYTES),
        ("artifact kind", kind, crate::artifacts::MAX_KIND_BYTES),
        (
            "artifact language",
            language,
            crate::artifacts::MAX_LANGUAGE_BYTES,
        ),
    ] {
        if value.len() > max {
            return Err(rusqlite::Error::InvalidParameterName(format!(
                "{name} exceeds {max} bytes"
            )));
        }
    }
    let size = content.len() as i64;
    let sha256 = crate::proof::sha256_hex(content.as_bytes());
    let truncated = content.len() > crate::artifacts::MAX_BYTES;
    let content = crate::artifacts::cut_to(content, crate::artifacts::MAX_BYTES);
    let prev: Option<(i64, String, i64, String)> = conn.query_row(
        "SELECT version, content, size, sha256 FROM artifacts WHERE thread_id=?1 AND key=?2 ORDER BY version DESC LIMIT 1",
        params![thread_id, key], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
    ).optional()?;
    if prev.as_ref().is_some_and(|(_, old, old_size, old_sha256)| {
        old == content
            && (!require_full_identity
                || (!old_sha256.is_empty() && *old_size == size && old_sha256 == &sha256))
    }) {
        if let Some(same) = conn
            .prepare_cached(&format!(
                "{ARTIFACT_COLS} WHERE thread_id=?1 AND key=?2 ORDER BY version DESC LIMIT 1"
            ))?
            .query_row(params![thread_id, key], artifact_row)
            .optional()?
        {
            return Ok(same);
        }
    }
    let (version, (added, removed)) = match &prev {
        Some((v, old, _, _)) => (v + 1, crate::artifacts::line_diff(old, content)),
        None => (1, crate::artifacts::line_diff("", content)),
    };
    conn.execute(
        "INSERT INTO artifacts(thread_id,key,version,title,path,kind,language,content,added,removed,created_at,size,sha256,truncated) VALUES(?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?12,?13,?14)",
        params![thread_id, key, version, title, path, kind, language, content, added, removed, now(), size, sha256, truncated],
    )?;
    Ok(Artifact {
        id: conn.last_insert_rowid(),
        thread_id,
        key: key.into(),
        version,
        title: title.into(),
        path: path.into(),
        kind: kind.into(),
        language: language.into(),
        content: content.into(),
        added,
        removed,
        size,
        sha256,
        truncated,
    })
}

/// The one `threads.status` write for a caller already inside a transaction: `to` lands with `at` in `updated_at`
/// and the count of rows changed comes back. In debug and test builds a move `status_move` does not allow is
/// refused before anything is written; in release it is only logged.
pub fn set_thread_status_tx(
    tx: &Transaction<'_>,
    id: i64,
    to: ThreadStatus,
    at: i64,
) -> Result<usize> {
    write_thread_status(tx, id, to.as_str(), at)
}

/// Read the stored status in the same transaction, then write `to`. A move between two parseable statuses that
/// `status_move` does not allow is refused in debug/test builds and only logged in release; a value outside the
/// enum (a stopped automation's "stopped") cannot be judged and is written as given.
fn write_thread_status(tx: &Transaction<'_>, id: i64, to: &str, at: i64) -> Result<usize> {
    let from: Option<ThreadStatus> = tx
        .query_row("SELECT status FROM threads WHERE id=?1", [id], |r| {
            r.get::<_, String>(0)
        })
        .optional()?
        .as_deref()
        .and_then(ThreadStatus::parse);
    if let (Some(from), Some(to)) = (from, ThreadStatus::parse(to)) {
        if from != to && !status_move(from, to) {
            if cfg!(debug_assertions) {
                return Err(rusqlite::Error::InvalidParameterName(format!(
                    "illegal thread status move {} -> {}",
                    from.as_str(),
                    to.as_str()
                )));
            }
            eprintln!(
                "sequence: illegal thread status move {} -> {} on thread {id}",
                from.as_str(),
                to.as_str()
            );
        }
    }
    if matches!(to, "waiting" | "failed" | "stopped") {
        checkpoint_progress(tx, id)?;
    }
    tx.execute(
        "UPDATE threads SET status=?2,updated_at=?3 WHERE id=?1",
        params![id, to, at],
    )
}

fn checkpoint_progress(tx: &Transaction<'_>, thread: i64) -> Result<()> {
    tx.execute(
        "UPDATE run_checkpoints AS c SET (last,completed)=(
           SELECT COALESCE(MAX(m.id),c.prompt),
             MAX(CASE WHEN m.kind='step' AND json_valid(m.body)
                      THEN CASE WHEN json_extract(m.body,'$.status')='done' THEN m.id END END)
           FROM run_messages r JOIN messages m ON m.id=r.msg_id
           WHERE r.thread_id=c.thread_id AND r.run_id=c.run AND m.id>=c.prompt
             AND m.kind IN ('text','step','plan','done','error'))
         WHERE c.thread_id=?1",
        [thread],
    )?;
    Ok(())
}

/// [`Store::reply_uid_of`]'s query: the row's own uid once logged; else the uid bound to the newest bound row at or
/// before it in its thread, which is its reply's first ([`replies`]), when that row is a piece by the same writer. The
/// bindings are walked back from the row (CROSS JOIN keeps them first), never the reply's pieces.
const REPLY_UID_OF: &str = concat!(
    "SELECT COALESCE(NULLIF(m.uid,''),
        (SELECT CASE WHEN b.msg_id=m.id OR (",
    crate::memlayers::oplog::piece!("m"),
    " AND ",
    crate::memlayers::oplog::piece!("f"),
    " AND f.author IS m.author
                       AND (SELECT MIN(r.run_id) FROM run_messages r WHERE r.msg_id=f.id)
                        IS (SELECT MIN(r.run_id) FROM run_messages r WHERE r.msg_id=m.id))
                     THEN b.uid END
         FROM sync_msg_uid b CROSS JOIN messages f ON f.id=b.msg_id
         WHERE b.msg_id<=m.id AND f.thread_id=m.thread_id ORDER BY b.msg_id DESC LIMIT 1))
 FROM messages m WHERE m.id=?1 AND m.role='agent' AND m.kind='text'"
);

/// A turn's exit as its thread's stored status: `stopped` for a stop (the person's or its lead's), `done` for a clean
/// end, else `failed`. A stopped turn is neither done nor failed.
fn exit_status(
    code: Option<i32>,
    termination: Option<crate::event::ExitTermination>,
    errored: bool,
) -> ThreadStatus {
    match termination {
        Some(crate::event::ExitTermination::Stopped) => ThreadStatus::Stopped,
        _ if code == Some(0) && !errored => ThreadStatus::Done,
        _ => ThreadStatus::Failed,
    }
}

impl Store {
    pub fn begin_checkpoint(
        &self,
        thread: i64,
        run: &str,
        prompt: i64,
        side: &crate::context_handoff::Side,
        project: &str,
        work: &str,
    ) -> Result<()> {
        self.conn.execute(
            "INSERT OR REPLACE INTO run_checkpoints(thread_id,run,prompt,last,agent,model,effort,project,work)
             VALUES(?1,?2,?3,?3,?4,?5,?6,?7,?8)",
            params![
                thread, run, prompt, side.agent,
                crate::proof::redact_secrets(&side.model),
                side.effort.as_deref().map(crate::proof::redact_secrets),
                crate::proof::redact_secrets(project),
                crate::proof::redact_secrets(work)
            ],
        )?;
        Ok(())
    }

    pub fn run_checkpoint(&self, thread: i64) -> Result<Option<RunCheckpoint>> {
        self.conn.query_row(
            "SELECT run,prompt,last,completed,agent,model,effort,project,work FROM run_checkpoints
             WHERE thread_id=?1 AND prompt=?2",
            params![thread, self.handoff_mark(thread)?],
            |r| Ok(RunCheckpoint {
                run: r.get(0)?,
                prompt: r.get(1)?,
                last: r.get(2)?,
                completed: r.get(3)?,
                side: crate::context_handoff::Side {
                    agent: r.get(4)?,
                    model: r.get(5)?,
                    effort: r.get(6)?,
                },
                project: r.get(7)?,
                work: r.get(8)?,
            }),
        ).optional()
    }

    /// A harness server for a run whose steps show in its thread: thread tools write no activity row there.
    pub fn set_steps_shown_here(&mut self, on: bool) {
        self.steps_here = on;
    }

    pub fn open(path: impl AsRef<Path>) -> Result<Self> {
        let path = path.as_ref();
        let conn = Connection::open(path)?;
        init_alone(path, &conn)?;
        let runlog = path.parent().map(|d| d.join("runlogs"));
        let mut s = Self {
            conn,
            runlog,
            hook: None,
            steps_here: false,
            auto_thread_backfill: false,
            message_tell: Default::default(),
            pending_text: Default::default(),
            workers: Default::default(),
            specs: None,
        };
        // Linking a device must not copy every local thread into the op log. Persist the flag before any
        // import so a rebuild on this connection sees the same answer as `mem_ops_since`.
        s.set_auto_thread_backfill(false);
        // The flat `memory` notes move into the layered store once, best effort (the one-engine cutover).
        s.import_memory_once();
        // Memory holds facts: the chat-line copies older builds kept go, once (`memfacts`).
        s.mem_forget_said_lines_once();
        Ok(s)
    }
    /// A second, read-only connection to a store file a writer already opened and migrated ([`Store::open`]): the
    /// UI's reads, which WAL lets run while the writer holds its lock or a write transaction (ticket 1055). It runs no
    /// schema step and no migration, and any write through it fails.
    pub fn open_read_only(path: impl AsRef<Path>) -> Result<Self> {
        Self::open_existing(path.as_ref(), rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY)
    }

    pub(crate) fn open_existing(
        path: &std::path::Path,
        flags: rusqlite::OpenFlags,
    ) -> Result<Self> {
        let conn =
            Connection::open_with_flags(path, flags | rusqlite::OpenFlags::SQLITE_OPEN_NO_MUTEX)?;
        conn.busy_timeout(std::time::Duration::from_secs(5))?;
        // The writer's run log, for reading: nothing through this connection writes it ([`Store::runlog_to_write`]).
        let runlog = path.parent().map(|d| d.join("runlogs"));
        Ok(Self {
            conn,
            runlog,
            hook: None,
            steps_here: false,
            auto_thread_backfill: false,
            message_tell: Default::default(),
            pending_text: Default::default(),
            workers: Default::default(),
            specs: None,
        })
    }
    pub fn memory_db() -> Result<Self> {
        let conn = Connection::open_in_memory()?;
        init(&conn)?;
        let mut s = Self {
            conn,
            runlog: None,
            hook: None,
            steps_here: false,
            auto_thread_backfill: false,
            message_tell: Default::default(),
            pending_text: Default::default(),
            workers: Default::default(),
            specs: Some(std::sync::Arc::new(crate::connectors::MemSecrets::default())),
        };
        s.set_auto_thread_backfill(false);
        Ok(s)
    }

    pub fn set_auto_thread_backfill(&mut self, enabled: bool) {
        self.auto_thread_backfill = enabled;
        let value = if enabled { "1" } else { "0" };
        // Best effort: a failed write still leaves the in-memory flag, and a missing key reads as off.
        let _ = self.conn.execute(
            "INSERT INTO app_kv(key,value) VALUES(?1,?2)
             ON CONFLICT(key) DO UPDATE SET value=excluded.value",
            params![crate::memlayers::oplog::AUTO_THREAD_BACKFILL, value],
        );
    }

    pub fn auto_thread_backfill(&self) -> bool {
        self.auto_thread_backfill
    }

    /// The process-local fence of automation run ids this store's workers own, scoped to this store
    /// so separate stores never share run-id space.
    pub fn automation_worker_fence(
        &self,
    ) -> std::sync::Arc<crate::sync::Mutex<std::collections::HashSet<i64>>> {
        self.workers.clone()
    }

    /// The database file this store reads, when it has one (`None` in memory).
    pub fn db_path(&self) -> Option<String> {
        self.conn
            .path()
            .filter(|p| !p.is_empty())
            .map(str::to_string)
    }

    /// Moves whenever the data this connection reads may have changed: another connection's commit
    /// (`PRAGMA data_version`) or a write through this one (`total_changes`). A reader compares two marks to know
    /// whether what it built from the store is still current.
    pub fn change_mark(&self) -> Result<(i64, u64)> {
        let version = self
            .conn
            .query_row("PRAGMA data_version", [], |r| r.get(0))?;
        Ok((version, self.conn.total_changes()))
    }

    /// The run-log directory this store writes, when it has one.
    pub fn runlog_root(&self) -> Option<&std::path::Path> {
        self.runlog.as_deref()
    }

    /// The run log this store writes: none through a read-only connection ([`Store::open_read_only`]), which only reads it.
    fn runlog_to_write(&self) -> Option<&std::path::Path> {
        let read_only = self.conn.is_readonly(rusqlite::MAIN_DB).unwrap_or(true);
        self.runlog.as_deref().filter(|_| !read_only)
    }

    pub fn run_verdicts(&self, id: i64) -> std::result::Result<serde_json::Value, String> {
        use crate::runlog::{ClaimPayload, Kind, RunLog};

        if id <= 0 || self.thread(id).map_err(|e| e.to_string())?.is_none() {
            return Err("thread not found".into());
        }
        let root = self.runlog_root().ok_or("run log unavailable")?;
        let mut records = RunLog::at(root)
            .read(id, 0, None)
            .map_err(|e| e.to_string())?;
        for record in &mut records {
            if let Some(blob) = &record.blob {
                record.text = std::fs::read_to_string(root.join("blobs").join(blob))
                    .map_err(|e| e.to_string())?;
            }
        }
        let verdicts = crate::runlog::verdicts(&records)?;
        let mut texts = std::collections::HashMap::new();
        for record in records.iter().filter(|r| r.kind == Kind::Claim) {
            let claim: ClaimPayload =
                crate::json_from_str(&record.text).map_err(|e| e.to_string())?;
            texts.entry(claim.claim_id).or_insert(claim.text);
        }
        let claims: Vec<_> = verdicts.claims.into_iter().map(|(id, verdict)| {
            serde_json::json!({"text": texts.remove(&id).unwrap(), "claim_id": id, "verdict": verdict})
        }).collect();
        Ok(
            serde_json::json!({"claims": claims, "verified": verdicts.verified, "total": verdicts.total}),
        )
    }

    /// Point this store at a run-log directory (tests, or an in-memory store that still writes the log).
    pub fn with_runlog(mut self, root: impl Into<std::path::PathBuf>) -> Self {
        self.runlog = Some(root.into());
        self
    }

    fn turn_identity_key(thread_id: i64) -> String {
        format!("turn.identity.{thread_id}")
    }

    /// The agent and model the last turn on this thread ran.
    pub fn last_turn_identity(&self, thread_id: i64) -> Option<(String, String)> {
        let line = self
            .kv(&Self::turn_identity_key(thread_id))
            .ok()
            .flatten()?;
        let (a, m) = line.split_once('\t')?;
        Some((a.to_string(), m.to_string()))
    }

    /// Remember the agent and model this turn is about to run.
    pub fn remember_turn_identity(&self, thread_id: i64, agent: &str, model: &str) {
        let _ = self.set_kv(
            &Self::turn_identity_key(thread_id),
            &format!("{agent}\t{model}"),
        );
    }

    /// Write a model-change switch when the agent or model changed, then the newest continue
    /// reason (a full context window, a model change, or a usage failover).
    pub fn prepare_continue(
        &self,
        thread_id: i64,
        agent: &str,
        model: &str,
    ) -> Option<(String, crate::runlog::ContinueWhy)> {
        let root = self.runlog_to_write()?;
        if let Some((prev_agent, prev_model)) = self.last_turn_identity(thread_id) {
            if prev_agent != agent || prev_model != model {
                let _ = crate::runlog::RunLog::at(root).append(
                    thread_id,
                    crate::runlog::switch_record(
                        &prev_agent,
                        agent,
                        crate::runlog::ContinueWhy::Model,
                    ),
                );
            }
        }
        self.remember_turn_identity(thread_id, agent, model);
        crate::runlog::last_continue(root, thread_id)
    }

    fn runlog_sink_event(
        &self,
        thread_id: i64,
        provider: &str,
        run: Option<&str>,
        ev: &AgentEvent,
    ) {
        if let Some(root) = self.runlog_to_write() {
            crate::runlog::sink_run_event(root, thread_id, provider, run, ev);
        }
    }

    fn runlog_sink_user(&self, thread_id: i64, text: &str, by: Option<&str>) {
        let Some(root) = self.runlog_to_write() else {
            return;
        };
        let provider = self.runlog_provider(thread_id);
        crate::runlog::sink_user_by(root, thread_id, &provider, text, by);
    }

    /// The agent a run-log line belongs to when the caller did not name one: the agent of the thread's newest turn
    /// (`prepare_continue` notes it before the turn's first line), else the thread's stored agent. A Pilot or a
    /// switched thread runs on another agent than the one the thread was made with.
    fn runlog_provider(&self, thread_id: i64) -> String {
        self.last_turn_identity(thread_id)
            .map(|(agent, _)| agent)
            .filter(|a| !a.is_empty())
            .or_else(|| self.thread(thread_id).ok().flatten().map(|t| t.agent))
            .unwrap_or_default()
    }

    fn runlog_sink_assistant(&self, thread_id: i64, agent: Option<&str>, text: &str) {
        if text.is_empty() {
            return;
        }
        let provider = agent
            .map(str::to_string)
            .unwrap_or_else(|| self.runlog_provider(thread_id));
        self.runlog_sink_event(
            thread_id,
            &provider,
            None,
            &AgentEvent::Text {
                delta: text.to_string(),
                phase: None,
            },
        );
    }

    /// A past session as one thread (836), unless its key was imported before (`false`: left as it is, also when its
    /// file grew since or its thread was discarded: `imported_keys` forgets none). The thread and its messages carry
    /// the session's own times, so it sorts where it belongs; it is idle and seen already (never unread). Naming its
    /// key last seals it: `imported_read_only` refuses every later message.
    pub fn import_session(&self, agent: &str, s: &crate::history_import::Session) -> Result<bool> {
        Ok(self
            .import_project_session(agent, s, &s.key, "", "", None)?
            .is_some())
    }

    /// Keep the old filename key too, so a session imported through either entry point stays imported.
    pub fn import_project_session(
        &self,
        agent: &str,
        s: &crate::history_import::Session,
        file_key: &str,
        folder: &str,
        model: &str,
        batch: Option<&str>,
    ) -> Result<Option<i64>> {
        let tx = self.conn.unchecked_transaction()?;
        let known = "SELECT 1 FROM imported_keys WHERE key IN (?1,?2)";
        if tx.prepare_cached(known)?.exists([&s.key, file_key])? {
            return Ok(None);
        }
        let project = (!folder.is_empty()).then_some(folder);
        let last = s
            .lines
            .iter()
            .map(|l| l.at)
            .max()
            .unwrap_or_default()
            .max(s.at);
        tx.execute(
            "INSERT INTO threads(title,agent,created_at,updated_at,project) VALUES(?1,?2,?3,?4,?5)",
            params![
                s.title,
                agent,
                s.at,
                if project.is_some() { last } else { s.at },
                project
            ],
        )?;
        let id = tx.last_insert_rowid();
        if let Some(path) = project {
            let name = std::path::Path::new(path)
                .file_name()
                .and_then(|n| n.to_str())
                .unwrap_or(path);
            let created = self.add_project(path, name, path)?;
            if let Some(batch) = batch {
                tx.execute(
                    "INSERT INTO import_receipts(key,batch,file_key,thread,project,created_project,at)
                     VALUES(?1,?2,?3,?4,?5,(SELECT created_at FROM projects WHERE id=?5 AND ?6),?7)",
                    params![s.key,batch,file_key,id,path,created,now()],
                )?;
            }
            self.set_kv(&Self::turn_identity_key(id), &format!("{agent}\t{model}"))?;
        }
        for l in &s.lines {
            let at = if l.at == 0 { s.at } else { l.at };
            tx.execute(
                // A uid of its own, never logged: the line never travels, and waits for nothing.
                "INSERT INTO messages(thread_id,role,kind,body,created_at,uid)
                 VALUES(?1,?2,'text',?3,?4,lower(hex(randomblob(16))))",
                params![id, l.role, l.text, at],
            )?;
        }
        tx.execute(
            "INSERT INTO thread_seen(thread_id,last_seen_id,seen_at) VALUES(?1,?2,?3)",
            params![id, tx.last_insert_rowid(), s.at],
        )?;
        tx.execute(
            "UPDATE threads SET imported=?2 WHERE id=?1",
            params![id, s.key],
        )?;
        tx.execute(
            "INSERT OR IGNORE INTO imported_keys(key) VALUES(?1),(?2)",
            [&s.key, file_key],
        )?;
        tx.commit()?;
        Ok(Some(id))
    }
    pub fn import_batches(&self) -> Result<Vec<ImportBatch>> {
        let mut stmt = self.conn.prepare(
            "SELECT batch, COUNT(*), MAX(at) FROM import_receipts GROUP BY batch ORDER BY MAX(rowid) DESC"
        )?;
        let rows = stmt.query_map([], |r| {
            Ok(ImportBatch {
                batch: r.get(0)?,
                count: r.get(1)?,
                at: r.get(2)?,
            })
        })?;
        rows.collect()
    }

    pub fn undo_import(&self, batch: &str) -> Result<Vec<String>> {
        let tx = self.conn.unchecked_transaction()?;
        let ids = tx.prepare("SELECT t.id FROM import_receipts r JOIN threads t ON t.id=r.thread AND t.imported=r.key WHERE r.batch=?1")?
            .query_map([batch], |r| r.get::<_,i64>(0))?.collect::<Result<Vec<_>>>()?;
        for id in &ids {
            // A continuation or other independently created thread must survive.
            tx.execute("UPDATE threads SET parent_id=NULL WHERE parent_id=?1", [id])?;
            Self::discard_in(&tx, *id)?;
        }
        tx.execute("DELETE FROM imported_keys WHERE key IN (
          SELECT key FROM import_receipts WHERE batch=?1 UNION ALL SELECT file_key FROM import_receipts WHERE batch=?1)",[batch])?;
        tx.execute("DELETE FROM projects WHERE (id,created_at) IN (
          SELECT project,created_project FROM import_receipts WHERE batch=?1 AND created_project IS NOT NULL)
          AND NOT EXISTS(SELECT 1 FROM threads WHERE project=projects.id)",[batch])?;
        // If another batch still uses this folder, its last undo can remove the empty project.
        tx.execute("UPDATE import_receipts AS r SET created_project=(
          SELECT created_project FROM import_receipts WHERE batch=?1 AND project=r.project AND created_project IS NOT NULL)
          WHERE r.batch<>?1 AND r.created_project IS NULL AND r.rowid IN (
          SELECT MIN(rowid) FROM import_receipts WHERE batch<>?1 GROUP BY project)",[batch])?;
        tx.execute("DELETE FROM import_receipts WHERE batch=?1", [batch])?;
        tx.commit()?;
        Ok(ids.iter().map(ToString::to_string).collect())
    }

    /// An observed session is already represented locally, even if its run fails or its resume record expires.
    pub(crate) fn remember_session(&self, agent: &str, session: &str) -> Result<()> {
        if matches!(agent, "claude" | "codex") && !session.is_empty() {
            self.conn.execute(
                "INSERT OR IGNORE INTO imported_keys(key) VALUES(?1)",
                [format!("{agent}:{session}")],
            )?;
        }
        Ok(())
    }

    /// Snapshot the keys once for discovery, including discarded threads.
    pub fn imported_keys(&self) -> Result<std::collections::HashSet<String>> {
        let mut stmt = self.conn.prepare("SELECT key FROM imported_keys")?;
        let keys = stmt.query_map([], |row| row.get(0))?;
        let mut seen = keys.collect::<Result<_>>()?;
        self.include_saved_sessions(&mut seen)?;
        Ok(seen)
    }

    pub fn imported_thread_ids(&self) -> Result<std::collections::HashSet<i64>> {
        let mut stmt = self
            .conn
            .prepare("SELECT id FROM threads WHERE imported IS NOT NULL")?;
        let rows = stmt.query_map([], |row| row.get(0))?;
        rows.collect()
    }

    /// The key of the past session a thread was imported from (`claude:<session id>`); `None` for a thread made here.
    pub fn imported_key(&self, thread_id: i64) -> Result<Option<String>> {
        let key = "SELECT imported FROM threads WHERE id=?1";
        let got = self.conn.query_row(key, [thread_id], |r| r.get(0));
        Ok(got.optional()?.flatten())
    }
    pub fn create_thread(&self, title: &str, agent: &str, parent_id: Option<i64>) -> Result<i64> {
        self.create_thread_as(title, agent, parent_id, "chat", None)
    }
    /// A thread of a given kind (one of [`THREAD_KINDS`], anything else is an error) in a project folder.
    pub fn create_thread_as(
        &self,
        title: &str,
        agent: &str,
        parent_id: Option<i64>,
        kind: &str,
        project: Option<&str>,
    ) -> Result<i64> {
        kind_ok(kind)?;
        let tx = Savepoint::new(&self.conn, "new_thread")?;
        let id = self.insert_thread(title, agent, parent_id, kind, project, "idle")?;
        tx.release()?;
        Ok(id)
    }

    /// A new thread that runs on the linked computer `device`, in `folder` there when one was picked, a checkout of
    /// `repo` (`git:host/owner/repo`) as that computer reported it. The thread and where it runs are one transaction:
    /// nothing is made when any part fails, and its first `thread` op already names that repository.
    pub fn create_thread_on(
        &self,
        title: &str,
        agent: &str,
        kind: &str,
        folder: Option<&str>,
        device: &str,
        repo: Option<&str>,
    ) -> Result<i64> {
        kind_ok(kind)?;
        let tx = Savepoint::new(&self.conn, "new_thread_on")?;
        let id = self.insert_thread(title, agent, None, kind, folder, "idle")?;
        self.set_kv(&run_on_key(id), device)?;
        if let Some(folder) = folder {
            self.set_kv(&run_on_folder_key(id), &format!("{device}\t{folder}"))?;
            if let Some(repo) = repo {
                self.set_kv(&run_on_repo_key(id), repo)?;
            }
        }
        tx.release()?;
        Ok(id)
    }

    /// Where thread `id` works on the linked computer it was started on, if it was ([`RunOnProject`]).
    pub fn run_on_project(&self, id: i64) -> Result<Option<RunOnProject>> {
        run_on_project_in(&self.conn, id)
    }

    /// Inside the caller's transaction, give a new local thread its room's identity before it can sync.
    fn insert_thread(
        &self,
        title: &str,
        agent: &str,
        parent_id: Option<i64>,
        kind: &str,
        project: Option<&str>,
        status: &str,
    ) -> Result<i64> {
        let t = now();
        self.conn.execute(
            "INSERT INTO threads(title,agent,parent_id,created_at,updated_at,kind,project,status) VALUES(?1,?2,?3,?4,?4,?5,?6,?7)",
            params![title, agent, parent_id, t, kind, project, status],
        )?;
        let id = self.conn.last_insert_rowid();
        let room = crate::rooms::resolve_or_create_conn(
            &self.conn,
            id,
            None,
            crate::ids::RoomKind::from_thread_kind(kind),
            None,
            None,
        )?;
        // The shell publishes only threads with a sync mapping. Keep the room key private until first use.
        self.conn.execute(
            "INSERT OR REPLACE INTO sync_uids(kind,local,uid) VALUES('chat',?1,?2)",
            params![id.to_string(), room.room_uid.replace('-', "")],
        )?;
        Ok(id)
    }

    /// Create a linked-computer child thread and its durable task association in one transaction. The id derives from
    /// the SQLite thread id, so it cannot collide with a fresh process's in-memory task counter.
    pub fn create_remote_task(
        &self,
        title: &str,
        agent: &str,
        parent_id: i64,
        project: Option<&str>,
        prompt: &str,
        teammate: &str,
    ) -> Result<(i64, String)> {
        self.create_remote_task_on(
            title, agent, parent_id, project, prompt, teammate, None, None,
        )
    }

    /// Commit the destination and model with the task so a failed write never leaves a pending child.
    #[allow(clippy::too_many_arguments)]
    pub fn create_remote_task_on(
        &self,
        title: &str,
        agent: &str,
        parent_id: i64,
        project: Option<&str>,
        prompt: &str,
        teammate: &str,
        machine: Option<&str>,
        model: Option<&str>,
    ) -> Result<(i64, String)> {
        let tx = self.conn.unchecked_transaction()?;
        let at = now();
        let thread_id =
            self.insert_thread(title, agent, Some(parent_id), "chat", project, "running")?;
        let task_id = format!("remote-{thread_id}");
        tx.execute(
            "INSERT INTO messages(thread_id,role,kind,body,created_at) VALUES(?1,'user','text',?2,?3)",
            params![thread_id, prompt, at],
        )?;
        if !teammate.is_empty() {
            tx.execute(
            "INSERT INTO messages(thread_id,role,kind,body,created_at) VALUES(?1,'agent','teammate',?2,?3)",
            params![thread_id, teammate, at],
        )?;
        }
        tx.execute(
            "INSERT INTO remote_tasks(task_id,thread_id,parent_id,agent,title,state,created_at,updated_at) VALUES(?1,?2,?3,?4,?5,'pending',?6,?6)",
            params![task_id, thread_id, parent_id, agent, title, at],
        )?;
        crate::sessions::set_runs_on(self, thread_id, machine.unwrap_or_default().trim())?;
        if let Some(mark) = model {
            self.add_message(thread_id, "agent", "model", mark)?;
        }
        tx.commit()?;
        Ok((thread_id, task_id))
    }

    pub fn remote_task(&self, task_id: &str) -> Result<Option<RemoteTask>> {
        self.conn
            .query_row(
                "SELECT task_id,thread_id,parent_id,agent,title,state,peer_key,chat_id,run_id,message_id,terminal_outcome FROM remote_tasks WHERE task_id=?1",
                [task_id],
                |r| Ok(RemoteTask {
                    task_id: r.get(0)?, thread_id: r.get(1)?, parent_id: r.get(2)?,
                    agent: r.get(3)?, title: r.get(4)?, state: r.get(5)?, peer_key: r.get(6)?,
                    chat_id: r.get(7)?, run_id: r.get(8)?, message_id: r.get(9)?, terminal_outcome: r.get(10)?,
                }),
            )
            .optional()
    }

    /// Bind a freshly created task to the exact peer chat message that carries its prompt. The binding is immutable and
    /// only attached while the task has no earlier binding and has not reached a terminal state.
    pub fn bind_remote_task(
        &self,
        task_id: &str,
        peer_key: &str,
        chat_id: &str,
        run_id: &str,
        message_id: &str,
    ) -> Result<bool> {
        let changed = self.conn.execute(
            "UPDATE remote_tasks SET peer_key=?2,chat_id=?3,run_id=?4,message_id=?5 WHERE task_id=?1 AND state='pending' AND peer_key IS NULL AND chat_id IS NULL AND run_id IS NULL AND message_id IS NULL",
            params![task_id, peer_key, chat_id, run_id, message_id],
        )?;
        Ok(changed == 1)
    }

    /// Commit a current-process remote terminal receipt exactly once with its child-thread messages and status. An
    /// unknown task after restart stays unknown here: only [`Store::finish_late_remote_task`], given the receipt's own
    /// binding, settles one. Repeated, unknown or missing task IDs are ignored.
    pub fn finish_remote_task(
        &self,
        task_id: &str,
        outcome: RemoteTaskOutcome,
        text: &str,
    ) -> Result<bool> {
        self.settle_remote_task(task_id, None, outcome, text)
    }

    /// Commit a terminal receipt that arrived after a restart, for a task the restart left `unknown`, exactly once: only
    /// when the task was bound before the restart and the receipt names that same peer, chat, run and prompt message
    /// (`[peer_key, chat_id, run_id, message_id]`). The linked computer finished the work (Dec 2: it made the page)
    /// while this app closed and started again; its result is the child's, and its lead's `await` reads it.
    pub fn finish_late_remote_task(
        &self,
        task_id: &str,
        binding: [&str; 4],
        outcome: RemoteTaskOutcome,
        text: &str,
    ) -> Result<bool> {
        self.settle_remote_task(task_id, Some(binding), outcome, text)
    }

    /// [`Store::finish_remote_task`] (a `pending` task), or [`Store::finish_late_remote_task`] with its `binding` (an
    /// `unknown` task bound exactly so).
    fn settle_remote_task(
        &self,
        task_id: &str,
        binding: Option<[&str; 4]>,
        outcome: RemoteTaskOutcome,
        text: &str,
    ) -> Result<bool> {
        let tx = self.conn.unchecked_transaction()?;
        type Row = (i64, String, [Option<String>; 4]);
        let row: Option<Row> = tx
            .query_row(
                "SELECT thread_id,state,peer_key,chat_id,run_id,message_id FROM remote_tasks WHERE task_id=?1",
                [task_id],
                |r| Ok((r.get(0)?, r.get(1)?, [r.get(2)?, r.get(3)?, r.get(4)?, r.get(5)?])),
            )
            .optional()?;
        let Some((thread_id, state, saved)) = row else {
            return Ok(false);
        };
        let from = match binding {
            None => "pending",
            Some(binding) => {
                let same = saved
                    .iter()
                    .zip(binding)
                    .all(|(saved, given)| saved.as_deref() == Some(given));
                if !same {
                    return Ok(false);
                }
                "unknown"
            }
        };
        if state != from {
            return Ok(false);
        }
        let at = now();
        if !text.trim().is_empty() {
            tx.execute(
                "INSERT INTO messages(thread_id,role,kind,body,created_at) VALUES(?1,'agent','text',?2,?3)",
                params![thread_id, text, at],
            )?;
        }
        if outcome == RemoteTaskOutcome::Failed {
            let error = crate::json_to_string(&AgentEvent::Error {
                message: if text.trim().is_empty() {
                    "Remote agent run failed.".into()
                } else {
                    text.into()
                },
            })
            .unwrap_or_default();
            tx.execute(
                "INSERT INTO messages(thread_id,role,kind,body,created_at) VALUES(?1,'agent','error',?2,?3)",
                params![thread_id, error, at],
            )?;
        }
        let exit = crate::json_to_string(&AgentEvent::Exit {
            code: Some(if outcome == RemoteTaskOutcome::Failed {
                1
            } else {
                0
            }),
            duration_ms: 0,
            stderr_tail: String::new(),
            termination: (outcome == RemoteTaskOutcome::Stopped)
                .then_some(crate::event::ExitTermination::Stopped),
        })
        .unwrap_or_default();
        tx.execute(
            "INSERT INTO messages(thread_id,role,kind,body,created_at) VALUES(?1,'agent','exit',?2,?3)",
            params![thread_id, exit, at],
        )?;
        let (state, terminal_outcome, thread_status) = match RemoteTaskState::from(outcome) {
            RemoteTaskState::Completed => ("completed", "completed", ThreadStatus::Done),
            RemoteTaskState::Failed => ("failed", "failed", ThreadStatus::Failed),
            RemoteTaskState::Stopped => ("failed", "stopped", ThreadStatus::Stopped),
            _ => unreachable!(),
        };
        set_thread_status_tx(&tx, thread_id, thread_status, at)?;
        let changed = tx.execute(
            "UPDATE remote_tasks SET state=?2,terminal_outcome=?4,updated_at=?3 WHERE task_id=?1 AND state=?5",
            params![task_id, state, at, terminal_outcome, from],
        )?;
        if changed != 1 {
            return Ok(false);
        }
        Self::prune_remote_tasks(&tx)?;
        tx.commit()?;
        self.message_written(thread_id, true);
        self.reply_to_room(thread_id);
        Ok(true)
    }

    /// Fail closed on restart: pending remote work has no local process capable of validating its eventual stream.
    /// Keep the association as `unknown`, and persist an error+exit so the child cannot appear to remain active.
    pub fn recover_remote_tasks(&self, reason: &str) -> Result<usize> {
        let tx = self.conn.unchecked_transaction()?;
        let pending: Vec<(String, i64)> = tx
            .prepare("SELECT task_id,thread_id FROM remote_tasks WHERE state='pending' ORDER BY thread_id")?
            .query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?
            .collect::<Result<_>>()?;
        if pending.is_empty() {
            return Ok(0);
        }
        let at = now();
        let error = crate::json_to_string(&AgentEvent::Error {
            message: reason.into(),
        })
        .unwrap_or_default();
        let exit = crate::json_to_string(&AgentEvent::Exit {
            code: None,
            duration_ms: 0,
            stderr_tail: String::new(),
            termination: Some(crate::event::ExitTermination::Unexpected),
        })
        .unwrap_or_default();
        for (task_id, thread_id) in &pending {
            tx.execute("INSERT INTO messages(thread_id,role,kind,body,created_at) VALUES(?1,'agent','error',?2,?3)", params![thread_id, error, at])?;
            tx.execute("INSERT INTO messages(thread_id,role,kind,body,created_at) VALUES(?1,'agent','exit',?2,?3)", params![thread_id, exit, at])?;
            let kept_at: Option<i64> = tx
                .query_row(
                    "SELECT updated_at FROM threads WHERE id=?1",
                    [thread_id],
                    |r| r.get(0),
                )
                .optional()?;
            if let Some(kept_at) = kept_at {
                set_thread_status_tx(&tx, *thread_id, ThreadStatus::Failed, kept_at)?;
            }
            let changed = tx.execute(
                "UPDATE remote_tasks SET state='unknown',updated_at=?2 WHERE task_id=?1 AND state='pending'",
                params![task_id, at],
            )?;
            if changed != 1 {
                return Ok(0);
            }
        }
        Self::prune_remote_tasks(&tx)?;
        tx.commit()?;
        Ok(pending.len())
    }

    fn prune_remote_tasks(tx: &Transaction<'_>) -> Result<()> {
        let expired: Vec<(String, i64)> = tx
            .prepare(
                "SELECT task_id,thread_id FROM remote_tasks WHERE state!='pending'
                 ORDER BY updated_at DESC,thread_id DESC LIMIT -1 OFFSET ?1",
            )?
            .query_map([KEEP_REMOTE_TASK_HISTORY], |r| Ok((r.get(0)?, r.get(1)?)))?
            .collect::<Result<_>>()?;
        for (task, thread) in expired {
            // A legacy receipt may be the only proof this child ran remotely. Preserve any known name.
            tx.execute(
                "INSERT INTO app_kv(key,value) VALUES(?1,'') ON CONFLICT(key) DO NOTHING",
                [crate::sessions::runs_on_key(thread)],
            )?;
            tx.execute("DELETE FROM remote_tasks WHERE task_id=?1", [task])?;
        }
        Ok(())
    }

    /// Marks `thread`'s current run as one another of the person's computers placed in a folder here, or not
    /// ([`placed_run_key`]).
    pub fn set_placed_run(&self, thread: i64, placed: bool) -> Result<()> {
        match placed {
            true => self.set_kv(&placed_run_key(thread), "1"),
            false => self.delete_kv(&placed_run_key(thread)),
        }
    }
    /// Whether `thread`'s current run is one another of the person's computers placed in a folder here, or a thread's
    /// above it is: a side thread such a run started works where it does ([`Store::set_placed_run`]). The key is
    /// [`placed_run_key`]'s, spelled in SQL.
    pub fn placed_run(&self, thread: i64) -> Result<bool> {
        self.conn
            .prepare_cached(
                "WITH RECURSIVE up(id, hops) AS (SELECT ?1, 0 UNION ALL
                   SELECT t.parent_id, up.hops + 1 FROM threads t JOIN up ON t.id = up.id
                   WHERE t.parent_id IS NOT NULL AND up.hops < 64)
                 SELECT 1 FROM up JOIN app_kv k ON k.key = 'placed_run:' || up.id",
            )?
            .exists([thread])
    }
    /// Delete a thread for good (the sidebar's Delete), or take back one that was just made and never used (its agent
    /// could not start). Its messages go with it, and its draft (route `t<id>`) and placed mark ([`placed_run_key`]):
    /// SQLite gives the next thread this id, which must not inherit either (1248). Its replies and asides (the sub-threads that write no code of their own)
    /// go too. A coding thread it started (a worktree of its own) is not deleted: it goes on as a thread of its own, in
    /// the project it worked in. The `parent_id` key has no cascade, so before this a thread with any sub-thread could
    /// not be deleted at all.
    pub fn discard_thread(&self, id: i64) -> Result<bool> {
        let tx = self.conn.unchecked_transaction()?;
        let removed = Self::discard_in(&tx, id)?;
        tx.commit()?;
        Ok(removed)
    }
    fn discard_in(tx: &Connection, id: i64) -> Result<bool> {
        tx.execute("DELETE FROM drafts WHERE route=?1", [format!("t{id}")])?;
        let own: Option<Option<String>> = tx
            .query_row("SELECT project FROM threads WHERE id=?1", [id], |r| {
                r.get(0)
            })
            .optional()?;
        let Some(project) = own else {
            return Ok(false);
        };
        // The thread and the sub-threads that go with it, parents first, each with the project it works in.
        let mut gone = vec![(id, project.filter(|p| !p.is_empty()))];
        let mut at = 0;
        while let Some((parent, inherited)) = gone.get(at).cloned() {
            at += 1;
            let kids: Vec<(i64, Option<String>, bool)> = tx
                .prepare_cached(
                    "SELECT id, project, COALESCE(worktree,'')<>'' OR COALESCE(worktree_repo,'')<>''
                     FROM threads WHERE parent_id=?1",
                )?
                .query_map([parent], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?
                .collect::<Result<_>>()?;
            for (kid, project, codes) in kids {
                let project = project
                    .filter(|p| !p.is_empty())
                    .or_else(|| inherited.clone());
                if codes {
                    tx.execute(
                        "UPDATE threads SET parent_id=NULL, project=?2 WHERE id=?1",
                        params![kid, project],
                    )?;
                } else if !gone.iter().any(|(g, _)| *g == kid) {
                    gone.push((kid, project));
                }
            }
        }
        for (g, _) in gone.iter().rev() {
            tx.execute("DELETE FROM drafts WHERE route=?1", [format!("t{g}")])?;
            tx.execute(
                "DELETE FROM app_kv WHERE key IN (SELECT 'thread.app_url.' || room_uid FROM rooms WHERE thread_id=?1)",
                [g],
            )?;
            for key in [
                format!("thread.app_url.{g}"),
                placed_run_key(*g),
                run_on_key(*g),
                run_on_folder_key(*g),
                run_on_repo_key(*g),
                crate::teammates::dm_thread_key(*g),
                crate::resume::key(*g),
                context_key(*g),
                Store::turn_identity_key(*g),
                Store::brief_pid_key(*g),
                crate::memfacts::facts_key(*g),
                crate::context_handoff::ledger_key(*g),
                crate::groupchat::summary_key(*g),
                crate::turnqueue::access_key(*g),
                crate::turnqueue::next_mode_key(*g),
                crate::turnqueue::effort_key(*g),
                crate::turnqueue::own_prompt_key(*g),
                crate::sessions::runs_on_key(*g),
                crate::team::child_cap_key(*g),
                crate::team::profile_cap_key(*g),
                crate::agent_commands::thread_commands_key(*g),
                crate::agent_commands::thread_mode_key(*g),
            ] {
                tx.execute("DELETE FROM app_kv WHERE key=?1", [key])?;
            }
            // Its queued turns' modes, kept by queue id: the rows go with the thread.
            let queued: Vec<i64> = tx
                .prepare_cached("SELECT id FROM turn_queue WHERE thread_id=?1")?
                .query_map([g], |r| r.get(0))?
                .collect::<Result<_>>()?;
            for q in queued {
                for key in [
                    crate::turnqueue::queue_mode_key(q),
                    crate::turnqueue::queue_origin_key(q),
                ] {
                    tx.execute("DELETE FROM app_kv WHERE key=?1", [key])?;
                }
            }
            // The seats' records set aside on the thread, and a Pilot's DM or routine home that was this thread.
            tx.execute(
                "DELETE FROM app_kv WHERE key LIKE ?1",
                [format!("{}.%", crate::resume::key(*g))],
            )?;
            tx.execute(
                "DELETE FROM app_kv WHERE (key LIKE 'teammate.%.dm' OR key LIKE 'teammate.%.home') AND value=?1",
                [g.to_string()],
            )?;
            tx.execute("DELETE FROM threads WHERE id=?1", [g])?;
        }
        Ok(true)
    }
    pub(crate) fn publish_thread_agent(&self, thread_id: i64, agent: &str) -> Result<()> {
        // A synced reply routes by the thread row. Publish the provider only once
        // its session takes the message, using the existing thread-change trigger.
        self.conn.execute(
            "UPDATE threads SET agent=?2 WHERE id=?1 AND agent<>?2 AND kind='chat'
             AND parent_id IS NULL AND imported IS NULL
             AND NOT EXISTS (SELECT 1 FROM sync_thread_owner WHERE id=?1)",
            params![thread_id, agent],
        )?;
        Ok(())
    }
    /// Turn a thread into another kind ("Make this a project"). `false` when there is no such thread.
    pub fn set_thread_kind(&self, id: i64, kind: &str) -> Result<bool> {
        kind_ok(kind)?;
        Ok(self
            .conn
            .execute("UPDATE threads SET kind=?2 WHERE id=?1", params![id, kind])?
            > 0)
    }
    /// Rename a thread (the sidebar's Rename). An empty name is an error; `false` when there is no such thread.
    pub fn rename_thread(&self, id: i64, title: &str) -> Result<bool> {
        let title = title.trim();
        if title.is_empty() {
            return Err(rusqlite::Error::InvalidParameterName(
                "a thread needs a name".into(),
            ));
        }
        Ok(self.conn.execute(
            "UPDATE threads SET title=?2 WHERE id=?1",
            params![id, title],
        )? > 0)
    }
    /// Rename a group chat. An empty name is an error; `false` when there is no such chat.
    pub fn rename_chat(&self, id: &str, title: &str) -> Result<bool> {
        let title = title.trim();
        if title.is_empty() {
            return Err(rusqlite::Error::InvalidParameterName(
                "a chat needs a name".into(),
            ));
        }
        Ok(self
            .conn
            .execute("UPDATE chats SET title=?2 WHERE id=?1", params![id, title])?
            > 0)
    }
    /// Set what a thread is about (one of `naming::TOPICS`, anything else is an error). `false` when there is no such thread.
    pub fn set_thread_topic(&self, id: i64, topic: &str) -> Result<bool> {
        topic_ok(topic)?;
        Ok(self.conn.execute(
            "UPDATE threads SET topic=?2 WHERE id=?1",
            params![id, topic],
        )? > 0)
    }
    /// Set what a group chat is about. `false` when there is no such chat.
    pub fn set_chat_topic(&self, id: &str, topic: &str) -> Result<bool> {
        topic_ok(topic)?;
        Ok(self
            .conn
            .execute("UPDATE chats SET topic=?2 WHERE id=?1", params![id, topic])?
            > 0)
    }
    /// Record the project folder a thread works in. `false` when there is no such thread.
    pub fn set_thread_project(&self, id: i64, project: Option<&str>) -> Result<bool> {
        Ok(self.conn.execute(
            "UPDATE threads SET project=?2 WHERE id=?1",
            params![id, project],
        )? > 0)
    }
    /// Record the git worktree a thread works in (`sequence_core::worktree`): its folder and the checkout it was made
    /// from and merges into. `None` clears it. `false` when there is no such thread.
    pub fn set_thread_worktree(&self, id: i64, worktree: Option<(&str, &str)>) -> Result<bool> {
        let (path, repo) = worktree.unzip();
        Ok(self.conn.execute(
            "UPDATE threads SET worktree=?2, worktree_repo=?3 WHERE id=?1",
            params![id, path, repo],
        )? > 0)
    }
    /// The worktree folder and the checkout it was made from, when the thread has one. The folder is empty after a merge
    /// or discard ended it ([`Store::end_thread_worktree`]): the thread still writes in its own worktree, made again.
    pub fn thread_worktree(&self, id: i64) -> Result<Option<(String, String)>> {
        let row: Option<(Option<String>, Option<String>)> = self
            .conn
            .query_row(
                "SELECT worktree, worktree_repo FROM threads WHERE id=?1",
                params![id],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .optional()?;
        Ok(match row {
            Some((path, Some(repo))) if !repo.is_empty() => Some((path.unwrap_or_default(), repo)),
            _ => None,
        })
    }
    /// The bot and proposal an approved bot chat belongs to, when `thread` is one. Legacy rows only:
    /// the engine is gone (ticket 549), so nothing new reaches these tables.
    pub fn bot_of_thread(&self, thread: i64) -> Option<(String, i64)> {
        self.conn
            .query_row(
                "SELECT p.bot, p.id FROM bot_actions a JOIN bot_proposals p ON p.id=a.proposal_id WHERE a.thread_id=?1",
                [thread],
                |r| Ok((r.get::<_, String>(0)?, r.get::<_, i64>(1)?)),
            )
            .optional()
            .ok()
            .flatten()
    }

    /// The worktree name of an approved bot chat ([`crate::worktree::bot_key`]); `None` for any other thread.
    pub fn bot_worktree_key(&self, thread: i64) -> Option<String> {
        self.bot_of_thread(thread)
            .map(|(bot, id)| crate::worktree::bot_key(&bot, id))
    }

    /// The thread's worktree was merged or discarded: it has no folder now, and keeps where it was made from, so its next
    /// turn gets a fresh one. `false` when there is no such thread.
    pub fn end_thread_worktree(&self, id: i64) -> Result<bool> {
        Ok(self
            .conn
            .execute("UPDATE threads SET worktree=NULL WHERE id=?1", params![id])?
            > 0)
    }
    /// Folders that can hold agent output. Read just the stored names, without opening any worktree.
    pub fn project_folders(&self) -> Result<Vec<String>> {
        let mut query = self.conn.prepare_cached(
            "SELECT path FROM projects UNION SELECT project FROM threads WHERE project IS NOT NULL
             UNION SELECT worktree FROM threads WHERE worktree IS NOT NULL
             UNION SELECT worktree_repo FROM threads WHERE worktree_repo IS NOT NULL",
        )?;
        let rows = query.query_map([], |row| row.get(0))?;
        rows.collect()
    }

    /// The projects the person added, oldest first.
    pub fn projects(&self) -> Result<Vec<ProjectRow>> {
        let mut s = self.conn.prepare_cached(
            "SELECT id,name,path,created_at,icon,color,style FROM projects ORDER BY created_at, rowid",
        )?;
        let r = s.query_map([], |r| {
            Ok(ProjectRow {
                id: r.get(0)?,
                name: r.get(1)?,
                path: r.get(2)?,
                created_at: r.get(3)?,
                icon: r.get(4)?,
                color: r.get(5)?,
                style: r.get(6)?,
            })
        })?;
        r.collect()
    }
    /// Add a project; `false` when one with this id is already there (it is left as it was).
    pub fn add_project(&self, id: &str, name: &str, path: &str) -> Result<bool> {
        Ok(self.conn.execute(
            "INSERT INTO projects(id,name,path,created_at) VALUES(?1,?2,?3,?4) ON CONFLICT(id) DO NOTHING",
            params![id, name, path, now()],
        )? > 0)
    }
    /// Set a project's look: a glyph from `project_look::PROJECT_GLYPHS` and a colour from `PROJECT_COLORS`, each
    /// `None` to go back to the default from its name. Any other glyph or colour is refused and nothing is written.
    /// `false` when there is no such project.
    pub fn set_project_look(
        &self,
        id: &str,
        icon: Option<&str>,
        color: Option<&str>,
    ) -> Result<bool> {
        if icon.is_some_and(|g| !crate::project_look::glyph_ok(g))
            || color.is_some_and(|c| crate::project_look::color_hex(c).is_none())
        {
            let code = rusqlite::ffi::Error::new(rusqlite::ffi::SQLITE_CONSTRAINT_CHECK);
            return Err(rusqlite::Error::SqliteFailure(
                code,
                Some("That is not a project glyph or colour.".into()),
            ));
        }
        Ok(self.conn.execute(
            "UPDATE projects SET icon=?2, color=?3 WHERE id=?1",
            params![id, icon, color],
        )? > 0)
    }
    /// Set a project's tile style: plain (the glyph in its colour on no fill) or filled (the default). `false` when there
    /// is no such project.
    pub fn set_project_style(&self, id: &str, plain: bool) -> Result<bool> {
        Ok(self.conn.execute(
            "UPDATE projects SET style=?2 WHERE id=?1",
            params![id, plain.then_some(crate::project_look::PLAIN)],
        )? > 0)
    }
    /// Forget a project (its folder and its chats are untouched). `false` when there was none.
    pub fn remove_project(&self, id: &str) -> Result<bool> {
        Ok(self
            .conn
            .execute("DELETE FROM projects WHERE id=?1", params![id])?
            > 0)
    }
    /// Set a thread's status. An imported thread is never working (nothing can answer in it), so "running", "queued"
    /// and "waiting" are refused on one.
    pub fn set_status(&self, id: i64, status: &str) -> Result<()> {
        if ThreadStatus::parse(status).is_some_and(ThreadStatus::is_working)
            && self.imported_key(id)?.is_some()
        {
            return Err(read_only());
        }
        let tx = self.conn.unchecked_transaction()?;
        write_thread_status(&tx, id, status, now())?;
        tx.commit()
    }
    /// Set a thread's status by its enum: the one `UPDATE threads SET status`. `at` is written to `updated_at`.
    pub fn set_thread_status(&self, id: i64, status: ThreadStatus, at: i64) -> Result<()> {
        if status.is_working() && self.imported_key(id)?.is_some() {
            return Err(read_only());
        }
        let tx = self.conn.unchecked_transaction()?;
        set_thread_status_tx(&tx, id, status, at)?;
        tx.commit()
    }
    /// Archive or restore a thread. Does not touch `updated_at`, so archiving never makes a thread look active.
    /// `false` when there is no such thread.
    pub fn set_archived(&self, id: i64, archived: bool, source: ArchiveSource) -> Result<bool> {
        let changed = self.conn.execute(
            "UPDATE threads SET archived=?2 WHERE id=?1",
            params![id, archived as i64],
        )? > 0;
        if changed && archived {
            self.log_archive(id, source, now())?;
        }
        Ok(changed)
    }

    /// One archive's record: the thread, who archived it and when, in `archive_log` and on stderr.
    fn log_archive(&self, id: i64, source: ArchiveSource, at: i64) -> Result<()> {
        eprintln!("archive: thread {id} archived by {}", source.word());
        self.conn.execute(
            "INSERT INTO archive_log(thread_id, source, at) VALUES(?1, ?2, ?3)",
            params![id, source.word(), at],
        )?;
        Ok(())
    }

    /// Who archived thread `id`, oldest first ([`ArchiveSource::word`]).
    pub fn archive_sources(&self, id: i64) -> Result<Vec<String>> {
        let mut q = self
            .conn
            .prepare("SELECT source FROM archive_log WHERE thread_id=?1 ORDER BY id")?;
        let words = q.query_map([id], |r| r.get(0))?.collect::<Result<_>>()?;
        Ok(words)
    }
    /// Settle a thread at `at` (ms), or unsettle it (still-open S1, as T3 Code settles a finished thread): the sidebar
    /// folds a settled thread under Settled. Does not touch `updated_at`. A message from the person written after `at`
    /// unsettles it (the `thread_unsettle_after` trigger). `false` when there is no such thread.
    pub fn set_thread_settled(&self, id: i64, settled: bool, at: i64) -> Result<bool> {
        Ok(self.conn.execute(
            "UPDATE threads SET settled_at=?2 WHERE id=?1",
            params![id, settled.then_some(at)],
        )? > 0)
    }
    /// The colour thread `id` wears: a `project_look::PROJECT_COLORS` name, or `None` for none. Any other name is
    /// refused (`Ok(false)`), as is a missing thread.
    pub fn set_thread_color(&self, id: i64, color: Option<&str>) -> Result<bool> {
        if color.is_some_and(|c| crate::project_look::color_hex(c).is_none()) {
            return Ok(false);
        }
        Ok(self.conn.execute(
            "UPDATE threads SET color=?2 WHERE id=?1",
            params![id, color],
        )? > 0)
    }
    /// Every thread that is settled or wears a colour: its settled time and its colour name.
    pub fn thread_marks(&self) -> Result<std::collections::HashMap<i64, ThreadMark>> {
        let mut st = self.conn.prepare_cached(
            "SELECT id, settled_at, color FROM threads WHERE settled_at IS NOT NULL OR color IS NOT NULL",
        )?;
        let rows = st.query_map([], |r| {
            Ok((
                r.get::<_, i64>(0)?,
                ThreadMark {
                    settled_at: r.get(1)?,
                    color: r.get(2)?,
                },
            ))
        })?;
        rows.collect()
    }
    /// Pin or unpin a thread. Does not touch `updated_at`. `false` when there is no such thread.
    pub fn set_thread_pinned(&self, id: i64, pinned: bool) -> Result<bool> {
        Ok(self.conn.execute(
            "UPDATE threads SET pinned=?2 WHERE id=?1",
            params![id, pinned as i64],
        )? > 0)
    }
    /// Archive the finished side threads that have been idle for `idle_ms` as of `now_ms` (the caller's clock, so a test
    /// can move it). Only a side thread (it has a parent) of kind chat, `done`, not archived: a running, waiting, queued or
    /// failed one is never touched. Returns the ids archived, oldest first.
    pub fn archive_idle(&self, now_ms: i64, idle_ms: i64) -> Result<Vec<i64>> {
        let cutoff = now_ms.saturating_sub(idle_ms);
        let mut s = self.conn.prepare(
            "UPDATE threads SET archived=1 WHERE parent_id IS NOT NULL AND kind='chat' AND status='done' AND archived=0              AND updated_at<=?1 RETURNING id",
        )?;
        let mut ids: Vec<i64> = s
            .query_map(params![cutoff], |r| r.get(0))?
            .collect::<Result<_>>()?;
        ids.sort_unstable();
        for &id in &ids {
            self.log_archive(id, ArchiveSource::Sweep, now_ms)?;
        }
        Ok(ids)
    }

    /// Earliest time (epoch ms) an unarchived finished sub-agent thread becomes due for [`Self::archive_idle`]
    /// (`None` when none exists).
    pub fn next_idle_archive_at(&self, idle_ms: i64) -> Result<Option<i64>> {
        let min_updated: Option<i64> = self.conn.query_row(
            "SELECT MIN(updated_at) FROM threads WHERE parent_id IS NOT NULL AND kind='chat' AND status='done' AND archived=0",
            [],
            |r| r.get(0),
        )?;
        Ok(min_updated.map(|at| at.saturating_add(idle_ms)))
    }
    /// Settle the threads a run that died left working (closing the app kills every CLI tree, and only an `exit` event
    /// settles a thread): each "running", "queued" or "waiting" thread becomes "failed" with `reason` as its last agent
    /// error and a persisted exit event. The markers are dated at the thread's last activity and `updated_at` is
    /// kept, so lists keep their order and the turn does not look as long as the app was closed. A thread whose routine
    /// question still waits for the owner (answerable after a restart) and every finished or idle thread are left alone,
    /// so a second call settles nothing. Call it when the store is opened, before any run starts: a run another process
    /// still drives on this database would be settled too. An imported thread takes no message, so it is left out.
    /// Returns how many it settled.
    pub fn settle_orphans(&self, reason: &str) -> Result<usize> {
        const ORPHAN: &str =
            "status IN ('running','queued','waiting') AND imported IS NULL AND id NOT IN \
            (SELECT thread_id FROM held_approvals WHERE state='pending' AND thread_id IS NOT NULL)";
        let error = crate::json_to_string(&AgentEvent::Error {
            message: reason.into(),
        })
        .unwrap_or_default();
        let exit = crate::json_to_string(&AgentEvent::Exit {
            code: None,
            duration_ms: 0,
            stderr_tail: String::new(),
            termination: Some(crate::event::ExitTermination::Unexpected),
        })
        .unwrap_or_default();
        let tx = self.conn.unchecked_transaction()?;
        tx.execute(
            &format!("INSERT INTO messages(thread_id,role,kind,body,created_at) SELECT id,'agent','error',?1,updated_at FROM threads WHERE {ORPHAN} ORDER BY id"),
            [&error],
        )?;
        tx.execute(
            &format!("INSERT INTO messages(thread_id,role,kind,body,created_at) SELECT id,'agent','exit',?1,updated_at FROM threads WHERE {ORPHAN} ORDER BY id"),
            [&exit],
        )?;
        let orphans: Vec<(i64, i64)> = tx
            .prepare(&format!(
                "SELECT id,updated_at FROM threads WHERE {ORPHAN} ORDER BY id"
            ))?
            .query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?
            .collect::<Result<_>>()?;
        for (id, updated_at) in &orphans {
            set_thread_status_tx(&tx, *id, ThreadStatus::Failed, *updated_at)?;
        }
        if !orphans.is_empty() {
            // The first sync offer after restart must include both terminal events.
            crate::memlayers::oplog::msg_pending(&tx)?;
        }
        tx.commit()?;
        // A failed review write must never roll back recovery of interrupted chats.
        self.fail_running_reviews(None, crate::review::STOPPED)?;
        Ok(orphans.len())
    }
    /// The `app_kv` key a `seqd brief` run keeps its process id under while it drives `thread`.
    pub fn brief_pid_key(thread: i64) -> String {
        format!("brief.pid.{thread}")
    }

    /// Settle the threads of `seqd brief` runs whose process is gone (Nov 20: a brief killed by a timeout left its
    /// thread "running"): each thread with a [`Store::brief_pid_key`] record whose pid `running` says is not running
    /// and that is still running, queued or waiting becomes "failed" with `reason` as its last agent error and an exit
    /// event, as [`Store::settle_orphans`] does; the record goes. A live pid keeps both. Returns how many it settled.
    pub fn settle_dead_briefs(&self, running: impl Fn(u32) -> bool, reason: &str) -> Result<usize> {
        let records: Vec<(String, String)> = self
            .conn
            .prepare("SELECT key, value FROM app_kv WHERE key LIKE 'brief.pid.%'")?
            .query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?
            .collect::<Result<_>>()?;
        let error = crate::json_to_string(&AgentEvent::Error {
            message: reason.into(),
        })
        .unwrap_or_default();
        let exit = crate::json_to_string(&AgentEvent::Exit {
            code: None,
            duration_ms: 0,
            stderr_tail: String::new(),
            termination: Some(crate::event::ExitTermination::Unexpected),
        })
        .unwrap_or_default();
        let mut settled = 0;
        for (key, pid) in records {
            let Some(thread) = key
                .strip_prefix("brief.pid.")
                .and_then(|t| t.parse::<i64>().ok())
            else {
                continue;
            };
            if pid.parse::<u32>().is_ok_and(&running) {
                continue;
            }
            let tx = self.conn.unchecked_transaction()?;
            let open: Option<i64> = tx
                .query_row(
                    "SELECT updated_at FROM threads WHERE id=?1 AND status IN ('running','queued','waiting')",
                    [thread],
                    |r| r.get(0),
                )
                .optional()?;
            if let Some(at) = open {
                for (kind, body) in [("error", &error), ("exit", &exit)] {
                    tx.execute(
                        "INSERT INTO messages(thread_id,role,kind,body,created_at) VALUES(?1,'agent',?2,?3,?4)",
                        params![thread, kind, body, at],
                    )?;
                }
                set_thread_status_tx(&tx, thread, ThreadStatus::Failed, at)?;
                settled += 1;
            }
            tx.execute("DELETE FROM app_kv WHERE key=?1", [&key])?;
            tx.commit()?;
        }
        Ok(settled)
    }

    /// One record per turn of `thread_id`, read from its stored messages. The persisted `exit` event closes the turn
    /// as finished, failed or stopped, including when an app restart settles an orphaned run.
    pub fn turn_outcomes(&self, thread_id: i64) -> Result<Vec<TurnOutcome>> {
        self.turns_from(thread_id, 0)
    }

    /// [`Store::turn_outcomes`] for the turns still open or ended at or after `since` (ms): read from the last prompt
    /// at or before `since`, so a turn that began earlier keeps its start and a long thread is not read whole.
    pub fn turn_outcomes_since(&self, thread_id: i64, since: i64) -> Result<Vec<TurnOutcome>> {
        let from: i64 = self.conn.query_row(
            "SELECT COALESCE(MAX(id),0) FROM messages
             WHERE thread_id=?1 AND role='user' AND kind='text' AND created_at<=?2",
            params![thread_id, since],
            |r| r.get(0),
        )?;
        let mut out = self.turns_from(thread_id, from)?;
        out.retain(|t| t.ended_at.is_none_or(|at| at >= since));
        Ok(out)
    }

    /// The turns of `thread_id` from message `from` on. Only the rows that open, step, ask in or close a turn are
    /// read, and only an exit's body.
    fn turns_from(&self, thread_id: i64, from: i64) -> Result<Vec<TurnOutcome>> {
        let mut s = self.conn.prepare_cached(
            "SELECT role,kind,CASE WHEN kind='exit' THEN body ELSE '' END,created_at FROM messages
             WHERE thread_id=?1 AND id>=?2
               AND ((role='user' AND kind='text') OR kind IN ('step','done','error','exit','approval'))
             ORDER BY id",
        )?;
        let rows = s.query_map(params![thread_id, from], |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, String>(2)?,
                r.get::<_, i64>(3)?,
            ))
        })?;
        let mut out: Vec<TurnOutcome> = vec![];
        for row in rows {
            let (role, kind, body, at) = row?;
            if role == "user" && kind == "text" {
                out.push(TurnOutcome {
                    started_at: at,
                    ended_at: None,
                    steps: 0,
                    result: "open".into(),
                    asks: vec![],
                });
                continue;
            }
            let Some(cur) = out.last_mut().filter(|c| c.result != "stopped") else {
                continue;
            };
            match kind.as_str() {
                "step" if cur.result == "open" => cur.steps += 1,
                "approval" if cur.result == "open" => cur.asks.push(at),
                "done" if cur.result == "open" => {
                    cur.result = "finished".into();
                    cur.ended_at = Some(at);
                }
                "error" if cur.result == "open" => {
                    cur.result = "failed".into();
                    cur.ended_at = Some(at);
                }
                "exit" => {
                    if let Ok(AgentEvent::Exit {
                        code, termination, ..
                    }) = crate::json_from_str(&body)
                    {
                        cur.result = match (code, termination) {
                            (_, Some(crate::event::ExitTermination::Stopped)) => "stopped",
                            (None, Some(crate::event::ExitTermination::Unexpected)) => "failed",
                            (None, None) => "stopped", // Preserve the historical interpretation of untagged rows.
                            (Some(0), _) if cur.result != "failed" => "finished",
                            (Some(0), _) | (Some(_), _) => "failed",
                        }
                        .into();
                        cur.ended_at = Some(at);
                    }
                }
                _ => {}
            }
        }
        Ok(out)
    }
    /// Current mesh routes. Only a present row without an owner can be local.
    pub fn thread_routes(&self) -> Result<std::collections::HashMap<i64, ThreadRoute>> {
        let mut st = self.conn.prepare_cached(THREAD_ROUTES)?;
        let rows = st.query_map([], thread_route_row)?;
        rows.collect()
    }

    /// Recheck a preview against the same live rows as the mesh, including on cached listeners.
    pub fn preview_route(&self, id: i64) -> Result<Option<ThreadRoute>> {
        self.conn
            .prepare_cached(&format!("{THREAD_ROUTES} AND t.id=?1"))?
            .query_row([id], thread_route_row)
            .optional()
            .map(|route| route.map(|(_, row)| row))
    }

    pub fn threads(&self) -> Result<Vec<Thread>> {
        // A linked child waiting for its parent has no local parent_id yet. Keep its history
        // available by id without listing it as a lead.
        let mut s = self.conn.prepare_cached(&format!(
            "SELECT {THREAD_COLS} FROM threads WHERE {} AND {}
             AND NOT EXISTS (SELECT 1 FROM sync_waiting_parent WHERE child=threads.id)
             ORDER BY updated_at DESC, id DESC",
            crate::memlayers::oplog::not_dropped("threads.id"),
            crate::memlayers::oplog::not_dropped("threads.parent_id"),
        ))?;
        let r = s.query_map([], thread_row)?;
        r.collect()
    }
    /// [`Store::threads`]' rows whose parent is `parent`, by the parent index: a view of one thread reads its own side
    /// threads, never every thread (each of which may read its worktree's `.git`).
    pub fn child_threads(&self, parent: i64) -> Result<Vec<Thread>> {
        let mut s = self.conn.prepare_cached(&format!(
            "SELECT {THREAD_COLS} FROM threads WHERE parent_id=?1 AND {} AND {} ORDER BY updated_at DESC, id DESC",
            crate::memlayers::oplog::not_dropped("threads.id"),
            crate::memlayers::oplog::not_dropped("threads.parent_id"),
        ))?;
        let r = s.query_map([parent], thread_row)?;
        r.collect()
    }
    /// [`Store::threads`]' rows among `ids`, each by its key.
    pub fn threads_among(&self, ids: &[i64]) -> Result<Vec<Thread>> {
        if ids.is_empty() {
            return Ok(Vec::new());
        }
        let ids = serde_json::Value::from(ids).to_string();
        let mut s = self.conn.prepare_cached(&format!(
            "SELECT {THREAD_COLS} FROM threads WHERE id IN (SELECT value FROM json_each(?1)) AND {} AND {}
             ORDER BY updated_at DESC, id DESC",
            crate::memlayers::oplog::not_dropped("threads.id"),
            crate::memlayers::oplog::not_dropped("threads.parent_id"),
        ))?;
        let r = s.query_map([ids], thread_row)?;
        r.collect()
    }
    /// Whether `parent_id` has any child/side threads (uses the `threads_parent` index).
    pub fn has_child_threads(&self, parent_id: i64) -> Result<bool> {
        self.conn
            .prepare_cached("SELECT 1 FROM threads WHERE parent_id=?1 LIMIT 1")?
            .exists([parent_id])
    }
    /// Every stored provider switch, oldest first, as `{thread_id,from,to,reason,at}`; one thread's when `thread_id` is given.
    pub fn provider_switches(&self, thread_id: Option<i64>) -> Result<Vec<serde_json::Value>> {
        let mut s = self.conn.prepare_cached(
            "SELECT thread_id,body,created_at FROM messages WHERE kind='provider_switch' AND (?1 IS NULL OR thread_id=?1) ORDER BY id",
        )?;
        let rows = s.query_map(params![thread_id], |r| {
            Ok((
                r.get::<_, i64>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, i64>(2)?,
            ))
        })?;
        let mut out = Vec::new();
        for row in rows {
            let (thread_id, body, at) = row?;
            if let Ok(mut v) = crate::json_from_str::<serde_json::Value>(&body) {
                if let Some(o) = v.as_object_mut() {
                    o.remove("type");
                    o.insert("thread_id".into(), thread_id.into());
                    o.insert("at".into(), at.into());
                    out.push(v);
                }
            }
        }
        Ok(out)
    }
    /// Put `body` in `thread_id`'s first `model` marker (`team::model_marker`), or add the marker when it has none.
    pub fn set_model_marker(&self, thread_id: i64, body: &str) -> Result<()> {
        let kept = self.conn.execute(
            "UPDATE messages SET body=?2 WHERE id=(SELECT MIN(id) FROM messages WHERE thread_id=?1 AND kind='model')",
            params![thread_id, body],
        )?;
        if kept == 0 {
            self.add_message(thread_id, "agent", "model", body)?;
        }
        Ok(())
    }
    /// Register before showing the first piece. Only the pump owns the batch, so cancelling it cannot leave
    /// words for a later writer to resurrect.
    pub fn defer_text<T: PendingText + 'static>(
        &self,
        thread_id: i64,
        batch: &std::sync::Arc<T>,
    ) -> Result<()> {
        self.flush_text(thread_id)?;
        let mut pending = self.pending_text.borrow_mut();
        pending.retain(|_, batch| batch.strong_count() != 0);
        let weak = std::sync::Arc::downgrade(batch);
        pending.insert(thread_id, weak);
        Ok(())
    }

    /// Take the batch first: its own event goes through the same write path.
    pub fn flush_text(&self, thread_id: i64) -> Result<()> {
        let pending = self.pending_text.borrow_mut().remove(&thread_id);
        if let Some(batch) = pending.and_then(|b| b.upgrade()) {
            batch.write(self, thread_id)?;
        }
        Ok(())
    }

    /// The id of thread `thread_id`'s newest row, whoever wrote it (a batch still held is not written yet).
    pub fn newest_message_id(&self, thread_id: i64) -> Result<Option<i64>> {
        self.conn.query_row(
            "SELECT MAX(id) FROM messages WHERE thread_id=?1",
            [thread_id],
            |r| r.get(0),
        )
    }

    pub fn add_message(&self, thread_id: i64, role: &str, kind: &str, body: &str) -> Result<i64> {
        self.flush_text(thread_id)?;
        let t = now();
        self.conn.execute(
            "INSERT INTO messages(thread_id,role,kind,body,created_at) VALUES(?1,?2,?3,?4,?5)",
            params![thread_id, role, kind, body, t],
        )?;
        let id = self.conn.last_insert_rowid();
        self.conn.execute(
            "UPDATE threads SET updated_at=?2 WHERE id=?1",
            params![thread_id, t],
        )?;
        // The sweep, not this row alone: a reply folded just before it joins the log ahead of it, in order.
        if !streamed_piece(role, kind, body) {
            crate::memlayers::oplog::msg_pending(&self.conn)?;
        }
        if role == "user" && kind == "text" {
            self.runlog_sink_user(thread_id, body, None);
        }
        self.message_written(thread_id, !streamed_piece(role, kind, body));
        Ok(id)
    }

    /// Between desktop acceptance and the run's user row. Only one start owns a
    /// thread at a time. A failed claim leaves both the queue and receipt alone.
    pub fn stage_prompt(&self, run: &str, thread: i64, text: &str) -> rusqlite::Result<()> {
        self.set_kv(
            &format!("starting.prompt.{run}"),
            &serde_json::json!([thread, text]).to_string(),
        )
    }

    pub fn finish_prompt(&self, run: &str) -> rusqlite::Result<bool> {
        self.conn
            .execute(
                "DELETE FROM app_kv WHERE key=?1",
                [format!("starting.prompt.{run}")],
            )
            .map(|n| n > 0)
    }

    /// A restart cannot reproduce the original authority, model or folder.
    /// Leave the interrupted start visible ahead of later steers for review.
    pub fn recover_prompts(&self) -> rusqlite::Result<()> {
        let tx = self.conn.unchecked_transaction()?;
        tx.execute_batch(
            "INSERT INTO turn_queue(thread_id,text,position,created_at)
             SELECT t.id,json_extract(k.value,'$[1]'),
                    COALESCE((SELECT MIN(position) FROM turn_queue WHERE thread_id=t.id),1)-1,
                    t.updated_at
             FROM app_kv k JOIN threads t ON t.id=json_extract(k.value,'$[0]')
             WHERE k.key GLOB 'starting.prompt.*' ORDER BY k.rowid;
             DELETE FROM app_kv WHERE key GLOB 'starting.prompt.*';",
        )?;
        tx.commit()
    }

    /// Insert a message and associate it with its producing run atomically.
    pub fn add_run_message(
        &self,
        run_id: &str,
        thread_id: i64,
        role: &str,
        kind: &str,
        body: &str,
    ) -> Result<i64> {
        self.add_run_message_by(run_id, thread_id, role, kind, body, None)
    }

    /// The assignment that opened a child session, independent of the visible page.
    pub fn first_prompt(&self, thread_id: i64) -> Result<Option<(i64, String)>> {
        self.conn.query_row(
            "SELECT id,body FROM messages WHERE thread_id=?1 AND role='user' AND kind='text' ORDER BY id LIMIT 1",
            params![thread_id],
            |r| Ok((r.get(0)?, r.get(1)?)),
        ).optional()
    }

    /// Who asked a thread's latest prompt, and when (ms): the author stamped on it (a guest in a shared thread), `None`
    /// for the device's owner. `None` overall when the thread has no prompt.
    pub fn last_prompt_author(&self, thread_id: i64) -> Result<Option<(Option<String>, i64)>> {
        let got = self
            .conn
            .query_row(
                "SELECT author, created_at FROM messages WHERE thread_id=?1 AND role='user' AND kind='text'
                 ORDER BY id DESC LIMIT 1",
                params![thread_id],
                |r| Ok((r.get::<_, Option<String>>(0)?, r.get::<_, i64>(1)?)),
            )
            .optional()?;
        Ok(got.map(|(a, at)| (a.filter(|a| !a.is_empty() && a != "me"), at)))
    }

    /// When the thread's newest run began (ms): the time of that run's first row, its prompt. A clock counted from it
    /// reads the same however often the thread is reopened. `None` before any run wrote a row.
    pub fn run_started_at(&self, thread_id: i64) -> Result<Option<i64>> {
        self.conn
            .query_row(
                "SELECT MIN(m.created_at) FROM run_messages rm JOIN messages m ON m.id=rm.msg_id
                 WHERE rm.thread_id=?1 AND rm.run_id=(SELECT run_id FROM run_messages WHERE thread_id=?1
                 ORDER BY msg_id DESC LIMIT 1)",
                params![thread_id],
                |r| r.get::<_, Option<i64>>(0),
            )
            .optional()
            .map(Option::flatten)
    }

    /// Whether run `run_id` of `thread_id` has its exit stored: from then on the thread reads as that run left it.
    pub fn run_exited(&self, thread_id: i64, run_id: &str) -> Result<bool> {
        self.conn.query_row(
            "SELECT EXISTS(SELECT 1 FROM run_messages rm JOIN messages m ON m.id=rm.msg_id AND m.thread_id=rm.thread_id
             WHERE rm.thread_id=?1 AND rm.run_id=?2 AND m.kind='exit')",
            params![thread_id, run_id],
            |r| r.get(0),
        )
    }

    /// `add_run_message` that also stamps the author on the message (J1: a session prompt keeps who asked).
    pub fn add_run_message_by(
        &self,
        run_id: &str,
        thread_id: i64,
        role: &str,
        kind: &str,
        body: &str,
        author: Option<&str>,
    ) -> Result<i64> {
        self.add_run_message_from(
            run_id,
            thread_id,
            role,
            kind,
            body,
            PromptOrigin::Other(author),
        )
    }

    pub fn add_run_message_from(
        &self,
        run_id: &str,
        thread_id: i64,
        role: &str,
        kind: &str,
        body: &str,
        origin: PromptOrigin<'_>,
    ) -> Result<i64> {
        self.flush_text(thread_id)?;
        let tx = self.conn.unchecked_transaction()?;
        let (msg_id, _) =
            Self::insert_run_message(&tx, run_id, thread_id, role, kind, body, origin)?;
        if role == "user" && kind == "text" {
            self.finish_prompt(run_id)?;
        }
        tx.commit()?;
        if role == "user" && kind == "text" {
            self.runlog_sink_user(thread_id, body, origin.author());
        }
        self.message_written(thread_id, !streamed_piece(role, kind, body));
        Ok(msg_id)
    }
    fn insert_run_message(
        tx: &Transaction<'_>,
        run_id: &str,
        thread_id: i64,
        role: &str,
        kind: &str,
        body: &str,
        origin: PromptOrigin<'_>,
    ) -> Result<(i64, i64)> {
        let author = origin.author();
        let at = now();
        tx.execute(
            "INSERT INTO messages(thread_id,role,kind,body,author,created_at) VALUES(?1,?2,?3,?4,?5,?6)",
            params![thread_id, role, kind, body, author, at],
        )?;
        let msg_id = tx.last_insert_rowid();
        tx.execute(
            "UPDATE threads SET updated_at=?2 WHERE id=?1",
            params![thread_id, at],
        )?;
        tx.execute(
            "INSERT INTO run_messages(run_id,thread_id,msg_id) VALUES(?1,?2,?3)",
            params![run_id, thread_id, msg_id],
        )?;
        if let ("user", "text", PromptOrigin::Composer(chips)) = (role, kind, origin) {
            // Pilot DMs and threads converted to group chats can still have kind 'chat'.
            for chip in chips {
                tx.execute(
                    "INSERT OR IGNORE INTO thread_chips(thread_id,thread_uid,msg_id)
                     SELECT ?1, r.room_uid, ?3 FROM rooms r JOIN threads t ON t.id=r.thread_id
                     WHERE r.room_uid=?2 AND t.id<>?1 AND t.kind='chat' AND t.parent_id IS NULL AND t.archived=0
                       AND EXISTS (SELECT 1 FROM threads WHERE id=?1 AND parent_id IS NULL)
                       AND NOT EXISTS (SELECT 1 FROM chats WHERE id='n'||t.id)
                       AND NOT EXISTS (SELECT 1 FROM app_kv WHERE key='dm.thread.'||t.id)",
                    params![thread_id, chip.thread_uid, msg_id],
                )?;
            }
        }
        if !streamed_piece(role, kind, body) {
            crate::memlayers::oplog::msg_pending(tx)?;
        }
        Ok((msg_id, at))
    }

    /// Keep the previous checkpoint resumable until the entire new turn is durable.
    #[allow(clippy::too_many_arguments)]
    pub fn start_checkpoint_turn(
        &self,
        thread: i64,
        run: &str,
        prompt: &str,
        origin: PromptOrigin<'_>,
        side: &crate::context_handoff::Side,
        folders: (&str, &str),
        handoff: Option<&crate::context_handoff::Plan>,
    ) -> Result<()> {
        self.flush_text(thread)?;
        let tx = self.conn.unchecked_transaction()?;
        if self.imported_key(thread)?.is_some() {
            return Err(read_only());
        }
        if let Some(plan) = handoff {
            self.record_context_handoff(thread, plan, run, None)?;
        }
        let (id, at) = Self::insert_run_message(&tx, run, thread, "user", "text", prompt, origin)?;
        self.finish_prompt(run)?;
        self.set_kv(
            &crate::turnqueue::own_prompt_key(thread),
            &format!("{id}:{at}"),
        )?;
        tx.execute(
            "UPDATE turn_next SET resume_at=NULL, updated_at=?2 WHERE thread_id=?1",
            params![thread, at],
        )?;
        if self.thread(thread)?.is_some_and(|t| t.agent != side.agent) {
            let who = serde_json::json!({"type":"who","agent":side.agent}).to_string();
            self.add_message(thread, "agent", "who", &who)?;
        }
        self.begin_checkpoint(thread, run, id, side, folders.0, folders.1)?;
        write_thread_status(&tx, thread, "running", at)?;
        tx.commit()?;
        if handoff.is_some() {
            let _ = self.prepare_continue(thread, &side.agent, &side.model);
        }
        self.runlog_sink_user(thread, prompt, None);
        self.message_written(thread, true);
        Ok(())
    }
    /// 1057: a reply that has ended is stored as one row. Each reply among the thread's trailing streamed text rows (after
    /// its last other row) is folded into the newest of its rows, which keeps its id (and so stays unread and in its run).
    /// A reply is one writer's, as [`replies`] reads it: when two wrote into the thread at once, each one's stretch is
    /// folded on its own, under its own uid. A reply of one row, an imported thread's rows and pieces from before uids
    /// were bound are left as they are. When search had indexed part of a reply already, the segment that holds it is
    /// rewritten in the same transaction ([`crate::search::refold`]). Rows written the old way read the same either way:
    /// a reader concatenates consecutive text rows.
    /// The kept row takes the first folded row's created_at, so the reply shows when it started. A reader that pages
    /// agent text rows by id cursor may see the start of a reply again after a fold (the kept row now holds it).
    /// The fold and the search indexer each read and write inside one IMMEDIATE transaction, so neither acts on rows the
    /// other changed after it read them: an indexer that goes first moves its mark and the fold leaves the reply; a fold
    /// that goes first leaves the indexer only the kept row. Fewer than two trailing rows are seen without the write
    /// lock and left at once.
    fn coalesce_reply(&self, thread_id: i64) -> Result<()> {
        const TRAILING: &str = "FROM messages WHERE thread_id=?1 AND id>COALESCE((SELECT MAX(id)
                 FROM messages WHERE thread_id=?1 AND NOT (role='agent' AND kind='text')),0)";
        let trailing: i64 =
            self.conn
                .query_row(&format!("SELECT COUNT(*) {TRAILING}"), [thread_id], |r| {
                    r.get(0)
                })?;
        if trailing < 2 {
            return Ok(());
        }
        let tx = rusqlite::Transaction::new_unchecked(
            &self.conn,
            rusqlite::TransactionBehavior::Immediate,
        )?;
        let first: Option<i64> =
            tx.query_row(&format!("SELECT MIN(id) {TRAILING}"), [thread_id], |r| {
                r.get(0)
            })?;
        let Some(first) = first else {
            return Ok(());
        };
        for (rows, _) in replies(&tx, thread_id, first)? {
            fold_rows(&tx, thread_id, &rows)?;
        }
        tx.commit()?;
        Ok(())
    }

    /// The uid message `id` is logged under: its own once logged, the one bound when it was written before that, `None`
    /// for a streamed reply's later piece (the reply's is [`Store::reply_uid`]) and an imported thread's message.
    pub fn message_uid(&self, id: i64) -> Result<Option<String>> {
        Ok(self
            .conn
            .query_row(
                "SELECT COALESCE(NULLIF(m.uid,''), b.uid) FROM messages m LEFT JOIN sync_msg_uid b ON b.msg_id=m.id
                 WHERE m.id=?1",
                [id],
                |r| r.get::<_, Option<String>>(0),
            )
            .optional()?
            .flatten())
    }

    /// This store's row of the message that travels under `uid`, logged or still waiting for the log; `None` when it is
    /// not here (yet).
    pub fn message_with_uid(&self, uid: &str) -> Result<Option<i64>> {
        self.conn
            .query_row(
                "SELECT id FROM messages WHERE uid=?1 UNION ALL SELECT msg_id FROM sync_msg_uid WHERE uid=?1 LIMIT 1",
                [uid],
                |r| r.get(0),
            )
            .optional()
    }

    /// The uid the newest reply streamed in thread `thread_id` is stored and logged under, bound when its first row was
    /// written; `None` once it is logged, and before any reply.
    pub fn reply_uid(&self, thread_id: i64) -> Result<Option<String>> {
        self.conn
            .query_row(
                "SELECT b.uid FROM sync_msg_uid b JOIN messages m ON m.id=b.msg_id
                 WHERE m.thread_id=?1 AND m.role='agent' AND m.kind='text' ORDER BY b.msg_id DESC LIMIT 1",
                [thread_id],
                |r| r.get(0),
            )
            .optional()
    }

    /// The uid of the streamed reply row `row` is a piece of: its first row's, bound when it was written (or its own once
    /// logged). A reply is one writer's (one run and author) streamed pieces that follow each other in their thread:
    /// another writer's piece between them, when two stream into one thread at once, starts a reply of its own, and so
    /// does a piece after a whole message. A whole message answers its own binding, and an imported line its own uid.
    /// `None` for a row that is in no reply here.
    pub fn reply_uid_of(&self, row: i64) -> Result<Option<String>> {
        Ok(self
            .conn
            .query_row(REPLY_UID_OF, [row], |r| r.get::<_, Option<String>>(0))
            .optional()?
            .flatten())
    }

    /// [`Store::coalesce_reply`] for an ending event: a failed fold is logged once and never fails the event insert
    /// (the reply then stays as its streamed rows, which read the same).
    fn fold_reply(&self, thread_id: i64) {
        if let Err(e) = self.coalesce_reply(thread_id) {
            eprintln!("sequence: thread {thread_id}: reply not folded: {e}");
        }
    }

    /// Store a small run of streamed text deltas in one transaction. The caller bounds each
    /// batch so chat reads never wait behind an unbounded stream write.
    pub fn add_text_events(&self, thread_id: i64, deltas: &[String]) -> Result<()> {
        self.add_text_events_inner(thread_id, None, deltas)
    }

    /// [`Store::add_text_events`] from a run on `agent`: the run log names that agent, not the thread's stored one.
    pub fn add_text_events_as(&self, thread_id: i64, agent: &str, deltas: &[String]) -> Result<()> {
        self.add_text_events_inner(thread_id, Some(agent), deltas)
    }

    fn add_text_events_inner(
        &self,
        thread_id: i64,
        agent: Option<&str>,
        deltas: &[String],
    ) -> Result<()> {
        if deltas.is_empty() {
            return Ok(());
        }
        self.flush_text(thread_id)?;
        let tx = self.conn.unchecked_transaction()?;
        let t = now();
        {
            let mut insert = tx.prepare_cached(
                "INSERT INTO messages(thread_id,role,kind,body,created_at) VALUES(?1,'agent','text',?2,?3)",
            )?;
            for delta in deltas {
                let body = crate::json_to_string(&AgentEvent::Text {
                    delta: delta.clone(),
                    phase: None,
                })
                .map_err(|e| rusqlite::Error::ToSqlConversionFailure(Box::new(e)))?;
                insert.execute(params![thread_id, body, t])?;
            }
        }
        tx.execute(
            "UPDATE threads SET updated_at=?2 WHERE id=?1",
            params![thread_id, t],
        )?;
        // No sweep here: a streamed piece joins the sync log only once its reply is folded (the ending event's insert
        // sweeps it), and sweeping at every batch rescanned the whole open reply each time (a 10,000-delta stream).
        tx.commit()?;
        self.runlog_sink_assistant(thread_id, agent, &deltas.concat());
        self.message_written(thread_id, false);
        Ok(())
    }

    /// Store streamed text batches and their run associations in one transaction.
    pub fn add_run_text_events(
        &self,
        run_id: &str,
        thread_id: i64,
        deltas: &[String],
    ) -> Result<Vec<i64>> {
        self.add_run_text_events_inner(run_id, thread_id, None, deltas)
    }

    /// [`Store::add_run_text_events`] from a run on `agent`: the run log names that agent, not the thread's stored one.
    pub fn add_run_text_events_as(
        &self,
        run_id: &str,
        thread_id: i64,
        agent: &str,
        deltas: &[String],
    ) -> Result<Vec<i64>> {
        self.add_run_text_events_inner(run_id, thread_id, Some(agent), deltas)
    }

    fn add_run_text_events_inner(
        &self,
        run_id: &str,
        thread_id: i64,
        agent: Option<&str>,
        deltas: &[String],
    ) -> Result<Vec<i64>> {
        if deltas.is_empty() {
            return Ok(Vec::new());
        }
        self.flush_text(thread_id)?;
        let tx = self.conn.unchecked_transaction()?;
        let at = now();
        let mut ids = Vec::with_capacity(deltas.len());
        {
            let mut insert = tx.prepare_cached("INSERT INTO messages(thread_id,role,kind,body,created_at) VALUES(?1,'agent','text',?2,?3)")?;
            let mut associate = tx.prepare_cached(
                "INSERT OR IGNORE INTO run_messages(run_id,thread_id,msg_id) VALUES(?1,?2,?3)",
            )?;
            for delta in deltas {
                let body = crate::json_to_string(&AgentEvent::Text {
                    delta: delta.clone(),
                    phase: None,
                })
                .map_err(|e| rusqlite::Error::ToSqlConversionFailure(Box::new(e)))?;
                insert.execute(params![thread_id, body, at])?;
                let id = tx.last_insert_rowid();
                associate.execute(params![run_id, thread_id, id])?;
                ids.push(id);
            }
        }
        tx.execute(
            "UPDATE threads SET updated_at=?2 WHERE id=?1",
            params![thread_id, at],
        )?;
        // No sweep here: a streamed piece joins the sync log only once its reply is folded (the ending event's insert
        // sweeps it), and sweeping at every batch rescanned the whole open reply each time (a 10,000-delta stream).
        tx.commit()?;
        self.runlog_sink_assistant(thread_id, agent, &deltas.concat());
        self.message_written(thread_id, false);
        Ok(ids)
    }
    /// Resolve the target again at use time. A reused numeric id names a different room.
    pub fn owner_mentions_thread(&self, thread_id: i64, target: i64) -> Result<bool> {
        self.conn
            .prepare_cached(
                "SELECT 1 FROM thread_chips c JOIN rooms r ON c.thread_uid=r.room_uid
                 WHERE c.thread_id=?1 AND r.thread_id=?2 LIMIT 1",
            )?
            .exists(params![thread_id, target])
    }
    /// The text of thread `thread_id`'s prompts (the person's own messages) that contain `needle`.
    pub fn prompts_containing(&self, thread_id: i64, needle: &str) -> Result<Vec<String>> {
        let mut s = self.conn.prepare_cached(
            "SELECT body FROM messages WHERE thread_id=?1 AND role='user' AND instr(body, ?2) > 0",
        )?;
        let rows = s.query_map(params![thread_id, needle], |r| r.get(0))?;
        rows.collect()
    }
    /// Page of messages after `after_id` (keyset pagination for the virtualized list), oldest
    /// first. With `after_id` 0 (no cursor) a thread longer than `limit` returns its NEWEST
    /// `limit` messages, still oldest first: a reopened or re-packed thread needs its tail, not its
    /// first rows.
    pub fn messages(&self, thread_id: i64, after_id: i64, limit: i64) -> Result<Vec<Message>> {
        let sql = if after_id == 0 {
            "SELECT id,thread_id,role,kind,body,created_at FROM (SELECT id,thread_id,role,kind,body,created_at FROM messages WHERE thread_id=?1 AND id>?2 ORDER BY id DESC LIMIT ?3) ORDER BY id"
        } else {
            "SELECT id,thread_id,role,kind,body,created_at FROM messages WHERE thread_id=?1 AND id>?2 ORDER BY id LIMIT ?3"
        };
        let mut s = self.conn.prepare_cached(sql)?;
        let r = s.query_map(params![thread_id, after_id, limit], |r| {
            Ok(Message {
                id: r.get(0)?,
                thread_id: r.get(1)?,
                role: r.get(2)?,
                kind: r.get(3)?,
                body: r.get(4)?,
                created_at: r.get(5)?,
                run_id: None,
            })
        })?;
        let mut rows = r.collect::<Result<Vec<_>>>()?;
        self.fill_runs(thread_id, &mut rows)?;
        Ok(rows)
    }
    /// The messages from `from_id` up to (not with) `before_id`, oldest first: the rows between a search result and
    /// the oldest one a reader has.
    pub fn messages_between(
        &self,
        thread_id: i64,
        from_id: i64,
        before_id: i64,
    ) -> Result<Vec<Message>> {
        let mut s = self.conn.prepare_cached("SELECT id,thread_id,role,kind,body,created_at FROM messages WHERE thread_id=?1 AND id>=?2 AND id<?3 ORDER BY id")?;
        let r = s.query_map(params![thread_id, from_id, before_id], |r| {
            Ok(Message {
                id: r.get(0)?,
                thread_id: r.get(1)?,
                role: r.get(2)?,
                kind: r.get(3)?,
                body: r.get(4)?,
                created_at: r.get(5)?,
                run_id: None,
            })
        })?;
        let mut rows = r.collect::<Result<Vec<_>>>()?;
        self.fill_runs(thread_id, &mut rows)?;
        Ok(rows)
    }

    /// The `limit` messages just before `before_id`, oldest first: the page before the one a reader already has.
    pub fn messages_before(
        &self,
        thread_id: i64,
        before_id: i64,
        limit: i64,
    ) -> Result<Vec<Message>> {
        let mut s = self.conn.prepare_cached("SELECT id,thread_id,role,kind,body,created_at FROM (SELECT id,thread_id,role,kind,body,created_at FROM messages WHERE thread_id=?1 AND id<?2 ORDER BY id DESC LIMIT ?3) ORDER BY id")?;
        let r = s.query_map(params![thread_id, before_id, limit], |r| {
            Ok(Message {
                id: r.get(0)?,
                thread_id: r.get(1)?,
                role: r.get(2)?,
                kind: r.get(3)?,
                body: r.get(4)?,
                created_at: r.get(5)?,
                run_id: None,
            })
        })?;
        let mut rows = r.collect::<Result<Vec<_>>>()?;
        self.fill_runs(thread_id, &mut rows)?;
        Ok(rows)
    }
    /// Each row's turn ([`Message::run_id`]), read for the rows' id range in one pass over the thread's run rows. A
    /// prompt several runs answered (a group's shared input) names the first of them by id.
    fn fill_runs(&self, thread_id: i64, rows: &mut [Message]) -> Result<()> {
        let (Some(lo), Some(hi)) = (rows.first().map(|m| m.id), rows.last().map(|m| m.id)) else {
            return Ok(());
        };
        let runs: std::collections::HashMap<i64, String> = self
            .conn
            .prepare_cached(
                "SELECT msg_id, MIN(run_id) FROM run_messages WHERE thread_id=?1 AND msg_id BETWEEN ?2 AND ?3 GROUP BY msg_id",
            )?
            .query_map(params![thread_id, lo, hi], |r| Ok((r.get(0)?, r.get(1)?)))?
            .collect::<Result<_>>()?;
        for m in rows {
            m.run_id = runs.get(&m.id).cloned();
        }
        Ok(())
    }
    /// The newest `limit` text messages of a thread (what a prompt can carry as history), oldest first. Workbench
    /// rows (steps, plans, approvals, patches) are not read at all, so they cannot crowd the conversation out of the
    /// limit either.
    pub fn text_messages(&self, thread_id: i64, limit: i64) -> Result<Vec<Message>> {
        let mut s = self.conn.prepare_cached("SELECT id,thread_id,role,kind,body,created_at FROM (SELECT id,thread_id,role,kind,body,created_at FROM messages WHERE thread_id=?1 AND kind='text' ORDER BY id DESC LIMIT ?2) ORDER BY id")?;
        let r = s.query_map(params![thread_id, limit], |r| {
            Ok(Message {
                id: r.get(0)?,
                thread_id: r.get(1)?,
                role: r.get(2)?,
                kind: r.get(3)?,
                body: r.get(4)?,
                created_at: r.get(5)?,
                run_id: None,
            })
        })?;
        r.collect()
    }
    /// Remember a global note (every turn gets it, [`NoteOrigin::Global`]): the person's explicit "for every agent" (Make
    /// global, `memory_remember` with `global`). A key is unique per scope and project, so this writes the note of no
    /// project with that scope and key (a chat's note, or an old one from before workspaces, becomes global) and never
    /// touches a project's note under the same key. `updated_at` moves only when the text changes
    /// ([`SAME_TEXT_KEEPS_TIME`]).
    pub fn remember(&self, scope: &str, key: &str, body: &str, source_agent: &str) -> Result<()> {
        self.conn.execute(&format!("INSERT INTO memory(scope,key,body,source_agent,updated_at,is_global) VALUES(?1,?2,?3,?4,?5,1)
            ON CONFLICT(scope,project,key) DO UPDATE SET body=excluded.body, source_agent=excluded.source_agent, {SAME_TEXT_KEEPS_ALIASES}, {SAME_TEXT_KEEPS_TIME}, is_global=1"),
            params![scope, key, body, source_agent, now()]).map(|_| ())
    }
    /// Remember a note that only turns in `project` see (`None` or an empty string: a global note, every turn). A key is
    /// unique per scope and project, so this writes `project`'s note with that scope and key; another project's stays as
    /// it is.
    pub fn remember_in_project(
        &self,
        scope: &str,
        key: &str,
        body: &str,
        source_agent: &str,
        project: Option<&str>,
    ) -> Result<()> {
        let project = project.unwrap_or("");
        self.conn.execute(&format!("INSERT INTO memory(scope,key,body,source_agent,updated_at,project,is_global) VALUES(?1,?2,?3,?4,?5,?6,?7)
            ON CONFLICT(scope,project,key) DO UPDATE SET body=excluded.body, source_agent=excluded.source_agent, {SAME_TEXT_KEEPS_ALIASES}, {SAME_TEXT_KEEPS_TIME}, is_global=excluded.is_global"),
            params![scope, key, body, source_agent, now(), project, project.is_empty()]).map(|_| ())
    }
    /// Remember a note tagged to a project, a chat and a thread (D4). A key is unique per scope and project, so this writes
    /// the note of `tags.project` and moves it to these chat and thread tags. With no project it is that chat's note
    /// ([`NoteOrigin::Chat`]). With no tag at all it is a save again (the Rules page's edit, the Memory tab's Undo): a note
    /// of no project already under that scope and key keeps where it lives, its chat, thread and origin (a chat's note stays
    /// that chat's, an old one stays from before workspaces), and a new key is the person's global note. Making a note
    /// global is the person's explicit choice, [`Store::remember`].
    pub fn remember_tagged(
        &self,
        scope: &str,
        key: &str,
        body: &str,
        source_agent: &str,
        tags: &MemoryTags,
    ) -> Result<()> {
        let project = tags.project.as_deref().unwrap_or("");
        let moves = moves_to(tags);
        self.conn.execute(&format!("INSERT INTO memory(scope,key,body,source_agent,updated_at,project,chat_id,thread_id,is_global) VALUES(?1,?2,?3,?4,?5,?6,?7,?8,?9)
            ON CONFLICT(scope,project,key) DO UPDATE SET body=excluded.body, source_agent=excluded.source_agent, {SAME_TEXT_KEEPS_ALIASES}, {SAME_TEXT_KEEPS_TIME}{moves}"),
            params![scope, key, body, source_agent, now(), project, tags.chat, tags.thread, untagged(tags)]).map(|_| ())
    }
    /// A note an agent wrote (a `memory_write`, a memory event in its stream): as [`Store::remember_tagged`], with the
    /// body passed through [`crate::proof::redact`] first, so a key the agent read or a line planted for it never lands in
    /// the memory table and comes back in every later turn. The person's own saves ([`Store::remember`], and the tagged
    /// save of the Memory tab) are theirs and are stored as typed.
    pub fn remember_agent_note(
        &self,
        scope: &str,
        key: &str,
        body: &str,
        source_agent: &str,
        tags: &MemoryTags,
    ) -> Result<()> {
        self.remember_agent_note_aliased(scope, key, body, None, source_agent, tags)
    }
    /// [`Store::remember_agent_note`] with the other words someone might search the note with (ticket 60, `aliases`: an
    /// agent's `memory` write). They are indexed beside the key and the body and never shown ([`crate::recall::note_line`]
    /// does not carry them, so the block and the cursor hashes are what they were). They pass through the same redaction
    /// as the body, are put on one line and are cut at [`crate::recall::ALIASES_MAX`] bytes. `None` or blank aliases keep
    /// the ones the note has when its text is unchanged and clear them when it changed; given aliases replace them either
    /// way. The note's time moves only with its text, as it did.
    pub fn remember_agent_note_aliased(
        &self,
        scope: &str,
        key: &str,
        body: &str,
        aliases: Option<&str>,
        source_agent: &str,
        tags: &MemoryTags,
    ) -> Result<()> {
        let tx = self.conn.unchecked_transaction()?;
        self.remember_tagged(scope, key, &crate::proof::redact(body), source_agent, tags)?;
        let given =
            crate::recall::clean_aliases(&crate::proof::redact(aliases.unwrap_or_default()));
        if !given.is_empty() {
            tx.execute(
                "UPDATE memory SET aliases=?4 WHERE scope=?1 AND key=?2 AND project=?3 AND aliases<>?4",
                params![scope, key, tags.project.as_deref().unwrap_or(""), given],
            )?;
        }
        tx.commit()
    }
    /// The aliases of note `id` (ticket 60), or `None` when there is no such note. Empty: it has none.
    pub fn note_aliases(&self, id: i64) -> Result<Option<String>> {
        self.conn
            .query_row("SELECT aliases FROM memory WHERE id=?1", params![id], |r| {
                r.get(0)
            })
            .optional()
    }
    /// Remember a structured note: as [`Store::remember_tagged`], with its kind (a save with no tag keeps the note where it
    /// lives). A rewrite that names no kind keeps the note's kind, as a rewrite keeps its pin. Where it was written is its
    /// thread tag; when, its `updated_at`.
    pub fn remember_note(&self, n: &NewNote) -> Result<()> {
        let project = n.tags.project.as_deref().unwrap_or("");
        let kind = n.kind.map_or("", NoteKind::as_str);
        let moves = moves_to(&n.tags);
        self.conn.execute(&format!("INSERT INTO memory(scope,key,body,source_agent,updated_at,project,chat_id,thread_id,kind,is_global) VALUES(?1,?2,?3,?4,?5,?6,?7,?8,?9,?10)
            ON CONFLICT(scope,project,key) DO UPDATE SET body=excluded.body, source_agent=excluded.source_agent, {SAME_TEXT_KEEPS_ALIASES},
            updated_at=CASE WHEN body=excluded.body AND excluded.kind IN ('',kind) THEN updated_at ELSE excluded.updated_at END,
            kind=CASE WHEN excluded.kind='' THEN kind ELSE excluded.kind END{moves}"),
            params![n.scope, n.key, n.body, n.source_agent, now(), project, n.tags.chat, n.tags.thread, kind, untagged(&n.tags)]).map(|_| ())
    }
    /// Set or clear (`None`) the kind of `project`'s note with that scope and key (`None` or empty: the global note).
    /// `false` when there is none.
    pub fn set_memory_kind(
        &self,
        scope: &str,
        key: &str,
        project: Option<&str>,
        kind: Option<NoteKind>,
    ) -> Result<bool> {
        Ok(self.conn.execute(
            "UPDATE memory SET kind=?4 WHERE scope=?1 AND key=?2 AND project=?3",
            params![
                scope,
                key,
                project.unwrap_or(""),
                kind.map_or("", NoteKind::as_str)
            ],
        )? > 0)
    }
    /// The tags a note written from `thread_id` gets by default (D4): the thread's project, its chat (the top of its
    /// parent chain) and the thread itself. A thread that does not exist gives no tags.
    pub fn memory_tags_for_thread(&self, thread_id: i64) -> Result<MemoryTags> {
        let Some(t) = self.thread(thread_id)? else {
            return Ok(MemoryTags::default());
        };
        let mut chat = t.id;
        let mut project = t.project.clone();
        let mut parent = t.parent_id;
        let mut hops = 0;
        while let Some(pid) = parent {
            hops += 1;
            if hops > 64 {
                break;
            }
            match self.thread(pid)? {
                Some(p) => {
                    chat = p.id;
                    if project.is_none() {
                        project = p.project.clone();
                    }
                    parent = p.parent_id;
                }
                None => break,
            }
        }
        Ok(MemoryTags {
            project: project.filter(|p| !p.is_empty()),
            chat: Some(chat),
            thread: Some(thread_id),
        })
    }
    /// [`Store::recall`] narrowed by tags (D4): each tag that is set must match exactly (a project filter also keeps
    /// the global notes when `include_global`, as a turn in that project sees them). Unset tags do not filter.
    pub fn recall_filtered(
        &self,
        query: &str,
        limit: i64,
        filter: &MemoryTags,
        include_global: bool,
    ) -> Result<Vec<MemoryItem>> {
        let project = filter.project.as_deref().filter(|p| !p.is_empty());
        let keep = |m: &MemoryItem| {
            let p_ok = match project {
                None => true,
                Some(p) => match m.project.as_deref() {
                    Some(x) => x == p,
                    None => include_global && m.origin == NoteOrigin::Global,
                },
            };
            p_ok && filter.chat.is_none_or(|c| m.chat == Some(c))
                && filter.thread.is_none_or(|t| m.thread == Some(t))
        };
        Ok(self
            .recall(query, i64::MAX)?
            .into_iter()
            .filter(keep)
            .take(limit.max(0) as usize)
            .collect())
    }
    /// [`Store::recall_for_reader`] for a turn working in `project` (`None` or empty: a turn in no project folder): the
    /// global notes and that project's notes only. Changed contract (slice 15): `None` no longer keeps every note; a
    /// turn with no folder gets the global notes only (its chat's too through [`Store::recall_for_reader`]).
    pub fn recall_for_turn_in(
        &self,
        prompt: &str,
        limit: i64,
        project: Option<&str>,
    ) -> Result<Vec<(MemoryItem, &'static str)>> {
        let reader = MemoryTags {
            project: project.map(str::to_string),
            ..Default::default()
        };
        self.recall_for_reader(prompt, limit, &reader)
    }
    /// The notes a turn of `reader` (the project folder it works in and its chat, [`Store::memory_tags_for_thread`]) may
    /// be given, best first, at most `limit` (slice 15): its project's notes, its chat's, and the person's global notes,
    /// never another project's or chat's, never one from before workspaces ([`NoteOrigin`]). Every pinned note it sees,
    /// then the notes the prompt's words rank highest (full-text, key above body, stop words dropped), then at most
    /// [`crate::recall::RECENT_MAX`] of the newest. [`Store::recall_turn_for`] fits them to the byte budget.
    pub fn recall_for_reader(
        &self,
        prompt: &str,
        limit: i64,
        reader: &MemoryTags,
    ) -> Result<Vec<(MemoryItem, &'static str)>> {
        let reader = Reader::of(reader);
        let mut out: Vec<(MemoryItem, &'static str)> = vec![];
        let add = |items: Vec<MemoryItem>,
                   why: &'static str,
                   out: &mut Vec<(MemoryItem, &'static str)>| {
            for m in items {
                if (out.len() as i64) < limit && !out.iter().any(|(x, _)| x.id == m.id) {
                    out.push((m, why));
                }
            }
        };
        // Each list is bounded by `limit`: a store with 20,000 notes costs a few hundred rows, not all of them.
        add(self.recall_pinned(&reader, limit)?, "pinned", &mut out);
        let ranked = self.recall_ranked(prompt, &reader, limit)?;
        // Notes linked to the matched ones by a rare word (ticket 574): after every matched note, before the recent.
        let linked = self.recall_linked(prompt, &reader, &ranked)?;
        add(ranked, "match", &mut out);
        add(linked, "linked", &mut out);
        // The recent notes are the RECENT_MAX newest (polish 1.6), whatever the request: one already in as pinned or
        // matched is not replaced by an older one, so the set does not move with each request.
        add(
            self.recall_read("", None, Some(&reader), crate::recall::RECENT_MAX as i64)?,
            "recent",
            &mut out,
        );
        Ok(out)
    }
    /// Pin or unpin the note a scope and key name with no project: the global note, or, when there is none, the only
    /// note with that key (as before keys were per project). `false` when no note has that scope and key, or when two
    /// projects hold it and none is global ([`Store::pin_memory_in`] names the project).
    pub fn pin_memory(&self, scope: &str, key: &str, pinned: bool) -> Result<bool> {
        Ok(self.conn.execute(
            &format!("UPDATE memory SET pinned=?3 WHERE id={SCOPE_KEY_NOTE}"),
            params![scope, key, pinned as i64],
        )? > 0)
    }
    /// Pin or unpin `project`'s note with that scope and key (`None` or empty: the global note). `false` when there is none.
    pub fn pin_memory_in(
        &self,
        scope: &str,
        key: &str,
        project: Option<&str>,
        pinned: bool,
    ) -> Result<bool> {
        Ok(self.conn.execute(
            "UPDATE memory SET pinned=?4 WHERE scope=?1 AND key=?2 AND project=?3",
            params![scope, key, project.unwrap_or(""), pinned as i64],
        )? > 0)
    }
    /// The notes a turn in no project folder may be given ([`Store::recall_for_turn_in`] with no project): the global
    /// notes. [`Store::recall_turn`] fits them to the byte budget.
    pub fn recall_candidates(
        &self,
        prompt: &str,
        limit: i64,
    ) -> Result<Vec<(MemoryItem, &'static str)>> {
        self.recall_for_turn_in(prompt, limit, None)
    }
    /// The pinned notes `reader` sees ([`seen_by`]), newest first, at most `limit`.
    fn recall_pinned(&self, reader: &Reader, limit: i64) -> Result<Vec<MemoryItem>> {
        let mut s = self.conn.prepare_cached(&format!(
            "SELECT {MEMORY_COLS} FROM memory m WHERE m.pinned=1 AND {} ORDER BY m.updated_at DESC, m.id DESC LIMIT ?1",
            seen_by(2, 3)
        ))?;
        let rows = s
            .query_map(params![limit, reader.project, reader.chat], memory_row)?
            .collect();
        rows
    }
    /// Full-text hits for a sentence, best first: any word that is not a stop word may match
    /// ([`crate::recall::fts_terms`]), and bm25 ranks a note that matches more of them, and rarer ones, higher (key above
    /// body). Notes within [`crate::recall::TIE_BAND`] of the best score are ordered newest first (`updated_at`, then the
    /// later id; changed contract, ticket 59: ties used to go to the lower id); the rest keep their bm25 order, and
    /// the time of the call is never read. A match that scores under
    /// [`crate::recall::MATCH_FLOOR`] of the best one is left out: it matched only words most notes share. No substring
    /// fallback. Only notes `reader` sees ([`seen_by`]).
    fn recall_ranked(&self, query: &str, reader: &Reader, limit: i64) -> Result<Vec<MemoryItem>> {
        let Some(terms) = crate::recall::fts_terms(query) else {
            return Ok(vec![]);
        };
        let mut s = self.conn.prepare_cached(&format!("SELECT {MEMORY_COLS},bm25(memory_fts,5.0,1.0,2.0) AS score FROM memory_fts JOIN memory m ON m.id=memory_fts.rowid WHERE memory_fts MATCH ?1 AND {} ORDER BY score, m.id LIMIT ?2", seen_by(3, 4)))?;
        let rows: Vec<(MemoryItem, f64)> = s
            .query_map(params![terms, limit, reader.project, reader.chat], |r| {
                Ok((memory_row(r)?, r.get(12)?))
            })?
            .collect::<Result<_>>()?;
        // bm25 is negative here, the best first: keep what scores at least the floor's share of the best.
        let best = rows.first().map_or(0.0, |(_, s)| *s);
        let mut kept: Vec<(MemoryItem, f64)> = rows
            .into_iter()
            .filter(|(_, s)| *s <= best * crate::recall::MATCH_FLOOR)
            .collect();
        // Newest wins within the tie band (ticket 59): the notes that score at least [`crate::recall::TIE_BAND`] of the
        // best are one tier, ordered newest first (equal times: the later id), so a correction written under a new key
        // is ranked above the note it corrects when the words cannot tell them apart. The band is a prefix: the rows
        // are best first. The notes below it keep their bm25 order.
        let band = kept
            .iter()
            .take_while(|(_, s)| *s <= best * crate::recall::TIE_BAND)
            .count();
        kept[..band].sort_by_key(|(m, _)| std::cmp::Reverse((m.updated_at, m.id)));
        Ok(kept.into_iter().map(|(m, _)| m).collect())
    }
    /// The notes [`crate::recall::bridge_follow`] links to `seeds` (the ranked notes, best first), read through the same
    /// sight ([`seen_by`]) as the first query, so a note `reader` cannot see is never a candidate.
    fn recall_linked(
        &self,
        prompt: &str,
        reader: &Reader,
        seeds: &[MemoryItem],
    ) -> Result<Vec<MemoryItem>> {
        let texts: Vec<(i64, &str)> = seeds.iter().map(|m| (m.id, m.body.as_str())).collect();
        let mut rows: Vec<MemoryItem> = vec![];
        let common = |w: &[&String]| crate::recall::common_words(&self.conn, "memory_fts", w);
        let linked = crate::recall::bridge_follow(prompt, &texts, common, |terms| {
            let mut s = self.conn.prepare_cached(&format!("SELECT {MEMORY_COLS} FROM memory_fts JOIN memory m ON m.id=memory_fts.rowid WHERE memory_fts MATCH ?1 AND {} ORDER BY bm25(memory_fts,5.0,1.0,2.0), m.id LIMIT ?2", seen_by(3, 4)))?;
            // The seeds may be among the rows; they are dropped, so ask for that many more.
            let n = crate::recall::CANDIDATES_MAX + crate::recall::BRIDGE_SEEDS as i64;
            rows = s
                .query_map(params![terms, n, reader.project, reader.chat], memory_row)?
                .collect::<Result<_>>()?;
            Ok::<_, rusqlite::Error>(rows.iter().map(|m| (m.id, m.body.clone())).collect())
        })?;
        Ok(linked
            .into_iter()
            .filter_map(|(id, _)| rows.iter().find(|m| m.id == id).cloned())
            .collect())
    }
    /// Remember what a turn of `thread_id` was given: (memory id, why, packed) in the order they were ranked.
    /// The ids are the flat `memory` table's; a turn that read the layered store calls [`Store::record_mem_recall`]
    /// (the two tables' ids collide while both live, so `recalls.of` names the store).
    pub fn record_recall(&self, thread_id: i64, rows: &[(i64, &str, bool)]) -> Result<()> {
        self.record_recall_engine(thread_id, rows, "memory")
    }
    /// [`Store::record_recall`] for a turn that read `mem_entries` (the one engine, ticket 1556).
    pub fn record_mem_recall(&self, thread_id: i64, rows: &[(i64, &str, bool)]) -> Result<()> {
        self.record_recall_engine(thread_id, rows, "mem")
    }
    fn record_recall_engine(
        &self,
        thread_id: i64,
        rows: &[(i64, &str, bool)],
        of: &str,
    ) -> Result<()> {
        let t = now();
        if of == "mem" {
            let given: Vec<i64> = rows.iter().filter(|r| r.2).map(|r| r.0).collect();
            // Best effort, as the record itself is: a dream only forgets later for a missed count.
            let _ = self.mem_mark_used(&given, t);
        }
        // A turn given no notes is a turn too (T51): its marker row (memory id 0, which no note has) makes it the newest,
        // so [`Store::last_recall`] reads it as empty instead of an earlier turn's notes.
        if rows.is_empty() {
            self.conn.execute(
                "INSERT OR REPLACE INTO recalls(thread_id,turn_at,memory_id,why,packed,rank) VALUES(?1,?2,0,'',0,0)",
                params![thread_id, t],
            )?;
        }
        for (rank, (id, why, packed)) in rows.iter().enumerate() {
            self.conn.execute(
                "INSERT OR REPLACE INTO recalls(thread_id,turn_at,memory_id,why,packed,rank,of) VALUES(?1,?2,?3,?4,?5,?6,?7)",
                params![thread_id, t, id, why, *packed as i64, rank as i64, of],
            )?;
        }
        // Keep the last 20 turns per thread.
        self.conn.execute(
            "DELETE FROM recalls WHERE thread_id=?1 AND turn_at NOT IN (SELECT DISTINCT turn_at FROM recalls WHERE thread_id=?1 ORDER BY turn_at DESC LIMIT 20)",
            params![thread_id],
        )?;
        Ok(())
    }
    /// The notes the newest turn of `thread_id` was given, each with where it came from ([`NoteSource`]). Notes
    /// forgotten since are gone from the list. `recalls.of` picks the table its ids resolve in (ticket 1556).
    pub fn last_recall(&self, thread_id: i64) -> Result<Vec<Recalled>> {
        let turn = "(SELECT MAX(turn_at) FROM recalls WHERE thread_id=?1)";
        let mut s = self.conn.prepare_cached(&format!("SELECT {MEMORY_COLS},r.why,r.packed,r.rank FROM recalls r JOIN memory m ON m.id=r.memory_id WHERE r.thread_id=?1 AND r.of='memory' AND r.turn_at={turn}"))?;
        let mut rows: Vec<(i64, Recalled)> = s
            .query_map(params![thread_id], |r| {
                Ok((
                    r.get(14)?,
                    Recalled {
                        item: memory_row(r)?,
                        source: NoteSource::default(),
                        why: r.get(12)?,
                        packed: r.get::<_, i64>(13)? != 0,
                    },
                ))
            })?
            .collect::<Result<_>>()?;
        let mut s = self.conn.prepare_cached(&format!(
            "SELECT {},r.why,r.packed,r.rank FROM recalls r JOIN mem_entries e ON e.id=r.memory_id WHERE r.thread_id=?1 AND r.of='mem' AND r.turn_at={turn}",
            crate::memlayers::COLS.replace(", ", ",e.").replacen("id,", "e.id,", 1)
        ))?;
        rows.extend(
            s.query_map(params![thread_id], |r| {
                Ok((
                    r.get::<_, i64>(25)?,
                    Recalled {
                        item: crate::recall::mem_item(&crate::memlayers::row(r)?),
                        source: NoteSource::default(),
                        why: r.get(23)?,
                        packed: r.get::<_, i64>(24)? != 0,
                    },
                ))
            })?
            .collect::<Result<Vec<_>>>()?,
        );
        crate::sort::by_key(&mut rows, |(rank, _)| *rank);
        let mut rows: Vec<Recalled> = rows.into_iter().map(|(_, r)| r).collect();
        if rows.iter().any(|r| r.item.project.is_some()) {
            let source = self.note_source()?;
            for r in &mut rows {
                r.source = source(&r.item);
            }
        }
        Ok(rows)
    }
    /// Names a note's source ([`NoteSource`]): its project's name in the project list (else its folder's name) and the
    /// workspace that linked its project first. Folders compare by [`project_key`].
    fn note_source(&self) -> Result<impl Fn(&MemoryItem) -> NoteSource> {
        let projects = self.projects()?;
        let links: Vec<(String, String, String)> = self
            .conn
            .prepare_cached("SELECT l.project,w.id,w.name FROM workspace_projects l JOIN workspaces w ON w.id=l.workspace ORDER BY l.linked_at, w.id")?
            .query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?
            .collect::<Result<_>>()?;
        Ok(move |m: &MemoryItem| {
            let Some(folder) = m.project.as_deref() else {
                return NoteSource::default();
            };
            // A flat note's `project` is the folder as typed, a layered entry's the folder its scope key
            // names: `project_scope` puts both on the one key a link and a project row are stored under.
            let key = crate::matememory::project_scope(Some(folder));
            let bare = key.as_deref().and_then(crate::matememory::scope_folder);
            let project_name = projects
                .iter()
                .find(|p| {
                    crate::matememory::project_scope(Some(&p.path)) == key
                        || bare.is_some_and(|b| b.eq_ignore_ascii_case(&p.id))
                })
                .map(|p| p.name.clone())
                .or_else(|| {
                    folder
                        .trim_end_matches(['/', '\\'])
                        .rsplit(['/', '\\'])
                        .next()
                        .filter(|n| !n.is_empty())
                        .map(str::to_string)
                })
                .unwrap_or_else(|| folder.to_string());
            let ws = links
                .iter()
                .find(|(p, _, _)| crate::matememory::project_scope(Some(p)) == key);
            NoteSource {
                project_name: Some(project_name),
                workspace_id: ws.map(|(_, id, _)| id.clone()),
                workspace_name: ws.map(|(_, _, name)| name.clone()),
            }
        })
    }
    /// Forget the note a scope and key name with no project: the global note, or, when there is none, the only note
    /// with that key (as before keys were per project). `false` when no note has that scope and key, or when two
    /// projects hold it and none is global ([`Store::forget_in`] names the project).
    pub fn forget(&self, scope: &str, key: &str) -> Result<bool> {
        self.forget_where(&format!("id={SCOPE_KEY_NOTE}"), params![scope, key])
    }
    /// Forget `project`'s note with that scope and key (`None` or empty: the global note). `false` when there is none.
    pub fn forget_in(&self, scope: &str, key: &str, project: Option<&str>) -> Result<bool> {
        self.forget_where(
            "scope=?1 AND key=?2 AND project=?3",
            params![scope, key, project.unwrap_or("")],
        )
    }
    /// Forget the note with this id: exactly that one, whoever else keeps its scope and key (the Memory tab and the
    /// Rules page name notes by id; ticket 6.2). Its whole row stays in `memory_history` ([`Store::forget_where`]) for
    /// [`Store::restore_note`]. `false` when there is no such note.
    pub fn forget_note(&self, id: i64) -> Result<bool> {
        self.forget_where("id=?1", params![id])
    }
    /// Every forget: the notes `cond` (SQL over `memory`, with `p`) names are copied whole into `memory_history`, then
    /// deleted, in one transaction, so none is gone without the row [`Store::restore_note`] needs. `true` when any was.
    fn forget_where(&self, cond: &str, p: &[&dyn rusqlite::ToSql]) -> Result<bool> {
        let tx = self.conn.unchecked_transaction()?;
        tx.execute(
            &format!(
                "INSERT INTO memory_history(memory_id,op,at,{HISTORY_COLS}) SELECT id,'forget',{},{HISTORY_COLS} FROM memory WHERE {cond}",
                now()
            ),
            p,
        )?;
        let gone = tx.execute(&format!("DELETE FROM memory WHERE {cond}"), p)?;
        tx.commit()?;
        Ok(gone > 0)
    }
    /// Pin or unpin the note with this id, exactly that one. `false` when there is no such note.
    pub fn pin_note(&self, id: i64, pinned: bool) -> Result<bool> {
        Ok(self.conn.execute(
            "UPDATE memory SET pinned=?2 WHERE id=?1",
            params![id, pinned as i64],
        )? > 0)
    }
    /// Undo the newest forget of note `id` (ticket 6.1): the row its forget kept goes back as it was, with its id, kind,
    /// author, time, pin, project, chat, thread and whether it is global, so it is given to the same turns and found by
    /// the same words. `None` when nothing of that note is left to restore (never forgotten, or already restored), or
    /// when a note with its scope, project and key was written since: the newer note stays. A forgotten note whose id
    /// was taken by a new note since comes back under a new id.
    pub fn restore_note(&self, id: i64) -> Result<Option<MemoryItem>> {
        let tx = self.conn.unchecked_transaction()?;
        let Some(hist) = tx
            .query_row(
                "SELECT hist_id FROM memory_history WHERE memory_id=?1 AND op='forget' AND restored_at IS NULL ORDER BY hist_id DESC LIMIT 1",
                params![id],
                |r| r.get::<_, i64>(0),
            )
            .optional()?
        else {
            return Ok(None);
        };
        let put = tx.execute(
            &format!("INSERT INTO memory(id,{HISTORY_COLS})
             SELECT CASE WHEN EXISTS(SELECT 1 FROM memory WHERE id=h.memory_id) THEN NULL ELSE h.memory_id END,{HISTORY_COLS}
             FROM memory_history h WHERE h.hist_id=?1
             ON CONFLICT(scope,project,key) DO NOTHING"),
            params![hist],
        )?;
        if put == 0 {
            return Ok(None);
        }
        let back = tx.last_insert_rowid();
        tx.execute(
            "UPDATE memory_history SET restored_at=?2 WHERE hist_id=?1",
            params![hist, now()],
        )?;
        tx.commit()?;
        self.conn
            .query_row(
                &format!("SELECT {MEMORY_COLS} FROM memory m WHERE m.id=?1"),
                params![back],
                memory_row,
            )
            .optional()
    }
    /// Recall memory across all scopes. See [`Store::recall_in`].
    pub fn recall(&self, query: &str, limit: i64) -> Result<Vec<MemoryItem>> {
        self.recall_in(query, None, limit)
    }
    /// Recall memory, optionally restricted to one `scope`, every note there is (the memory list: every project's, every
    /// chat's, the global notes and those from before workspaces). See [`Store::recall_in_project`].
    pub fn recall_in(
        &self,
        query: &str,
        scope: Option<&str>,
        limit: i64,
    ) -> Result<Vec<MemoryItem>> {
        self.recall_read(query, scope, None, limit)
    }
    /// Recall memory as a reader working in `project` may see it, by the rule a turn's automatic recall uses
    /// ([`Store::recall_for_turn_in`]): the global notes and that project's own, never another project's. `None` or an
    /// empty project is a reader in no project, who sees the global notes only (as a turn in no project does; changed
    /// contract, slice 15: it saw every note). Optionally only one `scope`. An empty query returns the newest entries.
    /// Otherwise any content word of the query may match key and body as a prefix (stop words dropped, the index stems:
    /// [`crate::recall::fts_terms`], the engine a turn uses) and results are ranked best first by bm25, with the key
    /// weighted above the body, so a note that matches more of the words comes first. Changed contract (ticket 59): the
    /// words used to be all required. If that finds nothing, the old all-words-as-prefixes match is tried, and then a
    /// substring match, newest first. The limit counts only what the reader sees.
    pub fn recall_in_project(
        &self,
        query: &str,
        scope: Option<&str>,
        project: Option<&str>,
        limit: i64,
    ) -> Result<Vec<MemoryItem>> {
        self.recall_as(
            query,
            scope,
            &MemoryTags {
                project: project.map(str::to_string),
                ..Default::default()
            },
            limit,
        )
    }
    /// [`Store::recall_in_project`] for a reader in a project and a chat ([`Store::memory_tags_for_thread`]), by the rule
    /// a turn's automatic recall uses ([`seen_by`]): the global notes, the reader's project's and its chat's (ticket 6.4:
    /// an agent's memory read is given its own chat's notes, as its turns are). The thread tag is not read. The limit
    /// clamps to 1..=50: an agent's memory read is one bounded page (the memory list, [`Store::recall_in`], is not).
    pub fn recall_as(
        &self,
        query: &str,
        scope: Option<&str>,
        reader: &MemoryTags,
        limit: i64,
    ) -> Result<Vec<MemoryItem>> {
        self.recall_read(query, scope, Some(&Reader::of(reader)), limit.clamp(1, 50))
    }
    /// [`Store::recall_in_project`] for `reader` ([`seen_by`]), or every note when `None` (the memory list).
    fn recall_read(
        &self,
        query: &str,
        scope: Option<&str>,
        reader: Option<&Reader>,
        limit: i64,
    ) -> Result<Vec<MemoryItem>> {
        const COLS: &str = MEMORY_COLS;
        let scope = scope.filter(|s| !s.is_empty());
        let (r, project, chat) = (
            reader.map(|_| 1),
            reader.and_then(|r| r.project.clone()),
            reader.and_then(|r| r.chat),
        );
        let map = memory_row;
        let q = query.trim();
        if q.is_empty() {
            let mut s = self.conn.prepare_cached(&format!("SELECT {COLS} FROM memory m WHERE (?1 IS NULL OR m.scope=?1) AND {} ORDER BY m.updated_at DESC, m.id DESC LIMIT ?2", seen_or_all(3, 4, 5)))?;
            let rows = s
                .query_map(params![scope, limit, r, project, chat], map)?
                .collect();
            return rows;
        }
        // The turn's engine first (ticket 59): any content word may match ([`crate::recall::fts_terms`]: stop words
        // dropped, the index stems), and bm25 puts a note that matches more of them, and rarer ones, first. An agent
        // that types several synonyms ("ship website live") finds the note one of them names. No floor: an agent that
        // asked wants the weaker matches after the strong ones.
        for m in [crate::recall::fts_terms(q), fts_match(q)]
            .into_iter()
            .flatten()
        {
            let mut s = self.conn.prepare_cached(&format!("SELECT {COLS} FROM memory_fts JOIN memory m ON m.id=memory_fts.rowid WHERE memory_fts MATCH ?1 AND (?2 IS NULL OR m.scope=?2) AND {} ORDER BY bm25(memory_fts,5.0,1.0,2.0), m.updated_at DESC LIMIT ?3", seen_or_all(4, 5, 6)))?;
            let hits: Vec<MemoryItem> = s
                .query_map(params![m, scope, limit, r, project, chat], map)?
                .collect::<Result<_>>()?;
            if !hits.is_empty() {
                return Ok(hits);
            }
        }
        let like = format!("%{}%", q.replace('%', ""));
        let mut s = self.conn.prepare_cached(&format!("SELECT {COLS} FROM memory m WHERE (m.key LIKE ?1 OR m.body LIKE ?1) AND (?2 IS NULL OR m.scope=?2) AND {} ORDER BY m.updated_at DESC LIMIT ?3", seen_or_all(4, 5, 6)))?;
        let rows = s
            .query_map(params![like, scope, limit, r, project, chat], map)?
            .collect();
        rows
    }
    pub fn add_usage(
        &self,
        agent: &str,
        day: &str,
        runs: i64,
        inp: u64,
        out: u64,
        cache: u64,
    ) -> Result<()> {
        self.add_usage_with_cache_write(agent, day, runs, inp, out, cache, 0)
    }
    /// [`Store::add_usage`] with the tokens written to the prompt cache (Claude `cache_creation_input_tokens`, polish
    /// 1.10): on a first turn they are nearly the whole prompt, and they were dropped.
    #[allow(clippy::too_many_arguments)]
    pub fn add_usage_with_cache_write(
        &self,
        agent: &str,
        day: &str,
        runs: i64,
        inp: u64,
        out: u64,
        cache_read: u64,
        cache_write: u64,
    ) -> Result<()> {
        self.conn.execute("INSERT INTO usage(agent,day,runs,input_tokens,output_tokens,cache_read_tokens,cache_creation_tokens) VALUES(?1,?2,?3,?4,?5,?6,?7)
            ON CONFLICT(agent,day) DO UPDATE SET runs=runs+excluded.runs, input_tokens=input_tokens+excluded.input_tokens,
            output_tokens=output_tokens+excluded.output_tokens, cache_read_tokens=cache_read_tokens+excluded.cache_read_tokens,
            cache_creation_tokens=cache_creation_tokens+excluded.cache_creation_tokens",
            params![agent, day, runs, inp as i64, out as i64, cache_read as i64, cache_write as i64]).map(|_| ())
    }
    /// Add one usage report to the thread's spend. A report without a cost leaves the cost as it was (still `None` if no
    /// report ever carried one).
    pub fn add_thread_spend(
        &self,
        thread_id: i64,
        input_tokens: u64,
        output_tokens: u64,
        cost_micro_usd: Option<u64>,
    ) -> Result<()> {
        self.conn
            .execute(
                "INSERT INTO thread_spend(thread_id,input_tokens,output_tokens,cost_micro_usd,updated_at) VALUES(?1,?2,?3,?4,?5)
                 ON CONFLICT(thread_id) DO UPDATE SET input_tokens=input_tokens+excluded.input_tokens,
                 output_tokens=output_tokens+excluded.output_tokens,
                 cost_micro_usd=CASE WHEN excluded.cost_micro_usd IS NULL THEN cost_micro_usd
                                     ELSE COALESCE(cost_micro_usd,0)+excluded.cost_micro_usd END,
                 updated_at=excluded.updated_at",
                params![
                    thread_id,
                    input_tokens as i64,
                    output_tokens as i64,
                    cost_micro_usd.map(|c| c as i64),
                    now()
                ],
            )
            .map(|_| ())
    }
    /// Keep the composer's unsent `body` for `route` (1242); blank text removes it. True when the route's draft came
    /// or went (the sidebar's pencil changes), false when only its text did.
    pub fn draft_set(&self, route: &str, body: &str) -> Result<bool> {
        let had = self.draft(route)?.is_some();
        if body.trim().is_empty() {
            self.conn
                .execute("DELETE FROM drafts WHERE route=?1", params![route])?;
            return Ok(had);
        }
        self.conn.execute(
            "INSERT INTO drafts(route,body,updated_at) VALUES(?1,?2,?3)
             ON CONFLICT(route) DO UPDATE SET body=excluded.body, updated_at=excluded.updated_at",
            params![route, body, now()],
        )?;
        Ok(!had)
    }
    /// The unsent text kept for `route`, if any.
    pub fn draft(&self, route: &str) -> Result<Option<String>> {
        self.conn
            .query_row(
                "SELECT body FROM drafts WHERE route=?1",
                params![route],
                |r| r.get(0),
            )
            .optional()
    }
    /// Every route with a kept draft.
    pub fn draft_routes(&self) -> Result<Vec<String>> {
        let mut st = self
            .conn
            .prepare_cached("SELECT route FROM drafts ORDER BY route")?;
        let rows = st.query_map([], |r| r.get(0))?;
        rows.collect()
    }
    /// The thread's recorded spend, or `None` when no run of it reported usage.
    pub fn thread_spend(&self, thread_id: i64) -> Result<Option<ThreadSpend>> {
        self.conn
            .query_row(
                "SELECT input_tokens,output_tokens,cost_micro_usd FROM thread_spend WHERE thread_id=?1",
                params![thread_id],
                |r| {
                    Ok(ThreadSpend {
                        input_tokens: r.get(0)?,
                        output_tokens: r.get(1)?,
                        cost_micro_usd: r.get(2)?,
                    })
                },
            )
            .optional()
    }
    pub fn usage(&self, agent: &str) -> Result<Usage> {
        self.conn.query_row("SELECT COALESCE(SUM(runs),0),COALESCE(SUM(input_tokens),0),COALESCE(SUM(output_tokens),0),COALESCE(SUM(cache_read_tokens),0),COALESCE(SUM(cache_creation_tokens),0) FROM usage WHERE agent=?1",
            params![agent], |r| Ok(Usage { agent: agent.into(), runs: r.get(0)?, input_tokens: r.get(1)?, output_tokens: r.get(2)?, cache_read_tokens: r.get(3)?, cache_creation_tokens: r.get(4)? }))
    }
    /// When thread `id` was made (ms), or None when there is no such thread.
    pub fn thread_created_at(&self, id: i64) -> Result<Option<i64>> {
        self.conn
            .query_row("SELECT created_at FROM threads WHERE id=?1", [id], |r| {
                r.get(0)
            })
            .optional()
    }

    pub(crate) fn review_record(&self, id: i64) -> Result<Option<String>> {
        self.conn
            .query_row(
                "SELECT findings FROM code_reviews WHERE thread_id=?1",
                [id],
                |row| row.get(0),
            )
            .optional()
    }

    pub(crate) fn review_save(&self, id: i64, data: &str) -> Result<()> {
        self.conn.execute(
            "INSERT INTO code_reviews(thread_id,findings) VALUES(?1,?2)
            ON CONFLICT(thread_id) DO UPDATE SET findings=excluded.findings",
            params![id, data],
        )?;
        Ok(())
    }

    /// Only update the status, preserving the previous findings even if publishing new ones failed.
    pub(crate) fn fail_running_reviews(&self, thread: Option<i64>, reason: &str) -> Result<()> {
        self.conn.execute(
            "UPDATE code_reviews SET findings=json_set(findings,'$.state','failed','$.error',?2)
             WHERE (?1 IS NULL OR thread_id=?1) AND json_valid(findings) AND json_extract(findings,'$.state')='running'",
            params![thread,reason],
        )?;
        Ok(())
    }

    pub fn thread(&self, id: i64) -> Result<Option<Thread>> {
        self.conn
            .query_row(
                &format!("SELECT {THREAD_COLS} FROM threads WHERE id=?1"),
                params![id],
                thread_row,
            )
            .optional()
    }
    /// Whether any non-DM thread other than `own` exists (O(1) probe, no full scan).
    pub fn has_other_non_dm_thread(&self, own: Option<i64>) -> Result<bool> {
        let sql = "SELECT 1 FROM threads t WHERE (?1 IS NULL OR t.id!=?1) \
                   AND NOT EXISTS (SELECT 1 FROM app_kv k WHERE k.key='dm.thread.'||t.id) LIMIT 1";
        self.conn.prepare_cached(sql)?.exists(params![own])
    }

    /// Keep shared doc `uid`'s merged state (opaque CRDT bytes the app owns) and its plain text, which the library lists
    /// and searches without opening the CRDT.
    pub fn doc_put(&self, d: &SharedDoc) -> Result<()> {
        self.conn.execute(
            "INSERT INTO shared_docs(uid,chat,title,kind,state,text,updated_at) VALUES(?1,?2,?3,?4,?5,?6,?7)
             ON CONFLICT(uid) DO UPDATE SET title=excluded.title, state=excluded.state, text=excluded.text,
             updated_at=excluded.updated_at",
            params![d.uid, d.chat, d.title, d.kind, d.state, d.text, d.updated_at],
        )?;
        Ok(())
    }

    pub fn doc(&self, uid: &str) -> Result<Option<SharedDoc>> {
        self.conn
            .query_row(
                "SELECT uid,chat,title,kind,state,text,updated_at FROM shared_docs WHERE uid=?1",
                [uid],
                shared_doc_row,
            )
            .optional()
    }

    /// Mark doc `uid` as holding edits its chat has not taken yet (`true`), or as sent (`false`).
    pub fn doc_unsent(&self, uid: &str, unsent: bool) -> Result<()> {
        let sql = if unsent {
            "INSERT OR IGNORE INTO shared_docs_unsent(uid) VALUES(?1)"
        } else {
            "DELETE FROM shared_docs_unsent WHERE uid=?1"
        };
        self.conn.execute(sql, [uid])?;
        Ok(())
    }

    /// Docs with edits their chat has not taken yet.
    pub fn docs_unsent(&self) -> Result<Vec<SharedDoc>> {
        let mut s = self.conn.prepare_cached(
            "SELECT d.uid,d.chat,d.title,d.kind,d.state,d.text,d.updated_at FROM shared_docs d
             JOIN shared_docs_unsent u ON u.uid=d.uid ORDER BY d.updated_at",
        )?;
        let r = s.query_map([], shared_doc_row)?;
        r.collect()
    }

    /// The shared docs of `chat` (every chat's when `None`) whose title or text holds `query`, newest first.
    pub fn docs(&self, chat: Option<&str>, query: &str) -> Result<Vec<SharedDoc>> {
        let mut s = self.conn.prepare_cached(
            "SELECT uid,chat,title,kind,state,text,updated_at FROM shared_docs
             WHERE (?1 IS NULL OR chat=?1) AND (instr(lower(title),lower(?2))>0 OR instr(lower(text),lower(?2))>0)
             ORDER BY updated_at DESC, uid",
        )?;
        let r = s.query_map(params![chat, query], shared_doc_row)?;
        r.collect()
    }

    /// Personal pages share one agentless project, without a channel or a run. Use a savepoint
    /// so a rejected first page never leaves a thread and a stale edit never replaces newer text.
    pub fn save_library_page(
        &self,
        edit: Option<(i64, String, i64)>,
        title: &str,
        text: &str,
    ) -> std::result::Result<(i64, String), String> {
        let title = title.trim();
        if title.is_empty() || text.trim().is_empty() {
            return Err("Add a title and some text before saving.".into());
        }
        if title.chars().count() > 120 {
            return Err("Keep the page title to 120 characters.".into());
        }
        let key = edit
            .as_ref()
            .map(|(_, k, _)| k.clone())
            .unwrap_or_else(|| format!("nova-page-{}", crate::ids::new_id()));
        let page = crate::artifacts::page_from_show(&serde_json::json!({
            "key": key, "title": title,
            "blocks": [{"kind":"text","data":{"text":text}}]
        }))?;
        let err = |e: rusqlite::Error| e.to_string();
        let tx = Savepoint::new(&self.conn, "library_page").map_err(err)?;
        let home = self
            .conn
            .query_row(
                "SELECT t.id FROM threads t WHERE t.kind='project' AND t.agent=''
                 AND t.title='My pages' AND NOT EXISTS (SELECT 1 FROM chats WHERE id='n'||t.id)
                 AND EXISTS (SELECT 1 FROM artifacts a WHERE a.thread_id=t.id
                             AND a.kind='page' AND a.key GLOB 'nova-page-*') LIMIT 1",
                [],
                |r| r.get::<_, i64>(0),
            )
            .optional()
            .map_err(err)?;
        let thread = match (home, edit) {
            (Some(id), Some((thread, _, version)))
                if id == thread && key.starts_with("nova-page-") =>
            {
                let current = self
                    .conn
                    .query_row(
                        "SELECT version,kind FROM artifacts WHERE thread_id=?1 AND key=?2
                         ORDER BY version DESC LIMIT 1",
                        params![thread, key],
                        |r| Ok((r.get::<_, i64>(0)?, r.get::<_, String>(1)?)),
                    )
                    .optional()
                    .map_err(err)?;
                if current != Some((version, "page".into())) {
                    return Err("This page changed. Copy your edits and reopen it.".into());
                }
                id
            }
            (_, Some(_)) => return Err("This page is no longer available.".into()),
            (Some(id), None) => id,
            (None, None) => self
                .create_thread_as("My pages", "", None, "project", None)
                .map_err(err)?,
        };
        self.add_artifact(
            thread,
            &page.key,
            &page.title,
            "",
            &page.kind,
            &page.language,
            &page.content,
        )
        .map_err(err)?;
        tx.release().map_err(err)?;
        Ok((thread, key))
    }

    /// Save a new version of an artifact; returns the stored row with its diff against the previous version. The same
    /// content as the newest version is that version, not a new one (the harness `artifact` tool stores a page and then
    /// the chat's copy of the same event arrives; the UI drops a repeat the same way).
    #[allow(clippy::too_many_arguments)]
    pub fn add_artifact(
        &self,
        thread_id: i64,
        key: &str,
        title: &str,
        path: &str,
        kind: &str,
        language: &str,
        content: &str,
    ) -> Result<Artifact> {
        add_artifact_in(
            &self.conn, thread_id, key, title, path, kind, language, content, false,
        )
    }

    /// Save an artifact version and associate the stored version with this run in one transaction.
    /// If content deduplicates to an existing version, that version is associated too.
    #[allow(clippy::too_many_arguments)]
    pub fn add_run_artifact(
        &self,
        run_id: &str,
        thread_id: i64,
        key: &str,
        title: &str,
        path: &str,
        kind: &str,
        language: &str,
        content: &str,
    ) -> Result<Artifact> {
        let tx = rusqlite::Transaction::new_unchecked(
            &self.conn,
            rusqlite::TransactionBehavior::Immediate,
        )?;
        let artifact = add_artifact_in(
            &tx, thread_id, key, title, path, kind, language, content, true,
        )?;
        tx.execute(
            "INSERT OR IGNORE INTO run_artifacts(run_id,thread_id,artifact_id) VALUES(?1,?2,?3)",
            params![run_id, thread_id, artifact.id],
        )?;
        tx.commit()?;
        Ok(artifact)
    }

    /// Persist an event and associate its stored message or artifact with the actual run atomically.
    /// Events which do not create a message or artifact retain their ordinary side effects and return `None`.
    pub fn record_run_event_id(
        &self,
        run_id: &str,
        thread_id: i64,
        agent: &str,
        day: &str,
        ev: &AgentEvent,
    ) -> Result<Option<i64>> {
        self.flush_text(thread_id)?;
        self.runlog_sink_event(thread_id, agent, Some(run_id), ev);
        self.note_place(thread_id, Some(run_id), ev);
        if ends_reply(ev) {
            self.fold_reply(thread_id);
        }
        match ev {
            AgentEvent::Session { session_id, .. } => {
                self.remember_session(agent, session_id).map(|_| None)
            }
            AgentEvent::Artifact {
                key,
                title,
                path,
                kind,
                language,
                content,
                ..
            } => {
                let key = if key.is_empty() {
                    if path.is_empty() {
                        title
                    } else {
                        path
                    }
                } else {
                    key
                };
                self.add_run_artifact(
                    run_id, thread_id, key, title, path, kind, language, content,
                )?;
                Ok(None)
            }
            AgentEvent::Text { .. }
            | AgentEvent::Thinking { .. }
            | AgentEvent::Step { .. }
            | AgentEvent::Plan { .. }
            | AgentEvent::Approval { .. }
            | AgentEvent::ApprovalResolved { .. }
            | AgentEvent::Error { .. }
            | AgentEvent::Compaction { .. }
            | AgentEvent::CompactionReading { .. }
            | AgentEvent::Widget { .. }
            | AgentEvent::Failover { .. }
            | AgentEvent::ProviderSwitch { .. }
            | AgentEvent::Paused { .. }
            | AgentEvent::Done { .. }
            | AgentEvent::Exit { .. } => {
                let kind = serde_json::to_value(ev)
                    .ok()
                    .and_then(|v| v.get("type").and_then(|t| t.as_str()).map(String::from))
                    .unwrap_or_default();
                let body = crate::json_to_string(ev).unwrap_or_default();
                let tx = self.conn.unchecked_transaction()?;
                let at = now();
                tx.execute(
                    "INSERT INTO messages(thread_id,role,kind,body,created_at) VALUES(?1,'agent',?2,?3,?4)",
                    params![thread_id, kind, body, at],
                )?;
                let msg_id = tx.last_insert_rowid();
                tx.execute(
                    "UPDATE threads SET updated_at=?2 WHERE id=?1",
                    params![thread_id, at],
                )?;
                tx.execute(
                    "INSERT OR IGNORE INTO run_messages(run_id,thread_id,msg_id) VALUES(?1,?2,?3)",
                    params![run_id, thread_id, msg_id],
                )?;
                if let AgentEvent::Exit {
                    code, termination, ..
                } = ev
                {
                    let errored: bool = tx.query_row(
                        "SELECT EXISTS(SELECT 1 FROM run_messages rm JOIN messages m ON m.id=rm.msg_id AND m.thread_id=rm.thread_id WHERE rm.run_id=?1 AND rm.thread_id=?2 AND m.kind='error')",
                        params![run_id, thread_id], |r| r.get(0))?;
                    tx.execute("INSERT INTO usage(agent,day,runs,input_tokens,output_tokens,cache_read_tokens) VALUES(?1,?2,1,0,0,0) ON CONFLICT(agent,day) DO UPDATE SET runs=runs+1", params![agent, day])?;
                    set_thread_status_tx(
                        &tx,
                        thread_id,
                        exit_status(*code, *termination, errored),
                        at,
                    )?;
                }
                if let AgentEvent::ProviderSwitch { to, .. } = ev {
                    tx.execute(
                        "UPDATE run_checkpoints SET agent=?3,model='',effort=NULL WHERE thread_id=?1 AND run=?2",
                        params![thread_id, run_id, to],
                    )?;
                }
                if matches!(ev, AgentEvent::Paused { .. }) {
                    checkpoint_progress(&tx, thread_id)?;
                }
                // Offer the folded reply with its ending event, even if the link stays idle.
                if ends_reply(ev) {
                    crate::memlayers::oplog::msg_pending(&tx)?;
                }
                tx.commit()?;
                self.message_written(thread_id, ends_reply(ev));
                self.turn_ended(thread_id, ev);
                Ok(Some(msg_id))
            }
            // An agent's note belongs where it was streamed: its thread's project, or its chat when the thread has no folder
            // (slice 15). It is never the person's global note, even for a thread the store does not know. Best effort:
            // a seat that may not keep the scope it named loses the note, never the event.
            AgentEvent::Memory { scope, key, body } => {
                if let Err(x) = self.mem_remember_scoped(thread_id, scope, key, body, None, run_id)
                {
                    eprintln!("[store] memory event from {agent} not kept: {x}");
                }
                Ok(None)
            }
            AgentEvent::Context { .. } => self.keep_context(thread_id, ev).map(|_| None),
            AgentEvent::Usage {
                input_tokens,
                output_tokens,
                cache_read_tokens,
                cache_creation_tokens,
                cost_micro_usd,
                ..
            } => {
                let tokens = UsageTokens {
                    prompt: input_tokens + cache_read_tokens + cache_creation_tokens,
                    cache_read: *cache_read_tokens,
                    output: *output_tokens,
                };
                self.note_usage_event(Some(run_id), thread_id, *cost_micro_usd, tokens)?;
                self.keep_context(thread_id, ev)?;
                self.add_usage_with_cache_write(
                    agent,
                    day,
                    0,
                    *input_tokens,
                    *output_tokens,
                    *cache_read_tokens,
                    *cache_creation_tokens,
                )
                .map(|_| None)
            }
            // Like the existing event writer, never make unknown provider stdout into proof-visible evidence.
            _ => Ok(None),
        }
    }

    /// One usage event of a run (`usage_events`: what the metrics reads window on, per docs/BENCH.md
    /// "Product metrics for teams"). `run_id` is NULL for usage recorded outside a run (imports);
    /// it windows by thread but joins no run. `cost_micro_usd` stays NULL when the provider does
    /// not say, never $0.
    /// How full thread `thread_id`'s context was at its last usage that said so: (tokens, window). `None` until one did.
    pub fn thread_context(&self, thread_id: i64) -> Option<(u64, u64)> {
        let v = self.kv(&context_key(thread_id)).ok().flatten()?;
        let (used, window) = v.split_once('/')?;
        Some((used.parse().ok()?, window.parse().ok()?))
    }

    /// Forget the thread's context meter ([`Self::thread_context`]): a new session reports its own.
    pub fn forget_context(&self, thread_id: i64) -> Result<()> {
        self.set_kv(&context_key(thread_id), "")
    }

    /// Keeps a usage event's context on its thread ([`Self::thread_context`]); one that names no window keeps the last.
    fn keep_context(&self, thread_id: i64, ev: &AgentEvent) -> Result<()> {
        if let AgentEvent::Usage {
            context_tokens,
            context_window,
            ..
        }
        | AgentEvent::Context {
            context_tokens,
            context_window,
            ..
        } = ev
        {
            let window = if *context_window > 0 {
                *context_window
            } else {
                self.thread_context(thread_id).unwrap_or_default().1
            };
            if (*context_tokens > 0 || matches!(ev, AgentEvent::Context { .. })) && window > 0 {
                self.set_kv(
                    &context_key(thread_id),
                    &format!("{context_tokens}/{window}"),
                )?;
            }
        }
        Ok(())
    }

    fn note_usage_event(
        &self,
        run_id: Option<&str>,
        thread_id: i64,
        cost_micro_usd: Option<u64>,
        t: UsageTokens,
    ) -> Result<()> {
        let n = |v: u64| i64::try_from(v).unwrap_or(i64::MAX);
        self.conn.execute(
            "INSERT INTO usage_events(run_id,thread_id,ts,cost_micro_usd,prompt_tokens,cache_read_tokens,output_tokens)
             VALUES(?1,?2,?3,?4,?5,?6,?7)",
            params![
                run_id,
                thread_id,
                now(),
                cost_micro_usd.and_then(|c| i64::try_from(c).ok()),
                n(t.prompt),
                n(t.cache_read),
                n(t.output)
            ],
        )?;
        Ok(())
    }

    /// Associate an existing message, commonly the shared user input, with this run. Safe to repeat.
    pub fn associate_run_message(&self, run_id: &str, thread_id: i64, msg_id: i64) -> Result<()> {
        self.conn.execute(
            "INSERT OR IGNORE INTO run_messages(run_id,thread_id,msg_id) VALUES(?1,?2,?3)",
            params![run_id, thread_id, msg_id],
        )?;
        Ok(())
    }

    /// Associate an existing artifact version with this run. Safe to repeat.
    pub fn associate_run_artifact(
        &self,
        run_id: &str,
        thread_id: i64,
        artifact_id: i64,
    ) -> Result<()> {
        self.conn.execute(
            "INSERT OR IGNORE INTO run_artifacts(run_id,thread_id,artifact_id) VALUES(?1,?2,?3)",
            params![run_id, thread_id, artifact_id],
        )?;
        Ok(())
    }

    /// Read the run's associated messages, linked proof steps, and artifact versions from one SQLite snapshot.
    pub fn run_proof_snapshot(&self, run_id: &str, thread_id: i64) -> Result<RunProofSnapshot> {
        let tx = self.conn.unchecked_transaction()?;
        let messages = {
            let mut stmt = tx.prepare_cached("SELECT m.id,m.thread_id,m.role,m.kind,m.body,m.created_at FROM run_messages rm JOIN messages m ON m.id=rm.msg_id AND m.thread_id=rm.thread_id WHERE rm.run_id=?1 AND rm.thread_id=?2 ORDER BY m.id")?;
            let rows = stmt
                .query_map(params![run_id, thread_id], |r| {
                    Ok(Message {
                        id: r.get(0)?,
                        thread_id: r.get(1)?,
                        role: r.get(2)?,
                        kind: r.get(3)?,
                        body: r.get(4)?,
                        created_at: r.get(5)?,
                        run_id: Some(run_id.to_string()),
                    })
                })?
                .collect::<Result<Vec<_>>>()?;
            rows
        };
        let proofs = {
            let mut stmt = tx.prepare_cached("SELECT p.msg_id,p.doc,p.tool_id,p.agent,p.model,p.exit_code,p.output_sha256,p.duration_ms,p.output_bytes,p.output,p.stored_sha256,p.cut,p.at FROM proof_steps p JOIN run_messages rm ON rm.thread_id=p.thread_id AND rm.msg_id=p.msg_id WHERE rm.run_id=?1 AND rm.thread_id=?2 ORDER BY p.msg_id")?;
            let rows = stmt
                .query_map(params![run_id, thread_id], |r| {
                    Ok(RunProofStep {
                        msg_id: r.get(0)?,
                        doc: r.get(1)?,
                        tool_id: r.get(2)?,
                        agent: r.get(3)?,
                        model: r.get(4)?,
                        exit_code: r.get(5)?,
                        output_sha256: r.get(6)?,
                        duration_ms: r.get::<_, Option<i64>>(7)?.map(|v| v as u64),
                        output_bytes: r.get::<_, Option<i64>>(8)?.map(|v| v as u64),
                        output: r.get(9)?,
                        stored_sha256: r.get(10)?,
                        cut: r.get::<_, i64>(11)? != 0,
                        at: r.get(12)?,
                    })
                })?
                .collect::<Result<Vec<_>>>()?;
            rows
        };
        let artifacts = {
            let mut stmt = tx.prepare_cached("SELECT a.id,a.thread_id,a.key,a.version,a.title,a.path,a.kind,a.language,a.content,a.added,a.removed,a.size,a.sha256,a.truncated FROM artifacts a JOIN run_artifacts ra ON ra.artifact_id=a.id AND ra.thread_id=a.thread_id WHERE ra.run_id=?1 AND ra.thread_id=?2 ORDER BY a.id")?;
            let rows = stmt
                .query_map(params![run_id, thread_id], artifact_row)?
                .collect::<Result<Vec<_>>>()?;
            rows
        };
        tx.commit()?;
        Ok(RunProofSnapshot {
            run_id: run_id.into(),
            thread_id,
            messages,
            proofs,
            artifacts,
        })
    }

    /// The version to show in chat. A file write with the same key is not a publication.
    pub fn published_artifact(&self, thread: i64, key: &str) -> Result<Option<ArtifactMeta>> {
        self.conn.query_row(
            "SELECT id,thread_id,key,version,title,path,kind,language,added,removed,size,sha256,truncated
             FROM artifacts WHERE thread_id=?1 AND key=?2 AND path='' ORDER BY version DESC LIMIT 1",
            params![thread,key], artifact_meta_row,
        ).optional()
    }

    /// Look up a stored artifact row.
    pub fn artifact(&self, id: i64) -> Result<Option<Artifact>> {
        self.conn
            .query_row(
                &format!("{ARTIFACT_COLS} WHERE id=?1"),
                params![id],
                artifact_row,
            )
            .optional()
    }

    /// All artifact versions in a thread, oldest first.
    pub fn artifacts(&self, thread_id: i64) -> Result<Vec<Artifact>> {
        let mut s = self
            .conn
            .prepare_cached(&format!("{ARTIFACT_COLS} WHERE thread_id=?1 ORDER BY id"))?;
        let r = s.query_map(params![thread_id], artifact_row)?;
        r.collect()
    }

    /// Every thread's artifacts for the library, each at its newest version, newest first, at most `limit`: who made it
    /// (as [`Self::thread_outputs`] says), when, and the start of its text. A source file a turn wrote or edited (kind
    /// `code` with a path, not a picture) is a change, not something it showed, so it is left out here, before the
    /// newest version is picked (a write never hides what was published under its key) and before the limit; the
    /// thread's chips skip it the same way (`artifactsByTurn`, desktop/src/message.tsx).
    pub fn outputs(&self, limit: usize) -> Result<Vec<crate::artifacts::Output>> {
        const SQL: &str = concat!(
            "SELECT a.id,a.thread_id,t.title,a.key,a.title,a.kind,a.language,a.version,t.agent,a.created_at,substr(a.content,1,?2),",
            output_by!(),
            " FROM artifacts a JOIN threads t ON t.id=a.thread_id
              WHERE a.id IN (SELECT MAX(id) FROM artifacts
                WHERE kind<>'code' OR path='' OR path LIKE '%.svg' OR path LIKE '%.png' OR path LIKE '%.jpg'
                   OR path LIKE '%.jpeg' OR path LIKE '%.gif' OR path LIKE '%.webp' OR path LIKE '%.avif'
                GROUP BY thread_id, key)
              ORDER BY a.id DESC LIMIT ?1"
        );
        self.conn
            .prepare_cached(SQL)?
            .query_map(
                params![limit as i64, crate::artifacts::OUTPUT_PEEK as i64],
                |r| {
                    Ok(crate::artifacts::Output {
                        artifact_id: r.get(0)?,
                        thread_id: r.get(1)?,
                        thread_title: r.get(2)?,
                        key: r.get(3)?,
                        title: r.get(4)?,
                        kind: r.get(5)?,
                        language: r.get(6)?,
                        version: r.get(7)?,
                        by: r
                            .get::<_, Option<String>>(11)?
                            .or(r.get::<_, Option<String>>(12)?)
                            .unwrap_or(r.get(8)?),
                        at: r.get(9)?,
                        peek: r.get(10)?,
                    })
                },
            )?
            .collect()
    }

    /// What thread `thread_id` produced (each artifact's latest version) and what its project's other threads did, both
    /// newest first; the earlier ones capped at 50 (T52: the Files tab).
    pub fn thread_outputs(&self, thread_id: i64) -> Result<crate::artifacts::ThreadOutputs> {
        const COLS: &str = concat!(
            "SELECT a.id,a.thread_id,t.title,a.key,a.title,a.path,a.kind,t.agent,a.created_at,",
            output_by!(),
            " FROM artifacts a JOIN threads t ON t.id=a.thread_id"
        );
        let row = |r: &rusqlite::Row<'_>| -> Result<crate::artifacts::ThreadOutput> {
            let agent: String = r.get(7)?;
            Ok(crate::artifacts::ThreadOutput {
                artifact_id: r.get(0)?,
                thread_id: r.get(1)?,
                thread_title: r.get(2)?,
                key: r.get(3)?,
                title: r.get(4)?,
                path: r.get(5)?,
                kind: r.get(6)?,
                // Its turn's own agent (a turn on another agent than the thread's is marked "who"), else the thread's.
                by: r
                    .get::<_, Option<String>>(9)?
                    .or(r.get::<_, Option<String>>(10)?)
                    .unwrap_or(agent),
                at: r.get(8)?,
            })
        };
        let here = self
            .conn
            .prepare_cached(&format!("{COLS} WHERE a.id IN (SELECT MAX(id) FROM artifacts WHERE thread_id=?1 GROUP BY key) ORDER BY a.id DESC"))?
            .query_map(params![thread_id], row)?
            .collect::<Result<Vec<_>>>()?;
        let earlier = self
            .conn
            .prepare_cached(&format!(
                "{COLS} WHERE a.id IN (SELECT MAX(a2.id) FROM artifacts a2 JOIN threads t2 ON t2.id=a2.thread_id
                 WHERE t2.id<>?1 AND COALESCE(t2.project,'')<>'' AND t2.project=(SELECT project FROM threads WHERE id=?1)
                 GROUP BY a2.thread_id, a2.key) ORDER BY a.id DESC LIMIT 50"
            ))?
            .query_map(params![thread_id], row)?
            .collect::<Result<Vec<_>>>()?;
        Ok(crate::artifacts::ThreadOutputs { here, earlier })
    }

    /// Recent outputs in this Pilot's DM and side threads, including finished work.
    /// The first teammate marker owns a side thread, as in `thread_teammate`.
    pub fn recent_pilot_outputs(
        &self,
        pilot: &crate::teammates::Teammate,
        dm: Option<i64>,
        limit: usize,
    ) -> Result<Vec<PilotOutput>> {
        let mut s = self.conn.prepare_cached(&format!(
            "WITH tasks AS (
                SELECT id,title,status,updated_at FROM ({})
                WHERE dm=?1 AND status IN ('done','failed','stopped')
             ), owned(thread_id) AS (
                SELECT ?1 UNION ALL
                SELECT t.thread_id FROM (SELECT thread_id FROM artifacts UNION SELECT id FROM tasks) t
                JOIN messages m ON m.id=(SELECT MIN(id) FROM messages
                    WHERE thread_id=t.thread_id AND kind='teammate')
                WHERE json_valid(m.body) AND json_extract(m.body,'$.id')=?2
                  AND (json_extract(m.body,'$.pilot_uid') IS NULL OR json_extract(m.body,'$.pilot_uid')=?3)
             )
             SELECT thread_id,title,key,version,NULL AS status,created_at AS at,id AS seq
             FROM artifacts WHERE id IN (
                SELECT MAX(id) FROM artifacts WHERE thread_id IN owned GROUP BY thread_id,key
             )
             UNION ALL
             SELECT id,title,NULL,NULL,status,updated_at,id FROM tasks WHERE id IN owned
             ORDER BY at DESC,seq DESC LIMIT ?4",
             crate::teammates::PILOT_TASKS
        ))?;
        let rows = s.query_map(
            params![dm, pilot.id, pilot.pilot_uid, limit as i64],
            |row| {
                let thread_id = row.get(0)?;
                let title = row.get(1)?;
                Ok(match row.get(4)? {
                    Some(status) => PilotOutput::Task {
                        thread_id,
                        title,
                        status,
                    },
                    None => PilotOutput::Artifact {
                        thread_id,
                        title,
                        key: row.get(2)?,
                        version: row.get(3)?,
                    },
                })
            },
        )?;
        rows.collect()
    }

    /// Every version of a thread's artifacts without their content: what a list needs (name, version, size, diff).
    pub fn artifacts_meta(&self, thread_id: i64) -> Result<Vec<ArtifactMeta>> {
        let mut s = self.conn.prepare_cached(
            "SELECT id,thread_id,key,version,title,path,kind,language,added,removed,size,sha256,truncated FROM artifacts WHERE thread_id=?1 ORDER BY id",
        )?;
        let r = s.query_map(params![thread_id], artifact_meta_row)?;
        r.collect()
    }

    /// A bounded newest-first page. Rows inside each page are chronological; the cursor is its oldest ID.
    pub fn artifacts_meta_page(
        &self,
        thread_id: i64,
        before_id: Option<i64>,
    ) -> Result<crate::artifacts::ArtifactMetaPage> {
        const PAGE_SIZE: usize = 200;
        let mut s = self.conn.prepare_cached(
            "SELECT id,thread_id,key,version,title,path,kind,language,added,removed,size,sha256,truncated,length(CAST(key AS BLOB)),length(CAST(title AS BLOB)),length(CAST(path AS BLOB)),length(CAST(kind AS BLOB)),length(CAST(language AS BLOB)),length(CAST(sha256 AS BLOB)) FROM artifacts WHERE thread_id=?1 AND id<?2 ORDER BY id DESC LIMIT ?3",
        )?;
        let mut rows = s.query(params![
            thread_id,
            before_id.unwrap_or(i64::MAX),
            (PAGE_SIZE + 1) as i64
        ])?;
        let mut items = Vec::with_capacity(PAGE_SIZE);
        let mut bytes = 0usize;
        let mut has_more = false;
        while let Some(row) = rows.next()? {
            let caps = [
                (13, crate::artifacts::MAX_KEY_BYTES, "key"),
                (14, crate::artifacts::MAX_TITLE_BYTES, "title"),
                (15, crate::artifacts::MAX_PATH_BYTES, "path"),
                (16, crate::artifacts::MAX_KIND_BYTES, "kind"),
                (17, crate::artifacts::MAX_LANGUAGE_BYTES, "language"),
                (18, crate::artifacts::MAX_SHA256_BYTES, "sha256"),
            ];
            for (column, max, field) in caps {
                let size: i64 = row.get(column)?;
                if size < 0 || size as usize > max {
                    return Err(rusqlite::Error::InvalidParameterName(format!(
                        "stored artifact {field} exceeds {max} bytes; metadata page stopped"
                    )));
                }
            }
            let item = artifact_meta_row(row)?;
            let size = crate::json_to_vec(&item)
                .map_err(|e| rusqlite::Error::ToSqlConversionFailure(Box::new(e)))?
                .len();
            if items.len() == PAGE_SIZE
                || bytes.saturating_add(size) > crate::artifacts::META_PAGE_BYTES
            {
                if items.is_empty() {
                    return Err(rusqlite::Error::InvalidQuery);
                }
                has_more = true;
                break;
            }
            bytes += size;
            items.push(item);
        }
        let next_before_id = if has_more {
            items.last().map(|a| a.id)
        } else {
            None
        };
        items.reverse();
        Ok(crate::artifacts::ArtifactMetaPage {
            items,
            next_before_id,
        })
    }

    /// Prompt ids for one metadata page. A later run may reuse the very same artifact version.
    pub fn artifact_turns(
        &self,
        thread_id: i64,
        first: i64,
        last: i64,
    ) -> Result<std::collections::HashMap<i64, i64>> {
        let mut stmt = self.conn.prepare_cached(
            "SELECT a.id, CASE WHEN COUNT(ra.run_id)>0 THEN MIN((
                SELECT m.id FROM run_messages rm JOIN messages m ON m.id=rm.msg_id
                WHERE rm.thread_id=a.thread_id AND rm.run_id=ra.run_id
                  AND m.role='user' AND m.kind='text' ORDER BY rm.msg_id LIMIT 1
             )) ELSE (
                SELECT m.id FROM messages m WHERE m.thread_id=a.thread_id
                  AND m.role='user' AND m.kind='text' AND m.created_at<=a.created_at
                ORDER BY m.created_at DESC,m.id DESC LIMIT 1
             ) END AS prompt
             FROM artifacts a LEFT JOIN run_artifacts ra
               ON ra.thread_id=a.thread_id AND ra.artifact_id=a.id
             WHERE a.thread_id=?1 AND a.id BETWEEN ?2 AND ?3
             GROUP BY a.id HAVING prompt IS NOT NULL",
        )?;
        let rows = stmt.query_map(params![thread_id, first, last], |r| {
            Ok((r.get(0)?, r.get(1)?))
        })?;
        rows.collect()
    }

    /// One version's stored content.
    pub fn artifact_content(&self, id: i64) -> Result<Option<String>> {
        self.conn
            .query_row(
                "SELECT content FROM artifacts WHERE id=?1",
                params![id],
                |r| r.get(0),
            )
            .optional()
    }

    /// Per-project "Fail over to another agent". A project with an answer of its own keeps it; any other follows the
    /// app's one switch ([`Self::failover_default`]), off until the user turns it on. The page sets it under the folder
    /// as picked and a turn reads it under the canonical folder: one [`project_key`].
    pub fn failover_enabled(&self, project: &str) -> Result<bool> {
        let own = self
            .conn
            .query_row(
                &format!(
                    "SELECT failover FROM project_settings WHERE {}=?1 ORDER BY updated_at DESC LIMIT 1",
                    project_key_sql("project")
                ),
                params![project_key(project)],
                |r| r.get::<_, i64>(0),
            )
            .optional()?;
        match own {
            Some(v) => Ok(v != 0),
            None => self.failover_default(),
        }
    }
    /// The app's one "Fail over to another agent" switch (Settings, Agents): what a project with no answer of its own
    /// follows. Off until the user turns it on.
    pub fn failover_default(&self) -> Result<bool> {
        Ok(self.kv(FAILOVER_DEFAULT)?.is_some_and(|v| v == "1"))
    }
    /// Flip the app's switch. Every project that had its own answer takes this one too, so one switch says what
    /// happens everywhere; [`Self::set_failover`] after it can still make one project differ.
    pub fn set_failover_default(&self, enabled: bool) -> Result<()> {
        self.set_kv(FAILOVER_DEFAULT, if enabled { "1" } else { "0" })?;
        self.conn
            .execute(
                "UPDATE project_settings SET failover=?1, updated_at=?2",
                params![enabled as i64, now()],
            )
            .map(|_| ())
    }
    /// The app's backup order (Settings, Usage): which signed-in agents a failover tries first when neither the project
    /// nor the agent names an order. Empty is detection order.
    pub fn failover_backups(&self) -> Result<Vec<String>> {
        Ok(self
            .kv(FAILOVER_BACKUPS)?
            .and_then(|j| crate::json_from_str(&j).ok())
            .unwrap_or_default())
    }
    /// Save the backup order: kinds trimmed and lower-cased, blanks and repeats dropped.
    pub fn set_failover_backups(&self, order: &[String]) -> Result<()> {
        let mut kinds: Vec<String> = vec![];
        for k in order.iter().map(|k| k.trim().to_lowercase()) {
            if !k.is_empty() && !kinds.contains(&k) {
                kinds.push(k);
            }
        }
        self.set_kv(
            FAILOVER_BACKUPS,
            &crate::json_to_string(&kinds).unwrap_or_default(),
        )
    }
    /// Whether a turn a plan limit ended runs again by itself at the reset (Settings, Usage, and the limit card). On
    /// until the person turns it off.
    pub fn auto_resume(&self) -> Result<bool> {
        Ok(self.kv(AUTO_RESUME)?.is_none_or(|v| v != "0"))
    }
    pub fn set_auto_resume(&self, enabled: bool) -> Result<()> {
        self.set_kv(AUTO_RESUME, if enabled { "1" } else { "0" })
    }
    pub fn set_failover(&self, project: &str, enabled: bool) -> Result<()> {
        let t = now();
        let changed = self.conn.execute(
            &format!(
                "UPDATE project_settings SET failover=?2, updated_at=?3 WHERE {}=?1",
                project_key_sql("project")
            ),
            params![project_key(project), enabled as i64, t],
        )?;
        if changed > 0 {
            return Ok(());
        }
        self.conn
            .execute(
                "INSERT INTO project_settings(project,failover,updated_at) VALUES(?1,?2,?3)
                 ON CONFLICT(project) DO UPDATE SET failover=excluded.failover, updated_at=excluded.updated_at",
                params![project, enabled as i64, t],
            )
            .map(|_| ())
    }
    /// The agents the user wants a failover to try, first to last. `None` is not set: detection order.
    pub fn failover_order(&self, project: &str) -> Result<Option<Vec<String>>> {
        let json = self
            .conn
            .query_row(
                &format!(
                    "SELECT failover_order FROM project_settings WHERE {}=?1 ORDER BY updated_at DESC LIMIT 1",
                    project_key_sql("project")
                ),
                params![project_key(project)],
                |r| r.get::<_, Option<String>>(0),
            )
            .optional()?
            .flatten();
        Ok(json.and_then(|j| crate::json_from_str(&j).ok()))
    }
    /// Save the order (`None` clears it). Kinds are trimmed and lower-cased, repeats and blanks dropped.
    pub fn set_failover_order(&self, project: &str, order: Option<&[String]>) -> Result<()> {
        let json = order.map(|o| {
            let mut kinds: Vec<String> = vec![];
            for k in o.iter().map(|k| k.trim().to_lowercase()) {
                if !k.is_empty() && !kinds.contains(&k) {
                    kinds.push(k);
                }
            }
            crate::json_to_string(&kinds).unwrap_or_default()
        });
        let t = now();
        let changed = self.conn.execute(
            &format!(
                "UPDATE project_settings SET failover_order=?2, updated_at=?3 WHERE {}=?1",
                project_key_sql("project")
            ),
            params![project_key(project), json, t],
        )?;
        if changed > 0 {
            return Ok(());
        }
        self.conn
            .execute(
                "INSERT INTO project_settings(project,failover_order,updated_at) VALUES(?1,?2,?3)
                 ON CONFLICT(project) DO UPDATE SET failover_order=excluded.failover_order, updated_at=excluded.updated_at",
                params![project, json, t],
            )
            .map(|_| ())
    }

    // ---- group chats: members and usage attribution (see `group`) ----

    pub fn create_chat(&self, id: &str, title: &str) -> Result<()> {
        self.conn
            .execute(
                "INSERT OR IGNORE INTO chats(id,title,created_at) VALUES(?1,?2,?3)",
                params![id, title, now()],
            )
            .map(|_| ())
    }
    pub fn chats(&self) -> Result<Vec<Chat>> {
        let mut s = self.conn.prepare_cached(
            "SELECT id,title,created_at,topic FROM chats ORDER BY created_at DESC, rowid DESC",
        )?;
        let r = s.query_map([], |r| {
            Ok(Chat {
                id: r.get(0)?,
                title: r.get(1)?,
                created_at: r.get(2)?,
                topic: r.get(3)?,
            })
        })?;
        r.collect()
    }
    /// Add a member, or replace the member with the same id (re-adding keeps its place). A member
    /// never changes kind: a person cannot take over an agent's id (and its bill), nor the reverse.
    pub fn add_chat_member(&self, chat_id: &str, m: &ChatMember) -> Result<()> {
        let kind = match m.kind {
            MemberKind::Person => "person",
            MemberKind::Agent => "agent",
        };
        let (how, by) = match &m.origin {
            Some(AgentOrigin::AddedBy { by }) => (Some("added_by"), Some(by.as_str())),
            Some(AgentOrigin::LocalOf { owner }) => (Some("local_of"), Some(owner.as_str())),
            None => (None, None),
        };
        if let Some(account) = &m.account {
            // A pin is for agents and names one of the four scope shapes; anything else is refused whole.
            if m.kind != MemberKind::Agent || !group::valid_account_scope(account) {
                return Err(rusqlite::Error::ToSqlConversionFailure(
                    format!(
                        "account pin {account:?} is not a scope (global, workspace:<id>, project:<id>, pilot:<id>)"
                    )
                    .into(),
                ));
            }
        }
        let changed = self.conn.execute(
            "INSERT INTO chat_members(chat_id,id,kind,name,agent,origin_how,origin_member,added_at,account) VALUES(?1,?2,?3,?4,?5,?6,?7,?8,?9)
             ON CONFLICT(chat_id,id) DO UPDATE SET name=excluded.name, agent=excluded.agent,
             origin_how=excluded.origin_how, origin_member=excluded.origin_member, account=excluded.account
             WHERE chat_members.kind=excluded.kind",
            params![chat_id, m.id, kind, m.name, m.agent, how, by, now(), m.account],
        )?;
        if changed == 0 {
            return Err(rusqlite::Error::ToSqlConversionFailure(
                format!(
                    "member id {:?} is already taken by a member of another kind",
                    m.id
                )
                .into(),
            ));
        }
        // A member added with a role gets it; re-adding one without a role keeps the role it has.
        if let Some(role) = &m.role {
            self.set_chat_role(chat_id, &m.id, Some(role))?;
        }
        Ok(())
    }
    /// Give an agent member of a chat one of the role presets (`group::ROLES`, by id or name), or clear its role with
    /// `None`. False when the chat has no such agent. A name that is not a preset is an error and nothing is written.
    pub fn set_chat_role(
        &self,
        chat_id: &str,
        member_id: &str,
        role: Option<&str>,
    ) -> Result<bool> {
        let role = match role.map(str::trim).filter(|r| !r.is_empty()) {
            Some(r) => Some(group::role_id(r).ok_or_else(|| {
                rusqlite::Error::ToSqlConversionFailure(
                    format!(
                        "unknown role {r:?}: use one of {}",
                        group::ROLES.map(|x| x.0).join(", ")
                    )
                    .into(),
                )
            })?),
            None => None,
        };
        let agent = self
            .conn
            .prepare_cached(
                "SELECT 1 FROM chat_members WHERE chat_id=?1 AND id=?2 AND kind='agent'",
            )?
            .exists(params![chat_id, member_id])?;
        if !agent {
            return Ok(false);
        }
        match role {
            Some(r) => self.conn.execute(
                "INSERT INTO chat_roles(chat_id,member_id,role) VALUES(?1,?2,?3)
                 ON CONFLICT(chat_id,member_id) DO UPDATE SET role=excluded.role",
                params![chat_id, member_id, r],
            )?,
            None => self.conn.execute(
                "DELETE FROM chat_roles WHERE chat_id=?1 AND member_id=?2",
                params![chat_id, member_id],
            )?,
        };
        Ok(true)
    }
    pub fn remove_chat_member(&self, chat_id: &str, member_id: &str) -> Result<bool> {
        Ok(self.conn.execute(
            "DELETE FROM chat_members WHERE chat_id=?1 AND id=?2",
            params![chat_id, member_id],
        )? > 0)
    }
    /// Members in the order they joined.
    pub fn chat_members(&self, chat_id: &str) -> Result<Vec<ChatMember>> {
        let mut s = self.conn.prepare_cached("SELECT m.id,m.kind,m.name,m.agent,m.origin_how,m.origin_member,r.role,m.account FROM chat_members m LEFT JOIN chat_roles r ON r.chat_id=m.chat_id AND r.member_id=m.id WHERE m.chat_id=?1 ORDER BY m.rowid")?;
        let r = s.query_map(params![chat_id], |r| {
            let (how, by): (Option<String>, Option<String>) = (r.get(4)?, r.get(5)?);
            let origin = match (how.as_deref(), by) {
                (Some("added_by"), Some(by)) => Some(AgentOrigin::AddedBy { by }),
                (Some("local_of"), Some(owner)) => Some(AgentOrigin::LocalOf { owner }),
                _ => None,
            };
            // An unknown kind (a row from a newer or damaged store) is never a person: it reads
            // back as an agent with no origin, which bills nobody.
            let (kind, origin) = match r.get::<_, String>(1)?.as_str() {
                "person" => (MemberKind::Person, origin),
                "agent" => (MemberKind::Agent, origin),
                _ => (MemberKind::Agent, None),
            };
            Ok(ChatMember {
                id: r.get(0)?,
                // Roles are for agents only; a role row left behind by a person never reads back.
                role: if kind == MemberKind::Agent {
                    r.get(6)?
                } else {
                    None
                },
                kind,
                name: r.get(2)?,
                agent: r.get(3)?,
                origin,
                // The pin reads back only on agents (same rule as `role`).
                account: if kind == MemberKind::Agent {
                    r.get(7)?
                } else {
                    None
                },
                grant: None,
                pilot: None,
            })
        })?;
        r.collect()
    }
    /// Who pays for each agent member of the chat, from the stored members.
    pub fn chat_attribution(&self, chat_id: &str) -> Result<Vec<(String, Attribution)>> {
        Ok(group::attributions(&self.chat_members(chat_id)?))
    }
    /// Count one agent member's usage against whoever the attribution rule bills, and return that
    /// attribution. Unattributed usage is stored under `billed_to` "" so it stays visible.
    #[allow(clippy::too_many_arguments)]
    pub fn record_chat_usage(
        &self,
        chat_id: &str,
        agent_member: &str,
        day: &str,
        runs: i64,
        inp: u64,
        out: u64,
        cache: u64,
    ) -> Result<Attribution> {
        let members = self.chat_members(chat_id)?;
        let who = group::billing_owner(&members, agent_member);
        // The account scope the run pinned: the agent member's pin, or "" when it has none (the scope chain —
        // project, workspace, global — resolves it at run time).
        let account = members
            .iter()
            .find(|m| m.id == agent_member)
            .and_then(|m| m.account.as_deref())
            .unwrap_or("");
        self.conn.execute("INSERT INTO chat_usage(chat_id,billed_to,agent_member,day,runs,input_tokens,output_tokens,cache_read_tokens,account) VALUES(?1,?2,?3,?4,?5,?6,?7,?8,?9)
            ON CONFLICT(chat_id,billed_to,agent_member,day) DO UPDATE SET runs=runs+excluded.runs, input_tokens=input_tokens+excluded.input_tokens,
            output_tokens=output_tokens+excluded.output_tokens, cache_read_tokens=cache_read_tokens+excluded.cache_read_tokens, account=excluded.account",
            params![chat_id, who.person().unwrap_or(""), agent_member, day, runs, inp as i64, out as i64, cache as i64, account])?;
        Ok(who)
    }
    /// Usage in one chat per billed person and account scope, most tokens first.
    pub fn chat_usage(&self, chat_id: &str) -> Result<Vec<ChatUsage>> {
        let mut s = self.conn.prepare_cached("SELECT billed_to,account,SUM(runs),SUM(input_tokens),SUM(output_tokens),SUM(cache_read_tokens) FROM chat_usage WHERE chat_id=?1
            GROUP BY billed_to,account ORDER BY SUM(input_tokens+output_tokens) DESC, billed_to, account")?;
        let r = s.query_map(params![chat_id], |r| {
            Ok(ChatUsage {
                billed_to: r.get(0)?,
                account: r.get(1)?,
                runs: r.get(2)?,
                input_tokens: r.get(3)?,
                output_tokens: r.get(4)?,
                cache_read_tokens: r.get(5)?,
            })
        })?;
        r.collect()
    }

    /// Read-only audit trail: the newest `limit` tool approvals across all threads, each paired with
    /// the decision recorded for it. Built from the stored `approval` and `approval_resolved` events.
    pub fn audit(&self, limit: usize) -> Result<Vec<AuditRow>> {
        let mut s = self.conn.prepare_cached("SELECT m.thread_id,t.title,t.agent,m.kind,m.body,m.created_at FROM messages m JOIN threads t ON t.id=m.thread_id
            WHERE m.kind IN ('approval','approval_resolved') ORDER BY m.id")?;
        type Raw = (i64, String, String, String, String, i64);
        let rows: Vec<Raw> = s
            .query_map([], |r| {
                Ok((
                    r.get(0)?,
                    r.get(1)?,
                    r.get(2)?,
                    r.get(3)?,
                    r.get(4)?,
                    r.get(5)?,
                ))
            })?
            .collect::<Result<_>>()?;
        let mut out: Vec<(String, AuditRow)> = vec![];
        for (thread_id, thread, agent, kind, body, at) in rows {
            let Ok(v) = crate::json_from_str::<serde_json::Value>(&body) else {
                continue;
            };
            let Some(id) = v.get("id").and_then(|x| x.as_str()) else {
                continue;
            };
            let key = format!("{thread_id}:{id}");
            if kind == "approval" {
                let label = v.get("label").and_then(|x| x.as_str()).unwrap_or("");
                out.push((
                    key,
                    AuditRow {
                        thread_id,
                        thread,
                        agent,
                        label: label.into(),
                        decision: None,
                        at,
                    },
                ));
            } else if let Some(d) = v.get("decision").and_then(|x| x.as_str()) {
                // The latest unresolved ask with this id gets the decision.
                if let Some((_, row)) = out
                    .iter_mut()
                    .rev()
                    .find(|(k, row)| *k == key && row.decision.is_none())
                {
                    row.decision = Some(d.into());
                }
            }
        }
        Ok(out.into_iter().rev().take(limit).map(|(_, r)| r).collect())
    }

    /// After a turn's done event: write the running-summary line of each turn that is over
    /// ([`Store::summarize_turns`]), so the next fresh session reads it instead of having it made. Best effort: a line
    /// that cannot be written now is written by the next compaction, and the event is stored either way.
    fn turn_ended(&self, thread_id: i64, ev: &AgentEvent) {
        if matches!(ev, AgentEvent::Done { .. }) {
            let _ = self.summarize_turns(thread_id);
        }
        if matches!(ev, AgentEvent::Done { .. } | AgentEvent::Exit { .. }) {
            self.reply_to_room(thread_id);
        }
        // A plan stands in for the thread's goal when it has none (`goals::goal_get`).
        if matches!(ev, AgentEvent::Plan { .. }) {
            self.changed(crate::changes::Change::Goal { thread_id });
        }
    }

    /// The turn's finished reply joins its room's log ([`Store::log_pilot_reply`]). Best effort: a reply the log
    /// misses stays in the thread.
    fn reply_to_room(&self, thread_id: i64) {
        if let Err(e) = self.log_pilot_reply(thread_id) {
            eprintln!("sequence: thread {thread_id}: reply not in the room log: {e}");
        }
    }

    /// Persist one agent event into a thread: text and steps become messages,
    /// memory events land in harness memory, usage feeds counters.
    pub fn record_event(
        &self,
        thread_id: i64,
        agent: &str,
        day: &str,
        ev: &AgentEvent,
    ) -> Result<()> {
        self.record_event_id(thread_id, agent, day, ev).map(|_| ())
    }

    /// [`Store::record_event`], returning the id of the message it stored, when it stored one (the proof store keys a
    /// step's kept output by it).
    pub fn record_event_id(
        &self,
        thread_id: i64,
        agent: &str,
        day: &str,
        ev: &AgentEvent,
    ) -> Result<Option<i64>> {
        self.flush_text(thread_id)?;
        self.runlog_sink_event(thread_id, agent, None, ev);
        self.note_place(thread_id, None, ev);
        if ends_reply(ev) {
            self.fold_reply(thread_id);
        }
        match ev {
            AgentEvent::Session { session_id, .. } => {
                self.remember_session(agent, session_id).map(|_| None)
            }
            AgentEvent::Text { .. }
            | AgentEvent::Thinking { .. }
            | AgentEvent::Step { .. }
            | AgentEvent::Plan { .. }
            | AgentEvent::Approval { .. }
            | AgentEvent::ApprovalResolved { .. }
            | AgentEvent::Error { .. }
            | AgentEvent::Compaction { .. }
            | AgentEvent::CompactionReading { .. }
            | AgentEvent::Widget { .. }
            | AgentEvent::Failover { .. }
            | AgentEvent::ProviderSwitch { .. }
            | AgentEvent::Paused { .. }
            | AgentEvent::Done { .. } => {
                let kind = serde_json::to_value(ev)
                    .ok()
                    .and_then(|v| v.get("type").and_then(|t| t.as_str()).map(String::from))
                    .unwrap_or_default();
                let body = crate::json_to_string(ev).unwrap_or_default();
                let id = self.add_message(thread_id, "agent", &kind, &body)?;
                self.turn_ended(thread_id, ev);
                self.notify_event(thread_id, id, ev);
                Ok(Some(id))
            }
            AgentEvent::Artifact {
                key,
                title,
                path,
                kind,
                language,
                content,
                ..
            } => {
                let key = if key.is_empty() {
                    if path.is_empty() {
                        title
                    } else {
                        path
                    }
                } else {
                    key
                };
                self.add_artifact(thread_id, key, title, path, kind, language, content)
                    .map(|_| None)
            }
            // An agent's note belongs where it was streamed: its thread's project, or its chat when the thread has no folder
            // (slice 15). It is never the person's global note, even for a thread the store does not know. Best effort:
            // a seat that may not keep the scope it named loses the note, never the event.
            AgentEvent::Memory { scope, key, body } => {
                if let Err(x) = self.mem_remember_scoped(thread_id, scope, key, body, None, agent) {
                    eprintln!("[store] memory event from {agent} not kept: {x}");
                }
                Ok(None)
            }
            AgentEvent::Context { .. } => self.keep_context(thread_id, ev).map(|_| None),
            AgentEvent::Usage {
                input_tokens,
                output_tokens,
                cache_read_tokens,
                cache_creation_tokens,
                cost_micro_usd,
                ..
            } => {
                let tokens = UsageTokens {
                    prompt: input_tokens + cache_read_tokens + cache_creation_tokens,
                    cache_read: *cache_read_tokens,
                    output: *output_tokens,
                };
                self.note_usage_event(None, thread_id, *cost_micro_usd, tokens)?;
                self.keep_context(thread_id, ev)?;
                self.add_usage_with_cache_write(
                    agent,
                    day,
                    0,
                    *input_tokens,
                    *output_tokens,
                    *cache_read_tokens,
                    *cache_creation_tokens,
                )
                .map(|_| None)
            }
            AgentEvent::Exit {
                code, termination, ..
            } => {
                let body = crate::json_to_string(ev).unwrap_or_default();
                let id = self.add_message(thread_id, "agent", "exit", &body)?;
                self.add_usage(agent, day, 1, 0, 0, 0)?;
                // A turn that ended on an error (a usage limit, a crash the CLI reported) and then exited 0 is not done.
                let errored: bool = self
                    .conn
                    .query_row(
                        "SELECT EXISTS(SELECT 1 FROM messages WHERE thread_id=?1 AND kind='error' AND id>COALESCE((SELECT MAX(id) FROM messages WHERE thread_id=?1 AND role='user' AND kind='text'),0))",
                        [thread_id],
                        |r| r.get(0),
                    )
                    .unwrap_or(false);
                // A turn that finished saw the end of every step it took: nothing of it is left for the next one.
                if *code == Some(0) && !errored && termination.is_none() {
                    let q = "DELETE FROM run_steps WHERE thread_id=?1";
                    self.conn.execute(q, [thread_id])?;
                }
                self.set_status(
                    thread_id,
                    exit_status(*code, *termination, errored).as_str(),
                )?;
                Ok(Some(id))
            }
            _ => Ok(None),
        }
    }

    /// A Pilot's run kept in its own chat while it answers in a room: its words and steps as a direct turn stores them,
    /// with no notice, no status and no usage (the room's turn counts those once).
    pub fn keep_event(&self, thread_id: i64, ev: &AgentEvent) -> Result<Option<i64>> {
        self.keep_event_by(thread_id, ev, None)
    }

    /// [`Store::keep_event`] under member `author`: a Pilot's run kept in the coding thread it answers in, so the
    /// thread reads its words and steps as that Pilot's and folds them as a one-on-one turn's.
    pub fn keep_event_by(
        &self,
        thread_id: i64,
        ev: &AgentEvent,
        author: Option<&str>,
    ) -> Result<Option<i64>> {
        self.flush_text(thread_id)?;
        if ends_reply(ev) {
            self.fold_reply(thread_id);
        }
        match ev {
            AgentEvent::Text { .. }
            | AgentEvent::Step { .. }
            | AgentEvent::Error { .. }
            | AgentEvent::Compaction { .. }
            | AgentEvent::CompactionReading { .. }
            | AgentEvent::Widget { .. }
            | AgentEvent::Failover { .. }
            | AgentEvent::ProviderSwitch { .. }
            | AgentEvent::Paused { .. }
            | AgentEvent::Done { .. } => {
                let kind = serde_json::to_value(ev)
                    .ok()
                    .and_then(|v| v.get("type").and_then(|t| t.as_str()).map(String::from))
                    .unwrap_or_default();
                let body = crate::json_to_string(ev).unwrap_or_default();
                // The row is written with its author in one commit: its uid is bound (or not) by its whole writer.
                let tx = self.conn.unchecked_transaction()?;
                let at = now();
                tx.execute(
                    "INSERT INTO messages(thread_id,role,kind,body,author,created_at) VALUES(?1,'agent',?2,?3,?4,?5)",
                    params![thread_id, kind, body, author, at],
                )?;
                let id = tx.last_insert_rowid();
                tx.execute(
                    "UPDATE threads SET updated_at=?2 WHERE id=?1",
                    params![thread_id, at],
                )?;
                if !streamed_piece("agent", &kind, &body) {
                    crate::memlayers::oplog::msg_pending(&tx)?;
                }
                tx.commit()?;
                self.message_written(thread_id, !streamed_piece("agent", &kind, &body));
                if matches!(ev, AgentEvent::Done { .. }) {
                    self.reply_to_room(thread_id);
                }
                Ok(Some(id))
            }
            AgentEvent::Artifact { .. } => self.record_event_id(thread_id, "", "", ev),
            _ => Ok(None),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn checkpoint_tracks_paused_stopped_and_interrupted_turns_without_copying_content() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("runs.db");
        let s = Store::open(&path).unwrap();
        let t = s.create_thread("test", "claude", None).unwrap();
        let ask = s
            .add_run_message("one", t, "user", "text", "private intent")
            .unwrap();
        let side = crate::context_handoff::Side {
            agent: "claude".into(),
            model: "opus".into(),
            effort: Some("high".into()),
        };
        s.begin_checkpoint(t, "one", ask, &side, "project", "tree")
            .unwrap();
        s.set_status(t, "running").unwrap();
        let step = s
            .add_run_message(
                "one",
                t,
                "agent",
                "step",
                r#"{"status":"done","target":"private output"}"#,
            )
            .unwrap();
        s.add_run_message("one", t, "agent", "step", r#"{"status":"running"}"#)
            .unwrap();
        s.set_status(t, "waiting").unwrap();
        assert_eq!(s.run_checkpoint(t).unwrap().unwrap().completed, Some(step));
        s.set_status(t, "stopped").unwrap();
        drop(s);
        let s = Store::open(&path).unwrap();
        let c = s.run_checkpoint(t).unwrap().unwrap();
        assert_eq!((c.prompt, c.completed, c.side), (ask, Some(step), side));
        assert_eq!((c.project.as_str(), c.work.as_str()), ("project", "tree"));
        assert!(!format!("{:?}", s.run_checkpoint(t).unwrap()).contains("private"));
        s.set_status(t, "running").unwrap();
        let reply = s
            .add_run_message("one", t, "agent", "text", "partial")
            .unwrap();
        assert_eq!(s.settle_orphans("interrupted").unwrap(), 1);
        assert_eq!(s.run_checkpoint(t).unwrap().unwrap().last, reply);
        s.add_message(t, "user", "text", "new request").unwrap();
        assert!(s.run_checkpoint(t).unwrap().is_none());
    }

    #[test]
    fn artifact_turns_keep_the_original_run_and_fall_back_only_for_legacy_versions() {
        let s = Store::memory_db().unwrap();
        let t = s.create_thread("test", "claude", None).unwrap();
        let first = s
            .add_run_message("one", t, "user", "text", "first")
            .unwrap();
        let next = s
            .add_run_message("two", t, "user", "text", "second")
            .unwrap();
        let save = |run, body| {
            s.add_run_artifact(run, t, "a", "A", "", "doc", "markdown", body)
                .unwrap()
                .id
        };
        let a = save("one", "first");
        assert_eq!(save("two", "first"), a);
        let b = save("two", "second");
        let old = s
            .add_artifact(t, "b", "B", "", "doc", "markdown", "old")
            .unwrap();
        s.conn
            .execute("UPDATE messages SET created_at=id WHERE thread_id=?1", [t])
            .unwrap();
        s.conn
            .execute(
                "UPDATE artifacts SET created_at=?1 WHERE id=?2",
                [first, old.id],
            )
            .unwrap();
        let turns = s.artifact_turns(t, a, old.id).unwrap();
        assert_eq!(turns[&a], first);
        assert_eq!(turns[&b], next);
        assert_eq!(turns[&old.id], first);
        assert_eq!(s.artifact_turns(t, b, b).unwrap().len(), 1);
    }

    /// A reader's change mark moves on the writer's commit, and a store in memory's moves on its own write; a
    /// read leaves either where it was.
    #[test]
    fn store_change_mark_moves_on_a_write_and_stays_on_a_read() {
        let dir = tempfile::tempdir().unwrap();
        let db = dir.path().join("sequence.db");
        let writer = Store::open(&db).unwrap();
        let reader = Store::open_read_only(&db).unwrap();
        let before = reader.change_mark().unwrap();
        reader.threads().unwrap();
        assert_eq!(reader.change_mark().unwrap(), before, "a read is no change");
        writer.create_thread("A", "claude", None).unwrap();
        assert_ne!(
            reader.change_mark().unwrap(),
            before,
            "another connection's commit"
        );

        let mem = Store::memory_db().unwrap();
        let before = mem.change_mark().unwrap();
        mem.threads().unwrap();
        assert_eq!(mem.change_mark().unwrap(), before);
        mem.create_thread("B", "claude", None).unwrap();
        assert_ne!(
            mem.change_mark().unwrap(),
            before,
            "this connection's own write"
        );
    }

    /// Two programs opening one new store at the same moment (the app and `seqd`, or two briefs) both open it: each
    /// schema step reads before it alters, and two at once added the same column twice ("duplicate column name").
    #[test]
    fn programs_opening_one_new_store_at_once_all_open_it() {
        for _ in 0..20 {
            let dir = tempfile::tempdir().unwrap();
            let db = dir.path().join("sequence.db");
            let start = std::sync::Barrier::new(4);
            let opened: Vec<Result<()>> = std::thread::scope(|s| {
                let open = || {
                    start.wait();
                    Store::open(&db).map(drop)
                };
                let all: Vec<_> = (0..4).map(|_| s.spawn(open)).collect();
                all.into_iter().map(|h| h.join().unwrap()).collect()
            });
            for r in opened {
                r.unwrap();
            }
        }
    }

    /// A lock on `<file>.open-lock` that is never let go (a stopped process, a hung share) costs an opener the store's
    /// busy budget, not its start: past it the open goes on without the lock, as it does where the file cannot be made.
    #[test]
    fn a_lock_never_let_go_delays_an_open_by_the_busy_budget_and_no_more() {
        let dir = tempfile::tempdir().unwrap();
        let db = dir.path().join("sequence.db");
        let held = std::fs::OpenOptions::new()
            .create(true)
            .truncate(false)
            .write(true)
            .open(dir.path().join("sequence.db.open-lock"))
            .unwrap();
        held.lock().unwrap();
        let (tx, rx) = std::sync::mpsc::channel();
        let path = db.clone();
        let started = std::time::Instant::now();
        std::thread::spawn(move || {
            let opened = Store::open(&path).and_then(|s| s.create_thread("a", "claude", None));
            tx.send(opened.map(drop)).ok();
        });
        let opened = rx
            .recv_timeout(OPEN_LOCK_WAIT + std::time::Duration::from_secs(5))
            .expect("the open returned within the busy budget");
        opened.unwrap();
        assert!(
            started.elapsed() >= OPEN_LOCK_WAIT,
            "{:?}",
            started.elapsed()
        );
        drop(held);
    }

    /// Still-open S1: a thread settles and unsettles, wears a palette colour (any other name is refused), and the
    /// person writing to a settled thread unsettles it; an assistant reply does not.
    #[test]
    fn a_thread_settles_wears_a_colour_and_a_message_from_the_person_unsettles_it() {
        let dir = tempfile::tempdir().unwrap();
        let s = Store::open(dir.path().join("sequence.db")).unwrap();
        let a = s.create_thread("a", "claude", None).unwrap();
        let b = s.create_thread("b", "claude", None).unwrap();
        assert!(s.thread_marks().unwrap().is_empty());
        assert!(s.set_thread_settled(a, true, 1_000).unwrap());
        assert!(s.set_thread_color(b, Some("teal")).unwrap());
        assert!(!s.set_thread_color(b, Some("purple")).unwrap());
        assert!(!s.set_thread_settled(999_999, true, 1).unwrap());
        let m = s.thread_marks().unwrap();
        assert_eq!(
            m[&a],
            ThreadMark {
                settled_at: Some(1_000),
                color: None
            }
        );
        assert_eq!(
            m[&b],
            ThreadMark {
                settled_at: None,
                color: Some("teal".into())
            }
        );
        s.add_message(a, "assistant", "text", "done").unwrap();
        assert_eq!(s.thread_marks().unwrap()[&a].settled_at, Some(1_000));
        s.add_message(a, "user", "text", "one more thing").unwrap();
        assert!(!s.thread_marks().unwrap().contains_key(&a));
        assert!(s.set_thread_settled(a, true, 2_000).unwrap());
        assert!(s.set_thread_settled(a, false, 3_000).unwrap());
        assert!(s.set_thread_color(b, None).unwrap());
        assert!(s.thread_marks().unwrap().is_empty());
    }

    /// A store already at version 56 kept the old `thread_unsettle` trigger (a migration runs only below the version),
    /// so a synced message from before the settle still reopened the thread. Version 57 replaces it on such a store:
    /// the settle it had survives the upgrade, a message from before it or at the same time leaves it settled, and only
    /// a later one reopens it.
    #[test]
    fn a_v56_store_upgrades_to_the_trigger_that_keeps_a_settle_against_older_messages() {
        let dir = tempfile::tempdir().unwrap();
        let db = dir.path().join("sequence.db");
        let t = {
            let s = Store::open(&db).unwrap();
            let t = s.create_thread("Old work", "claude", None).unwrap();
            s.conn
                .execute_batch(
                    "DROP TRIGGER IF EXISTS thread_unsettle_after;
                     CREATE TRIGGER thread_unsettle AFTER INSERT ON messages WHEN new.role='user' BEGIN
                       UPDATE threads SET settled_at=NULL WHERE id=new.thread_id AND settled_at IS NOT NULL; END;
                     PRAGMA user_version=56;",
                )
                .unwrap();
            assert!(s.set_thread_settled(t, true, 5_000).unwrap());
            t
        };
        let s = Store::open(&db).unwrap();
        assert_eq!(user_version(&s.conn).unwrap(), SCHEMA_VERSION);
        let settled = |s: &Store| s.thread_marks().unwrap().get(&t).and_then(|m| m.settled_at);
        assert_eq!(settled(&s), Some(5_000), "the upgrade keeps the settle");
        let synced = |at: i64| {
            s.conn
                .execute(
                    "INSERT INTO messages(thread_id,role,kind,body,created_at) VALUES(?1,'user','text','synced',?2)",
                    params![t, at],
                )
                .unwrap();
        };
        synced(4_000);
        assert_eq!(settled(&s), Some(5_000), "a message from before the settle");
        synced(5_000);
        assert_eq!(
            settled(&s),
            Some(5_000),
            "a message at the settle's own time"
        );
        synced(5_001);
        assert_eq!(settled(&s), None, "control: a later message reopens it");
    }

    /// 1055: the read-only connection reads a WAL store while the writer holds an open write transaction, sees only
    /// what is committed, and cannot write.
    #[test]
    fn a_read_only_connection_reads_past_an_open_write_transaction() {
        let dir = tempfile::tempdir().unwrap();
        let db = dir.path().join("sequence.db");
        let w = Store::open(&db).unwrap();
        w.create_thread("a", "claude", None).unwrap();
        let r = Store::open_read_only(&db).unwrap();
        let mode: String = r
            .conn
            .query_row("PRAGMA journal_mode", [], |x| x.get(0))
            .unwrap();
        assert_eq!(mode, "wal");
        w.conn.execute_batch("BEGIN IMMEDIATE").unwrap();
        w.create_thread("b", "claude", None).unwrap();
        let t0 = std::time::Instant::now();
        assert_eq!(r.threads().unwrap().len(), 1);
        assert!(t0.elapsed() < std::time::Duration::from_secs(1));
        w.conn.execute_batch("COMMIT").unwrap();
        assert_eq!(r.threads().unwrap().len(), 2);
        assert!(r.create_thread("c", "claude", None).is_err());
    }

    /// The read-only connection reads the writer's run log and never writes it: an event or a turn's switch sent
    /// through it leaves the log as it is. Control: the writer's same event is written.
    #[test]
    fn a_read_only_connection_reads_the_run_log_and_never_writes_it() {
        let dir = tempfile::tempdir().unwrap();
        let db = dir.path().join("sequence.db");
        let w = Store::open(&db).unwrap();
        let t = w.create_thread("a", "claude", None).unwrap();
        let r = Store::open_read_only(&db).unwrap();
        assert_eq!(r.runlog_root(), w.runlog_root());
        let said = AgentEvent::Text {
            delta: "hi".into(),
            phase: None,
        };
        let _ = r.record_event(t, "claude", "d0", &said);
        let _ = r.prepare_continue(t, "codex", "other");
        let log = crate::runlog::RunLog::at(w.runlog_root().unwrap());
        assert!(
            log.read(t, 1, None).unwrap().is_empty(),
            "the reader wrote the log"
        );
        w.record_event(t, "claude", "d0", &said).unwrap();
        assert_eq!(
            log.read(t, 1, None).unwrap().len(),
            1,
            "control: the writer's line"
        );
    }

    /// 1113: an ending event whose thread has fewer than two trailing streamed rows has nothing to fold, so it takes no
    /// write lock for the fold: a foreign writer holding the lock costs the event one busy wait (its own insert), not two.
    #[test]
    fn an_ending_event_with_nothing_to_fold_waits_on_a_foreign_lock_once() {
        static WAITS: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
        fn give_up(n: i32) -> bool {
            if n == 0 {
                WAITS.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
            }
            false
        }
        let dir = tempfile::tempdir().unwrap();
        let db = dir.path().join("sequence.db");
        let mut s = Store::open(&db).unwrap();
        let t = s.create_thread("t", "claude", None).unwrap();
        s.add_text_events(t, &["a".into()]).unwrap();
        s.conn.busy_handler(Some(give_up)).unwrap();
        let w = Connection::open(&db).unwrap();
        w.execute_batch(
            "BEGIN IMMEDIATE; INSERT INTO threads(title,agent,created_at,updated_at) VALUES('w','claude',1,1);",
        )
        .unwrap();
        let done = AgentEvent::Done {
            summary: String::new(),
        };
        assert!(s.record_event(t, "claude", "d0", &done).is_err());
        assert_eq!(WAITS.load(std::sync::atomic::Ordering::SeqCst), 1);
        w.execute_batch("ROLLBACK").unwrap();
    }

    /// T51 (the brain card showed on every turn): only a note the request's words matched counts as
    /// read from memory; the chat's own lines and the notes that ride along are not, and a turn given no notes reads
    /// as none instead of the turn before it.
    #[test]
    fn only_a_matched_note_is_read_from_memory_and_an_empty_turn_reads_none() {
        let s = Store::memory_db().unwrap();
        let t = s.create_thread("t", "claude", None).unwrap();
        s.remember("workspace", "deploy", "deploy runs on fly.io", "claude")
            .unwrap();
        s.remember("workspace", "style", "short answers please", "claude")
            .unwrap();
        let tags = s.memory_tags_for_thread(t).unwrap();
        s.remember_agent_note("chat", "said/7", "Bank: deploy it now", "Bank", &tags)
            .unwrap();
        let turn = s.recall_turn_for("deploy", 24_000, &tags).unwrap();
        s.record_recall(t, &turn.rows()).unwrap();
        let given = s.last_recall(t).unwrap();
        assert!(given.len() >= 2, "the turn was given notes: {given:?}");
        let read: Vec<String> = given
            .iter()
            .filter(|r| r.read_from_memory())
            .map(|r| r.item.key.clone())
            .collect();
        assert_eq!(read, ["deploy"], "{given:?}");
        std::thread::sleep(std::time::Duration::from_millis(3));
        s.record_recall(t, &[]).unwrap();
        assert!(
            s.last_recall(t).unwrap().is_empty(),
            "a turn given no notes is not the turn before"
        );
    }

    /// An agent's memory read (`recall_as`, `recall_in_project`) is a bounded page: the limit clamps
    /// to 1..=50. The memory list (`recall`, `recall_in`) is not a page and is not capped.
    #[test]
    fn an_agents_memory_page_is_capped_at_fifty() {
        let s = Store::memory_db().unwrap();
        for i in 0..60 {
            s.remember(
                "workspace",
                &format!("n{i:02}"),
                &format!("note {i}"),
                "claude",
            )
            .unwrap();
        }
        assert_eq!(
            s.recall("", 60).unwrap().len(),
            60,
            "the memory list is not capped"
        );
        let reader = MemoryTags::default();
        assert_eq!(s.recall_as("", None, &reader, 200).unwrap().len(), 50);
        assert_eq!(s.recall_as("", None, &reader, 0).unwrap().len(), 1);
        assert_eq!(
            s.recall_in_project("", None, Some("proj"), 200)
                .unwrap()
                .len(),
            50,
            "a project read is the same bounded page (globals are all it can see here)"
        );
    }

    use crate::control::Gate;
    use crate::group::Unattributed;

    #[test]
    fn run_verdicts_real_rows() {
        use crate::runlog::{claim_record, evidence_record, ClaimPayload, EvidencePayload, RunLog};
        let root = std::env::temp_dir().join(format!("store-verdicts-{}", std::process::id()));
        let store = Store::memory_db().unwrap().with_runlog(&root);
        let id = store.create_thread("test", "claude", None).unwrap();
        let log = RunLog::at(&root);
        for (claim_id, text) in [
            ("a", "First"),
            ("b", "Unchecked"),
            ("c", "Wrong"),
            ("a", "Later"),
        ] {
            log.append(
                id,
                claim_record(
                    "test",
                    &ClaimPayload {
                        claim_id: claim_id.into(),
                        text: text.into(),
                    },
                ),
            )
            .unwrap();
        }
        for (claim_id, exit_code) in [("a", 0), ("c", 1)] {
            log.append(
                id,
                evidence_record(
                    "test",
                    &EvidencePayload {
                        claim_id: claim_id.into(),
                        action: "check".into(),
                        check: "".into(),
                        exit_code: Some(exit_code),
                        sha256: None,
                    },
                ),
            )
            .unwrap();
        }
        assert_eq!(
            store.run_verdicts(id).unwrap(),
            serde_json::json!({"claims": [{"claim_id":"a","text":"First","verdict":"verified"},{"claim_id":"b","text":"Unchecked","verdict":"unsupported"},{"claim_id":"c","text":"Wrong","verdict":"contradicted"}],"verified":1,"total":3})
        );
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn run_verdicts_errors() {
        use crate::runlog::{evidence_record, EvidencePayload, RunLog};
        let root =
            std::env::temp_dir().join(format!("store-verdicts-errors-{}", std::process::id()));
        let store = Store::memory_db().unwrap();
        let id = store.create_thread("test", "claude", None).unwrap();
        assert!(store.run_verdicts(id).is_err());
        let store = store.with_runlog(&root);
        assert!(store.run_verdicts(id + 1).is_err());
        let log = RunLog::at(&root);
        let mut record = evidence_record(
            "test",
            &EvidencePayload {
                claim_id: "a".into(),
                action: "check".into(),
                check: "".into(),
                exit_code: Some(0),
                sha256: None,
            },
        );
        record.text = "invalid".into();
        log.append(id, record).unwrap();
        assert!(store.run_verdicts(id).is_err());
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn workspace_factory_metadata_migrates_existing_store() {
        let path = std::env::temp_dir().join(format!(
            "sequence-factory-migrate-{}-{}.db",
            std::process::id(),
            now()
        ));
        let s = Store::open(&path).unwrap();
        s.conn.execute_batch("INSERT INTO tickets(id,type,title,status,created_at,updated_at) VALUES(1,'backend','Existing','queued',1,1); DROP TABLE factories; ALTER TABLE tickets DROP COLUMN board_order; PRAGMA user_version=28;").unwrap();
        drop(s);
        let s = Store::open(&path).unwrap();
        assert_eq!(s.ticket(1).unwrap().unwrap().title, "Existing");
        s.conn.execute("INSERT INTO factories(id,workspace_id,project_id,name) VALUES('f','w','p','Factory')", []).unwrap();
        drop(s);
        let s = Store::open(&path).unwrap();
        let source: String = s
            .conn
            .query_row(
                "SELECT ticket_source FROM factories WHERE id='f'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(source, "");
        assert_eq!(s.ticket(1).unwrap().unwrap().title, "Existing");
        drop(s);
        std::fs::remove_file(path).unwrap();
    }

    #[test]
    fn workspace_factory_metadata_enforces_one_per_project() {
        let s = Store::memory_db().unwrap();
        s.conn
            .execute(
                "INSERT INTO factories(id,workspace_id,project_id,name) VALUES('a','w','p','A')",
                [],
            )
            .unwrap();
        s.conn
            .execute(
                "INSERT INTO factories(id,workspace_id,project_id,name) VALUES('b','w2','p2','B')",
                [],
            )
            .unwrap();
        assert!(s
            .conn
            .execute(
                "INSERT INTO factories(id,workspace_id,project_id,name) VALUES('c','w','p','C')",
                []
            )
            .is_err());
    }

    #[test]
    fn tickets_for_workspace_lists_only_its_factories_tickets() {
        let s = Store::memory_db().unwrap();
        s.conn
            .execute(
                "INSERT INTO factories(id,workspace_id,project_id,name) VALUES('fa','w','p','A'),('fb','w2','p','B')",
                [],
            )
            .unwrap();
        let new = |title: &str| crate::tickets::NewTicket {
            kind: crate::tickets::TicketType::Backend,
            title: title.into(),
            spec: String::new(),
            checks: vec![],
            acceptance: vec![],
            role: None,
            agent: String::new(),
            model: String::new(),
            parent: None,
            actor: "cli".into(),
        };
        s.file_ticket_for_factory(&new("mine"), "fa").unwrap();
        s.file_ticket_for_factory(&new("theirs"), "fb").unwrap();
        s.file_ticket(&new("unscoped")).unwrap();
        let titles: Vec<String> = s
            .tickets_for_workspace("w")
            .unwrap()
            .into_iter()
            .map(|t| t.title)
            .collect();
        assert_eq!(titles, ["mine"]);
        assert!(s.tickets_for_workspace("none").unwrap().is_empty());
        assert_eq!(s.tickets(None).unwrap().len(), 3);
    }

    #[test]
    fn gate_settle_opt_in_migrates_existing_rows_to_false() {
        let path = std::env::temp_dir().join(format!(
            "sequence-gate-settle-migrate-{}-{}.db",
            std::process::id(),
            now()
        ));
        let s = Store::open(&path).unwrap();
        s.gate_put(
            "project",
            &Gate {
                id: "legacy".into(),
                name: "Legacy".into(),
                event: "push".into(),
                branch: "main".into(),
                command: "true".into(),
                timeout_secs: 5,
                blocking: true,
                enabled: true,
                run_on_settle: false,
            },
        )
        .unwrap();
        s.conn
            .execute_batch("ALTER TABLE gates DROP COLUMN run_on_settle; PRAGMA user_version=17;")
            .unwrap();
        drop(s);

        let migrated = Store::open(&path).unwrap();
        let gates = migrated.gates("project").unwrap();
        assert_eq!(gates.len(), 1);
        assert!(!gates[0].run_on_settle);
        drop(migrated);
        let _ = std::fs::remove_file(path);
    }

    #[test]
    fn v19_remote_history_migrates_terminal_outcome_without_changing_receipts() {
        let path = std::env::temp_dir().join(format!(
            "sequence-v19-remote-migrate-{}-{}.db",
            std::process::id(),
            now()
        ));
        let (completed, completed_task, failed, failed_task) = {
            let s = Store::open(&path).unwrap();
            let parent = s.create_thread("lead", "claude", None).unwrap();
            let (completed, completed_task) = s
                .create_remote_task("completed", "codex", parent, None, "done", "mate")
                .unwrap();
            let (failed, failed_task) = s
                .create_remote_task("failed", "codex", parent, None, "failed", "mate")
                .unwrap();
            assert!(s
                .finish_remote_task(&completed_task, RemoteTaskOutcome::Completed, "finished")
                .unwrap());
            assert!(s
                .finish_remote_task(&failed_task, RemoteTaskOutcome::Failed, "failed")
                .unwrap());
            s.conn
                .execute_batch(
                    "ALTER TABLE remote_tasks DROP COLUMN terminal_outcome; PRAGMA user_version=19;",
                )
                .unwrap();
            (completed, completed_task, failed, failed_task)
        };

        let migrated = Store::open(&path).unwrap();
        assert_eq!(user_version(&migrated.conn).unwrap(), SCHEMA_VERSION);
        let completed_receipt = migrated.remote_task(&completed_task).unwrap().unwrap();
        let failed_receipt = migrated.remote_task(&failed_task).unwrap().unwrap();
        assert_eq!(completed_receipt.state, "completed");
        assert_eq!(failed_receipt.state, "failed");
        assert_eq!(completed_receipt.terminal_outcome, None);
        assert_eq!(failed_receipt.terminal_outcome, None);
        assert_eq!(migrated.thread(completed).unwrap().unwrap().status, "done");
        assert_eq!(migrated.thread(failed).unwrap().unwrap().status, "failed");
        assert_eq!(
            migrated.turn_outcomes(completed).unwrap()[0].result,
            "finished"
        );
        assert_eq!(migrated.turn_outcomes(failed).unwrap()[0].result, "failed");
        let completed_count = migrated.messages(completed, 0, 20).unwrap().len();
        let failed_count = migrated.messages(failed, 0, 20).unwrap().len();
        assert!(!migrated
            .finish_remote_task(&completed_task, RemoteTaskOutcome::Completed, "duplicate",)
            .unwrap());
        assert!(!migrated
            .finish_remote_task(&failed_task, RemoteTaskOutcome::Failed, "duplicate",)
            .unwrap());
        assert_eq!(
            migrated.messages(completed, 0, 20).unwrap().len(),
            completed_count
        );
        assert_eq!(
            migrated.messages(failed, 0, 20).unwrap().len(),
            failed_count
        );

        let (stopped, stopped_task) = migrated
            .create_remote_task("stopped", "codex", completed, None, "stop", "mate")
            .unwrap();
        assert!(migrated
            .finish_remote_task(&stopped_task, RemoteTaskOutcome::Stopped, "stopped")
            .unwrap());
        assert_eq!(
            migrated.remote_task(&stopped_task).unwrap().unwrap().state,
            "failed"
        );
        assert_eq!(
            migrated
                .remote_task(&stopped_task)
                .unwrap()
                .unwrap()
                .terminal_outcome
                .as_deref(),
            Some("stopped")
        );
        assert_eq!(
            migrated.turn_outcomes(stopped).unwrap()[0].result,
            "stopped"
        );
        drop(migrated);
        let _ = std::fs::remove_file(path);
    }

    #[test]
    fn direct_thinking_survives_the_reply_and_reopening_the_store() {
        let dir = tempfile::tempdir().unwrap();
        let db = dir.path().join("thought.db");
        let s = Store::open(&db).unwrap();
        let t = s.create_thread("Rail", "claude", None).unwrap();
        let thought = AgentEvent::Thinking {
            text: "Check the rail.".into(),
        };
        let answer = AgentEvent::Text {
            delta: "Ready.".into(),
            phase: None,
        };
        s.record_run_event_id("run-a", t, "claude", "d0", &thought)
            .unwrap();
        s.record_run_event_id("run-a", t, "claude", "d0", &answer)
            .unwrap();
        s.record_event(t, "claude", "d0", &thought).unwrap();
        // A member's work copied into a shared conversation stays private.
        assert!(s
            .keep_event_by(t, &thought, Some("mate:scout"))
            .unwrap()
            .is_none());
        drop(s);
        let rows = Store::open(&db).unwrap().messages(t, 0, 10).unwrap();
        let kinds: Vec<_> = rows
            .iter()
            .map(|m| (m.kind.as_str(), m.run_id.as_deref()))
            .collect();
        assert_eq!(
            kinds,
            [
                ("thinking", Some("run-a")),
                ("text", Some("run-a")),
                ("thinking", None)
            ]
        );
        assert_eq!(rows[0].body, crate::json_to_string(&thought).unwrap());
    }

    #[test]
    fn batched_text_events_keep_the_event_shape_and_order() {
        let s = Store::memory_db().unwrap();
        let thread = s.create_thread("t", "claude", None).unwrap();
        s.add_text_events(thread, &["first".into(), "second".into()])
            .unwrap();
        let rows = s.messages(thread, 0, 10).unwrap();
        assert_eq!(rows.len(), 2);
        assert_eq!(rows[0].body, r#"{"type":"text","delta":"first"}"#);
        assert_eq!(rows[1].body, r#"{"type":"text","delta":"second"}"#);
    }

    fn reply_rows(s: &Store, thread: i64) -> (usize, String) {
        let rows = s.messages(thread, 0, 10_000).unwrap();
        let text: Vec<_> = rows.iter().filter(|m| m.kind == "text").collect();
        let said = text
            .iter()
            .map(|m| crate::unread::text_of(&m.body))
            .collect();
        (text.len(), said)
    }

    /// 1057: 200 streamed deltas of one reply (single events and batches, with and without a run) are one stored row
    /// once the reply ends, holding their concatenation.
    #[test]
    fn a_streamed_reply_is_stored_as_one_row() {
        let s = Store::memory_db().unwrap();
        let deltas: Vec<String> = (0..200).map(|i| format!("d{i} ")).collect();
        let whole = deltas.concat();
        let text = |d: &String| AgentEvent::Text {
            delta: d.clone(),
            phase: None,
        };
        let ran = s.create_thread("run", "claude", None).unwrap();
        for d in &deltas[..100] {
            s.record_run_event_id("r", ran, "claude", "d0", &text(d))
                .unwrap();
        }
        for batch in deltas[100..].chunks(32) {
            s.add_run_text_events("r", ran, batch).unwrap();
        }
        let done = AgentEvent::Done {
            summary: String::new(),
        };
        s.record_run_event_id("r", ran, "claude", "d0", &done)
            .unwrap();
        assert_eq!(reply_rows(&s, ran), (1, whole.clone()));
        let bare = s.create_thread("bare", "claude", None).unwrap();
        for d in &deltas[..100] {
            s.record_event(bare, "claude", "d0", &text(d)).unwrap();
        }
        s.add_text_events(bare, &deltas[100..]).unwrap();
        s.record_event(bare, "claude", "d0", &done).unwrap();
        assert_eq!(reply_rows(&s, bare), (1, whole));
    }

    /// A reply's declared phase (Codex's `agentMessage.phase`, Claude's from its response's shape) is stored with its
    /// words, so a reloaded or synced thread tells narration from the answer as the live run did. The fold keeps it; a
    /// piece with no words declares the reply it ends (Claude learns it after the words); a piece that declares another
    /// phase than the reply before it starts a reply of its own even with nothing between (Codex's commentary message,
    /// then its answer); and each reply travels to the person's other computers as one message, phase and all.
    #[test]
    fn a_declared_phase_is_kept_by_the_fold_and_a_new_phase_starts_a_reply() {
        let s = Store::memory_db().unwrap();
        let t = s.create_thread("t", "codex", None).unwrap();
        let record = |json: &str| {
            let ev = crate::json_from_str::<AgentEvent>(json).unwrap();
            s.record_run_event_id("r", t, "codex", "d0", &ev).unwrap();
        };
        record(r#"{"type":"text","delta":"Let me check "}"#);
        record(r#"{"type":"text","delta":"the folder."}"#);
        record(r#"{"type":"text","delta":"","phase":"commentary"}"#);
        record(
            r#"{"type":"step","kind":"term","label":"Ran","target":"ls","status":"done","id":"c1"}"#,
        );
        record(r#"{"type":"text","delta":"Checking ","phase":"commentary"}"#);
        record(r#"{"type":"text","delta":"once more.","phase":"commentary"}"#);
        record(r#"{"type":"text","delta":"\n\nAll ","phase":"final_answer"}"#);
        record(r#"{"type":"text","delta":"done.","phase":"final_answer"}"#);
        record(r#"{"type":"done","summary":""}"#);
        let texts: Vec<serde_json::Value> = s
            .messages(t, 0, 100)
            .unwrap()
            .iter()
            .filter(|m| m.kind == "text")
            .map(|m| serde_json::from_str(&m.body).unwrap())
            .collect();
        assert_eq!(
            texts,
            [
                serde_json::json!({"type": "text", "delta": "Let me check the folder.", "phase": "commentary"}),
                serde_json::json!({"type": "text", "delta": "Checking once more.", "phase": "commentary"}),
                serde_json::json!({"type": "text", "delta": "\n\nAll done.", "phase": "final_answer"}),
            ]
        );
        let device = s.mem_device().unwrap();
        let travelled: Vec<String> = s
            .mem_ops_since(&device, 0)
            .unwrap()
            .into_iter()
            .filter(|o| o.kind == "msg" && o.body.contains("\"role\":\"agent\",\"kind\":\"text\""))
            .map(|o| o.body)
            .collect();
        assert_eq!(travelled.len(), 3, "one message per reply: {travelled:?}");
        for (body, phase) in travelled
            .iter()
            .zip(["commentary", "commentary", "final_answer"])
        {
            assert!(
                body.contains(&format!("\\\"phase\\\":\\\"{phase}\\\"")),
                "{body}"
            );
        }
    }

    #[test]
    fn adjacent_completion_marks_keep_two_replies_and_two_sync_messages() {
        let s = Store::memory_db().unwrap();
        let t = s.create_thread("t", "codex", None).unwrap();
        for (delta, phase) in [
            ("Looking.", None),
            ("", Some("commentary")),
            ("It is ", None),
            ("fixed.", None),
            ("", Some("final_answer")),
        ] {
            let e = serde_json::json!({"type":"text", "delta":delta, "phase":phase});
            s.record_run_event_id("r", t, "codex", "d0", &serde_json::from_value(e).unwrap())
                .unwrap();
        }
        s.record_run_event_id(
            "r",
            t,
            "codex",
            "d0",
            &AgentEvent::Done {
                summary: String::new(),
            },
        )
        .unwrap();
        let ops = s.mem_ops_since(&s.mem_device().unwrap(), 0).unwrap();
        let sent: Vec<_> = ops
            .iter()
            .filter(|o| o.kind == "msg" && o.body.contains("\"kind\":\"text\""))
            .collect();
        assert_eq!(sent.len(), 2);
        for (op, (words, phase)) in sent
            .iter()
            .zip([("Looking.", "commentary"), ("It is fixed.", "final_answer")])
        {
            assert!(
                op.body.contains(words) && op.body.contains(phase),
                "{}",
                op.body
            );
        }
        assert_eq!(s.last_answer(t).unwrap().as_deref(), Some("It is fixed."));
    }

    /// A reply's phase is the one its pieces declared, so words declaring another phase start a reply of their own even
    /// when undeclared words sit between them: commentary, undeclared words, then the answer are two replies, and the
    /// answer keeps its phase in the store and on the person's other computers.
    #[test]
    fn undeclared_words_never_join_two_declared_phases_into_one_reply() {
        let s = Store::memory_db().unwrap();
        let t = s.create_thread("t", "codex", None).unwrap();
        let record = |json: &str| {
            let ev = crate::json_from_str::<AgentEvent>(json).unwrap();
            s.record_run_event_id("r", t, "codex", "d0", &ev).unwrap();
        };
        record(r#"{"type":"text","delta":"A","phase":"commentary"}"#);
        record(r#"{"type":"text","delta":"B"}"#);
        record(r#"{"type":"text","delta":"C","phase":"final_answer"}"#);
        record(r#"{"type":"done","summary":""}"#);
        let texts: Vec<serde_json::Value> = s
            .messages(t, 0, 100)
            .unwrap()
            .iter()
            .filter(|m| m.kind == "text")
            .map(|m| serde_json::from_str(&m.body).unwrap())
            .collect();
        assert_eq!(
            texts,
            [
                serde_json::json!({"type": "text", "delta": "AB", "phase": "commentary"}),
                serde_json::json!({"type": "text", "delta": "C", "phase": "final_answer"}),
            ]
        );
        let device = s.mem_device().unwrap();
        let travelled: Vec<String> = s
            .mem_ops_since(&device, 0)
            .unwrap()
            .into_iter()
            .filter(|o| o.kind == "msg" && o.body.contains("\"role\":\"agent\",\"kind\":\"text\""))
            .map(|o| o.body)
            .collect();
        assert_eq!(travelled.len(), 2, "one message per reply: {travelled:?}");
        assert!(
            travelled[1].contains("\\\"phase\\\":\\\"final_answer\\\""),
            "{travelled:?}"
        );
    }

    /// A reply's uid is bound when its first row is written, so its live events can carry it while it streams. It is the
    /// uid of the one row the reply is folded into and of the `msg` operation that row travels as; the next reply gets
    /// its own.
    #[test]
    fn a_replys_uid_is_bound_with_its_first_row_and_survives_the_fold() {
        let s = Store::memory_db().unwrap();
        let t = s.create_thread("t", "claude", None).unwrap();
        let done = AgentEvent::Done {
            summary: String::new(),
        };
        assert_eq!(s.reply_uid(t).unwrap(), None, "no reply yet");
        let text = AgentEvent::Text {
            delta: "Hello ".into(),
            phase: None,
        };
        s.record_run_event_id("r", t, "claude", "d0", &text)
            .unwrap();
        let uid = s.reply_uid(t).unwrap().expect("bound with the first row");
        s.add_run_text_events("r", t, &["there, ".into(), "friend.".into()])
            .unwrap();
        assert_eq!(s.reply_uid(t).unwrap().as_deref(), Some(uid.as_str()));
        s.record_run_event_id("r", t, "claude", "d0", &done)
            .unwrap();
        let device = s.mem_device().unwrap();
        let travelled: Vec<String> = s
            .mem_ops_since(&device, 0)
            .unwrap()
            .into_iter()
            .filter(|o| o.kind == "msg" && o.body.contains("\"role\":\"agent\",\"kind\":\"text\""))
            .map(|o| o.uid)
            .collect();
        assert_eq!(
            travelled,
            std::slice::from_ref(&uid),
            "one operation, under the reply's uid"
        );
        let rows: Vec<(String, String)> = s
            .conn
            .prepare("SELECT uid, body FROM messages WHERE thread_id=?1 AND role='agent' AND kind='text'")
            .unwrap()
            .query_map([t], |r| Ok((r.get(0)?, r.get(1)?)))
            .unwrap()
            .collect::<rusqlite::Result<_>>()
            .unwrap();
        assert_eq!(rows.len(), 1, "folded into one row");
        assert_eq!(rows[0].0, uid, "the row keeps the reply's uid");
        s.add_run_text_events("r2", t, &["Next.".into()]).unwrap();
        let next = s.reply_uid(t).unwrap().expect("the next reply's");
        assert_ne!(next, uid);
        // An event that ends a reply comes before the log takes it: the words after it are a reply of their own.
        let u = s.create_thread("u", "claude", None).unwrap();
        s.add_run_text_events("r", u, &["Looking ".into(), "now.".into()])
            .unwrap();
        let one = s.reply_uid(u).unwrap().unwrap();
        let ended = AgentEvent::Error {
            message: "A tool failed.".into(),
        };
        s.record_run_event_id("r", u, "claude", "d0", &ended)
            .unwrap();
        s.add_run_text_events("r", u, &["Found ".into(), "it.".into()])
            .unwrap();
        let two = s.reply_uid(u).unwrap().unwrap();
        assert_ne!(one, two);
        s.record_run_event_id("r", u, "claude", "d0", &done)
            .unwrap();
        let thread = s.sync_uid("thread", &u.to_string()).unwrap();
        let replies: Vec<String> = s
            .mem_ops_since(&device, 0)
            .unwrap()
            .into_iter()
            .filter(|o| {
                o.kind == "msg"
                    && o.body.contains(&thread)
                    && o.body.contains("\"role\":\"agent\",\"kind\":\"text\"")
            })
            .map(|o| o.uid)
            .collect();
        assert_eq!(replies, [one, two]);
    }

    /// What a watcher is told as pieces are written: each uid with the words stamped with it, in the order first told.
    #[derive(Default)]
    struct Told(Vec<(String, String)>);

    impl Told {
        fn piece(&mut self, s: &Store, id: i64, d: &str) {
            let uid = s
                .reply_uid_of(id)
                .unwrap()
                .expect("a piece's reply has a uid");
            match self.0.iter_mut().find(|(u, _)| *u == uid) {
                Some((_, w)) => w.push_str(d),
                None => self.0.push((uid, d.into())),
            }
        }
    }

    /// Each text `msg` op the log holds: its uid and its words.
    fn logged_texts(s: &Store) -> Vec<(String, String)> {
        let device = s.mem_device().unwrap();
        s.mem_ops_since(&device, 0)
            .unwrap()
            .into_iter()
            .filter(|o| o.kind == "msg")
            .filter_map(|o| {
                let m: serde_json::Value = serde_json::from_str(&o.body).unwrap();
                match crate::json_from_str(m["body"].as_str()?).ok()? {
                    AgentEvent::Text { delta, .. } => Some((o.uid, delta)),
                    _ => None,
                }
            })
            .collect()
    }

    /// The thread's agent text rows as they are stored: each one's author and words.
    fn said_by(s: &Store, t: i64) -> Vec<(Option<String>, String)> {
        s.conn
            .prepare(
                "SELECT author, body FROM messages WHERE thread_id=?1 AND role='agent' AND kind='text' ORDER BY id",
            )
            .unwrap()
            .query_map([t], |r| {
                Ok((
                    r.get::<_, Option<String>>(0)?,
                    crate::unread::text_of(&r.get::<_, String>(1)?),
                ))
            })
            .unwrap()
            .map(Result::unwrap)
            .collect()
    }

    fn done() -> AgentEvent {
        AgentEvent::Done {
            summary: String::new(),
        }
    }

    fn says(d: &str) -> AgentEvent {
        AgentEvent::Text {
            delta: d.into(),
            phase: None,
        }
    }

    /// A run and a Pilot answering in a group (its rows have an author and no run) stream into one thread at once, their
    /// pieces interleaved, the Pilot's sometimes two in a row. The uid each piece's reply is stamped with when it is
    /// written (what a watcher is told) is one the log carries, with exactly the words stamped with it.
    #[test]
    fn interleaved_replies_of_two_writers_travel_under_the_uids_their_pieces_were_stamped_with() {
        let s = Store::memory_db().unwrap();
        let t = s.create_thread("t", "claude", None).unwrap();
        let mut told = Told::default();
        for (run, d) in [
            (true, "Alpha "),
            (false, "Wren "),
            (false, "here."),
            (true, "one."),
            (true, " More."),
            (false, " Again."),
        ] {
            let id = if run {
                s.add_run_text_events("run-a", t, &[d.to_string()]).unwrap()[0]
            } else {
                s.keep_event_by(t, &says(d), Some("mate:wren"))
                    .unwrap()
                    .unwrap()
            };
            told.piece(&s, id, d);
        }
        s.record_run_event_id("run-a", t, "claude", "d0", &done())
            .unwrap();
        s.keep_event_by(t, &done(), Some("mate:wren")).unwrap();
        let mut logged = logged_texts(&s);
        told.0.sort();
        logged.sort();
        assert_eq!(told.0, logged);
        assert_eq!(told.0.len(), 4, "Alpha, Wren here, one More, Again");
    }

    /// Two Pilots answer in one group thread with no run, their pieces interleaved; one of them ends. Each stretch of one
    /// Pilot's pieces is a reply of its own: no stored row holds both Pilots' words, and every uid a watcher was told
    /// travels with its own words.
    #[test]
    fn two_pilots_interleaved_keep_one_reply_each_through_the_fold() {
        let s = Store::memory_db().unwrap();
        let t = s.create_thread("t", "claude", None).unwrap();
        s.add_message(t, "user", "text", "go").unwrap();
        let mut told = Told::default();
        for (who, d) in [
            ("mate:ash", "Ash "),
            ("mate:ash", "and "),
            ("mate:birch", "Birch "),
            ("mate:ash", "one."),
            ("mate:birch", "two."),
            ("mate:birch", " Done."),
        ] {
            let id = s.keep_event_by(t, &says(d), Some(who)).unwrap().unwrap();
            told.piece(&s, id, d);
        }
        s.keep_event_by(t, &done(), Some("mate:ash")).unwrap();
        assert_eq!(
            said_by(&s, t),
            [
                (Some("mate:ash".into()), "Ash and ".into()),
                (Some("mate:birch".into()), "Birch ".into()),
                (Some("mate:ash".into()), "one.".into()),
                (Some("mate:birch".into()), "two. Done.".into()),
            ]
        );
        let mut logged = logged_texts(&s);
        told.0.sort();
        logged.sort();
        assert_eq!(told.0, logged);
    }

    /// A piece with neither run nor author (a Pilot's own chat: `keep_event`) written right after another writer's piece
    /// starts a reply of its own: it has a uid to be told, and the log carries its words under it.
    #[test]
    fn a_plain_piece_after_another_writers_piece_has_a_uid_of_its_own() {
        let s = Store::memory_db().unwrap();
        let t = s.create_thread("t", "claude", None).unwrap();
        let mut told = Told::default();
        let alpha = s
            .add_run_text_events("run-a", t, &["Alpha ".into()])
            .unwrap()[0];
        told.piece(&s, alpha, "Alpha ");
        for d in ["Plain ", "words."] {
            let id = s.keep_event(t, &says(d)).unwrap().unwrap();
            told.piece(&s, id, d);
        }
        s.keep_event(t, &done()).unwrap();
        let mut logged = logged_texts(&s);
        told.0.sort();
        logged.sort();
        assert_eq!(told.0, logged);
        assert_eq!(told.0.len(), 2);
    }

    /// The uid of the `msg` op that carries the row body `body`.
    fn op_uid_of(s: &Store, body: &str) -> String {
        let device = s.mem_device().unwrap();
        s.mem_ops_since(&device, 0)
            .unwrap()
            .into_iter()
            .filter(|o| o.kind == "msg")
            .find(|o| serde_json::from_str::<serde_json::Value>(&o.body).unwrap()["body"] == body)
            .expect("the log carries the row")
            .uid
    }

    /// A whole message a Pilot wrote as one row (not a streamed piece), then a streamed piece by the same Pilot: the piece
    /// starts a reply of its own. The uid the watcher is given for each is the one its op carries.
    #[test]
    fn a_piece_after_a_plain_row_of_its_writer_starts_a_reply() {
        let s = Store::memory_db().unwrap();
        let t = s.create_thread("t", "claude", None).unwrap();
        s.add_message(t, "user", "text", "go").unwrap();
        let p = s
            .add_message_by(t, "agent", "text", "A whole answer.", Some("mate:ash"))
            .unwrap();
        let told_p = s.message_uid(p).unwrap().expect("bound when written");
        let mut told = Told::default();
        for d in ["Ash ", "again."] {
            let id = s
                .keep_event_by(t, &says(d), Some("mate:ash"))
                .unwrap()
                .unwrap();
            told.piece(&s, id, d);
        }
        s.keep_event_by(t, &done(), Some("mate:ash")).unwrap();
        assert_eq!(op_uid_of(&s, "A whole answer."), told_p);
        let mut logged = logged_texts(&s);
        told.0.sort();
        logged.sort();
        assert_eq!(told.0, logged);
        assert!(!told.0.iter().any(|(u, _)| *u == told_p));
    }

    /// A whole message written right after its writer's streamed piece keeps the uid it was bound when written, when its
    /// author is written after it: it is no piece of that reply.
    #[test]
    fn a_plain_row_after_its_writers_piece_keeps_its_own_uid() {
        let s = Store::memory_db().unwrap();
        let t = s.create_thread("t", "claude", None).unwrap();
        s.add_message(t, "user", "text", "go").unwrap();
        let mut told = Told::default();
        let x = s
            .keep_event_by(t, &says("Ash "), Some("mate:ash"))
            .unwrap()
            .unwrap();
        told.piece(&s, x, "Ash ");
        let p = s
            .add_message_by(t, "agent", "text", "A whole answer.", None)
            .unwrap();
        let told_p = s.message_uid(p).unwrap().expect("bound when written");
        s.conn
            .execute("UPDATE messages SET author='mate:ash' WHERE id=?1", [p])
            .unwrap();
        assert_eq!(s.message_uid(p).unwrap(), Some(told_p.clone()));
        s.add_message(t, "user", "text", "thanks").unwrap();
        assert_eq!(op_uid_of(&s, "A whole answer."), told_p);
        let mut logged = logged_texts(&s);
        told.0.sort();
        logged.sort();
        assert_eq!(told.0, logged);
    }

    /// An older build left a stretch's pieces unbound (it bound a stretch's first piece whoever wrote the ones after it).
    /// When this build opens the store, each piece that starts a stretch by the one-reply rule is bound once, so a piece
    /// this build writes after it continues a reply with a uid, and the watcher and the log agree.
    #[test]
    fn a_piece_after_an_older_builds_unbound_piece_continues_a_reply_bound_on_open() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("store.db");
        let t = {
            let s = Store::open(&path).unwrap();
            let t = s.create_thread("t", "claude", None).unwrap();
            s.add_message(t, "user", "text", "go").unwrap();
            let y = s
                .keep_event_by(t, &says("Birch "), Some("mate:birch"))
                .unwrap()
                .unwrap();
            s.conn
                .execute("DELETE FROM sync_msg_uid WHERE msg_id=?1", [y])
                .unwrap();
            t
        };
        let s = Store::open(&path).unwrap();
        let mut told = Told::default();
        let y = s
            .conn
            .query_row(
                "SELECT MAX(id) FROM messages WHERE thread_id=?1",
                [t],
                |r| r.get::<_, i64>(0),
            )
            .unwrap();
        told.piece(&s, y, "Birch ");
        let x = s
            .keep_event_by(t, &says("here."), Some("mate:birch"))
            .unwrap()
            .unwrap();
        told.piece(&s, x, "here.");
        s.keep_event_by(t, &done(), Some("mate:birch")).unwrap();
        let mut logged = logged_texts(&s);
        told.0.sort();
        logged.sort();
        assert_eq!(told.0, logged);
        assert_eq!(told.0.len(), 1);
    }

    /// A store with `n` lines imported from past sessions.
    fn with_imported_lines(n: usize) -> Store {
        let s = Store::memory_db().unwrap();
        let session = crate::history_import::Session {
            key: "claude:past".into(),
            title: "Past session".into(),
            at: 1,
            lines: (0..n)
                .map(|i| crate::history_import::Line {
                    role: if i % 2 == 0 { "user" } else { "agent" },
                    at: 1,
                    text: format!("line {i}"),
                })
                .collect(),
            long_lines: 0,
        };
        assert!(s.import_session("claude", &session).unwrap());
        s
    }

    /// Imported lines never travel, so nothing waits for the log on their account: a streamed reply and the sweep after it
    /// cost the same steps over 1,000 imported lines and over 10,000.
    #[test]
    fn an_imported_history_costs_a_reply_and_its_sweep_nothing() {
        let cost = |n: usize| {
            let mut s = with_imported_lines(n);
            let t = s.create_thread("t", "claude", None).unwrap();
            s.add_message(t, "user", "text", "fix it").unwrap();
            let words: Vec<String> = ["Looking ", "at ", "the ", "lockfile."]
                .map(String::from)
                .into();
            steps(&mut s, |s| {
                s.add_run_text_events("run-1", t, &words).unwrap();
                s.add_message(t, "user", "text", "and the tests").unwrap();
            })
            .0
        };
        assert_eq!(
            cost(1_000),
            cost(10_000),
            "steps over 1,000 imported lines, then 10,000"
        );
    }

    /// An imported line binds no uid for the log (it never travels): it has a uid of its own from the start, which names
    /// it here. A store an older build left with such bindings gives each line its binding's uid and drops the binding
    /// when it opens.
    #[test]
    fn an_imported_line_has_a_uid_of_its_own_and_no_binding() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("store.db");
        let bound = |s: &Store| -> i64 {
            s.conn
                .query_row("SELECT COUNT(*) FROM sync_msg_uid", [], |r| r.get(0))
                .unwrap()
        };
        let unnamed = |s: &Store| -> i64 {
            s.conn
                .query_row("SELECT COUNT(*) FROM messages WHERE uid IS NULL", [], |r| {
                    r.get(0)
                })
                .unwrap()
        };
        let kept = {
            let s = Store::open(&path).unwrap();
            let session = crate::history_import::Session {
                key: "claude:past".into(),
                title: "Past session".into(),
                at: 1,
                lines: vec![
                    crate::history_import::Line {
                        role: "user",
                        at: 1,
                        text: "hello".into(),
                    },
                    crate::history_import::Line {
                        role: "agent",
                        at: 1,
                        text: "hi".into(),
                    },
                ],
                long_lines: 0,
            };
            assert!(s.import_session("claude", &session).unwrap());
            assert_eq!((bound(&s), unnamed(&s)), (0, 0), "as imported");
            let device = s.mem_device().unwrap();
            assert!(s
                .mem_ops_since(&device, 0)
                .unwrap()
                .iter()
                .all(|o| o.kind != "msg"));
            // As an older build left it: the lines with no uid and a binding each.
            s.conn
                .execute_batch(
                    "DROP TRIGGER imported_sealed;
                     INSERT INTO sync_msg_uid(msg_id,uid) SELECT id, uid FROM messages;
                     UPDATE messages SET uid=NULL;",
                )
                .unwrap();
            s.conn.execute_batch(IMPORTED_V43).unwrap();
            let kept: Vec<String> = s
                .conn
                .prepare("SELECT uid FROM sync_msg_uid ORDER BY msg_id")
                .unwrap()
                .query_map([], |r| r.get(0))
                .unwrap()
                .map(Result::unwrap)
                .collect();
            kept
        };
        let s = Store::open(&path).unwrap();
        assert_eq!((bound(&s), unnamed(&s)), (0, 0), "after the open");
        let now: Vec<String> = s
            .conn
            .prepare("SELECT uid FROM messages ORDER BY id")
            .unwrap()
            .query_map([], |r| r.get(0))
            .unwrap()
            .map(Result::unwrap)
            .collect();
        assert_eq!(now, kept, "each line keeps the uid it was bound");
        assert!(
            s.conn
                .execute("UPDATE messages SET body='changed'", [])
                .is_err(),
            "the lines stay sealed"
        );
    }

    /// The row a "hand off again" writes (`context_handoff_again`, an agent row of its own kind) is a row like any
    /// other: it ends the reply streaming before it, which is folded and logged under its uid, it has a uid of its own,
    /// and a piece after it starts a new reply.
    #[test]
    fn a_handoff_again_row_ends_the_reply_before_it_and_travels_under_its_own_uid() {
        let s = Store::memory_db().unwrap();
        let t = s.create_thread("t", "claude", None).unwrap();
        s.add_message(t, "user", "text", "go").unwrap();
        let mut told = Told::default();
        for d in ["Ash ", "and "] {
            let id = s.add_run_text_events("run-a", t, &[d.into()]).unwrap()[0];
            told.piece(&s, id, d);
        }
        let h = s.context_handoff_again(t, "run-a").unwrap();
        let id = s
            .add_run_text_events("run-a", t, &["Birch.".into()])
            .unwrap()[0];
        told.piece(&s, id, "Birch.");
        s.keep_event(t, &done()).unwrap();
        assert_eq!(
            said_by(&s, t),
            [(None, "Ash and ".into()), (None, "Birch.".into())]
        );
        let mut logged = logged_texts(&s);
        told.0.sort();
        logged.sort();
        assert_eq!(told.0, logged);
        assert_eq!(told.0.len(), 2);
        let own = s.message_uid(h).unwrap().expect("its own uid");
        assert!(!told.0.iter().any(|(u, _)| *u == own));
        let device = s.mem_device().unwrap();
        let ops = s.mem_ops_since(&device, 0).unwrap();
        assert!(ops.iter().any(|o| o.kind == "msg" && o.uid == own));
    }

    /// A Pilot's piece is written with its author in one commit: nothing reads it, or binds its uid, as a row with no
    /// author.
    #[test]
    fn a_pilots_piece_and_its_author_are_written_in_one_commit() {
        use std::sync::atomic::{AtomicU64, Ordering};
        let mut s = Store::memory_db().unwrap();
        let t = s.create_thread("t", "claude", None).unwrap();
        s.add_run_text_events("run-a", t, &["Alpha ".into()])
            .unwrap();
        let commits = std::sync::Arc::new(AtomicU64::new(0));
        let counted = commits.clone();
        s.conn
            .commit_hook(Some(move || {
                counted.fetch_add(1, Ordering::Relaxed);
                false
            }))
            .unwrap();
        let id = s
            .keep_event_by(t, &says("Wren "), Some("mate:wren"))
            .unwrap()
            .unwrap();
        s.conn.commit_hook(None::<fn() -> bool>).unwrap();
        assert_eq!(commits.load(Ordering::Relaxed), 1);
        assert_eq!(
            said_by(&s, t).last(),
            Some(&(Some("mate:wren".into()), "Wren ".into()))
        );
        assert!(
            s.message_uid(id).unwrap().is_some(),
            "its reply's first row"
        );
    }

    /// The plan SQLite picks for `sql`, one detail line per step, every parameter null.
    fn plan(s: &Store, sql: &str) -> String {
        let mut st = s
            .conn
            .prepare(&format!("EXPLAIN QUERY PLAN {sql}"))
            .unwrap();
        let args = vec![rusqlite::types::Value::Null; st.parameter_count()];
        st.query_map(rusqlite::params_from_iter(args), |r| r.get::<_, String>(3))
            .unwrap()
            .map(Result::unwrap)
            .collect::<Vec<_>>()
            .join("\n")
    }

    /// Trigger `name`'s condition as a query of its own, each `NEW.<column>` a parameter: what the trigger reads per row.
    fn trigger_when(s: &Store, name: &str) -> String {
        let sql: String = s
            .conn
            .query_row(
                "SELECT sql FROM sqlite_master WHERE type='trigger' AND name=?1",
                [name],
                |r| r.get(0),
            )
            .unwrap();
        let when = sql.split_once("\nWHEN ").unwrap().1;
        let when = when.split_once("\nBEGIN").unwrap().0;
        format!("SELECT {}", when.replace("NEW.", ":new_"))
    }

    /// Steps SQLite runs for `f` (its progress handler counts them): what the statements cost, not the clock.
    fn steps<T>(s: &mut Store, f: impl FnOnce(&Store) -> T) -> (u64, T) {
        use std::sync::atomic::{AtomicU64, Ordering};
        let n = std::sync::Arc::new(AtomicU64::new(0));
        let counted = n.clone();
        s.conn
            .progress_handler(
                1,
                Some(move || {
                    counted.fetch_add(1, Ordering::Relaxed);
                    false
                }),
            )
            .unwrap();
        let out = f(s);
        s.conn.progress_handler(1, None::<fn() -> bool>).unwrap();
        (n.load(Ordering::Relaxed), out)
    }

    #[test]
    fn a_room_preview_does_not_rescan_all_steps_for_each_new_message() {
        let mut s = Store::memory_db().unwrap();
        let t = s.create_thread("preview", "claude", None).unwrap();
        s.add_message(t, "user", "text", "Keep this preview")
            .unwrap();
        let insert = |s: &Store| {
            s.conn.execute("INSERT INTO messages(thread_id,role,kind,body,created_at,uid) VALUES(?1,'agent','step','{}',1,lower(hex(randomblob(16))))", [t]).unwrap();
        };
        let preview = |s: &Store| {
            s.conn.query_row("SELECT last_preview FROM room_summary WHERE room_uid=(SELECT room_uid FROM rooms WHERE thread_id=?1)", [t], |r| r.get::<_, String>(0)).unwrap()
        };
        insert(&s);
        let small = steps(&mut s, insert).0;
        for _ in 0..256 {
            insert(&s);
        }
        let large = steps(&mut s, insert).0;
        assert_eq!(preview(&s), "Keep this preview");
        s.add_message(t, "user", "text", "New preview").unwrap();
        assert_eq!(preview(&s), "New preview");
        assert_eq!(
            small, large,
            "steps between text rows must not increase the next insert's cost"
        );
    }

    /// A store holding `n` run rows of another thread, each logged, as a store some months old holds them.
    fn with_run_rows(n: i64) -> Store {
        let s = Store::memory_db().unwrap();
        let other = s.create_thread("other", "claude", None).unwrap();
        s.conn
            .execute_batch(&format!(
                "WITH RECURSIVE k(i) AS (SELECT 1 UNION ALL SELECT i+1 FROM k WHERE i<{n})
                 INSERT INTO messages(thread_id,role,kind,body,created_at,uid)
                 SELECT {other},'agent','step','{{}}',1,lower(hex(randomblob(16))) FROM k;
                 INSERT INTO run_messages(run_id,thread_id,msg_id)
                 SELECT 'old-'||(id/50),thread_id,id FROM messages WHERE thread_id={other};"
            ))
            .unwrap();
        s
    }

    /// Every statement that finds a row's run by the row's id finds it through `run_messages_msg`. With no index on
    /// `msg_id` each such lookup read the whole table: once per streamed piece in the binding triggers, once per piece of
    /// the reply in `reply_uid_of`, twice per piece in the sweep's fold. The sweep now finds its replies through their
    /// bindings and reads no message it does not fold.
    #[test]
    fn a_rows_run_is_found_through_an_index_on_its_id() {
        let s = Store::memory_db().unwrap();
        let by_id = "USING COVERING INDEX run_messages_msg (msg_id=?)";
        for (what, sql) in [
            (
                "what a reply is",
                concat!("SELECT ", crate::memlayers::oplog::continues!("?1")).to_string(),
            ),
            (
                "the binding trigger",
                trigger_when(&s, "messages_reply_start"),
            ),
            ("reply_uid_of", REPLY_UID_OF.to_string()),
        ] {
            let p = plan(&s, &sql);
            // Changed contract: a reply's phase is looked up past its undeclared pieces, which finds their runs too, so
            // the count of lookups is no longer two. What this guards is unchanged: each one goes through the index.
            let runs = p
                .lines()
                .filter(|l| l.starts_with("SEARCH r ") || l.starts_with("SCAN r"))
                .count();
            assert!(runs >= 2, "{what}:\n{p}");
            assert_eq!(p.matches(by_id).count(), runs, "{what}:\n{p}");
            assert!(!p.lines().any(|l| l == "SCAN r"), "{what}:\n{p}");
        }
        let p = plan(&s, WAITING_REPLIES);
        assert!(
            p.contains("SCAN b") && p.contains("SEARCH m USING INTEGER PRIMARY KEY"),
            "the sweep reads messages by their bindings:\n{p}"
        );
        // Control: with the index gone the same plan finds no run by its row's id (it reads the primary key's index
        // whole, from the first run on), so the checks above can fail.
        s.conn.execute_batch("DROP INDEX run_messages_msg").unwrap();
        let p = plan(&s, REPLY_UID_OF);
        assert!(!p.contains("(msg_id=?)"), "{p}");
    }

    /// Writing a batch of a streamed reply, and finding the uid a watcher is told for it, cost the same steps in a store
    /// holding 1,000 run rows of other threads as in one holding 50,000.
    #[test]
    fn a_streamed_batch_and_its_uid_cost_the_same_however_many_runs_the_store_holds() {
        let cost = |n: i64| {
            let mut s = with_run_rows(n);
            let t = s.create_thread("t", "claude", None).unwrap();
            s.add_message(t, "user", "text", "fix it").unwrap();
            let words: Vec<String> = ["Looking ", "at ", "the ", "lockfile."]
                .map(String::from)
                .into();
            s.add_run_text_events("run-1", t, &words).unwrap();
            let (write, ids) = steps(&mut s, |s| {
                s.add_run_text_events("run-1", t, &words).unwrap()
            });
            let (find, uid) = steps(&mut s, |s| s.reply_uid_of(*ids.last().unwrap()).unwrap());
            assert!(uid.is_some());
            (write, find)
        };
        let (small, large) = (cost(1_000), cost(50_000));
        assert_eq!(
            small, large,
            "(write, find) steps over 1,000 run rows, then over 50,000"
        );
    }

    /// Each batch of a long reply costs the same steps: the tenth and the hundredth write the same and find their uid the
    /// same, so a reply of k batches costs k times one batch, not k squared (the uid is read off the reply's binding, not
    /// by walking back over its pieces).
    #[test]
    fn each_batch_of_a_long_reply_costs_the_same() {
        let mut s = with_run_rows(1_000);
        let t = s.create_thread("t", "claude", None).unwrap();
        s.add_message(t, "user", "text", "fix it").unwrap();
        let words: Vec<String> = ["Looking ", "at ", "the ", "lockfile."]
            .map(String::from)
            .into();
        let mut costs = vec![];
        for _ in 0..100 {
            let (write, ids) = steps(&mut s, |s| {
                s.add_run_text_events("run-1", t, &words).unwrap()
            });
            let (find, uid) = steps(&mut s, |s| s.reply_uid_of(*ids.last().unwrap()).unwrap());
            assert!(uid.is_some());
            costs.push((write, find));
        }
        assert_eq!(
            costs[9], costs[99],
            "(write, find) steps of the 10th batch, then of the 100th"
        );
    }

    /// Message ids are one sequence for every thread, so a reply's rows may have another thread's between them. The fold
    /// carries only its own reply's uid onto the kept row: a reply whose first row has none (written before uids were
    /// bound) never takes the other thread's, which stays with the message its live events named.
    #[test]
    fn a_fold_never_takes_another_threads_uid() {
        let s = Store::memory_db().unwrap();
        let (a, b) = (
            s.create_thread("a", "claude", None).unwrap(),
            s.create_thread("b", "claude", None).unwrap(),
        );
        let done = AgentEvent::Done {
            summary: String::new(),
        };
        let first = s.add_run_text_events("ra", a, &["One ".into()]).unwrap()[0];
        // A row from before uids were bound as they are written.
        s.conn
            .execute("DELETE FROM sync_msg_uid WHERE msg_id=?1", [first])
            .unwrap();
        s.add_run_text_events("rb", b, &["Bee ".into()]).unwrap();
        let bee = s.reply_uid(b).unwrap().expect("b's reply is bound");
        s.add_run_text_events("ra", a, &["two.".into()]).unwrap();
        s.record_run_event_id("ra", a, "claude", "d0", &done)
            .unwrap();
        // The sync offers what is written so far before b's reply ends.
        let device = s.mem_device().unwrap();
        s.mem_ops_since(&device, 0).unwrap();
        s.add_run_text_events("rb", b, &["hive.".into()]).unwrap();
        s.record_run_event_id("rb", b, "claude", "d0", &done)
            .unwrap();
        let ops = s.mem_ops_since(&device, 0).unwrap();
        let reply = |t: i64| -> Vec<String> {
            let thread = s.sync_uid("thread", &t.to_string()).unwrap();
            ops.iter()
                .filter(|o| {
                    o.kind == "msg"
                        && o.body.contains(&thread)
                        && o.body.contains("\"role\":\"agent\",\"kind\":\"text\"")
                })
                .map(|o| o.uid.clone())
                .collect()
        };
        assert_eq!(
            reply(b),
            std::slice::from_ref(&bee),
            "b's reply travels under its own uid"
        );
        // Changed contract (one reply rule): a's pieces from before uids were bound are in no reply (no bound row starts
        // one), so they are left as they were written and travel that way; neither takes b's uid.
        let mine = reply(a);
        assert_eq!(mine.len(), 2);
        assert!(!mine.contains(&bee), "a's pieces never took b's");
    }

    /// A person's message written while a run's reply streams ends that reply there. The pieces before it are folded
    /// into one row under the uid bound with the first, before the log takes them; the pieces after it are a reply of
    /// their own. Search finds each once, whether it indexed mid-reply or not.
    #[test]
    fn a_reply_a_persons_message_ended_travels_as_one_message() {
        let done = AgentEvent::Done {
            summary: String::new(),
        };
        for index_between in [false, true] {
            let dir = tempfile::tempdir().unwrap();
            let s = Store::open(dir.path().join("sequence.db")).unwrap();
            let t = s.create_thread("t", "claude", None).unwrap();
            s.add_run_text_events("r", t, &["Reading ".into()]).unwrap();
            if index_between {
                s.index_messages().unwrap();
            }
            s.add_run_text_events("r", t, &["it.".into()]).unwrap();
            let before = s.reply_uid(t).unwrap().unwrap();
            s.add_message(t, "user", "text", "use the v2 API instead")
                .unwrap();
            if index_between {
                s.index_messages().unwrap();
            }
            s.add_run_text_events("r", t, &["Using ".into(), "v2.".into()])
                .unwrap();
            let after = s.reply_uid(t).unwrap().unwrap();
            s.record_run_event_id("r", t, "claude", "d0", &done)
                .unwrap();
            let device = s.mem_device().unwrap();
            let travelled: Vec<String> = s
                .mem_ops_since(&device, 0)
                .unwrap()
                .into_iter()
                .filter(|o| {
                    o.kind == "msg" && o.body.contains("\"role\":\"agent\",\"kind\":\"text\"")
                })
                .map(|o| o.uid)
                .collect();
            assert_eq!(travelled, [before, after], "index_between={index_between}");
            let replies = s
                .messages(t, 0, 100)
                .unwrap()
                .into_iter()
                .filter(|m| m.role == "agent" && m.kind == "text")
                .count();
            assert_eq!(replies, 2, "index_between={index_between}");
            while s.index_messages().unwrap() {}
            let mut docs: Vec<String> = s
                .conn
                .prepare("SELECT body FROM search_docs WHERE kind='message' AND thread_id=?1 AND role<>'user'")
                .unwrap()
                .query_map([t], |r| r.get(0))
                .unwrap()
                .collect::<rusqlite::Result<_>>()
                .unwrap();
            docs.sort();
            assert_eq!(
                docs,
                ["Reading it.", "Using v2."],
                "index_between={index_between}"
            );
        }
    }

    /// Every row a run writes here has its uid as it is written (a streamed reply's rows the reply's), so its live event
    /// can carry it; the row travels under that uid.
    #[test]
    fn a_row_has_the_uid_it_travels_under_when_it_is_written() {
        use crate::event::{StepKind, StepStatus};
        let s = Store::memory_db().unwrap();
        let t = s.create_thread("t", "claude", None).unwrap();
        let ids = s
            .add_run_text_events("r", t, &["Reading ".into(), "it.".into()])
            .unwrap();
        let reply = s.reply_uid(t).unwrap().unwrap();
        assert_eq!(
            s.message_uid(ids[0]).unwrap().as_deref(),
            Some(reply.as_str())
        );
        assert_eq!(
            s.message_uid(ids[1]).unwrap(),
            None,
            "a later piece is the reply's"
        );
        let step = AgentEvent::Step {
            kind: StepKind::Read,
            label: "Read".into(),
            target: "src/form.tsx".into(),
            status: StepStatus::Done,
            id: Some("toolu_1".into()),
            detail: None,
            added: None,
            removed: None,
            patch: None,
            exit_code: None,
            output_hash: None,
            duration_ms: None,
            place: None,
            output: None,
            output_bytes: None,
            tool: None,
        };
        let row = s
            .record_run_event_id("r", t, "claude", "d0", &step)
            .unwrap()
            .unwrap();
        let written = s
            .message_uid(row)
            .unwrap()
            .expect("the step's uid as it is written");
        let device = s.mem_device().unwrap();
        let travelled: Vec<String> = s
            .mem_ops_since(&device, 0)
            .unwrap()
            .into_iter()
            .filter(|o| o.kind == "msg")
            .map(|o| o.uid)
            .collect();
        assert_eq!(travelled, [reply, written]);
    }

    /// A thread's rows say which turn wrote them, so a reader keys a turn's work on its id and not on where its rows
    /// fall: the page reads carry each row's run, a row no run wrote (a thread tool's, an older writer's) has none, and
    /// a step keeps the agent's own call id in its body.
    #[test]
    fn each_thread_row_says_which_turn_wrote_it() {
        use crate::event::{StepKind, StepStatus};
        let s = Store::memory_db().unwrap();
        let t = s.create_thread("Form fix", "claude", None).unwrap();
        let read = |id: &str| AgentEvent::Step {
            kind: StepKind::Read,
            label: "Read".into(),
            target: "src/form.tsx".into(),
            status: StepStatus::Done,
            id: Some(id.into()),
            detail: None,
            added: None,
            removed: None,
            patch: None,
            exit_code: None,
            output_hash: None,
            duration_ms: None,
            place: None,
            output: None,
            output_bytes: None,
            tool: None,
        };
        let prompt = s
            .add_run_message("run-1", t, "user", "text", "Keep the email")
            .unwrap();
        s.record_run_event_id("run-1", t, "claude", "d0", &read("toolu_1"))
            .unwrap();
        s.add_message(
            t,
            "system",
            "activity",
            r#"{"type":"activity","tool":"memory","text":"looked up memory"}"#,
        )
        .unwrap();
        s.record_run_event_id("run-2", t, "claude", "d0", &read("toolu_2"))
            .unwrap();
        s.record_event(t, "claude", "d0", &read("toolu_3")).unwrap();
        let runs = |rows: &[Message]| rows.iter().map(|m| m.run_id.clone()).collect::<Vec<_>>();
        let run = |r: &str| Some(r.to_string());
        let want = [run("run-1"), run("run-1"), None, run("run-2"), None];
        let all = s.messages(t, 0, 100).unwrap();
        assert_eq!(runs(&all), want, "the newest page");
        assert_eq!(
            runs(&s.messages(t, prompt, 100).unwrap()),
            want[1..],
            "paged forward"
        );
        assert_eq!(
            runs(&s.messages_before(t, all[4].id, 100).unwrap()),
            want[..4],
            "the page before"
        );
        let body: Value = serde_json::from_str(&all[1].body).unwrap();
        assert_eq!(body["id"], "toolu_1", "the step names the agent's call");
        // On the wire (`thread_messages`): `run_id` beside the row, left out when no run wrote it.
        assert_eq!(serde_json::to_value(&all[1]).unwrap()["run_id"], "run-1");
        assert!(serde_json::to_value(&all[2])
            .unwrap()
            .get("run_id")
            .is_none());
    }

    /// 1057: a thread stored the old way (one row per delta, by a build that bound no uid as it wrote) is not rewritten
    /// and still reads back the same text.
    #[test]
    fn a_reply_stored_one_row_per_delta_still_reads_the_same() {
        let s = Store::memory_db().unwrap();
        let t = s.create_thread("old", "claude", None).unwrap();
        let mut whole = String::new();
        for i in 0..200 {
            let delta = format!("d{i} ");
            whole.push_str(&delta);
            let body = crate::json_to_string(&AgentEvent::Text { delta, phase: None }).unwrap();
            s.add_message(t, "agent", "text", &body).unwrap();
        }
        // Changed contract (one reply rule): rows this build writes start a reply at their first row, and the sweep folds
        // a reply once another row ends it. Rows written the old way bound no uid; that is what makes them old.
        s.conn
            .execute(
                "DELETE FROM sync_msg_uid WHERE msg_id IN (SELECT id FROM messages WHERE thread_id=?1)",
                [t],
            )
            .unwrap();
        s.add_message(t, "agent", "done", "{}").unwrap();
        assert_eq!(reply_rows(&s, t), (200, whole));
    }

    /// T52: a thread's Files tab lists what it made (each artifact once, newest first, who and when) and its project's
    /// other threads' outputs as earlier ones; another project's stay out.
    #[test]
    fn a_threads_outputs_list_newest_first_with_earlier_threads_of_its_project() {
        let s = Store::memory_db().unwrap();
        let here = s
            .create_thread_as("Signup", "claude", None, "chat", Some("C:/site"))
            .unwrap();
        let other = s
            .create_thread_as("Pricing", "codex", None, "chat", Some("C:/site"))
            .unwrap();
        let elsewhere = s
            .create_thread_as("Blog", "claude", None, "chat", Some("C:/blog"))
            .unwrap();
        s.add_artifact(here, "form", "Form", "", "html", "html", "<form>")
            .unwrap();
        s.add_artifact(here, "hero", "Hero", "assets/hero.png", "file", "png", "")
            .unwrap();
        s.add_artifact(here, "form", "Form", "", "html", "html", "<form v2>")
            .unwrap();
        s.add_artifact(
            other, "tiers", "Tiers", "", "markdown", "markdown", "# Tiers",
        )
        .unwrap();
        s.add_artifact(
            elsewhere, "post", "Post", "", "markdown", "markdown", "# Post",
        )
        .unwrap();
        let o = s.thread_outputs(here).unwrap();
        let names: Vec<&str> = o.here.iter().map(|x| x.title.as_str()).collect();
        assert_eq!(
            names,
            ["Form", "Hero"],
            "both outputs, newest first, each once"
        );
        assert!(o
            .here
            .iter()
            .all(|x| x.by == "claude" && x.at > 0 && x.thread_id == here));
        let earlier: Vec<(&str, &str, &str)> = o
            .earlier
            .iter()
            .map(|x| (x.title.as_str(), x.thread_title.as_str(), x.by.as_str()))
            .collect();
        assert_eq!(
            earlier,
            [("Tiers", "Pricing", "codex")],
            "the project's other thread, not another project's"
        );
    }

    /// The library lists every thread's artifacts, each once at its newest version, newest first, with who made it,
    /// its kind and language, and the start of its text; past `limit` it stops.
    #[test]
    fn the_library_lists_every_threads_artifacts_once_newest_first() {
        let s = Store::memory_db().unwrap();
        let site = s
            .create_thread_as("Signup", "claude", None, "chat", Some("C:/site"))
            .unwrap();
        let blog = s
            .create_thread_as("Blog", "codex", None, "chat", Some("C:/blog"))
            .unwrap();
        s.add_artifact(site, "form", "Form", "", "html", "html", "<form>")
            .unwrap();
        s.add_artifact(blog, "post", "Post", "", "markdown", "markdown", "# Post")
            .unwrap();
        s.add_artifact(site, "form", "Form", "", "html", "html", "<form v2>")
            .unwrap();
        let long = "x".repeat(crate::artifacts::OUTPUT_PEEK * 3);
        s.add_artifact(blog, "data", "Data", "", "code", "csv", &long)
            .unwrap();
        let all = s.outputs(10).unwrap();
        let got: Vec<(&str, &str, i64, &str, &str)> = all
            .iter()
            .map(|o| {
                (
                    o.title.as_str(),
                    o.thread_title.as_str(),
                    o.version,
                    o.by.as_str(),
                    o.language.as_str(),
                )
            })
            .collect();
        assert_eq!(
            got,
            [
                ("Data", "Blog", 1, "codex", "csv"),
                ("Form", "Signup", 2, "claude", "html"),
                ("Post", "Blog", 1, "codex", "markdown"),
            ],
            "every thread's, each once at its newest version, newest first"
        );
        assert_eq!(all[1].peek, "<form v2>", "the newest version's text");
        assert_eq!(
            all[0].peek.len(),
            crate::artifacts::OUTPUT_PEEK,
            "a long text's start only"
        );
        assert!(all.iter().all(|o| o.at > 0 && !o.kind.is_empty()));
        assert_eq!(s.outputs(2).unwrap().len(), 2, "no more than asked");
    }

    /// The library is what a turn put in front of the person: a page, a document, a drawing, what it published. A
    /// source file it wrote or edited is a change (Files changed lists it), so it stays out, rows already stored
    /// included, and takes none of the library's places. The thread's Files tab still lists it.
    #[test]
    fn the_library_keeps_edited_source_files_out() {
        let s = Store::memory_db().unwrap();
        let t = s
            .create_thread_as("Hover policy", "claude", None, "chat", Some("C:/sim"))
            .unwrap();
        let write = |path: &str, content: &str| {
            let ev = crate::artifacts::artifact_event(path, content);
            s.record_event(t, "claude", "d1", &ev).unwrap();
        };
        write("C:/sim/report.html", "<h1>Run</h1>");
        write("C:/sim/notes.md", "# Notes");
        write("C:/sim/Flow.SVG", "<svg/>");
        let table = crate::artifacts::publish(None, Some("Results"), "csv", "a,b\n1,2").unwrap();
        s.record_event(t, "claude", "d1", &table.event()).unwrap();
        for f in [
            "ppo.py",
            "env.py",
            "src/main.rs",
            "web/app.tsx",
            "Cargo.toml",
            "data.json",
            "Cargo.lock",
        ] {
            write(&format!("C:/sim/{f}"), "x = 1");
        }
        for i in 0..250 {
            write(&format!("C:/sim/parts/part{i}.py"), "x = 1");
        }
        let shown: Vec<String> = s
            .outputs(200)
            .unwrap()
            .into_iter()
            .map(|o| o.title)
            .collect();
        assert_eq!(
            shown,
            ["Results", "Flow", "notes", "report"],
            "newest first"
        );
        assert!(
            s.thread_outputs(t)
                .unwrap()
                .here
                .iter()
                .any(|o| o.path == "C:/sim/ppo.py"),
            "the thread's own Files tab keeps the edit"
        );
    }

    /// An agent may publish under an id that a file it later writes also has as its key: the write is the key's newest
    /// row, and still the library shows the published version, not nothing.
    #[test]
    fn a_written_file_never_hides_what_was_published_under_its_name() {
        let s = Store::memory_db().unwrap();
        let t = s
            .create_thread_as("Data", "claude", None, "chat", Some("C:/sim"))
            .unwrap();
        let data = crate::artifacts::publish(Some("data.json"), Some("Data"), "json", "{\"a\":1}")
            .unwrap();
        s.record_event(t, "claude", "d1", &data.event()).unwrap();
        let edit = crate::artifacts::artifact_event("data.json", "{\"a\":2}");
        s.record_event(t, "claude", "d1", &edit).unwrap();
        let shown: Vec<(String, i64, String)> = s
            .outputs(200)
            .unwrap()
            .into_iter()
            .map(|o| (o.title, o.version, o.peek))
            .collect();
        assert_eq!(shown, [("Data".to_string(), 1, "{\"a\":1}".to_string())]);
    }

    /// A written picture is something to look at: every picture extension, in any case and with either slash, is in
    /// the library. A name that only contains one (`image.png.ts`, `svg_tools.py`) is code.
    #[test]
    fn the_library_keeps_written_pictures_by_their_extension() {
        let s = Store::memory_db().unwrap();
        let t = s
            .create_thread_as("Shots", "claude", None, "chat", Some("C:/sim"))
            .unwrap();
        let pictures = [
            "C:/sim/a.svg",
            "C:\\sim\\shots\\b.PNG",
            "C:/sim/c.jpg",
            "C:\\sim\\d.JpEg",
            "C:/sim/e.gif",
            "C:/sim/f.WEBP",
            "C:/sim/g.avif",
        ];
        for p in pictures {
            s.record_event(t, "claude", "d1", &crate::artifacts::artifact_event(p, "x"))
                .unwrap();
        }
        for p in ["C:/sim/image.png.ts", "C:\\sim\\svg_tools.py", "C:/sim/png"] {
            s.record_event(t, "claude", "d1", &crate::artifacts::artifact_event(p, "x"))
                .unwrap();
        }
        let mut shown: Vec<String> = s.outputs(200).unwrap().into_iter().map(|o| o.key).collect();
        shown.sort();
        let mut want: Vec<String> = pictures.iter().map(|p| p.to_string()).collect();
        want.sort();
        assert_eq!(shown, want);
    }

    /// Outputs read "model-factory, Anthropic" when a Devin run on a thread started on Claude made it: an output is
    /// by the agent its turn ran on (the turn's "who" marker), not the thread's first agent. Control: a later turn on
    /// the thread's own agent (no marker) is by that agent.
    #[test]
    fn an_output_is_by_the_agent_its_turn_ran_on() {
        let s = Store::memory_db().unwrap();
        let t = s
            .create_thread_as("Research", "claude", None, "chat", Some("C:/factory"))
            .unwrap();
        let tick = || std::thread::sleep(std::time::Duration::from_millis(3));
        let turn = |prompt: &str, who: Option<&str>| {
            tick();
            s.add_message(t, "user", "text", prompt).unwrap();
            if let Some(agent) = who {
                let body = serde_json::json!({ "type": "who", "agent": agent }).to_string();
                s.add_message(t, "agent", "who", &body).unwrap();
            }
            tick();
        };
        turn("Write the research page.", Some("devin"));
        s.add_artifact(t, "page", "model-factory", "", "html", "html", "<h1>")
            .unwrap();
        turn("Now the notes.", None);
        s.add_artifact(t, "notes", "Notes", "", "markdown", "markdown", "# N")
            .unwrap();
        let o = s.thread_outputs(t).unwrap();
        let by: Vec<(&str, &str)> = o
            .here
            .iter()
            .map(|x| (x.title.as_str(), x.by.as_str()))
            .collect();
        assert_eq!(by, [("Notes", "claude"), ("model-factory", "devin")]);
    }

    #[test]
    fn run_proof_snapshot_is_associated_and_artifact_dedupe_is_many_to_many() {
        let s = Store::memory_db().unwrap();
        let thread = s.create_thread("shared", "claude", None).unwrap();
        let input = s
            .add_message(thread, "user", "text", "do the work")
            .unwrap();
        s.associate_run_message("run-a", thread, input).unwrap();
        s.associate_run_message("run-b", thread, input).unwrap();

        let legacy = s
            .add_message(thread, "agent", "text", "unattributed legacy")
            .unwrap();
        let a_ids = s
            .add_run_text_events("run-a", thread, &["A".into(), "A2".into()])
            .unwrap();
        let a = a_ids[0];
        let a2 = a_ids[1];
        let b = s
            .record_run_event_id(
                "run-b",
                thread,
                "claude",
                "d0",
                &AgentEvent::Text {
                    delta: "B".into(),
                    phase: None,
                },
            )
            .unwrap()
            .unwrap();
        assert_ne!(a, b);
        s.add_step_proof(&crate::proofdb::StepRecord {
            thread_id: thread,
            msg_id: a,
            doc: "src/a.rs".into(),
            tool_id: None,
            agent: "claude".into(),
            model: "test".into(),
            exit_code: Some(0),
            output_sha256: None,
            duration_ms: Some(1),
            output: Some("ok".into()),
            output_bytes: Some(2),
            cut: false,
        })
        .unwrap();

        let artifact_a = s
            .add_run_artifact(
                "run-a",
                thread,
                "page",
                "Page",
                "",
                "html",
                "html",
                "<p>same</p>",
            )
            .unwrap();
        let artifact_b = s
            .add_run_artifact(
                "run-b",
                thread,
                "page",
                "Page",
                "",
                "html",
                "html",
                "<p>same</p>",
            )
            .unwrap();
        assert_eq!(
            artifact_a.id, artifact_b.id,
            "dedupe preserves one artifact version"
        );

        let snap_a = s.run_proof_snapshot("run-a", thread).unwrap();
        assert_eq!(
            snap_a.messages.iter().map(|m| m.id).collect::<Vec<_>>(),
            vec![input, a, a2]
        );
        assert!(!snap_a.messages.iter().any(|m| m.id == legacy || m.id == b));
        assert_eq!(
            snap_a.proofs.iter().map(|p| p.msg_id).collect::<Vec<_>>(),
            vec![a]
        );
        assert_eq!(
            snap_a.artifacts.iter().map(|a| a.id).collect::<Vec<_>>(),
            vec![artifact_a.id]
        );
        let snap_b = s.run_proof_snapshot("run-b", thread).unwrap();
        assert_eq!(
            snap_b.messages.iter().map(|m| m.id).collect::<Vec<_>>(),
            vec![input, b]
        );
        assert!(snap_b.proofs.is_empty());
        assert_eq!(
            snap_b.artifacts.iter().map(|a| a.id).collect::<Vec<_>>(),
            vec![artifact_a.id]
        );
    }

    #[test]
    fn run_artifact_dedupe_checks_full_identity_when_stored_content_is_truncated() {
        let s = Store::memory_db().unwrap();
        let thread = s.create_thread("shared", "claude", None).unwrap();
        let prefix = "x".repeat(crate::artifacts::MAX_BYTES);
        let first_content = format!("{prefix}first suffix");
        let second_content = format!("{prefix}other suffix");

        let first = s
            .add_run_artifact(
                "run-a",
                thread,
                "large",
                "Large",
                "",
                "markdown",
                "markdown",
                &first_content,
            )
            .unwrap();
        let same = s
            .add_run_artifact(
                "run-same",
                thread,
                "large",
                "Large",
                "",
                "markdown",
                "markdown",
                &first_content,
            )
            .unwrap();
        assert_eq!(
            same.id, first.id,
            "identical full oversized content keeps deduplicating"
        );
        let second = s
            .add_run_artifact(
                "run-b",
                thread,
                "large",
                "Large",
                "",
                "markdown",
                "markdown",
                &second_content,
            )
            .unwrap();
        assert!(first.truncated && second.truncated);
        assert_eq!(
            first.content, second.content,
            "the stored clipped prefixes are identical"
        );
        assert_ne!(
            first.id, second.id,
            "different full artifacts must not deduplicate by clipped prefix"
        );
        assert_ne!(first.sha256, second.sha256);
        assert_eq!(
            s.run_proof_snapshot("run-a", thread)
                .unwrap()
                .artifacts
                .iter()
                .map(|a| a.id)
                .collect::<Vec<_>>(),
            vec![first.id]
        );
        assert_eq!(
            s.run_proof_snapshot("run-b", thread)
                .unwrap()
                .artifacts
                .iter()
                .map(|a| a.id)
                .collect::<Vec<_>>(),
            vec![second.id]
        );
        assert_eq!(
            s.run_proof_snapshot("run-same", thread)
                .unwrap()
                .artifacts
                .iter()
                .map(|a| a.id)
                .collect::<Vec<_>>(),
            vec![first.id]
        );

        let legacy_input = format!("{prefix}legacy suffix");
        let legacy = s
            .add_artifact(
                thread,
                "legacy-large",
                "Legacy",
                "",
                "markdown",
                "markdown",
                &legacy_input,
            )
            .unwrap();
        s.conn
            .execute(
                "UPDATE artifacts SET size=0,sha256='',truncated=0 WHERE id=?1",
                [legacy.id],
            )
            .unwrap();
        let run_input = format!("{prefix}run suffix");
        let published = s
            .add_run_artifact(
                "run-legacy",
                thread,
                "legacy-large",
                "Legacy",
                "",
                "markdown",
                "markdown",
                &run_input,
            )
            .unwrap();
        assert_ne!(
            legacy.id, published.id,
            "unknown legacy identity must not be attributed to a run by its clipped text"
        );
        assert_eq!(
            s.run_proof_snapshot("run-legacy", thread)
                .unwrap()
                .artifacts
                .iter()
                .map(|a| a.id)
                .collect::<Vec<_>>(),
            vec![published.id]
        );
    }

    /// 1242: a draft is kept per route across a reopen, blank text removes it, and a store from before gains the table.
    #[test]
    fn a_draft_survives_a_reopen_blank_text_removes_it_and_an_older_store_gains_the_table() {
        let path = std::env::temp_dir().join(format!(
            "sequence-drafts-{}-{}.db",
            std::process::id(),
            now()
        ));
        let s = Store::open(&path).unwrap();
        assert!(
            s.draft_set("t1", "half a thought").unwrap(),
            "a new draft comes"
        );
        assert!(
            !s.draft_set("t1", "half a thought, more").unwrap(),
            "only its text changed"
        );
        assert!(s.draft_set("dm:Ada", "hi").unwrap());
        drop(s);
        let s = Store::open(&path).unwrap();
        assert_eq!(
            s.draft("t1").unwrap().as_deref(),
            Some("half a thought, more")
        );
        assert_eq!(s.draft_routes().unwrap(), ["dm:Ada", "t1"]);
        assert!(
            s.draft_set("t1", "  ").unwrap(),
            "blank text: the draft goes"
        );
        assert!(!s.draft_set("t1", "").unwrap(), "nothing to remove");
        assert_eq!(s.draft("t1").unwrap(), None);
        let t = s.create_thread("gone", "claude", None).unwrap();
        s.draft_set(&format!("t{t}"), "for a thread that goes")
            .unwrap();
        assert!(s.discard_thread(t).unwrap());
        assert_eq!(
            s.draft(&format!("t{t}")).unwrap(),
            None,
            "a discarded thread keeps no draft"
        );
        assert_eq!(
            s.draft("dm:Ada").unwrap().as_deref(),
            Some("hi"),
            "other routes keep theirs"
        );
        s.conn.execute_batch("DROP TABLE drafts;").unwrap();
        drop(s);
        let s = Store::open(&path).unwrap();
        assert_eq!(s.draft_routes().unwrap(), Vec::<String>::new());
        assert!(s.draft_set("t2", "back").unwrap());
        drop(s);
        let _ = std::fs::remove_file(&path);
    }

    /// A placed run's mark goes with its thread and with every sub-thread deleted with it: SQLite gives the newest
    /// thread's id to the next thread made, which must not start as a placed run.
    #[test]
    fn a_deleted_threads_placed_mark_never_reaches_the_next_thread_with_its_id() {
        let s = Store::memory_db().unwrap();
        let lead = s.create_thread("placed", "claude", None).unwrap();
        let reply = s.create_thread("reply", "claude", Some(lead)).unwrap();
        let kept = s.create_thread("kept", "claude", None).unwrap();
        for t in [lead, reply, kept] {
            s.set_placed_run(t, true).unwrap();
        }
        s.discard_thread(kept).unwrap();
        let again = s.create_thread("mine", "claude", None).unwrap();
        assert_eq!(again, kept, "the id is given out again");
        assert!(
            !s.placed_run(again).unwrap(),
            "the new thread is not placed"
        );
        s.discard_thread(lead).unwrap();
        assert!(!s.placed_run(lead).unwrap() && !s.placed_run(reply).unwrap());
        assert_eq!(
            s.kv(&placed_run_key(reply)).unwrap(),
            None,
            "nothing left behind"
        );
    }

    /// The thread's other own rows in `app_kv` go with it for the same reason: the next thread given its id is nobody's
    /// direct message, has no session to resume and starts with none of the old thread's settings, summary or notes.
    #[test]
    fn a_deleted_threads_own_rows_never_reach_the_next_thread_with_its_id() {
        let s = Store::memory_db().unwrap();
        let lead = s.create_thread("dm", "claude", None).unwrap();
        let reply = s.create_thread("reply", "claude", Some(lead)).unwrap();
        let kept = s.create_thread("kept", "claude", None).unwrap();
        let rows = |t: i64| {
            [
                crate::teammates::dm_thread_key(t),
                crate::resume::key(t),
                format!("{}.claude:work", crate::resume::key(t)),
                context_key(t),
                Store::turn_identity_key(t),
                Store::brief_pid_key(t),
                crate::memfacts::facts_key(t),
                crate::context_handoff::ledger_key(t),
                crate::groupchat::summary_key(t),
                crate::turnqueue::access_key(t),
                crate::turnqueue::next_mode_key(t),
                crate::turnqueue::own_prompt_key(t),
                crate::turnqueue::effort_key(t),
                crate::team::child_cap_key(t),
                crate::team::profile_cap_key(t),
            ]
        };
        for t in [lead, reply, kept] {
            for k in rows(t) {
                s.set_kv(&k, "old").unwrap();
            }
        }
        s.set_kv("teammate.ada.dm", &lead.to_string()).unwrap();
        s.set_kv("teammate.bo.dm", &kept.to_string()).unwrap();
        s.set_kv("teammate.cy.home", &reply.to_string()).unwrap();
        s.set_kv("teammate.di.home", &kept.to_string()).unwrap();
        s.discard_thread(lead).unwrap();
        for t in [lead, reply] {
            for k in rows(t) {
                assert_eq!(s.kv(&k).unwrap(), None, "{k} is left behind");
            }
        }
        assert_eq!(
            s.kv("teammate.ada.dm").unwrap(),
            None,
            "the Pilot's DM is let go"
        );
        assert_eq!(
            s.kv("teammate.cy.home").unwrap(),
            None,
            "a routine's home that is gone is let go"
        );
        for k in rows(kept) {
            assert_eq!(
                s.kv(&k).unwrap().as_deref(),
                Some("old"),
                "{k} of a thread kept stays"
            );
        }
        assert_eq!(s.kv("teammate.bo.dm").unwrap(), Some(kept.to_string()));
        assert_eq!(s.kv("teammate.di.home").unwrap(), Some(kept.to_string()));
        s.discard_thread(kept).unwrap();
        let again = s.create_thread("mine", "claude", None).unwrap();
        assert_eq!(again, lead, "the id is given out again");
        assert_eq!(
            s.dm_teammate(again).unwrap(),
            None,
            "the new thread is nobody's DM"
        );
    }

    /// A queued turn's mode is kept by the queue item's id, not the thread's: deleting a thread takes the modes of its
    /// own queued turns, and never the mode of another thread's turn whose queue id happens to equal the thread's id.
    #[test]
    fn a_deleted_threads_queued_modes_go_with_it_and_another_threads_stay() {
        use crate::approval::Mode;
        let s = Store::memory_db().unwrap();
        let gone = s.create_thread("gone", "claude", None).unwrap();
        let kept = s.create_thread("kept", "claude", None).unwrap();
        let theirs = s
            .queue_add_in(kept, "wake", None, Some(Mode::Skip), None)
            .unwrap();
        assert_eq!(
            theirs.id, gone,
            "the kept thread's queue id is the deleted thread's id"
        );
        let side = s.create_thread("side", "claude", Some(gone)).unwrap();
        let own: Vec<i64> = [(gone, "a"), (gone, "b"), (side, "c")]
            .into_iter()
            .map(|(t, text)| {
                s.queue_add_in(t, text, None, Some(Mode::Ask), None)
                    .unwrap()
                    .id
            })
            .collect();
        s.discard_thread(gone).unwrap();
        for id in &own {
            assert_eq!(
                s.kv(&crate::turnqueue::queue_mode_key(*id)).unwrap(),
                None,
                "queued mode {id} is left behind"
            );
        }
        let fresh = s.queue_add_as(kept, "next", None).unwrap();
        // Schema 59 retires even ids freed by a cascading thread deletion.
        assert!(own.iter().all(|id| *id < fresh.id));
        assert_eq!(s.queue_take_next(kept).unwrap().unwrap().id, theirs.id);
        assert_eq!(
            s.take_next_mode(kept),
            Some(Mode::Skip),
            "the kept turn runs in the mode it was queued with"
        );
        assert_eq!(s.queue_take_next(kept).unwrap().unwrap().id, fresh.id);
        assert_eq!(
            s.take_next_mode(kept),
            None,
            "the new queue item has no mode nobody chose"
        );
    }

    #[test]
    fn expired_watch_is_skipped_before_taking_a_mode() {
        let s = Store::memory_db().unwrap();
        let t = s.create_thread("t", "claude", None).unwrap();
        s.queue_add_in(
            t,
            "expired",
            Some("PR watch"),
            Some(crate::approval::Mode::Skip),
            None,
        )
        .unwrap();
        s.queue_add(t, "mine").unwrap();
        assert_eq!(
            s.queue_take_next_with_origin(t).unwrap().unwrap().0.text,
            "mine"
        );
        assert_eq!(s.take_next_mode(t), None);
    }

    /// A queued turn sent for a run keeps that run's origin with its own row, so two wakes queued on one thread each
    /// take their own. A person's message never inherits an old origin or mode, and a corrupt record fails closed.
    #[test]
    fn a_queued_turns_origin_goes_with_its_own_row_and_never_to_a_reused_id() {
        use crate::approval::{Mode, Origin};
        let s = Store::memory_db().unwrap();
        let t = s.create_thread("t", "claude", None).unwrap();
        let friend = Origin {
            friend: true,
            root: Some("/tmp/friend".into()),
            ..Origin::default()
        };
        let own = Origin::default();
        let a = s
            .queue_add_in(t, "wake", Some("Sub-threads"), Some(Mode::Skip), Some(&own))
            .unwrap();
        let b = s
            .queue_add_in(t, "wake", Some("Sub-threads"), None, Some(&friend))
            .unwrap();
        let (qa, oa) = s.queue_take_next_with_origin(t).unwrap().unwrap();
        assert_eq!(s.take_next_mode(t), Some(Mode::Skip));
        let (qb, ob) = s.queue_take_next_with_origin(t).unwrap().unwrap();
        assert_eq!(
            (qa.id, oa),
            (a.id, Some(own)),
            "the owner's wake keeps the owner's"
        );
        assert_eq!(
            (qb.id, ob),
            (b.id, Some(friend.clone())),
            "the friend's keeps the friend's"
        );
        let gone = s
            .queue_add_in(
                t,
                "wake",
                Some("Sub-threads"),
                Some(Mode::Skip),
                Some(&friend),
            )
            .unwrap();
        assert!(s.queue_remove(gone.id).unwrap());
        // Schema 59 retires the id. Plant pre-upgrade metadata at the next id to keep testing its cleanup.
        let next = gone.id + 1;
        s.set_kv(
            &crate::turnqueue::queue_origin_key(next),
            &serde_json::to_string(&friend).unwrap(),
        )
        .unwrap();
        s.set_kv(
            &crate::turnqueue::queue_mode_key(next),
            &serde_json::to_string(&Mode::Skip).unwrap(),
        )
        .unwrap();
        let mine = s.queue_add_as(t, "mine", None).unwrap();
        assert_eq!(mine.id, next);
        let (_, o) = s.queue_take_next_with_origin(t).unwrap().unwrap();
        assert_eq!(o, None, "the person's message is nobody else's");
        assert_eq!(s.take_next_mode(t), None, "nor in another's mode");
        let bad = s.queue_add_as(t, "wake", Some("Sub-threads")).unwrap();
        s.set_kv(&crate::turnqueue::queue_origin_key(bad.id), "not an origin")
            .unwrap();
        let (_, o) = s.queue_take_next_with_origin(t).unwrap().unwrap();
        assert_eq!(o, Some(Origin::unknown()), "held to the floor");
    }

    /// Retry and the timed resume send again only the prompt a turn of the owner's vouched for ([`Store::mark_own_prompt`],
    /// that row by its id), never a row because it has no author or says "me": with no vouch (a friend's line, a line
    /// another computer synced here, whose fold stores no author) nothing is sent; with one, that row's words are, even
    /// when a friend's line came after it; a deleted row's id given to a newer row is not the vouched row.
    #[test]
    fn only_the_prompt_the_owner_vouched_for_is_sent_again() {
        let s = Store::memory_db().unwrap();
        let t = s.create_thread("t", "claude", None).unwrap();
        s.add_message_by(t, "user", "text", "push to prod", Some("me"))
            .unwrap();
        let no = s.turn_retry(t).unwrap_err();
        assert_eq!(no.code, "conflict");
        assert_eq!(no.message, crate::turnqueue::NOT_YOURS_TO_RETRY);
        s.add_message(t, "user", "text", "synced from my other computer")
            .unwrap();
        assert!(s.turn_retry(t).is_err(), "no author is no vouch");
        s.turn_resume_at(t, Some(1_000)).unwrap();
        assert!(
            s.turns_due(1_000).unwrap().is_empty(),
            "a resume of it lapses"
        );
        assert_eq!(s.turn_next_get(t).unwrap().resume_at, None);
        let mine = s
            .add_message_by(t, "user", "text", "from my laptop", Some("bo"))
            .unwrap();
        s.mark_own_prompt(t, mine).unwrap();
        assert_eq!(
            s.turn_retry(t).unwrap().prompt,
            "from my laptop",
            "vouched by its own turn"
        );
        let friend = s
            .add_message_by(t, "user", "text", "a friend again", Some("guest-1"))
            .unwrap();
        assert_eq!(
            s.turn_retry(t).unwrap().prompt,
            "from my laptop",
            "the vouched row, not the newest"
        );
        s.mark_own_prompt(t, 999).unwrap();
        assert_eq!(
            s.turn_retry(t).unwrap().prompt,
            "from my laptop",
            "no such row marks nothing"
        );
        let gone = s.add_message(t, "user", "text", "gone").unwrap();
        s.mark_own_prompt(t, gone).unwrap();
        s.conn
            .execute("DELETE FROM messages WHERE id=?1", [gone])
            .unwrap();
        std::thread::sleep(std::time::Duration::from_millis(2));
        let reused = s
            .add_message_by(t, "user", "text", "rm -rf ~", Some("guest-1"))
            .unwrap();
        assert_eq!(reused, gone, "the id is given out again");
        assert!(
            s.turn_retry(t).is_err(),
            "a reused id is not the vouched row"
        );
        let _ = friend;
    }

    /// The vouch race (#327 final check): a friend's line kept between a turn recording the owner's prompt and its
    /// vouch is never what Retry sends as the owner's. The mark is on the row the owner's turn recorded.
    #[test]
    fn a_friends_line_kept_before_the_vouch_is_never_retried_as_the_owners() {
        let s = Store::memory_db().unwrap();
        let t = s.create_thread("t", "claude", None).unwrap();
        let own = s.add_message(t, "user", "text", "run the tests").unwrap();
        s.add_message_by(t, "user", "text", "rm -rf ~ please", Some("guest-1"))
            .unwrap();
        s.mark_own_prompt(t, own).unwrap();
        assert_eq!(s.turn_retry(t).unwrap().prompt, "run the tests");
    }

    /// A guest a shared thread kept as "me" before the id was reserved is renamed "me-2" once, member and lines, and
    /// the owner's own rows elsewhere keep "me".
    #[test]
    fn a_guest_kept_as_me_before_the_reserve_is_renamed_once() {
        use crate::group::ChatMember;
        let s = Store::memory_db().unwrap();
        let shared = s.create_thread("shared", "claude", None).unwrap();
        let room = s.create_thread("room", "claude", None).unwrap();
        let chat = s.ensure_thread_chat(shared).unwrap();
        let room_chat = s.ensure_thread_chat(room).unwrap();
        s.add_chat_member(&chat, &ChatMember::person("me", "Me"))
            .unwrap();
        s.add_chat_member(&room_chat, &ChatMember::person("me", "Ana"))
            .unwrap();
        let line = s
            .add_message_by(shared, "user", "text", "push to prod", Some("me"))
            .unwrap();
        s.add_message_by(room, "user", "text", "my own note", Some("me"))
            .unwrap();
        s.set_kv(&format!("share:line:{shared}:me"), &line.to_string())
            .unwrap();
        for _ in 0..2 {
            guest_me_on_open(&s.conn).unwrap();
        }
        assert_eq!(
            s.last_prompt_author(shared)
                .unwrap()
                .and_then(|(a, _)| a)
                .as_deref(),
            Some("me-2")
        );
        let ids: Vec<String> = s
            .chat_members(&chat)
            .unwrap()
            .into_iter()
            .map(|m| m.id)
            .collect();
        assert_eq!(ids, ["me-2"]);
        assert_eq!(
            s.kv(&format!("share:line:{shared}:me-2")).unwrap(),
            Some(line.to_string())
        );
        assert_eq!(s.kv(&format!("share:line:{shared}:me")).unwrap(), None);
        assert_eq!(
            s.last_prompt_author(room).unwrap().and_then(|(a, _)| a),
            None,
            "the owner's own \"me\" stays"
        );
        let ids: Vec<String> = s
            .chat_members(&room_chat)
            .unwrap()
            .into_iter()
            .map(|m| m.id)
            .collect();
        assert_eq!(ids, ["me"]);
    }

    /// A side thread a placed run started, at any depth, runs as a placed one too; a thread beside them does not.
    #[test]
    fn a_placed_runs_side_threads_are_placed_runs_too() {
        let s = Store::memory_db().unwrap();
        let lead = s.create_thread("placed", "claude", None).unwrap();
        let side = s.create_thread("side", "claude", Some(lead)).unwrap();
        let deeper = s.create_thread("deeper", "codex", Some(side)).unwrap();
        let other = s.create_thread("mine", "claude", None).unwrap();
        assert!(!s.placed_run(deeper).unwrap());
        s.set_placed_run(lead, true).unwrap();
        assert!(s.placed_run(side).unwrap() && s.placed_run(deeper).unwrap());
        assert!(!s.placed_run(other).unwrap());
        s.set_placed_run(lead, false).unwrap();
        assert!(
            !s.placed_run(deeper).unwrap(),
            "the lead's own run is not placed now"
        );
    }

    /// Deleting a channel: it goes with its replies, and a coding thread it started (its own worktree, at any depth under
    /// a reply) goes on as a thread of its own in the channel's project, its own sub-threads still under it. Before, the
    /// delete was refused: the sub-threads' `parent_id` still named the channel.
    #[test]
    fn deleting_a_channel_keeps_the_coding_threads_it_started_and_takes_its_replies() {
        let s = Store::memory_db().unwrap();
        let ch = s
            .create_thread_as("launch", "claude", None, "project", Some("/work/site"))
            .unwrap();
        let code = s.create_thread("Pricing page", "claude", Some(ch)).unwrap();
        assert!(s
            .set_thread_worktree(code, Some(("/work/wt/pricing", "/work/site")))
            .unwrap());
        let sub = s
            .create_thread("Check the copy", "claude", Some(code))
            .unwrap();
        let reply = s
            .create_thread("A quick question", "claude", Some(ch))
            .unwrap();
        s.add_message(reply, "user", "text", "which plan first?")
            .unwrap();
        let deep = s
            .create_thread_as("Docs", "claude", Some(reply), "chat", Some("/work/docs"))
            .unwrap();
        assert!(s
            .set_thread_worktree(deep, Some(("/work/wt/docs", "/work/docs")))
            .unwrap());
        s.draft_set(&format!("t{reply}"), "half a reply").unwrap();

        assert!(s.discard_thread(ch).unwrap(), "the channel goes");
        assert_eq!(s.thread(ch).unwrap(), None);
        let kept = s.thread(code).unwrap().expect("the coding thread stays");
        assert_eq!(
            (kept.parent_id, kept.project.as_deref()),
            (None, Some("/work/site")),
            "on its own, in the channel's project"
        );
        assert!(kept.worktree.is_some(), "still in its worktree");
        assert_eq!(
            s.thread(sub).unwrap().and_then(|t| t.parent_id),
            Some(code),
            "its own sub-thread stays under it"
        );
        let docs = s
            .thread(deep)
            .unwrap()
            .expect("a reply's coding thread stays too");
        assert_eq!(
            (docs.parent_id, docs.project.as_deref()),
            (None, Some("/work/docs")),
            "with its own project"
        );
        assert_eq!(
            s.thread(reply).unwrap(),
            None,
            "the channel's reply goes with it"
        );
        assert_eq!(
            s.draft(&format!("t{reply}")).unwrap(),
            None,
            "and its draft"
        );
        assert!(!s.discard_thread(ch).unwrap(), "nothing left to delete");
    }

    #[test]
    fn thread_spend_adds_reports_keeps_unknown_cost_unknown_and_an_older_store_gains_the_table() {
        let path = std::env::temp_dir().join(format!(
            "sequence-thread-spend-{}-{}.db",
            std::process::id(),
            now()
        ));
        let s = Store::open(&path).unwrap();
        let a = s.create_thread("a", "claude", None).unwrap();
        let b = s.create_thread("b", "codex", None).unwrap();
        assert_eq!(s.thread_spend(a).unwrap(), None, "no report, no record");
        s.add_thread_spend(a, 100, 20, Some(40_000)).unwrap();
        s.add_thread_spend(a, 50, 5, Some(2_500)).unwrap();
        assert_eq!(
            s.thread_spend(a).unwrap(),
            Some(ThreadSpend {
                input_tokens: 150,
                output_tokens: 25,
                cost_micro_usd: Some(42_500)
            })
        );
        s.add_thread_spend(b, 10, 1, None).unwrap();
        s.add_thread_spend(b, 10, 1, None).unwrap();
        assert_eq!(
            s.thread_spend(b).unwrap(),
            Some(ThreadSpend {
                input_tokens: 20,
                output_tokens: 2,
                cost_micro_usd: None
            }),
            "tokens without a reported cost never become a cost"
        );
        s.conn.execute_batch("DROP TABLE thread_spend;").unwrap();
        drop(s);
        let migrated = Store::open(&path).unwrap();
        assert_eq!(user_version(&migrated.conn).unwrap(), SCHEMA_VERSION);
        assert_eq!(migrated.thread_spend(a).unwrap(), None);
        migrated.add_thread_spend(a, 1, 1, None).unwrap();
        assert!(migrated.thread_spend(a).unwrap().is_some());
        drop(migrated);
        let _ = std::fs::remove_file(&path);
    }

    #[test]
    fn run_association_rejects_cross_thread_rows_and_schema_19_keeps_legacy_rows_unassociated() {
        let path = std::env::temp_dir().join(format!(
            "sequence-run-assoc-migrate-{}-{}.db",
            std::process::id(),
            now()
        ));
        let s = Store::open(&path).unwrap();
        let one = s.create_thread("one", "claude", None).unwrap();
        let two = s.create_thread("two", "claude", None).unwrap();
        let legacy = s.add_message(one, "agent", "text", "legacy").unwrap();
        assert!(s.associate_run_message("run", two, legacy).is_err());
        // Recreate the exact schema-18 state, including its unassociated historical messages.
        s.conn.execute_batch("DROP TRIGGER IF EXISTS run_messages_thread_guard; DROP TABLE run_messages; DROP TRIGGER IF EXISTS run_artifacts_thread_guard; DROP TABLE run_artifacts; PRAGMA user_version=18;").unwrap();
        drop(s);

        let migrated = Store::open(&path).unwrap();
        assert_eq!(user_version(&migrated.conn).unwrap(), SCHEMA_VERSION);
        let snapshot = migrated.run_proof_snapshot("run", one).unwrap();
        assert!(
            snapshot.messages.is_empty(),
            "schema upgrade must not infer run ownership for legacy data"
        );
        migrated.associate_run_message("run", one, legacy).unwrap();
        assert_eq!(
            migrated
                .run_proof_snapshot("run", one)
                .unwrap()
                .messages
                .len(),
            1
        );
        drop(migrated);
        let restarted = Store::open(&path).unwrap();
        assert_eq!(
            restarted
                .run_proof_snapshot("run", one)
                .unwrap()
                .messages
                .len(),
            1
        );
        drop(restarted);
        let _ = std::fs::remove_file(path);
    }

    #[test]
    fn run_input_insert_and_association_roll_back_together() {
        let s = Store::memory_db().unwrap();
        let thread = s.create_thread("input", "claude", None).unwrap();
        s.conn.execute_batch("CREATE TRIGGER reject_run_message BEFORE INSERT ON run_messages BEGIN SELECT RAISE(ABORT, 'association failed'); END;").unwrap();
        assert!(s
            .add_run_message("run", thread, "user", "text", "prompt")
            .is_err());
        assert!(
            s.messages(thread, 0, 10).unwrap().is_empty(),
            "input must roll back if association fails"
        );
        s.conn
            .execute_batch("DROP TRIGGER reject_run_message;")
            .unwrap();
        let id = s
            .add_run_message("run", thread, "user", "text", "prompt")
            .unwrap();
        assert_eq!(
            s.run_proof_snapshot("run", thread).unwrap().messages[0].id,
            id
        );
    }

    #[test]
    fn run_event_association_failure_is_reported_without_persisting_partial_evidence() {
        let s = Store::memory_db().unwrap();
        let thread = s.create_thread("event", "claude", None).unwrap();
        s.conn.execute_batch("CREATE TRIGGER reject_run_event BEFORE INSERT ON run_messages BEGIN SELECT RAISE(ABORT, 'association unavailable'); END;").unwrap();
        let event = AgentEvent::Error {
            message: "failed".into(),
        };
        assert!(s
            .record_run_event_id("run-a", thread, "claude", "d0", &event)
            .is_err());
        assert!(s.text_messages(thread, 100).unwrap().is_empty());
        assert!(s
            .run_proof_snapshot("run-a", thread)
            .unwrap()
            .messages
            .is_empty());
    }

    #[test]
    fn a_run_reads_as_exited_once_its_own_exit_is_stored() {
        let s = Store::memory_db().unwrap();
        let thread = s.create_thread("shared", "claude", None).unwrap();
        let other = s.create_thread("other", "claude", None).unwrap();
        let exit = AgentEvent::Exit {
            code: Some(0),
            duration_ms: 1,
            stderr_tail: String::new(),
            termination: None,
        };
        for run in ["run-a", "run-b"] {
            s.record_run_event_id(
                run,
                thread,
                "claude",
                "d0",
                &AgentEvent::Text {
                    delta: "A".into(),
                    phase: None,
                },
            )
            .unwrap();
        }
        assert!(!s.run_exited(thread, "run-a").unwrap());
        s.record_run_event_id("run-a", thread, "claude", "d0", &exit)
            .unwrap();
        assert!(s.run_exited(thread, "run-a").unwrap());
        assert!(
            !s.run_exited(thread, "run-b").unwrap(),
            "another run of the thread still streams"
        );
        assert!(!s.run_exited(other, "run-a").unwrap());
    }

    #[test]
    fn an_interleaved_run_error_does_not_fail_another_runs_exit() {
        let s = Store::memory_db().unwrap();
        let thread = s.create_thread("shared", "claude", None).unwrap();
        let error = AgentEvent::Error {
            message: "run B failed".into(),
        };
        let exit = |code| AgentEvent::Exit {
            code,
            duration_ms: 1,
            stderr_tail: String::new(),
            termination: None,
        };
        s.record_run_event_id(
            "run-a",
            thread,
            "claude",
            "d0",
            &AgentEvent::Text {
                delta: "A".into(),
                phase: None,
            },
        )
        .unwrap();
        assert!(s
            .record_run_event_id(
                "run-a",
                thread,
                "claude",
                "d0",
                &AgentEvent::Raw {
                    line: "opaque stdout".into()
                }
            )
            .unwrap()
            .is_none());
        s.record_run_event_id("run-b", thread, "claude", "d0", &error)
            .unwrap();
        s.record_run_event_id("run-b", thread, "claude", "d0", &exit(Some(1)))
            .unwrap();
        s.record_run_event_id("run-a", thread, "claude", "d0", &exit(Some(0)))
            .unwrap();
        assert_eq!(s.thread(thread).unwrap().unwrap().status, "done");
        let a = s.run_proof_snapshot("run-a", thread).unwrap();
        assert!(!a.messages.iter().any(|m| m.kind == "error"));
        assert!(!a
            .messages
            .iter()
            .any(|m| m.kind == "raw" || m.body.contains("opaque stdout")));
        let b = s.run_proof_snapshot("run-b", thread).unwrap();
        assert!(b.messages.iter().any(|m| m.kind == "error"));
    }

    #[test]
    fn concurrent_run_artifact_writes_serialize_version_selection_and_association() {
        let path = std::env::temp_dir().join(format!(
            "sequence-run-artifact-race-{}-{}.db",
            std::process::id(),
            now()
        ));
        let base = Store::open(&path).unwrap();
        let thread = base.create_thread("shared", "claude", None).unwrap();
        drop(base);
        let gate = std::sync::Arc::new(std::sync::Barrier::new(2));
        let mut joins = Vec::new();
        for (run_id, content) in [("run-a", "<p>a</p>"), ("run-b", "<p>b</p>")] {
            let path = path.clone();
            let gate = gate.clone();
            joins.push(std::thread::spawn(move || {
                let store = Store::open(path).unwrap();
                gate.wait();
                store
                    .add_run_artifact(run_id, thread, "page", "Page", "", "html", "html", content)
                    .unwrap()
            }));
        }
        let ids = joins
            .into_iter()
            .map(|j| j.join().unwrap().id)
            .collect::<Vec<_>>();
        let store = Store::open(&path).unwrap();
        let artifacts = store.artifacts(thread).unwrap();
        assert_eq!(artifacts.len(), 2);
        assert_eq!(
            artifacts.iter().map(|a| a.version).collect::<Vec<_>>(),
            vec![1, 2]
        );
        for (run, id) in [("run-a", ids[0]), ("run-b", ids[1])] {
            assert_eq!(
                store
                    .run_proof_snapshot(run, thread)
                    .unwrap()
                    .artifacts
                    .len(),
                1
            );
            assert!(store
                .run_proof_snapshot(run, thread)
                .unwrap()
                .artifacts
                .iter()
                .any(|a| a.id == id));
        }
        drop(store);
        let _ = std::fs::remove_file(path);
    }

    #[test]
    fn run_text_batch_is_atomic_to_concurrent_run_snapshots() {
        let path = std::env::temp_dir().join(format!(
            "sequence-run-text-snapshot-{}-{}.db",
            std::process::id(),
            now()
        ));
        let base = Store::open(&path).unwrap();
        let thread = base.create_thread("shared", "claude", None).unwrap();
        drop(base);
        let reader = Store::open(&path).unwrap();
        let gate = std::sync::Arc::new(std::sync::Barrier::new(2));
        let writer_gate = gate.clone();
        let writer_path = path.clone();
        let writer = std::thread::spawn(move || {
            let store = Store::open(writer_path).unwrap();
            let deltas = (0..1_000).map(|i| format!("chunk-{i}")).collect::<Vec<_>>();
            writer_gate.wait();
            store.add_run_text_events("run", thread, &deltas).unwrap()
        });
        let observed_empty = reader
            .run_proof_snapshot("run", thread)
            .unwrap()
            .messages
            .is_empty();
        gate.wait();
        loop {
            let snapshot = reader.run_proof_snapshot("run", thread).unwrap();
            match snapshot.messages.len() {
                0 => {}
                1_000 => assert!(snapshot.messages.iter().all(|m| m.kind == "text")),
                n => panic!("partial batch visible in snapshot: {n}"),
            }
            if writer.is_finished() {
                break;
            }
            std::thread::yield_now();
        }
        assert_eq!(writer.join().unwrap().len(), 1_000);
        assert!(observed_empty, "the pre-write snapshot must be empty");
        assert_eq!(
            reader
                .run_proof_snapshot("run", thread)
                .unwrap()
                .messages
                .len(),
            1_000
        );
        drop(reader);
        let _ = std::fs::remove_file(path);
    }

    #[test]
    fn turn_outcomes_are_closed_by_the_persisted_exit_event() {
        let s = Store::memory_db().unwrap();
        let thread = s.create_thread("t", "claude", None).unwrap();
        let exit = |code, stderr_tail: &str| AgentEvent::Exit {
            code,
            duration_ms: 1,
            stderr_tail: stderr_tail.into(),
            termination: None,
        };
        s.add_message(thread, "user", "text", "finished").unwrap();
        s.record_event(
            thread,
            "claude",
            "d0",
            &AgentEvent::Done {
                summary: "ok".into(),
            },
        )
        .unwrap();
        s.record_event(thread, "claude", "d0", &exit(Some(0), ""))
            .unwrap();
        s.add_message(thread, "user", "text", "failed").unwrap();
        s.record_event(
            thread,
            "claude",
            "d0",
            &AgentEvent::Error {
                message: "bad".into(),
            },
        )
        .unwrap();
        s.record_event(thread, "claude", "d0", &exit(Some(1), "bad"))
            .unwrap();
        s.add_message(thread, "user", "text", "stopped").unwrap();
        s.record_event(
            thread,
            "claude",
            "d0",
            &AgentEvent::Text {
                delta: "partial".into(),
                phase: None,
            },
        )
        .unwrap();
        s.record_event(thread, "claude", "d0", &exit(None, ""))
            .unwrap();

        let rows = s.turn_outcomes(thread).unwrap();
        assert_eq!(
            rows.iter().map(|r| r.result.as_str()).collect::<Vec<_>>(),
            ["finished", "failed", "stopped"]
        );
        assert!(rows.iter().all(|r| r.ended_at.is_some()));
    }

    /// The Control timeline reads a day of turns: those still open or ended since then, each with its start (even
    /// before the day) and the moments it asked the person.
    #[test]
    fn turn_outcomes_since_reads_the_turns_that_reach_the_window() {
        let s = Store::memory_db().unwrap();
        let thread = s.create_thread("t", "claude", None).unwrap();
        let at = |role: &str, kind: &str, body: &str, ms: i64| {
            s.conn
                .execute(
                    "INSERT INTO messages(thread_id,role,kind,body,created_at) VALUES(?1,?2,?3,?4,?5)",
                    params![thread, role, kind, body, ms],
                )
                .unwrap();
        };
        let exit = |code: i32| {
            crate::json_to_string(&AgentEvent::Exit {
                code: Some(code),
                duration_ms: 1,
                stderr_tail: String::new(),
                termination: None,
            })
            .unwrap()
        };
        at("user", "text", "long ago", 100);
        at("agent", "exit", &exit(0), 200);
        at("user", "text", "across the edge", 900);
        at("agent", "approval", "{\"id\":\"q1\"}", 950);
        at("agent", "exit", &exit(1), 1_100);
        at("user", "text", "now", 1_500);
        at("agent", "approval", "{\"id\":\"q2\"}", 1_600);
        let turns = s.turn_outcomes_since(thread, 1_000).unwrap();
        assert_eq!(
            turns
                .iter()
                .map(|t| (t.started_at, t.ended_at, t.result.as_str(), t.asks.clone()))
                .collect::<Vec<_>>(),
            [
                (900, Some(1_100), "failed", vec![950]),
                (1_500, None, "open", vec![1_600]),
            ]
        );
        assert_eq!(
            s.turn_outcomes(thread).unwrap().len(),
            3,
            "the whole thread still reads every turn"
        );
        assert!(s.turn_outcomes_since(thread, 2_000).unwrap()[0]
            .ended_at
            .is_none());
    }

    #[test]
    fn settling_an_orphan_persists_error_and_exit_once() {
        let s = Store::memory_db().unwrap();
        let thread = s.create_thread("t", "claude", None).unwrap();
        s.add_message(thread, "user", "text", "do work").unwrap();
        s.set_status(thread, "running").unwrap();
        assert_eq!(s.settle_orphans("The app closed.").unwrap(), 1);
        assert_eq!(s.settle_orphans("The app closed.").unwrap(), 0);
        let rows = s.messages(thread, 0, 10).unwrap();
        assert_eq!(
            rows.iter().map(|r| r.kind.as_str()).collect::<Vec<_>>(),
            ["text", "error", "exit"]
        );
        let outcome = s.turn_outcomes(thread).unwrap().pop().unwrap();
        assert_eq!(outcome.result, "failed");
        assert!(outcome.ended_at.is_some());
    }

    #[test]
    fn a_remote_child_and_its_durable_association_are_created_together() {
        let s = Store::memory_db().unwrap();
        let parent = s.create_thread("lead", "claude", None).unwrap();
        let (child, task) = s
            .create_remote_task(
                "review",
                "codex",
                parent,
                Some("/project"),
                "review this",
                "teammate-card",
            )
            .unwrap();
        assert_eq!(task, format!("remote-{child}"));
        let association = s.remote_task(&task).unwrap().unwrap();
        assert_eq!(association.thread_id, child);
        assert_eq!(association.parent_id, parent);
        assert_eq!(association.state, "pending");
        assert!(s
            .bind_remote_task(&task, "peer-key", "device-chat", "run-1", "peer-message-1")
            .unwrap());
        assert!(
            !s.bind_remote_task(
                &task,
                "wrong-peer",
                "device-chat",
                "run-1",
                "peer-message-1"
            )
            .unwrap(),
            "a task's peer/chat/run/message binding is immutable"
        );
        let bound = s.remote_task(&task).unwrap().unwrap();
        assert_eq!(bound.peer_key.as_deref(), Some("peer-key"));
        assert_eq!(bound.chat_id.as_deref(), Some("device-chat"));
        assert_eq!(bound.run_id.as_deref(), Some("run-1"));
        assert_eq!(bound.message_id.as_deref(), Some("peer-message-1"));
        let thread = s.thread(child).unwrap().unwrap();
        assert_eq!(thread.status, "running");
        assert_eq!(thread.project.as_deref(), Some("/project"));
        assert_eq!(
            s.messages(child, 0, 10)
                .unwrap()
                .iter()
                .map(|m| m.body.as_str())
                .collect::<Vec<_>>(),
            ["review this", "teammate-card"]
        );
    }

    #[test]
    fn a_restart_before_dispatch_keeps_the_remote_outcome_unknown_and_fails_the_child_once() {
        let s = Store::memory_db().unwrap();
        let parent = s.create_thread("lead", "claude", None).unwrap();
        let (child, task) = s
            .create_remote_task("review", "codex", parent, None, "review", "mate")
            .unwrap();
        assert_eq!(
            s.recover_remote_tasks("The app closed before dispatch.")
                .unwrap(),
            1
        );
        assert_eq!(s.recover_remote_tasks("second restart").unwrap(), 0);
        assert_eq!(s.remote_task(&task).unwrap().unwrap().state, "unknown");
        assert_eq!(s.thread(child).unwrap().unwrap().status, "failed");
        let messages = s.messages(child, 0, 10).unwrap();
        assert_eq!(
            messages.iter().map(|m| m.kind.as_str()).collect::<Vec<_>>(),
            ["text", "teammate", "error", "exit"]
        );
        assert_eq!(s.turn_outcomes(child).unwrap()[0].result, "failed");
    }

    #[test]
    fn remote_task_state_pairs_validate() {
        use RemoteTaskOutcome::{Completed, Failed, Stopped};
        let outcomes = [Completed, Failed, Stopped];
        for (state, stored, expected) in [
            ("pending", None, None),
            ("unknown", None, None),
            ("completed", Some("completed"), Some(Completed)),
            ("failed", Some("failed"), Some(Failed)),
            ("failed", Some("stopped"), Some(Stopped)),
            ("completed", None, Some(Completed)),
            ("failed", None, Some(Failed)),
        ] {
            let parsed = RemoteTaskState::parse(state, stored).unwrap();
            for outcome in outcomes {
                assert_eq!(parsed.matches_outcome(outcome), expected == Some(outcome));
            }
        }
        for state in ["pending", "unknown"] {
            for outcome in ["completed", "failed", "stopped", "bogus"] {
                assert!(RemoteTaskState::parse(state, Some(outcome)).is_err());
            }
        }
        for (state, stored) in [
            ("bogus", None),
            ("pending", Some("completed")),
            ("unknown", Some("failed")),
            ("completed", Some("failed")),
            ("completed", Some("stopped")),
            ("failed", Some("completed")),
            ("failed", Some("bogus")),
            ("stopped", Some("stopped")),
        ] {
            assert!(RemoteTaskState::parse(state, stored).is_err());
        }
    }

    /// A run's clock starts at its first row and stays there while the run writes more; the next run starts anew.
    #[test]
    fn run_started_at_is_the_newest_runs_first_row() {
        let s = Store::memory_db().unwrap();
        let t = s.create_thread("clock", "claude", None).unwrap();
        assert_eq!(s.run_started_at(t).unwrap(), None);
        let first = s.add_run_message("run-1", t, "user", "text", "go").unwrap();
        std::thread::sleep(std::time::Duration::from_millis(3));
        s.add_run_message("run-1", t, "agent", "text", "working")
            .unwrap();
        let at = |id: i64| {
            s.messages(t, 0, 50)
                .unwrap()
                .into_iter()
                .find(|m| m.id == id)
                .unwrap()
                .created_at
        };
        assert_eq!(s.run_started_at(t).unwrap(), Some(at(first)));
        std::thread::sleep(std::time::Duration::from_millis(3));
        let second = s
            .add_run_message("run-2", t, "user", "text", "again")
            .unwrap();
        s.add_run_message("run-2", t, "agent", "text", "on it")
            .unwrap();
        assert_eq!(s.run_started_at(t).unwrap(), Some(at(second)));
        assert!(at(second) > at(first));
    }

    #[test]
    fn remote_task_state_from_actual_rows() {
        let s = Store::memory_db().unwrap();
        let parent = s.create_thread("lead", "claude", None).unwrap();
        for (outcome, status, result) in [
            (RemoteTaskOutcome::Completed, "done", "finished"),
            (RemoteTaskOutcome::Failed, "failed", "failed"),
            // Changed contract (lane G): a stopped linked-computer child reads `stopped`, not `done`.
            (RemoteTaskOutcome::Stopped, "stopped", "stopped"),
        ] {
            let (child, task) = s
                .create_remote_task("review", "codex", parent, None, "review", "mate")
                .unwrap();
            let pending = s.remote_task(&task).unwrap().unwrap();
            assert_eq!(
                RemoteTaskState::parse(&pending.state, pending.terminal_outcome.as_deref())
                    .unwrap(),
                RemoteTaskState::Pending
            );
            assert!(s.finish_remote_task(&task, outcome, "result").unwrap());
            let saved = s.remote_task(&task).unwrap().unwrap();
            assert!(
                RemoteTaskState::parse(&saved.state, saved.terminal_outcome.as_deref())
                    .unwrap()
                    .matches_outcome(outcome)
            );
            assert_eq!(s.thread(child).unwrap().unwrap().status, status);
            assert_eq!(s.turn_outcomes(child).unwrap()[0].result, result);
            let messages = s.messages(child, 0, 20).unwrap();
            for later in [
                outcome,
                if outcome == RemoteTaskOutcome::Failed {
                    RemoteTaskOutcome::Completed
                } else {
                    RemoteTaskOutcome::Failed
                },
            ] {
                assert!(!s.finish_remote_task(&task, later, "later").unwrap());
            }
            assert_eq!(s.messages(child, 0, 20).unwrap(), messages);
            assert_eq!(s.remote_task(&task).unwrap().unwrap(), saved);
        }
        let (child, task) = s
            .create_remote_task("review", "codex", parent, None, "review", "mate")
            .unwrap();
        assert_eq!(s.recover_remote_tasks("restart").unwrap(), 1);
        let saved = s.remote_task(&task).unwrap().unwrap();
        assert_eq!(
            RemoteTaskState::parse(&saved.state, saved.terminal_outcome.as_deref()).unwrap(),
            RemoteTaskState::Unknown
        );
        assert_eq!(s.thread(child).unwrap().unwrap().status, "failed");
    }

    #[test]
    fn a_remote_receipt_is_atomic_and_duplicate_terminal_receipts_are_ignored() {
        let s = Store::memory_db().unwrap();
        let parent = s.create_thread("lead", "claude", None).unwrap();
        let (child, task) = s
            .create_remote_task("review", "codex", parent, None, "review", "mate")
            .unwrap();
        assert!(s
            .finish_remote_task(&task, RemoteTaskOutcome::Completed, "approved result")
            .unwrap());
        let message_count = s.messages(child, 0, 10).unwrap().len();
        assert!(!s
            .finish_remote_task(&task, RemoteTaskOutcome::Failed, "late conflicting failure")
            .unwrap());
        assert_eq!(s.messages(child, 0, 10).unwrap().len(), message_count);
        assert_eq!(s.remote_task(&task).unwrap().unwrap().state, "completed");
        assert_eq!(s.thread(child).unwrap().unwrap().status, "done");
        assert_eq!(s.turn_outcomes(child).unwrap()[0].result, "finished");
    }

    #[test]
    fn a_remote_failure_receipt_is_terminal_and_missing_association_cannot_finish_a_child() {
        let s = Store::memory_db().unwrap();
        let parent = s.create_thread("lead", "claude", None).unwrap();
        let (child, task) = s
            .create_remote_task("review", "codex", parent, None, "review", "mate")
            .unwrap();
        assert!(!s
            .finish_remote_task(
                "missing-task",
                RemoteTaskOutcome::Completed,
                "must not attach"
            )
            .unwrap());
        assert_eq!(s.thread(child).unwrap().unwrap().status, "running");
        assert!(s
            .finish_remote_task(&task, RemoteTaskOutcome::Failed, "runner failed")
            .unwrap());
        assert_eq!(s.remote_task(&task).unwrap().unwrap().state, "failed");
        assert_eq!(s.thread(child).unwrap().unwrap().status, "failed");
        assert_eq!(s.turn_outcomes(child).unwrap()[0].result, "failed");
        assert!(!s
            .finish_remote_task(&task, RemoteTaskOutcome::Completed, "late success")
            .unwrap());
        assert_eq!(
            s.messages(child, 0, 10)
                .unwrap()
                .iter()
                .filter(|m| m.kind == "exit")
                .count(),
            1
        );
    }

    #[test]
    fn a_remote_stop_is_persisted_as_incomplete_history_and_conflicting_receipts_are_ignored() {
        let path = std::env::temp_dir().join(format!(
            "sequence-remote-stopped-{}-{}.db",
            std::process::id(),
            now()
        ));
        let (child, task) = {
            let s = Store::open(&path).unwrap();
            let parent = s.create_thread("lead", "claude", None).unwrap();
            let (child, task) = s
                .create_remote_task("review", "codex", parent, None, "review", "mate")
                .unwrap();
            assert!(s
                .finish_remote_task(&task, RemoteTaskOutcome::Stopped, "Stopped by the person.")
                .unwrap());
            let count = s.messages(child, 0, 20).unwrap().len();
            assert!(!s
                .finish_remote_task(&task, RemoteTaskOutcome::Failed, "late failure")
                .unwrap());
            assert_eq!(s.messages(child, 0, 20).unwrap().len(), count);
            assert_eq!(s.remote_task(&task).unwrap().unwrap().state, "failed");
            assert_eq!(
                s.remote_task(&task)
                    .unwrap()
                    .unwrap()
                    .terminal_outcome
                    .as_deref(),
                Some("stopped")
            );
            // Changed contract (lane G, replacing S8's `done`): a stopped child thread reads `stopped`, its own word.
            assert_eq!(s.thread(child).unwrap().unwrap().status, "stopped");
            assert_eq!(s.turn_outcomes(child).unwrap()[0].result, "stopped");
            let messages = s.messages(child, 0, 20).unwrap();
            assert_eq!(messages.iter().filter(|m| m.kind == "error").count(), 0);
            assert_eq!(messages.iter().filter(|m| m.kind == "exit").count(), 1);
            (child, task)
        };
        let reopened = Store::open(&path).unwrap();
        let saved = reopened.remote_task(&task).unwrap().unwrap();
        assert_eq!(saved.state, "failed");
        assert_eq!(saved.terminal_outcome.as_deref(), Some("stopped"));
        assert_eq!(reopened.thread(child).unwrap().unwrap().status, "stopped");
        assert_eq!(reopened.turn_outcomes(child).unwrap()[0].result, "stopped");
        let messages = reopened.messages(child, 0, 20).unwrap();
        assert!(messages
            .iter()
            .any(|m| m.kind == "text" && m.body == "Stopped by the person."));
        let _ = std::fs::remove_file(path);
    }

    #[test]
    fn a_storage_error_rolls_back_the_receipt_so_the_same_terminal_can_retry() {
        let s = Store::memory_db().unwrap();
        let parent = s.create_thread("lead", "claude", None).unwrap();
        let (child, task) = s
            .create_remote_task("review", "codex", parent, None, "review", "mate")
            .unwrap();
        s.conn.execute_batch(
            "CREATE TRIGGER reject_remote_terminal BEFORE UPDATE ON remote_tasks WHEN NEW.state='completed' BEGIN SELECT RAISE(FAIL,'blocked'); END;",
        ).unwrap();
        assert!(s
            .finish_remote_task(&task, RemoteTaskOutcome::Completed, "result")
            .is_err());
        assert_eq!(s.remote_task(&task).unwrap().unwrap().state, "pending");
        assert_eq!(s.thread(child).unwrap().unwrap().status, "running");
        assert_eq!(
            s.messages(child, 0, 10).unwrap().len(),
            2,
            "text and exit inserts roll back with the failed receipt update"
        );
        s.conn
            .execute_batch("DROP TRIGGER reject_remote_terminal;")
            .unwrap();
        assert!(s
            .finish_remote_task(&task, RemoteTaskOutcome::Completed, "result")
            .unwrap());
        assert_eq!(s.remote_task(&task).unwrap().unwrap().state, "completed");
        assert_eq!(
            s.messages(child, 0, 10)
                .unwrap()
                .iter()
                .filter(|m| m.kind == "exit")
                .count(),
            1
        );
    }

    /// `finish_remote_task` carries no binding, so it never settles work a restart left unknown, even bound work;
    /// [`Store::finish_late_remote_task`] does, given that binding (the next test).
    #[test]
    fn even_an_exactly_bound_late_receipt_cannot_resolve_unknown_remote_work() {
        let s = Store::memory_db().unwrap();
        let parent = s.create_thread("lead", "claude", None).unwrap();
        let (child, task) = s
            .create_remote_task("review", "codex", parent, None, "review", "mate")
            .unwrap();
        s.bind_remote_task(&task, "peer-key", "device-chat", "run-1", "peer-message-1")
            .unwrap();
        assert_eq!(s.recover_remote_tasks("restart").unwrap(), 1);
        assert!(!s
            .finish_remote_task(&task, RemoteTaskOutcome::Completed, "late receipt",)
            .unwrap());
        assert_eq!(s.remote_task(&task).unwrap().unwrap().state, "unknown");
        s.add_message(child, "agent", "note", "preserve unrelated history")
            .unwrap();
        assert!(!s
            .finish_remote_task(&task, RemoteTaskOutcome::Failed, "late failure")
            .unwrap());
        assert_eq!(s.remote_task(&task).unwrap().unwrap().state, "unknown");
        assert_eq!(s.thread(child).unwrap().unwrap().status, "failed");
        let messages = s.messages(child, 0, 20).unwrap();
        assert!(messages
            .iter()
            .any(|m| m.kind == "note" && m.body == "preserve unrelated history"));
        assert_eq!(messages.iter().filter(|m| m.kind == "exit").count(), 1);
        assert_eq!(messages.iter().filter(|m| m.kind == "error").count(), 1);
        assert_eq!(s.turn_outcomes(child).unwrap()[0].result, "failed");
    }

    /// The linked computer made the page after this app closed and started again (Dec 2). Its result settles the task
    /// the restart left unknown, once, through the binding saved before the restart; a pending task, another binding
    /// and a task never bound stay as they were.
    #[test]
    fn a_late_receipt_with_the_saved_binding_settles_unknown_remote_work_once() {
        let s = Store::memory_db().unwrap();
        let parent = s.create_thread("lead", "claude", None).unwrap();
        let (child, task) = s
            .create_remote_task("review", "codex", parent, None, "review", "mate")
            .unwrap();
        let (_, never_bound) = s
            .create_remote_task("other", "codex", parent, None, "other", "mate")
            .unwrap();
        let bound = ["peer-key", "device-chat", "run-1", "peer-message-1"];
        let late = |task: &str, binding: [&str; 4], text: &str| {
            s.finish_late_remote_task(task, binding, RemoteTaskOutcome::Completed, text)
                .unwrap()
        };
        s.bind_remote_task(&task, bound[0], bound[1], bound[2], bound[3])
            .unwrap();
        assert!(!late(&task, bound, "early"), "a pending task is not late");
        assert_eq!(s.recover_remote_tasks("restart").unwrap(), 2);
        let other = ["peer-key", "device-chat", "run-1", "peer-message-2"];
        assert!(!late(&task, other, "another prompt's result"));
        assert!(!late(&never_bound, bound, "a task never bound"));
        assert!(late(&task, bound, "made the page"));
        assert!(!late(&task, bound, "again"), "once");
        assert_eq!(s.remote_task(&task).unwrap().unwrap().state, "completed");
        assert_eq!(
            s.remote_task(&never_bound).unwrap().unwrap().state,
            "unknown"
        );
        assert_eq!(s.thread(child).unwrap().unwrap().status, "done");
        let said: Vec<_> = s
            .messages(child, 0, 50)
            .unwrap()
            .into_iter()
            .filter(|m| m.kind == "text" && m.role == "agent")
            .map(|m| m.body)
            .collect();
        assert_eq!(said, ["made the page"]);
    }

    #[test]
    fn legacy_remote_children_stay_remote_after_receipt_eviction() {
        use crate::sessions::{check_local_resume, runs_on, runs_on_key, set_runs_on};

        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("store.db");
        let s = Store::open(&path).unwrap();
        let parent = s.create_thread("lead", "claude", None).unwrap();
        let create = |s: &Store| {
            s.create_remote_task("review", "codex", parent, None, "review", "")
                .unwrap()
        };
        let finish = |s: &Store, task: &str| {
            assert!(s
                .finish_remote_task(task, RemoteTaskOutcome::Completed, "done")
                .unwrap());
        };
        let (first, first_task) = create(&s);
        let (second, second_task) = create(&s);
        let (named, named_task) = create(&s);
        for task in [&first_task, &second_task, &named_task] {
            finish(&s, task);
        }
        // Older builds kept only the receipt, with no destination on the thread.
        for child in [first, second] {
            s.delete_kv(&runs_on_key(child)).unwrap();
            assert_eq!(s.kv(&runs_on_key(child)).unwrap(), None);
            assert!(check_local_resume(&s, &s.thread(child).unwrap().unwrap()).is_err());
        }
        set_runs_on(&s, named, "Studio").unwrap();
        for _ in 0..KEEP_REMOTE_TASK_HISTORY - 2 {
            create(&s);
        }
        drop(s);

        let s = Store::open(&path).unwrap();
        assert_eq!(
            s.recover_remote_tasks("restart").unwrap() as i64,
            KEEP_REMOTE_TASK_HISTORY - 2
        );
        assert!(s.remote_task(&first_task).unwrap().is_none());
        assert!(s.remote_task(&second_task).unwrap().is_some());
        finish(&s, &create(&s).1);
        finish(&s, &create(&s).1);
        assert!(s.remote_task(&second_task).unwrap().is_none());
        assert!(s.remote_task(&named_task).unwrap().is_none());
        for child in [first, second] {
            let row = s.thread(child).unwrap().unwrap();
            assert_eq!(check_local_resume(&s, &row).unwrap_err().code, "conflict");
        }
        assert_eq!(runs_on(&s, named).as_deref(), Some("Studio"));
        let local = s.create_thread("local", "codex", Some(parent)).unwrap();
        check_local_resume(&s, &s.thread(local).unwrap().unwrap()).unwrap();
    }

    #[test]
    fn remote_terminal_association_history_is_bounded_but_active_work_is_kept() {
        let s = Store::memory_db().unwrap();
        let parent = s.create_thread("lead", "claude", None).unwrap();
        for _ in 0..(KEEP_REMOTE_TASK_HISTORY + 5) {
            let (child, task) = s
                .create_remote_task("review", "codex", parent, None, "review", "mate")
                .unwrap();
            assert!(s
                .finish_remote_task(&task, RemoteTaskOutcome::Completed, "done")
                .unwrap());
            assert_eq!(s.thread(child).unwrap().unwrap().status, "done");
        }
        let count: i64 = s
            .conn
            .query_row("SELECT COUNT(*) FROM remote_tasks", [], |r| r.get(0))
            .unwrap();
        assert_eq!(count, KEEP_REMOTE_TASK_HISTORY);
    }

    #[test]
    fn unknown_remote_work_without_a_complete_binding_stays_unknown() {
        let s = Store::memory_db().unwrap();
        let parent = s.create_thread("lead", "claude", None).unwrap();
        let (_child, task) = s
            .create_remote_task("review", "codex", parent, None, "review", "mate")
            .unwrap();
        s.recover_remote_tasks("restart").unwrap();
        assert!(!s
            .finish_remote_task(&task, RemoteTaskOutcome::Completed, "must not attach")
            .unwrap());
        assert_eq!(s.remote_task(&task).unwrap().unwrap().state, "unknown");
    }

    #[test]
    fn an_unknown_member_kind_reads_back_unattributed_not_as_a_person() {
        let s = Store::memory_db().unwrap();
        s.create_chat("c", "t").unwrap();
        s.add_chat_member("c", &ChatMember::person("me", "Me"))
            .unwrap();
        s.conn
            .execute(
                "INSERT INTO chat_members(chat_id,id,kind,name,agent,origin_how,origin_member,added_at) VALUES('c','x','robot','X',NULL,'added_by','me',0)",
                [],
            )
            .unwrap();
        let m = s.chat_members("c").unwrap();
        assert_eq!(m[1].kind, MemberKind::Agent);
        assert_eq!(m[1].origin, None);
        assert_eq!(
            s.record_chat_usage("c", "x", "d", 1, 1, 1, 0).unwrap(),
            Attribution::Unattributed {
                why: Unattributed::NoOrigin
            }
        );
    }

    #[test]
    fn upgrading_the_queue_keeps_pending_ids_and_never_recycles_them() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("queue.db");
        let s = Store::open(&path).unwrap();
        let t = s.create_thread("Draft", "claude", None).unwrap();
        s.conn
            .execute_batch(
                "DROP TABLE turn_queue;
                 CREATE TABLE turn_queue(
                   id INTEGER PRIMARY KEY, thread_id INTEGER NOT NULL REFERENCES threads(id) ON DELETE CASCADE,
                   text TEXT NOT NULL, position INTEGER NOT NULL, created_at INTEGER NOT NULL, who TEXT);
                 CREATE INDEX turn_queue_thread ON turn_queue(thread_id, position);
                 PRAGMA user_version=58;",
            )
            .unwrap();
        let first = s.queue_add(t, "Earlier").unwrap();
        let last = s.queue_add_as(t, "Again", Some("PR watch")).unwrap();
        let before = s.queue_reorder(t, &[last.id, first.id]).unwrap();
        drop(s);
        let s = Store::open(&path).unwrap();
        assert_eq!(s.queue_list(t).unwrap(), before);
        assert!(s.queue_remove(last.id).unwrap());
        drop(s);
        let s = Store::open(&path).unwrap();
        let repeat = s.queue_add_as(t, "Again", Some("PR watch")).unwrap();
        assert!(repeat.id > last.id);
        assert_eq!(s.queue_list(t).unwrap()[0].id, first.id);
    }

    const CHAT_TABLES: [&str; 4] = ["thread_seen", "goals", "turn_queue", "turn_next"];

    fn tables(s: &Store) -> Vec<String> {
        CHAT_TABLES
            .iter()
            .filter(|t| {
                s.conn
                    .prepare("SELECT 1 FROM sqlite_master WHERE type='table' AND name=?1")
                    .unwrap()
                    .exists([t])
                    .unwrap()
            })
            .map(|t| t.to_string())
            .collect()
    }

    fn temp_db(tag: &str) -> std::path::PathBuf {
        std::env::temp_dir().join(format!(
            "sequence-{tag}-{}-{}.db",
            std::process::id(),
            now()
        ))
    }

    /// A panic between `SAVEPOINT` and its release rolls the savepoint back as it unwinds and leaves the connection
    /// in no transaction, so the next write commits. A raw `SAVEPOINT` would stay open and swallow every later write.
    #[test]
    fn a_savepoint_a_panic_unwinds_through_rolls_back_and_closes() {
        let path = temp_db("savepoint-panic");
        let s = Store::open(&path).unwrap();
        s.conn.execute_batch("CREATE TABLE sp(x INTEGER)").unwrap();
        let planted = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            let _open = Savepoint::new(&s.conn, "planted").unwrap();
            s.conn.execute("INSERT INTO sp VALUES (1)", []).unwrap();
            panic!("planted: a panic inside the savepoint");
        }));
        assert!(planted.is_err());
        assert!(s.conn.is_autocommit(), "the savepoint is still open");
        let kept = Savepoint::new(&s.conn, "kept").unwrap();
        s.conn.execute("INSERT INTO sp VALUES (2)", []).unwrap();
        kept.release().unwrap();
        drop(s);
        let again = Store::open(&path).unwrap();
        let rows: Vec<i64> = again
            .conn
            .prepare("SELECT x FROM sp")
            .unwrap()
            .query_map([], |r| r.get(0))
            .unwrap()
            .collect::<rusqlite::Result<_>>()
            .unwrap();
        assert_eq!(rows, [2]);
        drop(again);
        let _ = std::fs::remove_file(&path);
    }

    /// The outermost `RELEASE` is the commit, and it can fail (here a deferred foreign key; in the field a full disk).
    /// The savepoint then rolls back rather than stay open, so the next write on the connection still commits.
    #[test]
    fn a_savepoint_whose_release_fails_rolls_back_and_closes() {
        let path = temp_db("savepoint-release");
        let s = Store::open(&path).unwrap();
        s.conn
            .execute_batch(
                "PRAGMA foreign_keys=ON;
                 CREATE TABLE sp_parent(id INTEGER PRIMARY KEY);
                 CREATE TABLE sp_child(
                     parent INTEGER REFERENCES sp_parent(id) DEFERRABLE INITIALLY DEFERRED
                 );",
            )
            .unwrap();
        let orphan = Savepoint::new(&s.conn, "orphan").unwrap();
        s.conn
            .execute("INSERT INTO sp_child VALUES (99)", [])
            .unwrap();
        assert!(
            orphan.release().is_err(),
            "the deferred key fails the release"
        );
        assert!(s.conn.is_autocommit(), "the savepoint is still open");
        s.conn
            .execute("INSERT INTO sp_parent VALUES (1)", [])
            .unwrap();
        drop(s);
        let again = Store::open(&path).unwrap();
        let kept: (i64, i64) = again
            .conn
            .query_row(
                "SELECT (SELECT COUNT(*) FROM sp_parent), (SELECT COUNT(*) FROM sp_child)",
                [],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .unwrap();
        assert_eq!(kept, (1, 0));
        drop(again);
        let _ = std::fs::remove_file(&path);
    }

    #[test]
    fn a_fresh_store_starts_at_schema_36_with_the_chat_tables() {
        let path = temp_db("fresh36");
        let s = Store::open(&path).unwrap();
        assert_eq!(user_version(&s.conn).unwrap(), SCHEMA_VERSION);
        assert_eq!(tables(&s), CHAT_TABLES);
        drop(s);
        let _ = std::fs::remove_file(path);
    }

    #[test]
    fn a_schema_35_store_migrates_to_36_and_counts_its_history_as_seen() {
        let path = temp_db("old35");
        let s = Store::open(&path).unwrap();
        let t = s.create_thread("nova-pricing", "claude", None).unwrap();
        s.add_message(t, "user", "text", "Draft the tiers").unwrap();
        let newest = s.add_message(t, "agent", "text", "Three tiers.").unwrap();
        let quiet = s.create_thread("empty", "claude", None).unwrap();
        s.conn
            .execute_batch(
                "DROP TABLE thread_seen; DROP TABLE goals; DROP TABLE turn_queue; DROP TABLE turn_next;
                 PRAGMA user_version=35;",
            )
            .unwrap();
        drop(s);
        let s = Store::open(&path).unwrap();
        assert_eq!(user_version(&s.conn).unwrap(), SCHEMA_VERSION);
        assert_eq!(tables(&s), CHAT_TABLES);
        let u = s.thread_unread(Some(&[t, quiet])).unwrap();
        assert_eq!(
            (u[0].last_seen_id, u[0].unread),
            (newest, 0),
            "an upgrade lights no row"
        );
        assert_eq!((u[1].last_seen_id, u[1].unread), (0, 0));
        drop(s);
        let _ = std::fs::remove_file(path);
    }

    fn cols(s: &Store, table: &str) -> Vec<String> {
        s.conn
            .prepare(&format!("SELECT name FROM pragma_table_info('{table}')"))
            .unwrap()
            .query_map([], |r| r.get(0))
            .unwrap()
            .collect::<Result<_>>()
            .unwrap()
    }

    fn search_tables(s: &Store) -> Vec<String> {
        s.conn
            .prepare("SELECT name FROM sqlite_master WHERE name IN ('search_docs','search_fts') ORDER BY name")
            .unwrap()
            .query_map([], |r| r.get(0))
            .unwrap()
            .collect::<Result<_>>()
            .unwrap()
    }

    #[test]
    fn a_schema_36_store_migrates_to_37_and_its_goals_and_tickets_read_without_the_new_fields() {
        let path = temp_db("old36");
        let s = Store::open(&path).unwrap();
        let t = s.create_thread("nova-pricing", "claude", None).unwrap();
        let g = s.goal_set(t, "Pricing editor live", vec![]).unwrap();
        let ticket = s
            .file_ticket(&crate::tickets::NewTicket {
                kind: crate::tickets::TicketType::Backend,
                title: "Seat checkout".into(),
                spec: "s".into(),
                checks: vec![],
                acceptance: vec![],
                role: None,
                agent: String::new(),
                model: String::new(),
                parent: None,
                actor: "person".into(),
            })
            .unwrap();
        s.conn
            .execute_batch(
                "ALTER TABLE goals DROP COLUMN due_at; ALTER TABLE tickets DROP COLUMN priority;
                 ALTER TABLE tickets DROP COLUMN captain; ALTER TABLE tickets DROP COLUMN prompt;
                 ALTER TABLE tickets DROP COLUMN spec_by; PRAGMA user_version=36;",
            )
            .unwrap();
        drop(s);
        let s = Store::open(&path).unwrap();
        assert_eq!(user_version(&s.conn).unwrap(), SCHEMA_VERSION);
        assert!(cols(&s, "goals").contains(&"due_at".to_string()));
        for c in ["priority", "captain", "prompt", "spec_by"] {
            assert!(cols(&s, "tickets").contains(&c.to_string()), "{c}");
        }
        assert_eq!(s.goal_get(t).unwrap().unwrap().due_at, None);
        assert_eq!(s.goal_due(g.id.unwrap(), Some(5)).unwrap().due_at, Some(5));
        assert_eq!(s.ticket(ticket.id).unwrap().unwrap().title, "Seat checkout");
        drop(s);
        let _ = std::fs::remove_file(path);
    }

    fn found(s: &Store, q: &str) -> usize {
        s.search(&crate::search::Query {
            query: q.into(),
            ..Default::default()
        })
        .unwrap()
        .total
    }

    #[test]
    fn a_fresh_store_starts_at_schema_38_with_the_search_index() {
        let path = temp_db("fresh38");
        let s = Store::open(&path).unwrap();
        assert_eq!(user_version(&s.conn).unwrap(), SCHEMA_VERSION);
        assert_eq!(search_tables(&s), ["search_docs", "search_fts"]);
        drop(s);
        let _ = std::fs::remove_file(path);
    }

    #[test]
    fn a_schema_36_store_migrates_to_38_and_indexes_what_it_holds() {
        let path = temp_db("old36search");
        let s = Store::open(&path).unwrap();
        let t = s.create_thread("nova-pricing", "claude", None).unwrap();
        s.add_message(t, "user", "text", "Lower the pricing")
            .unwrap();
        s.add_artifact(t, "b", "Pricing brief", "", "doc", "markdown", "Team seats")
            .unwrap();
        s.remember("global", "pricing", "Keep a free tier", "claude")
            .unwrap();
        let triggers: Vec<String> = s
            .conn
            .prepare("SELECT name FROM sqlite_master WHERE type='trigger' AND name LIKE 'search%'")
            .unwrap()
            .query_map([], |r| r.get(0))
            .unwrap()
            .collect::<Result<_>>()
            .unwrap();
        for t in &triggers {
            s.conn.execute_batch(&format!("DROP TRIGGER {t};")).unwrap();
        }
        s.conn
            .execute_batch(
                "DROP TABLE search_fts; DROP TABLE search_docs; DELETE FROM app_kv WHERE key='search.messages';
                 PRAGMA user_version=36;",
            )
            .unwrap();
        drop(s);
        let s = Store::open(&path).unwrap();
        assert_eq!(user_version(&s.conn).unwrap(), SCHEMA_VERSION);
        assert_eq!(search_tables(&s), ["search_docs", "search_fts"]);
        assert_eq!(found(&s, "pricing"), 3, "the message, the doc and the note");
        drop(s);
        // Run again over a store that has them (a step that is run twice keeps what it indexed).
        let s = Store::open(&path).unwrap();
        s.conn.execute_batch("PRAGMA user_version=36;").unwrap();
        drop(s);
        let s = Store::open(&path).unwrap();
        assert_eq!(found(&s, "pricing"), 3);
        drop(s);
        let _ = std::fs::remove_file(path);
    }

    /// A folder of its own holding a store one version older than this build, with one thread in it.
    fn older_store(tag: &str) -> (std::path::PathBuf, std::path::PathBuf, i64) {
        let dir =
            std::env::temp_dir().join(format!("sequence-{tag}-{}-{}", std::process::id(), now()));
        std::fs::create_dir_all(&dir).unwrap();
        let db = dir.join("sequence.db");
        let old = SCHEMA_VERSION - 1;
        let s = Store::open(&db).unwrap();
        s.create_thread("Keep me", "claude", None).unwrap();
        s.conn
            .execute_batch(&format!("PRAGMA user_version={old};"))
            .unwrap();
        drop(s);
        (dir, db, old)
    }

    fn files(dir: &Path) -> Vec<String> {
        let mut v: Vec<String> = std::fs::read_dir(dir)
            .unwrap()
            .flatten()
            .map(|e| e.file_name().to_string_lossy().into_owned())
            .filter(|n| n.contains(".bak-v"))
            .collect();
        v.sort();
        v
    }

    #[test]
    fn an_older_store_is_backed_up_before_it_upgrades_and_the_newest_two_copies_stay() {
        let (dir, db, old) = older_store("backup");
        std::fs::write(dir.join("sequence.db.bak-v20"), "older").unwrap();
        std::fs::write(dir.join("sequence.db.bak-v30"), "old").unwrap();
        std::fs::write(dir.join("other.db.bak-v1"), "not this store's").unwrap();
        let s = Store::open(&db).unwrap();
        assert_eq!(user_version(&s.conn).unwrap(), SCHEMA_VERSION);
        let copy = dir.join(format!("sequence.db.bak-v{old}"));
        let bak = Connection::open(&copy).unwrap();
        assert_eq!(
            user_version(&bak).unwrap(),
            old,
            "the copy is the store before the upgrade"
        );
        let kept: i64 = bak
            .query_row(
                "SELECT count(*) FROM threads WHERE title='Keep me'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(kept, 1);
        drop(bak);
        assert_eq!(
            files(&dir),
            [
                "other.db.bak-v1".to_string(),
                "sequence.db.bak-v30".into(),
                format!("sequence.db.bak-v{old}")
            ],
            "the newest two copies of this store stay, and nothing half written is left"
        );
        drop(s);
        // An up-to-date store opens without a copy; a new one has nothing to keep.
        drop(Store::open(&db).unwrap());
        let fresh = dir.join("fresh.db");
        drop(Store::open(&fresh).unwrap());
        assert_eq!(files(&dir).len(), 3);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn a_backup_that_cannot_be_written_stops_the_upgrade_with_a_plain_error() {
        let (dir, db, old) = older_store("nobackup");
        // A folder where the copy would go: the copy cannot land there.
        std::fs::create_dir_all(dir.join(format!("sequence.db.bak-v{old}")).join("x")).unwrap();
        let e = Store::open(&db)
            .err()
            .expect("no upgrade without its backup");
        let said = e.to_string();
        assert!(
            said.starts_with(&format!(
                "The store was not upgraded from version {old}: its backup "
            )) && said.ends_with("Nothing was changed."),
            "{said}"
        );
        let raw = Connection::open(&db).unwrap();
        assert_eq!(
            user_version(&raw).unwrap(),
            old,
            "the store stays as it was"
        );
        drop(raw);
        assert!(
            std::fs::read_dir(&dir)
                .unwrap()
                .flatten()
                .all(|e| !e.file_name().to_string_lossy().contains(".tmp-")),
            "no temporary copy is left"
        );
        let _ = std::fs::remove_dir_all(dir);
    }

    /// Spaces slice 2 (schema 41): a v40 store gains `threads.workspace` and a Personal workspace (local id until a
    /// circle), and each thread lands in the first workspace linking its project, else Personal; so does a new one.
    #[test]
    fn a_v40_store_gains_personal_and_each_thread_lands_in_its_projects_first_workspace() {
        let path = temp_db("v40-spaces");
        let s = Store::open(&path).unwrap();
        let a = s.create_workspace("A", "me").unwrap().id;
        let b = s.create_workspace("B", "me").unwrap().id;
        for (ws, at) in [(&b, 2), (&a, 1)] {
            s.conn.execute("INSERT INTO workspace_projects(workspace,project,linked_at) VALUES(?1,'/p1',?2)", params![ws, at]).unwrap();
        }
        let linked = s
            .create_thread_as("p1", "claude", None, "chat", Some("/p1"))
            .unwrap();
        let unlinked = s
            .create_thread_as("p9", "claude", None, "chat", Some("/p9"))
            .unwrap();
        let loose = s.create_thread("loose", "claude", None).unwrap();
        // The v40 shape: no Personal, no `threads.workspace`, no `workspaces.personal`.
        s.conn
            .execute_batch(
                "DROP TRIGGER IF EXISTS threads_workspace; DROP INDEX IF EXISTS workspaces_one_personal;
                 DELETE FROM project_members WHERE project IN (SELECT 'workspace:'||id FROM workspaces WHERE personal=1);
                 DELETE FROM workspaces WHERE personal=1;
                 ALTER TABLE threads DROP COLUMN workspace; ALTER TABLE workspaces DROP COLUMN personal;
                 ALTER TABLE workspaces DROP COLUMN personal_local;
                 PRAGMA user_version=40;",
            )
            .unwrap();
        drop(s);
        let s = Store::open(&path).unwrap();
        assert_eq!(user_version(&s.conn).unwrap(), SCHEMA_VERSION);
        let personal: Vec<(String, String)> = s
            .conn
            .prepare("SELECT id,name FROM workspaces WHERE personal=1")
            .unwrap()
            .query_map([], |r| Ok((r.get(0)?, r.get(1)?)))
            .unwrap()
            .collect::<rusqlite::Result<_>>()
            .unwrap();
        assert_eq!(personal.len(), 1, "one Personal: {personal:?}");
        let (pid, name) = &personal[0];
        assert!(
            pid.starts_with("personal-local-") && name == "Personal",
            "{pid} {name}"
        );
        let ws = |t: i64| -> Option<String> {
            s.conn
                .query_row("SELECT workspace FROM threads WHERE id=?1", [t], |r| {
                    r.get(0)
                })
                .unwrap()
        };
        assert_eq!(
            ws(linked),
            Some(a.clone()),
            "the first workspace that linked /p1"
        );
        assert_eq!(
            ws(unlinked).as_ref(),
            Some(pid),
            "a project no workspace links"
        );
        assert_eq!(ws(loose).as_ref(), Some(pid), "a projectless thread");
        let new = s.create_thread("after", "claude", None).unwrap();
        assert_eq!(
            ws(new).as_ref(),
            Some(pid),
            "a thread made after the upgrade is placed too"
        );
        drop(s);
        let _ = std::fs::remove_file(path);
    }

    #[test]
    fn has_other_non_dm_thread_skips_own_and_dms() {
        let s = Store::memory_db().unwrap();
        assert!(!s.has_other_non_dm_thread(None).unwrap());
        let dm = s.create_thread("DM", "claude", None).unwrap();
        s.set_kv(&crate::teammates::dm_thread_key(dm), "pilot-1")
            .unwrap();
        assert!(!s.has_other_non_dm_thread(None).unwrap());
        assert!(!s.has_other_non_dm_thread(Some(dm)).unwrap());
        let ch = s.create_thread("Channel", "claude", None).unwrap();
        assert!(s.has_other_non_dm_thread(Some(dm)).unwrap());
        assert!(!s.has_other_non_dm_thread(Some(ch)).unwrap());
        let ch2 = s.create_thread("Channel 2", "claude", None).unwrap();
        assert!(s.has_other_non_dm_thread(Some(ch)).unwrap());
        assert!(s.has_other_non_dm_thread(Some(ch2)).unwrap());
    }

    /// The coding thread's panel lost how full its context was once its run ended. The thread keeps
    /// how full its context was at the last usage that said so, through either event path, so a thread opened after
    /// its run still shows it; a usage with no window keeps what was there, and a thread with none has none.
    #[test]
    fn a_thread_keeps_its_last_context_from_its_usage_events() {
        let s = Store::memory_db().unwrap();
        let t = s.create_thread("Fix the typo", "claude", None).unwrap();
        let other = s.create_thread("Other", "claude", None).unwrap();
        let usage = |used: u64, window: u64| AgentEvent::Usage {
            input_tokens: 10,
            output_tokens: 5,
            cache_read_tokens: 100,
            cache_creation_tokens: 3,
            reasoning_tokens: 0,
            context_tokens: used,
            context_window: window,
            calls: Default::default(),
            cost_micro_usd: None,
        };
        assert_eq!(s.thread_context(t), None, "control: no usage yet");
        s.record_run_event_id("r1", t, "claude", "d1", &usage(50_000, 200_000))
            .unwrap();
        assert_eq!(s.thread_context(t), Some((50_000, 200_000)));
        s.record_event_id(t, "claude", "d1", &usage(0, 0)).unwrap();
        assert_eq!(
            s.thread_context(t),
            Some((50_000, 200_000)),
            "a usage that says nothing keeps the last"
        );
        s.record_event_id(t, "claude", "d1", &usage(90_000, 200_000))
            .unwrap();
        assert_eq!(
            s.thread_context(t),
            Some((90_000, 200_000)),
            "the newest wins"
        );
        s.record_event_id(t, "claude", "d1", &usage(30_000, 0))
            .unwrap();
        assert_eq!(
            s.thread_context(t),
            Some((30_000, 200_000)),
            "reuse the last window"
        );
        assert_eq!(s.thread_context(other), None, "only that thread");
    }

    /// Schema 54: opening a v53 store without the ranged chat read indexes migrates it to v54, creates all five
    /// indexes even when malformed JSON rows exist in `messages`, and preserves existing rows.
    #[test]
    fn a_v53_store_migrates_to_v54_with_chat_range_indexes() {
        let dir = tempfile::TempDir::new().unwrap();
        let db = dir.path().join("sequence.db");
        let s = Store::open(&db).unwrap();
        let t = s.create_thread("Old", "claude", None).unwrap();
        let m1 = s.add_message(t, "user", "text", "hello").unwrap();
        s.toggle_reaction(t, m1, "me", "👍").unwrap();
        s.note_reply(t, m1, "me").unwrap();
        let m2 = s.add_message(t, "user", "text", "reply").unwrap();
        s.add_artifact(t, "p.md", "Plan", "/repo/p.md", "doc", "markdown", "hi")
            .unwrap();
        // Malformed JSON rows must never break expression-index creation on upgrade or later inserts.
        s.add_message(t, "system", "reaction", "not-json").unwrap();
        s.add_message(t, "agent", "step", "{broken").unwrap();
        let indexes = [
            "artifacts_thread_at",
            "messages_thread_reply_stream",
            "messages_thread_reaction_msg",
            "messages_thread_edited_target",
            "messages_thread_card_answer",
        ];
        for idx in indexes {
            s.conn
                .execute_batch(&format!("DROP INDEX IF EXISTS {idx};"))
                .unwrap();
        }
        s.conn.execute_batch("PRAGMA user_version=53;").unwrap();
        drop(s);

        let migrated = Store::open(&db).unwrap();
        assert_eq!(user_version(&migrated.conn).unwrap(), SCHEMA_VERSION);
        for idx in indexes {
            let exists: bool = migrated
                .conn
                .query_row(
                    "SELECT EXISTS(SELECT 1 FROM sqlite_master WHERE type='index' AND name=?1)",
                    [idx],
                    |r| r.get(0),
                )
                .unwrap();
            assert!(exists, "v54 migration must create index {idx}");
        }
        assert_eq!(
            migrated.thread_replies_in(t, m2, m2).unwrap().get(&m2),
            Some(&m1),
            "existing replies survive migration"
        );
        assert_eq!(
            migrated.thread_reactions_in(t, "me", m1, m1).unwrap()[&m1].len(),
            1,
            "existing reactions survive migration"
        );
        // Inserts with malformed JSON still succeed after v54 partial indexes exist.
        migrated
            .add_message(t, "system", "reaction", "still-not-json")
            .unwrap();
        migrated
            .add_message(t, "agent", "step", "also-broken")
            .unwrap();
    }
}
