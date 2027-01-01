//! The block of those who help in a talk: open while they work, and one line when all of them are done. It opens by itself and
//! folds only when the window says that nobody is disturbed by it. What the person chose stays.

use crate::{Desk, RowId, View};
use nova_model::{ItemId, ThingId};
use std::collections::HashSet;

/// Of so many blocks it is kept what the person chose.
const MOST: usize = 200;

#[derive(Default)]
pub struct Folds {
    /// What the person chose of each, the newest at the end.
    chosen: Vec<(ItemId, bool)>,
    /// The rows of these stand there. Said only of a talk in sight, and with every change its row is drawn again.
    open: HashSet<(ThingId, ItemId)>,
    /// The talks that were in sight the last time.
    near: Vec<ThingId>,
    /// Those of them that are over and may fold. The window asks with every picture.
    over: Vec<(ThingId, RowId)>,
}

impl Folds {
    fn chosen(&self, id: ItemId) -> Option<bool> {
        self.chosen.iter().find(|it| it.0 == id).map(|it| it.1)
    }
}

impl Desk {
    /// Whether the rows of this block stand there.
    pub fn is_block_open(&self, thing: ThingId, row: RowId) -> bool {
        // Who worked for Nova is a part of what it says, and stays there.
        self.folds
            .chosen(row.item)
            .unwrap_or_else(|| self.is_nova(thing) || self.folds.open.contains(&(thing, row.item)))
    }

    /// The first block of this talk that is over and still stands open. The window folds it when nobody is at it.
    pub fn next_to_fold(&self, thing: ThingId) -> Option<RowId> {
        self.folds.over.iter().find(|it| it.0 == thing).map(|it| it.1)
    }

    /// It is over and still stands open, and the person did not want that.
    pub fn may_fold(&self, thing: ThingId, row: RowId) -> bool {
        !self.is_nova(thing)
            && self.folds.open.contains(&(thing, row.item))
            && self.folds.chosen(row.item).is_none()
            && !self.block_works(thing, row)
            && !self.block_failed(thing, row)
    }

    pub fn fold_block(&mut self, thing: ThingId, row: RowId) {
        if self.may_fold(thing, row) {
            self.folds.open.remove(&(thing, row.item));
            self.folds.over.retain(|it| *it != (thing, row));
            self.draws_block(thing, row);
        }
    }

    /// The person pressed on its head.
    pub(crate) fn chooses_block(&mut self, thing: ThingId, row: RowId) {
        let open = !self.is_block_open(thing, row);
        self.folds.chosen.retain(|it| it.0 != row.item);
        self.folds.chosen.push((row.item, open));
        self.folds.over.retain(|it| *it != (thing, row));
        let over = self.folds.chosen.len().saturating_sub(MOST);
        self.folds.chosen.drain(..over);
        self.draws_block(thing, row);
    }

    /// What the person chose, for the next start.
    pub fn chosen_blocks(&self) -> &[(ItemId, bool)] {
        &self.folds.chosen
    }

    pub fn knows_blocks(&mut self, chosen: Vec<(ItemId, bool)>) {
        self.folds.chosen = chosen;
    }

    /// Another talk is in sight than when the blocks were looked at.
    pub(crate) fn sight_changed(&self) -> bool {
        !self.in_sight().into_iter().filter_map(View::thing).eq(self.folds.near.iter().copied())
    }

    /// One that works opens, and one that is over stays open until the window folds it. Of a talk that comes into sight again
    /// what is over is folded already.
    pub(crate) fn sees_blocks(&mut self) {
        let near: Vec<ThingId> = self.in_sight().into_iter().filter_map(View::thing).collect();
        let was = std::mem::replace(&mut self.folds.near, near.clone());
        self.folds.over.clear();
        self.eight.begins(&near);
        for thing in near {
            for row in self.chat(thing).map(|it| it.jobs()).unwrap_or_default() {
                let id = (thing, row.item);
                let open = self.folds.open.contains(&id);
                let goes_on = self.block_works(thing, row) || self.block_failed(thing, row);
                if goes_on && !open {
                    self.folds.open.insert(id);
                    self.draws_block(thing, row);
                } else if open && !goes_on && !was.contains(&thing) {
                    self.folds.open.remove(&id);
                    self.draws_block(thing, row);
                }
                self.looks_at_eight(thing, row, was.contains(&thing));
                if self.may_fold(thing, row) {
                    self.folds.over.push((thing, row));
                }
            }
        }
    }

    pub(crate) fn draws_block(&mut self, thing: ThingId, row: RowId) {
        if let Some(chat) = self.chats.iter_mut().find(|it| it.thing == thing) {
            chat.touch(row.item);
        }
    }

    fn block_works(&self, thing: ThingId, row: RowId) -> bool {
        let it = self.job(thing, row, false);
        it.works() || it.asks > 0
    }

    /// One did not get to its end, and the person began nothing else since.
    fn block_failed(&self, thing: ThingId, row: RowId) -> bool {
        let Some(chat) = self.chat(thing) else { return false };
        let at = chat.item(row.item).map(|it| it.at);
        at.is_some_and(|at| chat.wished().is_none_or(|wished| wished <= at))
            && self.job(thing, row, false).ends.failed > 0
    }
}
