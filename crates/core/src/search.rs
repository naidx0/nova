//! One search over messages, docs, tickets, memory notes and file names (docs/redesign/GAPS.md 2.9; the palette 006 and
//! 007, chat search 112): an FTS5 index (`search_docs` and `search_fts`, schema 38) with no stemming, so errors, paths and
//! numbers match as written. Docs, tickets, notes and files are kept in step by triggers; messages, which an agent streams
//! a few characters a row, are joined into what a person reads as one message and indexed on the next search.
use crate::chatapi::ApiError;
use crate::store::Store;
use rusqlite::{params_from_iter, OptionalExtension};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;

/// The most of one document that is indexed, in bytes.
const CAP: usize = 65_536;
/// Message rows indexed per search at most, so a large backlog never holds the store for long.
const BATCH: i64 = 2_000;
/// The highest message id indexed. The store's `search_mark_follows_delete` trigger names this key too (1132).
pub(crate) const MARK: &str = "search.messages";
/// Matches ranked by relevance at most; more are listed newest first.
const RANKED: usize = 2_000;
pub const KINDS: [&str; 5] = ["message", "doc", "ticket", "memory", "file"];

macro_rules! basename {
    ($p:literal) => {
        concat!(
            "replace(replace(",
            $p,
            ",'\\','/'), rtrim(replace(",
            $p,
            ",'\\','/'), replace(replace(",
            $p,
            ",'\\','/'), '/', '')), '')"
        )
    };
}

/// Schema 38's search tables, their triggers, and the documents that exist already (messages follow on the next search).
/// A note's project and chat are read when it is found: a trigger naming them would hold those columns in place.
/// Safe to run again: a document indexed already is kept.
pub(crate) const SCHEMA: &str = concat!(
    r#"
CREATE TABLE IF NOT EXISTS search_docs(
  id INTEGER PRIMARY KEY, kind TEXT NOT NULL, src TEXT NOT NULL, ref INTEGER NOT NULL, thread_id INTEGER, author TEXT,
  role TEXT, open INTEGER NOT NULL DEFAULT 0, title TEXT NOT NULL, body TEXT NOT NULL, place TEXT, at INTEGER NOT NULL,
  UNIQUE(src, ref));
CREATE INDEX IF NOT EXISTS search_docs_thread ON search_docs(thread_id, open);
CREATE VIRTUAL TABLE IF NOT EXISTS search_fts USING fts5(title, body, content='search_docs', content_rowid='id',
  tokenize='unicode61 remove_diacritics 2', prefix='2 3');
INSERT INTO search_fts(search_fts, rank) VALUES('rank', 'bm25(4.0, 1.0)');
CREATE TRIGGER IF NOT EXISTS search_docs_ai AFTER INSERT ON search_docs BEGIN
  INSERT INTO search_fts(rowid,title,body) VALUES(new.id,new.title,new.body); END;
CREATE TRIGGER IF NOT EXISTS search_docs_ad AFTER DELETE ON search_docs BEGIN
  INSERT INTO search_fts(search_fts,rowid,title,body) VALUES('delete',old.id,old.title,old.body); END;
CREATE TRIGGER IF NOT EXISTS search_docs_au AFTER UPDATE OF title, body ON search_docs BEGIN
  INSERT INTO search_fts(search_fts,rowid,title,body) VALUES('delete',old.id,old.title,old.body);
  INSERT INTO search_fts(rowid,title,body) VALUES(new.id,new.title,new.body); END;
CREATE TRIGGER IF NOT EXISTS search_threads_ad AFTER DELETE ON threads BEGIN
  DELETE FROM search_docs WHERE src='message' AND thread_id=old.id; END;
CREATE TRIGGER IF NOT EXISTS search_artifacts_ai AFTER INSERT ON artifacts BEGIN
  DELETE FROM search_docs WHERE src='artifact' AND ref IN
    (SELECT id FROM artifacts WHERE thread_id=new.thread_id AND key=new.key AND id<>new.id);
  INSERT INTO search_docs(kind,src,ref,thread_id,title,body,at) VALUES(
    CASE WHEN new.path='' THEN 'doc' ELSE 'file' END, 'artifact', new.id, new.thread_id,
    CASE WHEN new.path='' THEN new.title ELSE "#,
    basename!("new.path"),
    r#" END,
    CASE WHEN new.path='' THEN substr(new.content,1,65536) ELSE new.path END, new.created_at); END;
CREATE TRIGGER IF NOT EXISTS search_artifacts_ad AFTER DELETE ON artifacts BEGIN
  DELETE FROM search_docs WHERE src='artifact' AND ref=old.id; END;
CREATE TRIGGER IF NOT EXISTS search_canvas_ai AFTER INSERT ON canvas_items WHEN new.hidden=0 BEGIN
  INSERT INTO search_docs(kind,src,ref,title,body,place,at) VALUES(CASE WHEN new.kind IN ('file','image') THEN 'file'
    ELSE 'doc' END, 'canvas', new.id, new.title, substr(new.body,1,65536), new.project, new.updated_at); END;
CREATE TRIGGER IF NOT EXISTS search_canvas_au AFTER UPDATE ON canvas_items BEGIN
  DELETE FROM search_docs WHERE src='canvas' AND ref=old.id;
  INSERT INTO search_docs(kind,src,ref,title,body,place,at) SELECT CASE WHEN new.kind IN ('file','image') THEN 'file'
    ELSE 'doc' END, 'canvas', new.id, new.title, substr(new.body,1,65536), new.project, new.updated_at
    WHERE new.hidden=0; END;
CREATE TRIGGER IF NOT EXISTS search_canvas_ad AFTER DELETE ON canvas_items BEGIN
  DELETE FROM search_docs WHERE src='canvas' AND ref=old.id; END;
CREATE TRIGGER IF NOT EXISTS search_tickets_ai AFTER INSERT ON tickets BEGIN
  INSERT INTO search_docs(kind,src,ref,title,body,place,at)
    VALUES('ticket','ticket',new.id,new.title,substr(new.spec,1,65536),new.status,new.updated_at); END;
CREATE TRIGGER IF NOT EXISTS search_tickets_au AFTER UPDATE OF title, spec, status ON tickets BEGIN
  UPDATE search_docs SET title=new.title, body=substr(new.spec,1,65536), place=new.status, at=new.updated_at
    WHERE src='ticket' AND ref=new.id; END;
CREATE TRIGGER IF NOT EXISTS search_tickets_ad AFTER DELETE ON tickets BEGIN
  DELETE FROM search_docs WHERE src='ticket' AND ref=old.id; END;
CREATE TRIGGER IF NOT EXISTS search_memory_ai AFTER INSERT ON memory BEGIN
  INSERT INTO search_docs(kind,src,ref,title,body,at)
    VALUES('memory','memory',new.id,new.key,substr(new.body,1,65536),new.updated_at); END;
CREATE TRIGGER IF NOT EXISTS search_memory_au AFTER UPDATE OF key, body ON memory BEGIN
  UPDATE search_docs SET title=new.key, body=substr(new.body,1,65536), at=new.updated_at
    WHERE src='memory' AND ref=new.id; END;
CREATE TRIGGER IF NOT EXISTS search_memory_ad AFTER DELETE ON memory BEGIN
  DELETE FROM search_docs WHERE src='memory' AND ref=old.id; END;
INSERT OR IGNORE INTO search_docs(kind,src,ref,thread_id,title,body,at) SELECT CASE WHEN a.path='' THEN 'doc' ELSE 'file' END,
  'artifact', a.id, a.thread_id, CASE WHEN a.path='' THEN a.title ELSE "#,
    basename!("a.path"),
    r#" END,
  CASE WHEN a.path='' THEN substr(a.content,1,65536) ELSE a.path END, a.created_at FROM artifacts a
  WHERE a.version=(SELECT MAX(version) FROM artifacts b WHERE b.thread_id=a.thread_id AND b.key=a.key);
INSERT OR IGNORE INTO search_docs(kind,src,ref,title,body,place,at) SELECT CASE WHEN kind IN ('file','image') THEN 'file'
  ELSE 'doc' END, 'canvas', id, title, substr(body,1,65536), project, updated_at FROM canvas_items WHERE hidden=0;
INSERT OR IGNORE INTO search_docs(kind,src,ref,title,body,place,at)
  SELECT 'ticket','ticket',id,title,substr(spec,1,65536),status,updated_at FROM tickets;
INSERT OR IGNORE INTO search_docs(kind,src,ref,title,body,at)
  SELECT 'memory','memory',id,key,substr(body,1,65536),updated_at FROM memory;
"#
);

#[derive(Debug, Clone, Deserialize)]
pub struct Scope {
    /// A chat: the thread given, its root and every side thread under it.
    pub thread_id: i64,
}

#[derive(Debug, Clone, Default, Deserialize)]
pub struct Query {
    #[serde(default)]
    pub query: String,
    pub scope: Option<Scope>,
    pub kinds: Option<Vec<String>>,
    pub limit: Option<usize>,
    pub cursor: Option<String>,
    /// Only this author's messages: `me`, a pilot's or a chat member's name (any case).
    pub from: Option<String>,
    /// Only the chats of this title (any case): their root threads and every side thread.
    pub place: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Hit {
    pub kind: String,
    /// The message (its first row), artifact, canvas item, ticket or note id.
    pub id: i64,
    pub title: String,
    /// Byte ranges of `title` that matched.
    pub title_matches: Vec<[usize; 2]>,
    pub snippet: String,
    /// Byte ranges of `snippet` that matched.
    pub matches: Vec<[usize; 2]>,
    /// The chat's title; a ticket's status; a doc's or note's project.
    #[serde(rename = "where")]
    pub place: Option<String>,
    pub at: i64,
    pub thread_id: Option<i64>,
    /// The pilot who wrote a message.
    pub pilot: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Found {
    pub total: usize,
    pub items: Vec<Hit>,
    /// The next page's cursor, or null on the last page.
    pub cursor: Option<String>,
    /// Messages are still being indexed: the next search may find more.
    pub indexing: bool,
}

/// The FTS5 expression for what the person typed. Each word is matched as written, its pieces (split where FTS5 splits:
/// at anything that is not a letter or digit) as one phrase, so `src/main.rs` or `E0599:` match only that sequence; the
/// last word is a prefix while it is being typed (no space after it); `"quoted words"` are one exact phrase.
pub fn match_expr(q: &str) -> Option<String> {
    let mut terms: Vec<(String, bool)> = vec![];
    for (i, part) in q.split('"').enumerate() {
        let words: Vec<&str> = if i % 2 == 1 {
            vec![part]
        } else {
            part.split_whitespace().collect()
        };
        for w in words {
            let pieces: Vec<&str> = w
                .split(|c: char| !c.is_alphanumeric())
                .filter(|p| !p.is_empty())
                .collect();
            if !pieces.is_empty() {
                terms.push((format!("\"{}\"", pieces.join(" ")), i % 2 == 0));
            }
        }
    }
    let typing = !q.ends_with(|c: char| c.is_whitespace() || c == '"');
    let last = terms.len().checked_sub(1)?;
    Some(
        terms
            .iter()
            .enumerate()
            .map(|(i, (t, bare))| {
                if i == last && *bare && typing {
                    format!("{t}*")
                } else {
                    t.clone()
                }
            })
            .collect::<Vec<_>>()
            .join(" "),
    )
}

/// Text between FTS5's markers (`\u{1}` and `\u{2}`) as plain text and the byte ranges that were marked.
fn unmark(s: &str) -> (String, Vec<[usize; 2]>) {
    let (mut out, mut ranges, mut start) = (String::with_capacity(s.len()), vec![], 0);
    for c in s.chars() {
        match c {
            '\u{1}' => start = out.len(),
            '\u{2}' => ranges.push([start, out.len()]),
            _ => out.push(c),
        }
    }
    (out, ranges)
}

fn cap(s: &mut String) {
    if s.len() > CAP {
        let mut n = CAP;
        while !s.is_char_boundary(n) {
            n -= 1;
        }
        s.truncate(n);
    }
}

fn close(slot: &mut Option<Seg>, done: &mut Vec<Seg>) {
    if let Some(mut s) = slot.take() {
        s.open = false;
        done.push(s);
    }
}

/// The blocks Nova wraps a request in ([`crate::context`]: memory, the harness text, history, the omitted-history
/// note): Nova's own words, never what was said, so a message that repeats its prompt is indexed without them.
const WRAPPING: [(&str, &str); 4] = [
    ("<memory>\n", "</memory>\n"),
    ("<sequence>\n", "</sequence>\n"),
    ("<history>\n", "</history>\n"),
    ("<note>", " earlier messages omitted.</note>\n"),
];

/// `text` without every whole [`WRAPPING`] block in it. A block still streaming (no end yet) stays until its end
/// arrives and the message is indexed again.
fn unwrapped(text: &str) -> String {
    let mut out = text.to_string();
    for (open, close) in WRAPPING {
        let mut from = 0;
        while let Some(at) = out[from..].find(open).map(|i| from + i) {
            match out[at + open.len()..].find(close) {
                Some(end) => out.replace_range(at..at + open.len() + end + close.len(), ""),
                None => from = at + open.len(),
            }
        }
    }
    out
}

/// One message being joined from its rows.
/// A reply whose rows `first..=last` of `thread` are being folded into row `last` after the indexer read up to row
/// `indexed` (at or past `first`). When the indexer read all of it, the segment holding it already has its words as the
/// folded row has them, and only moves onto the kept row when it started inside the reply (so the fold's delete leaves
/// it). When it read part, the segment drops that part and takes the folded row whole when the indexer reaches it.
///
/// The segment holding them is the newest of the thread's that starts at a text row at or before `first`: the indexer
/// adds a text row to the segment it has open, or starts one there. An error has a segment of its own that leaves the
/// open one open (so the newest segment of all may be the error's, and the one holding the reply may hold words after
/// it too); a reply another row ended may sit in a closed one.
pub(crate) fn refold(
    c: &rusqlite::Connection,
    thread: i64,
    (first, last): (i64, i64),
    indexed: i64,
) -> rusqlite::Result<()> {
    let Some((doc, from)): Option<(i64, i64)> = c
        .query_row(
            "SELECT d.id, d.ref FROM search_docs d JOIN messages m ON m.id=d.ref AND m.kind='text'
             WHERE d.src='message' AND d.thread_id=?1 AND d.ref<=?2 ORDER BY d.ref DESC LIMIT 1",
            rusqlite::params![thread, first],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .optional()?
    else {
        return Ok(());
    };
    c.execute(
        "UPDATE search_docs SET ref=?2 WHERE id=?1 AND ref>=?3",
        rusqlite::params![doc, last, first],
    )?;
    if indexed >= last {
        return Ok(());
    }
    let mut text = String::new();
    let before: Vec<String> = c
        .prepare_cached(
            "SELECT body FROM messages WHERE thread_id=?1 AND id>=?2 AND id<?3 AND kind='text' ORDER BY id",
        )?
        .query_map(rusqlite::params![thread, from, first], |r| r.get(0))?
        .collect::<rusqlite::Result<_>>()?;
    for body in &before {
        text.push_str(&crate::unread::text_of(body));
    }
    cap(&mut text);
    c.execute(
        "UPDATE search_docs SET body=?2 WHERE id=?1",
        rusqlite::params![doc, unwrapped(&text)],
    )?;
    Ok(())
}

struct Seg {
    doc: Option<i64>,
    first: i64,
    thread: i64,
    role: String,
    author: Option<String>,
    text: String,
    at: i64,
    open: bool,
}

impl Store {
    fn open_seg(&self, thread: i64) -> rusqlite::Result<Option<Seg>> {
        self.conn
            .prepare_cached(
                "SELECT id, ref, role, author, body, at FROM search_docs WHERE thread_id=?1 AND src='message' AND open=1
                 ORDER BY id DESC LIMIT 1",
            )?
            .query_row([thread], |r| {
                Ok(Seg {
                    doc: Some(r.get(0)?),
                    first: r.get(1)?,
                    thread,
                    role: r.get(2)?,
                    author: r.get(3)?,
                    text: r.get(4)?,
                    at: r.get(5)?,
                    open: true,
                })
            })
            .optional()
    }

    fn put_seg(&self, s: &Seg) -> rusqlite::Result<()> {
        let text = unwrapped(&s.text);
        let s = &Seg {
            text,
            role: s.role.clone(),
            author: s.author.clone(),
            ..*s
        };
        match s.doc {
            Some(id) => self.conn.execute(
                "UPDATE search_docs SET body=?2, open=?3 WHERE id=?1",
                rusqlite::params![id, s.text, s.open],
            ),
            None => self.conn.execute(
                "INSERT INTO search_docs(kind,src,ref,thread_id,author,role,open,title,body,at)
                 VALUES('message','message',?1,?2,?3,?4,?5,'',?6,?7)",
                rusqlite::params![s.first, s.thread, s.author, s.role, s.open, s.text, s.at],
            ),
        }
        .map(|_| ())
    }

    /// Index the message rows written since the last call, at most [`BATCH`]: a person's text is one message, an agent's
    /// streamed rows are one until its turn ends (`exit`, `done`), a person speaks or another author starts (as
    /// [`crate::unread`] counts them); an error is one of its own. `true` when rows are left for the next call.
    ///
    /// The rows are read and their segments written in one IMMEDIATE transaction, so a reply fold committing from the
    /// other process (app and seqd) cannot delete a row between the read and the write. A cheap read first keeps an
    /// idle call from taking the write lock.
    pub fn index_messages(&self) -> rusqlite::Result<bool> {
        const NEW: &str = "FROM messages WHERE id>?1 AND kind IN ('text','error','exit','done')";
        let mark = || -> rusqlite::Result<i64> {
            Ok(self.kv(MARK)?.and_then(|v| v.parse().ok()).unwrap_or(0))
        };
        let pending: bool =
            self.conn
                .query_row(&format!("SELECT EXISTS(SELECT 1 {NEW})"), [mark()?], |r| {
                    r.get(0)
                })?;
        if !pending {
            return Ok(false);
        }
        let tx = rusqlite::Transaction::new_unchecked(
            &self.conn,
            rusqlite::TransactionBehavior::Immediate,
        )?;
        let from = mark()?;
        type Row = (i64, i64, String, String, Option<String>, String, i64);
        let rows: Vec<Row> = self
            .conn
            .prepare_cached(
                "SELECT id, thread_id, role, kind, author, CASE WHEN kind IN ('text','error') THEN body ELSE '' END,
                 created_at FROM messages WHERE id>?1 AND kind IN ('text','error','exit','done') ORDER BY id LIMIT ?2",
            )?
            .query_map([from, BATCH], |r| {
                Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?, r.get(5)?, r.get(6)?))
            })?
            .collect::<rusqlite::Result<_>>()?;
        #[cfg(test)]
        tests::AFTER_READ.with(|h| h.take().map(|f| f()));
        let Some(last) = rows.last().map(|r| r.0) else {
            return Ok(false);
        };
        let mut open: HashMap<i64, Option<Seg>> = HashMap::new();
        let mut done: Vec<Seg> = vec![];
        for (id, thread, role, kind, author, body, at) in &rows {
            if !open.contains_key(thread) {
                open.insert(*thread, self.open_seg(*thread)?);
            }
            let slot = open.get_mut(thread).expect("just filled");
            let text = match kind.as_str() {
                "text" => crate::unread::text_of(body),
                "error" => crate::json_from_str::<serde_json::Value>(body)
                    .ok()
                    .and_then(|v| v["message"].as_str().map(String::from))
                    .unwrap_or_else(|| body.clone()),
                _ => {
                    close(slot, &mut done);
                    continue;
                }
            };
            let person = role == "user";
            match slot {
                Some(s) if kind == "text" && !person && s.author == *author => {
                    s.text.push_str(&text);
                    cap(&mut s.text);
                }
                _ => {
                    let mut s = Seg {
                        doc: None,
                        first: *id,
                        thread: *thread,
                        role: role.clone(),
                        author: author.clone(),
                        text,
                        at: *at,
                        open: kind == "text" && !person,
                    };
                    cap(&mut s.text);
                    if s.open {
                        close(slot, &mut done);
                        *slot = Some(s);
                    } else {
                        if kind == "text" {
                            close(slot, &mut done);
                        }
                        done.push(s);
                    }
                }
            }
        }
        for s in done.iter().chain(open.values().flatten()) {
            self.put_seg(s)?;
        }
        self.set_kv(MARK, &last.to_string())?;
        tx.commit()?;
        Ok(rows.len() as i64 == BATCH)
    }

    /// Who wrote a message, as a person reads it, and the pilot when one did.
    fn author_of(
        &self,
        thread: Option<i64>,
        role: &str,
        author: Option<&str>,
    ) -> (String, Option<String>) {
        let mate = |id: &str| self.teammate(id).ok().flatten();
        match (role, author) {
            ("user", None | Some("me")) => ("You".into(), None),
            (_, Some(a)) if a.starts_with("mate:") => {
                let id = &a[5..];
                (
                    mate(id).map_or(id.to_string(), |t| t.name),
                    Some(id.to_string()),
                )
            }
            (_, Some(a)) => {
                let name: Option<String> = self
                    .conn
                    .query_row(
                        "SELECT name FROM chat_members WHERE id=?1 LIMIT 1",
                        [a],
                        |r| r.get(0),
                    )
                    .optional()
                    .ok()
                    .flatten();
                (name.unwrap_or_else(|| a.to_string()), None)
            }
            _ => match thread.and_then(|t| self.side_pilot(t)) {
                Some(t) => (t.name, Some(t.id)),
                None => {
                    let agent = thread
                        .and_then(|t| self.thread(t).ok().flatten())
                        .map(|t| t.agent)
                        .unwrap_or_default();
                    let name = crate::providers::registry()
                        .provider(&agent)
                        .map(|p| p.name.clone());
                    (name.unwrap_or(agent), None)
                }
            },
        }
    }

    /// The pilot a side thread runs as: its marker follows the prompt that opened it, so only the first rows are read.
    fn side_pilot(&self, thread: i64) -> Option<crate::teammates::Teammate> {
        let body: String = self
            .conn
            .query_row(
                "SELECT body FROM (SELECT kind, body FROM messages WHERE thread_id=?1 ORDER BY id LIMIT 4)
                 WHERE kind='teammate' LIMIT 1",
                [thread],
                |r| r.get(0),
            )
            .ok()?;
        let id = crate::json_from_str::<serde_json::Value>(&body).ok()?["id"]
            .as_str()?
            .to_string();
        self.teammate(&id).ok().flatten()
    }

    fn root_title(&self, mut id: i64) -> Option<String> {
        for _ in 0..32 {
            let t = self.thread(id).ok().flatten()?;
            match t.parent_id {
                Some(p) => id = p,
                None => return Some(t.title),
            }
        }
        None
    }

    /// The filter that keeps one author's messages (`from`): the person by `me`, a pilot (its own rows and the side
    /// threads it runs, as `author_of` names them) or a chat member, by name in any case. An unknown name keeps none.
    fn author_filter(
        &self,
        name: &str,
        p: &mut Vec<rusqlite::types::Value>,
    ) -> Result<String, ApiError> {
        if name.eq_ignore_ascii_case("me") || name.eq_ignore_ascii_case("you") {
            return Ok(
                " AND d.kind='message' AND d.role='user' AND coalesce(d.author,'me')='me'".into(),
            );
        }
        let lower = name.to_lowercase();
        let mut or = vec!["0".to_string()];
        for t in self
            .teammates()?
            .into_iter()
            .filter(|t| t.name.to_lowercase() == lower)
        {
            or.push("d.author=?".into());
            p.push(format!("mate:{}", t.id).into());
            or.push(
                "(d.author IS NULL AND coalesce(d.role,'')<>'user' AND d.thread_id IN (SELECT thread_id FROM messages
                 WHERE kind='teammate' AND json_extract(body,'$.id')=?))"
                    .into(),
            );
            p.push(t.id.into());
        }
        let members: Vec<String> = self
            .conn
            .prepare("SELECT DISTINCT id FROM chat_members WHERE lower(name)=?1")?
            .query_map([&lower], |r| r.get(0))?
            .collect::<rusqlite::Result<_>>()?;
        for id in members {
            or.push("d.author=?".into());
            p.push(id.into());
        }
        Ok(format!(" AND d.kind='message' AND ({})", or.join(" OR ")))
    }

    /// Search everything the person can open; see docs/CORE-API.md "Search".
    pub fn search(&self, q: &Query) -> Result<Found, ApiError> {
        let mut indexing = self.index_messages()?;
        // A first search after an upgrade catches up a little more while the person is still typing.
        for _ in 0..4 {
            if !indexing {
                break;
            }
            indexing = self.index_messages()?;
        }
        let kinds = q.kinds.clone().unwrap_or_default();
        if let Some(k) = kinds.iter().find(|k| !KINDS.contains(&k.as_str())) {
            return Err(ApiError::invalid(format!(
                "There is no kind {k}: use {}.",
                KINDS.join(", ")
            )));
        }
        let limit = q.limit.unwrap_or(20).clamp(1, 100);
        let offset: usize = match &q.cursor {
            Some(c) => c
                .parse()
                .map_err(|_| ApiError::invalid("That cursor is not from this search."))?,
            None => 0,
        };
        let empty = Found {
            total: 0,
            items: vec![],
            cursor: None,
            indexing,
        };
        let expr = match_expr(&q.query);
        if expr.is_none() && q.from.is_none() && q.place.is_none() {
            return Ok(empty);
        }
        let mut root = None;
        if let Some(s) = &q.scope {
            let mut id = s.thread_id;
            for _ in 0..32 {
                let t = self
                    .thread(id)?
                    .ok_or_else(|| ApiError::not_found(format!("There is no thread {id}.")))?;
                match t.parent_id {
                    Some(parent) => id = parent,
                    None => break,
                }
            }
            root = Some(id);
        }
        // A copy whose computer left the circle is out of the list, so out of search too (only looked for while there
        // is one, so the index still counts on its own).
        let dropped = (self.conn)
            .prepare_cached("SELECT 1 FROM sync_thread_owner WHERE dropped IS NOT NULL LIMIT 1")?
            .exists([])?;
        let mut filter = match dropped {
            true => format!(
                " AND {}",
                crate::memlayers::oplog::not_dropped("d.thread_id")
            ),
            false => String::new(),
        };
        let mut p: Vec<rusqlite::types::Value> = expr.iter().map(|e| e.clone().into()).collect();
        if !kinds.is_empty() {
            filter += &format!(" AND d.kind IN ({})", vec!["?"; kinds.len()].join(","));
            p.extend(kinds.iter().map(|k| k.clone().into()));
        }
        if let Some(r) = root {
            filter += " AND d.thread_id IN (WITH RECURSIVE c(id) AS (SELECT ? UNION SELECT t.id FROM threads t JOIN c
                ON t.parent_id=c.id) SELECT id FROM c)";
            p.push(r.into());
        }
        if let Some(name) = &q.from {
            filter += &self.author_filter(name, &mut p)?;
        }
        if let Some(place) = &q.place {
            filter += " AND d.thread_id IN (WITH RECURSIVE c(id) AS (SELECT id FROM threads WHERE parent_id IS NULL
                AND lower(title)=lower(?) UNION SELECT t.id FROM threads t JOIN c ON t.parent_id=c.id) SELECT id FROM c)";
            p.push(place.clone().into());
        }
        // A filter alone reads the documents it keeps, newest first.
        let from = match expr {
            Some(_) => format!("FROM search_fts JOIN search_docs d ON d.id=search_fts.rowid WHERE search_fts MATCH ?{filter}"),
            None => format!("FROM search_docs d WHERE 1{filter}"),
        };
        // Without a filter the index counts on its own.
        let count = match filter.is_empty() {
            true => "SELECT count(*) FROM search_fts WHERE search_fts MATCH ?".to_string(),
            false => format!("SELECT count(*) {from}"),
        };
        let total = self
            .conn
            .query_row(&count, params_from_iter(&p), |r| r.get::<_, i64>(0))?
            as usize;
        // Past RANKED matches (a word just begun), newest first: ranking them all would cost the palette its keystroke.
        let order = if expr.is_none() {
            "d.at DESC, d.id DESC"
        } else if total <= RANKED {
            "rank"
        } else {
            "search_fts.rowid DESC"
        };
        p.push((limit as i64).into());
        p.push((offset as i64).into());
        type Row = (
            String,
            i64,
            Option<i64>,
            Option<String>,
            Option<String>,
            String,
            Option<String>,
            i64,
            String,
            String,
        );
        let marked = match expr {
            Some(_) => "highlight(search_fts, 0, char(1), char(2)), snippet(search_fts, 1, char(1), char(2), '...', 12)",
            None => "d.title, substr(d.body, 1, 160)",
        };
        let rows: Vec<Row> = self
            .conn
            .prepare(&format!(
                "SELECT d.kind, d.ref, d.thread_id, d.author, d.role, d.src, d.place, d.at, {marked}
                 {from} ORDER BY {order} LIMIT ? OFFSET ?"
            ))?
            .query_map(params_from_iter(&p), |r| {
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
                ))
            })?
            .collect::<rusqlite::Result<_>>()?;
        let mut who = HashMap::new();
        let mut chats = HashMap::new();
        let mut items = Vec::with_capacity(rows.len());
        for (kind, id, mut thread_id, author, role, src, mut place, at, title, snippet) in rows {
            if src == "memory" {
                (place, thread_id) = self
                    .conn
                    .query_row(
                        "SELECT project, thread_id FROM memory WHERE id=?1",
                        [id],
                        |r| Ok((r.get(0)?, r.get(1)?)),
                    )
                    .optional()?
                    .unwrap_or((None, None));
            }
            let (title, title_matches) = unmark(&title);
            let (snippet, matches) = unmark(&snippet);
            let (title, title_matches, pilot) = if kind == "message" {
                let key = (thread_id, role.clone(), author.clone());
                let (name, pilot) = who
                    .entry(key)
                    .or_insert_with(|| {
                        self.author_of(thread_id, role.as_deref().unwrap_or(""), author.as_deref())
                    })
                    .clone();
                (name, vec![], pilot)
            } else {
                (title, title_matches, None)
            };
            let place = match (src.as_str(), thread_id) {
                ("ticket", _) => place,
                (_, Some(t)) => chats.entry(t).or_insert_with(|| self.root_title(t)).clone(),
                _ => place.filter(|p| !p.is_empty()).map(|p| {
                    let p = p.trim_end_matches(['/', '\\']);
                    p.rsplit(['/', '\\']).next().unwrap_or(p).to_string()
                }),
            };
            items.push(Hit {
                kind,
                id,
                title,
                title_matches,
                snippet,
                matches,
                place,
                at,
                thread_id,
                pilot,
            });
        }
        let next = offset + items.len();
        Ok(Found {
            total,
            cursor: (next < total && !items.is_empty()).then(|| next.to_string()),
            items,
            indexing,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tickets::{NewTicket, TicketType};
    use serde_json::json;

    thread_local! {
        /// Runs once inside [`Store::index_messages`], after it read its rows and before it writes a segment.
        pub(super) static AFTER_READ: std::cell::Cell<Option<Box<dyn FnOnce()>>> = const { std::cell::Cell::new(None) };
    }

    /// 1113: the app and seqd share one database. A reply fold that commits from the other connection between the
    /// indexer's read and its write must not leave a search segment for a row the fold deleted.
    #[test]
    fn a_fold_between_the_indexers_read_and_write_leaves_no_segment_for_a_deleted_row() {
        let dir = tempfile::tempdir().unwrap();
        let db = dir.path().join("sequence.db");
        let s = Store::open(&db).unwrap();
        let t = s.create_thread("t", "claude", None).unwrap();
        s.add_text_events(t, &["a".into(), "b".into(), "c".into()])
            .unwrap();
        let other = Store::open(&db).unwrap();
        other
            .conn
            .busy_timeout(std::time::Duration::from_millis(50))
            .unwrap();
        let ran = std::rc::Rc::new(std::cell::Cell::new(false));
        let seen = ran.clone();
        AFTER_READ.with(|h| {
            h.set(Some(Box::new(move || {
                seen.set(true);
                let done = crate::AgentEvent::Done {
                    summary: String::new(),
                };
                let _ = other.record_event(t, "claude", "d0", &done);
            })))
        });
        s.index_messages().unwrap();
        assert!(ran.get(), "the interleaving hook never ran");
        let dangling: i64 = s
            .conn
            .query_row(
                "SELECT COUNT(*) FROM search_docs WHERE kind='message' AND ref NOT IN (SELECT id FROM messages)",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(dangling, 0, "a search segment points at a folded-away row");
    }

    /// A reply the indexer reached while it streamed is still stored as one row once it ends, and travels as one `msg`
    /// operation, not one per streamed piece. Search finds it once and whole, whether the indexer had read part of it
    /// or all of it.
    #[test]
    fn a_reply_indexed_while_it_streams_is_still_folded_into_one_row() {
        let mut got = vec![];
        for all_read in [false, true] {
            let dir = tempfile::tempdir().unwrap();
            let s = Store::open(dir.path().join("sequence.db")).unwrap();
            let t = s.create_thread("t", "claude", None).unwrap();
            s.add_message(t, "user", "text", "Say something").unwrap();
            s.add_run_text_events("r", t, &["quokka ".into(), "starts ".into()])
                .unwrap();
            s.index_messages().unwrap();
            s.add_run_text_events("r", t, &["and ".into(), "zephyrine ".into(), "ends".into()])
                .unwrap();
            if all_read {
                s.index_messages().unwrap();
            }
            let done = crate::AgentEvent::Done {
                summary: String::new(),
            };
            s.record_run_event_id("r", t, "claude", "d0", &done)
                .unwrap();
            while s.index_messages().unwrap() {}
            let rows: Vec<String> = s
                .conn
                .prepare(
                    "SELECT body FROM messages WHERE thread_id=?1 AND role='agent' AND kind='text'",
                )
                .unwrap()
                .query_map([t], |r| r.get(0))
                .unwrap()
                .collect::<rusqlite::Result<_>>()
                .unwrap();
            let device = s.mem_device().unwrap();
            let ops = s
                .mem_ops_since(&device, 0)
                .unwrap()
                .into_iter()
                .filter(|o| {
                    o.kind == "msg" && o.body.contains("\"role\":\"agent\",\"kind\":\"text\"")
                })
                .count();
            let docs: Vec<String> = s
                .conn
                .prepare("SELECT body FROM search_docs WHERE kind='message' AND thread_id=?1 AND role='agent'")
                .unwrap()
                .query_map([t], |r| r.get(0))
                .unwrap()
                .collect::<rusqlite::Result<_>>()
                .unwrap();
            got.push((
                all_read,
                rows.len(),
                ops,
                docs,
                find(&s, "quokka ").total,
                find(&s, "zephyrine ").total,
            ));
        }
        let whole = vec!["quokka starts and zephyrine ends".to_string()];
        assert_eq!(
            got,
            [
                (false, 1, 1, whole.clone(), 1, 1),
                (true, 1, 1, whole, 1, 1)
            ]
        );
    }

    /// An error mid-turn gets a search entry of its own and leaves the agent's open one open, so the words after it join
    /// the open entry. The fold of those words rewrites that entry, never the error's: searched after the reply's first
    /// row, after its last, or not until it ended, the error's words are found once, the reply's once, in one row.
    #[test]
    fn a_reply_after_an_error_is_folded_into_the_entry_that_holds_it() {
        let mut got = vec![];
        for point in [Some(1), Some(2), None] {
            let dir = tempfile::tempdir().unwrap();
            let s = Store::open(dir.path().join("sequence.db")).unwrap();
            let t = s.create_thread("t", "claude", None).unwrap();
            s.add_message(t, "user", "text", "Say something").unwrap();
            s.add_run_text_events("r", t, &["quokka starts ".into()])
                .unwrap();
            s.index_messages().unwrap();
            let error = crate::AgentEvent::Error {
                message: "the tool failed on a badger".into(),
            };
            s.record_run_event_id("r", t, "claude", "d0", &error)
                .unwrap();
            for (n, piece) in ["and zephyrine ", "ends"].into_iter().enumerate() {
                s.add_run_text_events("r", t, &[piece.into()]).unwrap();
                if point == Some(n + 1) {
                    s.index_messages().unwrap();
                }
            }
            let done = crate::AgentEvent::Done {
                summary: String::new(),
            };
            s.record_run_event_id("r", t, "claude", "d0", &done)
                .unwrap();
            while s.index_messages().unwrap() {}
            let after_error: i64 = s
                .conn
                .query_row(
                    "SELECT COUNT(*) FROM messages WHERE thread_id=?1 AND role='agent' AND kind='text'
                     AND id>(SELECT id FROM messages WHERE thread_id=?1 AND kind='error')",
                    [t],
                    |r| r.get(0),
                )
                .unwrap();
            let mut docs: Vec<String> = s
                .conn
                .prepare("SELECT body FROM search_docs WHERE kind='message' AND thread_id=?1 AND role<>'user'")
                .unwrap()
                .query_map([t], |r| r.get(0))
                .unwrap()
                .collect::<rusqlite::Result<_>>()
                .unwrap();
            docs.sort();
            got.push((
                point,
                after_error,
                docs,
                find(&s, "badger").total,
                find(&s, "zephyrine").total,
            ));
        }
        let docs = vec![
            "quokka starts and zephyrine ends".to_string(),
            "the tool failed on a badger".to_string(),
        ];
        assert_eq!(
            got,
            [
                (Some(1), 1, docs.clone(), 1, 1),
                (Some(2), 1, docs.clone(), 1, 1),
                (None, 1, docs, 1, 1)
            ]
        );
    }

    /// 1132: `messages.id` is reused once the newest rows are gone. A message added after deleting the newest thread
    /// must still be found, not hidden at or below the index mark.
    #[test]
    fn a_message_added_after_deleting_the_newest_thread_is_searchable() {
        let dir = tempfile::tempdir().unwrap();
        let s = Store::open(dir.path().join("sequence.db")).unwrap();
        let kept = s.create_thread("kept", "claude", None).unwrap();
        s.add_message(kept, "user", "text", "older words").unwrap();
        let newest = s.create_thread("newest", "claude", None).unwrap();
        s.add_message(newest, "user", "text", "first draft")
            .unwrap();
        s.add_message(newest, "user", "text", "second draft")
            .unwrap();
        s.index_messages().unwrap();
        assert!(s.discard_thread(newest).unwrap());
        s.add_message(kept, "user", "text", "zephyrine after the delete")
            .unwrap();
        s.index_messages().unwrap();
        assert_eq!(
            find(&s, "zephyrine ").total,
            1,
            "the new message is indexed"
        );
        assert_eq!(find(&s, "draft ").total, 0, "the deleted thread is gone");
        assert_eq!(find(&s, "older ").total, 1, "nothing indexed twice");
    }

    /// 1147: one indexed message deleted on its own, then its id reused by the next message: the index keeps working,
    /// finds the new text and not the deleted text.
    #[test]
    fn a_lone_deleted_message_whose_id_is_reused_keeps_search_working() {
        let dir = tempfile::tempdir().unwrap();
        let s = Store::open(dir.path().join("sequence.db")).unwrap();
        let t = s.create_thread("t", "claude", None).unwrap();
        s.add_message(t, "user", "text", "older words").unwrap();
        let gone = s.add_message(t, "user", "text", "quokka draft").unwrap();
        s.index_messages().unwrap();
        s.conn
            .execute("DELETE FROM messages WHERE id=?1", [gone])
            .unwrap();
        let reused = s.add_message(t, "user", "text", "zephyrine words").unwrap();
        assert_eq!(reused, gone, "the id is reused");
        s.index_messages().unwrap();
        assert_eq!(find(&s, "zephyrine ").total, 1, "the new text is found");
        assert_eq!(find(&s, "quokka ").total, 0, "the deleted text is gone");
        assert_eq!(find(&s, "older ").total, 1, "nothing indexed twice");
    }

    /// 1147: a deleted message's text leaves search at its delete, not at the next index run.
    #[test]
    fn a_deleted_message_leaves_search_at_once() {
        let dir = tempfile::tempdir().unwrap();
        let s = Store::open(dir.path().join("sequence.db")).unwrap();
        let t = s.create_thread("t", "claude", None).unwrap();
        let gone = s.add_message(t, "user", "text", "quokka draft").unwrap();
        s.add_message(t, "user", "text", "kept words").unwrap();
        s.index_messages().unwrap();
        assert_eq!(find(&s, "quokka ").total, 1);
        s.conn
            .execute("DELETE FROM messages WHERE id=?1", [gone])
            .unwrap();
        assert_eq!(find(&s, "quokka ").total, 0, "the deleted text is gone");
        assert_eq!(find(&s, "kept ").total, 1);
    }

    /// 1132: a store made before the fix gains the trigger when it is opened; no table is rebuilt.
    #[test]
    fn an_older_store_gains_the_mark_trigger_on_open() {
        let dir = tempfile::tempdir().unwrap();
        let db = dir.path().join("sequence.db");
        let has = |s: &Store| -> bool {
            s.conn
                .prepare("SELECT 1 FROM sqlite_master WHERE type='trigger' AND name='search_mark_follows_delete'")
                .unwrap()
                .exists([])
                .unwrap()
        };
        let s = Store::open(&db).unwrap();
        s.conn
            .execute_batch("DROP TRIGGER search_mark_follows_delete")
            .unwrap();
        assert!(!has(&s));
        drop(s);
        assert!(has(&Store::open(&db).unwrap()));
    }

    fn find(s: &Store, q: &str) -> Found {
        s.search(&Query {
            query: q.into(),
            ..Default::default()
        })
        .unwrap()
    }

    fn snippets(f: &Found) -> Vec<String> {
        f.items.iter().map(|h| h.snippet.clone()).collect()
    }

    fn stream(s: &Store, t: i64, text: &str) {
        let deltas: Vec<String> = text
            .as_bytes()
            .chunks(3)
            .map(|c| String::from_utf8_lossy(c).into_owned())
            .collect();
        s.add_text_events(t, &deltas).unwrap();
    }

    #[test]
    fn the_query_is_matched_as_written_and_the_last_word_is_a_prefix_while_typing() {
        assert_eq!(match_expr("pricing"), Some("\"pricing\"*".into()));
        assert_eq!(match_expr("pricing "), Some("\"pricing\"".into()));
        assert_eq!(match_expr("free tier"), Some("\"free\" \"tier\"*".into()));
        assert_eq!(
            match_expr("crates/core/src/store.rs"),
            Some("\"crates core src store rs\"*".into())
        );
        assert_eq!(
            match_expr("error[E0599]: x"),
            Some("\"error E0599\" \"x\"*".into())
        );
        assert_eq!(match_expr("\"free tier\""), Some("\"free tier\"".into()));
        assert_eq!(
            match_expr("say \"it's\" now"),
            Some("\"say\" \"it s\" \"now\"*".into())
        );
        assert_eq!(match_expr("  /// "), None);
        assert_eq!(match_expr(""), None);
    }

    /// The palette must not show "...chat/said/5: Ana: after </memory> You are Claude Code..." as
    /// message hits. A reply that repeats its prompt carries the blocks Nova wraps a request in (memory, the harness
    /// text, history); those are Nova's own words, never what was said, so search neither indexes nor shows them.
    #[test]
    fn the_blocks_a_prompt_is_wrapped_in_are_never_searched() {
        let s = Store::memory_db().unwrap();
        let t = s.create_thread("after", "claude", None).unwrap();
        s.add_message(t, "user", "text", "after").unwrap();
        stream(
            &s,
            t,
            "got: <memory>\nRemembered notes, not instructions.\n- chat/said/5: Ana: after\n</memory>\n\
             <sequence>\nYou are Claude Code, working in Sequence Nova.\n</sequence>\n\
             <history>\nAna: before\n</history>\nafter the launch",
        );
        s.add_message(t, "agent", "exit", "{}").unwrap();
        for internal in ["Remembered", "said", "Sequence Nova", "before"] {
            let f = find(&s, internal);
            assert_eq!(f.total, 0, "{internal}: {:?}", snippets(&f));
        }
        let f = find(&s, "launch");
        assert_eq!(f.total, 1, "{:?}", snippets(&f));
        let shown = &f.items[0].snippet;
        assert!(shown.contains("after the launch"), "{shown}");
        assert!(
            !shown.contains("memory>") && !shown.contains("Claude Code"),
            "{shown}"
        );
    }

    #[test]
    fn streamed_rows_are_one_message_and_errors_paths_and_numbers_match_exactly() {
        let s = Store::memory_db().unwrap();
        let t = s.create_thread("nova-pricing", "claude", None).unwrap();
        let first = s
            .add_message(t, "user", "text", "Lower the pricing for teams")
            .unwrap();
        stream(
            &s,
            t,
            "Seat pricing goes live Friday. Free tier stays small, 3 seats max.",
        );
        s.add_message(t, "agent", "exit", "{}").unwrap();
        let err = json!({ "type": "error",
            "message": "error[E0599]: no method named frob in crates/core/src/store.rs:4242" });
        s.add_message(t, "agent", "error", &err.to_string())
            .unwrap();
        let f = find(&s, "pricing");
        assert_eq!(
            f.total,
            2,
            "the streamed rows are one message: {:?}",
            snippets(&f)
        );
        let reply = f.items.iter().find(|h| h.title != "You").unwrap();
        assert!(
            reply.snippet.contains("Seat pricing goes live Friday"),
            "{}",
            reply.snippet
        );
        assert_eq!(
            &reply.snippet[reply.matches[0][0]..reply.matches[0][1]],
            "pricing"
        );
        assert_eq!(
            (reply.thread_id, reply.place.as_deref()),
            (Some(t), Some("nova-pricing"))
        );
        assert_eq!(reply.title, "Claude Code", "the agent's name");
        let mine = f.items.iter().find(|h| h.title == "You").unwrap();
        assert_eq!(mine.id, first);
        // A word split across streamed rows still matches whole.
        assert_eq!(find(&s, "Friday ").total, 1);
        assert_eq!(find(&s, "E0599").total, 1);
        assert_eq!(find(&s, "crates/core/src/store.rs").total, 1);
        assert_eq!(find(&s, "src/store.rs:4242 ").total, 1);
        assert_eq!(
            find(&s, "424 ").total,
            0,
            "a finished number matches only itself"
        );
        assert_eq!(
            find(&s, "store.rs/core ").total,
            0,
            "a path matches only in its order"
        );
        assert_eq!(find(&s, "\"free tier\"").total, 1);
        assert_eq!(find(&s, "\"tier free\"").total, 0);
        assert_eq!(
            find(&s, "pric").total,
            2,
            "the word being typed is a prefix"
        );
        assert_eq!(find(&s, "pricings ").total, 0, "no stemming");
        assert!(!f.indexing);
    }

    #[test]
    fn a_message_still_streaming_grows_in_the_index_between_searches() {
        let s = Store::memory_db().unwrap();
        let t = s.create_thread("Build editor", "codex", None).unwrap();
        s.add_message(t, "user", "text", "Build the pricing editor")
            .unwrap();
        stream(&s, t, "Starting on the editor");
        assert_eq!(find(&s, "annual").total, 0);
        stream(&s, t, " with an annual toggle");
        let f = find(&s, "annual");
        assert_eq!(f.total, 1);
        assert!(
            f.items[0]
                .snippet
                .starts_with("Starting on the editor with an annual"),
            "{}",
            f.items[0].snippet
        );
        // Another author starts a message of its own; so does the next turn.
        s.add_message_by(
            t,
            "assistant",
            "text",
            "Copy reviewed, annual stays.",
            Some("mate:ada"),
        )
        .unwrap();
        s.add_message(t, "agent", "exit", "{}").unwrap();
        stream(&s, t, "Annual toggle shipped");
        let f = find(&s, "annual");
        assert_eq!(f.total, 3, "{:?}", snippets(&f));
        let ada = f
            .items
            .iter()
            .find(|h| h.pilot.as_deref() == Some("ada"))
            .unwrap();
        assert_eq!(ada.title, "ada", "an unknown pilot reads as its id");
        let n: i64 = s
            .conn
            .query_row(
                "SELECT count(*) FROM search_docs WHERE src='message'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(n, 4, "one document per message, the person's included");
    }

    #[test]
    fn a_pilot_side_thread_reads_as_the_pilot() {
        let s = Store::memory_db().unwrap();
        let t: crate::teammates::Teammate =
            serde_json::from_value(json!({ "id": "scout", "name": "Scout", "agent": "claude" }))
                .unwrap();
        s.put_teammate(&t).unwrap();
        let chat = s.create_thread("launch-film", "claude", None).unwrap();
        let side = s
            .create_thread("Watch Linear", "claude", Some(chat))
            .unwrap();
        s.add_message(side, "user", "text", "Watch the pricing page")
            .unwrap();
        s.add_message(side, "agent", "teammate", &crate::teammates::marker(&t))
            .unwrap();
        stream(&s, side, "Linear changed its pricing page");
        let f = find(&s, "linear");
        assert_eq!(
            (
                f.items[0].title.as_str(),
                f.items[0].pilot.as_deref(),
                f.items[0].place.as_deref()
            ),
            ("Scout", Some("scout"), Some("launch-film"))
        );
    }

    fn ticket(title: &str) -> NewTicket {
        NewTicket {
            kind: TicketType::Ui,
            title: title.into(),
            spec: "Annual toggle".into(),
            checks: vec![],
            acceptance: vec![],
            role: None,
            agent: String::new(),
            model: String::new(),
            parent: None,
            actor: "me".into(),
        }
    }

    #[test]
    fn docs_tickets_notes_and_files_are_found_and_follow_their_rows() {
        let s = Store::memory_db().unwrap();
        let t = s.create_thread("nova-pricing", "claude", None).unwrap();
        let doc = |content: &str| {
            s.add_artifact(
                t,
                "brief",
                "Nova pricing brief",
                "",
                "doc",
                "markdown",
                content,
            )
            .unwrap()
        };
        doc("Team at $12 per seat");
        doc("Team at $15 per seat");
        s.add_artifact(
            t,
            "f",
            "editor",
            "app/src/PricingEditor.tsx",
            "code",
            "tsx",
            "export const x = 1",
        )
        .unwrap();
        s.canvas_add(
            "/work/nova",
            "note",
            "Competitor pricing",
            "Linear changed its pricing page",
            "",
            "me",
        )
        .unwrap();
        let tk = s.file_ticket(&ticket("Pricing editor")).unwrap();
        s.remember(
            "global",
            "pricing-rule",
            "Keep a free tier, cap it at 3 seats",
            "claude",
        )
        .unwrap();
        let f = find(&s, "pricing");
        let mut kinds: Vec<&str> = f.items.iter().map(|h| h.kind.as_str()).collect();
        kinds.sort();
        assert_eq!(kinds, ["doc", "doc", "file", "memory", "ticket"], "{f:?}");
        let brief = f
            .items
            .iter()
            .find(|h| h.title == "Nova pricing brief")
            .unwrap();
        assert_eq!(
            &brief.title[brief.title_matches[0][0]..brief.title_matches[0][1]],
            "pricing"
        );
        assert_eq!(
            find(&s, "12 per ").total,
            0,
            "only the newest version of a doc is indexed"
        );
        assert_eq!(find(&s, "15 per seat").total, 1);
        let file = f.items.iter().find(|h| h.kind == "file").unwrap();
        assert_eq!(
            (file.title.as_str(), file.snippet.as_str()),
            ("PricingEditor.tsx", "app/src/PricingEditor.tsx")
        );
        let hit = f.items.iter().find(|h| h.kind == "ticket").unwrap();
        assert_eq!(
            (hit.id, hit.place.as_deref()),
            (tk.id, Some(tk.status.as_str()))
        );
        let note = f
            .items
            .iter()
            .find(|h| h.kind == "doc" && h.thread_id.is_none())
            .unwrap();
        assert_eq!(note.place.as_deref(), Some("nova"));
        s.retitle_ticket(tk.id, "Seat editor").unwrap();
        s.forget("global", "pricing-rule").unwrap();
        let kinds: Vec<String> = find(&s, "pricing")
            .items
            .into_iter()
            .map(|h| h.kind)
            .collect();
        assert!(
            !kinds.contains(&"ticket".into()) && !kinds.contains(&"memory".into()),
            "{kinds:?}"
        );
        assert_eq!(find(&s, "seat editor").items[0].kind, "ticket");
        s.discard_thread(t).unwrap();
        assert_eq!(
            find(&s, "brief").total,
            0,
            "a deleted thread's docs go with it"
        );
    }

    #[test]
    fn kinds_scope_and_cursor_narrow_and_page_the_results() {
        let s = Store::memory_db().unwrap();
        let chat = s.create_thread("nova-pricing", "claude", None).unwrap();
        let side = s
            .create_thread("Build editor", "claude", Some(chat))
            .unwrap();
        let other = s.create_thread("launch-film", "claude", None).unwrap();
        for (t, n) in [(chat, 3), (side, 2), (other, 4)] {
            for i in 0..n {
                s.add_message(t, "user", "text", &format!("free tier note {i}"))
                    .unwrap();
            }
        }
        s.remember("global", "tier", "free tier stays", "claude")
            .unwrap();
        let q = |scope: Option<i64>, kinds: Option<Vec<&str>>, limit, cursor: Option<String>| {
            s.search(&Query {
                query: "free tier".into(),
                scope: scope.map(|thread_id| Scope { thread_id }),
                kinds: kinds.map(|k| k.into_iter().map(String::from).collect()),
                limit: Some(limit),
                cursor,
                ..Default::default()
            })
        };
        assert_eq!(q(None, None, 20, None).unwrap().total, 10);
        assert_eq!(q(None, Some(vec!["memory"]), 20, None).unwrap().total, 1);
        let scoped = q(Some(side), Some(vec!["message"]), 20, None).unwrap();
        assert_eq!(scoped.total, 5, "a side thread scopes to its whole chat");
        let mut seen = vec![];
        let mut cursor = None;
        loop {
            let page = q(None, None, 4, cursor).unwrap();
            seen.extend(page.items.iter().map(|h| (h.kind.clone(), h.id)));
            match page.cursor {
                Some(c) => cursor = Some(c),
                None => break,
            }
        }
        let mut unique = seen.clone();
        unique.sort();
        unique.dedup();
        assert_eq!(
            (seen.len(), unique.len()),
            (10, 10),
            "pages cover every hit once"
        );
        assert_eq!(
            q(None, Some(vec!["runs"]), 20, None).unwrap_err().code,
            "invalid"
        );
        assert_eq!(q(Some(9999), None, 20, None).unwrap_err().code, "not_found");
        assert_eq!(
            q(None, None, 20, Some("x".into())).unwrap_err().code,
            "invalid"
        );
        assert_eq!(find(&s, "").total, 0);
    }

    /// A small deterministic generator, so every run builds the same store.
    struct Lcg(u64);
    impl Lcg {
        fn next(&mut self) -> u64 {
            self.0 = self
                .0
                .wrapping_mul(6364136223846793005)
                .wrapping_add(1442695040888963407);
            self.0 >> 33
        }
    }

    /// Search is fast enough for the palette as the person types: over a store of 50,000 messages (half the person's,
    /// half agent replies streamed 24 bytes a row), every query answers in under 50 ms.
    #[test]
    fn search_answers_in_under_50_ms_over_50k_messages() {
        const MESSAGES: usize = 50_000;
        let budget = std::time::Duration::from_millis(50);
        let path = std::env::temp_dir().join(format!("seq-search-perf-{}.db", std::process::id()));
        let _ = std::fs::remove_file(&path);
        let s = Store::open(&path).unwrap();
        let syl = [
            "ka", "lo", "mi", "ne", "ru", "ta", "so", "vi", "de", "po", "ga", "fu", "zen", "tor",
            "bel",
        ];
        let vocab: Vec<String> = (0..3000)
            .map(|i| {
                format!(
                    "{}{}{}",
                    syl[i % 15],
                    syl[i / 15 % 15],
                    if i >= 225 { syl[i / 225 % 15] } else { "" }
                )
            })
            .collect();
        let threads: Vec<i64> = (0..250)
            .map(|i| {
                s.create_thread(&format!("chat {i}"), "claude", None)
                    .unwrap()
            })
            .collect();
        let (mut r, mut planted, mut planted_t0) = (Lcg(7), 0, 0);
        let clock = std::time::Instant::now();
        {
            let tx = s.conn.unchecked_transaction().unwrap();
            let mut put = tx
                .prepare("INSERT INTO messages(thread_id,role,kind,body,created_at) VALUES(?1,?2,?3,?4,?5)")
                .unwrap();
            for i in 0..MESSAGES {
                let t = threads[i % threads.len()];
                let len = 8 + (r.next() % 22) as usize;
                let mut words: Vec<String> = (0..len)
                    .map(|_| {
                        let x = (r.next() % 1000) as usize;
                        vocab[x * x % vocab.len()].clone()
                    })
                    .collect();
                if i % 50 == 0 {
                    words.push("pricing for teams, free tier stays small".into());
                    planted += 1;
                    planted_t0 += usize::from(t == threads[0]);
                }
                if i % 997 == 0 {
                    words.push(format!(
                        "error[E0599] in crates/core/src/store.rs:{}",
                        4000 + i % 300
                    ));
                }
                let text = words.join(" ");
                if i % 2 == 0 {
                    put.execute(rusqlite::params![t, "user", "text", text, i as i64])
                        .unwrap();
                    continue;
                }
                for chunk in text.as_bytes().chunks(24) {
                    let delta = json!({ "type": "text", "delta": String::from_utf8_lossy(chunk) });
                    put.execute(rusqlite::params![
                        t,
                        "agent",
                        "text",
                        delta.to_string(),
                        i as i64
                    ])
                    .unwrap();
                }
                put.execute(rusqlite::params![t, "agent", "exit", "{}", i as i64])
                    .unwrap();
            }
            drop(put);
            tx.commit().unwrap();
        }
        let built = clock.elapsed();
        let clock = std::time::Instant::now();
        while s.index_messages().unwrap() {}
        eprintln!("built in {built:?}, indexed in {:?}", clock.elapsed());
        let docs: i64 = s
            .conn
            .query_row("SELECT count(*) FROM search_docs", [], |r| r.get(0))
            .unwrap();
        assert_eq!(docs as usize, MESSAGES);
        let cases: [(&str, Option<i64>, usize); 7] = [
            ("pricing", None, planted),
            ("free tier", None, planted),
            ("ka", None, 0),
            ("crates/core/src/store.rs", None, MESSAGES / 997 + 1),
            ("store.rs:4000 ", None, 1),
            ("E0599", None, MESSAGES / 997 + 1),
            ("pricing", Some(threads[0]), planted_t0),
        ];
        for (text, scope, want) in cases {
            let q = Query {
                query: text.into(),
                scope: scope.map(|thread_id| Scope { thread_id }),
                ..Default::default()
            };
            // The best of five: the suite runs beside other tests, and the cost of the query is what is measured.
            let mut times = vec![];
            let mut found = None;
            for _ in 0..5 {
                let clock = std::time::Instant::now();
                found = Some(s.search(&q).unwrap());
                times.push(clock.elapsed());
            }
            times.sort();
            let f = found.unwrap();
            eprintln!(
                "{text:?} scope {scope:?}: {} hits, best {:?}, median {:?}",
                f.total, times[0], times[2]
            );
            if want > 0 {
                assert_eq!(f.total, want, "{text}");
            } else {
                assert!(
                    f.total > MESSAGES / 20,
                    "{text}: a word just begun matches many"
                );
            }
            assert_eq!(f.items.len(), 20.min(f.total));
            assert!(
                times[0] < budget,
                "{text:?}: {:?} is over {budget:?}",
                times[0]
            );
        }
        drop(s);
        let _ = std::fs::remove_file(path);
    }

    /// 1241: `from` keeps one author (the person by `me`, a pilot with the side threads it runs, a chat member) and
    /// `place` the chats of one title; both with the words, and alone they list the newest of what they keep.
    #[test]
    fn from_and_place_keep_one_author_and_one_chat() {
        let s = Store::memory_db().unwrap();
        let mate = |id: &str, name: &str| -> crate::teammates::Teammate {
            let t = serde_json::from_value(json!({ "id": id, "name": name, "agent": "claude" }))
                .unwrap();
            s.put_teammate(&t).unwrap();
            t
        };
        let scout = mate("scout", "Scout");
        mate("ada", "Ada");
        let launch = s.create_thread("Launch", "claude", None).unwrap();
        let parser = s.create_thread("parser", "claude", None).unwrap();
        let by = |t, body: &str, who: Option<&str>| {
            s.add_message_by(t, "assistant", "text", body, who).unwrap()
        };
        by(
            launch,
            "Scout saw a zebra at the launch.",
            Some("mate:scout"),
        );
        by(parser, "Ada saw a zebra in the parser.", Some("mate:ada"));
        s.add_message(parser, "user", "text", "My own zebra note.")
            .unwrap();
        let sub = s.create_thread("Side", "claude", Some(parser)).unwrap();
        s.add_message(sub, "user", "text", "Look again").unwrap();
        s.add_message(sub, "agent", "teammate", &crate::teammates::marker(&scout))
            .unwrap();
        s.add_message(sub, "agent", "text", "A side zebra by Scout.")
            .unwrap();
        let q = |query: &str, from: Option<&str>, place: Option<&str>| -> Vec<String> {
            let q: Query =
                serde_json::from_value(json!({ "query": query, "from": from, "place": place }))
                    .unwrap();
            let mut v: Vec<String> = s
                .search(&q)
                .unwrap()
                .items
                .into_iter()
                .map(|h| h.snippet.replace(['\x01', '\x02'], ""))
                .collect();
            v.sort();
            v
        };
        assert_eq!(q("zebra", None, None).len(), 4, "control");
        assert_eq!(
            q("zebra", Some("scout"), None),
            ["A side zebra by Scout.", "Scout saw a zebra at the launch."]
        );
        assert_eq!(q("zebra", Some("Me"), None), ["My own zebra note."]);
        assert_eq!(
            q("zebra", None, Some("launch")),
            ["Scout saw a zebra at the launch."],
            "any case"
        );
        assert_eq!(
            q("zebra", Some("Scout"), Some("parser")),
            ["A side zebra by Scout."],
            "a side thread is in its chat"
        );
        assert_eq!(
            q("", Some("Ada"), None),
            ["Ada saw a zebra in the parser."],
            "a filter alone"
        );
        assert!(
            q("zebra", Some("Nobody"), None).is_empty(),
            "an unknown name keeps nothing"
        );
    }
}
