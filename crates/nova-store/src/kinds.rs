//! The kinds of rows that are only kept: one of them, all of them, a new or changed one, and one that goes.

use crate::{Result, Write, missing};
use nova_model::{
    Errand, ErrandId, Gone, Memory, MemoryId, Ms, Routine, RoutineId, Row, Rule, RuleId, Server, ServerId,
};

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
    pub fn put_memory_at(&mut self, mut it: Memory, at: Option<Ms>) -> Result<()> {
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
