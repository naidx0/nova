//! The entries of a talk that are here, one behind the other without a gap, and where each of them is.
//!
//! A row, a line and what somebody has open name an entry. In a turn that goes on all night that one can be thousands of
//! entries up, and each further step asks for the lines of all of them.

use crate::kept::Quickly;
use nova_model::{Item, ItemId};
use std::collections::{HashMap, VecDeque, vec_deque::Iter};
use std::ops::{Index, RangeFrom, RangeTo};

#[derive(Default)]
pub(crate) struct Entries {
    all: VecDeque<Item>,
    /// The place in the talk of each, by its name.
    places: HashMap<ItemId, u64, Quickly>,
}

impl Entries {
    /// Where among them the one of this name is.
    pub fn place(&self, id: ItemId) -> Option<usize> {
        let n = self.places.get(&id)?;
        Some((n - self.all.front()?.n) as usize)
    }

    pub fn get(&self, at: usize) -> Option<&Item> {
        self.all.get(at)
    }

    pub fn front(&self) -> Option<&Item> {
        self.all.front()
    }

    pub fn back(&self) -> Option<&Item> {
        self.all.back()
    }

    pub fn len(&self) -> usize {
        self.all.len()
    }

    pub fn is_empty(&self) -> bool {
        self.all.is_empty()
    }

    pub fn iter(&self) -> Passed<'_> {
        self.range(0..)
    }

    pub fn range(&self, from: RangeFrom<usize>) -> Passed<'_> {
        let all = self.all.range(from);
        #[cfg(test)]
        let all = all.inspect(passes as fn(&&Item));
        all
    }

    /// No more than so many from the end, the newest first.
    pub fn last(&self, most: usize) -> impl Iterator<Item = &Item> {
        self.all.iter().rev().take(most)
    }

    pub fn push_back(&mut self, item: Item) {
        self.places.insert(item.id, item.n);
        self.all.push_back(item);
    }

    pub fn push_front(&mut self, item: Item) {
        self.places.insert(item.id, item.n);
        self.all.push_front(item);
    }

    /// This one comes in the place of the one that is there.
    pub fn set(&mut self, at: usize, item: Item) {
        let was = self.all[at].id;
        if was != item.id {
            self.places.remove(&was);
            self.places.insert(item.id, item.n);
        }
        self.all[at] = item;
    }

    /// Whoever changes what is in one leaves its name and its place as they are.
    pub fn change(&mut self, at: usize) -> &mut Item {
        &mut self.all[at]
    }

    pub fn iter_mut(&mut self) -> impl Iterator<Item = &mut Item> {
        self.all.iter_mut()
    }

    pub fn as_slice(&mut self) -> &[Item] {
        self.all.make_contiguous()
    }

    pub fn take_all(&mut self) -> VecDeque<Item> {
        self.places.clear();
        std::mem::take(&mut self.all)
    }

    pub fn lets_go(&mut self, first: RangeTo<usize>) {
        for it in self.all.drain(first) {
            self.places.remove(&it.id);
        }
        self.all.shrink_to_fit();
        self.places.shrink_to_fit();
    }
}

impl Index<usize> for Entries {
    type Output = Item;

    fn index(&self, at: usize) -> &Item {
        &self.all[at]
    }
}

#[cfg(not(test))]
pub(crate) type Passed<'a> = Iter<'a, Item>;

/// In a test each one that somebody goes past counts: for one step more nobody goes through the talk again and again.
#[cfg(test)]
pub(crate) type Passed<'a> = std::iter::Inspect<Iter<'a, Item>, fn(&&'a Item)>;

#[cfg(test)]
fn passes(_: &&Item) {
    super::tests::PASSED.set(super::tests::PASSED.get() + 1);
}
