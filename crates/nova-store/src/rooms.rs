//! What a room needs beside its row.

use crate::{PLACES, Result, Store, Write, write::key};
use nova_model::{Item, ItemId, Row, ThingId, rooms::Room};
use rusqlite::params;

impl Write<'_> {
    pub fn sessions(&self, space: nova_model::WorkspaceId) -> Result<Vec<ThingId>> {
        Ok(self
            .all::<nova_model::Thing>()?
            .into_iter()
            .filter(|t| t.workspace == space && t.is_thread() && !t.inside && t.routine.is_none())
            .map(|t| t.id)
            .collect())
    }

    /// Whether anything at all is in this project, or a plan works in it.
    pub fn is_used(&self, space: nova_model::WorkspaceId) -> Result<bool> {
        Ok(self.all::<nova_model::Thing>()?.iter().any(|it| it.workspace == space)
            || self.plans()?.iter().any(|it| it.project == Some(space)))
    }

    pub fn put_room(&mut self, mut room: Room) -> Result<()> {
        room.rev = self.news.rev;
        self.put(room.id.0, Row::Room(room))
    }

    /// Nothing about it changed, but somebody hears of it for the first time.
    pub fn tell_again(&mut self, thing: ThingId) -> Result<()> {
        let Some(mut it) = self.thing(thing)? else { return Ok(()) };
        it.rev = self.news.rev;
        self.put(thing.0, Row::Thing(it))
    }

    /// The item with this id when it is in this thread. What is elsewhere is not even read, so nobody can tell from the
    /// time it takes that it is there.
    pub fn item_in(&self, thing: ThingId, id: ItemId) -> Result<Option<Item>> {
        let Some(key) = key(&self.db, thing.0)? else { return Ok(None) };
        let there = "SELECT 1 FROM items WHERE id = ? AND key > ? AND key < ?";
        let there = self.db.prepare_cached(there)?.exists(params![id.0, key * PLACES, (key + 1) * PLACES])?;
        if there { self.item(id) } else { Ok(None) }
    }

    /// The messages after this place that some agent was to answer, oldest first.
    pub fn asked(&self, thing: ThingId, after: u64) -> Result<Vec<Item>> {
        let Some(key) = key(&self.db, thing.0)? else { return Ok(vec![]) };
        let sql = "SELECT json FROM items WHERE key > ? AND key < ? AND instr(json, '\"pick\":{') > 0 ORDER BY key";
        self.items(sql, [key * PLACES + after as i64, (key + 1) * PLACES])
    }

    /// This agent does not know what was said before this thread was shared.
    pub fn is_cut(&self, thing: ThingId, agent: &str) -> Result<bool> {
        let key = uuid::Uuid::new_v5(&thing.0, agent.as_bytes());
        Ok(self.kept::<u64>("talk_boundary", key)?.is_some_and(|after| after > 0))
    }

    /// A private resume can contain tool results even when all messages are shared.
    /// Only the agent starting a turn needs to switch to the visible conversation.
    pub fn prepare_talk(&mut self, thing: ThingId, agent: &str, after: Option<u64>) -> Result<()> {
        let key = uuid::Uuid::new_v5(&thing.0, agent.as_bytes());
        if self.kept::<u64>("talk_boundary", key)? != after {
            self.set_talk(thing, agent, None, 0)?;
            self.keep("talk_boundary", key, after.as_ref())?;
        }
        Ok(())
    }
}

impl Store {
    /// The place of an item that streams.
    pub fn place(&self, item: ItemId) -> Option<u64> {
        self.growing.get(&item).map(|g| g.item.n)
    }
}
