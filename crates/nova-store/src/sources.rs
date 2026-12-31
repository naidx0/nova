//! The pages that were read for a session, each by itself: a long search reads hundreds, one after the other.

use crate::{Result, Write, column, json};
use nova_model::{ThingId, sources::Page};
use rusqlite::params;
use std::collections::HashMap;

impl Write<'_> {
    /// In the order in which they were read first.
    pub fn pages_read(&self, thing: ThingId) -> Result<Vec<Page>> {
        let mut all = self.db.prepare_cached("SELECT json FROM sources WHERE thing = ? ORDER BY key")?;
        Ok(all.query_map([thing.0], column)?.collect::<rusqlite::Result<_>>()?)
    }

    /// Writes what is new or another now, and takes away what is not there any more. Those that stay keep their order.
    pub fn keep_pages_read(&mut self, thing: ThingId, was: &[Page], now: &[Page]) -> Result<()> {
        let mut was: HashMap<_, _> = was.iter().map(|it| (&it.is, it)).collect();
        for page in now {
            if was.remove(&page.is) == Some(page) {
                continue;
            }
            self.db
                .prepare_cached(
                    "INSERT INTO sources (thing, page, json) VALUES (?1, ?2, ?3)
                     ON CONFLICT (thing, page) DO UPDATE SET json = ?3",
                )?
                .execute(params![thing.0, page.is, json(page)])?;
        }
        for gone in was.into_keys() {
            self.db
                .prepare_cached("DELETE FROM sources WHERE thing = ? AND page = ?")?
                .execute(params![thing.0, gone])?;
        }
        Ok(())
    }
}
