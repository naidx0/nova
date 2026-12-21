//! The memory operation log (MEMORY-SYNC S5, no network). Every change to a note appends one operation in the same
//! transaction as the change and its history row: the note's uid, this device's gap-free `seq`, a hybrid logical clock,
//! the hash of the device's previous operation, and the note after the change with every place named by a portable id
//! (a workspace's, chat's or Pilot's uid, a project's git remote). Folding a set of operations in (hlc, device) order
//! gives the same tables on every device whatever order they arrived in ([`rebuild`]). A note kept on this device only
//! logs to the `local` chain, which is never offered to another device.
use super::*;
use std::collections::{BTreeMap, BTreeSet, HashSet};

/// The chain of notes that never leave this device.
const LOCAL: &str = "local";
const HEAD_DOMAIN: &str = "seq-sync/v1/head\n";
const PURGES: &str = "kind IN ('purged','erase')";

/// One change to one note, as devices exchange it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MemOp {
    pub device: String,
    pub seq: i64,
    /// Milliseconds since 1970 shifted left 16 bits, plus a counter: later than every operation this device had seen.
    pub hlc: i64,
    pub uid: String,
    /// The history op it records (create, edit, delete, restore, supersede, review, purged), touch (pin, topic or
    /// aliases, no history row) or erase (a removed bot's note, history and all).
    pub kind: String,
    /// The hash of the text version it was made from (the note's newest create or edit); two edits of one parent are
    /// a conflict ([`Store::mem_conflicts`]).
    pub parent: String,
    /// The note after the change in portable ids (JSON); cut to its history fields once the note is purged.
    pub body: String,
    pub body_hash: String,
    pub prev_hash: String,
    pub hash: String,
}

/// The newest operation of one device: what it signs when it sends.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Head {
    pub device: String,
    pub seq: i64,
    pub hash: String,
}

/// The steps [`Store::count_steps`] counted so far. Counting ends when this drops, a panic in the counted block
/// included: the handler stays on the connection and counts nothing until the next `count_steps` replaces it.
#[cfg(any(test, feature = "testing"))]
#[derive(Default)]
pub struct Steps {
    n: std::sync::Arc<std::sync::atomic::AtomicU64>,
    on: std::sync::Arc<std::sync::atomic::AtomicBool>,
}

#[cfg(any(test, feature = "testing"))]
impl Steps {
    pub fn get(&self) -> u64 {
        self.n.load(std::sync::atomic::Ordering::Relaxed)
    }
}

#[cfg(any(test, feature = "testing"))]
impl Drop for Steps {
    fn drop(&mut self) {
        self.on.store(false, std::sync::atomic::Ordering::Relaxed);
    }
}

/// What [`Store::mem_provenance`] found for one note: its newest operation and whether the log proves the text.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
pub struct Provenance {
    pub id: i64,
    pub uid: String,
    /// `verified`, `altered`, `broken` or `unlogged`.
    pub state: &'static str,
    /// Who wrote the newest version, and when (unix seconds).
    pub by: String,
    pub at: i64,
    /// The harness's source tag (`run:<id>` for a Pilot's run note; empty for a person's own).
    pub source: String,
    /// The device chain and position of the newest operation, and its hash.
    pub device: String,
    pub seq: i64,
    pub hash: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SignedHead {
    pub head: Head,
    /// The signer's ed25519 public key in hex: the machine key seq-vault keeps.
    pub key: String,
    pub sig: String,
}

impl Head {
    fn message(&self) -> Vec<u8> {
        format!("{HEAD_DOMAIN}{}\n{}\n{}", self.device, self.seq, self.hash).into_bytes()
    }

    /// Signed by this machine's key: `key` is its public half in hex, `sign` its signer (`seq_peer::id::Identity::sign`).
    pub fn sign(self, key: &str, sign: impl FnOnce(&[u8]) -> [u8; 64]) -> SignedHead {
        let sig = sign(&self.message())
            .iter()
            .map(|b| format!("{b:02x}"))
            .collect();
        SignedHead {
            head: self,
            key: key.into(),
            sig,
        }
    }
}

impl SignedHead {
    /// Refuse a head signed by a key that is not `known` (a member of the device circle) or whose signature `check`
    /// (`seq_peer::id::verify`) does not accept over this head.
    pub fn verify(
        &self,
        known: impl Fn(&str) -> bool,
        check: impl Fn(&str, &[u8], &[u8; 64]) -> bool,
    ) -> Result<(), String> {
        if !known(&self.key) {
            return Err(format!(
                "The head of device {} is signed by a key outside the circle.",
                self.head.device
            ));
        }
        match sig64(&self.sig) {
            Some(sig) if check(&self.key, &self.head.message(), &sig) => Ok(()),
            _ => Err(format!(
                "The head of device {} does not match its signature.",
                self.head.device
            )),
        }
    }
}

/// A signature in hex, as [`Head::sign`] writes it; `None` when it is not 64 bytes of hex.
pub(super) fn sig64(hex: &str) -> Option<[u8; 64]> {
    (hex.len() == 128 && hex.is_ascii())
        .then(|| {
            (0..64)
                .map(|i| u8::from_str_radix(&hex[2 * i..2 * i + 2], 16).ok())
                .collect::<Option<Vec<u8>>>()
        })
        .flatten()
        .and_then(|v| v.try_into().ok())
}

/// The note in an operation; every field defaults, so a purged note's cut body still reads.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
struct Body {
    owner_kind: String,
    owner: String,
    layer: String,
    key: String,
    home: Option<String>,
    text: String,
    kind: String,
    source: String,
    pinned: bool,
    version: i64,
    created_at: i64,
    updated_at: i64,
    valid_until: Option<i64>,
    deleted_at: Option<i64>,
    superseded_by: Option<String>,
    reviewed: bool,
    topic: String,
    aliases: String,
    origin: Origin,
    local_only: bool,
    by: String,
    at: i64,
    erase: bool,
}

/// A project folder's portable key: its git remote (host and path, no credentials, scheme, port or `.git`) and the path
/// inside the repository after `#`, or with no remote a hash of the folder path (never the path itself).
pub fn project_key(folder: &str) -> String {
    let norm = |s: &str| {
        s.trim()
            .replace('\\', "/")
            .trim_end_matches('/')
            .to_lowercase()
    };
    let path = std::path::Path::new(folder.trim());
    for dir in path.ancestors() {
        let dot = dir.join(".git");
        let config = match std::fs::read_to_string(&dot) {
            Ok(f) => {
                let git = dir.join(f.trim().trim_start_matches("gitdir:").trim());
                match std::fs::read_to_string(git.join("commondir")) {
                    Ok(common) => git.join(common.trim()).join("config"),
                    Err(_) => git.join("config"),
                }
            }
            Err(_) if dot.is_dir() => dot.join("config"),
            Err(_) => continue,
        };
        let text = std::fs::read_to_string(config).unwrap_or_default();
        let Some(remote) = config_remote(&text).and_then(remote) else {
            break;
        };
        let inner = norm(&path.strip_prefix(dir).unwrap_or(path).to_string_lossy());
        return match inner.is_empty() {
            true => format!("git:{remote}"),
            false => format!("git:{remote}#{inner}"),
        };
    }
    path_key(folder)
}

/// A folder's key from its path alone, `path:<hash>`, without looking at the folder: for another computer's folder.
pub fn path_key(folder: &str) -> String {
    let norm = folder
        .trim()
        .replace('\\', "/")
        .trim_end_matches('/')
        .to_lowercase();
    format!("path:{}", &crate::proof::sha256_hex(norm.as_bytes())[..32])
}

/// A git remote URL as the repository it names, `host/owner/repo` in lower case, the same for its ssh, https,
/// scp-like and `.git` spellings (no user, password, scheme or port); `None` for text that names no repository. The
/// sidebar groups one repository's threads from every computer by it.
pub fn git_remote_identity(url: &str) -> Option<String> {
    remote(url.trim())
}

/// A repository as one computer reports it to another (`host/path`, the part of a `git:` [`project_key`] before
/// `#`), in canonical form; `None` for anything else, a remote URL or a path included.
pub fn repo_identity(id: &str) -> Option<String> {
    let id = id.trim();
    let (host, _) = id.split_once('/')?;
    if matches!(host, "" | "." | ".." | "~") || id.contains([':', '@', '\\', '?', '#']) {
        return None;
    }
    remote(&format!("https://{id}"))
}

/// The repository of a [`project_key`]: a `git:` key without the folder inside it (after `#`); a `path:` key as it is.
pub fn project_repo(key: &str) -> &str {
    match key.strip_prefix("git:") {
        Some(_) => key.split_once('#').map_or(key, |(repo, _)| repo),
        None => key,
    }
}

fn config_remote(text: &str) -> Option<&str> {
    let mut section = None;
    let mut first = None;
    for line in text.lines().map(str::trim) {
        // A continued value can make the next physical line look like a section or URL.
        if line.ends_with('\\') {
            return None;
        }
        if line.starts_with('[') {
            section = remote_section(line);
            continue;
        }
        let (Some(name), Some((key, value))) = (section, line.split_once('=')) else {
            continue;
        };
        if !key.trim_end().eq_ignore_ascii_case("url") {
            continue;
        }
        let value = value.trim();
        let url = match value.strip_prefix('"') {
            Some(quoted) => {
                let (url, tail) = quoted.split_once('"')?;
                if !config_line_end(tail) {
                    return None;
                }
                url
            }
            None => value.split([';', '#']).next()?.trim_end(),
        };
        if name == "origin" {
            return Some(url);
        }
        first.get_or_insert(url);
    }
    first
}

fn config_line_end(tail: &str) -> bool {
    let tail = tail.trim_start();
    tail.is_empty() || tail.starts_with([';', '#'])
}

fn remote_section(line: &str) -> Option<&str> {
    let (section, tail) = line.strip_prefix('[')?.split_once("\"]")?;
    if !config_line_end(tail) {
        return None;
    }
    let (kind, name) = section.split_once(char::is_whitespace)?;
    let name = name.trim_start().strip_prefix('"')?;
    (kind.eq_ignore_ascii_case("remote") && !name.is_empty()).then_some(name)
}

/// Only network URLs and scp-like remotes can supply a portable identity.
fn remote(url: &str) -> Option<String> {
    let url = url.split(['?', '#']).next()?;
    let (prefix, rest) = url.split_once(':')?;
    if url.contains(['\\', '"']) || url.contains(char::is_control) {
        return None;
    }
    let scheme = matches!(
        prefix.to_ascii_lowercase().as_str(),
        "https" | "http" | "ssh" | "git" | "git+ssh" | "ssh+git"
    );
    let parsed;
    let (host, path) = if let Some(rest) = rest.strip_prefix("//") {
        if !scheme || rest.starts_with('/') {
            return None;
        }
        parsed = url::Url::parse(url).ok()?;
        (parsed.host_str()?, parsed.path())
    } else {
        // A drive letter is ambiguous even for drive-relative paths like C:repo.
        if prefix.len() <= 1
            || prefix.contains('/')
            || prefix.contains(char::is_whitespace)
            || rest.starts_with(':')
            || rest.contains('@')
            || prefix.eq_ignore_ascii_case("file")
            || (scheme && rest.starts_with('/'))
        {
            return None;
        }
        (prefix.rsplit('@').next()?, rest)
    };
    let path = path.trim_matches('/');
    let path = path.strip_suffix(".git").unwrap_or(path);
    (!host.is_empty() && !path.is_empty()).then(|| format!("{host}/{path}").to_lowercase())
}

/// The portable id of a local workspace, chat or Pilot (made on first use) or of a project's layer key.
/// The portable id `local` already has, without making one.
fn uid_known(
    c: &rusqlite::Connection,
    kind: &str,
    local: &str,
) -> rusqlite::Result<Option<String>> {
    c.prepare_cached("SELECT uid FROM sync_uids WHERE kind=?1 AND local=?2")?
        .query_row([kind, local], |r| r.get(0))
        .optional()
}

fn pilot_uid_hex(c: &rusqlite::Connection, id: &str) -> rusqlite::Result<Option<String>> {
    let row: Option<String> = c
        .query_row("SELECT profile FROM teammates WHERE id=?1", [id], |r| {
            r.get(0)
        })
        .optional()?;
    let Some(json) = row else {
        return Ok(None);
    };
    let Ok(val) = crate::json_from_str::<serde_json::Value>(&json) else {
        return Ok(None);
    };
    Ok(val
        .get("pilot_uid")
        .and_then(|v| v.as_str())
        .and_then(|s| crate::ids::UuidV7::parse(s).ok())
        .map(|u| u.compact_hex()))
}

/// A legacy thread with no stored mapping derives its portable id from its row: `legacy_thread_room_id(id, created_at)` as plain hex (the derivation a
/// backfilled room takes). Its `rooms.room_uid` is not used: a peer chat's is shared between people, and each
/// computer's copy of that chat is its own row.
fn thread_uid_hex(c: &rusqlite::Connection, local: &str) -> rusqlite::Result<Option<String>> {
    let Ok(id) = local.parse::<i64>() else {
        return Ok(None);
    };
    let at: Option<i64> = c
        .query_row("SELECT created_at FROM threads WHERE id=?1", [id], |r| {
            r.get(0)
        })
        .optional()?;
    Ok(at.map(|at| {
        crate::ids::legacy_thread_room_id(id, at)
            .as_str()
            .replace('-', "")
    }))
}

/// The portable id `local` of `kind` gets the first time it needs one, derived from the record itself so that two
/// computers holding the same record derive the same id: a project's key, a Pilot's `pilot_uid` (or the id a legacy
/// profile's would be), a preference's key, a thread's id and creation time, a workspace's id and creation time. A record this computer
/// does not hold is derived from this device and its local id: stable here, never another computer's.
fn derived_uid(c: &rusqlite::Connection, kind: &str, local: &str) -> rusqlite::Result<String> {
    use crate::ids::deterministic_uuid;
    let found = match kind {
        "project" => Some(project_key(local.trim_start_matches("project:"))),
        PILOT_KIND => match pilot_uid_hex(c, local)? {
            Some(u) => Some(u),
            None => crate::ids::legacy_pilot_id(local).compact_hex().ok(),
        },
        "pref" => Some(deterministic_uuid("pref", local).compact_hex()),
        "thread" => match uid_known(c, "chat", local)? {
            Some(uid) => Some(uid),
            None => thread_uid_hex(c, local)?,
        },
        "chat" => thread_uid_hex(c, local)?,
        "workspace" => c
            .query_row(
                "SELECT created_at FROM workspaces WHERE id=?1",
                [local],
                |r| r.get::<_, i64>(0),
            )
            .optional()?
            .map(|at| deterministic_uuid("workspace", &format!("{local}\n{at}")).compact_hex()),
        _ => None,
    };
    match found {
        Some(u) => Ok(u),
        None => Ok(deterministic_uuid(kind, &format!("{}\n{local}", device(c)?)).compact_hex()),
    }
}

fn uid_of(c: &rusqlite::Connection, kind: &str, local: &str) -> rusqlite::Result<String> {
    let get = || uid_known(c, kind, local);
    if let Some(u) = get()? {
        return Ok(u);
    }
    let chosen = derived_uid(c, kind, local)?;
    c.execute(
        "INSERT INTO sync_uids(kind,local,uid) VALUES(?1,?2,?3)",
        params![kind, local, chosen],
    )?;
    get().map(Option::unwrap_or_default)
}

fn known_local(
    c: &rusqlite::Connection,
    kind: &str,
    uid: &str,
) -> rusqlite::Result<Option<String>> {
    let local = c
        .prepare_cached(
            "SELECT local FROM sync_uids WHERE kind=?1 AND uid=?2 ORDER BY local LIMIT 1",
        )?
        .query_row([kind, uid], |r| r.get(0))
        .optional()?;
    if local.is_some() || !matches!(kind, "chat" | "thread") {
        return Ok(local);
    }
    // Two devices may have opened the same Pilot independently. Keep each one's outbound id.
    c.prepare_cached("SELECT CAST(thread_id AS TEXT) FROM sync_dm_alias WHERE uid=?1")?
        .query_row([uid], |r| r.get(0))
        .optional()
}

/// The local id a portable one names here; one this device does not know stays as it came.
fn local_of(c: &rusqlite::Connection, kind: &str, uid: &str) -> rusqlite::Result<String> {
    Ok(known_local(c, kind, uid)?.unwrap_or_else(|| uid.to_string()))
}

/// A chat message's portable body (`msg` ops): its thread's uid, the title and agent a first sighting materializes
/// the thread with, then role, kind, text and time. The thread's own state travels in `thread` ops ([`ThreadBody`]).
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
struct MsgBody {
    thread: String,
    title: String,
    agent: String,
    role: String,
    kind: String,
    body: String,
    created_at: i64,
    /// The Pilot whose DM the thread is (its id, the same on every computer): the message lands in that Pilot's DM.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    dm: Option<String>,
}

/// A thread's portable state (`thread` ops, uid = the thread's): what the person sees of it on each of their
/// computers. The newest op of a thread wins. Its run status, folder, workspace and worktree are this computer's.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
struct ThreadBody {
    title: String,
    agent: String,
    kind: String,
    /// What it is about: the icon it wears (`naming::TOPICS`).
    topic: String,
    created_at: i64,
    settled_at: Option<i64>,
    color: Option<String>,
    pinned: bool,
    archived: bool,
    /// The thread it is a side thread of, by uid.
    parent: Option<String>,
    /// The Pilot whose DM it is (its id, the same on every computer).
    dm: Option<String>,
    /// The computer that owns it (its device id in the log): it runs the thread's turns, in its own folder. None on a
    /// Pilot's DM, which every computer holds as its own.
    origin: Option<String>,
    /// Its project by the portable key ([`project_key`]); the folder's path stays on its computer.
    project: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    project_leaf: Option<String>,
}

/// Whether row `$m` is an agent's streamed text piece still waiting for the log: an agent text row with no uid whose body
/// is a text event. A whole message's plain body is no piece, and is read as JSON only when it is JSON, so the test is
/// never NULL and never fails on a row.
macro_rules! piece {
    ($m:literal) => {
        concat!(
            "(",
            $m,
            ".role='agent' AND ",
            $m,
            ".kind='text' AND ",
            $m,
            ".uid IS NULL AND COALESCE(json_extract(CASE WHEN json_valid(",
            $m,
            ".body) THEN ",
            $m,
            ".body END,'$.type'),'')='text')"
        )
    };
}
pub(crate) use piece;

/// A completion mark belongs to the preceding reply but stops both the next piece and its phase lookup.
macro_rules! ended {
    ($row:literal) => {
        concat!(
            "(json_extract(CASE WHEN json_valid(",
            $row,
            ".body) THEN ",
            $row,
            ".body END,'$.reply_end') IS 1 OR (json_extract(CASE WHEN json_valid(",
            $row,
            ".body) THEN ",
            $row,
            ".body END,'$.delta') IS '' AND json_extract(CASE WHEN json_valid(",
            $row,
            ".body) THEN ",
            $row,
            ".body END,'$.phase') IS NOT NULL))"
        )
    };
}

pub(crate) use ended;

/// Whether row `$x` continues the reply before it: it is a streamed piece ([`piece`]) and so is the row before it in its
/// thread, by the same writer, one author and one run, and `$x` declares no phase other than the reply's
/// (`TextPhase::continues`: Codex's narration and the answer right after it are two replies). The reply's phase is the one
/// its nearest declared piece says, past the undeclared ones by the same writer, so undeclared words never join two
/// phases. That piece is looked for only when `$x` declares one: once per reply for Claude, whose mark comes after its
/// words, and at the row before for Codex, which declares every piece. The one statement of what a reply is. The binding
/// triggers below bind a row that does not continue one (a piece that starts a reply, and every other row), and every
/// reader takes a reply as a bound piece and the unbound pieces right after it: `Store::reply_uid_of`, the fold at a
/// reply's end, the sweep's fold of a reply another row ended and the sweep's hold on a reply still streaming.
macro_rules! continues {
    ($x:literal) => {
        concat!(
            "COALESCE((SELECT ",
            $crate::memlayers::oplog::piece!("x"),
            " AND ",
            $crate::memlayers::oplog::piece!("p"),
            " AND NOT ", $crate::memlayers::oplog::ended!("p"),
            " AND p.author IS x.author
              AND (SELECT MIN(r.run_id) FROM run_messages r WHERE r.msg_id=p.id)
               IS (SELECT MIN(r.run_id) FROM run_messages r WHERE r.msg_id=x.id)
              AND CASE WHEN json_extract(CASE WHEN json_valid(x.body) THEN x.body END,'$.phase') IS NULL
                 OR json_extract(CASE WHEN json_valid(x.body) THEN x.body END,'$.delta') IS '' THEN 1
                ELSE NOT COALESCE(json_extract(CASE WHEN json_valid(x.body) THEN x.body END,'$.phase') <> (
                  SELECT CASE WHEN ",
            $crate::memlayers::oplog::piece!("d"),
            " AND NOT ", $crate::memlayers::oplog::ended!("d"),
            " AND d.author IS x.author
                      AND (SELECT MIN(r.run_id) FROM run_messages r WHERE r.msg_id=d.id)
                       IS (SELECT MIN(r.run_id) FROM run_messages r WHERE r.msg_id=x.id)
                    THEN json_extract(CASE WHEN json_valid(d.body) THEN d.body END,'$.phase') END
                  FROM messages d WHERE d.thread_id=x.thread_id AND d.id<x.id AND NOT (",
            $crate::memlayers::oplog::piece!("d"),
            " AND NOT ", $crate::memlayers::oplog::ended!("d"),
            " AND json_extract(CASE WHEN json_valid(d.body) THEN d.body END,'$.phase') IS NULL
                    AND d.author IS x.author
                    AND (SELECT MIN(r.run_id) FROM run_messages r WHERE r.msg_id=d.id)
                     IS (SELECT MIN(r.run_id) FROM run_messages r WHERE r.msg_id=x.id))
                  ORDER BY d.id DESC LIMIT 1), 0) END
             FROM messages x JOIN messages p ON p.thread_id=x.thread_id AND p.id<x.id
             WHERE x.id=",
            $x,
            " ORDER BY p.id DESC LIMIT 1), 0)"
        )
    };
}
#[cfg(test)]
pub(crate) use continues;

/// Schema 53, once, in the store's upgrade: a thread an older build deleted kept its portable id mapped to its row
/// number. It is kept as gone and the mapping goes, as the delete trigger in [`THREADS_SCHEMA`] does for a delete from
/// now on. Run on every open, the write would make opening an up-to-date store wait for the app's write lock.
pub(crate) const GONE_V53: &str = "
CREATE TABLE IF NOT EXISTS sync_thread_gone(uid TEXT PRIMARY KEY);
INSERT OR IGNORE INTO sync_thread_gone(uid) SELECT uid FROM sync_uids
  WHERE kind='thread' AND NOT EXISTS(SELECT 1 FROM threads WHERE id=CAST(sync_uids.local AS INTEGER));
DELETE FROM sync_uids WHERE kind='thread' AND NOT EXISTS(SELECT 1 FROM threads WHERE id=CAST(sync_uids.local AS INTEGER));
";

/// Threads changed here since their state was last logged (a trigger marks them; [`thread_pending`] logs them). A
/// thread another computer's operations changed is unmarked in the same fold, so taking a change never echoes it back.
/// A message written here binds the uid it is logged under as it is written (`sync_msg_uid`), so its live event can
/// carry it. A streamed piece binds one only when it starts a reply ([`continues`]). A piece's writer can be written in
/// more than one statement (its run after it, in the same transaction), so each write of its run or author decides
/// again: the piece binds when it starts a reply and lets go when it continues one. An imported thread's messages never
/// travel and bind none (each has a uid of its own from its import). A deleted row takes its binding with it (a reply's
/// fold moves it onto the kept row first). Older binding triggers (`messages_msg_uid`, `run_messages_msg_uid`,
/// `messages_msg_uid_author`, then `messages_bind_uid`, `run_messages_bind_uid`, `messages_author_bind_uid`, then
/// `messages_uid_bind`, `run_messages_uid_bind`, `messages_author_uid_bind`, which joined two phases into one reply)
/// decided on part of the rule only and are dropped.
pub(crate) const THREADS_SCHEMA: &str = concat!(
    "
CREATE TABLE IF NOT EXISTS sync_dm_alias(uid TEXT PRIMARY KEY, thread_id INTEGER NOT NULL REFERENCES threads(id) ON DELETE CASCADE);
CREATE TABLE IF NOT EXISTS sync_threads_dirty(id INTEGER PRIMARY KEY);
CREATE TRIGGER IF NOT EXISTS threads_sync_new AFTER INSERT ON threads
BEGIN INSERT OR IGNORE INTO sync_threads_dirty(id) VALUES(NEW.id); END;
CREATE TRIGGER IF NOT EXISTS threads_sync_changed
AFTER UPDATE OF title, agent, kind, topic, settled_at, color, pinned, archived, parent_id ON threads
BEGIN INSERT OR IGNORE INTO sync_threads_dirty(id) VALUES(NEW.id); END;
CREATE TABLE IF NOT EXISTS sync_thread_owner(id INTEGER PRIMARY KEY, device TEXT NOT NULL, project TEXT, key TEXT, guess INTEGER, dropped INTEGER);
CREATE TRIGGER IF NOT EXISTS threads_sync_gone AFTER DELETE ON threads
BEGIN DELETE FROM sync_thread_owner WHERE id=OLD.id; DELETE FROM sync_threads_dirty WHERE id=OLD.id; END;
-- A thread deleted here stays deleted: its portable id is kept as gone, so no op makes it again ([`home`]), and goes
-- from its row's number, so a row that takes the number later is never read as it. One an older build left goes in the
-- store's upgrade ([`GONE_V53`]).
CREATE TABLE IF NOT EXISTS sync_thread_gone(uid TEXT PRIMARY KEY);
CREATE TRIGGER IF NOT EXISTS threads_sync_uid_gone AFTER DELETE ON threads
BEGIN
  INSERT OR IGNORE INTO sync_thread_gone(uid) SELECT uid FROM sync_uids WHERE kind='thread' AND local=CAST(OLD.id AS TEXT);
  DELETE FROM sync_uids WHERE kind='thread' AND local=CAST(OLD.id AS TEXT);
END;
DROP TRIGGER IF EXISTS messages_msg_uid;
DROP TRIGGER IF EXISTS run_messages_msg_uid;
DROP TRIGGER IF EXISTS messages_msg_uid_author;
DROP TRIGGER IF EXISTS messages_bind_uid;
DROP TRIGGER IF EXISTS run_messages_bind_uid;
DROP TRIGGER IF EXISTS messages_author_bind_uid;
DROP TRIGGER IF EXISTS messages_uid_bind;
DROP TRIGGER IF EXISTS run_messages_uid_bind;
DROP TRIGGER IF EXISTS messages_author_uid_bind;
DROP TRIGGER IF EXISTS messages_reply_bind;
DROP TRIGGER IF EXISTS run_messages_reply_bind;
DROP TRIGGER IF EXISTS messages_author_reply_bind;
CREATE TRIGGER IF NOT EXISTS messages_reply_start AFTER INSERT ON messages
WHEN NEW.uid IS NULL AND COALESCE((SELECT imported IS NULL FROM threads WHERE id=NEW.thread_id), 0)
  AND NOT ",
    continues!("NEW.id"),
    "
BEGIN INSERT OR IGNORE INTO sync_msg_uid(msg_id,uid) VALUES(NEW.id, lower(hex(randomblob(16)))); END;
CREATE TRIGGER IF NOT EXISTS messages_msg_uid_gone AFTER DELETE ON messages WHEN OLD.uid IS NULL
BEGIN DELETE FROM sync_msg_uid WHERE msg_id=OLD.id; END;
CREATE TRIGGER IF NOT EXISTS run_messages_reply_start AFTER INSERT ON run_messages
WHEN COALESCE((SELECT m.uid IS NULL AND m.role='agent' AND m.kind='text' FROM messages m WHERE m.id=NEW.msg_id), 0)
  AND COALESCE((SELECT imported IS NULL FROM threads WHERE id=NEW.thread_id), 0)
BEGIN
  DELETE FROM sync_msg_uid WHERE msg_id=NEW.msg_id AND ",
    continues!("NEW.msg_id"),
    ";
  INSERT OR IGNORE INTO sync_msg_uid(msg_id,uid) SELECT NEW.msg_id, lower(hex(randomblob(16))) WHERE NOT ",
    continues!("NEW.msg_id"),
    ";
END;
CREATE TRIGGER IF NOT EXISTS messages_author_reply_start AFTER UPDATE OF author ON messages
WHEN NEW.uid IS NULL AND NEW.role='agent' AND NEW.kind='text'
  AND COALESCE((SELECT imported IS NULL FROM threads WHERE id=NEW.thread_id), 0)
BEGIN
  DELETE FROM sync_msg_uid WHERE msg_id=NEW.id AND ",
    continues!("NEW.id"),
    ";
  INSERT OR IGNORE INTO sync_msg_uid(msg_id,uid) SELECT NEW.id, lower(hex(randomblob(16))) WHERE NOT ",
    continues!("NEW.id"),
    ";
END;"
);

/// Set once every thread made here before thread state travelled was marked for its first `thread` op.
const THREADS_BACKFILLED: &str = "sync.threads";
const LINKED_CONVERSATIONS: &str = "sync.linked_conversations";

/// `app_kv` flag written by [`crate::store::Store::set_auto_thread_backfill`]. Missing or anything but `"1"`
/// means off, so a rebuild cannot dump every local thread when a device links.
pub(crate) const AUTO_THREAD_BACKFILL: &str = "sync.auto_thread_backfill";

/// The Pilot whose DM local thread `id` is (`teammates::dm_thread_key`).
fn dm_pilot(c: &rusqlite::Connection, id: i64) -> rusqlite::Result<Option<String>> {
    Ok(c.prepare_cached("SELECT value FROM app_kv WHERE key=?1")?
        .query_row([crate::teammates::dm_thread_key(id)], |r| {
            r.get::<_, String>(0)
        })
        .optional()?
        .filter(|v| !v.is_empty()))
}

/// Resolve Git once per folder assignment. Memory's stable uid may predate the checkout.
fn thread_project(
    c: &rusqlite::Connection,
    id: i64,
    parent: Option<i64>,
) -> rusqlite::Result<(Option<String>, Option<String>)> {
    let folder: Option<String> = c
        .prepare_cached("SELECT project FROM threads WHERE id=?1")?
        .query_row([id], |r| r.get(0))?;
    let project = thread_project_key(c, id, parent, folder.as_deref())?;
    let leaf = folder
        .as_deref()
        .filter(|_| project.as_deref().is_some_and(|k| k.starts_with("path:")))
        .and_then(|f| f.trim_end_matches(['/', '\\']).rsplit(['/', '\\']).next())
        .filter(|s| valid_leaf(s))
        .map(str::to_owned);
    Ok((project, leaf))
}

fn thread_project_key(
    c: &rusqlite::Connection,
    id: i64,
    parent: Option<i64>,
    folder: Option<&str>,
) -> rusqlite::Result<Option<String>> {
    // A remote task inherits its lead's folder. Neither thread should look it up on this disk.
    for source in [Some(id), parent].into_iter().flatten() {
        if let Some(there) = crate::store::run_on_project_in(c, source)? {
            if folder == Some(there.folder.as_str()) {
                return Ok(Some(there.project));
            }
        }
    }
    let cached: Option<String> = c
        .prepare_cached("SELECT project FROM sync_thread_project WHERE id=?1")?
        .query_row([id], |r| r.get(0))
        .optional()?;
    if cached.is_some() {
        return Ok(cached);
    }
    let Some(folder) = folder.filter(|f| !f.trim().is_empty()) else {
        return Ok(None);
    };
    let key = project_key(folder);
    c.execute(
        "INSERT INTO sync_thread_project(id,project) VALUES(?1,?2)",
        params![id, key],
    )?;
    Ok(Some(key))
}

/// Thread `id` as its `thread` op carries it; `None` for a thread that is gone or imported (read-only, never synced).
fn thread_body(c: &rusqlite::Connection, id: i64) -> rusqlite::Result<Option<ThreadBody>> {
    type Row = (
        String,
        String,
        String,
        String,
        i64,
        Option<i64>,
        Option<String>,
        bool,
        bool,
        Option<i64>,
        Option<String>,
    );
    let row: Option<Row> = c
        .query_row(
            "SELECT title, agent, kind, topic, created_at, settled_at, color, pinned, archived, parent_id, imported
             FROM threads WHERE id=?1",
            [id],
            |r| {
                Ok((
                    r.get(0)?,
                    r.get(1)?,
                    r.get(2)?,
                    r.get(3)?,
                    r.get(4)?,
                    r.get(5)?,
                    r.get(6)?,
                    r.get(7)?,
                    r.get(8)?,
                    r.get(9)?,
                    r.get(10)?,
                ))
            },
        )
        .optional()?;
    let Some((
        title,
        agent,
        kind,
        topic,
        created_at,
        settled_at,
        color,
        pinned,
        archived,
        parent_id,
        None,
    )) = row
    else {
        return Ok(None);
    };
    let synced = |p: i64| {
        c.query_row(
            "SELECT imported IS NULL FROM threads WHERE id=?1",
            [p],
            |r| r.get::<_, bool>(0),
        )
        .optional()
        .map(|v| v == Some(true))
    };
    let parent = match parent_id {
        Some(p) if synced(p)? => Some(uid_of(c, "thread", &p.to_string())?),
        _ => None,
    };
    let dm = dm_pilot(c, id)?;
    // A copy names the computer that owns it as it came, and none while that is only a guess (a guess never goes into an
    // op); a thread made here is this computer's, in its folder's project.
    let owner = c
        .query_row(
            "SELECT device, project, guess IS NOT NULL, project_leaf FROM sync_thread_owner WHERE id=?1",
            [id],
            |r| {
                Ok((
                    r.get::<_, String>(0)?,
                    r.get::<_, Option<String>>(1)?,
                    r.get::<_, bool>(2)?,
                    r.get::<_, Option<String>>(3)?,
                ))
            },
        )
        .optional()?;
    let (origin, project, project_leaf) = match (&dm, owner) {
        (Some(_), _) | (None, Some((_, _, true, _))) => (None, None, None),
        (None, Some((device, project, false, leaf))) => (Some(device), project, leaf),
        (None, None) => {
            let (project, leaf) = thread_project(c, id, parent_id)?;
            (Some(device(c)?), project, leaf)
        }
    };
    Ok(Some(ThreadBody {
        title,
        agent,
        kind,
        topic,
        created_at,
        settled_at,
        color,
        pinned,
        archived,
        parent,
        dm,
        origin,
        project,
        project_leaf,
    }))
}

/// The newest `thread` op of thread `uid`: its hash, state and writer.
fn newest_thread(
    c: &rusqlite::Connection,
    uid: &str,
) -> rusqlite::Result<Option<(String, ThreadBody, String)>> {
    c.prepare_cached(
        "SELECT hash, body, device FROM mem_ops WHERE uid=?1 AND kind='thread'
         ORDER BY hlc DESC, device DESC, seq DESC LIMIT 1",
    )?
    .query_row([uid], |r| {
        let body: String = r.get(1)?;
        Ok((
            r.get(0)?,
            crate::json_from_str(&body).unwrap_or_default(),
            r.get(2)?,
        ))
    })
    .optional()
}

/// A `thread` op for each thread changed here whose state the log does not hold yet, inside the caller's transaction.
/// The first time, every thread made here joins (one another computer sent is that computer's to log).
pub(crate) fn thread_pending(c: &rusqlite::Connection) -> rusqlite::Result<()> {
    let on: Option<String> = c
        .prepare_cached("SELECT value FROM app_kv WHERE key=?1")?
        .query_row([AUTO_THREAD_BACKFILL], |r| r.get(0))
        .optional()?;
    if on.as_deref() == Some("1") {
        return thread_pending_with(c, true);
    }
    // A fold may run between the sync worker's passes or while disconnected.
    if c.prepare_cached("SELECT 1 FROM app_kv WHERE key=?1")?
        .exists([LINKED_CONVERSATIONS])?
    {
        log_thread_changes(c, crate::store::linked_conversations(c)?)?;
    }
    Ok(())
}

pub(crate) fn thread_pending_with(
    c: &rusqlite::Connection,
    auto_backfill: bool,
) -> rusqlite::Result<()> {
    if !auto_backfill {
        return Ok(());
    }
    let ready = c
        .prepare_cached(
            "SELECT 1 FROM sqlite_master WHERE type='table' AND name='sync_threads_dirty'",
        )?
        .exists([])?;
    if !ready {
        return Ok(());
    }
    mark_initial_threads(c)?;
    let dirty: Vec<i64> = c
        .prepare_cached("SELECT id FROM sync_threads_dirty ORDER BY id")?
        .query_map([], |r| r.get(0))?
        .collect::<rusqlite::Result<_>>()?;
    log_thread_changes(c, dirty)
}

fn mark_initial_threads(c: &rusqlite::Connection) -> rusqlite::Result<()> {
    let backfilled = c
        .prepare_cached("SELECT 1 FROM app_kv WHERE key=?1")?
        .exists([THREADS_BACKFILLED])?;
    if !backfilled {
        let me = device(c)?;
        // A reply from this computer does not make it the author of an older conversation.
        let mut authors = BTreeMap::new();
        let mut st = c.prepare(
            "SELECT json_extract(body,'$.thread'), device FROM mem_ops WHERE kind='msg' AND device<>?1 ORDER BY hlc, device, seq",
        )?;
        let rows = st.query_map([LOCAL], |r| {
            Ok((r.get::<_, Option<String>>(0)?, r.get::<_, String>(1)?))
        })?;
        for row in rows {
            if let (Some(uid), by) = row? {
                authors.entry(uid).or_insert(by);
            }
        }
        let threads: Vec<(i64, Option<String>)> = c
            .prepare(
                "SELECT t.id, u.uid FROM threads t LEFT JOIN sync_uids u ON u.kind='thread' AND u.local=CAST(t.id AS TEXT)
                 WHERE t.imported IS NULL",
            )?
            .query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?
            .collect::<rusqlite::Result<_>>()?;
        for (id, uid) in threads {
            let came = uid.and_then(|u| authors.get(&u)).filter(|by| *by != &me);
            match came {
                // A Pilot's DM is every computer's own.
                Some(_) if dm_pilot(c, id)?.is_some() => {}
                Some(by) => {
                    c.execute(
                        "INSERT OR IGNORE INTO sync_thread_owner(id,device,guess) VALUES(?1,?2,1)",
                        params![id, by],
                    )?;
                }
                None => {
                    c.execute(
                        "INSERT OR IGNORE INTO sync_threads_dirty(id) VALUES(?1)",
                        [id],
                    )?;
                }
            }
        }
        c.execute(
            "INSERT OR IGNORE INTO app_kv(key,value) VALUES(?1,'1')",
            [THREADS_BACKFILLED],
        )?;
    }
    Ok(())
}

fn log_thread_changes(c: &rusqlite::Connection, dirty: Vec<i64>) -> rusqlite::Result<()> {
    for id in dirty {
        c.execute("DELETE FROM sync_threads_dirty WHERE id=?1", [id])?;
        let Some(b) = thread_body(c, id)? else {
            continue;
        };
        let uid = uid_of(c, "thread", &id.to_string())?;
        // Another computer refuses a batch with an op whose uid is not plain: such a thread stays here.
        if uid.is_empty() || !uid.chars().all(|ch| ch.is_ascii_alphanumeric()) {
            continue;
        }
        if newest_thread(c, &uid)?.map(|(_, t, _)| t).as_ref() != Some(&b) {
            append(
                c,
                &uid,
                false,
                "thread",
                crate::json_to_string(&b).unwrap_or_default(),
            )?;
        }
    }
    Ok(())
}

/// What a thread first seen here is made with.
struct Seed<'a> {
    title: &'a str,
    agent: &'a str,
    created_at: i64,
}

/// The live local thread portable id `uid` maps to; a mapping whose row is gone is dropped.
fn mapped(c: &rusqlite::Connection, uid: &str) -> rusqlite::Result<Option<i64>> {
    let Some(id) = known_local(c, "thread", uid)?.and_then(|s| s.parse::<i64>().ok()) else {
        return Ok(None);
    };
    let live = c
        .prepare_cached("SELECT 1 FROM threads WHERE id=?1")?
        .exists([id])?;
    if !live {
        c.execute(
            "DELETE FROM sync_uids WHERE kind='thread' AND uid=?1",
            [uid],
        )?;
    }
    Ok(live.then_some(id))
}

/// Call only for a newly inserted row. SQLite can reuse a deleted row number.
/// The conversation and the memory scoped to it travel under the same identity.
pub(crate) fn bind_thread(c: &rusqlite::Connection, id: i64, uid: &str) -> rusqlite::Result<()> {
    c.execute(
        "INSERT OR REPLACE INTO sync_uids(kind,local,uid) VALUES('thread',?1,?2),('chat',?1,?2)",
        params![id.to_string(), uid],
    )?;
    attach_waiting(c, uid, id)?;
    rebind_chat_notes(c, uid, id)
}

// A note can arrive before the first message that gives its portable chat a local thread.
fn rebind_chat_notes(c: &rusqlite::Connection, from: &str, into: i64) -> rusqlite::Result<()> {
    c.execute(
        "UPDATE mem_entries SET layer_key=?2 WHERE layer='chat' AND layer_key=?1",
        params![from, into.to_string()],
    )?;
    Ok(())
}

/// Thread `uid` made here from `seed`, mapped to its uid.
fn make(c: &rusqlite::Connection, uid: &str, seed: &Seed) -> rusqlite::Result<i64> {
    c.execute(
        "INSERT INTO threads(title,agent,created_at,updated_at) VALUES(?1,?2,?3,?3)",
        params![seed.title, seed.agent, seed.created_at],
    )?;
    let id = c.last_insert_rowid();
    c.execute(
        "DELETE FROM sync_uids WHERE kind='thread' AND uid=?1",
        [uid],
    )?;
    bind_thread(c, id, uid)?;
    Ok(id)
}

/// Local thread `id` is Pilot `pilot`'s DM here (both keys `seq_shell::dm` reads).
fn link_dm(c: &rusqlite::Connection, pilot: &str, id: i64) -> rusqlite::Result<()> {
    let put = "INSERT INTO app_kv(key,value) VALUES(?1,?2) ON CONFLICT(key) DO UPDATE SET value=excluded.value";
    c.execute(put, params![format!("teammate.{pilot}.dm"), id.to_string()])?;
    c.execute(put, params![crate::teammates::dm_thread_key(id), pilot])?;
    Ok(())
}

/// Pilot `pilot`'s DM on this computer, when it has one.
fn dm_here(c: &rusqlite::Connection, pilot: &str) -> rusqlite::Result<Option<i64>> {
    let id = c
        .query_row(
            "SELECT value FROM app_kv WHERE key=?1",
            [format!("teammate.{pilot}.dm")],
            |r| r.get::<_, String>(0),
        )
        .optional()?
        .and_then(|v| v.parse::<i64>().ok());
    match id {
        Some(id)
            if c.prepare_cached("SELECT 1 FROM threads WHERE id=?1")?
                .exists([id])? =>
        {
            Ok(Some(id))
        }
        _ => Ok(None),
    }
}

/// Thread `from` (a plain copy of a DM) folds into thread `into`: its messages and side threads move, and it is gone.
fn fold_into(c: &rusqlite::Connection, from: i64, into: i64) -> rusqlite::Result<()> {
    c.execute(
        "UPDATE messages SET thread_id=?2 WHERE thread_id=?1",
        [from, into],
    )?;
    rebind_chat_notes(c, &from.to_string(), into)?;
    c.execute(
        "UPDATE sync_dm_alias SET thread_id=?2 WHERE thread_id=?1",
        params![from, into],
    )?;
    // A side thread that shared the copy's workspace follows the DM's; one put elsewhere keeps its place.
    let was: Option<String> =
        c.query_row("SELECT workspace FROM threads WHERE id=?1", [from], |r| {
            r.get(0)
        })?;
    let kids: Vec<i64> = c
        .prepare_cached("SELECT id FROM threads WHERE parent_id=?1")?
        .query_map([from], |r| r.get(0))?
        .collect::<rusqlite::Result<_>>()?;
    for kid in kids {
        c.execute("UPDATE threads SET parent_id=?2 WHERE id=?1", [kid, into])?;
        if let Some(was) = &was {
            crate::workspaces::place_again(c, kid, was)?;
        }
    }
    c.execute(
        "DELETE FROM sync_uids WHERE kind IN ('thread','chat') AND local=?1",
        [from.to_string()],
    )?;
    c.execute(
        "DELETE FROM app_kv WHERE key=?1",
        [crate::teammates::dm_thread_key(from)],
    )?;
    c.execute("DELETE FROM sync_threads_dirty WHERE id=?1", [from])?;
    c.execute("DELETE FROM threads WHERE id=?1", [from])?;
    Ok(())
}

/// The local thread portable id `uid` names, made when this computer has none; none when this computer deleted it. A
/// Pilot's DM (`dm`, a Pilot this computer has) is that Pilot's DM here: its own when it has one, so both computers read
/// one conversation (a plain copy an older build made folds into it), else this thread becomes it.
fn home(
    c: &rusqlite::Connection,
    uid: &str,
    seed: &Seed,
    dm: Option<&str>,
    by: Option<&str>,
) -> rusqlite::Result<Option<i64>> {
    let here = mapped(c, uid)?;
    let pilot = match dm {
        Some(p) => c
            .prepare_cached("SELECT 1 FROM teammates WHERE id=?1")?
            .exists([p])?
            .then_some(p),
        None => None,
    };
    let Some(p) = pilot else {
        return match here {
            Some(id) => Ok(Some(id)),
            // Deleted on this computer: no op makes it again.
            None if c
                .prepare_cached("SELECT 1 FROM sync_thread_gone WHERE uid=?1")?
                .exists([uid])? =>
            {
                Ok(None)
            }
            None => {
                let id = make(c, uid, seed)?;
                // First seen here in another computer's op (`by`, its writer): never this computer's by having no owner
                // row, so the writer is a guess until an op names the owner ([`fold_owner`]).
                match by.filter(|d| dm.is_none() && *d != LOCAL) {
                    Some(by) if by != device(c)? => {
                        c.execute(
                            "INSERT OR IGNORE INTO sync_thread_owner(id,device,guess) VALUES(?1,?2,1)",
                            params![id, by],
                        )?;
                    }
                    _ => {}
                }
                Ok(Some(id))
            }
        };
    };
    Ok(Some(match (here, dm_here(c, p)?) {
        (copy, Some(own)) if copy != Some(own) => {
            if let Some(copy) = copy {
                fold_into(c, copy, own)?;
            }
            c.execute(
                "INSERT INTO sync_dm_alias(uid, thread_id) VALUES(?1,?2)",
                params![uid, own],
            )?;
            attach_waiting(c, uid, own)?;
            rebind_chat_notes(c, uid, own)?;
            own
        }
        (Some(id), _) => {
            link_dm(c, p, id)?;
            id
        }
        (None, _) => {
            let id = make(c, uid, seed)?;
            link_dm(c, p, id)?;
            id
        }
    }))
}

fn valid_leaf(s: &str) -> bool {
    Store::valid_desktop_name(s) && !s.contains(['/', '\\', ':']) && !matches!(s, "." | "..")
}

struct NamedOwner {
    device: String,
    project: Option<String>,
    leaf: Option<String>,
}

/// The owner thread `uid`'s `thread` ops name, read off the log alone so every computer holding the same ops agrees
/// whatever order they came in: of its ops in the log's order, the first that names an owner (`origin`) names it, and
/// after that only an op from the owner names another (it hands the thread over). An op that names none (a copy that
/// only guesses, an older build) changes nothing. `None` when no op names one. The owner and its project's key.
fn named_owner(c: &rusqlite::Connection, uid: &str) -> rusqlite::Result<Option<NamedOwner>> {
    let mut owner: Option<NamedOwner> = None;
    let mut ops = c.prepare_cached(&format!(
        "SELECT device, body FROM mem_ops WHERE uid=?1 AND kind='thread' {ORDER}"
    ))?;
    for op in ops.query_map([uid], |r| {
        Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?))
    })? {
        let (by, body) = op?;
        let b: ThreadBody = crate::json_from_str(&body).unwrap_or_default();
        let (None, Some(origin)) = (b.dm, b.origin) else {
            continue;
        };
        if owner.as_ref().is_some_and(|o| o.device != by) {
            continue;
        }
        let leaf = b.project_leaf.filter(|s| {
            valid_leaf(s) && b.project.as_deref().is_some_and(|k| k.starts_with("path:"))
        });
        owner = Some(NamedOwner {
            device: origin,
            project: b.project,
            leaf,
        });
    }
    Ok(owner)
}

/// Local thread `id`'s owner row as the log names it ([`named_owner`]): none for a Pilot's DM (`dm`, every computer's
/// own) or a thread this computer owns, the named computer for a copy (its key kept while it stays that computer). A
/// guess from a message's writer stays while no op names an owner.
fn fold_owner(c: &rusqlite::Connection, uid: &str, id: i64, dm: bool) -> rusqlite::Result<()> {
    let named = if dm { None } else { named_owner(c, uid)? };
    match named {
        None if !dm => {}
        Some(o) if o.device != device(c)? => {
            c.execute(
                "INSERT INTO sync_thread_owner(id,device,project,project_leaf) VALUES(?1,?2,?3,?4)
                 ON CONFLICT(id) DO UPDATE SET device=excluded.device, project=excluded.project, project_leaf=excluded.project_leaf, guess=NULL,
                   key=CASE WHEN sync_thread_owner.device=excluded.device THEN sync_thread_owner.key END,
                   dropped=CASE WHEN sync_thread_owner.device=excluded.device THEN sync_thread_owner.dropped END",
                params![id, o.device, o.project, o.leaf],
            )?;
        }
        _ => {
            c.execute("DELETE FROM sync_thread_owner WHERE id=?1", [id])?;
        }
    }
    Ok(())
}

/// SQL that holds when thread `col` is not a dropped copy (a copy whose computer left the circle,
/// [`Store::drop_thread_owners`]); the lists, counts and search a person reads leave dropped copies out with it.
pub(crate) fn not_dropped(col: &str) -> String {
    format!(
        "NOT EXISTS(SELECT 1 FROM sync_thread_owner o WHERE o.id={col} AND o.dropped IS NOT NULL)"
    )
}

/// The mark that an older store's owners were read off its log ([`owners_on_open`]).
const OWNERS_READ: &str = "sync.owners";

/// The owner table's extra columns on open, including the operation a local edit was based on and, once, its owners read off the log
/// ([`owners_from_log`]), in one savepoint and marked done by a mark of their own: a stop between them (a crash, a busy
/// store the app and the daemon both open) leaves none of it done, and the next open does all of it.
pub(crate) fn owners_on_open(c: &rusqlite::Connection) -> rusqlite::Result<()> {
    let open = crate::store::Savepoint::new(c, "owners_on_open")?;
    let done = (|| -> rusqlite::Result<()> {
        let mut added = false;
        for (column, kind) in [
            ("key", "TEXT"),
            ("guess", "INTEGER"),
            ("dropped", "INTEGER"),
            ("local_base_hash", "TEXT"),
            ("project_leaf", "TEXT"),
        ] {
            if !c
                .prepare("SELECT 1 FROM pragma_table_info('sync_thread_owner') WHERE name=?1")?
                .exists([column])?
            {
                c.execute_batch(&format!(
                    "ALTER TABLE sync_thread_owner ADD COLUMN {column} {kind}"
                ))?;
                added |= column == "guess";
            }
        }
        let read = c
            .prepare("SELECT 1 FROM app_kv WHERE key=?1")?
            .exists([OWNERS_READ])?;
        if added || !read {
            owners_from_log(c)?;
            c.execute(
                "INSERT OR REPLACE INTO app_kv(key,value) VALUES(?1,'1')",
                [OWNERS_READ],
            )?;
        }
        Ok(())
    })();
    done?;
    open.release()
}

/// What older builds left in the bindings, put right as a store opens, reading only rows with no uid (those waiting for
/// the log) and writing nothing once nothing is left: a piece that starts a reply by [`continues`] and has no binding
/// (an older build bound a stretch's first piece whoever wrote the ones after it, and none at all before bindings) is
/// bound, so a piece written after it continues a reply with a uid. An imported thread's lines are put right before it
/// (`Store` open, `imported_lines_named`).
pub(crate) fn bindings_on_open(c: &rusqlite::Connection) -> rusqlite::Result<()> {
    // Looked for first: an INSERT takes the write lock even when it writes nothing, and an up-to-date store opens
    // without it while another process writes.
    const UNBOUND: &str = concat!(
        "FROM messages m WHERE ",
        piece!("m"),
        " AND NOT ",
        continues!("m.id"),
        " AND COALESCE((SELECT imported IS NULL FROM threads WHERE id=m.thread_id), 0)
         AND NOT EXISTS (SELECT 1 FROM sync_msg_uid b WHERE b.msg_id=m.id)"
    );
    if !c.prepare(&format!("SELECT 1 {UNBOUND}"))?.exists([])? {
        return Ok(());
    }
    c.execute(
        &format!("INSERT OR IGNORE INTO sync_msg_uid(msg_id,uid) SELECT m.id, lower(hex(randomblob(16))) {UNBOUND}"),
        [],
    )?;
    Ok(())
}

/// Once, when a store from before an owner could be a guess opens: every owner row is read off the log. One some op
/// names is set from it; one no op names (an older build took it from a message's writer) becomes a guess.
pub(crate) fn owners_from_log(c: &rusqlite::Connection) -> rusqlite::Result<()> {
    let rows: Vec<(i64, Option<String>)> = c
        .prepare(
            "SELECT o.id, u.uid FROM sync_thread_owner o
             LEFT JOIN sync_uids u ON u.kind='thread' AND u.local=CAST(o.id AS TEXT)",
        )?
        .query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?
        .collect::<rusqlite::Result<_>>()?;
    for (id, uid) in rows {
        let named = match &uid {
            Some(u) => named_owner(c, u)?,
            None => None,
        };
        match (uid, named) {
            (Some(u), Some(_)) => fold_owner(c, &u, id, false)?,
            _ => {
                c.execute("UPDATE sync_thread_owner SET guess=1 WHERE id=?1", [id])?;
            }
        }
    }
    Ok(())
}

/// One `thread` op onto the threads table. Only the newest of its uid lands, so a replay never brings back an old state;
/// its owner is folded apart ([`fold_owner`]), so an older op that names one still counts under a newer one that does
/// not.
fn thread_fold(
    c: &rusqlite::Connection,
    uid: &str,
    body: &str,
    hash: &str,
) -> rusqlite::Result<()> {
    let b: ThreadBody = crate::json_from_str(body).unwrap_or_default();
    let newest = newest_thread(c, uid)?;
    if newest.as_ref().map(|(n, ..)| n.as_str()) != Some(hash) {
        if let (Some(_), Some(id), Some((_, n, _))) = (&b.origin, mapped(c, uid)?, &newest) {
            fold_owner(c, uid, id, n.dm.is_some())?;
        }
        return Ok(());
    }
    let seed = Seed {
        title: &b.title,
        agent: &b.agent,
        created_at: b.created_at,
    };
    let by = newest.as_ref().map(|(_, _, by)| by.as_str());
    let Some(id) = home(c, uid, &seed, b.dm.as_deref(), by)? else {
        return Ok(());
    };
    // Whose it is: another computer's (a copy here), or this one's own coming back.
    fold_owner(c, uid, id, b.dm.is_some())?;
    if c.prepare_cached("SELECT 1 FROM sync_thread_owner WHERE id=?1 AND local_base_hash=?2")?
        .exists(params![id, hash])?
    {
        return Ok(());
    }
    let text = |s: &str| Some(s.to_string()).filter(|s| !s.is_empty());
    let kind = Some(b.kind.clone()).filter(|k| crate::store::THREAD_KINDS.contains(&k.as_str()));
    let topic = Some(b.topic.clone()).filter(|t| crate::naming::is_topic(t));
    c.execute(
        "UPDATE threads SET title=COALESCE(?2,title), agent=COALESCE(?3,agent), kind=COALESCE(?4,kind),
         topic=COALESCE(?5,topic), pinned=?6, archived=?7, settled_at=?8 WHERE id=?1",
        params![id, text(&b.title), text(&b.agent), kind, topic, b.pinned, b.archived, b.settled_at],
    )?;
    // A colour this build does not know leaves the one here.
    match &b.color {
        Some(name) if crate::project_look::color_hex(name).is_none() => {}
        color => {
            c.execute(
                "UPDATE threads SET color=?2 WHERE id=?1",
                params![id, color],
            )?;
        }
    }
    // Linked conversations travel on their first message. A side thread can speak before its
    // parent does, so remember the link without asking the sender to publish an empty draft.
    c.execute("DELETE FROM sync_waiting_parent WHERE child=?1", [id])?;
    if let Some(p) = b.parent.as_deref() {
        if let Some(parent) = mapped(c, p)? {
            attach_side(c, id, parent)?;
        } else {
            c.execute(
                "INSERT INTO sync_waiting_parent(child,parent) SELECT ?1,?2
                 WHERE NOT EXISTS(SELECT 1 FROM sync_thread_gone WHERE uid=?2)",
                params![id, p],
            )?;
        }
    }
    c.execute("DELETE FROM sync_threads_dirty WHERE id=?1", [id])?;
    Ok(())
}

/// A message or a thread op just gave this parent a local id. Preserve any pending local edits on
/// the children, but do not echo a change made by the fold itself.
fn attach_waiting(c: &rusqlite::Connection, uid: &str, parent: i64) -> rusqlite::Result<()> {
    let children = c
        .prepare_cached("DELETE FROM sync_waiting_parent WHERE parent=?1 RETURNING child")?
        .query_map([uid], |r| r.get::<_, i64>(0))?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    for id in children {
        let dirty = c
            .prepare_cached("SELECT 1 FROM sync_threads_dirty WHERE id=?1")?
            .exists([id])?;
        attach_side(c, id, parent)?;
        if !dirty {
            c.execute("DELETE FROM sync_threads_dirty WHERE id=?1", [id])?;
        }
    }
    Ok(())
}

fn attach_side(c: &rusqlite::Connection, id: i64, parent: i64) -> rusqlite::Result<()> {
    if crate::store::would_cycle(c, id, parent)? {
        return Ok(());
    }
    let was = crate::workspaces::placed_alone(c, id)?;
    let set = c.execute(
        "UPDATE threads SET parent_id=?2 WHERE id=?1 AND parent_id IS NULL",
        [id, parent],
    )?;
    if let (1.., Some(was)) = (set, was) {
        crate::workspaces::place_again(c, id, &was)?;
    }
    Ok(())
}

/// Record one message's `msg` operation inside the caller's transaction: a uid on the row (minted once) and the op,
/// so the log carries this device's chats to the person's other computers as an append-only union (S10). `tail` is
/// this device's chain, read once per sweep; `threads` holds what each thread's messages carry, read on its first one.
fn msg_logged(
    c: &rusqlite::Connection,
    id: i64,
    tail: &mut Tail,
    threads: &mut HashMap<i64, MsgThread>,
) -> rusqlite::Result<()> {
    // The row takes the uid bound when it was written (its live event carried it); a streamed reply's, the one row it was
    // folded into, or its first row when it was not folded. A row from before the binding gets a new one.
    // The sweep picked the row for its missing uid in this transaction, so the update always takes; one that did not
    // (a uid already set) is a row logged before, and gets no second op.
    let row: Option<(String, i64, String, String, String, i64)> = c
        .prepare_cached(
            "UPDATE messages SET uid=COALESCE((SELECT uid FROM sync_msg_uid WHERE msg_id=?1), lower(hex(randomblob(16))))
             WHERE id=?1 AND (uid IS NULL OR uid='') RETURNING uid, thread_id, role, kind, body, created_at",
        )?
        .query_row([id], |r| {
            Ok((
                r.get(0)?,
                r.get(1)?,
                r.get(2)?,
                r.get(3)?,
                r.get(4)?,
                r.get(5)?,
            ))
        })
        .optional()?;
    c.prepare_cached("DELETE FROM sync_msg_uid WHERE msg_id=?1")?
        .execute([id])?;
    let Some((uid, tid, role, kind, body, at)) = row else {
        return Ok(());
    };
    let t = match threads.entry(tid) {
        std::collections::hash_map::Entry::Occupied(t) => t.into_mut(),
        std::collections::hash_map::Entry::Vacant(v) => {
            let (title, agent): (String, String) = c
                .prepare_cached("SELECT title, agent FROM threads WHERE id=?1")?
                .query_row([tid], |r| Ok((r.get(0)?, r.get(1)?)))
                .unwrap_or_default();
            // A batch can end at the first message. Send a linked child's parent link ahead of it
            // so the receiver never mistakes a new subagent for a top-level conversation.
            if c.prepare_cached("SELECT 1 FROM app_kv WHERE key=?1")?
                .exists([LINKED_CONVERSATIONS])?
                && crate::store::pending_linked_child(c, tid)?
            {
                log_thread_changes(c, vec![tid])?;
                *tail = Tail::read(c, false)?;
            }
            v.insert(MsgThread {
                uid: uid_of(c, "thread", &tid.to_string())?,
                title,
                agent,
                dm: dm_pilot(c, tid)?,
            })
        }
    };
    // A message's uid is its own: no note's create or edit op names it, so its op has no parent to look up.
    tail.push(
        c,
        &uid,
        "msg",
        String::new(),
        crate::json_to_string(&MsgBody {
            thread: t.uid.clone(),
            title: t.title.clone(),
            agent: t.agent.clone(),
            role,
            kind,
            body,
            created_at: at,
            dm: t.dm.clone(),
        })
        .unwrap_or_default(),
    )
}

/// What every `msg` op of one thread carries of it ([`MsgBody`]).
struct MsgThread {
    uid: String,
    title: String,
    agent: String,
    dm: Option<String>,
}

/// A `msg` operation for every message the log does not carry yet, oldest first: rows written before the log, or
/// since this device's last offer, join its chain inside the caller's transaction. A store mid-migration runs this
/// before version 46 adds the column; those rows join at the first offer instead.
pub(crate) fn msg_pending(c: &rusqlite::Connection) -> rusqlite::Result<()> {
    if !c
        .prepare("SELECT 1 FROM pragma_table_info('messages') WHERE name='uid'")?
        .exists([])?
    {
        return Ok(());
    }
    // An imported thread's messages are read-only ([`crate::store::READ_ONLY`]) and never travel: each has a uid of its
    // own from its import, so the sweep never reads them, and names only threads made here (a store older than
    // `threads.imported` has none).
    let sql = if c
        .prepare("SELECT 1 FROM pragma_table_info('threads') WHERE name='imported'")?
        .exists([])?
    {
        // A reply another row ended goes as the one message its watcher saw.
        crate::store::fold_ended_replies(c)?;
        "SELECT m.id FROM messages m JOIN threads t ON t.id=m.thread_id WHERE (m.uid IS NULL OR m.uid='') AND t.imported IS NULL"
    } else {
        "SELECT m.id FROM messages m WHERE (m.uid IS NULL OR m.uid='')"
    };
    // A reply still streaming (its thread's trailing reply: every row after the piece is a piece that continues it)
    // waits for the fold that joins it into one row ([`crate::store::Store`]'s `coalesce_reply`, run before the event
    // that ends it): the log is append-only, so a piece logged and then folded away would come back on the next replay,
    // glued after a later turn (P0, Nov 23 2026).
    let sql = format!(
        "{sql} AND NOT ({} AND NOT EXISTS (SELECT 1 FROM messages y WHERE y.thread_id=m.thread_id AND y.id>m.id
           AND (NOT {} OR EXISTS (SELECT 1 FROM sync_msg_uid yb WHERE yb.msg_id=y.id)))) ORDER BY m.id",
        piece!("m"),
        piece!("y")
    );
    let pending = || -> rusqlite::Result<Vec<i64>> {
        c.prepare(&sql)?.query_map([], |r| r.get(0))?.collect()
    };
    let mut ids = pending()?;
    if ids.is_empty() {
        return Ok(());
    }
    // One sweep is one run of appends in one transaction: the chain's tail and each thread's fields are read once and
    // carried, not read again for every row, so a backlog of thousands holds the writer for its own writes and no more.
    // A caller with no transaction of its own (`add_message`, an offer) gets one, so no other process appends to the
    // chain between two rows; the rows are read again inside it, in case another sweep logged them first.
    let tx = match c.is_autocommit() {
        true => {
            let tx = rusqlite::Transaction::new_unchecked(c, TransactionBehavior::Immediate)?;
            ids = pending()?;
            Some(tx)
        }
        false => None,
    };
    let mut tail = Tail::read(c, false)?;
    let mut threads = HashMap::new();
    for id in ids {
        msg_logged(c, id, &mut tail, &mut threads)?;
    }
    match tx {
        Some(tx) => tx.commit(),
        None => Ok(()),
    }
}

/// The local thread id a `msg` body's thread names; a thread first seen here materializes with the title and agent
/// its message carried, mapped to the uid so its later messages find it. A mapping whose row is gone is remade. A
/// Pilot's DM (named by the message, or by its thread's state for a message an older build logged) is that Pilot's DM.
/// A thread first seen in another computer's message (`op`, the message's uid) is a guess of that computer's until an op
/// names its owner ([`home`]). None for a thread this computer deleted.
fn thread_of(c: &rusqlite::Connection, op: &str, m: &MsgBody) -> rusqlite::Result<Option<i64>> {
    let dm = match &m.dm {
        Some(p) => Some(p.clone()),
        None => newest_thread(c, &m.thread)?.and_then(|(_, t, _)| t.dm),
    };
    let by: Option<String> = match dm.is_none() && mapped(c, &m.thread)?.is_none() {
        true => c
            .query_row(
                "SELECT device FROM mem_ops WHERE uid=?1 AND kind='msg' ORDER BY hlc LIMIT 1",
                [op],
                |r| r.get(0),
            )
            .optional()?,
        false => None,
    };
    let seed = Seed {
        title: &m.title,
        agent: &m.agent,
        created_at: m.created_at,
    };
    home(c, &m.thread, &seed, dm.as_deref(), by.as_deref())
}

mod profile;

const PROJECT_STYLES: &str = "project.styles";

fn valid_mark(v: &serde_json::Value) -> bool {
    const TONES: &[&str] = &[
        "--mark-slate",
        "--mark-azure",
        "--mark-indigo",
        "--mark-violet",
        "--mark-rose",
        "--mark-ember",
        "--mark-amber",
        "--mark-moss",
        "--mark-jade",
        "--mark-cyan",
    ];
    const PATTERNS: &[&str] = &[
        "ring", "diamond", "hex", "triangle", "grid", "slash", "node", "orbit", "cube", "bolt",
        "compass", "layers", "spark", "prism", "wave", "bracket",
    ];
    v.as_object().is_some_and(|m| m.len() == 2)
        && v["tone"].as_str().is_some_and(|s| TONES.contains(&s))
        && v["pattern"].as_str().is_some_and(|s| PATTERNS.contains(&s))
}

fn valid_styles(patch: &serde_json::Value) -> bool {
    let Some(fields) = patch.as_object() else {
        return false;
    };
    for (field, entries) in fields {
        let Some(map) = entries.as_object().filter(|m| !m.is_empty()) else {
            return false;
        };
        for (key, v) in map {
            let portable = key
                .strip_prefix("git:")
                .is_some_and(|r| r.len() <= 512 && repo_identity(r).as_deref() == Some(r))
                || key
                    .strip_prefix("name:")
                    .is_some_and(|n| valid_leaf(n) && n == n.to_lowercase());
            let valid = match field.as_str() {
                "names" => v.as_str().is_some_and(valid_leaf),
                "marks" | "legacy" => valid_mark(v),
                _ => false,
            };
            if !portable || !valid {
                return false;
            }
        }
    }
    !fields.is_empty()
}

// Project appearance has its own lifetime, independent of a reset of the settings documents.
fn fold_styles(c: &rusqlite::Connection, patch: &serde_json::Value) -> rusqlite::Result<()> {
    let mut doc = stored_doc(c, PROJECT_STYLES)?;
    for (field, entries) in patch.as_object().ok_or(rusqlite::Error::InvalidQuery)? {
        let map = doc
            .entry(field.clone())
            .or_insert_with(|| serde_json::Value::Object(Default::default()))
            .as_object_mut()
            .ok_or(rusqlite::Error::InvalidQuery)?;
        map.extend(
            entries
                .as_object()
                .ok_or(rusqlite::Error::InvalidQuery)?
                .clone(),
        );
    }
    c.execute("INSERT INTO app_kv(key,value) VALUES(?1,?2) ON CONFLICT(key) DO UPDATE SET value=excluded.value",
        (PROJECT_STYLES, serde_json::Value::Object(doc).to_string()))?;
    Ok(())
}

impl Store {
    pub fn project_styles(&self) -> rusqlite::Result<serde_json::Value> {
        Ok(serde_json::Value::Object(stored_doc(
            &self.conn,
            PROJECT_STYLES,
        )?))
    }

    pub fn save_project_styles(&self, patch: &serde_json::Value) -> rusqlite::Result<()> {
        if !valid_styles(patch) {
            return Err(rusqlite::Error::InvalidQuery);
        }
        let tx = self.conn.unchecked_transaction()?;
        fold_styles(&tx, patch)?;
        pref_logged(&tx, PROJECT_STYLES, patch)?;
        tx.commit()?;
        self.changed(crate::changes::Change::Settings { workspace: None });
        Ok(())
    }
}

/// The settings documents the log carries (`pref` ops), each with the fields one may hold: the person's
/// preferences, not the machine's. Every `settings.main` key is classified portable or machine-bound
/// ([`LOCAL_KEYS`]; a test keeps the split total over `settings::KEYS`). Everything else stays on this machine:
/// `settings.setup` progress, `settings.workspace.<id>` overrides (the id is a local slug, workspaces do not
/// sync yet), `sandboxes`, `pilots.defaults` and every other `app_kv` row — credentials, local paths, provider
/// secrets and machine-bound values never enter the log.
pub(crate) const SYNCED: [(&str, &[&str]); 3] = [
    ("settings.main", &SYNCED_MAIN),
    ("settings.notify", &NOTIFY_FIELDS),
    ("settings.privacy", &PRIVACY_FIELDS),
];

/// Every `settings.main` key the log carries.
const SYNCED_MAIN: [&str; 16] = [
    "theme",
    "accent",
    "text_size",
    "compact_sidebar",
    "show_marks",
    "restore_last",
    "language",
    "shortcuts",
    "default_pilot",
    "default_model",
    "permission",
    "daily_spend_limit",
    "tools_enabled",
    "confirm_thread_delete",
    "confirm_thread_archive",
    "device_host",
];
/// `settings.main` keys that name this machine: stripped from a patch before it is logged, and a remote operation
/// can never touch them (not in `SYNCED_MAIN`, not writable by any op).
pub(crate) const LOCAL_KEYS: [&str; 9] = [
    "sandbox",
    "source_control_hosts",
    "commit_writing",
    "writing_instructions",
    "source_control_extra_hosts",
    "local_runs",
    "devices_enabled",
    "worktrees_from_origin",
    "worktree_branch_prefix",
];
const NOTIFY_FIELDS: [&str; 3] = ["routes", "digest", "quiet"];
const PRIVACY_FIELDS: [&str; 4] = [
    "delete_after_days",
    "require_touch_id",
    "crash_reports",
    "usage_stats",
];

/// A settings change's portable body (`pref` ops): the `app_kv` document it patches and the patch the write
/// applied; a null `patch` drops the document's synced fields (a reset), this machine's own keep it.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
struct PrefBody {
    key: String,
    patch: serde_json::Value,
}

/// Record one settings write inside the caller's transaction: the patch applied, minus the fields that name this
/// machine. A write to a document the log does not carry, or a patch with nothing portable left, logs nothing.
pub(crate) fn pref_logged(
    c: &rusqlite::Connection,
    key: &str,
    patch: &serde_json::Value,
) -> rusqlite::Result<()> {
    if key == profile::KEY {
        if !profile::valid(patch) {
            return Ok(());
        }
    } else if key == PROJECT_STYLES {
        if !valid_styles(patch) {
            return Ok(());
        }
    } else if SYNCED.iter().all(|(k, _)| *k != key) {
        return Ok(());
    }
    let patch = match patch {
        serde_json::Value::Object(p) => {
            let p: serde_json::Map<String, serde_json::Value> = p
                .iter()
                .filter(|(k, _)| !LOCAL_KEYS.contains(&k.as_str()))
                .map(|(k, v)| (k.clone(), v.clone()))
                .collect();
            if p.is_empty() {
                return Ok(());
            }
            serde_json::Value::Object(p)
        }
        p => p.clone(),
    };
    append(
        c,
        &uid_of(c, "pref", key)?,
        false,
        "pref",
        crate::json_to_string(&PrefBody {
            key: key.into(),
            patch,
        })
        .unwrap_or_default(),
    )
}

/// A `pref` operation for every synced document this store holds but the log does not carry yet — written before
/// the log or imported — its current fields as the patch (the machine's own stripped). Like [`msg_pending`],
/// inside the caller's transaction.
pub(crate) fn pref_pending(c: &rusqlite::Connection) -> rusqlite::Result<()> {
    profile::pending(c)?;
    for (key, _) in SYNCED {
        let logged = c
            .prepare_cached(
                "SELECT 1 FROM mem_ops WHERE uid=(SELECT uid FROM sync_uids WHERE kind='pref' AND local=?1)",
            )?
            .exists([key])?;
        let doc: serde_json::Value = c
            .query_row("SELECT value FROM app_kv WHERE key=?1", [key], |r| r.get(0))
            .optional()?
            .and_then(|v: String| crate::json_from_str(&v).ok())
            .unwrap_or_default();
        if !logged && doc.is_object() {
            pref_logged(c, key, &doc)?;
        }
    }
    Ok(())
}

/// What `app_kv` holds for `key` as a settings document (a JSON object; anything else reads as nothing).
fn stored_doc(
    c: &rusqlite::Connection,
    key: &str,
) -> rusqlite::Result<serde_json::Map<String, serde_json::Value>> {
    Ok(
        c.query_row("SELECT value FROM app_kv WHERE key=?1", [key], |r| {
            r.get::<_, String>(0)
        })
        .optional()?
        .and_then(|v| crate::json_from_str(&v).ok())
        .unwrap_or_default(),
    )
}

pub(super) fn device(c: &rusqlite::Connection) -> rusqlite::Result<String> {
    c.prepare_cached(
        "INSERT OR IGNORE INTO app_kv(key,value) VALUES('sync.device',lower(hex(randomblob(16))))",
    )?
    .execute([])?;
    c.prepare_cached("SELECT value FROM app_kv WHERE key='sync.device'")?
        .query_row([], |r| r.get(0))
}

pub(super) fn op_hash(o: &MemOp) -> String {
    let h = format!(
        "seq-sync/v1/op\n{}\n{}\n{}\n{}\n{}\n{}\n{}\n{}",
        o.device, o.seq, o.hlc, o.uid, o.kind, o.parent, o.body_hash, o.prev_hash
    );
    crate::proof::sha256_hex(h.as_bytes())
}

/// The kind a Pilot's portable id is stored and synced under. It is protocol and stored data (the uid table, op bodies
/// other devices hold), not a display word: it stays `captain` through the Captain -> Pilot rename.
pub(crate) const PILOT_KIND: &str = "captain";

/// A Pilot's portable body (`pilot` ops): its id and profile; no profile, it was removed. The last write of an id wins.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
struct PilotBody {
    id: String,
    profile: Option<serde_json::Value>,
}

/// The profile fields that name this machine (where its runs go, the computer a stand-in runs on): never logged, and
/// this machine's own stay when another computer's write lands.
const PILOT_LOCAL: [&str; 2] = ["sandbox", "device"];

/// Record one Pilot write (`Some`) or removal (`None`), like [`pref_logged`]. A device stand-in, a Pilot that runs on
/// another computer, stays on this one.
pub(crate) fn pilot_logged(
    c: &rusqlite::Connection,
    id: &str,
    t: Option<&crate::teammates::Teammate>,
) -> rusqlite::Result<()> {
    let profile = match t {
        Some(t) if t.device.is_some() => return Ok(()),
        Some(t) => match serde_json::to_value(t) {
            Ok(serde_json::Value::Object(mut p)) => {
                p.retain(|k, _| !PILOT_LOCAL.contains(&k.as_str()));
                Some(serde_json::Value::Object(p))
            }
            _ => return Ok(()),
        },
        None => None,
    };
    append(
        c,
        &uid_of(c, PILOT_KIND, id)?,
        false,
        "pilot",
        crate::json_to_string(&PilotBody {
            id: id.into(),
            profile,
        })
        .unwrap_or_default(),
    )
}

/// A `pilot` operation for every Pilot stored before the log, or by a migration, that it does not carry yet; like
/// [`pref_pending`].
pub(crate) fn pilot_pending(c: &rusqlite::Connection) -> rusqlite::Result<()> {
    let rows: Vec<String> = c
        .prepare_cached("SELECT profile FROM teammates")?
        .query_map([], |r| r.get(0))?
        .collect::<rusqlite::Result<_>>()?;
    for t in rows
        .iter()
        .filter_map(|j| crate::json_from_str::<crate::teammates::Teammate>(j).ok())
    {
        let logged = c
            .prepare_cached(
                "SELECT 1 FROM mem_ops WHERE kind='pilot' AND uid=(SELECT uid FROM sync_uids WHERE kind=?1 AND local=?2)",
            )?
            .exists([PILOT_KIND, &t.id])?;
        if !logged {
            pilot_logged(c, &t.id, Some(&t))?;
        }
    }
    Ok(())
}

/// One `pilot` operation onto the teammates table. Only the newest of its uid lands, so a replay never brings back an
/// old profile or lets go of a DM again; a device stand-in here, or a row this build cannot read, stays as it is.
fn pilot_fold(c: &rusqlite::Connection, uid: &str, body: &str) -> rusqlite::Result<()> {
    let newest: Option<String> = c
        .prepare_cached(
            "SELECT body FROM mem_ops WHERE uid=?1 AND kind='pilot' ORDER BY hlc DESC, device DESC, seq DESC LIMIT 1",
        )?
        .query_row([uid], |r| r.get(0))
        .optional()?;
    let p: PilotBody = crate::json_from_str(body).unwrap_or_default();
    if newest.as_deref() != Some(body) || p.id.is_empty() {
        return Ok(());
    }
    c.execute(
        "INSERT OR IGNORE INTO sync_uids(kind,local,uid) VALUES(?1,?2,?3)",
        params![PILOT_KIND, p.id, uid],
    )?;
    let row: Option<String> = c
        .query_row("SELECT profile FROM teammates WHERE id=?1", [&p.id], |r| {
            r.get(0)
        })
        .optional()?;
    let here = match row.map(|j| crate::json_from_str::<serde_json::Value>(&j)) {
        Some(Err(_)) => return Ok(()),
        Some(Ok(h)) if h.get("device").is_some_and(|d| !d.is_null()) => return Ok(()),
        h => h.and_then(Result::ok),
    };
    match p.profile {
        Some(serde_json::Value::Object(mut prof)) => {
            for k in PILOT_LOCAL {
                prof.remove(k);
                if let Some(v) = here.as_ref().and_then(|h| h.get(k)) {
                    prof.insert(k.into(), v.clone());
                }
            }
            prof.insert("id".into(), p.id.into());
            if let Ok(t) = serde_json::from_value(serde_json::Value::Object(prof)) {
                crate::teammates::write_teammate(c, &t)?;
            }
        }
        None => {
            c.execute("DELETE FROM teammates WHERE id=?1", [&p.id])?;
        }
        Some(_) => {}
    }
    Ok(())
}

fn portable(c: &rusqlite::Connection, e: &MemEntry, by: &str, at: i64) -> rusqlite::Result<Body> {
    let pilot = |id: &str| uid_of(c, PILOT_KIND, id);
    let mut origin = e.origin.clone();
    if let Some(a) = &mut origin.anchor {
        a.repo = uid_of(c, "project", &format!("project:{}", a.repo))?;
    }
    if origin.kind == "chat" && !origin.reference.is_empty() {
        origin.reference = uid_of(c, "chat", &origin.reference)?;
    }
    Ok(Body {
        owner_kind: e.owner.kind().into(),
        owner: match &e.owner {
            Who::Person(p) => p.clone(),
            w => pilot(w.id())?,
        },
        layer: e.layer.as_str().into(),
        key: match e.layer {
            Layer::Person => e.key.clone(),
            Layer::Bot => pilot(&e.key)?,
            l => uid_of(c, l.as_str(), &e.key)?,
        },
        home: e
            .home
            .as_deref()
            .map(|h| uid_of(c, "workspace", h))
            .transpose()?,
        text: e.text.clone(),
        kind: e.kind.clone(),
        source: e.source.clone(),
        pinned: e.pinned,
        version: e.version,
        created_at: e.created_at,
        updated_at: e.updated_at,
        valid_until: e.valid_until,
        deleted_at: e.deleted_at,
        superseded_by: match e.superseded_by {
            Some(id) => c
                .query_row("SELECT uid FROM mem_entries WHERE id=?1", [id], |r| {
                    r.get(0)
                })
                .optional()?,
            None => None,
        },
        reviewed: e.reviewed,
        topic: e.topic.clone(),
        aliases: e.aliases.clone(),
        origin,
        local_only: e.local_only,
        by: by.into(),
        at,
        erase: false,
    })
}

/// Owner, layer key, home and origin of a body in this device's ids.
type Placed = (String, String, Option<String>, Origin);

fn local(c: &rusqlite::Connection, b: &Body) -> rusqlite::Result<Placed> {
    let mut origin = b.origin.clone();
    if let Some(a) = &mut origin.anchor {
        let local = local_of(c, "project", &a.repo)?;
        a.repo = local.strip_prefix("project:").unwrap_or(&local).to_owned();
    }
    if origin.kind == "chat" && !origin.reference.is_empty() {
        origin.reference = local_of(c, "chat", &origin.reference)?;
    }
    Ok((
        match b.owner_kind.as_str() {
            "person" => b.owner.clone(),
            _ => local_of(c, PILOT_KIND, &b.owner)?,
        },
        match b.layer.as_str() {
            "person" => b.key.clone(),
            "bot" => local_of(c, PILOT_KIND, &b.key)?,
            l => local_of(c, l, &b.key)?,
        },
        b.home
            .as_deref()
            .map(|h| local_of(c, "workspace", h))
            .transpose()?,
        origin,
    ))
}

fn append(
    c: &rusqlite::Connection,
    uid: &str,
    local_only: bool,
    kind: &str,
    body: String,
) -> rusqlite::Result<()> {
    // The note's newest text version, which this op was made from.
    let parent = c
        .prepare_cached(
            "SELECT hash FROM mem_ops WHERE uid=?1 AND kind IN ('create','edit') ORDER BY hlc DESC, device DESC LIMIT 1",
        )?
        .query_row([uid], |r| r.get(0))
        .optional()?
        .unwrap_or_default();
    Tail::read(c, local_only)?.push(c, uid, kind, parent, body)
}

/// The end of one device's chain: the next op takes `seq + 1`, names `prev_hash` and is later than `last` (the newest
/// op of any device). Read from the log, then moved past each op [`Tail::push`] appends, so a run of appends in one
/// transaction reads the log once and writes what reading it before each op would.
struct Tail {
    device: String,
    seq: i64,
    prev_hash: String,
    last: i64,
}

impl Tail {
    fn read(c: &rusqlite::Connection, local_only: bool) -> rusqlite::Result<Tail> {
        // A local-only note's operations stay on this device, and so does the snapshot that folds them: never sent to a
        // peer.
        let device = if local_only { LOCAL.into() } else { device(c)? };
        let (seq, prev_hash) = c
            .prepare_cached(
                "SELECT seq, hash FROM mem_ops WHERE device=?1 ORDER BY seq DESC LIMIT 1",
            )?
            .query_row([&device], |r| Ok((r.get::<_, i64>(0)?, r.get(1)?)))
            .optional()?
            .unwrap_or_default();
        let last: i64 = c
            .prepare_cached("SELECT IFNULL(max(hlc),0) FROM mem_ops")?
            .query_row([], |r| r.get(0))?;
        Ok(Tail {
            device,
            seq,
            prev_hash,
            last,
        })
    }

    fn push(
        &mut self,
        c: &rusqlite::Connection,
        uid: &str,
        kind: &str,
        parent: String,
        body: String,
    ) -> rusqlite::Result<()> {
        let mut o = MemOp {
            device: self.device.clone(),
            seq: self.seq + 1,
            hlc: (now() << 16).max(self.last + 1),
            uid: uid.into(),
            kind: kind.into(),
            parent,
            body_hash: crate::proof::sha256_hex(body.as_bytes()),
            body,
            prev_hash: std::mem::take(&mut self.prev_hash),
            hash: String::new(),
        };
        o.hash = op_hash(&o);
        insert(c, &o)?;
        self.seq = o.seq;
        self.last = o.hlc;
        self.prev_hash = o.hash;
        Ok(())
    }
}

fn insert(c: &rusqlite::Connection, o: &MemOp) -> rusqlite::Result<()> {
    c.prepare_cached(
        "INSERT INTO mem_ops(device,seq,hlc,uid,kind,parent,body,body_hash,prev_hash,hash) VALUES(?1,?2,?3,?4,?5,?6,?7,?8,?9,?10)",
    )?
    .execute(params![o.device, o.seq, o.hlc, o.uid, o.kind, o.parent, o.body, o.body_hash, o.prev_hash, o.hash])?;
    Ok(())
}

/// A purged note's text leaves its earlier operations too: each keeps only what its history row needs, and the chain
/// still verifies through `body_hash`.
fn redact(c: &rusqlite::Connection) -> rusqlite::Result<()> {
    c.execute_batch(&format!(
        "UPDATE mem_ops SET body=json_object('version',json_extract(body,'$.version'),'by',json_extract(body,'$.by'),
         'at',json_extract(body,'$.at')) WHERE json_type(body,'$.layer') IS NOT NULL AND NOT ({PURGES})
         AND uid IN (SELECT uid FROM mem_ops WHERE {PURGES})"
    ))?;
    // A snapshot holds the purged note's text: it goes too.
    super::snapshot::forget(c)
}

/// Record one change to entry `id` inside the caller's transaction: its history row (none for a touch or an erase) and
/// its operation. `kind` is the history op; a purge or an erase is recorded before the row goes.
pub(crate) fn log(
    c: &rusqlite::Connection,
    id: i64,
    kind: &str,
    by: &str,
    at: i64,
) -> rusqlite::Result<()> {
    let e = c.query_row(
        &format!("SELECT {COLS} FROM mem_entries WHERE id=?1"),
        [id],
        row,
    )?;
    let gone = kind == "purged" || kind == "erase";
    if kind != "touch" && kind != "erase" {
        c.execute(
            "INSERT INTO mem_history(entry_id,version,op,text,by,at) VALUES(?1,?2,?3,?4,?5,?6)",
            params![id, e.version, kind, if gone { "" } else { &e.text }, by, at],
        )?;
    }
    let body = match gone {
        true => {
            serde_json::json!({"version": e.version, "by": by, "at": at, "erase": kind == "erase"})
                .to_string()
        }
        false => crate::json_to_string(&portable(c, &e, by, at)?).unwrap_or_default(),
    };
    append(c, &e.uid, e.local_only, kind, body)?;
    if gone {
        redact(c)?;
    }
    Ok(())
}

/// Operations for history the log does not hold yet (`all`: a store from before the log; otherwise the notes an import
/// added): one per history row, oldest first, each carrying its note as it is now with that row's text, version, author
/// and time, so folding them gives the same tables. A purged note, whose row is gone (and whose id a later note may have
/// taken), gets a fresh uid.
pub(crate) fn synthesize(c: &rusqlite::Connection, all: bool) -> rusqlite::Result<()> {
    let todo: HashSet<i64> = c
        .prepare("SELECT id FROM mem_entries WHERE uid NOT IN (SELECT uid FROM mem_ops)")?
        .query_map([], |r| r.get(0))?
        .collect::<rusqlite::Result<_>>()?;
    type Hist = (i64, i64, i64, String, String, String, i64);
    let rows: Vec<Hist> = c
        .prepare("SELECT id,entry_id,version,op,text,by,at FROM mem_history ORDER BY id")?
        .query_map([], |r| {
            Ok((
                r.get(0)?,
                r.get(1)?,
                r.get(2)?,
                r.get(3)?,
                r.get(4)?,
                r.get(5)?,
                r.get(6)?,
            ))
        })?
        .collect::<rusqlite::Result<_>>()?;
    let last_purge: HashMap<i64, i64> = rows
        .iter()
        .filter(|h| h.3 == "purged")
        .map(|h| (h.1, h.0))
        .collect();
    let mut past: HashMap<i64, String> = HashMap::new();
    for (hid, id, version, op, text, by, at) in rows {
        let e = match last_purge.get(&id) {
            Some(p) if hid <= *p => None,
            _ => c
                .query_row(
                    &format!("SELECT {COLS} FROM mem_entries WHERE id=?1"),
                    [id],
                    row,
                )
                .optional()?,
        };
        let (uid, local_only, mut b) = match e {
            Some(e) if all || todo.contains(&id) => {
                (e.uid.clone(), e.local_only, portable(c, &e, &by, at)?)
            }
            None if all => {
                let fresh = c.query_row("SELECT lower(hex(randomblob(16)))", [], |r| r.get(0))?;
                let uid = past.entry(id).or_insert(fresh).clone();
                if op == "purged" {
                    past.remove(&id);
                }
                (
                    uid,
                    false,
                    Body {
                        by: by.clone(),
                        at,
                        ..Body::default()
                    },
                )
            }
            _ => continue,
        };
        (b.text, b.version) = (text, version);
        append(
            c,
            &uid,
            local_only,
            &op,
            crate::json_to_string(&b).unwrap_or_default(),
        )?;
    }
    let bare: Vec<MemEntry> = c
        .prepare(&format!(
            "SELECT {COLS} FROM mem_entries WHERE uid NOT IN (SELECT uid FROM mem_ops)"
        ))?
        .query_map([], row)?
        .collect::<rusqlite::Result<_>>()?;
    for e in bare.into_iter().filter(|e| all || todo.contains(&e.id)) {
        let b =
            crate::json_to_string(&portable(c, &e, "system", e.created_at)?).unwrap_or_default();
        append(c, &e.uid, e.local_only, "create", b)?;
    }
    msg_pending(c)?;
    pref_pending(c)?;
    pilot_pending(c)?;
    redact(c)
}

/// What folding carries from one operation to the next: the rows a rebuild started from (their local places and use
/// counts, by uid), the ids given to notes (a purged one's too) and the purged notes. Folding `onto` the tables as they
/// are, a note not in `ids` is looked up in the table.
#[derive(Default)]
struct Fold {
    kept: HashMap<String, (i64, Placed)>,
    ids: HashMap<String, i64>,
    gone: HashSet<String>,
    onto: bool,
}

impl Fold {
    fn id(&self, c: &rusqlite::Connection, uid: &str) -> rusqlite::Result<Option<i64>> {
        match self.ids.get(uid) {
            Some(id) => Ok(Some(*id)),
            None if self.onto => c
                .prepare_cached("SELECT id FROM mem_entries WHERE uid=?1")?
                .query_row([uid], |r| r.get(0))
                .optional(),
            None => Ok(None),
        }
    }

    /// One operation onto the tables. A create takes the id SQLite would give (one past the largest row kept); text,
    /// pin and the deleted mark go to the last writer, a supersede links the replacing note, and a purge absorbs
    /// everything after it.
    fn step(
        &mut self,
        c: &rusqlite::Connection,
        uid: &str,
        kind: &str,
        body: &str,
        hash: &str,
    ) -> rusqlite::Result<()> {
        if self.gone.contains(uid) {
            return Ok(());
        }
        if kind == "msg" {
            let m: MsgBody = crate::json_from_str(body).unwrap_or_default();
            // A message of a thread deleted here is not kept.
            let Some(tid) = thread_of(c, uid, &m)? else {
                return Ok(());
            };
            let new = c.execute(
                "INSERT OR IGNORE INTO messages(thread_id,role,kind,body,created_at,uid) VALUES(?1,?2,?3,?4,?5,?6)",
                params![tid, m.role, m.kind, m.body, m.created_at, uid],
            )?;
            if new > 0 {
                // It moves up the list here as it did where it was written.
                c.execute(
                    "UPDATE threads SET updated_at=MAX(updated_at,?2) WHERE id=?1",
                    params![tid, m.created_at],
                )?;
            }
            // What the fold did to the thread (made it, a person's message unsettled it) is no change of this computer's.
            c.execute("DELETE FROM sync_threads_dirty WHERE id=?1", [tid])?;
            return Ok(());
        }
        if kind == "thread" {
            return thread_fold(c, uid, body, hash);
        }
        if kind == "pilot" {
            return pilot_fold(c, uid, body);
        }
        if kind == "pref" {
            let Some(p) = profile::decode(body) else {
                return Ok(());
            };
            if p.key == PROJECT_STYLES {
                return fold_styles(c, &p.patch);
            }
            if p.key == profile::KEY {
                return profile::fold(c, &p.patch);
            }
            let Some(fields) = SYNCED.iter().find(|(k, _)| *k == p.key).map(|(_, f)| *f) else {
                return Ok(());
            };
            // The document shares this uid on every device, so a later write here keeps it.
            c.execute(
                "INSERT OR IGNORE INTO sync_uids(kind,local,uid) VALUES('pref',?1,?2)",
                params![p.key, uid],
            )?;
            let mut doc = stored_doc(c, &p.key)?;
            if doc.is_empty() {
                // A whole-struct document starts from its defaults, as a local write does, so the stored value
                // always parses; `settings.main` stores only what is set.
                doc = match p.key.as_str() {
                    "settings.notify" => {
                        serde_json::to_value(crate::notify::NotifySettings::default())
                            .ok()
                            .and_then(|v| v.as_object().cloned())
                            .unwrap_or_default()
                    }
                    "settings.privacy" => serde_json::to_value(crate::privacy::Privacy::default())
                        .ok()
                        .and_then(|v| v.as_object().cloned())
                        .unwrap_or_default(),
                    _ => doc,
                };
            }
            match p.patch {
                serde_json::Value::Object(patch) => {
                    for (k, v) in patch {
                        if !fields.contains(&k.as_str()) {
                            continue;
                        }
                        match v {
                            serde_json::Value::Null => {
                                doc.remove(&k);
                            }
                            serde_json::Value::Object(pm) => {
                                if let Some(d) = doc
                                    .entry(k)
                                    .or_insert_with(
                                        || serde_json::Value::Object(Default::default()),
                                    )
                                    .as_object_mut()
                                {
                                    for (ek, ev) in pm {
                                        match ev {
                                            serde_json::Value::Null => {
                                                d.remove(&ek);
                                            }
                                            ev => {
                                                d.insert(ek, ev);
                                            }
                                        }
                                    }
                                }
                            }
                            v => {
                                doc.insert(k, v);
                            }
                        }
                    }
                }
                serde_json::Value::Null => {
                    doc.retain(|k, _| LOCAL_KEYS.contains(&k.as_str()));
                }
                _ => return Ok(()),
            }
            match doc.is_empty() {
                true => c.execute("DELETE FROM app_kv WHERE key=?1", [&p.key])?,
                false => c.execute(
                    "INSERT INTO app_kv(key,value) VALUES(?1,?2) ON CONFLICT(key) DO UPDATE SET value=excluded.value",
                    params![p.key, serde_json::Value::Object(doc).to_string()],
                )?,
            };
            return Ok(());
        }
        let b: Body = crate::json_from_str(body).unwrap_or_default();
        let id = match (self.id(c, uid)?, kind) {
            (None, "create") => {
                let id: i64 =
                    c.query_row("SELECT IFNULL(max(id),0)+1 FROM mem_entries", [], |r| {
                        r.get(0)
                    })?;
                let (uses, (owner, key, home, origin)) = match self.kept.remove(uid) {
                    Some(k) => k,
                    None => (0, local(c, &b)?),
                };
                c.execute(
                    "INSERT INTO mem_entries(id,owner_kind,owner_id,layer,layer_key,home,text,kind,source,pinned,uses,version,created_at,updated_at,valid_until,deleted_at,reviewed,topic,aliases,uid,origin,local_only)
                     VALUES(?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?12,?13,?14,?15,?16,?17,?18,?19,?20,?21,?22)",
                    params![id, b.owner_kind, owner, b.layer, key, home, b.text, b.kind, b.source, b.pinned, uses, b.version,
                        b.created_at, b.updated_at, b.valid_until, b.deleted_at, b.reviewed, b.topic, b.aliases, uid,
                        origin.json(), b.local_only],
                )?;
                self.ids.insert(uid.to_string(), id);
                id
            }
            (None, _) | (Some(_), "create") => return Ok(()),
            (Some(id), k) => {
                match k {
                    "purged" | "erase" => {
                        let sql = match b.erase {
                            true => "DELETE FROM mem_history WHERE entry_id=?1",
                            false => "UPDATE mem_history SET text='' WHERE entry_id=?1",
                        };
                        c.execute(sql, [id])?;
                        c.execute("DELETE FROM mem_entries WHERE id=?1", [id])?;
                        self.ids.insert(uid.to_string(), id);
                        self.gone.insert(uid.to_string());
                    }
                    "touch" => {
                        let origin = local(c, &b)?.3.json();
                        c.execute(
                            "UPDATE mem_entries SET updated_at=?2,pinned=?3,topic=?4,aliases=?5,origin=?6 WHERE id=?1",
                            params![id, b.updated_at, b.pinned, b.topic, b.aliases, origin],
                        )?;
                    }
                    "delete" | "restore" => {
                        let at = b.deleted_at.filter(|_| k == "delete");
                        c.execute(
                            "UPDATE mem_entries SET deleted_at=?2 WHERE id=?1",
                            params![id, at],
                        )?;
                    }
                    "review" => {
                        c.execute(
                            "UPDATE mem_entries SET reviewed=?2, updated_at=?3 WHERE id=?1",
                            params![id, b.reviewed, b.updated_at],
                        )?;
                    }
                    "move" => {
                        let (owner, key, home, _) = local(c, &b)?;
                        c.execute(
                            "UPDATE mem_entries SET owner_kind=?2, owner_id=?3, layer=?4, layer_key=?5, home=?6 WHERE id=?1",
                            params![id, b.owner_kind, owner, b.layer, key, home],
                        )?;
                    }
                    "supersede" => {
                        let to = match &b.superseded_by {
                            Some(u) => self.id(c, u)?,
                            None => None,
                        };
                        c.execute(
                            "UPDATE mem_entries SET superseded_by=?2 WHERE id=?1",
                            params![id, to],
                        )?;
                    }
                    _ => {
                        c.execute(
                            "UPDATE mem_entries SET text=?2, version=?3, updated_at=?4 WHERE id=?1",
                            params![id, b.text, b.version, b.updated_at],
                        )?;
                    }
                }
                id
            }
        };
        if kind != "touch" && kind != "erase" {
            c.execute(
                "INSERT INTO mem_history(entry_id,version,op,text,by,at) VALUES(?1,?2,?3,?4,?5,?6)",
                params![
                    id,
                    b.version,
                    kind,
                    if self.gone.contains(uid) { "" } else { &b.text },
                    b.by,
                    b.at
                ],
            )?;
        }
        Ok(())
    }
}

/// Set once the tables are what [`rebuild`] makes of the log; a later operation then folds onto them alone. An import
/// clears it (its rows keep the ids they came with).
pub(crate) const FOLDED: &str = "sync.folded";

/// The memory tables as the log makes them: every note's operations folded in (hlc, device) order ([`Fold::step`]), so
/// a device that only wrote here rebuilds the tables it has. A note's local places and use count stay as this device
/// had them.
pub(crate) fn rebuild(c: &rusqlite::Connection) -> rusqlite::Result<()> {
    rebuild_from(c, None).map(|_| ())
}

/// The log's order of folding.
pub(super) const ORDER: &str = "ORDER BY hlc, device, seq";

/// [`rebuild`], starting from the stored snapshot when `trust` accepts it ([`super::snapshot::usable`]): its tables, each
/// note's local places and use count put back as this device has them, then only the operations after it. Returns how
/// many operations were folded.
pub(crate) fn rebuild_from(
    c: &rusqlite::Connection,
    trust: Option<&super::snapshot::Trust>,
) -> rusqlite::Result<usize> {
    #[cfg(test)]
    REBUILDS.with(|n| n.set(n.get() + 1));
    // A thread changed here is logged before the replay sets every thread to its newest logged state.
    thread_pending(c)?;
    let mut f = Fold::default();
    for r in c
        .prepare(&format!("SELECT {COLS} FROM mem_entries"))?
        .query_map([], row)?
    {
        let e = r?;
        f.kept.insert(
            e.uid,
            (e.uses, (e.owner.id().into(), e.key, e.home, e.origin)),
        );
    }
    let ops: Vec<(String, String, String, String)> = c
        .prepare(&format!(
            "SELECT uid, kind, body, hash FROM mem_ops {ORDER}"
        ))?
        .query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)))?
        .collect::<rusqlite::Result<_>>()?;
    let from = match trust {
        Some(t) => {
            let hashes: Vec<&str> = ops.iter().map(|o| o.3.as_str()).collect();
            super::snapshot::usable(c, t, &hashes)?
        }
        None => None,
    };
    c.execute_batch("DELETE FROM mem_history; DELETE FROM mem_entries;")?;
    let start = match from {
        Some((n, state)) => {
            super::snapshot::restore(c, &state)?;
            let mut put = c.prepare_cached(
                "UPDATE mem_entries SET uses=?2,owner_id=?3,layer_key=?4,home=?5,origin=?6 WHERE uid=?1",
            )?;
            for (uid, (uses, (owner, key, home, origin))) in &f.kept {
                put.execute(params![uid, uses, owner, key, home, origin.json()])?;
            }
            f.onto = true;
            f.gone = ops[..n]
                .iter()
                .filter(|o| o.1 == "purged" || o.1 == "erase")
                .map(|o| o.0.clone())
                .collect();
            n
        }
        None => 0,
    };
    for (uid, kind, body, hash) in &ops[start..] {
        #[cfg(test)]
        STEPS.with(|n| n.set(n.get() + 1));
        f.step(c, uid, kind, body, hash)?;
    }
    c.execute(
        "INSERT OR REPLACE INTO app_kv(key,value) VALUES(?1,'1')",
        [FOLDED],
    )?;
    Ok(ops.len() - start)
}

#[cfg(test)]
thread_local! {
    /// Full rebuilds on this thread (tests count them).
    pub(crate) static REBUILDS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
    /// Operations a rebuild folded on this thread (the snapshot tests count the tail).
    pub(crate) static STEPS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

fn op_row(r: &rusqlite::Row<'_>) -> rusqlite::Result<MemOp> {
    Ok(MemOp {
        device: r.get(0)?,
        seq: r.get(1)?,
        hlc: r.get(2)?,
        uid: r.get(3)?,
        kind: r.get(4)?,
        parent: r.get(5)?,
        body: r.get(6)?,
        body_hash: r.get(7)?,
        prev_hash: r.get(8)?,
        hash: r.get(9)?,
    })
}

const OP_COLS: &str = "device,seq,hlc,uid,kind,parent,body,body_hash,prev_hash,hash";
/// The devices of the log as `devices(d)`, one seek each down the primary key: a `GROUP BY device` reads every
/// operation, and the sync asks on each exchange.
const DEVICES: &str = "WITH RECURSIVE devices(d) AS (SELECT min(device) FROM mem_ops UNION ALL
  SELECT (SELECT min(device) FROM mem_ops WHERE device>d) FROM devices WHERE d IS NOT NULL)";

/// The computer that owns a thread this computer holds a copy of (`Store::thread_owner`): it runs the thread's turns
/// in its own folder.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ThreadOwner {
    /// Its device id in the log (the id the device circle maps to its machine key).
    pub device: String,
    /// A thread op names this owner. A message writer alone cannot receive a continuation.
    #[serde(skip)]
    pub confirmed: bool,
    /// The thread's project by its portable key ([`project_key`]), when it has one.
    pub project: Option<String>,
    #[serde(skip)]
    pub project_leaf: Option<String>,
    /// Its machine key (hex), as the device circle named `device` when the sync first saw it; kept after.
    pub key: Option<String>,
}

/// The device of the first op of note `?1` that carried source `?2`, found through the note's own ops.
const SOURCE_FIRST: &str =
    "SELECT device FROM mem_ops WHERE uid=?1 AND json_extract(body,'$.source')=?2
 ORDER BY hlc, device, seq LIMIT 1";

/// A finished message as the log carries it ([`Store::finished_messages`]).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Logged {
    pub uid: String,
    pub role: String,
    pub kind: String,
    pub body: String,
    pub created_at: i64,
}

impl Store {
    /// This device's id in the log (made on first use).
    pub fn mem_device(&self) -> Result<String, String> {
        device(&self.conn).map_err(db)
    }

    /// Whether this computer wrote note `e`'s source: the first op that carried it is in this device's chain or its
    /// local one, or none did (a note from before the log). A line id in it leads to a line only there.
    pub(crate) fn mem_source_written_here(&self, e: &MemEntry) -> bool {
        let by = self
            .conn
            .query_row(SOURCE_FIRST, [&e.uid, &e.source], |r| r.get::<_, String>(0))
            .optional();
        match (by, device(&self.conn)) {
            (Ok(None), _) => true,
            (Ok(Some(by)), Ok(here)) => by == here || by == LOCAL,
            _ => false,
        }
    }

    /// The computer that owns thread `id` when it is a copy of another computer's thread; `None` for one this
    /// computer owns, and for a Pilot's DM (every computer's own).
    pub fn thread_owner(&self, id: i64) -> Result<Option<ThreadOwner>, String> {
        self.conn
            .query_row(
                "SELECT device, project, key, guess IS NULL, project_leaf FROM sync_thread_owner WHERE id=?1",
                [id],
                |r| {
                    Ok(ThreadOwner {
                        device: r.get(0)?,
                        project: r.get(1)?,
                        key: r.get(2)?,
                        confirmed: r.get(3)?,
                        project_leaf: r.get(4)?,
                    })
                },
            )
            .optional()
            .map_err(db)
    }

    /// Every copy here of another computer's thread still in the thread list, by its id here: [`Store::thread_owner`]
    /// for each, in one read.
    pub fn thread_owners(&self) -> Result<HashMap<i64, ThreadOwner>, String> {
        let mut st = self
            .conn
            .prepare_cached(
                "SELECT id, device, project, key, guess IS NULL, project_leaf FROM sync_thread_owner WHERE dropped IS NULL",
            )
            .map_err(db)?;
        let rows = st
            .query_map([], |r| {
                Ok((
                    r.get(0)?,
                    ThreadOwner {
                        device: r.get(1)?,
                        project: r.get(2)?,
                        key: r.get(3)?,
                        confirmed: r.get(4)?,
                        project_leaf: r.get(5)?,
                    },
                ))
            })
            .map_err(db)?;
        rows.collect::<rusqlite::Result<_>>().map_err(db)
    }

    /// Drop from the thread list each copy whose owner's key `keep` refuses (a computer out of the device circle, or
    /// every one on a computer that left it), and bring back each one it takes again; how many copies moved. A copy
    /// with no key yet stays as it is. The rows stay, so linking that computer again shows them at once.
    pub fn drop_thread_owners(&self, keep: impl Fn(&str) -> bool) -> Result<usize, String> {
        let keys: Vec<String> = self
            .conn
            .prepare("SELECT DISTINCT key FROM sync_thread_owner WHERE key IS NOT NULL")
            .map_err(db)?
            .query_map([], |r| r.get(0))
            .map_err(db)?
            .collect::<rusqlite::Result<_>>()
            .map_err(db)?;
        let mut moved = 0;
        for key in keys {
            moved += self
                .conn
                .execute(
                    "UPDATE sync_thread_owner SET dropped=?2 WHERE key=?1 AND dropped IS NOT ?2",
                    params![key, (!keep(&key)).then_some(1)],
                )
                .map_err(db)?;
        }
        if moved > 0 {
            self.changed(crate::changes::Change::Threads);
        }
        Ok(moved)
    }

    /// Give each copy whose owner has no key yet the key `key_of` names for its device (the device circle's); how many
    /// copies took one.
    pub fn key_thread_owners(
        &self,
        key_of: impl Fn(&str) -> Option<String>,
    ) -> Result<usize, String> {
        let devices: Vec<String> = self
            .conn
            .prepare("SELECT DISTINCT device FROM sync_thread_owner WHERE key IS NULL")
            .map_err(db)?
            .query_map([], |r| r.get(0))
            .map_err(db)?
            .collect::<rusqlite::Result<_>>()
            .map_err(db)?;
        let mut keyed = 0;
        for device in devices {
            if let Some(key) = key_of(&device) {
                keyed += self
                    .conn
                    .execute(
                        "UPDATE sync_thread_owner SET key=?2 WHERE device=?1 AND key IS NULL",
                        params![device, key],
                    )
                    .map_err(db)?;
            }
        }
        Ok(keyed)
    }

    /// The portable id of a local `workspace`, `chat`, `pilot` or `thread` (its id), or the key of a `project` folder.
    pub fn sync_uid(&self, kind: &str, local: &str) -> Result<String, String> {
        // `pilot` is the new spelling; the stored and synced kind stays `captain` (see PILOT_KIND).
        let kind = if kind == "pilot" { PILOT_KIND } else { kind };
        let local = match kind {
            "project" => crate::matememory::project_scope(Some(local)).ok_or("Name a folder.")?,
            "workspace" | "chat" | "captain" | "thread" => local.to_string(),
            _ => return Err(format!("Nothing of kind {kind} has a portable id.")),
        };
        uid_of(&self.conn, kind, &local).map_err(db)
    }

    /// The portable id thread `id` already has, if any; asking never makes one.
    pub fn thread_uid(&self, id: i64) -> Result<Option<String>, String> {
        uid_known(&self.conn, "thread", &id.to_string()).map_err(db)
    }

    /// The project last logged for this computer's own thread. A remote reply must not fill a missing
    /// key from the disk it is trying to verify.
    pub fn synced_thread_project(&self, id: i64) -> Result<Option<String>, String> {
        self.conn
            .query_row(
                "SELECT project FROM sync_thread_project WHERE id=?1",
                [id],
                |r| r.get(0),
            )
            .optional()
            .map_err(db)
    }

    /// The thread here that portable id `uid` names, if it is here.
    pub fn thread_with_uid(&self, uid: &str) -> Result<Option<i64>, String> {
        let local = known_local(&self.conn, "thread", uid).map_err(db)?;
        let Some(id) = local.and_then(|l| l.parse::<i64>().ok()) else {
            return Ok(None);
        };
        let live = (self
            .conn
            .prepare_cached("SELECT 1 FROM threads WHERE id=?1"))
        .and_then(|mut s| s.exists([id]))
        .map_err(db)?;
        Ok(live.then_some(id))
    }

    /// The finished messages of thread `id`, as the log carries them, oldest first: the first `limit` after the one
    /// logged under `after`, and whether more follow; with no `after`, or one that is not this thread's, its newest
    /// `limit` (`false`: none follow them). Messages written since the last offer join the log first, as an offer
    /// would; a reply still streaming is not finished, and is left out.
    pub fn finished_messages(
        &self,
        id: i64,
        after: Option<&str>,
        limit: usize,
    ) -> Result<(Vec<Logged>, bool), String> {
        msg_pending(&self.conn).map_err(db)?;
        let from: Option<i64> = match after {
            Some(uid) => self
                .conn
                .query_row(
                    "SELECT id FROM messages WHERE thread_id=?1 AND uid=?2",
                    params![id, uid],
                    |r| r.get(0),
                )
                .optional()
                .map_err(db)?,
            None => None,
        };
        let limit = limit.max(1) as i64;
        let sql = match from {
            Some(_) => "SELECT uid, role, kind, body, created_at FROM messages
                 WHERE thread_id=?1 AND id>?2 AND uid IS NOT NULL AND uid!='' ORDER BY id LIMIT ?3",
            None => "SELECT * FROM (SELECT uid, role, kind, body, created_at, id FROM messages
                 WHERE thread_id=?1 AND id>?2 AND uid IS NOT NULL AND uid!='' ORDER BY id DESC LIMIT ?3) ORDER BY id",
        };
        let mut rows: Vec<Logged> = (self.conn.prepare_cached(sql))
            .and_then(|mut s| {
                s.query_map(params![id, from.unwrap_or(0), limit + 1], |r| {
                    Ok(Logged {
                        uid: r.get(0)?,
                        role: r.get(1)?,
                        kind: r.get(2)?,
                        body: r.get(3)?,
                        created_at: r.get(4)?,
                    })
                })?
                .collect::<rusqlite::Result<_>>()
            })
            .map_err(db)?;
        let more = rows.len() as i64 > limit;
        match from {
            Some(_) => rows.truncate(limit as usize),
            None if more => {
                rows.remove(0);
            }
            None => {}
        }
        Ok((rows, more && from.is_some()))
    }

    /// Offer the state of this computer's conversations whose messages already travel. A draft
    /// stays dirty until its first message. A received copy never publishes itself as a local thread.
    pub fn log_linked_conversations(&self) -> Result<(), String> {
        if self.auto_thread_backfill {
            return Ok(());
        }
        let tx = rusqlite::Transaction::new_unchecked(&self.conn, TransactionBehavior::Immediate)
            .map_err(db)?;
        mark_initial_threads(&tx).map_err(db)?;
        tx.execute(
            "INSERT OR IGNORE INTO app_kv(key,value) VALUES(?1,'1')",
            [LINKED_CONVERSATIONS],
        )
        .map_err(db)?;
        let dirty = crate::store::linked_conversations(&tx).map_err(db)?;
        log_thread_changes(&tx, dirty).map_err(db)?;
        tx.commit().map_err(db)
    }

    /// The highest `seq` held of each device (the `local` chain is never offered).
    pub fn mem_vector(&self) -> Result<BTreeMap<String, i64>, String> {
        profile::pending(&self.conn).map_err(db)?;
        // A thread changed here joins this device's chain first, so the vector offers it.
        thread_pending_with(&self.conn, self.auto_thread_backfill).map_err(db)?;
        let mut st = self
            .conn
            .prepare(&format!(
                "{DEVICES} SELECT d, (SELECT max(seq) FROM mem_ops WHERE device=d) FROM devices WHERE d!=?1"
            ))
            .map_err(db)?;
        let rows = st
            .query_map([LOCAL], |r| Ok((r.get(0)?, r.get(1)?)))
            .map_err(db)?;
        rows.collect::<rusqlite::Result<_>>().map_err(db)
    }

    /// The operations of `device` after `after`, in `seq` order. Messages written since the last offer join the log
    /// first, so a chat started here reaches the person's other computers on the next exchange.
    pub fn mem_ops_since(&self, device: &str, after: i64) -> Result<Vec<MemOp>, String> {
        msg_pending(&self.conn).map_err(db)?;
        pref_pending(&self.conn).map_err(db)?;
        pilot_pending(&self.conn).map_err(db)?;
        thread_pending_with(&self.conn, self.auto_thread_backfill).map_err(db)?;
        let mut st = self
            .conn
            .prepare(&format!(
                "SELECT {OP_COLS} FROM mem_ops WHERE device=?1 AND device!=?3 AND seq>?2 ORDER BY seq"
            ))
            .map_err(db)?;
        let rows = st
            .query_map(params![device, after, LOCAL], op_row)
            .map_err(db)?;
        // An older build may already have accepted an ambiguous body. Never relay it or skip a chain link.
        let ops = rows.collect::<rusqlite::Result<Vec<_>>>().map_err(db)?;
        if ops
            .iter()
            .any(|o| o.kind == "pref" && profile::decode(&o.body).is_none())
        {
            return Err("Cannot send an invalid preference.".into());
        }
        Ok(ops)
    }

    /// The newest operation held of each device's chain (never the `local` one): how far this device holds them, as a
    /// removal from the device circle names it.
    pub fn mem_heads(&self) -> Result<Vec<Head>, String> {
        let mut st = self
            .conn
            .prepare(&format!(
                "{DEVICES} SELECT device, seq, hash FROM devices JOIN mem_ops ON device=d
                 AND seq=(SELECT max(seq) FROM mem_ops WHERE device=d) WHERE d!=?1"
            ))
            .map_err(db)?;
        let rows = st
            .query_map([LOCAL], |r| {
                Ok(Head {
                    device: r.get(0)?,
                    seq: r.get(1)?,
                    hash: r.get(2)?,
                })
            })
            .map_err(db)?;
        rows.collect::<rusqlite::Result<_>>().map_err(db)
    }

    /// This device's newest operation, to sign; `None` before its first.
    pub fn mem_head(&self) -> Result<Option<Head>, String> {
        let device = self.mem_device()?;
        self.conn
            .query_row(
                "SELECT seq, hash FROM mem_ops WHERE device=?1 ORDER BY seq DESC LIMIT 1",
                [&device],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .optional()
            .map(|h| h.map(|(seq, hash)| Head { device, seq, hash }))
            .map_err(db)
    }

    /// Take other devices' operations: each must match its hash and follow the one before it on its device; one already
    /// held is skipped and a second operation at a held `seq` is refused. A body that does not match `body_hash` is taken
    /// only when its note is purged (its text was cut), and a clock more than a day ahead of this one is not taken yet;
    /// either way that device's chain stops there until it comes again.
    /// New operations that all come after every one held fold onto the tables as they are; any other order rebuilds
    /// them ([`rebuild`], the same tables either way). Returns how many were new; nothing is kept on an error.
    pub fn mem_apply(&self, ops: &[MemOp]) -> Result<usize, String> {
        self.apply_ops(ops, None)
    }

    /// [`Store::mem_apply`] whose rebuild starts from the stored snapshot when `trust` accepts it and folds only the
    /// operations after it ([`rebuild_from`]); a snapshot it refuses is dropped and the whole log is replayed.
    pub fn mem_apply_with(
        &self,
        ops: &[MemOp],
        trust: &super::snapshot::Trust,
    ) -> Result<usize, String> {
        self.apply_ops(ops, Some(trust))
    }

    /// A displayed piece must precede an incoming message in the same thread. Its write can start a
    /// transaction of its own, so resolve existing destinations before the fold opens one.
    fn flush_text_before_sync(&self, ops: &[MemOp]) -> Result<(), String> {
        if self.pending_text.borrow().is_empty() {
            return Ok(());
        }
        let mut threads = HashSet::new();
        let mut pilots = HashSet::new();
        for op in ops.iter().filter(|o| o.kind == "msg") {
            if let Ok(m) = crate::json_from_str::<MsgBody>(&op.body) {
                threads.insert(m.thread);
                pilots.extend(m.dm);
            }
        }
        for uid in &threads {
            if let Some(id) = self.thread_with_uid(uid)? {
                self.flush_text(id).map_err(db)?;
            }
        }
        // Two independently opened DMs can meet here before their uids are aliases. Older messages
        // name the Pilot only in the accompanying thread op.
        for op in ops
            .iter()
            .filter(|o| o.kind == "thread" && threads.contains(&o.uid))
        {
            if let Ok(t) = crate::json_from_str::<ThreadBody>(&op.body) {
                pilots.extend(t.dm);
            }
        }
        for pilot in pilots {
            if let Some(id) = dm_here(&self.conn, &pilot).map_err(db)? {
                self.flush_text(id).map_err(db)?;
            }
        }
        Ok(())
    }

    fn apply_ops(
        &self,
        ops: &[MemOp],
        trust: Option<&super::snapshot::Trust>,
    ) -> Result<usize, String> {
        self.flush_text_before_sync(ops)?;
        let tx = rusqlite::Transaction::new_unchecked(&self.conn, TransactionBehavior::Immediate)
            .map_err(db)?;
        // A thread changed here is logged before another computer's state for it can land: the newer one wins.
        thread_pending(&tx).map_err(db)?;
        profile::pending(&tx).map_err(db)?;
        let mut ops = ops.to_vec();
        crate::sort::by(&mut ops, &|a, b| {
            (&a.device, a.seq).cmp(&(&b.device, b.seq))
        });
        let cut: HashSet<&str> = ops
            .iter()
            .filter(|o| o.kind == "purged" || o.kind == "erase")
            .map(|o| o.uid.as_str())
            .collect();
        // Notes purged before this call, and the newest operation folded so far.
        let mut was_cut = HashSet::new();
        for uid in ops.iter().map(|o| o.uid.as_str()).collect::<BTreeSet<_>>() {
            let gone = tx
                .prepare_cached(&format!("SELECT 1 FROM mem_ops WHERE uid=?1 AND {PURGES}"))
                .and_then(|mut st| st.exists([uid]))
                .map_err(db)?;
            if gone {
                was_cut.insert(uid.to_string());
            }
        }
        let newest: Option<(i64, String, i64)> = tx
            .query_row(
                "SELECT hlc, device, seq FROM mem_ops WHERE hlc=(SELECT max(hlc) FROM mem_ops) ORDER BY device DESC, seq DESC LIMIT 1",
                [],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
            )
            .optional()
            .map_err(db)?;
        let (mut added, mut later) = (vec![], HashSet::new());
        for o in &ops {
            if later.contains(&o.device) {
                continue;
            }
            let plain = |s: &String| s.chars().all(|c| c.is_ascii_alphanumeric());
            let say = |what: &str| format!("Operation {} of device {} {what}.", o.seq, o.device);
            if o.device == LOCAL
                || [&o.device, &o.uid, &o.kind].iter().any(|s| s.is_empty())
                || ![&o.device, &o.uid, &o.kind, &o.parent, &o.prev_hash]
                    .into_iter()
                    .all(plain)
            {
                return Err(say("is malformed"));
            }
            let purged = cut.contains(o.uid.as_str()) || was_cut.contains(&o.uid);
            if op_hash(o) != o.hash {
                return Err(say("does not match its hash"));
            }
            // A cut body is taken only with its note's purge, and a clock over a day ahead only once this one catches
            // up (it would carry every later clock with it): until then this device's chain waits here.
            if (crate::proof::sha256_hex(o.body.as_bytes()) != o.body_hash && !purged)
                || o.hlc >> 16 > now() + 86_400_000
            {
                later.insert(o.device.clone());
                continue;
            }
            let held = |seq: i64| {
                tx.query_row(
                    "SELECT hash FROM mem_ops WHERE device=?1 AND seq=?2",
                    params![o.device, seq],
                    |r| r.get::<_, String>(0),
                )
                .optional()
                .map_err(db)
            };
            match held(o.seq)? {
                Some(h) if h == o.hash => continue,
                Some(_) => return Err(say("differs from the one held: refused")),
                None => {}
            }
            let before = match o.seq {
                1 => Some(String::new()),
                n => held(n - 1)?,
            };
            if before.as_deref() != Some(o.prev_hash.as_str()) {
                return Err(say("does not follow the one before it"));
            }
            if o.kind == "pref" && profile::decode(&o.body).is_none() {
                return Err(say("has an invalid preference"));
            }
            insert(&tx, o).map_err(db)?;
            added.push(o);
        }
        let purged = |o: &MemOp| cut.contains(o.uid.as_str()) || was_cut.contains(&o.uid);
        if !added.is_empty() {
            if added.iter().any(|o| purged(o)) {
                redact(&tx).map_err(db)?;
            }
            let folded = tx
                .query_row("SELECT 1 FROM app_kv WHERE key=?1", [FOLDED], |_| Ok(()))
                .optional()
                .map_err(db)?
                .is_some();
            crate::sort::by(&mut added, &|a, b| {
                (a.hlc, &a.device, a.seq).cmp(&(b.hlc, &b.device, b.seq))
            });
            let after = |o: &MemOp| {
                newest
                    .as_ref()
                    .is_none_or(|(h, d, s)| (o.hlc, &o.device, o.seq) > (*h, d, *s))
            };
            if folded && after(added[0]) {
                let mut f = Fold {
                    gone: was_cut.clone(),
                    onto: true,
                    ..Fold::default()
                };
                for o in &added {
                    // A purged note's body folds as the log holds it now (cut), as the rebuild reads it.
                    let body = match purged(o) {
                        true => tx
                            .query_row(
                                "SELECT body FROM mem_ops WHERE device=?1 AND seq=?2",
                                params![o.device, o.seq],
                                |r| r.get(0),
                            )
                            .map_err(db)?,
                        false => o.body.clone(),
                    };
                    f.step(&tx, &o.uid, &o.kind, &body, &o.hash).map_err(db)?;
                }
            } else {
                rebuild_from(&tx, trust).map_err(db)?;
            }
        }
        let n = added.len();
        tx.commit().map_err(db)?;
        if added.iter().any(|o| o.kind == "pref") {
            // A settings document moved on another computer: the Settings page reads it again.
            self.changed(crate::changes::Change::Settings { workspace: None });
        }
        if added.iter().any(|o| o.kind == "pilot") {
            self.changed(crate::changes::Change::Pilots);
        }
        if added.iter().any(|o| o.kind == "msg" || o.kind == "thread") {
            // A thread or message came from another computer: the thread list and an open thread read again.
            self.changed(crate::changes::Change::Threads);
        }
        Ok(n)
    }

    /// Call `hook` after each commit on this connection that added or changed memory operations (a note changed here,
    /// or operations taken from another device) or marked a thread changed here (logged on the sync's next pass): the
    /// device sync's nudge, so it offers them without polling. It runs
    /// inside the commit, so it only signals. One hook: a second call replaces the first. With the `sync` feature only.
    /// `&mut` and the error are rusqlite's (0.41): a hook is set on a connection nobody else is using.
    #[cfg(any(test, feature = "sync"))]
    pub fn on_mem_ops(&mut self, hook: impl Fn() + Send + 'static) -> Result<(), String> {
        use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
        let dirty = std::sync::Arc::new(AtomicBool::new(false));
        let (seen, undone) = (dirty.clone(), dirty.clone());
        self.conn
            .update_hook(Some(
                move |_: rusqlite::hooks::Action, _: &str, table: &str, _: i64| {
                    // A thread changed here is logged on the sync's next pass (`mem_vector`): wake it.
                    if table == "mem_ops" || table == "sync_threads_dirty" {
                        seen.store(true, Relaxed);
                    }
                },
            ))
            .map_err(db)?;
        self.conn
            .rollback_hook(Some(move || undone.store(false, Relaxed)))
            .map_err(db)?;
        self.conn
            .commit_hook(Some(move || {
                if dirty.swap(false, Relaxed) {
                    hook();
                }
                false
            }))
            .map_err(db)
    }

    /// Count every step SQLite runs on this connection (its progress handler) while the returned [`Steps`] is held:
    /// what the statements cost, which no other job on the machine stretches the way it stretches the clock. For cost
    /// tests; with the `testing` feature only, which no shipped build turns on. `&mut` is rusqlite's (0.41).
    #[cfg(any(test, feature = "testing"))]
    pub fn count_steps(&mut self) -> Result<Steps, String> {
        let steps = Steps::default();
        let (n, on) = (steps.n.clone(), steps.on.clone());
        on.store(true, std::sync::atomic::Ordering::Relaxed);
        self.conn
            .progress_handler(
                1,
                Some(move || {
                    if on.load(std::sync::atomic::Ordering::Relaxed) {
                        n.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                    }
                    false
                }),
            )
            .map_err(db)?;
        Ok(steps)
    }

    /// The tables again from the log ([`rebuild`]), in one transaction.
    pub fn mem_rebuild(&self) -> Result<(), String> {
        let tx = rusqlite::Transaction::new_unchecked(&self.conn, TransactionBehavior::Immediate)
            .map_err(db)?;
        rebuild(&tx).map_err(db)?;
        tx.commit().map_err(db)
    }

    /// Where each of `ids` came from and whether the log proves it: its newest operation (who wrote it, when, on which
    /// device's chain), and a state. `verified`: that operation's body hashes to its `body_hash`, carries the note's text
    /// as it is now, and every operation of its device up to it hashes right and follows the one before (seq gap-free,
    /// `prev_hash` the previous `hash`). `altered`: the chain holds, but the text in the table is not the text it logged
    /// (an edit that skipped the log). `broken`: a link at or before that operation fails. `unlogged`: no operation.
    /// Each device's chain is walked once per call, headers only (the hash covers `body_hash`, not the body), so the
    /// cost is one small hash per operation plus one body hash per note asked about.
    pub fn mem_provenance(&self, ids: &[i64]) -> Result<Vec<Provenance>, String> {
        let mut first_bad: HashMap<String, i64> = HashMap::new();
        let mut out = vec![];
        for &id in ids {
            let Some((uid, text, source)) = self
                .conn
                .query_row(
                    "SELECT uid, text, source FROM mem_entries WHERE id=?1",
                    [id],
                    |r| {
                        Ok((
                            r.get::<_, String>(0)?,
                            r.get::<_, String>(1)?,
                            r.get::<_, String>(2)?,
                        ))
                    },
                )
                .optional()
                .map_err(db)?
            else {
                continue;
            };
            let op = self
                .conn
                .query_row(
                    &format!("SELECT {OP_COLS} FROM mem_ops WHERE uid=?1 ORDER BY hlc DESC, device DESC LIMIT 1"),
                    [&uid],
                    op_row,
                )
                .optional()
                .map_err(db)?;
            let Some(op) = op else {
                out.push(Provenance {
                    id,
                    uid,
                    state: "unlogged",
                    source,
                    ..Provenance::default()
                });
                continue;
            };
            if !first_bad.contains_key(&op.device) {
                let bad = self.chain_break(&op.device)?;
                first_bad.insert(op.device.clone(), bad);
            }
            let body: Option<Body> = crate::json_from_str(&op.body).ok();
            let state = if first_bad[&op.device] <= op.seq
                || crate::proof::sha256_hex(op.body.as_bytes()) != op.body_hash
            {
                "broken"
            } else if body.as_ref().is_some_and(|b| b.text == text) {
                "verified"
            } else {
                "altered"
            };
            out.push(Provenance {
                id,
                uid,
                state,
                by: body.as_ref().map(|b| b.by.clone()).unwrap_or_default(),
                at: body.as_ref().map_or(0, |b| b.at),
                source,
                device: op.device,
                seq: op.seq,
                hash: op.hash,
            });
        }
        Ok(out)
    }

    /// The first `seq` of `device`'s chain whose header does not hash to its `hash` or does not follow the one before
    /// it; `i64::MAX` when the whole chain holds.
    fn chain_break(&self, device: &str) -> Result<i64, String> {
        let mut st = self
            .conn
            .prepare_cached(
                "SELECT device,seq,hlc,uid,kind,parent,'',body_hash,prev_hash,hash FROM mem_ops WHERE device=?1 ORDER BY seq",
            )
            .map_err(db)?;
        let mut rows = st.query([device]).map_err(db)?;
        let (mut want_seq, mut want_prev) = (1i64, String::new());
        while let Some(r) = rows.next().map_err(db)? {
            let o = op_row(r).map_err(db)?;
            if o.seq != want_seq || o.prev_hash != want_prev || op_hash(&o) != o.hash {
                return Ok(o.seq.min(want_seq));
            }
            want_seq += 1;
            want_prev = o.hash;
        }
        Ok(i64::MAX)
    }

    /// The notes changed on two devices from one version (two edits of one parent), not purged: the card's "Changed
    /// on two devices". The same on every device that holds the same operations.
    pub fn mem_conflicts(&self) -> Result<Vec<String>, String> {
        let mut st = self
            .conn
            .prepare(&format!(
                "SELECT DISTINCT a.uid FROM mem_ops a JOIN mem_ops b ON b.uid=a.uid AND b.parent=a.parent AND b.hash>a.hash
                 WHERE a.kind='edit' AND b.kind='edit' AND a.uid NOT IN (SELECT uid FROM mem_ops WHERE {PURGES})
                 ORDER BY a.uid"
            ))
            .map_err(db)?;
        let rows = st.query_map([], |r| r.get(0)).map_err(db)?;
        rows.collect::<rusqlite::Result<_>>().map_err(db)
    }
}

#[cfg(test)]
mod heads_tests;
#[cfg(test)]
mod sweep_tests;
#[cfg(test)]
mod threads_tests;
#[cfg(test)]
mod uid_tests;
