//! One machine-wide limit on agent CLIs (ticket 1054). A lead may run 3 children and nest 2 deep ([`crate::team`],
//! [`crate::threadtools::MAX_DEPTH`]), and several chats each grow their own tree, so without this a busy machine ran
//! dozens of CLIs. Every agent CLI holds a [`Slot`] for as long as its process lives; a turn past the cap waits, never
//! fails, and reads as waiting ([`AgentSlots::is_waiting`]) so the page can say "waiting for a free slot".
//!
//! A parent keeps its slot while waiting for children. At each depth d, at least MAX_DEPTH - d slots must be free
//! or held deeper than d. Thus if the deepest live CLI needs a child, there is room at the next depth. A leaf
//! waits on no descendants. Progress assumes runnable CLIs finish and idle holders can be reclaimed.
use crate::sync::Mutex;
use crate::threadtools::MAX_DEPTH;
use std::collections::HashMap;
use std::sync::{Arc, LazyLock};
use std::time::Duration;
use tokio::sync::Notify;

/// The fewest CLIs the cap allows: a lead, a child, a grandchild and one more top-level turn.
pub const MIN_CAP: usize = MAX_DEPTH + 2;
/// The most, however big the machine.
pub const MAX_CAP: usize = 16;
/// Warm sessions kept at least (the pool's size before ticket 1058).
pub const MIN_WARM: usize = 4;
/// How long a waiting turn gives the idle CLI it closed to exit before it closes another: a close that never exits
/// cannot keep the turn waiting forever.
pub const RECLAIM_GRACE: Duration = Duration::from_secs(5);
const GIB: u64 = 1 << 30;
// The deepest level always has a slot.
const _: () = assert!(MIN_CAP > MAX_DEPTH);

/// The cap for a machine: one CLI per core and per 2 GiB of RAM, whichever is fewer, within [`MIN_CAP`, `MAX_CAP`].
pub fn cap_for(cores: usize, ram_bytes: u64) -> usize {
    cores
        .min((ram_bytes / (2 * GIB)) as usize)
        .clamp(MIN_CAP, MAX_CAP)
}

/// How many idle CLIs stay warm (ticket 1058): one per 4 GiB of RAM, at least [`MIN_WARM`], never more than `cap`
/// (a warm CLI holds its slot, and a waiting turn closes the least recently used one first).
pub fn warm_cap_for(ram_bytes: u64, cap: usize) -> usize {
    ((ram_bytes / (4 * GIB)) as usize).max(MIN_WARM).min(cap)
}

/// This machine's RAM in bytes (8 GiB when it cannot be read).
pub fn ram_bytes() -> u64 {
    ram_or_default(read_ram())
}

/// The RAM to size by: what the OS reported, or 8 GiB when the read failed.
fn ram_or_default(read: Option<u64>) -> u64 {
    read.filter(|&b| b > 0).unwrap_or(8 * GIB)
}

#[cfg(unix)]
fn read_ram() -> Option<u64> {
    // SAFETY: sysconf only reads system configuration.
    let (pages, size) = unsafe {
        (
            libc::sysconf(libc::_SC_PHYS_PAGES),
            libc::sysconf(libc::_SC_PAGESIZE),
        )
    };
    (pages > 0 && size > 0).then(|| pages as u64 * size as u64)
}

#[cfg(windows)]
fn read_ram() -> Option<u64> {
    use windows::Win32::System::SystemInformation::{GlobalMemoryStatusEx, MEMORYSTATUSEX};
    let mut status = MEMORYSTATUSEX {
        dwLength: std::mem::size_of::<MEMORYSTATUSEX>() as u32,
        ..Default::default()
    };
    // SAFETY: `status` is a live MEMORYSTATUSEX whose dwLength is its own size, as the call requires.
    unsafe { GlobalMemoryStatusEx(&mut status) }
        .ok()
        .map(|()| status.ullTotalPhys)
}

#[cfg(not(any(unix, windows)))]
fn read_ram() -> Option<u64> {
    None
}

/// The app's limiter, sized from this machine's cores and RAM.
pub fn global() -> &'static Arc<AgentSlots> {
    static GLOBAL: LazyLock<Arc<AgentSlots>> = LazyLock::new(|| {
        let cores = std::thread::available_parallelism().map_or(4, |n| n.get());
        // SEQUENCE_AGENT_CAP (tests): a smaller machine, never below the floor every tree needs.
        let cap = std::env::var("SEQUENCE_AGENT_CAP")
            .ok()
            .and_then(|v| v.parse::<usize>().ok())
            .map_or_else(
                || cap_for(cores, ram_bytes()),
                |c| c.clamp(MIN_CAP, MAX_CAP),
            );
        AgentSlots::new(cap)
    });
    &GLOBAL
}

struct State {
    cap: usize,
    /// The most slots ever held at once (tests, measurements).
    peak: usize,
    /// Threads with a turn waiting for a slot, and how many.
    waiting: HashMap<i64, usize>,
    /// One record per live process. Renewal gets a fresh record so an old probe can only release its own slot.
    slots: Vec<Arc<SlotInner>>,
}

impl State {
    fn index_of(&self, inner: &Arc<SlotInner>) -> Option<usize> {
        self.slots.iter().position(|s| Arc::ptr_eq(s, inner))
    }
}

/// What a waiting turn calls to free an idle CLI's slot: `Some(true)` when it began closing one, `Some(false)` when it
/// has none, `None` when its owner is gone (the hook is then dropped).
pub type Reclaim = Box<dyn Fn() -> Option<bool> + Send + Sync>;

pub struct AgentSlots {
    state: Mutex<State>,
    freed: Notify,
    reclaim: Mutex<Vec<Reclaim>>,
}

/// A nonblocking answer to "is the process holding this slot gone?" The provider owns the child handle.
pub type DeadProbe = Box<dyn Fn() -> bool + Send + Sync>;

struct SlotInner {
    depth: usize,
    dead: Mutex<Option<DeadProbe>>,
}

/// One running agent CLI's claim; the slot frees when its process exits ([`Slot::release`], ticket 1091), when its
/// death probe is reaped, or when it drops, whichever is first, and only once.
pub struct Slot(Arc<AgentSlots>, Mutex<Arc<SlotInner>>);

impl Slot {
    /// Free the slot now (the CLI has exited) though the claim lives on; a second call, and the drop after it, do nothing.
    pub fn release(&self) {
        self.0.release_inner(&self.1.lock().unwrap());
    }
    /// Register the process liveness probe a waiting cap reaps by. The probe must never block; when the holder's lock
    /// is busy it answers alive, so a close in progress is never mistaken for a leak.
    pub fn watch_dead(&self, dead: DeadProbe) {
        let inner = self.1.lock().unwrap().clone();
        *inner.dead.lock().unwrap() = Some(dead);
    }
    /// A fork replaces the CLI at the same delegation depth, even after its old process exited.
    pub async fn renew_for_fork(&self) -> bool {
        let depth = self.1.lock().unwrap().depth;
        self.renew(0, depth as u32).await
    }
    /// Count this claim again after [`Slot::release`] (a dead session's CLI started anew: a fork), waiting for a slot at
    /// `depth` like [`AgentSlots::acquire`]; a claim still counted is left as it is. True when it was counted again.
    pub async fn renew(&self, thread: i64, depth: u32) -> bool {
        let old = self.1.lock().unwrap().clone();
        if self.0.state.lock().unwrap().index_of(&old).is_some() {
            return false;
        }
        let mut fresh = self.0.acquire(thread, depth).await;
        let mut current = self.1.lock().unwrap();
        if !Arc::ptr_eq(&current, &old) {
            return false;
        }
        // Move the whole claim, including its depth. Dropping the already released record is a no-op.
        std::mem::swap(&mut *current, fresh.1.get_mut().unwrap());
        true
    }
}

impl Drop for Slot {
    fn drop(&mut self) {
        self.release();
    }
}

/// A thread's turn marked as waiting until this drops (also when the wait is cancelled).
pub struct Waiting(Arc<AgentSlots>, i64);

impl Drop for Waiting {
    fn drop(&mut self) {
        let mut st = self.0.state.lock().unwrap();
        if let Some(n) = st.waiting.get_mut(&self.1) {
            *n -= 1;
            if *n == 0 {
                st.waiting.remove(&self.1);
            }
        }
    }
}

impl AgentSlots {
    pub fn new(cap: usize) -> Arc<Self> {
        Arc::new(AgentSlots {
            state: Mutex::new(State {
                cap: cap.max(1),
                peak: 0,
                waiting: HashMap::new(),
                slots: Vec::new(),
            }),
            freed: Notify::new(),
            reclaim: Mutex::new(Vec::new()),
        })
    }
    /// Let waiting turns close an idle CLI (an app's warm sessions) to free its slot.
    pub fn on_wait(&self, hook: Reclaim) {
        self.reclaim.lock().unwrap().push(hook);
    }
    fn release_inner(&self, inner: &Arc<SlotInner>) -> bool {
        let mut st = self.state.lock().unwrap();
        let Some(index) = st.index_of(inner) else {
            return false;
        };
        st.slots.swap_remove(index);
        drop(st);
        self.freed.notify_waiters();
        true
    }
    /// Free every slot whose process probe says its holder is gone; whether one was reaped. Runs ahead of the warm
    /// pool's LRU close: a dead CLI's own slot comes back without evicting a live warm session.
    fn reap_dead(&self) -> bool {
        let live = self.state.lock().unwrap().slots.clone();
        let mut reaped = false;
        for inner in live {
            let dead = inner
                .dead
                .lock()
                .unwrap()
                .as_ref()
                .is_some_and(|probe| probe());
            if dead {
                reaped |= self.release_inner(&inner);
            }
        }
        reaped
    }
    /// Ask the hooks, in order, to close one idle CLI; whether one began closing.
    fn reclaim_one(&self) -> bool {
        let mut hooks = self.reclaim.lock().unwrap();
        let mut freed = false;
        hooks.retain(|h| match (!freed).then(h) {
            Some(None) => false,
            Some(Some(f)) => {
                freed = f;
                true
            }
            None => true,
        });
        freed
    }
    pub fn cap(&self) -> usize {
        self.state.lock().unwrap().cap
    }
    pub fn running(&self) -> usize {
        self.state.lock().unwrap().slots.len()
    }
    pub fn peak(&self) -> usize {
        self.state.lock().unwrap().peak
    }
    /// Change the cap (tests, measurements); slots already held stay.
    pub fn set_cap(&self, cap: usize) {
        self.state.lock().unwrap().cap = cap.max(1);
        self.freed.notify_waiters();
    }
    /// Whether a turn of `thread` is waiting for a free slot.
    pub fn is_waiting(&self, thread: i64) -> bool {
        self.state.lock().unwrap().waiting.contains_key(&thread)
    }
    /// Whether any turn waits: a finished turn then closes its CLI instead of keeping it warm.
    pub fn has_waiters(&self) -> bool {
        !self.state.lock().unwrap().waiting.is_empty()
    }
    /// Mark a turn of `thread` as waiting until the guard drops.
    pub fn waiting(self: &Arc<Self>, thread: i64) -> Waiting {
        *self
            .state
            .lock()
            .unwrap()
            .waiting
            .entry(thread)
            .or_default() += 1;
        Waiting(self.clone(), thread)
    }
    /// A slot for a CLI at `depth` now, or `None` when it would not leave the deeper levels their reserve.
    pub fn try_acquire(self: &Arc<Self>, depth: u32) -> Option<Slot> {
        let depth = (depth as usize).min(MAX_DEPTH);
        let mut st = self.state.lock().unwrap();
        let mut counts = [0usize; MAX_DEPTH + 1];
        counts[depth] = 1;
        for slot in &st.slots {
            counts[slot.depth] += 1;
        }
        let mut through = 0;
        for (level, count) in counts.into_iter().enumerate() {
            through += count;
            if through > st.cap.saturating_sub(MAX_DEPTH - level) {
                return None;
            }
        }
        let inner = Arc::new(SlotInner {
            depth,
            dead: Mutex::new(None),
        });
        st.slots.push(inner.clone());
        st.peak = st.peak.max(st.slots.len());
        Some(Slot(self.clone(), Mutex::new(inner)))
    }
    /// A standalone session has no chat to mark queued and never waits for a child.
    pub async fn acquire_unthreaded(self: &Arc<Self>) -> Slot {
        self.acquire(0, MAX_DEPTH as u32).await
    }

    /// Wait for a slot for a CLI of `thread` at `depth`; the thread reads as waiting meanwhile. Finding none free, it
    /// closes the least recently used idle CLI ([`AgentSlots::on_wait`]) and waits for that one to exit before it
    /// closes another, up to [`RECLAIM_GRACE`].
    pub async fn acquire(self: &Arc<Self>, thread: i64, depth: u32) -> Slot {
        if let Some(slot) = self.try_acquire(depth) {
            return slot;
        }
        // Marked waiting before reclaiming: a session parked after this reads the waiter and closes itself.
        let _waiting = self.waiting(thread);
        // While the CLI this turn closed is still exiting, until when it is given to.
        let mut closing_until: Option<tokio::time::Instant> = None;
        loop {
            let freed = self.freed.notified();
            tokio::pin!(freed);
            freed.as_mut().enable();
            if let Some(slot) = self.try_acquire(depth) {
                return slot;
            }
            self.reap_dead();
            if let Some(slot) = self.try_acquire(depth) {
                return slot;
            }
            let now = tokio::time::Instant::now();
            if closing_until.is_none_or(|until| now >= until) && self.reclaim_one() {
                closing_until = Some(now + RECLAIM_GRACE);
            }
            // A dead process does not notify this waiter itself (its driver may be hung before it emits Exit), so the
            // reap probes again at the same cadence the drivers poll their children. A freed slot ends the close.
            if tokio::time::timeout(Duration::from_millis(250), freed)
                .await
                .is_ok()
            {
                closing_until = None;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    #[test]
    fn the_cap_follows_cores_and_ram_with_a_floor_and_a_ceiling() {
        assert_eq!(cap_for(10, 24 * GIB), 10);
        assert_eq!(cap_for(8, 8 * GIB), 4, "8 GiB: one per 2 GiB");
        assert_eq!(cap_for(2, 64 * GIB), MIN_CAP);
        assert_eq!(cap_for(1, 0), MIN_CAP);
        assert_eq!(cap_for(64, 512 * GIB), MAX_CAP);
        let cap = cap_for(
            std::thread::available_parallelism().map_or(4, |n| n.get()),
            ram_bytes(),
        );
        assert_eq!(global().cap(), cap);
    }

    #[test]
    fn the_warm_pool_follows_ram_and_stays_within_the_cap() {
        assert_eq!(warm_cap_for(8 * GIB, 4), MIN_WARM);
        assert_eq!(warm_cap_for(24 * GIB, 10), 6);
        assert_eq!(warm_cap_for(64 * GIB, 16), 16);
        assert_eq!(warm_cap_for(128 * GIB, 10), 10, "never more than the cap");
        assert!(ram_bytes() >= GIB);
    }

    #[test]
    fn the_ram_read_from_the_os_sizes_the_cap_and_8_gib_stands_in_only_when_it_failed() {
        // A 16-core, 64 GiB Windows PC sized as 8 GiB ran 4 CLIs and kept 4 warm, not 16 and 16.
        assert_eq!(ram_or_default(Some(64 * GIB)), 64 * GIB);
        assert_eq!(cap_for(16, ram_or_default(Some(64 * GIB))), 16);
        assert_eq!(warm_cap_for(ram_or_default(Some(64 * GIB)), 16), 16);
        assert_eq!(ram_or_default(None), 8 * GIB);
        assert_eq!(
            ram_or_default(Some(0)),
            8 * GIB,
            "a zero read is a failed one"
        );
    }

    #[test]
    fn a_parent_can_resume_with_two_live_children() {
        let s = AgentSlots::new(4);
        let parent = s.try_acquire(0).unwrap();
        let children = [s.try_acquire(1).unwrap(), s.try_acquire(1).unwrap()];
        drop(parent);
        assert_eq!(s.running(), 2);
        let resumed = s.try_acquire(0).expect("children already hold their slots");
        assert!(s.try_acquire(0).is_none());
        assert!(s.try_acquire(1).is_none());
        let leaf = s.try_acquire(2).expect("a grandchild can still run");
        assert_eq!(s.running(), 4);
        drop((children, resumed, leaf));
        assert_eq!(s.running(), 0);
    }

    #[test]
    fn every_admission_order_respects_each_depth_limit() {
        fn visit(s: &Arc<AgentSlots>, mut counts: [usize; 3]) {
            let cap = s.cap();
            for depth in 0..=MAX_DEPTH {
                counts[depth] += 1;
                let [roots, children, leaves] = counts;
                let fits = roots <= cap.saturating_sub(2)
                    && roots + children < cap
                    && roots + children + leaves <= cap;
                let slot = s.try_acquire(depth as u32);
                assert_eq!(slot.is_some(), fits, "cap {cap}, counts {counts:?}");
                if let Some(slot) = slot {
                    visit(s, counts);
                    drop(slot);
                }
                counts[depth] -= 1;
                assert_eq!(s.running(), counts.iter().sum::<usize>());
                assert!(s.peak() <= cap);
            }
        }
        for cap in 1..=MIN_CAP + 1 {
            visit(&AgentSlots::new(cap), [0; 3]);
        }
    }

    #[tokio::test]
    async fn renewal_counts_the_new_depth_and_only_the_new_process_probe() {
        let s = AgentSlots::new(4);
        let slot = s.try_acquire(0).unwrap();
        slot.watch_dead(Box::new(|| true));
        slot.release();
        assert!(slot.renew(1, 1).await);
        assert!(!slot.renew(1, 0).await);
        assert!(!s.reap_dead(), "the previous process exited");
        let roots = [s.try_acquire(0).unwrap(), s.try_acquire(0).unwrap()];
        assert!(s.try_acquire(1).is_none());
        let standalone = s.acquire_unthreaded().await;
        assert!(s.try_acquire(u32::MAX).is_none());
        slot.watch_dead(Box::new(|| true));
        assert!(s.reap_dead());
        assert_eq!(s.running(), 3);
        let child = s.try_acquire(1).unwrap();
        slot.release();
        assert_eq!(s.running(), 4);
        drop((slot, roots, child, standalone));
        assert_eq!(s.running(), 0);
    }

    #[tokio::test]
    async fn a_top_level_turn_leaves_room_for_the_levels_below() {
        let s = AgentSlots::new(4);
        let a = s.try_acquire(0).unwrap();
        let b = s.try_acquire(0).unwrap();
        assert!(s.try_acquire(0).is_none(), "two stay free for children");
        let c = s.try_acquire(1).unwrap();
        assert!(
            s.try_acquire(1).is_none(),
            "one stays free for a grandchild"
        );
        let d = s.try_acquire(2).unwrap();
        assert_eq!(s.running(), 4);
        drop((a, b, c, d));
        assert_eq!(s.running(), 0);
    }

    #[tokio::test]
    async fn a_turn_over_the_cap_waits_reads_as_waiting_and_runs_when_one_frees() {
        let s = AgentSlots::new(3);
        let held: Vec<Slot> = (0..3).map(|_| s.try_acquire(2).unwrap()).collect();
        let s2 = s.clone();
        let waiter = tokio::spawn(async move { s2.acquire(7, 2).await });
        tokio::time::sleep(Duration::from_millis(20)).await;
        assert!(s.is_waiting(7) && s.has_waiters());
        assert!(!waiter.is_finished());
        drop(held);
        let slot = tokio::time::timeout(Duration::from_secs(5), waiter)
            .await
            .expect("runs once a slot frees")
            .unwrap();
        assert!(!s.is_waiting(7) && !s.has_waiters());
        assert_eq!(s.running(), 1);
        drop(slot);
    }

    /// 1091 slice A: a slot whose probe reports the CLI gone frees for the next turn though its claim is still held;
    /// the warm-session reclaim hook is not asked to evict anything for it.
    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn a_dead_holder_is_reaped_before_the_warm_pool_is_evicted() {
        use std::sync::atomic::{AtomicBool, Ordering};
        let s = AgentSlots::new(1);
        let depth = MAX_DEPTH as u32;
        let dead = Arc::new(AtomicBool::new(false));
        let probe_dead = dead.clone();
        let held = s.try_acquire(depth).expect("the one slot");
        held.watch_dead(Box::new(move || probe_dead.load(Ordering::SeqCst)));
        let reclaimed = Arc::new(AtomicBool::new(false));
        let hook = reclaimed.clone();
        s.on_wait(Box::new(move || {
            hook.store(true, Ordering::SeqCst);
            Some(false)
        }));
        dead.store(true, Ordering::SeqCst);
        let waiting_on = s.clone();
        let waiter = tokio::spawn(async move { waiting_on.acquire(7, depth).await });
        let slot = tokio::time::timeout(Duration::from_secs(3), waiter)
            .await
            .expect("the dead slot is reaped without its claim dropping")
            .unwrap();
        assert_eq!(s.running(), 1, "only the new claim is counted");
        assert!(
            !reclaimed.load(Ordering::SeqCst),
            "no warm session is evicted"
        );
        drop((held, slot));
        assert_eq!(s.running(), 0, "the reaped claim frees nothing twice");
    }

    /// The idle CLIs' slots, how many were closed, and the slots of closed CLIs still exiting.
    type IdlePool = (
        Arc<Mutex<Vec<Slot>>>,
        Arc<Mutex<usize>>,
        tokio::sync::mpsc::UnboundedReceiver<Slot>,
    );

    /// Two idle CLIs hold both slots. Closing one sends its slot out: it frees when the receiver drops it, as a closed
    /// CLI's does when its process exits.
    fn idle_pool(s: &Arc<AgentSlots>) -> IdlePool {
        let depth = MAX_DEPTH as u32;
        let idle: Vec<Slot> = (0..2).map(|_| s.try_acquire(depth).unwrap()).collect();
        let idle = Arc::new(Mutex::new(idle));
        let closes = Arc::new(Mutex::new(0));
        let (pool, count) = (idle.clone(), closes.clone());
        let (exits, closed) = tokio::sync::mpsc::unbounded_channel();
        s.on_wait(Box::new(move || {
            let Some(slot) = pool.lock().unwrap().pop() else {
                return Some(false);
            };
            *count.lock().unwrap() += 1;
            let _ = exits.send(slot);
            Some(true)
        }));
        (idle, closes, closed)
    }

    /// A waiting turn closes one idle CLI and waits for it to exit, however slowly: it never closes a second one
    /// meanwhile (a busy machine whose CLI took over 250 ms to exit lost two warm sessions for one turn).
    #[tokio::test(start_paused = true)]
    async fn a_waiting_turn_closes_one_idle_cli_however_slowly_it_exits() {
        let s = AgentSlots::new(2);
        let (idle, closes, mut closed) = idle_pool(&s);
        // Each closed CLI takes two seconds to exit.
        tokio::spawn(async move {
            while let Some(slot) = closed.recv().await {
                tokio::time::sleep(Duration::from_secs(2)).await;
                drop(slot);
            }
        });
        let slot = s.acquire(7, MAX_DEPTH as u32).await;
        assert_eq!(*closes.lock().unwrap(), 1, "one idle CLI closed");
        assert_eq!(idle.lock().unwrap().len(), 1, "the other stays warm");
        assert_eq!(s.running(), 2);
        drop(slot);
    }

    /// A closed CLI that never exits does not keep the turn waiting forever: past the grace it closes another.
    #[tokio::test(start_paused = true)]
    async fn a_close_that_never_exits_gives_way_to_another_after_the_grace() {
        let s = AgentSlots::new(2);
        let (_idle, closes, mut closed) = idle_pool(&s);
        let waiter = s.clone();
        let slot = tokio::spawn(async move { waiter.acquire(7, MAX_DEPTH as u32).await });
        let hung = closed.recv().await.expect("the first close");
        let first = tokio::time::Instant::now();
        let second = closed.recv().await.expect("a second close");
        assert!(first.elapsed() >= RECLAIM_GRACE, "not before the grace");
        drop(second);
        let slot = slot.await.unwrap();
        assert_eq!(*closes.lock().unwrap(), 2);
        drop((hung, slot));
    }
}
