//! The kinds of rows that are only kept: one of them, all of them, a new or changed one, and one that goes.

use crate::{Result, Write, missing};
use nova_model::{
    Errand, ErrandId, Gone, Memory, MemoryId, Ms, Routine, RoutineId, Row, Rule, RuleId, Server, ServerId,
};
use rusqlite::{Connection, params};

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
        let now =
            self.memory(it.id)?.filter(|now| (&now.text, now.until, now.asleep) == (&it.text, it.until, it.asleep));
        let Some(mut now) = now.filter(|now| !now.own()) else { return Ok(()) };
        // That an agent was given it is nothing to look for others.
        if old.as_ref().is_none_or(|old| !old.same_as(&now)) {
            now = self.only_one(now)?;
        }
        self.notes_memory(old.as_ref(), &now)
    }

    /// Those that say the same go. When the person said one of them, it is theirs.
    fn only_one(&mut self, mut it: Memory) -> Result<Memory> {
        for twin in self.all_memories()?.into_iter().filter(|one| one.id != it.id && !one.gone() && !one.own()) {
            if twin.same_as(&it) {
                self.delete_memory(twin.id)?;
                if twin.outright() && !it.outright() {
                    it.learned = true;
                    self.sets_memory(it.clone(), None)?;
                }
            }
        }
        Ok(it)
    }

    fn touches(&mut self, id: MemoryId) -> Result<()> {
        if !self.before.contains_key(&id) {
            let it = self.memory(id)?;
            self.before.insert(id, it);
        }
        Ok(())
    }

    pub(crate) fn sets_memory(&mut self, mut it: Memory, at: Option<Ms>) -> Result<()> {
        self.touches(it.id)?;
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
        self.touches(id)?;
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
        all.retain(|it| it.counts() && !it.rests(self.now));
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
