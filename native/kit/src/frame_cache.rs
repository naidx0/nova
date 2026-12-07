//! Caches whose rule is that nothing on screen is evicted. Each entry carries the frame it was last drawn in and the
//! views that drew it. Once a cache holds more than its budget, each frame evicts, oldest first, the entries no view on
//! screen still shows: a view that drew again without asking for one, or a view no longer drawn. A cached view whose
//! last frame is reused asked for nothing new, so it keeps its entries. What is on screen is the floor, the budget
//! bounds the rest.

use std::borrow::Borrow;
use std::cell::RefCell;
use std::collections::hash_map::{Entry as Slot, HashMap};
use std::hash::Hash;
use std::sync::Arc;
use std::thread::LocalKey;

use gpui::{App, Entity, EntityId, RenderImage, WeakEntity, Window};

/// What an entry counts against its cache's budget, and how it leaves.
pub trait Held {
    fn cost(&self) -> usize;
    fn release(self, cx: &mut App);
}

/// What a picture that could not be decoded counts against the budget, so failed decodes cannot pile up for free.
pub const FAILED_COST: usize = 64 << 10;

/// A decoded picture costs its bytes and leaves the GPU's atlas with the cache.
impl Held for Option<Arc<RenderImage>> {
    fn cost(&self) -> usize {
        self.as_ref().map_or(FAILED_COST, |r| (0..r.frame_count()).filter_map(|i| r.as_bytes(i)).map(<[u8]>::len).sum())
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
    /// The views that drew it ([`after_frame`]).
    owners: Vec<EntityId>,
}

/// A view that drew from a cache: the frame it last did, and a token that lives while the view is on screen (an
/// element state of its own, which a reused cached frame carries over).
struct Drew {
    seen: u64,
    shown: WeakEntity<()>,
}

/// The most views an entry remembers; one more drops the oldest.
const OWNERS: usize = 4;
/// The most keys waiting for a view.
const PENDING: usize = 4096;

pub struct FrameCache<K, V> {
    entries: HashMap<K, Entry<V>>,
    budget: usize,
    held: usize,
    /// The frame entries are stamped with; it moves on at each sweep, once a frame that drew from the cache.
    now: u64,
    armed: bool,
    made: usize,
    /// Keys asked for since the last [`after_frame`], which hands them to the view drawing.
    pending: Vec<K>,
    views: HashMap<EntityId, Drew>,
}

impl<K: Eq + Hash + Clone, V: Held> FrameCache<K, V> {
    pub fn new(budget: usize) -> Self {
        Self { entries: HashMap::new(), budget, held: 0, now: 0, armed: false, made: 0, pending: Vec::new(), views: HashMap::new() }
    }

    /// `key`'s value, made by `make` when it is not held, stamped as drawn in this frame.
    pub fn entry(&mut self, key: K, make: impl FnOnce() -> V) -> &mut V {
        // A caller that never hands its keys to a view ([`after_frame`]) must not grow the list.
        if self.pending.len() >= PENDING {
            self.pending.clear();
        }
        self.pending.push(key.clone());
        let e = match self.entries.entry(key) {
            Slot::Occupied(o) => o.into_mut(),
            Slot::Vacant(v) => {
                let value = make();
                let cost = value.cost();
                self.held += cost;
                self.made += 1;
                v.insert(Entry { value, cost, drawn: self.now, owners: Vec::new() })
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

    /// The keys asked for since the last call now belong to `view`, which drew in this frame.
    fn drew(&mut self, view: EntityId, shown: WeakEntity<()>) {
        for k in std::mem::take(&mut self.pending) {
            if let Some(e) = self.entries.get_mut(&k) {
                if !e.owners.contains(&view) {
                    if e.owners.len() == OWNERS {
                        e.owners.remove(0);
                    }
                    e.owners.push(view);
                }
            }
        }
        self.views.insert(view, Drew { seen: self.now, shown });
    }

    /// Whether `e` is on screen: drawn in this frame, or kept by a view still shown that has not drawn since.
    fn on_screen(&self, e: &Entry<V>) -> bool {
        e.drawn >= self.now || e.owners.iter().any(|v| self.views.get(v).is_some_and(|d| d.seen <= e.drawn && d.shown.upgrade().is_some()))
    }

    /// Over budget, evicts the entries not on screen, oldest first, until back under; then a new frame starts.
    /// Returns what left.
    pub fn sweep(&mut self) -> Vec<V> {
        self.armed = false;
        self.views.retain(|_, d| d.shown.upgrade().is_some());
        let mut out = Vec::new();
        if self.held > self.budget {
            let mut stale: Vec<(u64, K)> = self.entries.iter().filter(|(_, e)| !self.on_screen(e)).map(|(k, e)| (e.drawn, k.clone())).collect();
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

/// Call while a view draws from `cache`, after it asked for its entries: they belong to that view now. Once a frame,
/// when the update that draws it ends, the cache is swept ([`FrameCache::sweep`]).
pub fn after_frame<K, V>(cache: &'static LocalKey<RefCell<FrameCache<K, V>>>, window: &mut Window, cx: &mut App)
where
    K: Eq + Hash + Clone + 'static,
    V: Held + 'static,
{
    let view = window.current_view();
    let token: Entity<()> = window.use_keyed_state(gpui::ElementId::NamedInteger("frame-cache".into(), cache as *const LocalKey<RefCell<FrameCache<K, V>>> as usize as u64), cx, |_, _| ());
    let arm = cache.with_borrow_mut(|c| {
        c.drew(view, token.downgrade());
        let arm = !c.armed;
        c.armed = true;
        arm
    });
    if arm {
        cx.defer(move |cx| {
            for v in cache.with_borrow_mut(FrameCache::sweep) {
                v.release(cx);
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
