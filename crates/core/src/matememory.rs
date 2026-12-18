//! A teammate's own memory: teammates are people with their own memory. What an AI teammate
//! learns persists across chats and workspaces: global entries go with it everywhere, project entries only into turns in
//! that workspace. Its turns are given the entries that fit [`PROMPT_TOKENS`], ranked by how new and how often used they
//! are; the teammate adds and removes its own with the `teammate_memory` harness tool, and the person sees and deletes them
//! in People > the teammate.
//!
//! Kept apart from the shared harness memory (`memory` table): `memory_read` never returns these rows, and every call here
//! names the teammate it is for, so one teammate can neither read nor change another's. Text is scrubbed of secrets
//! ([`crate::proof::redact`]) before it is stored. Since schema 39 the entries live in the layered store (MEMORY-SYNC
//! S2, `memlayers.rs`): a global entry in the Pilot's own layer, a folder's or a workspace's in that place with no
//! home, so the layered reader gives them to that Pilot alone; a forget is a soft delete with history.
use crate::memlayers::Origin;
use crate::store::{now, Store};
use rusqlite::{params, OptionalExtension, TransactionBehavior};
use serde::{Deserialize, Serialize};

/// The scope of an entry true everywhere the teammate works.
pub const GLOBAL: &str = "global";
/// The longest entry, in characters.
pub const MAX_TEXT: usize = 500;
/// The most entries one teammate keeps; a new one past it replaces the least used of the oldest.
pub const MAX_ENTRIES: usize = 200;
/// The share of a turn's prompt a teammate's memory gets (estimated tokens, [`crate::context::estimate_tokens`]).
pub const PROMPT_TOKENS: usize = 1000;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MateMemory {
    pub id: i64,
    pub teammate: String,
    /// [`GLOBAL`], or `project:<folder>` ([`project_scope`]).
    pub scope: String,
    pub text: String,
    /// The chat (store thread) it was learned in, when there was one.
    pub source_chat: Option<i64>,
    /// How many turns were given it.
    pub uses: i64,
    pub created_at: i64,
    pub updated_at: i64,
}

/// The counts of one [`Store::import_teammate_memory`] run: rows looked at, rows newly moved, rows already
/// in the layered store, and rows the write path refused.
#[derive(Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct MateImportReport {
    pub scanned: usize,
    pub imported: usize,
    pub already: usize,
    pub skipped: usize,
}

/// The scope key of a workspace folder: one spelling for one folder ([`crate::store::project_key`] — `\\?\` dropped,
/// forward slashes, no trailing slash, lower case where the filesystem folds case), so `C:\src\app\` and `C:/src/app`
/// are the same workspace but two folders that differ only by case are not. `None` for no folder.
pub fn project_scope(folder: Option<&str>) -> Option<String> {
    let f = crate::store::project_key(folder?.trim());
    (!f.is_empty()).then(|| format!("project:{f}"))
}

/// The scope key of a workspace (a team space, `crate::workspaces`): what a teammate learns for the workspaces a project is linked
/// into. A turn in a project gets the entries of every workspace linking that project ([`Store::mate_recall_in`]).
pub fn workspace_scope(id: &str) -> String {
    format!("workspace:{id}")
}

/// The folder a scope names, for the People list ("global" has none).
pub fn scope_folder(scope: &str) -> Option<&str> {
    scope.strip_prefix("project:")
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

/// The block a teammate's turn carries (inside `<sequence>`): the entries it was given, then how to keep new ones. `<` in
/// an entry is written `&lt;`, so an entry can never close the block it sits in. The entries keep one order (global ones
/// first, then the order they were first kept), not their rank: the block starts every prompt of the teammate, and a turn
/// counting as a use must not reorder the prompt's prefix.
pub fn prompt_block(entries: &[MateMemory]) -> String {
    let mut s = String::new();
    if !entries.is_empty() {
        s.push_str("Your own memory (yours alone: other teammates and agents never see it):");
        let mut entries: Vec<&MateMemory> = entries.iter().collect();
        crate::sort::by_key(&mut entries, |m| (m.scope != GLOBAL, m.id));
        for m in entries {
            let tag = if m.scope == GLOBAL {
                "everywhere"
            } else {
                "this workspace"
            };
            s.push_str(&format!("\n- [{tag}] {}", m.text.replace('<', "&lt;")));
        }
        s.push('\n');
    }
    s.push_str("When you learn something durable in this conversation (a preference of the person, a decision, a fact you will need again), keep it with the teammate_memory tool of the seq server: action add, text, scope global (true everywhere) or project (only this workspace). Remove one that turned out wrong with action remove and its id (action list shows them). Never keep secrets, keys or passwords.");
    s
}

/// The layer and key a scope is kept under: a global entry in the Pilot's own layer.
fn place_of<'a>(teammate: &'a str, scope: &'a str) -> (&'static str, &'a str) {
    match (scope, scope.strip_prefix("workspace:")) {
        (GLOBAL, _) => ("bot", teammate),
        (_, Some(w)) => ("workspace", w),
        _ => ("project", scope),
    }
}

fn row(r: &rusqlite::Row<'_>) -> rusqlite::Result<MateMemory> {
    let (layer, key): (String, String) = (r.get(2)?, r.get(3)?);
    let origin = Origin::of(&r.get::<_, String>(5)?);
    Ok(MateMemory {
        id: r.get(0)?,
        teammate: r.get(1)?,
        scope: match layer.as_str() {
            "bot" => GLOBAL.into(),
            "workspace" => workspace_scope(&key),
            _ => key,
        },
        text: r.get(4)?,
        source_chat: origin
            .reference
            .parse()
            .ok()
            .filter(|_| origin.kind == "chat"),
        uses: r.get(6)?,
        created_at: r.get(7)?,
        updated_at: r.get(8)?,
    })
}

const COLS: &str = "id, owner_id, layer, layer_key, text, origin, uses, created_at, updated_at";
/// A Pilot's own live entries (`?1`).
const MINE: &str = "owner_kind='teammate' AND owner_id=?1 AND home IS NULL AND layer IN ('bot','project','workspace')
  AND deleted_at IS NULL AND superseded_by IS NULL";

fn db(e: rusqlite::Error) -> String {
    e.to_string()
}

/// Forget `ids` (soft, with a history row each, as the layered store forgets).
fn forget(tx: &rusqlite::Connection, ids: &[i64], by: &str, at: i64) -> rusqlite::Result<usize> {
    for id in ids {
        tx.execute(
            "UPDATE mem_entries SET deleted_at=?2 WHERE id=?1",
            params![id, at],
        )?;
        crate::memlayers::oplog::log(tx, *id, "delete", by, at)?;
    }
    Ok(ids.len())
}

fn ids(
    conn: &rusqlite::Connection,
    sql: &str,
    p: impl rusqlite::Params,
) -> rusqlite::Result<Vec<i64>> {
    conn.prepare(sql)?.query_map(p, |r| r.get(0))?.collect()
}

impl Store {
    /// Keep `text` for `teammate` in `scope` ([`GLOBAL`] or a [`project_scope`]). The same text again in the same scope is
    /// the same entry (made newer), not a second one. Past [`MAX_ENTRIES`] the least used of the oldest goes.
    pub fn mate_remember(
        &self,
        teammate: &str,
        scope: &str,
        text: &str,
        source_chat: Option<i64>,
    ) -> Result<MateMemory, String> {
        if teammate.trim().is_empty() {
            return Err("Only a teammate keeps a memory.".into());
        }
        // A Pilot's own notes are homed nowhere, so they sit on the Personal side.
        self.mem_may_write(Some(teammate), None)?;
        if scope != GLOBAL && !scope.starts_with("project:") && !scope.starts_with("workspace:") {
            return Err("A memory is global or for one workspace.".into());
        }
        if let Some(c) = source_chat.filter(|c| self.mem_is_temporary(*c).unwrap_or(true)) {
            return Err(format!("Chat {c} is temporary: nothing is remembered."));
        }
        let text = clean(text)?;
        self.mem_room(text.len())?;
        let at = now();
        let (layer, key) = place_of(teammate, scope);
        let by = format!("teammate:{teammate}");
        let origin = source_chat.map(|c| {
            let title: Option<String> = self
                .conn
                .query_row("SELECT title FROM threads WHERE id=?1", [c], |r| r.get(0))
                .optional()
                .ok()
                .flatten();
            Origin {
                anchor: None,
                kind: "chat".into(),
                reference: c.to_string(),
                label: title.map(|t| format!("# {t}")).unwrap_or_default(),
            }
        });
        let origin = origin.unwrap_or_default().json();
        let tx = rusqlite::Transaction::new_unchecked(&self.conn, TransactionBehavior::Immediate)
            .map_err(db)?;
        tx.execute(
            "INSERT OR IGNORE INTO mem_homes(kind,id,home) VALUES('teammate',?1,NULL)",
            [teammate],
        )
        .map_err(db)?;
        let same: Option<i64> = tx
            .query_row(
                &format!("SELECT id FROM mem_entries WHERE {MINE} AND layer=?2 AND layer_key=?3 AND lower(text)=lower(?4)"),
                params![teammate, layer, key, text],
                |r| r.get(0),
            )
            .optional()
            .map_err(db)?;
        let id = match same {
            Some(id) => {
                tx.execute(
                    "UPDATE mem_entries SET updated_at=?2, origin=CASE WHEN ?3='' THEN origin ELSE ?3 END WHERE id=?1",
                    params![id, at, origin],
                )
                .map_err(db)?;
                crate::memlayers::oplog::log(&tx, id, "touch", &by, at).map_err(db)?;
                id
            }
            None => {
                tx.execute(
                    "INSERT INTO mem_entries(owner_kind,owner_id,layer,layer_key,home,text,kind,source,created_at,updated_at,origin)
                     VALUES('teammate',?1,?2,?3,NULL,?4,'note','teammate',?5,?5,?6)",
                    params![teammate, layer, key, text, at, origin],
                )
                .map_err(db)?;
                let id = tx.last_insert_rowid();
                crate::memlayers::oplog::log(&tx, id, "create", &by, at).map_err(db)?;
                id
            }
        };
        // The cap: the least used of the oldest are forgotten first, never the one just kept.
        let over = ids(
            &tx,
            &format!(
                "SELECT id FROM mem_entries WHERE {MINE} AND id!=?2 ORDER BY uses ASC, updated_at ASC, id ASC
                 LIMIT max(0, (SELECT COUNT(*) FROM mem_entries WHERE {MINE}) - ?3)"
            ),
            params![teammate, id, MAX_ENTRIES as i64],
        )
        .map_err(db)?;
        forget(&tx, &over, &by, at).map_err(db)?;
        let m = tx
            .query_row(
                &format!("SELECT {COLS} FROM mem_entries WHERE id=?1"),
                [id],
                row,
            )
            .map_err(db)?;
        tx.commit().map_err(db)?;
        Ok(m)
    }

    /// Move each live `teammate_memory` row into the layered store through [`Store::mate_remember`]: the
    /// owner, layer and key its scope means today, with its use count and age kept. The same text already
    /// there is counted `already`, never doubled; a row the write path would refuse (no teammate, an
    /// unknown scope, a temporary source chat) is `skipped`. `dry_run` counts and writes nothing.
    /// Idempotent: a second run moves nothing (ADR one-memory-engine slice 2).
    pub fn import_teammate_memory(&self, dry_run: bool) -> Result<MateImportReport, String> {
        let mut st = self
            .conn
            .prepare(
                "SELECT teammate, scope, text, source_chat, uses, created_at, updated_at
                 FROM teammate_memory ORDER BY id",
            )
            .map_err(db)?;
        let rows = st
            .query_map([], |r| {
                Ok((
                    r.get::<_, String>(0)?,
                    r.get::<_, String>(1)?,
                    r.get::<_, String>(2)?,
                    r.get::<_, Option<i64>>(3)?,
                    r.get::<_, i64>(4)?,
                    r.get::<_, i64>(5)?,
                    r.get::<_, i64>(6)?,
                ))
            })
            .map_err(db)?
            .collect::<rusqlite::Result<Vec<_>>>()
            .map_err(db)?;
        let mut rep = MateImportReport::default();
        for (teammate, sc, text, source_chat, uses, created_at, updated_at) in rows {
            rep.scanned += 1;
            let (layer, key) = place_of(&teammate, &sc);
            if teammate.trim().is_empty()
                || !(sc == GLOBAL || sc.starts_with("project:") || sc.starts_with("workspace:"))
                || source_chat
                    .filter(|c| self.mem_is_temporary(*c).unwrap_or(true))
                    .is_some()
            {
                rep.skipped += 1;
                continue;
            }
            let present = self
                .conn
                .query_row(
                    &format!("SELECT 1 FROM mem_entries WHERE {MINE} AND layer=?2 AND layer_key=?3 AND lower(text)=lower(?4)"),
                    params![teammate, layer, key, text],
                    |_| Ok(true),
                )
                .optional()
                .map_err(db)?
                .unwrap_or(false);
            if dry_run {
                if present {
                    rep.already += 1
                } else {
                    rep.imported += 1
                }
                continue;
            }
            match self.mate_remember(&teammate, &sc, &text, source_chat) {
                Ok(m) => {
                    self.conn
                        .execute(
                            "UPDATE mem_entries SET uses=max(uses,?2), created_at=min(created_at,?3),
                             updated_at=min(updated_at,?4) WHERE id=?1",
                            params![m.id, uses, created_at, updated_at],
                        )
                        .map_err(db)?;
                    if present {
                        rep.already += 1
                    } else {
                        rep.imported += 1
                    }
                }
                Err(_) => rep.skipped += 1,
            }
        }
        Ok(rep)
    }

    /// One teammate's entries, newest first; `scope` narrows them to one scope.
    pub fn mate_memories(
        &self,
        teammate: &str,
        scope: Option<&str>,
    ) -> rusqlite::Result<Vec<MateMemory>> {
        let (layer, key) = scope.map(|s| place_of(teammate, s)).unzip();
        let mut st = self.conn.prepare(&format!(
            "SELECT {COLS} FROM mem_entries WHERE {MINE} AND (?2 IS NULL OR (layer=?2 AND layer_key=?3))
             ORDER BY updated_at DESC, id DESC"
        ))?;
        let rows = st.query_map(params![teammate, layer, key], row)?;
        rows.collect()
    }

    /// Forget one of `teammate`'s entries (restorable for 30 days, as every layered entry). Another teammate's id
    /// forgets nothing.
    pub fn mate_forget(&self, teammate: &str, id: i64) -> rusqlite::Result<bool> {
        let tx = rusqlite::Transaction::new_unchecked(&self.conn, TransactionBehavior::Immediate)?;
        let mine = ids(
            &tx,
            &format!("SELECT id FROM mem_entries WHERE {MINE} AND id=?2"),
            params![teammate, id],
        )?;
        let n = forget(&tx, &mine, &format!("teammate:{teammate}"), now())?;
        tx.commit()?;
        Ok(n > 0)
    }

    /// Forget every entry of `teammate`. Returns how many.
    pub fn mate_forget_all(&self, teammate: &str) -> rusqlite::Result<usize> {
        let tx = rusqlite::Transaction::new_unchecked(&self.conn, TransactionBehavior::Immediate)?;
        let mine = ids(
            &tx,
            &format!("SELECT id FROM mem_entries WHERE {MINE}"),
            [teammate],
        )?;
        let n = forget(&tx, &mine, &format!("teammate:{teammate}"), now())?;
        tx.commit()?;
        Ok(n)
    }

    /// What a turn of `teammate` in `project` (a [`project_scope`], or none) is given: its global entries and that
    /// workspace's, ranked by how new and how often used they are together, as many as fit `tokens`. The ones given count
    /// as used once more.
    pub fn mate_recall(
        &self,
        teammate: &str,
        project: Option<&str>,
        tokens: usize,
    ) -> rusqlite::Result<Vec<MateMemory>> {
        let scopes = vec![GLOBAL.to_string(), project.unwrap_or(GLOBAL).to_string()];
        self.recall_scopes(teammate, &scopes, tokens)
    }
    /// What a turn of `teammate` in the folder `folder` is given: its global entries, that folder's, and those of every workspace
    /// the folder is linked into, ranked as [`Store::mate_recall`] does. Never another workspace's or another teammate's.
    pub fn mate_recall_in(
        &self,
        teammate: &str,
        folder: Option<&str>,
        tokens: usize,
    ) -> rusqlite::Result<Vec<MateMemory>> {
        let mut scopes = vec![GLOBAL.to_string()];
        if let Some(f) = folder {
            scopes.extend(project_scope(Some(f)));
            if let Ok(ws) = self.workspaces_of_project(f) {
                scopes.extend(ws.iter().map(|w| workspace_scope(w)));
            }
        }
        self.recall_scopes(teammate, &scopes, tokens)
    }
    fn recall_scopes(
        &self,
        teammate: &str,
        scopes: &[String],
        tokens: usize,
    ) -> rusqlite::Result<Vec<MateMemory>> {
        // Its own notes sit on the Personal side: a Pilot the person turned reading off for there is given none.
        if !self.mem_access(None, teammate).is_ok_and(|a| a.read) {
            return Ok(vec![]);
        }
        // Reviewed only: a run's note waits for the person before it reads as the Pilot's own.
        let mut st = self.conn.prepare(&format!(
            "SELECT {COLS} FROM mem_entries WHERE {MINE} AND reviewed=1"
        ))?;
        let all: Vec<MateMemory> = st
            .query_map([teammate], row)?
            .filter(|m| m.as_ref().map_or(true, |m| scopes.contains(&m.scope)))
            .collect::<rusqlite::Result<_>>()?;
        let picked = rank(all, tokens);
        for m in &picked {
            self.conn
                .execute("UPDATE mem_entries SET uses=uses+1 WHERE id=?1", [m.id])?;
        }
        Ok(picked)
    }
}

/// The app setting that lets every Pilot search every Pilot's sessions (Settings > Memory; off by default).
const SHARED_SESSIONS: &str = "memory.shared_sessions";

/// A Pilot's sessions (MEMORY-SYNC S4): the chats that carry its marker, whose run logs it searches on demand
/// instead of a summary.
impl Store {
    /// The chats `pilot` ran in, oldest first.
    pub fn pilot_sessions(&self, pilot: &str) -> rusqlite::Result<Vec<i64>> {
        ids(
            &self.conn,
            "SELECT DISTINCT thread_id FROM messages m JOIN threads t ON t.id=m.thread_id
             WHERE t.kind!='review' AND m.kind='teammate' AND json_extract(m.body,'$.id')=?1
             ORDER BY thread_id",
            [pilot],
        )
    }

    /// The Pilot whose chat `thread` is, by its marker.
    pub fn session_pilot(&self, thread: i64) -> Option<String> {
        self.conn
            .query_row(
                "SELECT json_extract(body,'$.id') FROM messages WHERE thread_id=?1 AND kind='teammate' ORDER BY id LIMIT 1",
                [thread],
                |r| r.get(0),
            )
            .optional()
            .ok()
            .flatten()
    }

    pub fn sessions_shared(&self) -> rusqlite::Result<bool> {
        Ok(self.kv(SHARED_SESSIONS)?.as_deref() == Some("on"))
    }

    pub fn set_sessions_shared(&self, on: bool) -> rusqlite::Result<()> {
        self.set_kv(SHARED_SESSIONS, if on { "on" } else { "off" })
    }

    /// The sessions `pilot` may read: its own, or every Pilot's while shared; `asked` narrows to one of them, and
    /// one it may not read is refused.
    pub fn session_scope(&self, pilot: &str, asked: Option<i64>) -> Result<Vec<i64>, String> {
        let pool = if self.sessions_shared().map_err(db)? {
            ids(
                &self.conn,
                "SELECT DISTINCT thread_id FROM messages m JOIN threads t ON t.id=m.thread_id
                 WHERE t.kind!='review' AND m.kind='teammate' ORDER BY thread_id",
                rusqlite::params![],
            )
        } else {
            self.pilot_sessions(pilot)
        }
        .map_err(db)?;
        match asked {
            None => Ok(pool),
            Some(t) if pool.contains(&t) => Ok(vec![t]),
            Some(t) => Err(format!("Session {t} is not one {pilot} may read.")),
        }
    }

    /// The run log lines of the sessions `pilot` may read that match `query`, best first.
    pub fn session_search(
        &self,
        pilot: &str,
        query: &str,
        asked: Option<i64>,
        kinds: &[crate::runlog::Kind],
        limit: usize,
    ) -> Result<Vec<crate::runlog::Hit>, String> {
        let root = self.runlog_root().ok_or("This store keeps no run log.")?;
        crate::runlog::RunLog::at(root)
            .search_in(query, &self.session_scope(pilot, asked)?, kinds, limit)
            .map_err(|e| e.to_string())
    }

    /// The header a fresh session of `pilot` gets to carry on its session `thread` ([`crate::runlog::session_note`]).
    pub fn session_continue(&self, pilot: &str, thread: i64) -> Result<String, String> {
        if !self.pilot_sessions(pilot).map_err(db)?.contains(&thread) {
            return Err(format!("Session {thread} is not one of {pilot}'s."));
        }
        let path = self.runlog_root().map(|r| {
            crate::runlog::RunLog::at(r)
                .path(thread)
                .to_string_lossy()
                .into_owned()
        });
        Ok(crate::runlog::session_note(pilot, thread, path.as_deref()))
    }
}

/// Newest and most used first: each entry's place by recency plus its place by use (the lower the sum, the earlier; ties
/// go to the newer), then as many as fit `tokens`. An entry too big for what is left is skipped and smaller ones still go in.
pub fn rank(all: Vec<MateMemory>, tokens: usize) -> Vec<MateMemory> {
    let n = all.len();
    let mut by_new: Vec<usize> = (0..n).collect();
    crate::sort::by_key(&mut by_new, |&i| {
        std::cmp::Reverse((all[i].updated_at, all[i].id))
    });
    let mut by_use: Vec<usize> = (0..n).collect();
    crate::sort::by_key(&mut by_use, |&i| {
        std::cmp::Reverse((all[i].uses, all[i].updated_at, all[i].id))
    });
    let mut score = vec![0usize; n];
    for (place, &i) in by_new.iter().enumerate() {
        score[i] += place;
    }
    for (place, &i) in by_use.iter().enumerate() {
        score[i] += place;
    }
    let mut order: Vec<usize> = (0..n).collect();
    crate::sort::by_key(&mut order, |&i| {
        (score[i], std::cmp::Reverse((all[i].updated_at, all[i].id)))
    });
    let mut left = tokens;
    let mut keep = vec![false; n];
    for &i in &order {
        let cost = crate::context::estimate_tokens(&all[i].text) + 4;
        if cost <= left {
            left -= cost;
            keep[i] = true;
        }
    }
    let mut slots: Vec<Option<MateMemory>> = all.into_iter().map(Some).collect();
    order
        .iter()
        .filter(|&&i| keep[i])
        .filter_map(|&i| slots[i].take())
        .collect()
}

#[cfg(test)]
mod tests;
