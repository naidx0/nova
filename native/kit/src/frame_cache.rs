//! Caches whose rule is that nothing on screen is evicted. Each entry carries the frame it was last drawn in and the
//! views that drew it. Once a cache holds more than its budget, each frame evicts, oldest first, the entries no view on
//! screen still shows: a view that drew again without asking for one, or a view no longer drawn. A cached view whose
//! last frame is reused asked for nothing new, so it keeps its entries. What is on screen is the floor, the budget
//! bounds the rest.

use std::borrow::Borrow;
use std::cell::{Cell, RefCell};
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
    /// The views that drew it, each with the render it did so in.
    owners: Vec<(EntityId, u64)>,
}

/// A view that draws from the caches: how many times it has rendered while asking, the frame it last did, and a token
/// that lives while the view is on screen (an element state of its own, which a reused cached frame carries over).
struct Shown {
    render: u64,
    frame: u64,
    token: WeakEntity<()>,
}

/// One cache's sweep, run with the frame being closed.
type Sweep = Box<dyn Fn(u64, &mut App)>;

thread_local! {
    /// The frame entries are stamped with; it moves on at each sweep.
    static FRAME: Cell<u64> = const { Cell::new(0) };
    static ARMED: Cell<bool> = const { Cell::new(false) };
    static VIEWS: RefCell<HashMap<EntityId, Shown>> = RefCell::new(HashMap::new());
    /// Every cache read from so far, swept together once a frame.
    static SWEEPS: RefCell<Vec<Sweep>> = RefCell::new(Vec::new());
}

/// The view drawing now, as the caches know it. Made while it draws ([`Drawer::new`]); a read through it makes the
/// entry that view's, whatever order the view asks in.
#[derive(Clone, Copy, Debug)]
pub struct Drawer {
    view: EntityId,
    render: u64,
}

impl Drawer {
    /// The view drawing now. The first call in a frame counts a new render of that view and arms the sweep that runs
    /// when the update drawing the frame ends.
    pub fn new(window: &mut Window, cx: &mut App) -> Self {
        let view = window.current_view();
        let frame = FRAME.get();
        let known = VIEWS.with_borrow(|v| v.get(&view).filter(|s| s.frame == frame).map(|s| s.render));
        let render = match known {
            Some(r) => r,
            None => {
                let token: Entity<()> = window.use_keyed_state("frame-cache", cx, |_, _| ());
                VIEWS.with_borrow_mut(|v| {
                    let s = v.entry(view).or_insert(Shown { render: 0, frame, token: token.downgrade() });
                    s.render += 1;
                    s.frame = frame;
                    s.token = token.downgrade();
                    s.render
                })
            }
        };
        if !ARMED.replace(true) {
            cx.defer(sweep_all);
        }
        Self { view, render }
    }
}

/// Whether `view` is on screen and has not rendered since `render`.
fn showing(view: EntityId, render: u64) -> bool {
    VIEWS.with_borrow(|v| v.get(&view).is_some_and(|s| s.render == render && s.token.upgrade().is_some()))
}

fn sweep_all(cx: &mut App) {
    ARMED.set(false);
    let now = FRAME.get();
    let sweeps = SWEEPS.take();
    for s in &sweeps {
        s(now, cx);
    }
    SWEEPS.with_borrow_mut(|later| {
        let mut all = sweeps;
        all.append(later);
        *later = all;
    });
    VIEWS.with_borrow_mut(|v| v.retain(|_, s| s.token.upgrade().is_some()));
    FRAME.set(now + 1);
}

pub struct FrameCache<K, V> {
    entries: HashMap<K, Entry<V>>,
    budget: usize,
    held: usize,
    made: usize,
    /// Whether it is among the caches swept each frame.
    listed: bool,
}

impl<K: Eq + Hash + Clone, V: Held> FrameCache<K, V> {
    pub fn new(budget: usize) -> Self {
        Self { entries: HashMap::new(), budget, held: 0, made: 0, listed: false }
    }

    /// `key`'s value, made by `make` when it is not held, stamped as drawn in frame `now` by `by`.
    fn entry(&mut self, key: K, now: u64, by: Option<Drawer>, make: impl FnOnce() -> V) -> &mut V {
        let e = match self.entries.entry(key) {
            Slot::Occupied(o) => o.into_mut(),
            Slot::Vacant(v) => {
                let value = make();
                let cost = value.cost();
                self.held += cost;
                self.made += 1;
                v.insert(Entry { value, cost, drawn: now, owners: Vec::new() })
            }
        };
        e.drawn = now;
        if let Some(d) = by {
            // An owner that has rendered since, or left the screen, no longer shows it.
            e.owners.retain(|&(v, r)| v != d.view && showing(v, r));
            e.owners.push((d.view, d.render));
        }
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

    /// Over budget, evicts the entries not on screen in frame `now`, oldest first, until back under: on screen is
    /// drawn in `now`, or kept by a view `shown` says still shows it. Returns what left.
    fn sweep(&mut self, now: u64, shown: impl Fn(EntityId, u64) -> bool) -> Vec<V> {
        let mut out = Vec::new();
        if self.held > self.budget {
            let on_screen = |e: &Entry<V>| e.drawn >= now || e.owners.iter().any(|&(v, r)| shown(v, r));
            let mut stale: Vec<(u64, K)> = self.entries.iter().filter(|(_, e)| !on_screen(e)).map(|(k, e)| (e.drawn, k.clone())).collect();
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
        out
    }
}

/// `key`'s value in `cache` for the view `by` draws, made by `make` when it is not held, passed to `f`. The entry is
/// that view's while it shows it, and the cache is swept with the others once the frame is drawn.
pub fn read<K, V, R>(cache: &'static LocalKey<RefCell<FrameCache<K, V>>>, key: K, by: Drawer, make: impl FnOnce() -> V, f: impl FnOnce(&mut V) -> R) -> R
where
    K: Eq + Hash + Clone + 'static,
    V: Held + 'static,
{
    let (r, list) = cache.with_borrow_mut(|c| {
        let list = !std::mem::replace(&mut c.listed, true);
        (f(c.entry(key, FRAME.get(), Some(by), make)), list)
    });
    if list {
        SWEEPS.with_borrow_mut(|s| {
            s.push(Box::new(move |now, cx| {
                for v in cache.with_borrow_mut(|c| c.sweep(now, showing)) {
                    v.release(cx);
                }
            }))
        });
    }
    r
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
        let none = |_: EntityId, _: u64| false;
        c.entry(0, 0, None, || Cost(4));
        c.sweep(0, none);
        c.entry(1, 1, None, || Cost(4));
        c.sweep(1, none);
        c.entry(2, 2, None, || Cost(4));
        c.entry(3, 2, None, || Cost(4));
        c.set_budget(12);
        let gone: Vec<usize> = c.sweep(2, none).iter().map(|v| v.0).collect();
        assert_eq!(gone, [4], "one leaves, which brings it back under");
        assert!(c.get(&0).is_none() && c.get(&1).is_some(), "the oldest drawn leaves first");
        c.entry(2, 3, None, || Cost(4));
        c.entry(3, 3, None, || Cost(4));
        c.set_budget(0);
        assert_eq!(c.sweep(3, none).len(), 1, "only the undrawn one leaves");
        assert!(c.get(&2).is_some() && c.get(&3).is_some(), "what was drawn stays, over budget or not");
        assert_eq!(c.held(), 8);
        assert_eq!(c.made(), 4, "a held key is never made again");
    }

    /// Under budget a sweep evicts nothing, drawn or not.
    #[test]
    fn under_budget_nothing_leaves() {
        let mut c: FrameCache<u32, Cost> = FrameCache::new(100);
        for k in 0..4 {
            c.entry(k, 0, None, || Cost(4));
        }
        c.sweep(0, |_, _| false);
        assert!(c.sweep(1, |_, _| false).is_empty());
        assert_eq!(c.len(), 4);
    }
}
