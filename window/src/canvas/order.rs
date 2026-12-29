//! What one ask put somewhere, so that no question about one of them goes through all the others.

use std::collections::{BTreeMap, HashMap, HashSet};

use stencil_canvas::model::Id;

/// So many shapes were looked at for one that an ask puts somewhere. A test counts it.
#[inline]
pub fn looks_at(shapes: usize) {
    #[cfg(test)]
    tests::LOOKED.set(tests::LOOKED.get() + shapes);
    let _ = shapes;
}

/// Each once, in the order they came.
#[derive(Clone, Default)]
pub struct Row {
    at: HashMap<Id, i64>,
    all: BTreeMap<i64, Id>,
}

impl Row {
    pub fn has(&self, id: &Id) -> bool {
        self.at.contains_key(id)
    }

    /// The one that came first has the smallest.
    pub fn at(&self, id: &Id) -> Option<i64> {
        self.at.get(id).copied()
    }

    pub fn iter(&self) -> impl Iterator<Item = Id> {
        self.all.values().copied()
    }

    /// At the end, if it is not there yet.
    pub fn comes(&mut self, id: Id) {
        let last = self.all.last_key_value().map_or(0, |it| it.0 + 1);
        self.puts(id, last);
    }

    /// Before all others.
    pub fn leads(&mut self, id: Id) {
        self.goes(&id);
        let first = self.all.first_key_value().map_or(0, |it| it.0 - 1);
        self.puts(id, first);
    }

    fn puts(&mut self, id: Id, at: i64) {
        if !self.has(&id) {
            self.at.insert(id, at);
            self.all.insert(at, id);
        }
    }

    pub fn goes(&mut self, id: &Id) {
        if let Some(at) = self.at.remove(id) {
            self.all.remove(&at);
        }
    }

    pub fn keeps(&mut self, which: impl Fn(&Id) -> bool) {
        self.at.retain(|it, _| which(it));
        self.all.retain(|_, it| which(it));
    }
}

impl FromIterator<Id> for Row {
    fn from_iter<T: IntoIterator<Item = Id>>(its: T) -> Self {
        let mut all = Self::default();
        its.into_iter().for_each(|it| all.comes(it));
        all
    }
}

/// What goes where another goes. One knows of each what it goes with, and what goes with it.
#[derive(Default)]
pub struct Along {
    on: HashMap<Id, Id>,
    its: HashMap<Id, HashSet<Id>>,
}

impl Along {
    pub fn has(&self, id: &Id) -> bool {
        self.on.contains_key(id)
    }

    pub fn get(&self, id: &Id) -> Option<Id> {
        self.on.get(id).copied()
    }

    /// These go with it, and not what goes with them.
    pub fn its(&self, on: &Id) -> impl Iterator<Item = Id> {
        self.its.get(on).into_iter().flatten().copied()
    }

    /// Each, and what it goes with.
    pub fn iter(&self) -> impl Iterator<Item = (Id, Id)> {
        self.on.iter().map(|it| (*it.0, *it.1))
    }

    pub fn goes(&mut self, id: Id, on: Id) {
        self.leaves(&id);
        self.on.insert(id, on);
        self.its.entry(on).or_default().insert(id);
    }

    pub fn leaves(&mut self, id: &Id) {
        if let Some(all) = self.on.remove(id).and_then(|on| self.its.get_mut(&on)) {
            all.remove(id);
        }
    }

    /// It, what it goes along with, and what that goes along with.
    pub fn over(&self, id: Id) -> impl Iterator<Item = Id> {
        std::iter::successors(Some(id), |it| self.get(it)).take(self.on.len() + 1)
    }

    /// It, and what goes where it goes.
    pub fn with(&self, id: Id) -> Vec<Id> {
        let (mut all, mut known, mut n) = (vec![id], HashSet::from([id]), 0);
        while let Some(it) = all.get(n).copied() {
            all.extend(self.its(&it).filter(|it| known.insert(*it)));
            n += 1;
        }
        looks_at(all.len());
        all
    }
}

#[cfg(test)]
pub mod tests {
    use std::cell::Cell;

    use stencil_canvas::model::Ids;

    use super::*;

    thread_local!(pub static LOOKED: Cell<usize> = const { Cell::new(0) });

    #[test]
    fn a_row_is_as_it_came() {
        let mut ids = Ids::new(1);
        let [a, b, c, d] = std::array::from_fn(|_| ids.mint());
        let mut all: Row = [a, b, c, a].into_iter().collect();
        all.leads(d);
        assert_eq!(all.iter().collect::<Vec<_>>(), [d, a, b, c]);
        all.goes(&a);
        all.comes(a);
        assert!(all.at(&d) < all.at(&b) && all.at(&c) < all.at(&a));
        all.keeps(|it| *it != b);
        assert!(!all.has(&b) && all.iter().eq([d, c, a]));
    }

    #[test]
    fn what_goes_along_is_known_from_both_sides() {
        let mut ids = Ids::new(1);
        let [a, b, c, d] = std::array::from_fn(|_| ids.mint());
        let mut all = Along::default();
        all.goes(b, a);
        all.goes(c, b);
        all.goes(d, a);
        let with = |all: &Along, id| all.with(id).into_iter().collect::<HashSet<_>>();
        assert_eq!(with(&all, a), HashSet::from([a, b, c, d]));
        assert_eq!(all.over(c).collect::<Vec<_>>(), [c, b, a]);
        all.goes(b, d);
        all.leaves(&c);
        assert_eq!((with(&all, a), with(&all, b)), (HashSet::from([a, d, b]), HashSet::from([b])));
        // Two that go with each other end somewhere.
        all.goes(a, b);
        assert_eq!(with(&all, a), HashSet::from([a, b, d]));
        assert!(all.over(a).count() <= 4);
    }
}
