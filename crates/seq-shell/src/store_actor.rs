//! The UI's reads of the chat store, owned by one thread ([`StoreActor`]). The window's thread never locks the store:
//! it sends a typed [`Ask`] and takes the answer, and the sidebar comes back as an `Arc<SidebarSnapshot>` that is
//! rebuilt only when the store changed (SQLite's `data_version`, plus the connection's own change count), ahead of
//! the ask when a write tells the actor ([`StoreActor::changed`]), coalesced over a burst of writes.
//!
//! The owner holds a read-only WAL connection to the writer's file, so an agent holding the writer does not stall a
//! read. A store with no file, or a reader that will not open, is read through the writer, locked on the owner's
//! thread and held weakly so the actor never keeps a dropped store alive. The thread ends with its [`Api`].
use crate::sidebar::{build_sidebar_snapshot, SidebarSnapshot};
use crate::Api;
use sequence_core::sync::Mutex;
use sequence_core::Store;
use std::cell::Cell;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::mpsc::{channel, sync_channel, Receiver, Sender, TryRecvError};
use std::sync::{Arc, LazyLock, Weak};

type Job = Box<dyn FnOnce(&mut Store) + Send>;

/// What the owner thread is asked.
enum Ask {
    /// The sidebar as the store stands now: the kept snapshot when nothing changed since it was built.
    Sidebar(std::sync::mpsc::SyncSender<Arc<SidebarSnapshot>>),
    /// One read on the owner's connection.
    Read(Job),
    /// A write landed: rebuild the sidebar before the window asks.
    Changed,
}

/// The connection the owner reads.
enum Source {
    Own(Box<Store>),
    Writer(Weak<Mutex<Store>>),
}

thread_local! {
    /// Set on an owner thread, so a read asked from inside a read fails at once instead of waiting on itself.
    static OWNER: Cell<usize> = const { Cell::new(0) };
}

/// The owner of the UI's store reads for one [`Api`] (see the module docs).
pub struct StoreActor {
    tx: Mutex<Sender<Ask>>,
    builds: Arc<AtomicUsize>,
}

impl StoreActor {
    /// Start the owner thread on the store file at `path` (else the writer itself).
    fn start(writer: &Arc<Mutex<Store>>, path: Option<String>) -> Arc<Self> {
        let (tx, rx) = channel();
        let builds = Arc::new(AtomicUsize::new(0));
        let me = Arc::new(Self {
            tx: Mutex::new(tx),
            builds: builds.clone(),
        });
        let weak = Arc::downgrade(writer);
        let id = Arc::as_ptr(&me) as usize;
        std::thread::Builder::new()
            .name("nova-store-reads".into())
            .spawn(move || {
                let source = path
                    .and_then(|p| Store::open_read_only(p).ok())
                    .map(Box::new)
                    .map_or(Source::Writer(weak), Source::Own);
                OWNER.with(|o| o.set(id));
                serve(source, rx, &builds);
            })
            .expect("spawn the store reads thread");
        me
    }

    /// Run `f` on the owner's connection and return its value; `None` when `f` panicked or the store is gone. `f`
    /// may borrow from the caller, which waits for it. `f` gets the store: it never asks this actor again (that read
    /// would wait on itself, so it panics).
    pub fn read<'a, T: Send + 'a>(&self, f: impl FnOnce(&Store) -> T + Send + 'a) -> Option<T> {
        assert!(
            OWNER.with(Cell::get) != self as *const _ as usize,
            "a store read inside a store read: use the &Store it was given"
        );
        let (tx, rx) = sync_channel(1);
        let job: Box<dyn FnOnce(&mut Store) + Send + 'a> = Box::new(move |s| {
            let _ = tx.send(f(s));
        });
        // SAFETY: only the lifetime is erased. This thread waits below until the job's reply sender is gone, which is
        // after `f` has run and dropped its captures (or the job was dropped unrun, here or on the owner): no borrow
        // `f` holds is used once `recv` returns, so `'a` outlives every use, as a scoped thread's borrows do.
        let job: Job =
            unsafe { std::mem::transmute::<Box<dyn FnOnce(&mut Store) + Send + 'a>, Job>(job) };
        self.send(Ask::Read(job));
        rx.recv().ok()
    }

    /// [`StoreActor::read`] for a read that can fail: an answer that never came is [`StoreGone`]'s error.
    pub fn try_read<'a, T, E>(
        &self,
        f: impl FnOnce(&Store) -> Result<T, E> + Send + 'a,
    ) -> Result<T, E>
    where
        T: Send + 'a,
        E: Send + 'a + From<StoreGone>,
    {
        self.read(f).unwrap_or_else(|| Err(StoreGone.into()))
    }

    /// The sidebar as the store stands now. Unchanged since the last build, it is that same `Arc`.
    pub fn sidebar(&self) -> Arc<SidebarSnapshot> {
        let (tx, rx) = sync_channel(1);
        self.send(Ask::Sidebar(tx));
        rx.recv()
            .unwrap_or_else(|_| Arc::new(SidebarSnapshot::default()))
    }

    /// A write landed: the owner rebuilds the sidebar before the next ask, once for a burst. Never blocks.
    pub fn changed(&self) {
        self.send(Ask::Changed);
    }

    /// Count the SQLite steps the owner's connection runs from now on (core `Store::count_steps`): a cost test's
    /// counter, read as often as it likes. `None` when the store is gone.
    #[cfg(feature = "testing")]
    pub fn count_steps(&self) -> Option<Box<dyn Fn() -> u64 + Send + Sync>> {
        let (tx, rx) = sync_channel(1);
        let job: Job = Box::new(move |s| {
            let _ = tx.send(s.count_steps().ok());
        });
        self.send(Ask::Read(job));
        let steps = rx.recv().ok()??;
        Some(Box::new(move || steps.get()))
    }

    /// How many sidebar snapshots the owner has built.
    pub fn builds(&self) -> usize {
        self.builds.load(Ordering::Relaxed)
    }

    fn send(&self, ask: Ask) {
        let _ = self.tx.lock().expect("core locks do not poison").send(ask);
    }
}

/// The store's change mark: other connections' commits (`data_version`) and this connection's own writes.
fn mark(s: &Store) -> (i64, u64) {
    s.change_mark().unwrap_or((-1, 0))
}

/// The kept sidebar when the store has not changed since it was built, else a new one.
fn fresh(
    store: &Store,
    kept: &mut Option<((i64, u64), Arc<SidebarSnapshot>)>,
    builds: &AtomicUsize,
) -> Arc<SidebarSnapshot> {
    let now = mark(store);
    match kept {
        Some((m, snap)) if *m == now => snap.clone(),
        _ => {
            let mut snap = build_sidebar_snapshot(store);
            snap.change_mark = Some(now);
            let snap = Arc::new(snap);
            builds.fetch_add(1, Ordering::Relaxed);
            *kept = Some((now, snap.clone()));
            snap
        }
    }
}

fn serve(mut source: Source, rx: Receiver<Ask>, builds: &AtomicUsize) {
    let mut kept: Option<((i64, u64), Arc<SidebarSnapshot>)> = None;
    while let Ok(first) = rx.recv() {
        let mut asks = vec![first];
        // Everything already waiting is one turn: a burst of writes builds once.
        loop {
            match rx.try_recv() {
                Ok(a) => asks.push(a),
                Err(TryRecvError::Empty) => break,
                Err(TryRecvError::Disconnected) => break,
            }
        }
        let writer;
        let mut guard;
        let store: &mut Store = match &mut source {
            Source::Own(s) => s,
            Source::Writer(w) => {
                let Some(w) = w.upgrade() else { return };
                writer = w;
                guard = writer.lock().expect("core locks do not poison");
                &mut guard
            }
        };
        let changed = asks.iter().any(|a| matches!(a, Ask::Changed));
        for ask in asks {
            match ask {
                Ask::Read(job) => {
                    // A read that panics answers `None` (its reply is dropped); the owner keeps serving.
                    let _ =
                        std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| job(&mut *store)));
                }
                Ask::Sidebar(reply) => {
                    let _ = reply.send(fresh(store, &mut kept, builds));
                }
                Ask::Changed => {}
            }
        }
        if changed {
            fresh(store, &mut kept, builds);
        }
    }
}

/// A read that answered nothing: the store is gone or the read panicked.
#[derive(Debug, Clone, Copy)]
pub struct StoreGone;

const GONE: &str = "the store did not answer the read";

impl From<StoreGone> for String {
    fn from(_: StoreGone) -> Self {
        GONE.into()
    }
}

impl From<StoreGone> for sequence_core::chatapi::ApiError {
    fn from(_: StoreGone) -> Self {
        Self {
            code: "store",
            message: GONE.into(),
        }
    }
}

/// One actor per writer store, keyed by the writer's `Arc` (as the many `Api { .. }` literals stay as they are); a
/// dropped writer's entry, and with it its thread, goes on the next look.
type Actors = Vec<(Weak<Mutex<Store>>, Arc<StoreActor>)>;
static ACTORS: LazyLock<Mutex<Actors>> = LazyLock::new(Mutex::default);

fn known(all: &mut Actors, writer: *const Mutex<Store>) -> Option<Arc<StoreActor>> {
    all.retain(|(w, _)| w.strong_count() > 0);
    all.iter()
        .find(|(w, _)| w.as_ptr() == writer)
        .map(|(_, a)| a.clone())
}

impl Api {
    /// The owner of this store's UI reads, started on first use. Its path is `trace_db_path`, else the writer's,
    /// taken once.
    pub fn store_reads(&self) -> Arc<StoreActor> {
        let mine = Arc::as_ptr(&self.store);
        if let Some(a) = known(&mut ACTORS.lock().expect("core locks do not poison"), mine) {
            return a;
        }
        let path = match &self.trace_db_path {
            Some(p) => Some(p.to_string_lossy().into_owned()),
            None => self
                .store
                .lock()
                .expect("core locks do not poison")
                .db_path(),
        };
        let mut all = ACTORS.lock().expect("core locks do not poison");
        if let Some(a) = known(&mut all, mine) {
            return a;
        }
        let actor = StoreActor::start(&self.store, path);
        all.push((Arc::downgrade(&self.store), actor.clone()));
        actor
    }

    /// One fallible read on the store's read owner ([`StoreActor::try_read`]).
    pub fn reads<'a, T, E>(
        &self,
        f: impl FnOnce(&Store) -> Result<T, E> + Send + 'a,
    ) -> Result<T, E>
    where
        T: Send + 'a,
        E: Send + 'a + From<StoreGone>,
    {
        self.store_reads().try_read(f)
    }

    /// The actor when one is running, without starting one: safe while the writer is held (a change hook).
    pub(crate) fn store_reads_if_started(&self) -> Option<Arc<StoreActor>> {
        known(
            &mut ACTORS.lock().expect("core locks do not poison"),
            Arc::as_ptr(&self.store),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use sequence_core::approval::{ApprovalHub, Mode};
    use std::path::PathBuf;

    fn api(store: Store, path: Option<PathBuf>) -> Api {
        let (hub, _) = ApprovalHub::new(Mode::Ask);
        Api {
            store: Arc::new(Mutex::new(store)),
            trace_db_path: path,
            hub,
            socket: PathBuf::new(),
            runs: Arc::default(),
            events: Arc::new(crate::NoEvents),
            live: Default::default(),
        }
    }

    fn on_file() -> (tempfile::TempDir, Api) {
        let dir = tempfile::tempdir().unwrap();
        let db = dir.path().join("sequence.db");
        let api = api(Store::open(&db).unwrap(), Some(db));
        (dir, api)
    }

    #[test]
    fn reads_run_on_one_owner_thread_never_the_callers() {
        let (_d, api) = on_file();
        let caller = std::thread::current().id();
        let a = api
            .store_reads()
            .read(|_| std::thread::current().id())
            .unwrap();
        let b = api
            .store_reads()
            .read(|_| std::thread::current().id())
            .unwrap();
        assert_ne!(a, caller, "a read runs on the owner, not the asking thread");
        assert_eq!(a, b, "one owner thread serves every read");
        assert_eq!(api.sidebar_summary_snapshot().built_on_thread, a);
    }

    #[test]
    fn a_read_is_not_held_up_by_the_writer() {
        let (_d, api) = on_file();
        let id = api
            .store
            .lock()
            .unwrap()
            .create_thread("Kept", "claude", None)
            .unwrap();
        let reads = api.store_reads();
        let _writer = api.store.lock().unwrap();
        let title = reads.read(move |s| s.thread(id).unwrap().unwrap().title);
        assert_eq!(title.as_deref(), Some("Kept"));
    }

    #[test]
    fn the_sidebar_is_kept_until_the_store_changes_and_then_reads_the_write() {
        for (_d, api) in [
            on_file(),
            (
                tempfile::tempdir().unwrap(),
                api(Store::memory_db().unwrap(), None),
            ),
        ] {
            let reads = api.store_reads();
            let first = reads.sidebar();
            let again = reads.sidebar();
            assert!(
                Arc::ptr_eq(&first, &again),
                "nothing changed: the same snapshot"
            );
            assert_eq!(reads.builds(), 1);
            let id = api
                .store
                .lock()
                .unwrap()
                .create_thread("New", "claude", None)
                .unwrap();
            let after = reads.sidebar();
            assert!(!Arc::ptr_eq(&first, &after), "a write is read back at once");
            assert!(after.threads.iter().any(|t| t.id == id));
            assert_eq!(reads.builds(), 2);
        }
    }

    #[test]
    fn a_burst_of_writes_builds_the_sidebar_once_ahead_of_the_ask() {
        let (_d, api) = on_file();
        let reads = api.store_reads();
        reads.sidebar();
        // Hold the owner busy so the whole burst queues behind it.
        let (go_tx, go_rx) = sync_channel::<()>(0);
        let (held_tx, held_rx) = sync_channel::<()>(0);
        let gate = reads.clone();
        let hold = std::thread::spawn(move || {
            gate.read(move |_| {
                held_tx.send(()).unwrap();
                go_rx.recv().unwrap();
            })
        });
        held_rx.recv().unwrap();
        for i in 0..50 {
            api.store
                .lock()
                .unwrap()
                .create_thread(&format!("T{i}"), "claude", None)
                .unwrap();
            reads.changed();
        }
        go_tx.send(()).unwrap();
        hold.join().unwrap();
        let snap = reads.sidebar();
        assert_eq!(snap.threads.len(), 50);
        assert_eq!(
            reads.builds(),
            2,
            "one build for the burst, none again for the ask"
        );
    }

    #[derive(Default)]
    struct Heard(Mutex<Vec<String>>);

    impl crate::Events for Heard {
        fn emit(&self, topic: &str, _payload: serde_json::Value) {
            self.0.lock().unwrap().push(topic.into());
        }
    }

    /// A 2,000-token reply written one token per commit tells the window a bounded number of times (at most once per
    /// frame window, plus the turn's end), and the turn's end has the sidebar rebuilt ahead of the ask: the next ask
    /// reads the finished reply from that kept snapshot, with no build of its own.
    #[test]
    fn a_streamed_reply_tells_the_sidebar_a_bounded_number_of_times_and_it_reads_the_end() {
        use sequence_core::event::AgentEvent;
        let dir = tempfile::tempdir().unwrap();
        let db = dir.path().join("sequence.db");
        let heard = Arc::new(Heard::default());
        let mut api = api(Store::open(&db).unwrap(), Some(db));
        api.events = heard.clone();
        let api = Arc::new(api);
        api.watch_chat_changes();
        let t = {
            let s = api.store.lock().unwrap();
            let t = s.create_thread("Stream", "claude", None).unwrap();
            s.add_message(t, "user", "text", "go").unwrap();
            t
        };
        let reads = api.store_reads();
        reads.sidebar();
        heard.0.lock().unwrap().clear();
        let started = std::time::Instant::now();
        for i in 0..2000 {
            let delta = AgentEvent::Text {
                delta: format!("w{i} "),
                phase: None,
            };
            api.store
                .lock()
                .unwrap()
                .record_run_event_id("r1", t, "claude", "2026-12-11", &delta)
                .unwrap();
        }
        let end = [
            AgentEvent::Done {
                summary: String::new(),
            },
            AgentEvent::Exit {
                code: Some(0),
                duration_ms: 1,
                stderr_tail: String::new(),
                termination: None,
            },
        ];
        for ev in &end {
            api.store
                .lock()
                .unwrap()
                .record_run_event_id("r1", t, "claude", "2026-12-11", ev)
                .unwrap();
        }
        let elapsed = started.elapsed().as_millis() as usize;
        let hooks = heard
            .0
            .lock()
            .unwrap()
            .iter()
            .filter(|e| *e == "thread://messages")
            .count();
        assert!(hooks >= 1, "the turn's end tells the window");
        let bound = elapsed / 16 + 1 + end.len() + 1;
        assert!(
            hooks <= bound && hooks < 2000 / 4,
            "{hooks} hooks for 2,000 tokens over {elapsed} ms (at most {bound})"
        );
        // The owner serves in order: the first read runs in or after the batch that holds the last change, and the
        // second after that batch's rebuild.
        reads.read(|_| ()).unwrap();
        reads.read(|_| ()).unwrap();
        let built = reads.builds();
        let snap = reads.sidebar();
        assert_eq!(reads.builds(), built, "built ahead of the ask, not on it");
        let want: String = (0..2000).map(|i| format!("w{i} ")).collect();
        assert_eq!(
            snap.replies.get(&t).map(String::as_str),
            Some(want.as_str())
        );
    }

    #[test]
    fn a_read_borrows_the_callers_data() {
        let (_d, api) = on_file();
        let names = ["A".to_string(), "B".to_string()];
        let n = api
            .store_reads()
            .read(|s| names.iter().filter(|_| s.threads().is_ok()).count());
        assert_eq!(n, Some(2));
        assert_eq!(names.len(), 2, "still the caller's");
    }

    #[test]
    fn a_read_inside_a_read_fails_instead_of_waiting_on_itself() {
        let (_d, api) = on_file();
        let reads = api.store_reads();
        let inner = reads.clone();
        let got = reads.read(move |_| inner.read(|s| s.threads().unwrap().len()));
        assert_eq!(
            got, None,
            "the nested read panics on the owner, so the outer read answers nothing"
        );
        assert_eq!(reads.read(|_| 7), Some(7), "and the owner keeps serving");
    }

    #[test]
    fn a_read_that_panics_leaves_the_owner_serving() {
        let (_d, api) = on_file();
        let reads = api.store_reads();
        assert_eq!(reads.read(|_| -> usize { panic!("a bad read") }), None);
        assert_eq!(reads.read(|_| 7), Some(7));
    }

    #[test]
    fn the_owner_does_not_keep_a_dropped_store_alive() {
        let api = api(Store::memory_db().unwrap(), None);
        let reads = api.store_reads();
        reads.sidebar();
        let weak = Arc::downgrade(&api.store);
        drop(api);
        // The owner may still be finishing the sidebar's batch, holding the writer until it ends; the next read is
        // served only after that batch, so ask it first (a check before it raced on a loaded machine).
        assert_eq!(reads.read(|_| 1), None, "a dropped store answers nothing");
        assert!(
            weak.upgrade().is_none(),
            "the owner holds the writer weakly"
        );
    }
}
