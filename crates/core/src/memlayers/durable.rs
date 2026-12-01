//! Nothing is ever destroyed (plan slice 2). Every change to an entry writes a history row in the same transaction: the
//! row holds the entry's text and version after the change, so any earlier state can be read back. A forget is a soft
//! delete that [`Store::mem_restore`] undoes; a correction supersedes an entry (the old one is kept and never recalled).
//! The store can be exported to JSON and imported back without overwriting anything local, backed up with `VACUUM INTO`
//! to a temporary file renamed into place, and reports its size against a cap: past the cap new writes are refused with
//! the numbers, and nothing is removed to make room.
use super::*;
use std::collections::HashMap;
use std::path::Path;

/// The default cap on stored memory text (entries plus history), in bytes.
pub const DEFAULT_CAP_BYTES: i64 = 64 * 1024 * 1024;
/// Days a forgotten entry remains restorable before its text is purged.
pub const FORGET_RETENTION_DAYS: i64 = 30;
const CAP_KEY: &str = "memory.cap_bytes";
/// The export format; an import refuses a newer one.
pub const EXPORT_FORMAT: u32 = 1;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MemHistory {
    pub id: i64,
    pub entry_id: i64,
    pub version: i64,
    /// create, edit, delete, restore or supersede.
    pub op: String,
    /// The entry's text after the change.
    pub text: String,
    pub by: String,
    pub at: i64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MemGrant {
    pub bot: String,
    pub layer: String,
    pub layer_key: String,
    pub granted_by: String,
    pub granted_at: i64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MemHome {
    pub kind: String,
    pub id: String,
    pub home: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MemExport {
    pub format: u32,
    pub entries: Vec<MemEntry>,
    pub history: Vec<MemHistory>,
    pub grants: Vec<MemGrant>,
    pub homes: Vec<MemHome>,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ImportReport {
    pub added: usize,
    /// Already here, identical.
    pub skipped: usize,
    /// Its id was taken by a different local entry, so it got a new one (the local entry is untouched).
    pub renumbered: usize,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct MemUsage {
    pub live: i64,
    pub deleted: i64,
    pub history: i64,
    /// Bytes of memory text, entries and history together: what the cap counts.
    pub text_bytes: i64,
    /// The whole database file as SQLite reports it (pages times page size).
    pub db_bytes: i64,
    pub cap_bytes: i64,
    pub over_cap: bool,
}

fn hist_row(r: &rusqlite::Row<'_>) -> rusqlite::Result<MemHistory> {
    Ok(MemHistory {
        id: r.get(0)?,
        entry_id: r.get(1)?,
        version: r.get(2)?,
        op: r.get(3)?,
        text: r.get(4)?,
        by: r.get(5)?,
        at: r.get(6)?,
    })
}

fn all<T>(
    conn: &rusqlite::Connection,
    sql: &str,
    f: impl FnMut(&rusqlite::Row<'_>) -> rusqlite::Result<T>,
) -> Result<Vec<T>, String> {
    let mut st = conn.prepare(sql).map_err(db)?;
    let rows = st.query_map([], f).map_err(db)?;
    rows.collect::<rusqlite::Result<_>>().map_err(db)
}

/// Forgotten entries past the retention cutoff. Indexed by `mem_entries_deleted`, so a write's purge does not scan.
pub(crate) const PURGE_DUE: &str =
    "SELECT id,version,deleted_at FROM mem_entries WHERE deleted_at IS NOT NULL AND deleted_at < ?1";

impl Store {
    /// How much memory is stored, against the cap.
    pub fn mem_usage(&self) -> Result<MemUsage, String> {
        let q = |sql: &str| -> Result<i64, String> {
            self.conn.query_row(sql, [], |r| r.get(0)).map_err(db)
        };
        let (text_bytes, cap_bytes) = self.mem_bytes()?;
        Ok(MemUsage {
            live: q("SELECT count(*) FROM mem_entries WHERE deleted_at IS NULL")?,
            deleted: q("SELECT count(*) FROM mem_entries WHERE deleted_at IS NOT NULL")?,
            history: q("SELECT count(*) FROM mem_history")?,
            text_bytes,
            db_bytes: q(
                "SELECT page_count * page_size FROM pragma_page_count(), pragma_page_size()",
            )?,
            cap_bytes,
            over_cap: text_bytes >= cap_bytes,
        })
    }

    /// Memory text held (entries and their history) and the cap on it, in bytes.
    fn mem_bytes(&self) -> Result<(i64, i64), String> {
        let text_bytes = self
            .conn
            .query_row(
                "SELECT IFNULL((SELECT sum(length(text)) FROM mem_entries),0) + IFNULL((SELECT sum(length(text)) FROM mem_history),0)",
                [],
                |r| r.get(0),
            )
            .map_err(db)?;
        let cap_bytes = self
            .kv(CAP_KEY)
            .map_err(db)?
            .and_then(|v| v.parse().ok())
            .unwrap_or(DEFAULT_CAP_BYTES);
        Ok((text_bytes, cap_bytes))
    }

    /// Set the cap on memory text, in bytes (at least 1 KiB).
    pub fn mem_set_cap(&self, bytes: i64) -> Result<(), String> {
        if bytes < 1024 {
            return Err("The memory cap is at least 1 KiB.".into());
        }
        self.set_kv(CAP_KEY, &bytes.to_string()).map_err(db)
    }

    /// Refuse a write of `add` bytes of text that would pass the cap (the entry and its history row both count).
    pub(crate) fn mem_room(&self, add: usize) -> Result<(), String> {
        self.mem_purge_forgotten(crate::store::now())?;
        // Only the bytes: every write checks this, and the counts in `mem_usage` are each a scan of their own.
        let (text_bytes, cap_bytes) = self.mem_bytes()?;
        if text_bytes + 2 * add as i64 > cap_bytes {
            return Err(format!(
                "Memory is full: {text_bytes} of {cap_bytes} bytes used. Nothing was removed; export it or raise the cap."
            ));
        }
        Ok(())
    }

    /// Permanently remove forgotten entries older than the retention window and blank their history text.
    /// `now` is Unix milliseconds, the store's clock that stamps `deleted_at`, so callers and tests can supply a stable one.
    pub fn mem_purge_forgotten(&self, now: i64) -> Result<usize, String> {
        let cutoff = now.saturating_sub(FORGET_RETENTION_DAYS * 86_400_000);
        let tx = rusqlite::Transaction::new_unchecked(&self.conn, TransactionBehavior::Immediate)
            .map_err(db)?;
        let mut stmt = tx.prepare(PURGE_DUE).map_err(db)?;
        let entries = stmt
            .query_map([cutoff], |r| {
                Ok((
                    r.get::<_, i64>(0)?,
                    r.get::<_, i64>(1)?,
                    r.get::<_, i64>(2)?,
                ))
            })
            .map_err(db)?
            .collect::<rusqlite::Result<Vec<_>>>()
            .map_err(db)?;
        drop(stmt);
        for (id, _, deleted_at) in &entries {
            tx.execute("UPDATE mem_history SET text='' WHERE entry_id=?1", [id])
                .map_err(db)?;
            oplog::log(&tx, *id, "purged", "system", now.max(*deleted_at)).map_err(db)?;
            tx.execute("DELETE FROM mem_entries WHERE id=?1", [id])
                .map_err(db)?;
        }
        tx.commit().map_err(db)?;
        Ok(entries.len())
    }

    /// Whether `by` at `place` may change `e`: an entry they can read, or (for a person) a teammate's entry in a
    pub(super) fn may_change(&self, by: &Who, place: &Place, e: &MemEntry) -> Result<(), String> {
        if let (Who::Person(pid), Some(h)) = (by, &e.home) {
            if !self.may_add(h, pid) {
                return Err(GUEST.into());
            }
        }
        if self.sight(by, place)?.sees(e) {
            return Ok(());
        }
        if let Who::Person(pid) = by {
            let ok = match (&e.owner, &e.home) {
                (Who::Teammate(_), _) if e.layer == Layer::Bot => true,
                (Who::Teammate(_), Some(h)) => self.is_member(h, pid)?,
                // A Pilot's own note about a place (no home) is the person's to manage on this machine.
                (Who::Teammate(_), None) => true,
                (Who::Bot(_), _) => true,
                _ => false,
            };
            if ok {
                return Ok(());
            }
        }
        Err("You cannot change this memory.".into())
    }

    fn change(
        &self,
        by: &Who,
        place: &Place,
        id: i64,
        op: &str,
        f: impl FnOnce(&rusqlite::Transaction<'_>, &MemEntry, i64) -> Result<(), String>,
    ) -> Result<MemEntry, String> {
        let e = self.mem_entry(id)?.ok_or("No such memory.")?;
        self.may_change(by, place, &e)?;
        let at = now();
        let tx = rusqlite::Transaction::new_unchecked(&self.conn, TransactionBehavior::Immediate)
            .map_err(db)?;
        f(&tx, &e, at)?;
        oplog::log(&tx, id, op, &by.label(), at).map_err(db)?;
        tx.commit().map_err(db)?;
        self.mem_entry(id)?.ok_or_else(|| "No such memory.".into())
    }

    /// Change an entry's text; the version goes up and the history keeps every earlier text.
    pub fn mem_edit(
        &self,
        by: &Who,
        place: &Place,
        id: i64,
        text: &str,
    ) -> Result<MemEntry, String> {
        let text = clean(text)?;
        self.mem_room(text.len())?;
        self.change(by, place, id, "edit", |tx, e, at| {
            if e.deleted_at.is_some() {
                return Err("Restore this memory before editing it.".into());
            }
            tx.execute(
                "UPDATE mem_entries SET text=?2, version=version+1, updated_at=?3 WHERE id=?1",
                params![id, text, at],
            )
            .map_err(db)?;
            Ok(())
        })
    }

    /// Pin or unpin an entry: a pinned one is recalled first wherever the seat sees it. The pin is
    /// recorded in history but does not freshen the entry (`updated_at` is the recall's recency).
    pub fn mem_pin(
        &self,
        by: &Who,
        place: &Place,
        id: i64,
        pinned: bool,
    ) -> Result<MemEntry, String> {
        self.change(by, place, id, "pin", |tx, _, _| {
            tx.execute(
                "UPDATE mem_entries SET pinned=?2 WHERE id=?1",
                params![id, pinned as i64],
            )
            .map_err(db)?;
            Ok(())
        })
    }

    /// Forget an entry: it is never recalled again, and stays restorable with its history.
    pub fn mem_forget(&self, by: &Who, place: &Place, id: i64) -> Result<MemEntry, String> {
        self.change(by, place, id, "delete", |tx, _, at| {
            tx.execute(
                "UPDATE mem_entries SET deleted_at=?2 WHERE id=?1 AND deleted_at IS NULL",
                params![id, at],
            )
            .map_err(db)?;
            Ok(())
        })
    }

    /// A person's verdict on a note a run wrote: accept it (it is then recalled as trusted, like a person's own) or forget
    /// it. Only a person may; a bot or teammate is refused, so no agent can mark its own note reviewed.
    pub fn mem_review(
        &self,
        by: &Who,
        place: &Place,
        id: i64,
        accept: bool,
    ) -> Result<MemEntry, String> {
        if !matches!(by, Who::Person(_)) {
            return Err("Only a person reviews a note.".into());
        }
        if !accept {
            return self.mem_forget(by, place, id);
        }
        self.change(by, place, id, "review", |tx, _, at| {
            tx.execute(
                "UPDATE mem_entries SET reviewed=1, updated_at=?2 WHERE id=?1",
                params![id, at],
            )
            .map_err(db)?;
            Ok(())
        })
    }

    /// Bring back a forgotten entry.
    pub fn mem_restore(&self, by: &Who, place: &Place, id: i64) -> Result<MemEntry, String> {
        self.change(by, place, id, "restore", |tx, _, _| {
            tx.execute("UPDATE mem_entries SET deleted_at=NULL WHERE id=?1", [id])
                .map_err(db)?;
            Ok(())
        })
    }

    /// Move an entry between the person's own memory (`to` is `None`) and a team workspace's shared memory (the Memory
    /// page's Move). In a workspace it is `by`'s note on that workspace's layer, which every member's Pilots read, and
    /// `by` must be able to add there (a member, not a guest); back in Personal it is `by`'s own layer, which only their
    /// Pilots read. Nobody moves another person's note. Who added it stays in its history ([`Note::added_by`]).
    pub fn mem_move(
        &self,
        by: &Who,
        place: &Place,
        id: i64,
        to: Option<&str>,
    ) -> Result<MemEntry, String> {
        let Who::Person(p) = by else {
            return Err("Only a person moves a note.".into());
        };
        let (layer, key, home) = match to {
            Some(ws) => {
                let w = self
                    .workspace(ws)
                    .map_err(|e| format!("{e:?}"))?
                    .ok_or_else(|| format!("There is no workspace {ws}."))?;
                if w.personal {
                    return Err("A note for you alone goes to Personal.".into());
                }
                self.seat_workspace(by, &Place::workspace(ws))?;
                if !self.may_add(ws, p) {
                    return Err(GUEST.into());
                }
                (Layer::Workspace, ws.to_string(), Some(ws.to_string()))
            }
            None => (Layer::Person, p.clone(), None),
        };
        self.change(by, place, id, "move", |tx, e, _| {
            if e.deleted_at.is_some() {
                return Err("Restore this memory before moving it.".into());
            }
            if let Who::Person(o) = &e.owner {
                if o != p {
                    return Err("Only the person who owns this note can move it.".into());
                }
            }
            if (e.layer, &e.key, &e.home) == (layer, &key, &home) {
                return Err("This note is already there.".into());
            }
            let same: Option<i64> = tx
                .query_row(
                    SAME_TEXT,
                    params!["person", p, layer.as_str(), key, home, e.text],
                    |r| r.get(0),
                )
                .optional()
                .map_err(db)?;
            if same.is_some() {
                return Err("The same note is already there.".into());
            }
            tx.execute(
                "UPDATE mem_entries SET owner_kind='person', owner_id=?2, layer=?3, layer_key=?4, home=?5 WHERE id=?1",
                params![id, p, layer.as_str(), key, home],
            )
            .map_err(db)?;
            Ok(())
        })
    }

    /// Correct an entry: a new entry with `text` takes its place (same owner, layer and home); the old one is kept,
    /// marked superseded, and never recalled. Returns the new entry.
    pub fn mem_supersede(
        &self,
        by: &Who,
        place: &Place,
        id: i64,
        text: &str,
    ) -> Result<MemEntry, String> {
        let text = clean(text)?;
        self.mem_room(text.len())?;
        let mut new_id = 0;
        self.change(by, place, id, "supersede", |tx, e, at| {
            if e.superseded_by.is_some() || e.deleted_at.is_some() {
                return Err("Only a current memory can be corrected.".into());
            }
            tx.execute(
                "INSERT INTO mem_entries(owner_kind,owner_id,layer,layer_key,home,text,kind,source,pinned,created_at,updated_at,valid_until,topic,aliases,origin,local_only)
                 VALUES(?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?10,?11,?12,?13,?14,?15)",
                params![e.owner.kind(), e.owner.id(), e.layer.as_str(), e.key, e.home, text, e.kind,
                    format!("correction of {}", e.id), e.pinned as i64, at, e.valid_until, e.topic, e.aliases, e.origin.json(), e.local_only as i64],
            )
            .map_err(db)?;
            new_id = tx.last_insert_rowid();
            oplog::log(tx, new_id, "create", &by.label(), at).map_err(db)?;
            tx.execute("UPDATE mem_entries SET superseded_by=?2 WHERE id=?1", params![id, new_id])
                .map_err(db)?;
            Ok(())
        })?;
        self.mem_entry(new_id)?
            .ok_or_else(|| "The correction was not kept.".into())
    }
    /// The supersede chain `id` sits in, oldest first: every version an entry replaced and any entry that
    /// replaced it. A never-superseded entry's chain is itself; an entry `by` does not see has no chain.
    pub fn mem_chain(&self, by: &str, id: i64) -> Result<Vec<MemEntry>, String> {
        if !self.page_shows(
            by,
            &self
                .mem_entry(id)?
                .ok_or_else(|| format!("There is no memory {id}."))?,
        ) {
            return Err(format!("There is no memory {id}."));
        }
        let mut chain = vec![id];
        // The versions this entry replaced: each predecessor points at the next with its superseded_by.
        let mut cursor = Some(id);
        let mut pred = self
            .conn
            .prepare("SELECT id FROM mem_entries WHERE superseded_by=?1")
            .map_err(db)?;
        while let Some(cur) = cursor {
            let older: Option<i64> = pred.query_row([cur], |r| r.get(0)).optional().map_err(db)?;
            if let Some(o) = older {
                chain.push(o);
            }
            cursor = older;
        }
        chain.reverse();
        // Anything that replaced it.
        let mut cursor = self
            .mem_entry(id)
            .and_then(|e| e.ok_or_else(|| format!("There is no memory {id}.")))?
            .superseded_by;
        let mut succ = self
            .conn
            .prepare("SELECT superseded_by FROM mem_entries WHERE id=?1")
            .map_err(db)?;
        while let Some(cur) = cursor {
            chain.push(cur);
            cursor = succ
                .query_row([cur], |r| r.get::<_, Option<i64>>(0))
                .optional()
                .map_err(db)?
                .flatten();
        }
        chain
            .iter()
            .map(|i| {
                self.mem_entry(*i)?
                    .ok_or_else(|| format!("There is no memory {i}."))
            })
            .collect()
    }

    /// Every recorded state of an entry, oldest first.
    pub fn mem_history(&self, id: i64) -> Result<Vec<MemHistory>, String> {
        let mut st = self
            .conn
            .prepare("SELECT id,entry_id,version,op,text,by,at FROM mem_history WHERE entry_id=?1 ORDER BY id")
            .map_err(db)?;
        let rows = st.query_map([id], hist_row).map_err(db)?;
        rows.collect::<rusqlite::Result<_>>().map_err(db)
    }

    /// Everything the layered store holds, deleted and superseded entries and all history included.
    pub fn mem_export(&self) -> Result<MemExport, String> {
        Ok(MemExport {
            format: EXPORT_FORMAT,
            entries: all(&self.conn, &format!("SELECT {COLS} FROM mem_entries ORDER BY id"), row)?,
            history: all(
                &self.conn,
                "SELECT id,entry_id,version,op,text,by,at FROM mem_history ORDER BY id",
                hist_row,
            )?,
            grants: all(
                &self.conn,
                "SELECT bot,layer,layer_key,granted_by,granted_at FROM mem_grants ORDER BY bot,layer,layer_key",
                |r| {
                    Ok(MemGrant {
                        bot: r.get(0)?,
                        layer: r.get(1)?,
                        layer_key: r.get(2)?,
                        granted_by: r.get(3)?,
                        granted_at: r.get(4)?,
                    })
                },
            )?,
            homes: all(&self.conn, "SELECT kind,id,home FROM mem_homes ORDER BY kind,id", |r| {
                Ok(MemHome {
                    kind: r.get(0)?,
                    id: r.get(1)?,
                    home: r.get(2)?,
                })
            })?,
        })
    }

    /// Add an export to this store in one transaction, never overwriting: an entry already here unchanged is skipped,
    /// one whose id is taken by a different local entry gets a new id (its history and corrections follow it), and
    /// local homes and grants win over imported ones. Importing the same export twice adds nothing the second time.
    pub fn mem_import(&self, x: &MemExport) -> Result<ImportReport, String> {
        if x.format > EXPORT_FORMAT {
            return Err(format!(
                "This export is format {}; this build reads up to {EXPORT_FORMAT}.",
                x.format
            ));
        }
        let tx = rusqlite::Transaction::new_unchecked(&self.conn, TransactionBehavior::Immediate)
            .map_err(db)?;
        let mut rep = ImportReport::default();
        let mut ids: HashMap<i64, i64> = HashMap::new();
        for e in &x.entries {
            let here: Option<MemEntry> = tx
                .query_row(
                    &format!("SELECT {COLS} FROM mem_entries WHERE id=?1"),
                    [e.id],
                    row,
                )
                .optional()
                .map_err(db)?;
            let id = match here {
                Some(h) if h == *e => {
                    rep.skipped += 1;
                    e.id
                }
                taken => {
                    tx.execute(
                        "INSERT INTO mem_entries(id,owner_kind,owner_id,layer,layer_key,home,text,kind,source,pinned,uses,version,created_at,updated_at,valid_until,deleted_at,superseded_by,reviewed,topic,aliases,uid,origin,local_only)
                         VALUES(?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?12,?13,?14,?15,?16,?17,?18,?19,?20,?21,?22,?23)",
                        params![taken.is_none().then_some(e.id), e.owner.kind(), e.owner.id(), e.layer.as_str(), e.key,
                            e.home, e.text, e.kind, e.source, e.pinned as i64, e.uses, e.version, e.created_at,
                            e.updated_at, e.valid_until, e.deleted_at, e.superseded_by, e.reviewed as i64, e.topic, e.aliases,
                            e.uid, e.origin.json(), e.local_only as i64],
                    )
                    .map_err(db)?;
                    if taken.is_some() {
                        rep.renumbered += 1;
                    } else {
                        rep.added += 1;
                    }
                    tx.last_insert_rowid()
                }
            };
            ids.insert(e.id, id);
        }
        for e in &x.entries {
            if let (Some(old), Some(&id)) = (e.superseded_by, ids.get(&e.id)) {
                let to = ids.get(&old).copied().unwrap_or(old);
                if id != e.id || to != old {
                    tx.execute(
                        "UPDATE mem_entries SET superseded_by=?2 WHERE id=?1",
                        params![id, to],
                    )
                    .map_err(db)?;
                }
            }
        }
        for h in &x.history {
            let entry = ids.get(&h.entry_id).copied().unwrap_or(h.entry_id);
            let dup: bool = tx
                .query_row(
                    "SELECT EXISTS(SELECT 1 FROM mem_history WHERE entry_id=?1 AND version=?2 AND op=?3 AND at=?4 AND text=?5)",
                    params![entry, h.version, h.op, h.at, h.text],
                    |r| r.get(0),
                )
                .map_err(db)?;
            if dup {
                continue;
            }
            let free: bool = !tx
                .query_row(
                    "SELECT EXISTS(SELECT 1 FROM mem_history WHERE id=?1)",
                    [h.id],
                    |r| r.get(0),
                )
                .map_err(db)?;
            tx.execute(
                "INSERT INTO mem_history(id,entry_id,version,op,text,by,at) VALUES(?1,?2,?3,?4,?5,?6,?7)",
                params![free.then_some(h.id), entry, h.version, h.op, h.text, h.by, h.at],
            )
            .map_err(db)?;
        }
        for g in &x.grants {
            tx.execute(
                "INSERT OR IGNORE INTO mem_grants(bot,layer,layer_key,granted_by,granted_at) VALUES(?1,?2,?3,?4,?5)",
                params![g.bot, g.layer, g.layer_key, g.granted_by, g.granted_at],
            )
            .map_err(db)?;
        }
        for m in &x.homes {
            tx.execute(
                "INSERT OR IGNORE INTO mem_homes(kind,id,home) VALUES(?1,?2,?3)",
                params![m.kind, m.id, m.home],
            )
            .map_err(db)?;
        }
        oplog::synthesize(&tx, false).map_err(db)?;
        tx.execute("DELETE FROM app_kv WHERE key=?1", [oplog::FOLDED])
            .map_err(db)?;
        tx.commit().map_err(db)?;
        Ok(rep)
    }

    /// A consistent copy of the whole database at `dest`: written by `VACUUM INTO` to `dest` plus `.tmp`, then renamed
    /// into place, so `dest` is either the old backup or the complete new one. The signed memory snapshot stays on this
    /// machine: the copy holds neither it nor its count, not even in a free page (#1060). Returns its size in bytes.
    pub fn mem_backup(&self, dest: &Path) -> Result<u64, String> {
        let tmp = dest.with_extension("tmp");
        let _ = std::fs::remove_file(&tmp);
        let main: String = self
            .conn
            .query_row(
                "SELECT file FROM pragma_database_list WHERE name='main'",
                [],
                |r| r.get(0),
            )
            .map_err(db)?;
        let same_file =
            |a: &Path, b: &Path| match (std::fs::canonicalize(a), std::fs::canonicalize(b)) {
                (Ok(a), Ok(b)) => a == b,
                _ => a == b,
            };
        if !main.is_empty() && same_file(Path::new(&main), dest) {
            return Err("A backup cannot replace the live database.".into());
        }
        self.conn
            .execute("VACUUM INTO ?1", [tmp.to_string_lossy()])
            .map_err(db)?;
        {
            let copy = rusqlite::Connection::open(&tmp).map_err(db)?;
            copy.pragma_update(None, "secure_delete", "ON")
                .map_err(db)?;
            super::snapshot::forget(&copy).map_err(db)?;
        }
        std::fs::rename(&tmp, dest).map_err(|e| e.to_string())?;
        std::fs::metadata(dest)
            .map(|m| m.len())
            .map_err(|e| e.to_string())
    }
}
