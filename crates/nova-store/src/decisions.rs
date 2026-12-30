//! What the command centre keeps, and what only the host knows about a decision.

use crate::{Result, Write, column, json};
use nova_model::{Decision, DecisionId};
use rusqlite::{OptionalExtension, params};
use serde::{Serialize, de::DeserializeOwned};
use uuid::Uuid;

impl Write<'_> {
    pub fn decision(&self, id: DecisionId) -> Result<Option<Decision>> {
        self.one(id.0)
    }

    /// Something that no window sees, by its kind and an id.
    pub fn kept<T: DeserializeOwned>(&self, kind: &str, id: Uuid) -> Result<Option<T>> {
        let mut one = self.db.prepare_cached("SELECT json FROM kept WHERE kind = ? AND id = ?")?;
        Ok(one.query_row(params![kind, id], column).optional()?)
    }

    pub fn all_kept<T: DeserializeOwned>(&self, kind: &str) -> Result<Vec<(Uuid, T)>> {
        let mut all = self.db.prepare_cached("SELECT json, id FROM kept WHERE kind = ? ORDER BY id")?;
        let all = all.query_map([kind], |row| Ok((row.get(1)?, column(row)?)))?;
        Ok(all.collect::<rusqlite::Result<_>>()?)
    }

    /// UUIDv7 keys are in time order. Clear a range without reading each entry into memory.
    pub fn forget_before(&mut self, kind: &str, first: Uuid) -> Result<()> {
        self.db.prepare_cached("DELETE FROM kept WHERE kind = ? AND id < ?")?.execute(params![kind, first])?;
        Ok(())
    }

    pub fn keep<T: Serialize>(&mut self, kind: &str, id: Uuid, what: Option<&T>) -> Result<()> {
        if !self.news.kept.iter().any(|it| it == kind) {
            self.news.kept.push(kind.into());
        }
        let Some(what) = what else {
            self.db.prepare_cached("DELETE FROM kept WHERE kind = ? AND id = ?")?.execute(params![kind, id])?;
            return Ok(());
        };
        self.db.prepare_cached("INSERT OR REPLACE INTO kept VALUES (?, ?, ?)")?.execute(params![
            kind,
            id,
            json(what)
        ])?;
        Ok(())
    }
}
