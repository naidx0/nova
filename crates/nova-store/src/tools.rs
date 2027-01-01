//! What the tools for agents keep and look up: who waits for whom, and who started whom.

use crate::{Finder, Growing, Result, Store, Write, column, streams};
use nova_model::{Body, Decision, Did, InRow, ItemId, Mark, Row, Thing, ThingId, Workspace, tools};
use rusqlite::{OptionalExtension, params, params_from_iter};
use uuid::Uuid;

/// The index of `schema.sql` has them in this order, and nothing of a session.
const OPEN: &str = "SELECT json FROM rows WHERE json >= '{\"decision\"' AND json < '{\"decision#' AND json_extract(json, '$.decision.state') = 'open' ORDER BY rev";

/// Something that a thread waits for. See `schema.sql`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Wait {
    /// The message that the other thread works on, or the question.
    pub id: ItemId,
    pub thing: ThingId,
    pub upon: Option<ThingId>,
    pub held: bool,
    pub answer: Option<String>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Chain {
    pub by: Option<ThingId>,
    pub depth: u32,
    pub hops: u32,
}

fn wait(row: &rusqlite::Row) -> rusqlite::Result<Wait> {
    let upon: Option<Uuid> = row.get(2)?;
    Ok(Wait {
        id: ItemId(row.get(0)?),
        thing: ThingId(row.get(1)?),
        upon: upon.map(ThingId),
        held: row.get(3)?,
        answer: row.get(4)?,
    })
}

impl Write<'_> {
    pub fn put_wait(&mut self, wait: &Wait) -> Result<()> {
        let Wait { id, thing, upon, held, answer } = wait;
        let sql = "INSERT OR REPLACE INTO waits VALUES (?, ?, ?, ?, ?)";
        self.db.prepare_cached(sql)?.execute(params![id.0, thing.0, upon.map(|u| u.0), held, answer])?;
        Ok(())
    }

    pub fn end_wait(&mut self, id: ItemId) -> Result<()> {
        self.db.prepare_cached("DELETE FROM waits WHERE id = ?")?.execute([id.0])?;
        // The step that sent it says so: an answer that went into the call is no message that could.
        if let Some(mut item) = self.item(crate::step_of(id))?
            && let Body::Did(Did { said: Some(said), .. }) = &mut item.body
            && said.waits
        {
            said.waits = false;
            self.put_item(item)?;
        }
        Ok(())
    }

    pub fn wait(&self, id: ItemId) -> Result<Option<Wait>> {
        let mut one = self.db.prepare_cached("SELECT * FROM waits WHERE id = ?")?;
        Ok(one.query_row([id.0], wait).optional()?)
    }

    fn waits(&self, sql: &str, of: &[Uuid]) -> Result<Vec<Wait>> {
        let mut all = self.db.prepare_cached(sql)?;
        Ok(all.query_map(params_from_iter(of), wait)?.collect::<rusqlite::Result<_>>()?)
    }

    /// What this thread waits for, oldest first.
    pub fn waits_of(&self, thing: ThingId) -> Result<Vec<Wait>> {
        self.waits("SELECT * FROM waits WHERE thing = ? ORDER BY id", &[thing.0])
    }

    /// An unanswered helper call that will deliver by message.
    pub fn awaits_helper(&self, thing: ThingId) -> Result<bool> {
        let sql = "SELECT 1 FROM waits WHERE thing = ? AND upon IS NOT NULL AND held = 0 AND answer IS NULL";
        Ok(self.db.prepare_cached(sql)?.exists([thing.0])?)
    }

    /// Who waits for this thread.
    pub fn waits_upon(&self, thing: ThingId) -> Result<Vec<Wait>> {
        self.waits("SELECT * FROM waits WHERE upon = ? ORDER BY id", &[thing.0])
    }

    pub fn all_waits(&self) -> Result<Vec<Wait>> {
        self.waits("SELECT * FROM waits ORDER BY id", &[])
    }

    pub fn chain(&self, thing: ThingId) -> Result<Chain> {
        let mut one = self.db.prepare_cached("SELECT by, depth, hops FROM chains WHERE thing = ?")?;
        let chain = one.query_row([thing.0], |r| {
            let by: Option<Uuid> = r.get(0)?;
            Ok(Chain { by: by.map(ThingId), depth: r.get(1)?, hops: r.get(2)? })
        });
        Ok(chain.optional()?.unwrap_or_default())
    }

    pub fn set_chain(&mut self, thing: ThingId, chain: Chain) -> Result<()> {
        let Chain { by, depth, hops } = chain;
        let sql = "INSERT OR REPLACE INTO chains VALUES (?, ?, ?, ?)";
        self.db.prepare_cached(sql)?.execute(params![thing.0, by.map(|b| b.0), depth, hops])?;
        Ok(())
    }

    /// Threads that this one started and that still work.
    pub fn at_work_for(&self, thing: ThingId) -> Result<usize> {
        let sql = "SELECT rows.json FROM chains JOIN rows ON rows.id = chains.thing WHERE chains.by = ?";
        Ok(self.found::<Thing>(sql, [thing.0])?.iter().filter(|it| it.busy()).count())
    }

    /// Everything whose id ends like this.
    pub fn ending(&self, end: &str) -> Result<Vec<Row>> {
        let Some(end) = tools::end_of(end) else { return Ok(vec![]) };
        let sql = "SELECT json FROM rows WHERE id IN (SELECT id FROM rows WHERE hex(id) LIKE '%' || ?)
                   AND json NOT LIKE '{\"gone\"%'";
        let mut all = self.db.prepare_cached(sql)?;
        Ok(all.query_map([end], column)?.collect::<rusqlite::Result<_>>()?)
    }

    /// Every thing with this name, whatever its case.
    pub fn named(&self, name: &str) -> Result<Vec<Thing>> {
        let sql = "SELECT json FROM rows WHERE json LIKE '{\"thing\"%' AND lower(json_extract(json, '$.thing.name')) = lower(?)";
        self.found(sql, [name.trim()])
    }

    /// The pages at this very address.
    pub fn pages_at(&self, url: &str) -> Result<Vec<Thing>> {
        let sql =
            "SELECT json FROM rows WHERE json LIKE '{\"thing\"%' AND json_extract(json, '$.thing.kind.page.url') = ?";
        self.found(sql, [url])
    }

    /// The things whose file lay there once.
    pub fn once_at(&self, path: &str) -> Result<Vec<Thing>> {
        let sql = "SELECT json FROM rows WHERE json LIKE '{\"thing\"%'
                   AND EXISTS (SELECT 1 FROM json_each(rows.json, '$.thing.before') WHERE value = ?)";
        self.found(sql, [path])
    }

    /// Whether a talk has one of these words anywhere where a turn runs, or is about to because a message waits there.
    pub fn at_work_on(&self, words: &[&str]) -> Result<bool> {
        let says = |it: &Growing| streams(&it.item.body).is_some_and(|it| words.iter().any(|word| it.contains(word)));
        // Of what streams not all is in its row yet.
        if self.growing.values().any(says) {
            return Ok(true);
        }
        let sql = "SELECT 1 FROM rows JOIN items ON items.key >> 32 = rows.key
                   WHERE (rows.id IN (SELECT thing FROM turns) OR rows.key IN (SELECT key >> 32 FROM items WHERE open = 1))
                   AND EXISTS (SELECT 1 FROM json_each(?) WHERE instr(items.json, value) > 0)";
        Ok(self.db.prepare_cached(sql)?.exists([serde_json::to_string(words).unwrap_or_default()])?)
    }

    /// Every thing with all of these words in its name.
    pub fn called_like(&self, words: &str) -> Result<Vec<Thing>> {
        let words: Vec<_> = words.split_whitespace().map(str::to_lowercase).collect();
        let sql = "SELECT json FROM rows WHERE json LIKE '{\"thing\"%'
                   AND NOT EXISTS (SELECT 1 FROM json_each(?) WHERE instr(lower(json_extract(rows.json, '$.thing.name')), value) = 0)";
        self.found(sql, [serde_json::to_string(&words).unwrap_or_default()])
    }

    /// What every thread is called. The names lie apart, so nobody reads thousands of sessions for one.
    pub fn thread_names(&self) -> Result<Vec<(ThingId, String)>> {
        let sql =
            "SELECT id, json_extract(json, '$.thing.name') FROM rows WHERE json >= '{\"thing\"' AND json < '{\"thing#'
                   AND json_extract(json, '$.thing.kind.thread') IS NOT NULL";
        let mut all = self.db.prepare_cached(sql)?;
        let all = all.query_map([], |row| Ok((ThingId(row.get(0)?), row.get(1)?)))?;
        Ok(all.collect::<rusqlite::Result<_>>()?)
    }

    /// Everything that the agent of this thread started or opened.
    pub fn started_by(&self, thing: ThingId) -> Result<Vec<Thing>> {
        let sql = "SELECT json FROM rows WHERE json >= '{\"thing\"' AND json < '{\"thing#' AND json_extract(json, '$.thing.from') = ?";
        self.found(sql, [thing.to_string()])
    }

    /// All that this thread started, and what the person put with it.
    pub fn belong_to(&self, thing: ThingId) -> Result<Vec<Thing>> {
        let sql = "SELECT json FROM rows WHERE json >= '{\"thing\"' AND json < '{\"thing#'
                   AND ?1 IN (json_extract(json, '$.thing.from'), json_extract(json, '$.thing.with'))";
        self.found(sql, [thing.to_string()])
    }

    /// Every thread that has a copy of its project, or had one.
    pub fn copied(&self) -> Result<Vec<Thing>> {
        let sql = "SELECT json FROM rows WHERE json >= '{\"thing\"' AND json < '{\"thing#' AND json_extract(json, '$.thing.copy') IS NOT NULL";
        self.found(sql, [])
    }

    /// Every terminal that was made to run this.
    pub fn terminals(&self, command: &str) -> Result<Vec<(ThingId, Mark)>> {
        let sql = "SELECT json FROM rows WHERE json LIKE '{\"thing\"%' AND json_extract(json, '$.thing.kind.terminal.shell') = ?";
        Ok(self.found::<Thing>(sql, [command])?.into_iter().map(|t| (t.id, t.mark)).collect())
    }

    pub fn open_decisions(&self) -> Result<Vec<Decision>> {
        self.found(OPEN, [])
    }

    pub fn workspaces(&self) -> Result<Vec<Workspace>> {
        // A project lookup takes the first matching name, even after an edit.
        self.found(r#"SELECT json FROM rows WHERE json >= '{"workspace"' AND json < '{"workspace#' ORDER BY key"#, [])
    }
}

impl Store {
    /// The cards that stand open, the last changed last.
    pub fn open_cards(&self) -> Result<Vec<Decision>> {
        let mut all = self.db.prepare_cached(OPEN)?;
        let all = all.query_map([], column::<Row>)?.collect::<rusqlite::Result<Vec<_>>>()?;
        Ok(all.into_iter().filter_map(Decision::out).collect())
    }
}

impl Finder {
    /// Whether there is anything with this id. Nothing: there never was. No: it is gone for good.
    pub fn is_there(&self, id: uuid::Uuid) -> Result<Option<bool>> {
        let sql = "SELECT json NOT LIKE '{\"gone\"%' FROM rows WHERE id = ?";
        Ok(self.0.prepare_cached(sql)?.query_row([id], |r| r.get(0)).optional()?)
    }

    /// Every thread, page and terminal, the last touched first, with the workspaces they are in.
    pub fn things(&self) -> Result<(Vec<Thing>, Vec<Workspace>)> {
        let mut all = self
            .0
            .prepare_cached("SELECT json FROM rows WHERE json LIKE '{\"thing\"%' OR json LIKE '{\"workspace\"%'")?;
        let (mut things, mut spaces) = (vec![], vec![]);
        for row in all.query_map([], column::<Row>)? {
            match row {
                Ok(Row::Thing(thing)) => things.push(thing),
                Ok(Row::Workspace(space)) => spaces.push(space),
                _ => {}
            }
        }
        // Those of the same moment always in the same order.
        things.sort_unstable_by_key(|thing| std::cmp::Reverse((thing.touched, thing.id)));
        Ok((things, spaces))
    }
}
