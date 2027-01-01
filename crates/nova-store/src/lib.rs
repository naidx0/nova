//! The one file that holds a person's work. One writer. Every write is one transaction and gives what it touched the
//! next `rev`; everything a window needs to catch up is a plain read by `rev`.

mod batches;
mod decisions;
mod drafts;
mod find;
mod hops;
mod kinds;
mod library;
pub mod logs;
mod moments;
mod pieces;
mod plans;
mod rooms;
mod sources;
mod tools;
mod write;

pub use find::{Finder, Hit};
pub use hops::step_of;
pub use library::place;
pub use tools::{Chain, Wait};
pub use write::{Coming, Turn, Write};

use nova_model::{
    Act, Body, Do, Half, HostId, Item, ItemId, Ms, No, NoCode, Outcome, Rev, Row, Since, StartId, Tail, ThingId,
};
use pieces::{Piece, Pieces};
use rusqlite::{Connection, ErrorCode, OptionalExtension, params};
use serde::{Serialize, de::DeserializeOwned};
use std::{
    collections::{BTreeMap, BTreeSet, HashMap, HashSet},
    fmt, io,
    path::{Path, PathBuf},
    sync::atomic::{AtomicI64, Ordering::Relaxed},
    time::{Duration, SystemTime},
};
use uuid::Uuid;
use write::missing;

/// Kept by message id until the message is cleared.
pub const PLAN_CORRECTION: &str = "plan-correction";
/// What is kept by the id of an item. It goes with the item, and never with a thing that has the same id.
const OF_ITEMS: [&str; 7] =
    [drafts::KEEP_DRAFT, PLAN_CORRECTION, "again", "continued", "sent-again", "refused-by-plan", "moved"];

/// Raised when an older Nova could not read the file any more.
const VERSION: i64 = 1;
/// A power cut can take the last writes that were not forced to disk, and their revs with them. Every start skips far
/// ahead, so a rev that a window saw is never given to something else.
const SKIP: Rev = 1 << 20;
const PLACES: i64 = 1 << 32;
/// A change to a row has its `rev` there, so `host` need not have it too: each page more is one more for the disk. An older
/// version knows only `host`. So that stays less than `SKIP` behind.
const LAGS: Rev = 1 << 10;
/// So long a write waits for another one. Nobody but this engine writes, so there is none.
const WAITS: Duration = Duration::from_secs(5);
/// In `clearing`, of a place that is being written: how far it is cleared away. An older version begins with it at once.
const COMES: i64 = -1;
/// How big the log may stay, in bytes.
const LOG: i64 = 4 << 20;
/// SQLite's own number: with so many pages in the log, whoever writes moves them into the file.
const USUAL: i32 = 1_000;
/// A text of so many letters fills about a page of the index of the search, and so do shorter ones together. With less at once as
/// many pages are written again and again, and while more go in everybody else waits longer.
pub const PAGE: usize = 4_000;
/// A shorter text counts as one of so many letters, because it is read by itself.
const SHORT: usize = 250;
const FULL: &str = "The disk is full, so Nova could not save. Make some room and try again.";

#[derive(Debug)]
pub enum Error {
    /// Refused, with the reason for the person. Nothing was changed.
    No(No),
    Newer,
    Sql(rusqlite::Error),
    Io(io::Error),
}

pub type Result<T> = std::result::Result<T, Error>;

impl Error {
    /// For the log of the engine, without a word of the person's. Nothing for a refusal: whoever asked hears that.
    pub fn fault(&self) -> Option<String> {
        match self {
            Self::No(_) | Self::Newer => None,
            Self::Sql(e @ rusqlite::Error::SqliteFailure(..)) => Some(e.to_string()),
            Self::Sql(_) => Some("a row could not be read".into()),
            Self::Io(e) => Some(e.to_string()),
        }
    }
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::No(no) => f.write_str(&no.words),
            Self::Newer => {
                f.write_str("This work was saved by a newer Nova. Update Nova to open it. Nothing was changed.")
            }
            Self::Sql(e) if e.sqlite_error_code() == Some(ErrorCode::DiskFull) => f.write_str(FULL),
            Self::Sql(e) if is_unknown(e) => {
                f.write_str("This was saved by another version of Nova, and this one cannot read it. Update Nova.")
            }
            Self::Sql(e) if is_damage(e) => f.write_str(
                "A part of Nova's file on this disk is damaged, and this was in it. Your other sessions are fine.",
            ),
            Self::Sql(e) => write!(f, "Nova could not save or read its file: {e}"),
            Self::Io(e) if e.kind() == io::ErrorKind::StorageFull => f.write_str(FULL),
            Self::Io(e) => write!(f, "Nova could not reach its file: {e}"),
        }
    }
}
impl std::error::Error for Error {}
impl From<rusqlite::Error> for Error {
    fn from(e: rusqlite::Error) -> Self {
        Self::Sql(e)
    }
}
impl From<io::Error> for Error {
    fn from(e: io::Error) -> Self {
        Self::Io(e)
    }
}
impl From<No> for Error {
    fn from(no: No) -> Self {
        Self::No(no)
    }
}

/// How sure a write must be before it counts.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Keep {
    /// On the disk itself: a power cut cannot undo it. For what must never happen twice.
    Disk,
    /// Safe when Nova dies; a power cut can take the last moment.
    Soon,
}

/// What a write changed, for the windows.
#[derive(Debug, Default)]
pub struct News {
    pub rev: Rev,
    pub rows: Vec<Row>,
    pub items: Vec<Item>,
    /// The kinds of which something was kept, or is kept no more. No window hears of these.
    pub kept: Vec<String>,
    /// Sessions that went to another project, in the order in which that was written.
    pub moved: Vec<(ThingId, nova_model::WorkspaceId)>,
}

/// Words that stream: whole in memory, `saved` bytes of them in their row, the rest in `pieces`.
struct Growing {
    item: Item,
    saved: usize,
}

impl Growing {
    /// It has words that its row has not.
    fn is_ahead(&self) -> bool {
        streams(&self.item.body).is_some_and(|text| text.len() > self.saved)
    }
}

/// Which rows changed since this start, by when they last did. Every window that comes back and the Inbox ask for these.
#[derive(Default)]
struct Lately {
    rows: BTreeSet<(Rev, Uuid)>,
    when: HashMap<Uuid, Rev>,
}

impl Lately {
    fn put(&mut self, id: Uuid, rev: Rev) {
        if let Some(was) = self.when.insert(id, rev) {
            self.rows.remove(&(was, id));
        }
        self.rows.insert((rev, id));
    }

    fn since(&self, rev: Rev) -> impl Iterator<Item = Uuid> {
        self.rows.range((rev + 1, Uuid::nil())..).map(|it| it.1)
    }
}

/// What SQLite holds for every file that this program has open. In bytes.
pub fn sqlite_holds() -> usize {
    // SAFETY: it only gives a number.
    usize::try_from(unsafe { rusqlite::ffi::sqlite3_memory_used() }).unwrap_or(0)
}

pub struct Store {
    db: Connection,
    file: PathBuf,
    host: HostId,
    start: StartId,
    rev: Rev,
    /// What stands in `host`, see `LAGS`.
    noted: Rev,
    /// What it was when the start before this one ended, and the rows that changed after it.
    began: Rev,
    lately: Lately,
    /// Somebody read in the log when it was to be emptied, see `clear`.
    read: bool,
    keep: Keep,
    growing: HashMap<ItemId, Growing>,
    pieces: Pieces,
    /// About so many letters wait for the index. 0: none.
    left: usize,
    aside: Option<PathBuf>,
}

impl Store {
    /// Opens the file, or makes it. One that is damaged is put aside under another name and a new one is made.
    pub fn open(file: &Path) -> Result<Self> {
        match Self::try_open(file) {
            Err(Error::Sql(e)) if is_damage(&e) => {
                let aside = put_aside(file)?;
                Ok(Self { aside: Some(aside), ..Self::try_open(file)? })
            }
            other => other,
        }
    }

    /// Whether this program can read what lies there, tried on a copy in `room`: an engine of another version may be at work
    /// in it, and nothing of it is changed.
    pub fn could_open(file: &Path, room: &Path) -> Result<()> {
        if !file.exists() {
            return Ok(());
        }
        let copy = room.join("nova.db");
        let db = Connection::open(file)?;
        db.busy_timeout(Duration::from_secs(5))?;
        // Nobody writes until both are copied, so they belong together. The log last: what goes over from it meanwhile is in both.
        db.execute_batch("BEGIN IMMEDIATE")?;
        for end in ["", "-wal", "-words"] {
            let with = |file: &Path| PathBuf::from(format!("{}{end}", file.display()));
            match std::fs::copy(with(file), with(&copy)) {
                Err(e) if e.kind() == io::ErrorKind::NotFound => {}
                done => _ = done?,
            }
        }
        db.execute_batch("ROLLBACK")?;
        Self::try_open(&copy).map(|_| ())
    }

    fn try_open(file: &Path) -> Result<Self> {
        let mut db = Connection::open(file)?;
        db.busy_timeout(WAITS)?;
        let version: i64 = db.pragma_query_value(None, "user_version", |r| r.get(0))?;
        if version > VERSION {
            return Err(Error::Newer);
        }
        let mode: String = db.pragma_update_and_check(None, "journal_mode", "wal", |r| r.get(0))?;
        if mode != "wal" {
            return Err(io::Error::other("it has to be on a disk of this computer, not on a network drive.").into());
        }
        // A big write makes the log big. It must not stay so.
        db.pragma_update(None, "journal_size_limit", LOG)?;
        db.pragma_update(None, "synchronous", "full")?;
        // What is deleted is overwritten, not only given free.
        db.pragma_update(None, "secure_delete", true)?;
        db.set_prepared_statement_cache_capacity(64);
        let tx = db.transaction()?;
        let upgrade =
            version != 0 && !tx.prepare("SELECT 1 FROM sqlite_schema WHERE name = 'message_revs'")?.exists([])?;
        let no_ends = version != 0 && !tx.prepare("SELECT 1 FROM sqlite_schema WHERE name = 'ends'")?.exists([])?;
        let names = "SELECT count(*) < 2 FROM sqlite_schema WHERE name IN ('sessions', 'talks_named')";
        let no_names: bool = tx.query_row(names, [], |r| r.get(0))?;
        let no_moments =
            version != 0 && !tx.prepare("SELECT 1 FROM sqlite_schema WHERE name = 'moments'")?.exists([])?;
        tx.execute_batch(include_str!("schema.sql"))?;
        // Whoever wrote there is no more.
        tx.execute("UPDATE clearing SET until = 0 WHERE until = ?", [COMES])?;
        if no_moments {
            moments::begins(&tx)?;
        }
        if no_names {
            tx.execute("INSERT OR IGNORE INTO sessions SELECT resume, thing FROM talks WHERE resume IS NOT NULL", [])?;
            // A new file misses none.
            tx.execute(
                "INSERT INTO named SELECT CASE WHEN ? THEN 0 ELSE unixepoch() * 1000 END WHERE NOT EXISTS (SELECT 1 FROM named)",
                [version == 0],
            )?;
        }
        if no_ends {
            tx.execute("INSERT INTO ends_left VALUES (1)", [])?;
        }
        if upgrade {
            tx.execute("INSERT OR REPLACE INTO legacy_messages SELECT 1, rev FROM host", [])?;
        }
        // Earlier versions set the boundary but inferred rewrites only while reading. Advance
        // its id from 1 to 2 in the same transaction as the backfill, keeping the original cutoff.
        if let Some(last) = tx
            .query_row("UPDATE legacy_messages SET id = 2 WHERE id = 1 RETURNING last", [], |r| r.get::<_, i64>(0))
            .optional()?
        {
            // Stay could change any number of waiting picks together. A later place with an older rev
            // proves a rewrite. Record it before startup can change that evidence.
            let mut open = tx.prepare("SELECT key FROM items INDEXED BY items_open WHERE open = 1 ORDER BY key")?;
            let mut mark = tx.prepare(
                "INSERT INTO message_revs (item, first_rev)
                 SELECT key, NULL FROM (
                     SELECT key, rev, CASE WHEN open = 1 AND item IS NULL AND rev <= ?3 THEN json END AS body,
                            min(coalesce(first_rev, rev)) OVER (ORDER BY key DESC ROWS UNBOUNDED PRECEDING) AS earliest
                     FROM items NOT INDEXED LEFT JOIN message_revs ON item = key
                     WHERE key BETWEEN ?1 AND ?2
                 )
                 WHERE rev > earliest AND CASE WHEN json_valid(body) THEN
                     json_extract(body, '$.run') IS NULL AND json_extract(body, '$.body.said.sent') = 'waiting'
                 END",
            )?;
            let mut end = i64::MIN;
            for first in open.query_map([], |r| r.get::<_, i64>(0))? {
                let first = first?;
                if first > end {
                    end = first | (PLACES - 1);
                    mark.execute([first, end, last])?;
                }
            }
        }
        if version == 0 {
            tx.execute("INSERT INTO host VALUES (?, 0)", [HostId::new().0])?;
            tx.pragma_update(None, "user_version", VERSION)?;
        }
        // By itself the index would put a tenth of its words together anew in the middle of a delete. `clear` does it in steps.
        tx.execute("INSERT INTO words (words, rank) VALUES ('deletemerge', 0)", [])?;
        let start = StartId::new();
        tx.execute("UPDATE host SET rev = max(rev, (SELECT coalesce(max(rev), 0) FROM rows))", [])?;
        tx.execute("UPDATE starts SET last = (SELECT rev FROM host) WHERE last IS NULL", [])?;
        tx.execute("INSERT INTO starts VALUES (?, NULL)", [start.0])?;
        tx.execute("UPDATE host SET rev = rev + ?", [SKIP])?;
        let (host, rev) = tx.query_row("SELECT id, rev FROM host", [], |r| Ok((HostId(r.get(0)?), r.get(1)?)))?;
        tx.execute("DELETE FROM acts WHERE at < ?", [now() - 90 * 24 * 3600 * 1000])?;
        kinds::sums_given(&tx, now())?;
        moments::tidies(&tx, now())?;
        // Touches what a start needs, so that damage there shows now and not in the middle of the work.
        tx.query_row("SELECT count(*), (SELECT count(*) FROM items WHERE open = 1) FROM rows", [], |_| Ok(()))?;
        let waits: usize = tx.query_row("SELECT count(*) FROM words_left", [], |r| r.get(0))?;
        tx.commit()?;
        let (pieces, left) = Pieces::open(&PathBuf::from(format!("{}-words", file.display())))?;
        let growing = HashMap::new();
        let mut store = Self {
            db,
            file: file.into(),
            host,
            start,
            rev,
            noted: rev,
            began: rev - SKIP,
            lately: Lately::default(),
            read: false,
            keep: Keep::Disk,
            growing,
            pieces,
            left: waits * SHORT,
            aside: None,
        };
        // Damage to one item must not cost the others. It says so itself when it is opened.
        let _ = store.take_in(left);
        store.growing.clear();
        Ok(store)
    }

    /// Words that were on their way into their rows when the last host ended.
    fn take_in(&mut self, pieces: Vec<Piece>) -> Result<()> {
        // There can be thousands of a few items. Damage to one of those must not cost the others.
        let ids: HashSet<ItemId> = pieces.iter().map(|it| it.0).collect();
        let all = |w: &mut Write| Ok(ids.iter().filter_map(|id| w.item(*id).ok()?).collect::<Vec<_>>());
        for item in self.write(Keep::Soon, all)?.0 {
            if let Some(saved) = streams(&item.body).map(str::len) {
                self.growing.insert(item.id, Growing { item, saved });
            }
        }
        for (id, at, more) in pieces {
            // Those from before the last save are in it already.
            if self.length(id) == Some(at) {
                self.push(id, &more);
            }
        }
        self.save_words()
    }

    pub fn host(&self) -> HostId {
        self.host
    }

    pub fn start(&self) -> StartId {
        self.start
    }

    pub fn rev(&self) -> Rev {
        self.rev
    }

    /// The `rev` to go on from for a window that has all this. 0 when it is not from this file's past.
    pub fn from(&self, since: Option<Since>) -> Result<Rev> {
        let Some(Since { start, rev, .. }) = since else { return Ok(0) };
        let sql = "SELECT 1 FROM starts WHERE id = ? AND ? <= coalesce(last, ?)";
        let there = self.db.prepare_cached(sql)?.exists(params![start.0, rev, self.rev])?;
        Ok(if there { rev } else { 0 })
    }

    /// How far a window got in an answer that broke off. See `Half`.
    pub fn half(&self, since: Option<Since>) -> Option<Half> {
        since.filter(|it| it.start == self.start)?.half
    }

    /// Where a damaged file was put when this one was opened.
    pub fn aside(&self) -> Option<&Path> {
        self.aside.as_deref()
    }

    pub fn file(&self) -> &Path {
        &self.file
    }

    /// What it holds in memory: which kind, how many and how many bytes.
    pub fn holds(&self) -> [(&'static str, usize, usize); 3] {
        let of = |what| {
            let (mut now, mut most) = (0, 0);
            // SAFETY: the connection is open as long as this is, and it only fills in two numbers.
            unsafe { rusqlite::ffi::sqlite3_db_status(self.db.handle(), what, &raw mut now, &raw mut most, 0) };
            usize::try_from(now).unwrap_or(0)
        };
        let ready = of(rusqlite::ffi::SQLITE_DBSTATUS_STMT_USED) + of(rusqlite::ffi::SQLITE_DBSTATUS_SCHEMA_USED);
        let words = self.growing.values().map(|it| size_of::<Growing>() + streams(&it.item.body).map_or(0, str::len));
        [
            ("pages of the file of all work", 1, of(rusqlite::ffi::SQLITE_DBSTATUS_CACHE_USED)),
            ("questions to that file that stay ready", 1, ready),
            ("words that stream now", self.growing.len(), words.sum()),
        ]
    }

    /// What it has read of its file goes out of memory. The system has it still, so the next question reads it from there.
    pub fn rests(&self) {
        // What it cannot let go of now stays until the next time.
        _ = self.db.release_memory();
    }

    /// For searching beside the writer, without holding it up. Words that still stream are not there yet: see `save_words`. Those
    /// that were said a moment ago are not found yet: see `indexes`.
    pub fn finder(&self) -> Result<Finder> {
        Finder::open(&self.file)
    }

    fn keeps(&mut self, keep: Keep) -> Result<()> {
        if self.keep != keep {
            self.db.pragma_update(None, "synchronous", if keep == Keep::Disk { "full" } else { "normal" })?;
            self.keep = keep;
        }
        Ok(())
    }

    /// One transaction: all of `change`, or nothing when it fails.
    pub fn write<T>(&mut self, keep: Keep, change: impl FnOnce(&mut Write) -> Result<T>) -> Result<(T, News)> {
        self.keeps(keep)?;
        let (value, news) = {
            let news = News { rev: self.rev + 1, ..News::default() };
            let mut write = Write { db: self.db.transaction()?, growing: &self.growing, now: now(), news, left: 0 };
            let value = change(&mut write)?;
            let Write { db, mut news, left, .. } = write;
            let some = !news.rows.is_empty() || !news.items.is_empty();
            let notes = some && (news.rows.is_empty() || news.rev - self.noted >= LAGS);
            if !some {
                // Nobody may hear of a `rev` that is not in the file.
                news.rev = self.rev;
            }
            if notes {
                db.prepare_cached("UPDATE host SET rev = ?")?.execute([news.rev])?;
            }
            db.commit()?;
            if notes {
                self.noted = news.rev;
            }
            self.left += left;
            (value, news)
        };
        self.rev = news.rev;
        for item in &news.items {
            match streams(&item.body) {
                Some(text) => {
                    self.growing.insert(item.id, Growing { item: item.clone(), saved: text.len() });
                }
                None => {
                    self.growing.remove(&item.id);
                }
            }
        }
        for row in &news.rows {
            if let Some(id) = row.id() {
                self.lately.put(id, news.rev);
            }
            if let Row::Gone(nova_model::Gone::Thing(thing)) = row {
                self.growing.retain(|_, g| g.item.thing != *thing);
            }
        }
        Ok((value, news))
    }

    /// Does an act once. A repeat gets the first answer and no `T`: there is nothing left to do.
    pub fn act<T>(
        &mut self,
        it: &Do,
        change: impl FnOnce(&mut Write) -> Result<T>,
    ) -> Result<(Outcome, Option<(T, News)>)> {
        let hash = Uuid::new_v5(&it.id.0, json(&it.act).as_bytes());
        let before: Option<(Uuid, String)> = self
            .db
            .prepare_cached("SELECT hash, outcome FROM acts WHERE id = ?")?
            .query_row([it.id.0], |r| Ok((r.get(0)?, r.get(1)?)))
            .optional()?;
        let clash = || Outcome::No(no(NoCode::Clash, "This was already used for something else, so it was not done."));
        if let Some((first, outcome)) = before {
            return Ok((if first == hash { parse(&outcome)? } else { clash() }, None));
        }
        // A first save can lose both its row and its ordinary receipt before the device hears back.
        // Keep one successful id and hash per slot under the thread so delete_thing clears them too.
        const FIRST: &str = "draft_first";
        let mut saves = None;
        if let Act::Draft(draft) = &it.act
            && !draft.again
            && !draft.text.trim().is_empty()
        {
            let mut slots: BTreeMap<Uuid, (Uuid, Uuid)> = self
                .db
                .prepare_cached("SELECT json FROM kept WHERE kind = ? AND id = ?")?
                .query_row(params![FIRST, draft.thing.0], column)
                .optional()?
                .unwrap_or_default();
            if let Some(&(id, first)) = slots.get(&draft.draft.0)
                && id == it.id.0
            {
                return Ok((if first == hash { Outcome::Ok } else { clash() }, None));
            }
            slots.insert(draft.draft.0, (it.id.0, hash));
            saves = Some((draft.thing, slots));
        }
        let note = |w: &Write, outcome: &Outcome| -> Result<()> {
            let mut add = w.db.prepare_cached("INSERT INTO acts VALUES (?, ?, ?, ?)")?;
            add.execute(params![it.id.0, hash, json(outcome), w.now])?;
            Ok(())
        };
        let done = self.write(Keep::Disk, |w| {
            let value = change(w)?;
            if let Some((thing, slots)) = saves
                && w.thing(thing)?.is_some()
            {
                w.keep(FIRST, thing.0, Some(&slots))?;
            }
            note(w, &Outcome::Ok)?;
            Ok(value)
        });
        match done {
            Ok(done) => Ok((Outcome::Ok, Some(done))),
            Err(Error::No(no)) => {
                let outcome = Outcome::No(no);
                self.write(Keep::Disk, |w| note(w, &outcome))?;
                Ok((outcome, None))
            }
            Err(e) => Err(e),
        }
    }

    /// One small step of clearing away what was deleted. True when there is more to do; then it wants to be called again,
    /// also after a restart. Nobody can see what is left of it: this is only about the disk.
    pub fn clear(&mut self) -> Result<bool> {
        self.read = false;
        // The index first: it is there after each part.
        let next = "SELECT key, until FROM clearing WHERE until >= 0 ORDER BY key LIMIT 1";
        let next = self.db.prepare_cached(next)?.query_row([], |r| Ok((r.get(0)?, r.get(1)?))).optional()?;
        let Some((key, until)) = next else { return Ok(false) };
        let step =
            |w: &mut Write| if key > 0 { w.clear_items(key, until).map(|()| false) } else { w.clear_index(until > 0) };
        // On a busy disk it takes seconds to move the log into the file, and others wait for this step: see `moves`.
        self.db.pragma_update(None, "wal_autocheckpoint", 0)?;
        let done = self.write(Keep::Soon, step);
        self.db.pragma_update(None, "wal_autocheckpoint", USUAL)?;
        let (last, _) = done?;
        if last {
            // Words of it that streamed until just now, too.
            self.save_words()?;
            // The log is the last place that has it. It cannot be emptied while someone reads, and nobody waits for that here:
            // all others wait for who runs this.
            self.db.busy_timeout(Duration::ZERO)?;
            let read = self.db.query_row("PRAGMA wal_checkpoint(TRUNCATE)", [], |r| r.get(0));
            self.db.busy_timeout(WAITS)?;
            self.read = read?;
            if !self.read {
                self.db.execute("DELETE FROM clearing WHERE key = 0", [])?;
            }
        }
        Ok(true)
    }

    /// Somebody reads in the log, so the last step of `clear` has to come again, and at once it would find the same.
    pub fn is_read(&self) -> bool {
        self.read
    }

    /// Moves what is in the log into the file, beside whoever writes.
    pub fn moves(&self) -> impl FnOnce() -> Result<()> + Send + use<> {
        let file = self.file.clone();
        move || Ok(Connection::open(file)?.query_row("PRAGMA wal_checkpoint(PASSIVE)", [], |_| Ok(()))?)
    }

    /// Every row that changed after `since`, oldest change first. From 0 what is gone is left out.
    pub fn rows(&self, since: Rev) -> Result<Vec<Row>> {
        let when = |r: &rusqlite::Row| Ok(((r.get::<_, i64>(1)?, r.get::<_, i64>(2)?), column::<Row>(r)?));
        let mut all = vec![];
        if since < self.began {
            let mut rows = self.db.prepare_cached("SELECT json, rev, key FROM rows WHERE rev > ?")?;
            for row in rows.query_map([since], when)? {
                all.push(row?);
            }
        } else {
            let mut row = self.db.prepare_cached("SELECT json, rev, key FROM rows WHERE id = ?")?;
            for id in self.lately.since(since) {
                all.extend(row.query_row([id], when).optional()?);
            }
        }
        all.sort_unstable_by_key(|it| it.0);
        Ok(all.into_iter().map(|it| it.1).filter(|r| since > 0 || !matches!(r, Row::Gone(_))).collect())
    }

    /// The newest `last` items, those that changed after `since` (unless 0), and, wherever they stand, those that stream and
    /// open questions. Oldest first. Of what `half` has already comes only what changed since then.
    pub fn open_thread(&self, thing: ThingId, since: Rev, half: Option<Half>, last: u32) -> Result<Vec<Item>> {
        self.open_from(thing, since, half, None, last)
    }

    /// The same for a window that has it up to its `tail`. Of far more than a page behind that only the page comes.
    pub fn open_from(
        &self,
        thing: ThingId,
        since: Rev,
        half: Option<Half>,
        tail: Option<Tail>,
        last: u32,
    ) -> Result<Vec<Item>> {
        let Some(key) = write::key(&self.db, thing.0)? else { return Ok(vec![]) };
        let (low, high) = (key * PLACES, (key + 1) * PLACES);
        let end: Option<i64> =
            self.db.query_row("SELECT max(key) FROM items WHERE key > ? AND key < ?", [low, high], |r| r.get(0))?;
        // One lower bound: given two, SQLite starts at the first and walks the whole thread.
        let page = |last: u32| (end.unwrap_or(low) - i64::from(last)).max(low) + 1;
        let place = |n: u64| low + i64::try_from(n).unwrap_or(PLACES).min(PLACES);
        let mut from = page(last);
        let mut found = BTreeMap::new();
        let had = half.map_or(low, |it| place(it.n));
        let then = half.map_or(0, |it| it.rev);
        // Up to here comes what changed: all before the page, or all that the window has when what is between is left out.
        let mut until = i64::MAX;
        if let Some(tail) = tail.filter(|it| since > 0 && it.last > 0) {
            let has = place(tail.n);
            // Not for a little more than a page: a hole costs whoever goes there a wait.
            if end.unwrap_or(low) - has.max(had) > 2 * i64::from(tail.last) {
                (from, until) = (from.min(page(tail.last)), has + 1);
            }
        }
        let mut newest =
            self.db.prepare_cached("SELECT json FROM items WHERE key >= ? AND key < ? AND (+key > ? OR +rev > ?)")?;
        for item in newest.query_map(params![from, high, had, then], column::<Item>)? {
            let item = item?;
            found.insert(item.n, item);
        }
        // Behind `had` only for who was there before the answer that broke off.
        for (since, low, high) in [(then, low, from.min(had + 1)), (since, had, from.min(until))] {
            if since > 0 {
                let sql = "SELECT json FROM items WHERE key >> 32 = ? AND rev > ? AND +key > ? AND +key < ?";
                for item in self.db.prepare_cached(sql)?.query_map(params![key, since, low, high], column::<Item>)? {
                    let item = item?;
                    found.insert(item.n, item);
                }
            }
        }
        let mut open = self.db.prepare_cached("SELECT json FROM items WHERE open = 1 AND key > ? AND key < ?")?;
        for item in open.query_map([low, from], column::<Item>)? {
            let item = item?;
            if matches!(item.body, Body::Ask(_)) {
                found.insert(item.n, item);
            }
        }
        for g in self.growing.values().filter(|g| g.item.thing == thing) {
            found.insert(g.item.n, g.item.clone());
        }
        Ok(found.into_values().collect())
    }

    /// At most `count` items before place `before`, newest first.
    pub fn older(&self, thing: ThingId, before: u64, count: u32) -> Result<Vec<Item>> {
        let Some(key) = write::key(&self.db, thing.0)? else { return Ok(vec![]) };
        let before = key * PLACES + i64::try_from(before).unwrap_or(PLACES).min(PLACES);
        let mut older =
            self.db.prepare_cached("SELECT json FROM items WHERE key > ? AND key < ? ORDER BY key DESC LIMIT ?")?;
        let items = older.query_map([key * PLACES, before, i64::from(count)], column::<Item>)?;
        let whole = |item: Item| self.growing.get(&item.id).map_or(item, |g| g.item.clone());
        items.map(|item| Ok(whole(item?))).collect()
    }

    /// Adds words to an item that streams. A kill does not take them any more. Gives how many bytes the item had, or nothing
    /// when it does not stream.
    pub fn grow(&mut self, item: ItemId, more: &str) -> Result<Option<u64>> {
        let Some(at) = self.length(item) else { return Ok(None) };
        self.pieces.add(item, at, more)?;
        self.push(item, more);
        if self.pieces.is_full() && self.save_words().is_err() {
            self.pieces.waits();
        }
        Ok(Some(at))
    }

    /// Puts what was said into the index, where a search finds it, once so many letters wait for that: a `PAGE`, or 1 for who
    /// searches now.
    pub fn indexes(&mut self, least: usize) -> Result<()> {
        if self.left < least {
            return Ok(());
        }
        // When this fails it comes again with the next search, or with as much more.
        self.left = 1;
        // They stay marked as long as they are not in the index, so this never waits for the disk.
        self.keeps(Keep::Soon)?;
        let tx = self.db.transaction()?;
        {
            let mut left = tx.prepare_cached("SELECT key FROM words_left")?;
            let mut item = tx.prepare_cached("SELECT json FROM items WHERE key = ?")?;
            for key in left.query_map([], |r| r.get(0))? {
                let key: i64 = key?;
                match item.query_row([key], column::<Item>) {
                    Ok(item) => write::looked_for(&item.body).map_or(Ok(()), |text| write::index(&tx, key, text))?,
                    // It is gone, or damaged, and that must not cost the others.
                    Err(e) if is_damage(&e) || matches!(e, rusqlite::Error::QueryReturnedNoRows) => {}
                    Err(e) => return Err(e.into()),
                }
            }
        }
        tx.execute("DELETE FROM words_left", [])?;
        tx.commit()?;
        self.left = 0;
        Ok(())
    }

    /// Whether something is still being said. Nothing: all words are in their rows.
    pub fn grows(&self) -> bool {
        !self.growing.is_empty()
    }

    fn length(&self, item: ItemId) -> Option<u64> {
        streams(&self.growing.get(&item)?.item.body).map(|text| text.len() as u64)
    }

    fn push(&mut self, item: ItemId, more: &str) {
        if let Some(Growing {
            item: Item { body: Body::Words { text, .. } | Body::Thought { text, .. }, .. }, ..
        }) = self.growing.get_mut(&item)
        {
            text.push_str(more);
        }
    }

    /// Puts the words that came since the last time into their rows. The windows have them already, and whoever asks this store.
    /// Others see them in the file only after this.
    pub fn save_words(&mut self) -> Result<()> {
        // Again and again while an agent speaks, so it never waits for the disk, whatever was written before it.
        self.keeps(Keep::Soon)?;
        let rev = self.rev + 1;
        let mut grown: Vec<_> = self.growing.values_mut().filter(|it| it.is_ahead()).collect();
        if grown.is_empty() {
            return Ok(self.pieces.wipe()?);
        }
        let tx = self.db.transaction()?;
        for g in &mut grown {
            g.item.rev = rev;
            write::save(&tx, &g.item)?;
        }
        tx.execute("UPDATE host SET rev = ?", [rev])?;
        tx.commit()?;
        for g in grown {
            g.saved = streams(&g.item.body).map_or(0, str::len);
        }
        (self.rev, self.noted) = (rev, rev);
        Ok(self.pieces.wipe()?)
    }
}

/// Good JSON, but not what this version knows.
fn is_unknown(e: &rusqlite::Error) -> bool {
    let rusqlite::Error::FromSqlConversionFailure(_, _, e) = e else { return false };
    e.downcast_ref::<serde_json::Error>().is_some_and(serde_json::Error::is_data)
}

fn is_damage(e: &rusqlite::Error) -> bool {
    matches!(e.sqlite_error_code(), Some(ErrorCode::DatabaseCorrupt | ErrorCode::NotADatabase))
        || matches!(e, rusqlite::Error::FromSqlConversionFailure(..) | rusqlite::Error::InvalidColumnType(..))
}

pub fn now() -> Ms {
    let now = SystemTime::now().duration_since(SystemTime::UNIX_EPOCH).map_or(0, |t| t.as_millis() as Ms);
    now + AHEAD.load(Relaxed)
}

/// By how much this program's clock is put forward. Only the pretend agent does that, to try what a week does.
pub static AHEAD: AtomicI64 = AtomicI64::new(0);

pub fn no(code: NoCode, words: impl Into<String>) -> No {
    No { code, words: words.into() }
}

/// The words of an item that is still being written.
fn streams(body: &Body) -> Option<&str> {
    match body {
        Body::Words { text, done: false } | Body::Thought { text, took: None } => Some(text),
        _ => None,
    }
}

fn put_aside(file: &Path) -> io::Result<PathBuf> {
    let with = |end: &str| PathBuf::from(format!("{}{end}", file.display()));
    let mark = format!(".damaged-{}", now());
    for end in ["-wal", "-shm", "-words"] {
        if with(end).exists() {
            std::fs::rename(with(end), with(&format!("{mark}{end}")))?;
        }
    }
    std::fs::rename(file, with(&mark))?;
    Ok(with(&mark))
}

fn json(value: &impl Serialize) -> String {
    serde_json::to_string(value).expect("the model's words are always JSON")
}

fn parse<T: DeserializeOwned>(text: &str) -> rusqlite::Result<T> {
    serde_json::from_str(text)
        .map_err(|e| rusqlite::Error::FromSqlConversionFailure(0, rusqlite::types::Type::Text, Box::new(e)))
}

/// The first column, read as JSON.
fn column<T: DeserializeOwned>(row: &rusqlite::Row) -> rusqlite::Result<T> {
    parse(row.get_ref(0)?.as_str()?)
}

#[cfg(test)]
mod steps;

/// A new version can fall back to the one before, and then that one has to open the work. Whoever raises `VERSION` leaves
/// `<file>-before-<version>` from before the change, and says here if the file is called otherwise.
#[test]
#[allow(clippy::unwrap_used)]
fn whoever_raises_the_version_leaves_a_copy_for_the_one_before() {
    let leaves = |before: i64| {
        let folder = tempfile::tempdir().unwrap();
        let file = folder.path().join("it.db");
        drop(Store::open(&file).unwrap());
        Connection::open(&file).unwrap().pragma_update(None, "user_version", before).unwrap();
        drop(Store::open(&file).unwrap());
        let copy = folder.path().join(format!("it.db-before-{before}"));
        let version = |db: Connection| db.pragma_query_value(None, "user_version", |r| r.get::<_, i64>(0));
        copy.is_file() && Connection::open(copy).and_then(version) == Ok(before)
    };
    assert!((1..VERSION).all(leaves), "the version before could not open the work any more");
    // There is none before the first, so this finds nothing.
    assert!(!leaves(0));
}
