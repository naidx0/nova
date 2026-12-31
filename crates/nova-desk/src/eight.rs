<<<<<<< the-base
//! Of many in one block of helpers eight have a line in the talk: whoever needs the person or failed, then those at work, then
//! those that are done. They stand as they were sent. One that is done gives its place to one at work, and when, the window
//! says: it knows whether somebody reads there.

use crate::{Desk, RowId};
use nova_model::{Fares, ItemId, ThingId};

/// So many lines a block has.
const LINES: usize = 8;

/// One that gives its place.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Leaves {
    pub who: ThingId,
    /// For one that needs the person or failed, who does not wait.
    pub at_once: bool,
}

#[derive(Default)]
pub struct Eight {
    lines: Vec<((ThingId, ItemId), Vec<ThingId>)>,
    /// In these somebody without a line has more of a claim to one. The window asks with every picture.
    due: Vec<(ThingId, RowId, Vec<Leaves>)>,
}

impl Eight {
    fn of(&self, thing: ThingId, row: RowId) -> Option<&Vec<ThingId>> {
        self.lines.iter().find(|it| it.0 == (thing, row.item)).map(|it| &it.1)
    }

    /// All blocks in sight are looked at again. Of a talk that is not, nothing is kept: who comes back to it begins anew.
    pub(crate) fn begins(&mut self, near: &[ThingId]) {
        self.lines.retain(|it| near.contains(&it.0.0));
        self.due.clear();
    }
}

impl Desk {
    /// The first block of this talk in which one could give its place, and who that is.
    pub fn next_to_leave(&self, thing: ThingId) -> Option<(RowId, &[Leaves])> {
        self.eight.due.iter().find(|it| it.0 == thing).map(|it| (it.1, &it.2[..]))
    }

    /// These give their places, as far as somebody waits for one.
    pub fn leave_lines(&mut self, thing: ThingId, row: RowId, who: &[ThingId]) {
        let Some(all) = self.of_block(thing, row) else { return };
        let mut has = self.lines_of(thing, row, &all);
        let mut next: Vec<_> = all.iter().filter(|it| !has.contains(&it.0) && it.1 < DONE).collect();
        next.sort_by_key(|it| it.1);
        for (goes, comes) in who.iter().filter(|it| has.contains(it)).copied().collect::<Vec<_>>().iter().zip(next) {
            has.retain(|it| it != goes);
            has.push(comes.0);
        }
        self.gives_lines(thing, row, &all, has);
        self.draws_block(thing, row);
        self.looks_at_eight(thing, row, true);
    }

    /// Who of these has a line, as they were sent.
    pub(crate) fn lines_of(&self, thing: ThingId, row: RowId, all: &[(ThingId, u8)]) -> Vec<ThingId> {
        if all.len() <= LINES {
            return all.iter().map(|it| it.0).collect();
        }
        self.eight.of(thing, row).cloned().unwrap_or_else(|| first(all, &[]))
    }

    /// Each of this block, and how much of a claim it has to a line.
    pub(crate) fn of_block(&self, thing: ThingId, row: RowId) -> Option<Vec<(ThingId, u8)>> {
        let chat = self.chat(thing)?;
        let who = chat.job(chat.item(row.item)?.n).into_iter().filter_map(|it| match &it.body {
            nova_model::Body::Did(did) => did.thing,
            _ => None,
        });
        let asking = self.helpers_asking(thing);
        let claim = |id| {
            let it = self.thing(id)?;
            let calls = matches!(it.stands(self.now), Fares::Needs | Fares::Stopped { failed: true });
            let calls = calls || it.busy() && asking.contains(&id);
            Some((
                id,
                if calls {
                    CALLS
                } else if it.busy() {
                    WORKS
                } else {
                    DONE
                },
            ))
        };
        Some(who.filter_map(claim).collect())
    }

    /// `stood`: the talk was in sight before, and no line changes there without the window.
    pub(crate) fn looks_at_eight(&mut self, thing: ThingId, row: RowId, stood: bool) {
        let Some(all) = self.of_block(thing, row) else { return };
        self.eight.due.retain(|it| (it.0, it.1) != (thing, row));
        if all.len() <= LINES {
            return self.eight.lines.retain(|it| it.0 != (thing, row.item));
        }
        let was = self.eight.of(thing, row).cloned();
        // One that is gone has no line, and that place is free.
        let kept: Vec<_> = if stood { was.clone() } else { None }.unwrap_or_default();
        let kept: Vec<_> = kept.into_iter().filter(|it| all.iter().any(|one| one.0 == *it)).collect();
        let has = first(&all, &kept);
        let waits = |claim: u8| all.iter().filter(|it| it.1 == claim && !has.contains(&it.0)).count();
        let (calls, works) = (waits(CALLS), waits(WORKS));
        let of = |claim: u8| -> Vec<ThingId> {
            all.iter().filter(|it| it.1 == claim && has.contains(&it.0)).map(|it| it.0).collect()
        };
        // Those that are done go first, and for one that calls the last of those at work.
        let done = of(DONE);
        let mut goes: Vec<_> =
            done.iter().enumerate().map(|(n, who)| Leaves { who: *who, at_once: n < calls }).collect();
        if calls + works == 0 {
            goes.clear();
        }
        let more = calls.saturating_sub(done.len());
        goes.extend(of(WORKS).into_iter().rev().take(more).map(|who| Leaves { who, at_once: true }));
        if !goes.is_empty() {
            self.eight.due.push((thing, row, goes));
        }
        if was.as_ref() != Some(&has) {
            self.gives_lines(thing, row, &all, has);
            self.draws_block(thing, row);
        }
    }

    fn gives_lines(&mut self, thing: ThingId, row: RowId, all: &[(ThingId, u8)], has: Vec<ThingId>) {
        let has = all.iter().map(|it| it.0).filter(|it| has.contains(it)).collect();
        self.eight.lines.retain(|it| it.0 != (thing, row.item));
        self.eight.lines.push(((thing, row.item), has));
    }
}

const CALLS: u8 = 0;
const WORKS: u8 = 1;
const DONE: u8 = 2;

/// Those that have a line stay, and what is free goes to whoever has the most of a claim. As they were sent.
fn first(all: &[(ThingId, u8)], kept: &[ThingId]) -> Vec<ThingId> {
    let mut order: Vec<_> = all.iter().enumerate().collect();
    order.sort_by_key(|(_, it)| (!kept.contains(&it.0), it.1));
    order.truncate(LINES);
    order.sort_by_key(|it| it.0);
    order.into_iter().map(|it| it.1.0).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn of_a_talk_out_of_sight_no_lines_are_kept() {
        let mut eight = Eight::default();
        let talks: Vec<_> = (0..300).map(|_| ThingId::new()).collect();
        for near in &talks {
            eight.begins(&[*near]);
            eight.lines.push(((*near, ItemId::new()), vec![*near]));
        }
        assert_eq!(eight.lines.iter().map(|it| it.0.0).collect::<Vec<_>>(), talks[299..]);
        eight.begins(&talks[299..]);
        assert_eq!(eight.lines.len(), 1, "one in sight keeps them");
    }
}
||||||| 993d694b1b
=======
//! Of many in one block of helpers eight have a line in the talk: whoever needs the person or failed, then those at work, then
//! those that are done. They stand as they were sent. One that is done gives its place to one at work, and when, the window
//! says: it knows whether somebody reads there.

use crate::{Desk, RowId};
use nova_model::{Fares, ItemId, ThingId};

/// So many lines a block has.
const LINES: usize = 8;

/// One that gives its place.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Leaves {
    pub who: ThingId,
    /// For one that needs the person or failed, who does not wait.
    pub at_once: bool,
}

#[derive(Default)]
pub struct Eight {
    lines: Vec<((ThingId, ItemId), Vec<ThingId>)>,
    /// In these somebody without a line has more of a claim to one. The window asks with every picture.
    due: Vec<(ThingId, RowId, Vec<Leaves>)>,
}

impl Eight {
    fn of(&self, thing: ThingId, row: RowId) -> Option<&Vec<ThingId>> {
        self.lines.iter().find(|it| it.0 == (thing, row.item)).map(|it| &it.1)
    }

    /// All blocks in sight are looked at again. Of a talk that is not, nothing is kept: who comes back to it begins anew.
    pub(crate) fn begins(&mut self, near: &[ThingId]) {
        self.lines.retain(|it| near.contains(&it.0.0));
        self.due.clear();
    }
}

impl Desk {
    /// The first block of this talk in which one could give its place, and who that is.
    pub fn next_to_leave(&self, thing: ThingId) -> Option<(RowId, &[Leaves])> {
        self.eight.due.iter().find(|it| it.0 == thing).map(|it| (it.1, &it.2[..]))
    }

    /// These give their places, as far as somebody waits for one.
    pub fn leave_lines(&mut self, thing: ThingId, row: RowId, who: &[ThingId]) {
        let Some(all) = self.of_block(thing, row) else { return };
        let mut has = self.lines_of(thing, row, &all);
        let mut next: Vec<_> = all.iter().filter(|it| !has.contains(&it.0) && it.1 < DONE).collect();
        next.sort_by_key(|it| it.1);
        for (goes, comes) in who.iter().filter(|it| has.contains(it)).copied().collect::<Vec<_>>().iter().zip(next) {
            has.retain(|it| it != goes);
            has.push(comes.0);
        }
        self.gives_lines(thing, row, &all, has);
        self.draws_block(thing, row);
        self.looks_at_eight(thing, row, true);
    }

    /// Who of these has a line, as they were sent.
    pub(crate) fn lines_of(&self, thing: ThingId, row: RowId, all: &[(ThingId, u8)]) -> Vec<ThingId> {
        if all.len() <= LINES {
            return all.iter().map(|it| it.0).collect();
        }
        self.eight.of(thing, row).cloned().unwrap_or_else(|| first(all, &[]))
    }

    /// Each of this block, and how much of a claim it has to a line.
    pub(crate) fn of_block(&self, thing: ThingId, row: RowId) -> Option<Vec<(ThingId, u8)>> {
        let chat = self.chat(thing)?;
        let who = chat.job(chat.item(row.item)?.n).into_iter().filter_map(|it| match &it.body {
            nova_model::Body::Did(did) => did.thing,
            _ => None,
        });
        let asking = self.helpers_asking(thing);
        let claim = |id| {
            let it = self.thing(id)?;
            let calls = matches!(it.fares(self.now), Fares::Needs | Fares::Stopped { failed: true });
            let calls = calls || it.busy() && asking.contains(&id);
            Some((
                id,
                if calls {
                    CALLS
                } else if it.busy() {
                    WORKS
                } else {
                    DONE
                },
            ))
        };
        Some(who.filter_map(claim).collect())
    }

    /// `stood`: the talk was in sight before, and no line changes there without the window.
    pub(crate) fn looks_at_eight(&mut self, thing: ThingId, row: RowId, stood: bool) {
        let Some(all) = self.of_block(thing, row) else { return };
        self.eight.due.retain(|it| (it.0, it.1) != (thing, row));
        if all.len() <= LINES {
            return self.eight.lines.retain(|it| it.0 != (thing, row.item));
        }
        let was = self.eight.of(thing, row).cloned();
        // One that is gone has no line, and that place is free.
        let kept: Vec<_> = if stood { was.clone() } else { None }.unwrap_or_default();
        let kept: Vec<_> = kept.into_iter().filter(|it| all.iter().any(|one| one.0 == *it)).collect();
        let has = first(&all, &kept);
        let waits = |claim: u8| all.iter().filter(|it| it.1 == claim && !has.contains(&it.0)).count();
        let (calls, works) = (waits(CALLS), waits(WORKS));
        let of = |claim: u8| -> Vec<ThingId> {
            all.iter().filter(|it| it.1 == claim && has.contains(&it.0)).map(|it| it.0).collect()
        };
        // Those that are done go first, and for one that calls the last of those at work.
        let done = of(DONE);
        let mut goes: Vec<_> =
            done.iter().enumerate().map(|(n, who)| Leaves { who: *who, at_once: n < calls }).collect();
        if calls + works == 0 {
            goes.clear();
        }
        let more = calls.saturating_sub(done.len());
        goes.extend(of(WORKS).into_iter().rev().take(more).map(|who| Leaves { who, at_once: true }));
        if !goes.is_empty() {
            self.eight.due.push((thing, row, goes));
        }
        if was.as_ref() != Some(&has) {
            self.gives_lines(thing, row, &all, has);
            self.draws_block(thing, row);
        }
    }

    fn gives_lines(&mut self, thing: ThingId, row: RowId, all: &[(ThingId, u8)], has: Vec<ThingId>) {
        let has = all.iter().map(|it| it.0).filter(|it| has.contains(it)).collect();
        self.eight.lines.retain(|it| it.0 != (thing, row.item));
        self.eight.lines.push(((thing, row.item), has));
    }
}

const CALLS: u8 = 0;
const WORKS: u8 = 1;
const DONE: u8 = 2;

/// Those that have a line stay, and what is free goes to whoever has the most of a claim. As they were sent.
fn first(all: &[(ThingId, u8)], kept: &[ThingId]) -> Vec<ThingId> {
    let mut order: Vec<_> = all.iter().enumerate().collect();
    order.sort_by_key(|(_, it)| (!kept.contains(&it.0), it.1));
    order.truncate(LINES);
    order.sort_by_key(|it| it.0);
    order.into_iter().map(|it| it.1.0).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn of_a_talk_out_of_sight_no_lines_are_kept() {
        let mut eight = Eight::default();
        let talks: Vec<_> = (0..300).map(|_| ThingId::new()).collect();
        for near in &talks {
            eight.begins(&[*near]);
            eight.lines.push(((*near, ItemId::new()), vec![*near]));
        }
        assert_eq!(eight.lines.iter().map(|it| it.0.0).collect::<Vec<_>>(), talks[299..]);
        eight.begins(&talks[299..]);
        assert_eq!(eight.lines.len(), 1, "one in sight keeps them");
    }
}
>>>>>>> as-it-was
