//! The kinds of rows that are only kept: one of them, all of them, a new or changed one, and one that goes.

use crate::{Finder, Result, Write, column, missing};
use nova_model::{
    Errand, ErrandId, Given, GivenDay, Gone, Memory, MemoryId, Ms, Routine, RoutineId, Row, Rule, RuleId, Server,
    ServerId,
};
use rusqlite::{Connection, OptionalExtension, params};
use std::collections::BTreeMap;

macro_rules! kinds {
    ($($kind:ident $id:ident: $one:ident $all:ident $put:ident $delete:ident,)*) => {
        impl Write<'_> {$(
            /// The oldest first.
            pub fn $all(&self) -> Result<Vec<$kind>> {
                let mut all: Vec<$kind> = self.all()?;
                all.sort_by_key(|it| (it.made, it.id));
                Ok(all)
            }

            pub fn $one(&self, id: $id) -> Result<Option<$kind>> {
                self.one(id.0)
            }

            pub fn $put(&mut self, mut it: $kind) -> Result<()> {
                it.rev = self.news.rev;
                self.put(it.id.0, Row::$kind(it))
            }

            pub fn $delete(&mut self, id: $id) -> Result<()> {
                if self.$one(id)?.is_none() {
                    return missing();
                }
                self.put(id.0, Row::Gone(Gone::$kind(id)))
            }
        )*}
    };
}

kinds! {
    Errand ErrandId: errand errands put_errand delete_errand,
    Routine RoutineId: routine routines put_routine delete_routine,
    Rule RuleId: rule rules put_rule delete_rule,
    Server ServerId: server servers put_server delete_server,
}

impl Write<'_> {
    /// One that was deleted only to make room, and of which all was kept, its keys too. Nothing else that is gone comes again.
    pub fn server_again(&mut self, it: Server) -> Result<()> {
        let gone = "DELETE FROM rows WHERE id = ? AND json LIKE '{\"gone\":{\"server\"%'";
        self.db.prepare_cached(gone)?.execute([it.id.0])?;
        self.put_server(it)
    }
}

/// What is remembered about everything is on all computers of the person. So it says when it got its words, and what is
/// forgotten stays without them.
impl Write<'_> {
    /// The oldest first.
    pub fn all_memories(&self) -> Result<Vec<Memory>> {
        let mut all: Vec<Memory> = self.all()?;
        all.retain(|it| !it.gone() && !it.own());
        all.sort_by_key(|it| (it.made, it.id));
        Ok(all)
    }

    pub fn memory(&self, id: MemoryId) -> Result<Option<Memory>> {
        Ok(self.one(id.0)?.filter(|it: &Memory| !it.gone()))
    }

    pub fn put_memory(&mut self, it: Memory) -> Result<()> {
        self.put_memory_at(it, None)
    }

    /// The window may have written this before the word we already have, including a deletion.
    pub fn put_memory_at(&mut self, it: Memory, at: Option<Ms>) -> Result<()> {
        let old = self.memory(it.id)?;
        self.sets_memory(it.clone(), at)?;
        // Not when a later word was there already.
        let now = self.memory(it.id)?.filter(|now| now.text == it.text);
        now.map_or(Ok(()), |now| self.notes_memory(old.as_ref(), &now))
    }

    pub(crate) fn sets_memory(&mut self, mut it: Memory, at: Option<Ms>) -> Result<()> {
        let old = self.one::<Memory>(it.id.0)?;
        if let Some(changed) = at {
            if old.is_some_and(|old| !old.accepts(at, &it.text)) {
                return Ok(());
            }
            it.changed = changed;
        } else if let Some(old) = old {
            // That an agent got it is nothing to tell the others.
            let same = Memory { rev: old.rev, used: old.used, by: old.by, changed: old.changed, ..it.clone() } == old;
            it.changed = if same { old.changed } else { old.next_change(self.now) };
        }
        self.know_memory(it)
    }

    /// As another computer has it.
    pub fn know_memory(&mut self, mut it: Memory) -> Result<()> {
        it.rev = self.news.rev;
        self.put(it.id.0, Row::Memory(it))
    }

    pub fn delete_memory(&mut self, id: MemoryId) -> Result<()> {
        self.delete_memory_at(id, None)
    }

    pub fn delete_memory_at(&mut self, id: MemoryId, at: Option<Ms>) -> Result<()> {
        match self.one::<Memory>(id.0)? {
            None => missing(),
            Some(it) if it.gone() && at.is_none() => missing(),
            Some(it) if !it.accepts(at, "") => Ok(()),
            Some(it) if it.folder.is_none() => self.know_memory(it.forgotten(at.unwrap_or(self.now))),
            Some(_) => self.put(id.0, Row::Gone(Gone::Memory(id))),
        }
    }

    /// What agents hear, the newest first.
    pub fn memories(&self) -> Result<Vec<Memory>> {
        let mut all = self.all_memories()?;
        all.retain(Memory::counts);
        all.sort_by_key(|it| std::cmp::Reverse(it.rev));
        Ok(all)
    }
}

/// So many days are kept one by one.
const GIVEN: i64 = 28;

/// Of what is older only the sum stays. Done when the file is opened, so that no session waits for it. A day more than
/// needed is kept: the day of the person can be behind that of the world.
pub(crate) fn sums_given(db: &Connection, now: Ms) -> Result<()> {
    let first = now.div_euclid(86_400_000) - GIVEN;
    db.execute(
        "INSERT INTO given SELECT memory, 0, agent, sum(times) FROM given WHERE day BETWEEN 1 AND ?1 - 1 GROUP BY memory, agent
         ON CONFLICT DO UPDATE SET times = times + excluded.times",
        [first],
    )?;
    db.execute("DELETE FROM given WHERE day BETWEEN 1 AND ?1 - 1", [first])?;
    // Not when it is forgotten: that can be taken back.
    db.execute(
        "DELETE FROM given WHERE memory NOT IN (SELECT id FROM rows WHERE json >= '{\"memory\"' AND json < '{\"memory#')",
        [],
    )?;
    Ok(())
}

impl Finder {
    /// How often sessions were given what is remembered, in the four weeks that end today.
    pub fn given(&self, today: i64) -> Result<Given> {
        let first = today + 1 - GIVEN;
        let (mut of, mut days, mut agents) = (vec![], BTreeMap::<_, u64>::new(), BTreeMap::<String, u64>::new());
        // The words of a sentence are read once, and not for each of its days.
        let mut all = self.0.prepare_cached("SELECT memory, sum(times) FROM given WHERE day >= ? GROUP BY memory")?;
        let all = all.query_map([first], |r| Ok((MemoryId(r.get(0)?), r.get::<_, u64>(1)?)))?;
        let all = all.collect::<rusqlite::Result<Vec<_>>>()?;
        let mut row = self.0.prepare_cached("SELECT json FROM rows WHERE id = ?")?;
        let mut each = self.0.prepare_cached("SELECT day, times, agent FROM given WHERE memory = ? AND day >= ?")?;
        for (id, times) in all {
            let Some(Row::Memory(it)) = row.query_row([id.0], column::<Row>).optional()? else { continue };
            if it.gone() {
                continue;
            }
            of.push((id, times));
            for one in each.query_map(params![id.0, first], |r| Ok((r.get(0)?, r.get::<_, u64>(1)?, r.get(2)?)))? {
                let (day, times, agent): (i64, _, _) = one?;
                *days.entry((it.folder.clone(), day)).or_default() += times;
                *agents.entry(agent).or_default() += times;
            }
        }
        let day = |((folder, day), times)| GivenDay { folder, day, times };
        let since = self.0.query_row("SELECT min(day) FROM given", [], |r| r.get(0))?;
        Ok(Given { of, days: days.into_iter().map(day).collect(), agents: agents.into_iter().collect(), since })
    }
}

impl Write<'_> {
    /// A session of this agent was given this sentence. No window hears of it.
    pub fn gave(&mut self, id: MemoryId, day: i64, agent: &str) -> Result<()> {
        let sql = "INSERT INTO given VALUES (?, ?, ?, 1) ON CONFLICT DO UPDATE SET times = times + 1";
        self.db.prepare_cached(sql)?.execute(params![id.0, day, agent])?;
        Ok(())
    }

    /// How often sessions were given this sentence, by day and agent, the oldest first. Under day 0 the sum of what was
    /// before.
    pub fn given(&self, id: MemoryId) -> Result<Vec<(i64, String, u64)>> {
        let sql = "SELECT day, agent, times FROM given WHERE memory = ? ORDER BY day, agent";
        let mut all = self.db.prepare_cached(sql)?;
        let all = all.query_map([id.0], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?;
        Ok(all.collect::<rusqlite::Result<_>>()?)
    }
}
