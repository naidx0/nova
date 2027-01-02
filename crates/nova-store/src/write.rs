use crate::{Growing, LONG, News, PLACES, Result, SHORT, column, json, no, streams};
use nova_model::{
    AskState, Body, CallState, Decision, Gone, InRow, Item, ItemId, Kind, Ms, NoCode, Rev, RoomId, Row, RunId, Sent,
    Thing, ThingId, Workspace, WorkspaceId, of_account,
};
use rusqlite::{Connection, OptionalExtension, Params, Transaction, params};
use serde::de::DeserializeOwned;
use std::collections::HashMap;
use uuid::Uuid;

/// Where something lies that nobody sees yet: `Write::begin_old`.
#[derive(Clone, Copy, Debug)]
pub struct Coming(i64);

/// One write in progress. What it reads is what is there now, with its own changes and the words still in memory.
pub struct Write<'a> {
    pub(crate) db: Transaction<'a>,
    pub(crate) growing: &'a HashMap<ItemId, Growing>,
    pub(crate) news: News,
    /// So many letters more wait for the index.
    pub(crate) left: usize,
    pub now: Ms,
}

/// The turn that runs in a thread.
#[derive(Clone, Debug)]
pub struct Turn {
    pub run: RunId,
    pub agent: String,
    pub at: Ms,
}

/// The agent that answers in a thread, whatever its account and its model.
fn usual(it: &Thing) -> Option<&str> {
    if let Kind::Thread { pick: Some(pick) } = &it.kind { Some(of_account(&pick.agent).0) } else { None }
}

/// What a step of clearing away takes, whichever is reached first: items, bytes, pages of the index.
const ITEMS: usize = 50;
const BYTES: i64 = 512 << 10;
const PAGES: i64 = 16;
/// So few items are cleared in one go before the index has its turn.
const PART: i64 = 5_000;

/// What is gone stays gone: nothing is written into it by any way.
pub(crate) fn missing<T>() -> Result<T> {
    Err(no(NoCode::Missing, "This no longer exists.").into())
}

impl Write<'_> {
    /// Anything with this id, also what is gone.
    pub fn row(&self, id: Uuid) -> Result<Option<Row>> {
        let mut row = self.db.prepare_cached("SELECT json FROM rows WHERE id = ?")?;
        Ok(row.query_row([id], column).optional()?)
    }

    pub(crate) fn one<T: InRow + DeserializeOwned>(&self, id: Uuid) -> Result<Option<T>> {
        let mut row = self.db.prepare_cached("SELECT json FROM rows WHERE id = ?")?;
        Ok(row.query_row([id], out).optional()?.flatten())
    }

    /// What this finds of one kind.
    pub(crate) fn found<T: InRow + DeserializeOwned>(&self, sql: &str, by: impl Params) -> Result<Vec<T>> {
        let mut all = self.db.prepare_cached(sql)?;
        let all = all.query_map(by, out)?.filter_map(rusqlite::Result::transpose).collect::<rusqlite::Result<_>>()?;
        Ok(all)
    }

    /// All of one kind. With these words SQLite takes the small index that `schema.sql` has for some of them.
    pub(crate) fn all<T: InRow + DeserializeOwned>(&self) -> Result<Vec<T>> {
        let kind = T::NAME;
        self.found(&format!("SELECT json FROM rows WHERE json >= '{{\"{kind}\"' AND json < '{{\"{kind}#'"), [])
    }

    pub fn thing(&self, id: ThingId) -> Result<Option<Thing>> {
        self.one(id.0)
    }

    pub fn workspace(&self, id: WorkspaceId) -> Result<Option<Workspace>> {
        self.one(id.0)
    }

    pub fn put_thing(&mut self, thing: Thing) -> Result<()> {
        let before = self.thing(thing.id)?;
        self.put_over(before, thing)
    }

    fn put_over(&mut self, before: Option<Thing>, mut thing: Thing) -> Result<()> {
        // The days of a plan are no work.
        let stands = if thing.waits_for_plan() { nova_model::Mark::Seen } else { thing.mark };
        thing.times.note(&stands, self.now);
        thing.was_settled(before.as_ref(), self.now);
        thing.moment = thing.moment.max(thing.spoke).max(before.as_ref().and_then(|it| it.moment));
        // Both are said only of one that works, whoever ends that.
        thing.waits &= matches!(thing.mark, nova_model::Mark::Working { .. });
        thing.lacks = thing.lacks.filter(|_| thing.waits);
        thing.did = thing.did.filter(|_| matches!(thing.mark, nova_model::Mark::Working { .. }) && !thing.waits);
        // Of one that works elsewhere that computer counts. A new one has a number before it works, so that a window can say
        // which one comes with its first message.
        let begins = match &before {
            Some(it) => thing.busy() && !it.busy() && it.task == thing.task,
            None => thing.is_thread() && thing.task == 0,
        };
        if begins && thing.on.is_none() {
            thing.next_task();
        }
        // Windows only hear of what is different.
        if let Some(before) = &before {
            thing.rev = before.rev;
            if *before == thing {
                return Ok(());
            }
        }
        thing.rev = self.news.rev;
        let (id, name, workspace) = (thing.id, thing.name.clone(), thing.workspace);
        let other = before.as_ref().is_some_and(|b| usual(b) != usual(&thing));
        self.put(id.0, Row::Thing(thing))?;
        // Who else is in it can call the one that answers now, and hears of it with the room.
        if other
            && let Some(Row::Room(room)) = self.row(RoomId::of(id).0)?
            && !room.alone()
        {
            self.put_room(room)?;
        }
        if before.as_ref().is_some_and(|b| b.workspace != workspace) {
            self.news.moved.push((id, workspace));
        }
        if before.is_none_or(|b| b.name != name) {
            let key = key(&self.db, id.0)?.unwrap_or_default() * PLACES;
            index(&self.db, key, &name)?;
        }
        Ok(())
    }

    /// Nothing happens to one that is gone.
    pub fn change_thing(&mut self, id: ThingId, change: impl FnOnce(&mut Thing)) -> Result<()> {
        let Some(before) = self.thing(id)? else { return Ok(()) };
        let mut thing = before.clone();
        change(&mut thing);
        self.put_over(Some(before), thing)
    }

    /// It asks the person something. In a list whoever it helps says so, so that is a moment there too.
    fn asks(&mut self, thing: ThingId) -> Result<()> {
        let (mut next, mut seen) = (Some(thing), vec![]);
        while let Some(it) = next.take().filter(|id| !seen.contains(id)).map_or(Ok(None), |id| self.thing(id))? {
            seen.push(it.id);
            next = it.from;
            self.put_thing(Thing { moment: it.moment.max(Some(self.now)), ..it })?;
        }
        Ok(())
    }

    pub fn put_workspace(&mut self, mut space: Workspace) -> Result<()> {
        space.rev = self.news.rev;
        self.put(space.id.0, Row::Workspace(space))
    }

    pub fn put_decision(&mut self, mut decision: Decision) -> Result<()> {
        decision.rev = self.news.rev;
        self.put(decision.id.0, Row::Decision(decision))
    }

    pub(crate) fn put(&mut self, id: Uuid, row: Row) -> Result<()> {
        let done = self
            .db
            .prepare_cached(
                "INSERT INTO rows (id, rev, json) VALUES (?1, ?2, ?3)
                 ON CONFLICT (id) DO UPDATE SET rev = ?2, json = ?3 WHERE json NOT LIKE '{\"gone\"%'",
            )?
            .execute(params![id, self.news.rev, json(&row)])?;
        if done == 0 {
            return missing();
        }
        self.news.rows.push(row);
        Ok(())
    }

    /// For good, with everything in it, and at once for everybody. `Store::clear` does the rest.
    pub fn delete_thing(&mut self, thing: ThingId) -> Result<()> {
        let Some(key) = key(&self.db, thing.0)? else { return Ok(()) };
        self.db.execute("DELETE FROM words WHERE rowid = ?", [key * PLACES])?;
        self.db.execute("DELETE FROM words_wait WHERE key BETWEEN ? AND ?", [key * PLACES, (key + 1) * PLACES - 1])?;
        for of in ["turns", "talks", "leftovers", "renamed", "waits", "chains", "sources"] {
            self.db.execute(&format!("DELETE FROM {of} WHERE thing = ?"), [thing.0])?;
        }
        // Seek once per kind in the (kind, id) key. Leave item records alone even when ids coincide.
        let of_items = vec!["?"; crate::OF_ITEMS.len()].join(", ");
        self.db.execute(
            &format!(
                "WITH RECURSIVE kinds(kind) AS (
                    SELECT min(kind) FROM kept
                    UNION ALL
                    SELECT (SELECT min(kind) FROM kept WHERE kind > kinds.kind) FROM kinds WHERE kind IS NOT NULL
                 )
                 DELETE FROM kept WHERE kind IN (SELECT kind FROM kinds WHERE kind NOT IN ({of_items})) AND id = ?"
            ),
            rusqlite::params_from_iter(
                crate::OF_ITEMS.iter().map(|it| it as &dyn rusqlite::ToSql).chain([&thing.0 as &dyn rusqlite::ToSql]),
            ),
        )?;
        self.unshow(thing)?;
        self.db.execute("INSERT INTO clearing VALUES (?, 0)", [key])?;
        self.put(thing.0, Row::Gone(Gone::Thing(thing)))?;
        self.db.execute("UPDATE rows SET key = (SELECT max(key) + 1 FROM rows) WHERE key = ?", [key])?;
        Ok(())
    }

    /// All that was said in a thing that stays. Its talk comes anew.
    pub fn forget_items(&mut self, thing: ThingId) -> Result<()> {
        let Some(key) = key(&self.db, thing.0)? else { return Ok(()) };
        let range = [key * PLACES, (key + 1) * PLACES - 1];
        let ids = self
            .db
            .prepare_cached("SELECT id FROM items WHERE key BETWEEN ? AND ?")?
            .query_map(range, |r| r.get(0))?
            .collect::<rusqlite::Result<_>>()?;
        self.drop_items(range, ids)?;
        self.news.items.retain(|it| it.thing != thing);
        Ok(())
    }

    /// The next few items of a thing that is gone, and their words. Half of what is left is one part, then the index has
    /// its turn: passing over dead words is work that it does not count, so there may never be more of them than of
    /// others.
    pub(crate) fn clear_items(&mut self, key: i64, until: i64) -> Result<()> {
        // Two reads: asked for both at once, SQLite walks through all of them.
        let first = "SELECT (SELECT min(key) FROM items WHERE key >= ?1 AND key < ?2),
                            (SELECT max(key) FROM items WHERE key >= ?1 AND key < ?2)";
        let range = [key * PLACES, (key + 1) * PLACES];
        let ends = self.db.prepare_cached(first)?.query_row(range, |r| Ok((r.get(0)?, r.get(1)?)))?;
        let (Some(first), Some(last)): (Option<i64>, Option<i64>) = ends else {
            return self.part_done(key, true);
        };
        let new = until < first;
        let until = if !new {
            until
        } else if last - first > PART {
            first + (last - first) / 2
        } else {
            last
        };
        let mut end = until;
        let mut ids = Vec::with_capacity(ITEMS);
        {
            let sql = "SELECT key, octet_length(json), id FROM items WHERE key BETWEEN ? AND ? ORDER BY key";
            let mut items = self.db.prepare_cached(sql)?;
            let mut items = items.query([first, until])?;
            let mut size = 0;
            while let Some(item) = items.next()? {
                ids.push(item.get::<_, Uuid>(2)?);
                size += item.get::<_, i64>(1)?;
                if ids.len() == ITEMS || size > BYTES {
                    end = item.get(0)?;
                    break;
                }
            }
        }
        self.drop_items([first, end], ids)?;
        if new {
            self.db.execute("UPDATE clearing SET until = ? WHERE key = ?", [until, key])?;
        }
        if end == until { self.part_done(key, end == last) } else { Ok(()) }
    }

    /// These items with all that is kept beside them.
    fn drop_items(&mut self, range: [i64; 2], ids: Vec<Uuid>) -> Result<()> {
        self.db.prepare_cached("DELETE FROM words WHERE rowid BETWEEN ? AND ?")?.execute(range)?;
        self.db.prepare_cached("DELETE FROM words_wait WHERE key BETWEEN ? AND ?")?.execute(range)?;
        self.db.prepare_cached("DELETE FROM message_revs WHERE item BETWEEN ? AND ?")?.execute(range)?;
        self.db.prepare_cached("DELETE FROM ends WHERE item BETWEEN ? AND ?")?.execute(range)?;
        {
            // A set of ids can make SQLite scan every kept row of either kind.
            let mut delete = self.db.prepare_cached("DELETE FROM kept WHERE kind = ? AND id = ?")?;
            for id in ids {
                for kind in crate::OF_ITEMS {
                    delete.execute(params![kind, id])?;
                }
            }
        }
        self.db.prepare_cached("DELETE FROM items WHERE key BETWEEN ? AND ?")?.execute(range)?;
        Ok(())
    }

    /// Then it is the turn of the index.
    fn part_done(&mut self, key: i64, last: bool) -> Result<()> {
        if last {
            self.db.execute("DELETE FROM clearing WHERE key = ?", [key])?;
        }
        self.db.execute("INSERT OR IGNORE INTO clearing VALUES (0, 0)", [])?;
        Ok(())
    }

    /// The index only notes what was deleted. The words themselves go when its parts are put together. True when this was
    /// done and nothing else is to be cleared away.
    pub(crate) fn clear_index(&mut self, begun: bool) -> Result<bool> {
        // Below zero asks for the whole index, above it only goes on with that.
        if self.merge(if begun { PAGES } else { -PAGES })? {
            self.db.execute("UPDATE clearing SET until = 1 WHERE key = 0", [])?;
            return Ok(false);
        }
        let more = "SELECT count(*) FROM clearing WHERE key > 0 AND until >= 0";
        let more: bool = self.db.query_row(more, [], |r| r.get(0))?;
        if more {
            self.db.execute("DELETE FROM clearing WHERE key = 0", [])?;
        }
        Ok(!more)
    }

    /// False when there was nothing left to do.
    fn merge(&mut self, pages: i64) -> Result<bool> {
        let before = self.db.total_changes();
        self.db.prepare_cached("INSERT INTO words (words, rank) VALUES ('merge', ?)")?.execute([pages])?;
        Ok(self.db.total_changes() - before >= 2)
    }

    pub fn item(&self, id: ItemId) -> Result<Option<Item>> {
        let sql = "SELECT items.json FROM items JOIN rows ON rows.key = items.key >> 32 WHERE items.id = ?";
        let mut item = self.db.prepare_cached(sql)?;
        Ok(item.query_row([id.0], column).optional()?.map(|item| self.whole(item)))
    }

    /// Puts something new at the end of a thread, which must be there.
    pub fn add(&mut self, thing: ThingId, id: ItemId, run: Option<RunId>, body: Body) -> Result<Item> {
        if matches!(&body, Body::Ask(ask) if ask.state == nova_model::AskState::Open) {
            self.asks(thing)?;
        }
        let n = self.last(thing)? + 1;
        let item = Item { id, thing, n, rev: self.news.rev, at: self.now, run, stands: None, body };
        self.put_item(item.clone())?;
        Ok(item)
    }

    /// Keeps an item, new or changed. Its place never changes.
    pub fn put_item(&mut self, mut item: Item) -> Result<()> {
        item.rev = self.news.rev;
        self.keep_item(&item)?;
        self.news.items.retain(|i| i.id != item.id);
        self.news.items.push(item);
        Ok(())
    }

    /// A place for what was said before a thread comes here. All of it can be much, so it lies there part by part before
    /// anybody sees it. Until `take_old` it counts as something to clear away: whatever ends this engine leaves nothing.
    pub fn begin_old(&mut self) -> Result<Coming> {
        let id = Uuid::now_v7();
        let sql = "INSERT INTO rows (id, rev, json) VALUES (?, ?, ?)";
        self.db.execute(sql, params![id, self.news.rev, json(&Row::Gone(Gone::Thing(ThingId(id))))])?;
        let place = self.db.last_insert_rowid();
        self.db.execute("INSERT INTO clearing VALUES (?, ?)", [place, crate::COMES])?;
        Ok(Coming(place))
    }

    /// No window is told of it: whoever opens the thread asks for it page by page.
    pub fn put_old(&mut self, to: Coming, thing: ThingId, n: u64, at: Ms, body: Body) -> Result<ItemId> {
        let id = ItemId::new();
        let item = Item { id, thing, n, rev: self.news.rev, at, body, run: None, stands: None };
        self.save(to.0 * PLACES + n as i64, &item)?;
        Ok(id)
    }

    /// The same with one that stands so in another thread: it keeps its id, its place and its turn.
    pub fn copy_old(&mut self, to: Coming, item: Item) -> Result<()> {
        let key = to.0 * PLACES + item.n as i64;
        self.save(key, &Item { rev: self.news.rev, ..item })
    }

    /// This thread is there, new and empty, and gets all of it at once.
    pub fn take_old(&mut self, from: Coming, thing: ThingId) -> Result<()> {
        let (Some(new), Some(it)) = (key(&self.db, thing.0)?, self.thing(thing)?) else { return missing() };
        let ours = "DELETE FROM clearing WHERE key = ? AND until = ?";
        if self.db.execute(ours, [from.0, crate::COMES])? == 0 {
            return missing();
        }
        self.db.execute("DELETE FROM words WHERE rowid = ?", [new * PLACES])?;
        self.db.execute("DELETE FROM rows WHERE key = ?", [from.0])?;
        self.db.execute("UPDATE rows SET key = ? WHERE key = ?", [from.0, new])?;
        index(&self.db, from.0 * PLACES, &it.name)
    }

    /// Nobody takes it any more. True when there is something to clear away.
    pub fn leave_old(&mut self, from: Coming) -> Result<bool> {
        let sql = "UPDATE clearing SET until = 0 WHERE key = ? AND until = ?";
        Ok(self.db.execute(sql, [from.0, crate::COMES])? > 0)
    }

    fn keep_item(&mut self, item: &Item) -> Result<()> {
        let key = save(&self.db, item)?;
        match looked_for(&item.body) {
            Some(text) if text.len() >= LONG => {
                self.db.prepare_cached("DELETE FROM words_wait WHERE key = ?")?.execute([key])?;
                index(&self.db, key, text)?;
            }
            Some(text) => {
                let more =
                    "INSERT INTO words_wait VALUES (?1, ?2) ON CONFLICT (key) DO UPDATE SET text = ?2 WHERE text != ?2";
                self.left += self.db.prepare_cached(more)?.execute(params![key, text])? * text.len().max(SHORT);
            }
            None => {}
        }
        Ok(())
    }

    fn save(&self, key: i64, item: &Item) -> Result<()> {
        save_at(&self.db, key, item)?;
        looked_for(&item.body).map_or(Ok(()), |text| index(&self.db, key, text))
    }

    /// Some of what `Finder::ends_left` found.
    pub fn add_ends(&mut self, ends: &[(i64, Ms)]) -> Result<()> {
        // What was deleted meanwhile stays away.
        let sql = "INSERT OR IGNORE INTO ends SELECT key, ?2 FROM items WHERE key = ?1";
        let mut add = self.db.prepare_cached(sql)?;
        ends.iter().try_for_each(|(item, at)| add.execute([item, at]).map(drop))?;
        Ok(())
    }

    /// All of them are there now.
    pub fn no_ends_left(&mut self) -> Result<()> {
        self.db.execute("DELETE FROM ends_left", [])?;
        Ok(())
    }

    /// The place of the newest item, 0 when there is none.
    pub fn last(&self, thing: ThingId) -> Result<u64> {
        let Some(key) = key(&self.db, thing.0)? else { return Ok(0) };
        let mut last = self.db.prepare_cached("SELECT max(key) FROM items WHERE key > ? AND key < ?")?;
        let last: Option<i64> = last.query_row([key * PLACES, (key + 1) * PLACES], |r| r.get(0))?;
        Ok(last.map_or(0, |k| (k % PLACES) as u64))
    }

    /// The newest `count` items after place `after`, newest first.
    pub fn newest(&self, thing: ThingId, after: u64, count: u32) -> Result<Vec<Item>> {
        self.newest_before(thing, after, u64::MAX, count)
    }

    /// The same of those before a place.
    pub fn newest_before(&self, thing: ThingId, after: u64, before: u64, count: u32) -> Result<Vec<Item>> {
        let Some(key) = key(&self.db, thing.0)? else { return Ok(vec![]) };
        let sql = "SELECT json FROM items WHERE key > ? AND key < ? ORDER BY key DESC LIMIT ?";
        let before = before.min(PLACES as u64) as i64;
        self.items(sql, [key * PLACES + after as i64, key * PLACES + before, i64::from(count)])
    }

    /// The newest of those between two places that begin as this one is written in the file, say `ask`, newest first.
    pub fn newest_of(&self, thing: ThingId, (after, before): (u64, u64), body: &str, count: u32) -> Result<Vec<Item>> {
        let Some(key) = key(&self.db, thing.0)? else { return Ok(vec![]) };
        // What somebody says there has other quotes.
        let sql = "SELECT json FROM items WHERE key > ? AND key < ? AND instr(json, ?) ORDER BY key DESC LIMIT ?";
        let before = before.min(PLACES as u64) as i64;
        let from = key * PLACES;
        self.items(sql, params![from + after as i64, from + before, format!("\"body\":{{\"{body}\":"), count])
    }

    /// Those that changed after this change, wherever they stand, newest first. Words that are not in their row yet are no
    /// change to it: see `ahead`.
    pub fn changed(&self, thing: ThingId, since: Rev) -> Result<Vec<Item>> {
        let Some(key) = key(&self.db, thing.0)? else { return Ok(vec![]) };
        let sql = "SELECT json FROM items WHERE key >> 32 = ? AND rev > ? ORDER BY key DESC";
        self.items(sql, params![key, since])
    }

    /// Those that stream and have words that are not in their row yet.
    pub fn ahead(&self, thing: ThingId) -> impl Iterator<Item = &Item> {
        self.growing.values().filter(move |it| it.item.thing == thing && it.is_ahead()).map(|it| &it.item)
    }

    /// The last change that is in the file. What comes later has a higher one.
    pub fn rev(&self) -> Rev {
        self.news.rev - 1
    }

    /// The first `count` items, oldest first.
    pub fn oldest(&self, thing: ThingId, count: u32) -> Result<Vec<Item>> {
        let Some(key) = key(&self.db, thing.0)? else { return Ok(vec![]) };
        let sql = "SELECT json FROM items WHERE key > ? AND key < ? ORDER BY key LIMIT ?";
        self.items(sql, [key * PLACES, (key + 1) * PLACES, i64::from(count)])
    }

    pub(crate) fn items(&self, sql: &str, by: impl Params) -> Result<Vec<Item>> {
        let mut all = self.db.prepare_cached(sql)?;
        all.query_map(by, column)?.map(|item| Ok(self.whole(item?))).collect()
    }

    /// What is still to come to an end in a thread, oldest first.
    pub fn unfinished(&self, thing: ThingId) -> Result<Vec<Item>> {
        let Some(key) = key(&self.db, thing.0)? else { return Ok(vec![]) };
        let sql = "SELECT json FROM items WHERE open = 1 AND key > ? AND key < ? ORDER BY key";
        self.items(sql, [key * PLACES, (key + 1) * PLACES])
    }

    /// Threads with a turn or with something unfinished: where a host that starts has to look.
    pub fn busy(&self) -> Result<Vec<ThingId>> {
        let sql = "SELECT id FROM rows WHERE key IN (SELECT key >> 32 FROM items WHERE open = 1)
                   UNION SELECT thing FROM turns UNION SELECT thing FROM leftovers";
        Ok(self.db.prepare(sql)?.query_map([], |r| r.get(0).map(ThingId))?.collect::<rusqlite::Result<_>>()?)
    }

    /// A turn keeps the full agent key it claimed, even after the person switches accounts.
    pub fn running_with(&self, agent: &str) -> Result<bool> {
        Ok(self.db.prepare_cached("SELECT 1 FROM turns WHERE agent = ?")?.exists([agent])?)
    }

    pub fn turn(&self, thing: ThingId) -> Result<Option<Turn>> {
        let mut turn = self.db.prepare_cached("SELECT run, agent, at FROM turns WHERE thing = ?")?;
        Ok(turn
            .query_row([thing.0], |r| Ok(Turn { run: RunId(r.get(0)?), agent: r.get(1)?, at: r.get(2)? }))
            .optional()?)
    }

    pub fn set_turn(&mut self, thing: ThingId, turn: Option<&Turn>) -> Result<()> {
        let Some(t) = turn else { return self.of(thing, "DELETE FROM turns WHERE thing = ?") };
        self.there(thing)?;
        self.db
            .execute("INSERT OR REPLACE INTO turns VALUES (?, ?, ?, ?)", params![thing.0, t.run.0, t.agent, t.at])?;
        Ok(())
    }

    /// Whether a person gave it its name.
    pub fn renamed(&self, thing: ThingId) -> Result<bool> {
        Ok(self.db.prepare_cached("SELECT 1 FROM renamed WHERE thing = ?")?.exists([thing.0])?)
    }

    pub fn set_renamed(&mut self, thing: ThingId) -> Result<()> {
        self.there(thing)?;
        self.of(thing, "INSERT OR IGNORE INTO renamed VALUES (?)")
    }

    /// Whether the agent left something running in this thread.
    pub fn left(&self, thing: ThingId) -> Result<bool> {
        Ok(self.db.prepare_cached("SELECT 1 FROM leftovers WHERE thing = ?")?.exists([thing.0])?)
    }

    pub fn set_left(&mut self, thing: ThingId, left: bool) -> Result<()> {
        if !left {
            return self.of(thing, "DELETE FROM leftovers WHERE thing = ?");
        }
        self.there(thing)?;
        self.of(thing, "INSERT OR IGNORE INTO leftovers VALUES (?)")
    }

    /// Something short about one thing.
    pub(crate) fn of(&self, thing: ThingId, sql: &str) -> Result<()> {
        self.db.prepare_cached(sql)?.execute([thing.0])?;
        Ok(())
    }

    fn there(&self, thing: ThingId) -> Result<()> {
        if key(&self.db, thing.0)?.is_some() { Ok(()) } else { missing() }
    }

    /// How this agent finds its talk about the thread again, and the last place it knows of.
    pub fn talk(&self, thing: ThingId, agent: &str) -> Result<(Option<String>, u64)> {
        let mut talk = self.db.prepare_cached("SELECT resume, n FROM talks WHERE thing = ? AND agent = ?")?;
        let talk = talk.query_row(params![thing.0, agent], |r| Ok((r.get(0)?, r.get(1)?))).optional()?;
        Ok(talk.unwrap_or_default())
    }

    pub fn set_talk(&mut self, thing: ThingId, agent: &str, resume: Option<&str>, n: u64) -> Result<()> {
        self.there(thing)?;
        let sql = "INSERT OR REPLACE INTO talks VALUES (?, ?, ?, ?)";
        self.db.prepare_cached(sql)?.execute(params![thing.0, agent, resume, n])?;
        Ok(())
    }

    /// Names that `Logs::old_names` found out.
    pub fn add_names(&mut self, names: &HashMap<String, Uuid>) -> Result<()> {
        let mut add = self.db.prepare_cached("INSERT OR IGNORE INTO sessions VALUES (?, ?)")?;
        names.iter().try_for_each(|(name, thing)| add.execute(params![name, thing]).map(drop))?;
        Ok(())
    }

    /// An item from the file, with the words that are only in memory so far.
    fn whole(&self, item: Item) -> Item {
        match self.growing.get(&item.id) {
            Some(g) if !self.news.items.iter().any(|i| i.id == item.id) => g.item.clone(),
            _ => item,
        }
    }
}

/// The number a workspace, thing or decision has in the file, unless it is gone.
pub(crate) fn key(db: &Connection, id: Uuid) -> Result<Option<i64>> {
    Ok(db
        .prepare_cached("SELECT key FROM rows WHERE id = ? AND json NOT LIKE '{\"gone\"%'")?
        .query_row([id], |r| r.get(0))
        .optional()?)
}

pub(crate) fn save(db: &Connection, item: &Item) -> Result<i64> {
    let Some(thing) = key(db, item.thing.0)? else { return missing() };
    save_at(db, thing * PLACES + item.n as i64, item)
}

fn save_at(db: &Connection, key: i64, item: &Item) -> Result<i64> {
    if matches!(&item.body, Body::Said(said) if said.by == nova_model::Who::Me) {
        db.prepare_cached("INSERT OR IGNORE INTO message_revs SELECT key, sent_rev FROM message_sends WHERE key = ?")?
            .execute([key])?;
    }
    let open = match &item.body {
        Body::Said(said) => matches!(said.sent, Sent::Waiting | Sent::Starting),
        Body::Call(call) => call.state == CallState::Running,
        Body::Ask(ask) => ask.state == AskState::Open,
        body => streams(body).is_some(),
    };
    let json = json(item);
    // Who sets `open` has SQLite write its index, too, also when it is the same.
    let mut same = db.prepare_cached("UPDATE items SET rev = ?2, json = ?3 WHERE key = ?1 AND open = ?4")?;
    if same.execute(params![key, item.rev, json, open])? == 0 {
        db.prepare_cached(
            "INSERT INTO items VALUES (?1, ?2, ?3, ?4, ?5)
             ON CONFLICT (key) DO UPDATE SET rev = ?3, open = ?4, json = ?5",
        )?
        .execute(params![key, item.id.0, item.rev, open, json])?;
    }
    Ok(key)
}

/// What the first column holds, when it is of this kind. A row can be one of a later version, and for that serde first puts all of it
/// into a form between, which takes as long again. What is of this kind is read as that at once.
fn out<T: InRow + DeserializeOwned>(row: &rusqlite::Row) -> rusqlite::Result<Option<T>> {
    let json = row.get_ref(0)?.as_str()?;
    let it = json.strip_prefix("{\"").and_then(|it| it.strip_prefix(T::NAME)?.strip_prefix("\":")?.strip_suffix('}'));
    match it.and_then(|it| serde_json::from_str(it).ok()) {
        Some(it) => Ok(Some(it)),
        None => column::<Row>(row).map(T::out),
    }
}

/// The words of a message and of an answer that is whole.
fn looked_for(body: &Body) -> Option<&str> {
    match body {
        Body::Said(said) => Some(nova_model::own_words(&said.text)),
        Body::Words { text, done: true } => Some(text),
        _ => None,
    }
}

fn index(db: &Connection, key: i64, text: &str) -> Result<()> {
    db.prepare_cached("INSERT OR REPLACE INTO words (rowid, text) VALUES (?, ?)")?.execute(params![key, text])?;
    Ok(())
}
