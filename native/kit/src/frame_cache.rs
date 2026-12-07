//! Caches whose rule is that nothing the current frame draws is evicted. Each entry carries the frame it was last
//! drawn in; once a cache holds more than its budget, the frame after evicts the entries the last frames did not draw,
//! oldest first, until it is back under. What is on screen is the floor, the budget bounds the rest.

use std::borrow::Borrow;
use std::cell::RefCell;
use std::collections::hash_map::{Entry as Slot, HashMap};
use std::collections::HashSet;
use std::hash::Hash;
use std::sync::Arc;
use std::thread::LocalKey;

use gpui::{App, EntityId, RenderImage, Window};

/// What an entry counts against its cache's budget, and how it leaves.
pub trait Held {
    fn cost(&self) -> usize;
    fn release(self, cx: &mut App);
}

/// A decoded picture costs its bytes and leaves the GPU's atlas with the cache.
impl Held for Option<Arc<RenderImage>> {
    fn cost(&self) -> usize {
        self.as_ref().map_or(0, |r| (0..r.frame_count()).filter_map(|i| r.as_bytes(i)).map(<[u8]>::len).sum())
    }
    fn release(self, cx: &mut App) {
        if let Some(r) = self {
            cx.drop_image(r, None);
        }
    }
}

struct Entry<V> {
    value: V,
    cost: usize,
    drawn: u64,
}

pub struct FrameCache<K, V> {
    entries: HashMap<K, Entry<V>>,
    budget: usize,
    held: usize,
    /// The frame entries are stamped with; it moves on at each sweep.
    now: u64,
    armed: bool,
    made: usize,
    /// The views that drew from it since it last let something go: they draw again then, so a cached one never shows
    /// an evicted picture's emptied atlas tile.
    users: HashSet<EntityId>,
}

impl<K: Eq + Hash + Clone, V: Held> FrameCache<K, V> {
    pub fn new(budget: usize) -> Self {
        Self { entries: HashMap::new(), budget, held: 0, now: 0, armed: false, made: 0, users: HashSet::new() }
    }

    /// `key`'s value, made by `make` when it is not held, stamped as drawn in this frame.
    pub fn entry(&mut self, key: K, make: impl FnOnce() -> V) -> &mut V {
        let e = match self.entries.entry(key) {
            Slot::Occupied(o) => o.into_mut(),
            Slot::Vacant(v) => {
                let value = make();
                let cost = value.cost();
                self.held += cost;
                self.made += 1;
                v.insert(Entry { value, cost, drawn: self.now })
            }
        };
        e.drawn = self.now;
        &mut e.value
    }

    /// `key`'s value without stamping it.
    pub fn get<Q: ?Sized + Hash + Eq>(&self, key: &Q) -> Option<&V>
    where
        K: Borrow<Q>,
    {
        self.entries.get(key).map(|e| &e.value)
    }

    pub fn len(&self) -> usize {
        self.entries.len()
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    /// How many values it has made (a decode each, for a picture).
    pub fn made(&self) -> usize {
        self.made
    }

    /// What its entries cost together.
    pub fn held(&self) -> usize {
        self.held
    }

    pub fn set_budget(&mut self, budget: usize) {
        self.budget = budget;
    }

    /// Over budget, evicts the entries not drawn since the last sweep, oldest first, until back under; then a new
    /// frame starts. Returns what left.
    pub fn sweep(&mut self) -> Vec<V> {
        self.armed = false;
        let mut out = Vec::new();
        if self.held > self.budget {
            let mut stale: Vec<(u64, K)> = self.entries.iter().filter(|(_, e)| e.drawn < self.now).map(|(k, e)| (e.drawn, k.clone())).collect();
            stale.sort_by_key(|(drawn, _)| *drawn);
            for (_, k) in stale {
                if self.held <= self.budget {
                    break;
                }
                if let Some(e) = self.entries.remove(&k) {
                    self.held -= e.cost;
                    out.push(e.value);
                }
            }
        }
        self.now += 1;
        out
    }
}

/// Call while a view draws from `cache`: once it holds more than its budget, it is swept ([`FrameCache::sweep`]) as
/// soon as this frame is drawn, and when that let something go, the views that drew from it draw again.
pub fn after_frame<K, V>(cache: &'static LocalKey<RefCell<FrameCache<K, V>>>, window: &Window, cx: &mut App)
where
    K: Eq + Hash + Clone + 'static,
    V: Held + 'static,
{
    let view = window.current_view();
    let arm = cache.with_borrow_mut(|c| {
        c.users.insert(view);
        let arm = !c.armed && c.held > c.budget;
        c.armed |= arm;
        arm
    });
    // Deferred, it runs once the window's update that draws this frame ends (no platform frame needed).
    if arm {
        cx.defer(move |cx| {
            let (gone, users) = cache.with_borrow_mut(|c| {
                let gone = c.sweep();
                let users = if gone.is_empty() { HashSet::new() } else { std::mem::take(&mut c.users) };
                (gone, users)
            });
            for v in gone {
                v.release(cx);
            }
            for id in users {
                cx.notify(id);
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Cost(usize);
    impl Held for Cost {
        fn cost(&self) -> usize {
            self.0
        }
        fn release(self, _: &mut App) {}
    }

    /// Over budget, a sweep evicts the entries not drawn since the last one, oldest first, only until the cache is back
    /// under; the entries drawn now stay however far over it they are.
    #[test]
    fn a_sweep_evicts_the_oldest_undrawn_and_never_what_was_drawn() {
        let mut c: FrameCache<u32, Cost> = FrameCache::new(100);
        c.entry(0, || Cost(4));
        c.sweep();
        c.entry(1, || Cost(4));
        c.sweep();
        c.entry(2, || Cost(4));
        c.entry(3, || Cost(4));
        c.set_budget(12);
        let gone: Vec<usize> = c.sweep().iter().map(|v| v.0).collect();
        assert_eq!(gone, [4], "one leaves, which brings it back under");
        assert!(c.get(&0).is_none() && c.get(&1).is_some(), "the oldest drawn leaves first");
        c.entry(2, || Cost(4));
        c.entry(3, || Cost(4));
        c.set_budget(0);
        assert_eq!(c.sweep().len(), 1, "only the undrawn one leaves");
        assert!(c.get(&2).is_some() && c.get(&3).is_some(), "what was drawn stays, over budget or not");
        assert_eq!(c.held(), 8);
        assert_eq!(c.made(), 4, "a held key is never made again");
    }

    /// Under budget a sweep evicts nothing, drawn or not.
    #[test]
    fn under_budget_nothing_leaves() {
        let mut c: FrameCache<u32, Cost> = FrameCache::new(100);
        for k in 0..4 {
            c.entry(k, || Cost(4));
        }
        c.sweep();
        assert!(c.sweep().is_empty());
        assert_eq!(c.len(), 4);
    }
}
