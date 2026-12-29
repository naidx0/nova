//! What was typed and not sent yet.

use crate::{PLACES, Result, Write, column, write::key};
use nova_model::{ActId, Body, Draft, DraftId, Gone, Item, ItemId, Rev, Row, Said, ThingId, Who, begins};

pub(crate) const KEEP_DRAFT: &str = "keep_draft";

impl Write<'_> {
    /// Those of one thread. All there are is few: one that is sent is gone.
    pub fn drafts(&self, thing: ThingId) -> Result<Vec<Draft>> {
        let mut all: Vec<Draft> = self.all()?;
        all.retain(|it| it.thing == thing);
        Ok(all)
    }

    /// Unlike anything else, one that is gone comes back: its device has one place in this thread for life.
    pub fn put_draft(&mut self, mut it: Draft) -> Result<()> {
        self.db.execute("DELETE FROM rows WHERE id = ? AND json LIKE '{\"gone\":{\"draft\"%'", [it.id.0])?;
        it.rev = self.news.rev;
        self.put(it.id.0, Row::Draft(it))
    }

    /// Whether something else has this id.
    pub fn taken(&self, id: DraftId) -> Result<bool> {
        Ok(self.row(id.0)?.is_some_and(|row| !matches!(row, Row::Draft(_) | Row::Gone(Gone::Draft(_)))))
    }

    pub fn delete_draft(&mut self, id: DraftId) -> Result<()> {
        self.put(id.0, Row::Gone(Gone::Draft(id)))
    }

    /// Go On is still part of the conversation, but it never came from the draft box.
    pub fn keep_draft_for(&mut self, item: ItemId) -> Result<()> {
        self.keep(KEEP_DRAFT, item.0, Some(&true))
    }

    /// Recovery can reach further back than the recent messages returned by mine().
    pub fn sent_draft_after(&self, thing: ThingId, after: Rev, draft: &str) -> Result<bool> {
        let Some(key) = key(&self.db, thing.0)? else { return Ok(false) };
        let mut messages = self.db.prepare_cached(
            "SELECT json FROM message_sends
             WHERE key >> 32 = ?1 AND rev > ?2 AND (?2 = 0 OR sent_rev > ?2)
             AND json LIKE '%\"said\":{\"by\":\"me\"%' ORDER BY rev DESC",
        )?;
        for it in messages.query_map(rusqlite::params![key, after], column::<Item>)? {
            if let Item { id, body: Body::Said(Said { by: Who::Me, text, .. }), .. } = it?
                && begins(&text, draft)
                && !self.kept::<bool>(KEEP_DRAFT, id.0)?.unwrap_or(false)
            {
                return Ok(true);
            }
        }
        Ok(false)
    }

    /// What the person said in a thread, the last first, and at most a hundred: the message, its place and its words.
    pub fn mine(&self, thing: ThingId) -> Result<Vec<(ItemId, u64, String)>> {
        self.mine_after(thing, 0)
    }

    /// Of those last hundred, only the ones newer than this draft.
    pub fn mine_after(&self, thing: ThingId, after: Rev) -> Result<Vec<(ItemId, u64, String)>> {
        let Some(key) = key(&self.db, thing.0)? else { return Ok(vec![]) };
        let mut last = self.db.prepare_cached(
            "SELECT json, sent_rev FROM message_sends
             WHERE key > ? AND key < ? AND json LIKE '%\"said\":{\"by\":\"me\"%' ORDER BY key DESC LIMIT 100",
        )?;
        let mut mine = vec![];
        let range = [key * PLACES, (key + 1) * PLACES];
        let messages = last.query_map(range, |r| Ok((column::<Item>(r)?, r.get::<_, Option<Rev>>(1)?)))?;
        for it in messages {
            let (item, first) = it?;
            if let Item { id, n, body: Body::Said(Said { by: Who::Me, text, .. }), .. } = item
                && (after == 0 || first.is_some_and(|rev| rev > after))
            {
                mine.push((id, n, text));
            }
        }
        Ok(mine)
    }

    /// An act whose answer has arrived and that nobody will ever ask for again. Somebody who types would leave
    /// thousands of them.
    pub fn forget_act(&mut self, id: ActId) -> Result<()> {
        self.db.prepare_cached("DELETE FROM acts WHERE id = ?")?.execute([id.0])?;
        Ok(())
    }
}
