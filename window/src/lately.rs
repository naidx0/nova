<<<<<<< the-base
//! What was read for the window and can be read again, pictures above all. What stands in the window is with the graphics, and
//! this is a second copy for who goes to and fro. Ten minutes after somebody asked for one last it goes. Each kind has the
//! room that one tab needs, so that going there and back reads nothing again: older ones are read anew, which takes 20 ms.

use std::borrow::Borrow;
use std::cell::Cell;
use std::collections::HashMap;
use std::hash::Hash;

/// In seconds.
pub const STAYS: f64 = 600.0;

/// At most `MANY`, and at most so many `BYTES` together.
pub struct Lately<K, V, const MANY: usize, const BYTES: usize> {
    all: HashMap<K, One<V>>,
    /// How often somebody asked, for the order among those of one moment.
    count: Cell<u64>,
}

struct One<V> {
    it: V,
    weighs: usize,
    asked: Cell<(u64, f64)>,
}

impl<K, V, const MANY: usize, const BYTES: usize> Default for Lately<K, V, MANY, BYTES> {
    fn default() -> Self {
        Self { all: HashMap::new(), count: Cell::new(0) }
    }
}

impl<K: Clone + Eq + Hash, V, const MANY: usize, const BYTES: usize> Lately<K, V, MANY, BYTES> {
    fn asked(&self, now: f64) -> (u64, f64) {
        self.count.set(self.count.get() + 1);
        (self.count.get(), now)
    }

    /// Somebody wants it now.
    pub fn get<Q: Eq + Hash + ?Sized>(&self, key: &Q, now: f64) -> Option<&V>
    where
        K: Borrow<Q>,
    {
        let one = self.all.get(key)?;
        one.asked.set(self.asked(now));
        Some(&one.it)
    }

    pub fn contains_key<Q: Eq + Hash + ?Sized>(&self, key: &Q) -> bool
    where
        K: Borrow<Q>,
    {
        self.all.contains_key(key)
    }

    /// It was read. Those that nobody asked for the longest make room for it, and are given back.
    pub fn put(&mut self, key: K, it: V, weighs: usize, now: f64) -> Vec<K> {
        let asked = Cell::new(self.asked(now));
        self.all.insert(key, One { it, weighs, asked });
        let mut weigh: usize = self.all.values().map(|one| one.weighs).sum();
        let mut gone = vec![];
        while self.all.len() > MANY.max(1) || weigh > BYTES && self.all.len() > 1 {
            let first = self.all.iter().min_by_key(|(_, one)| one.asked.get().0).map(|(key, _)| key.clone());
            let Some(first) = first else { break };
            weigh -= self.all.remove(&first).map_or(0, |one| one.weighs);
            gone.push(first);
        }
        gone
    }

    /// Before each picture: those that nobody asked for lately go, and are given back. One that is `held` in the window too is
    /// as good as asked for: the memory would stay with it.
    pub fn rests(&mut self, now: f64, held: impl Fn(&V) -> bool) -> Vec<K> {
        for one in self.all.values().filter(|one| held(&one.it)) {
            one.asked.set((one.asked.get().0, now));
        }
        let old = |one: &One<V>| now - one.asked.get().1 > STAYS;
        let gone: Vec<K> = self.all.iter().filter(|(_, one)| old(one)).map(|(key, _)| key.clone()).collect();
        gone.iter().for_each(|key| _ = self.all.remove(key));
        gone
    }

    #[cfg(test)]
    pub fn len(&self) -> usize {
        self.all.len()
    }

    #[cfg(test)]
    pub fn values(&self) -> impl Iterator<Item = &V> {
        self.all.values().map(|one| &one.it)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_was_read_goes_ten_minutes_after_somebody_asked_for_it() {
        let mut all = Lately::<&str, u8, 3, 100>::default();
        assert_eq!(all.put("a", 1, 40, 0.0), [""; 0]);
        assert_eq!(all.put("b", 2, 40, 1.0), [""; 0]);
        assert_eq!(all.get("a", 30.0), Some(&1));
        assert_eq!(
            all.put("c", 3, 40, 30.0),
            ["b"],
            "together they weigh too much, and nobody asked for it the longest"
        );
        assert_eq!(all.put("c", 4, 10, 31.0), [""; 0], "it was read again");
        assert_eq!(all.put("d", 5, 0, 32.0), [""; 0]);
        assert_eq!(all.put("e", 6, 0, 33.0), ["a"], "there are too many");
        assert_eq!(all.put("large", 7, 1_000, 34.0), ["c", "d", "e"], "the last one stays, however large");
        assert_eq!(all.rests(634.0, |_| false), [""; 0]);
        assert_eq!(all.rests(634.1, |it| *it == 7), [""; 0], "it stands in the window");
        assert_eq!(all.rests(1_234.1, |_| false), [""; 0], "it stood there until then");
        assert_eq!(all.rests(1_234.2, |_| false), ["large"]);
        assert_eq!((all.get("large", 1_235.0), all.contains_key("large"), all.len()), (None, false, 0));
    }
}
||||||| 993d694b1b
=======
//! What was read for the window and can be read again, pictures above all. What stands in the window is with the graphics, and
//! this is a second copy for who goes to and fro. Ten minutes after somebody asked for one last it goes.

use std::borrow::Borrow;
use std::cell::Cell;
use std::collections::HashMap;
use std::hash::Hash;

/// In seconds.
pub const STAYS: f64 = 600.0;

/// At most `MANY`, and at most so many `BYTES` together.
pub struct Lately<K, V, const MANY: usize, const BYTES: usize> {
    all: HashMap<K, One<V>>,
    /// How often somebody asked, for the order among those of one moment.
    count: Cell<u64>,
}

struct One<V> {
    it: V,
    weighs: usize,
    asked: Cell<(u64, f64)>,
}

impl<K, V, const MANY: usize, const BYTES: usize> Default for Lately<K, V, MANY, BYTES> {
    fn default() -> Self {
        Self { all: HashMap::new(), count: Cell::new(0) }
    }
}

impl<K: Clone + Eq + Hash, V, const MANY: usize, const BYTES: usize> Lately<K, V, MANY, BYTES> {
    fn asked(&self, now: f64) -> (u64, f64) {
        self.count.set(self.count.get() + 1);
        (self.count.get(), now)
    }

    /// Somebody wants it now.
    pub fn get<Q: Eq + Hash + ?Sized>(&self, key: &Q, now: f64) -> Option<&V>
    where
        K: Borrow<Q>,
    {
        let one = self.all.get(key)?;
        one.asked.set(self.asked(now));
        Some(&one.it)
    }

    pub fn contains_key<Q: Eq + Hash + ?Sized>(&self, key: &Q) -> bool
    where
        K: Borrow<Q>,
    {
        self.all.contains_key(key)
    }

    /// It was read. Those that nobody asked for the longest make room for it, and are given back.
    pub fn put(&mut self, key: K, it: V, weighs: usize, now: f64) -> Vec<K> {
        let asked = Cell::new(self.asked(now));
        self.all.insert(key, One { it, weighs, asked });
        let mut weigh: usize = self.all.values().map(|one| one.weighs).sum();
        let mut gone = vec![];
        while self.all.len() > MANY.max(1) || weigh > BYTES && self.all.len() > 1 {
            let first = self.all.iter().min_by_key(|(_, one)| one.asked.get().0).map(|(key, _)| key.clone());
            let Some(first) = first else { break };
            weigh -= self.all.remove(&first).map_or(0, |one| one.weighs);
            gone.push(first);
        }
        gone
    }

    /// Before each picture: those that nobody asked for lately go, and are given back. One that is `held` in the window too is
    /// as good as asked for: the memory would stay with it.
    pub fn rests(&mut self, now: f64, held: impl Fn(&V) -> bool) -> Vec<K> {
        for one in self.all.values().filter(|one| held(&one.it)) {
            one.asked.set((one.asked.get().0, now));
        }
        let old = |one: &One<V>| now - one.asked.get().1 > STAYS;
        let gone: Vec<K> = self.all.iter().filter(|(_, one)| old(one)).map(|(key, _)| key.clone()).collect();
        gone.iter().for_each(|key| _ = self.all.remove(key));
        gone
    }

    #[cfg(test)]
    pub fn len(&self) -> usize {
        self.all.len()
    }

    #[cfg(test)]
    pub fn values(&self) -> impl Iterator<Item = &V> {
        self.all.values().map(|one| &one.it)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_was_read_goes_ten_minutes_after_somebody_asked_for_it() {
        let mut all = Lately::<&str, u8, 3, 100>::default();
        assert_eq!(all.put("a", 1, 40, 0.0), [""; 0]);
        assert_eq!(all.put("b", 2, 40, 1.0), [""; 0]);
        assert_eq!(all.get("a", 30.0), Some(&1));
        assert_eq!(
            all.put("c", 3, 40, 30.0),
            ["b"],
            "together they weigh too much, and nobody asked for it the longest"
        );
        assert_eq!(all.put("c", 4, 10, 31.0), [""; 0], "it was read again");
        assert_eq!(all.put("d", 5, 0, 32.0), [""; 0]);
        assert_eq!(all.put("e", 6, 0, 33.0), ["a"], "there are too many");
        assert_eq!(all.put("large", 7, 1_000, 34.0), ["c", "d", "e"], "the last one stays, however large");
        assert_eq!(all.rests(634.0, |_| false), [""; 0]);
        assert_eq!(all.rests(634.1, |it| *it == 7), [""; 0], "it stands in the window");
        assert_eq!(all.rests(1_234.1, |_| false), [""; 0], "it stood there until then");
        assert_eq!(all.rests(1_234.2, |_| false), ["large"]);
        assert_eq!((all.get("large", 1_235.0), all.contains_key("large"), all.len()), (None, false, 0));
    }
}
>>>>>>> as-it-was
