//! What was read for the window and can be read again, pictures above all. What stands in the window is with the graphics, and
//! this is a second copy for who goes to and fro. Four minutes after somebody asked for one last it goes. Each kind has the
//! room that one tab needs, so that going there and back reads nothing again: older ones are read anew, which takes 20 ms.
//!
//! Of a picture a tiny one stays. Who comes back finds it in its place until the whole was read.

use std::borrow::Borrow;
use std::cell::Cell;
use std::collections::HashMap;
use std::hash::Hash;

/// In seconds.
pub const STAYS: f64 = 240.0;
/// So many tiny ones stay of each kind, the last ones.
const TINY: usize = 64;

/// What can be kept here.
pub trait Kept: Sized {
    /// So little of it that it costs next to nothing, and still shows what it is.
    fn tiny(&self) -> Option<Self> {
        None
    }
}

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
    /// It is only the tiny one.
    tiny: bool,
}

impl<K, V, const MANY: usize, const BYTES: usize> Default for Lately<K, V, MANY, BYTES> {
    fn default() -> Self {
        Self { all: HashMap::new(), count: Cell::new(0) }
    }
}

impl<K: Clone + Eq + Hash, V: Kept, const MANY: usize, const BYTES: usize> Lately<K, V, MANY, BYTES> {
    fn asked(&self, now: f64) -> (u64, f64) {
        self.count.set(self.count.get() + 1);
        (self.count.get(), now)
    }

    /// Somebody wants it now. It can be the tiny one, and then the whole has to be read.
    pub fn get<Q: Eq + Hash + ?Sized>(&self, key: &Q, now: f64) -> Option<&V>
    where
        K: Borrow<Q>,
    {
        let one = self.all.get(key)?;
        one.asked.set(self.asked(now));
        Some(&one.it)
    }

    /// The same for who only looks through them: that is no reason to keep one longer than another.
    pub fn look<Q: Eq + Hash + ?Sized>(&self, key: &Q) -> Option<&V>
    where
        K: Borrow<Q>,
    {
        self.all.get(key).map(|one| &one.it)
    }

    pub fn contains_key<Q: Eq + Hash + ?Sized>(&self, key: &Q) -> bool
    where
        K: Borrow<Q>,
    {
        self.all.get(key).is_some_and(|one| !one.tiny)
    }

    /// It was read. Of the whole ones those that nobody asked for the longest make room for it, and are given back.
    pub fn put(&mut self, key: K, it: V, weighs: usize, now: f64) -> Vec<K> {
        let asked = Cell::new(self.asked(now));
        self.all.insert(key, One { it, weighs, asked, tiny: false });
        let whole = |it: &(&K, &One<V>)| !it.1.tiny;
        let mut many = self.all.iter().filter(whole).count();
        let mut weigh: usize = self.all.values().map(|one| one.weighs).sum();
        let mut gone = vec![];
        while many > MANY.max(1) || weigh > BYTES && many > 1 {
            let first = self.all.iter().filter(whole).min_by_key(|(_, one)| one.asked.get().0);
            let first = first.map(|(key, _)| key.clone());
            let Some(first) = first else { break };
            weigh -= self.all.remove(&first).map_or(0, |one| one.weighs);
            many -= 1;
            gone.push(first);
        }
        gone
    }

    pub fn retain(&mut self, stays: impl Fn(&K) -> bool) {
        self.all.retain(|key, _| stays(key));
    }

    /// Before each picture: those that nobody asked for lately go or leave a tiny one, and are given back. One that is `held`
    /// in the window too is as good as asked for: the memory would stay with it.
    pub fn rests(&mut self, now: f64, held: impl Fn(&V) -> bool) -> Vec<K> {
        for one in self.all.values().filter(|one| held(&one.it)) {
            one.asked.set((one.asked.get().0, now));
        }
        let mut gone = vec![];
        self.all.retain(|key, one| {
            if one.tiny || now - one.asked.get().1 <= STAYS {
                return true;
            }
            gone.push(key.clone());
            let Some(it) = one.it.tiny() else { return false };
            (one.it, one.weighs, one.tiny) = (it, 0, true);
            true
        });
        if !gone.is_empty() {
            let mut tiny: Vec<_> =
                self.all.iter().filter(|(_, one)| one.tiny).map(|(key, one)| (one.asked.get().0, key)).collect();
            tiny.sort_unstable_by_key(|it| std::cmp::Reverse(it.0));
            let over: Vec<K> = tiny.into_iter().skip(TINY).map(|it| it.1.clone()).collect();
            over.iter().for_each(|key| _ = self.all.remove(key));
        }
        gone
    }

    /// Those of which this is so stay as if somebody had just asked for them, and in their order.
    pub fn holds(&self, now: f64, held: impl Fn(&K, &V) -> bool) {
        for (_, one) in self.all.iter().filter(|(key, one)| held(key, &one.it)) {
            one.asked.set((one.asked.get().0, now));
        }
    }

    pub fn forget<Q: Eq + Hash + ?Sized>(&mut self, key: &Q)
    where
        K: Borrow<Q>,
    {
        self.all.remove(key);
    }

    /// How many there are, the tiny ones too, and how large they are together.
    pub fn weighs(&self) -> (usize, usize) {
        (self.all.len(), self.all.values().map(|one| one.weighs).sum())
    }

    /// Those that are whole.
    #[cfg(test)]
    pub fn len(&self) -> usize {
        self.values().count()
    }

    pub fn keys(&self) -> impl Iterator<Item = &K> {
        self.all.keys()
    }

    #[cfg(test)]
    pub fn values(&self) -> impl Iterator<Item = &V> {
        self.all.values().filter(|one| !one.tiny).map(|one| &one.it)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    impl Kept for u8 {
        fn tiny(&self) -> Option<Self> {
            self.checked_sub(100)
        }
    }

    #[test]
    fn what_was_read_goes_four_minutes_after_somebody_asked_for_it() {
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
        assert_eq!(all.rests(274.0, |_| false), [""; 0]);
        assert_eq!(all.rests(274.5, |it| *it == 7), [""; 0], "it stands in the window");
        assert_eq!(all.rests(514.5, |_| false), [""; 0], "it stood there until then");
        assert_eq!(all.rests(515.0, |_| false), ["large"]);
        assert_eq!((all.get("large", 516.0), all.contains_key("large"), all.len()), (None, false, 0));
    }

    #[test]
    fn of_a_picture_a_tiny_one_stays_until_the_whole_was_read_again() {
        let mut all = Lately::<u32, u8, 100, 1_000>::default();
        all.put(1, 101, 900, 0.0);
        all.put(2, 7, 40, 1.0);
        assert_eq!(all.rests(240.0, |_| false), [0; 0]);
        assert_eq!(all.rests(240.1, |_| false), [1], "it has to be read again");
        assert_eq!((all.get(&1, 241.0), all.contains_key(&1), all.contains_key(&2)), (Some(&1), false, true));
        assert_eq!(all.put(3, 8, 990, 241.0), [2], "the tiny one weighs nothing");
        assert_eq!(all.rests(9_000.0, |_| false), [3]);
        assert_eq!(all.get(&1, 9_000.0), Some(&1), "it stays");
        all.put(1, 101, 900, 9_001.0);
        assert!(all.contains_key(&1) && all.get(&1, 9_001.0) == Some(&101));
        // Of a whole day only the last ones.
        for n in 100..200 {
            all.put(n, 101, 1, 9_002.0 + f64::from(n));
        }
        all.rests(20_000.0, |_| false);
        assert_eq!(all.all.len(), TINY);
        assert_eq!((all.get(&199, 20_000.0), all.get(&120, 20_000.0)), (Some(&1), None));
    }

    /// Whoever comes back to a tab wants something in its place, and a tiny one costs next to nothing.
    #[test]
    fn whole_ones_make_room_and_no_tiny_one() {
        let mut heavy = Lately::<u32, u8, 100, 1_000>::default();
        let mut many = Lately::<u32, u8, 2, 1_000>::default();
        for n in [1, 2] {
            heavy.put(n, 101, 400, 0.0);
            many.put(n, 101, 1, 0.0);
        }
        assert_eq!((heavy.rests(241.0, |_| false).len(), many.rests(241.0, |_| false).len()), (2, 2));
        for n in [3, 4] {
            assert_eq!((heavy.put(n, 102, 500, 242.0), many.put(n, 102, 1, 242.0)), (vec![], vec![]));
        }
        assert_eq!((heavy.put(5, 103, 400, 243.0), many.put(5, 103, 1, 243.0)), (vec![3], vec![3]));
        for all in [heavy.all, many.all] {
            let tiny = all.iter().filter(|it| it.1.tiny).count();
            assert_eq!((all.len(), tiny), (4, 2));
        }
    }
}
