//! What a file from before batches still says of them.

use crate::{Finder, PLACES, Result, Write, column, write::key};
use nova_model::{Batch, BatchId, Gone, Item, Row, Thing, ThingId};
use rusqlite::{Connection, params};
use std::collections::HashMap;

/// All messages of a talk, and each line that says that a helper was started, in their order.
fn starts(db: &Connection, thing: ThingId) -> Result<Vec<Item>> {
    let Some(key) = key(db, thing.0)? else { return Ok(vec![]) };
    let sql = "SELECT json FROM items WHERE key > ? AND key < ?
               AND (instr(json, '\"said\":{\"by\":') > 0 OR instr(json, '\"what\":\"helper\"') > 0) ORDER BY key";
    let mut all = db.prepare_cached(sql)?;
    Ok(all.query_map(params![key * PLACES, (key + 1) * PLACES], column)?.collect::<rusqlite::Result<_>>()?)
}

impl Write<'_> {
    pub fn batches(&self) -> Result<Vec<Batch>> {
        self.all()
    }

    pub fn batch(&self, id: BatchId) -> Result<Option<Batch>> {
        self.one(id.0)
    }

    pub fn put_batch(&mut self, mut it: Batch) -> Result<()> {
        it.rev = self.news.rev;
        self.put(it.id.0, Row::Batch(it))
    }

    /// A window from before batches cannot read a new word for what is gone, and each knows this one: it takes away the row
    /// with that id, whatever it was.
    pub fn delete_batch(&mut self, id: BatchId) -> Result<()> {
        self.put(id.0, Row::Gone(Gone::Thing(ThingId(id.0))))
    }

    pub fn starts(&self, thing: ThingId) -> Result<Vec<Item>> {
        starts(&self.db, thing)
    }
}

impl Finder {
    /// Every helper that a session started itself and that names no batch, by that session.
    pub fn unbatched(&self) -> Result<HashMap<ThingId, Vec<Thing>>> {
        // With these words SQLite takes `rows_from`.
        let sql = "SELECT json FROM rows WHERE json >= '{\"thing\"' AND json < '{\"thing#'
                   AND json_extract(json, '$.thing.from') IS NOT NULL AND json_extract(json, '$.thing.batch') IS NULL";
        let mut all = self.0.prepare(sql)?;
        let mut by: HashMap<ThingId, Vec<Thing>> = HashMap::new();
        for row in all.query_map([], column::<Row>)? {
            if let Row::Thing(it) = row?
                && let Some(from) = it.from.filter(|_| it.is_thread())
            {
                by.entry(from).or_default().push(it);
            }
        }
        let on_top = "SELECT 1 FROM rows WHERE id = ? AND json LIKE '{\"thing\"%' AND json_extract(json, '$.thing.from') IS NULL";
        let mut on_top = self.0.prepare(on_top)?;
        let mut its = HashMap::new();
        for (session, helpers) in by {
            if on_top.exists([session.0])? {
                its.insert(session, helpers);
            }
        }
        Ok(its)
    }

    /// See `Write::starts`. It reads all of the talk and holds nobody up.
    pub fn starts(&self, thing: ThingId) -> Result<Vec<Item>> {
        starts(&self.0, thing)
    }
}
