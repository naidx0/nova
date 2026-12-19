//! Usage from the CLIs' own logs, read the whole time the app runs (the Usage page said "No limit data"
//! and showed nothing for the past 30 days, "just copy T3 Code, it works"). T3 Code reads each provider's own
//! transcripts (`apps/server/src/usage`, MIT); so does `seqd watch`, which the Tauri app started and the native app
//! never did once it replaced it (be3d8a6b6). This runs the same scan and tail in the app: every account's config
//! folder plus the default CLI homes (`~/.claude`, `~/.codex`, or `$CLAUDE_CONFIG_DIR` / `$CODEX_HOME`) no account
//! covers, into `<data>/usage.db`, and says `usage://ingested` when rows land so the open page reads them. Antigravity's
//! turns live in SQLite stores, watched for file changes (`seq_usage::antigravity`, T3 Code's reader).

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{mpsc, Arc};
use std::time::{Duration, Instant};

use seq_accounts::Account;
use seq_usage::LogRoot;

/// Time as the watchers wait on it: the real clock in the app, a fake one in tests, so a test runs idle minutes at once.
/// Every timed wait in this module goes through it.
pub trait Clock: Send + Sync + 'static {
    fn now(&self) -> Instant;
    /// The next message on `rx`, waiting at most `limit` (`None`: until one comes or every sender is gone).
    fn recv<T>(
        &self,
        rx: &mpsc::Receiver<T>,
        limit: Option<Duration>,
    ) -> Result<T, mpsc::RecvTimeoutError>;
}

pub struct RealClock;

impl Clock for RealClock {
    fn now(&self) -> Instant {
        Instant::now()
    }
    fn recv<T>(
        &self,
        rx: &mpsc::Receiver<T>,
        limit: Option<Duration>,
    ) -> Result<T, mpsc::RecvTimeoutError> {
        match limit {
            Some(d) => rx.recv_timeout(d),
            None => rx.recv().map_err(|_| mpsc::RecvTimeoutError::Disconnected),
        }
    }
}

/// What a watcher calls when something it watches changed (or, for `on_dead`, when it stopped working).
pub type Change = Arc<dyn Fn() + Send + Sync>;

/// The accounts whose usage is read: the usage set (`limits_probe::usage_accounts`: accounts Nova holds
/// whose provider is on). A CLI home no account covers is never scanned. `None` on an open or list error —
/// a transient failure is not an empty set, so the caller keeps what it had and retries on the next change.
fn usage_set(data: &Path, home: &Path) -> Option<Vec<seq_accounts::Account>> {
    if !data.join("accounts.db").exists() {
        return Some(Vec::new());
    }
    let list = seq_accounts::Accounts::open(data.to_path_buf(), home.to_path_buf())
        .and_then(|a| a.list())
        .ok()?;
    Some(seq_shell::limits_probe::usage_accounts(data, list))
}

/// A re-read that fails keeps the last set: an open error is transient, and folding it to empty would stop the
/// tail (or the store reads) until a change the stopped work cannot see arrives.
fn or_last<T: Clone>(read: Option<Vec<T>>, last: &mut Vec<T>) -> Vec<T> {
    match read {
        Some(v) => {
            *last = v.clone();
            v
        }
        None => last.clone(),
    }
}

/// How long one slice of the first scan reads before the page hears what landed.
const SLICE: std::time::Duration = std::time::Duration::from_secs(2);

/// True once `start` has asked the thread to stop (or the sender is gone).
fn stop_asked(stop: &mpsc::Receiver<()>) -> bool {
    !matches!(stop.try_recv(), Err(mpsc::TryRecvError::Empty))
}

/// Scans `roots` into `db` once (what is new since the last scan: each file resumes at its cursor), then tails them
/// until `stop` says so or is dropped. `ingested(count)` hears every batch that added rows.
pub fn run(
    db: &Path,
    roots: &[LogRoot],
    stop: mpsc::Receiver<()>,
    mut ingested: impl FnMut(usize),
) {
    let Ok(u) = seq_usage::Usage::open(db, jiff::tz::TimeZone::system()) else {
        return;
    };
    // The history first, newest files first, a slice at a time so the page fills while a cold scan of gigabytes of
    // logs runs (each file resumes at its cursor). Loop until every root finishes even if one slice hits a quiet file.
    loop {
        let mut n = 0usize;
        let mut done = true;
        for r in roots {
            if let Ok((added, finished)) = u.scan_slice(r, Some(SLICE)) {
                n += added;
                done &= finished;
            }
        }
        if n > 0 {
            ingested(n);
        }
        if stop_asked(&stop) {
            return;
        }
        if done {
            break;
        }
    }
    let _ = seq_usage::watch::tail(&u, roots, stop, ingested);
}

/// What wakes the log-root supervisor (`usage-watch`): an account or provider-toggle change, or shutdown.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Signal {
    Refresh,
    Stop,
}

/// What wakes the Antigravity usage supervisor (`usage-antigravity`): an account change, a store file change, a
/// dead store watcher, or shutdown.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AgSignal {
    AccountsChanged,
    StoreChanged,
    WatchFailed,
    Stop,
}

type FileStamp = Option<(u64, std::time::SystemTime, u64)>;
type AccountsStamp = [FileStamp; 3];

/// Length, mtime and a hash of the content (a WAL reused at the same length within one mtime tick is still a change).
/// An empty file is the same as none: a reader's open makes an empty WAL and its close removes it.
fn file_stamp(p: &Path) -> FileStamp {
    use std::hash::{Hash, Hasher};
    let m = std::fs::metadata(p).ok().filter(|m| m.len() > 0)?;
    let mut h = std::hash::DefaultHasher::new();
    std::fs::read(p).ok()?.hash(&mut h);
    Some((m.len(), m.modified().ok()?, h.finish()))
}

/// Stamp of the files that determine `usage_set`: `accounts.db`, its WAL, and `ui-settings.json`.
/// Read from the files only, so unrelated writes (such as `usage.db`) never open SQLite.
fn accounts_stamp(data: &Path) -> AccountsStamp {
    [
        file_stamp(&data.join("accounts.db")),
        file_stamp(&data.join("accounts.db-wal")),
        file_stamp(&data.join("ui-settings.json")),
    ]
}

fn is_accounts_file(p: &Path) -> bool {
    matches!(
        p.file_name().and_then(|n| n.to_str()),
        Some("accounts.db" | "accounts.db-wal" | "ui-settings.json")
    )
}

/// What one watcher result does to the accounts watch: an `Err` is a dead watcher (`on_dead`), a rescan
/// flag means events were lost and the accounts files are read at once, and anything else re-stamps them
/// so `on_change` fires only on a real change.
fn accounts_event(
    res: notify::Result<notify::Event>,
    stamp_dir: &Path,
    last: &sequence_core::sync::Mutex<AccountsStamp>,
    on_change: &Change,
    on_dead: &Change,
) {
    use notify::EventKind;
    let Ok(ev) = res else {
        on_dead();
        return;
    };
    if ev.need_rescan() {
        *last.lock().unwrap_or_else(|e| e.into_inner()) = accounts_stamp(stamp_dir);
        on_change();
        return;
    }
    if matches!(ev.kind, EventKind::Access(_)) {
        return;
    }
    let relevant = ev.paths.is_empty()
        || ev
            .paths
            .iter()
            .any(|p| is_accounts_file(p) || p == stamp_dir);
    if !relevant {
        return;
    }
    let now = accounts_stamp(stamp_dir);
    let mut guard = last.lock().unwrap_or_else(|e| e.into_inner());
    if *guard != now {
        *guard = now;
        drop(guard);
        on_change();
    }
}

/// Watches `data` non-recursively for changes to `accounts.db`, `accounts.db-wal`, or `ui-settings.json`.
/// Only calls `on_change` when the stamp actually changes, avoiding SQLite opens on unrelated files or
/// stale startup events; `on_dead` hears the watcher report an error.
pub fn watch_accounts(
    data: &Path,
    on_change: Change,
    on_dead: Change,
) -> Option<notify::RecommendedWatcher> {
    use notify::{RecursiveMode, Watcher};
    let _ = std::fs::create_dir_all(data);
    let dir = std::fs::canonicalize(data).unwrap_or_else(|_| data.to_path_buf());
    let stamp_dir = dir.clone();
    let last = sequence_core::sync::Mutex::new(accounts_stamp(&stamp_dir));
    let mut w = notify::recommended_watcher(move |res: notify::Result<notify::Event>| {
        accounts_event(res, &stamp_dir, &last, &on_change, &on_dead);
    })
    .ok()?;
    w.watch(&dir, RecursiveMode::NonRecursive).ok()?;
    Some(w)
}

/// How often account files are checked when the folder watcher cannot run: a `stat` (and a small read) of three
/// files, never a database open unless they changed.
const FALLBACK_EVERY: Duration = Duration::from_secs(15);

/// The fallback poll's stop, once one runs: a generation and its sender. The poll clears its own entry when it
/// ends so a later failure can start a new one; dropping the slot ends a live poll.
type PollSlot = sequence_core::sync::Mutex<Option<(u64, mpsc::Sender<()>)>>;

/// Where the live accounts watcher is kept so a rebuilt one stays alive.
type WatcherSlot = sequence_core::sync::Mutex<Option<notify::RecommendedWatcher>>;

/// A rebuild of the accounts watcher: keeps a built watcher in the slot, reports whether one started.
type Rebuild = Arc<dyn Fn() -> bool + Send + Sync>;

/// Each poll's own number, so an ending poll clears only its own entry.
static POLL_GEN: AtomicU64 = AtomicU64::new(1);

/// What [`watch_accounts_or_poll`] keeps alive: the OS watcher (rebuilt in place), its death body, and the
/// fallback poll once one runs.
pub struct AccountsWatch {
    _watcher: Arc<WatcherSlot>,
    _dead: Arc<sequence_core::sync::Mutex<Option<Change>>>,
    _poll: Arc<PollSlot>,
}

/// Starts the fallback poll in `slot` unless one runs: retries `rebuild` each tick and, while it keeps failing,
/// checks the account files every [`FALLBACK_EVERY`], calling `on_change` when they changed. A rebuild that holds
/// ends the poll; dropping `slot` ends it too. Says so once.
fn start_poll<C: Clock>(
    data: &Path,
    clock: Arc<C>,
    on_change: Change,
    rebuild: Rebuild,
    slot: &Arc<PollSlot>,
    why: &str,
) -> bool {
    let mut g = slot.lock().unwrap_or_else(|e| e.into_inner());
    if g.is_some() {
        return false;
    }
    eprintln!(
        "Account changes are checked every {} seconds: the folder watcher {why}.",
        FALLBACK_EVERY.as_secs()
    );
    let gen = POLL_GEN.fetch_add(1, Ordering::SeqCst);
    let (tx, rx) = mpsc::channel::<()>();
    let (data, mut last) = (data.to_path_buf(), accounts_stamp(data));
    let slot = Arc::downgrade(slot);
    let spawned = std::thread::Builder::new()
        .name("usage-accounts-poll".into())
        .spawn(move || {
            while let Err(mpsc::RecvTimeoutError::Timeout) = clock.recv(&rx, Some(FALLBACK_EVERY)) {
                // A watcher that will not rebuild keeps the poll; one that builds takes back over.
                if rebuild() {
                    break;
                }
                let now = accounts_stamp(&data);
                if now != last {
                    last = now;
                    on_change();
                }
            }
            if let Some(slot) = slot.upgrade() {
                let mut g = slot.lock().unwrap_or_else(|e| e.into_inner());
                if g.as_ref().is_some_and(|(n, _)| *n == gen) {
                    *g = None;
                }
            }
        });
    if spawned.is_err() {
        return false;
    }
    *g = Some((gen, tx));
    true
}

/// Account changes in `data` reach `on_change`: from the OS watcher `watcher` builds ([`watch_accounts`]; a test
/// passes one that fails) or, only while it cannot run, from a slow poll. A watcher's error first tries a rebuild
/// at once; while rebuilds fail the poll checks the files every [`FALLBACK_EVERY`] and retries the build on each
/// tick, and a rebuild that holds ends the poll.
pub fn watch_accounts_or_poll<C: Clock>(
    data: &Path,
    clock: Arc<C>,
    on_change: Change,
    watcher: impl Fn(&Path, Change, Change) -> Option<notify::RecommendedWatcher>
        + Send
        + Sync
        + 'static,
) -> AccountsWatch {
    let poll: Arc<PollSlot> = Default::default();
    let slot: Arc<WatcherSlot> = Default::default();
    // A built watcher reports its death through this handle; what it calls is filled in below, since the
    // rebuild a dead watcher triggers refers to it first. The handle is weak on the cell: the cell holds the
    // body, the body holds the rebuild, the rebuild holds the handle — a strong handle back would be a cycle.
    let dead: Arc<sequence_core::sync::Mutex<Option<Change>>> = Default::default();
    let on_dead: Change = {
        let dead = Arc::downgrade(&dead);
        Arc::new(move || {
            let Some(dead) = dead.upgrade() else { return };
            let f = dead.lock().unwrap_or_else(|e| e.into_inner()).clone();
            if let Some(f) = f {
                f();
            }
        })
    };
    let rebuild: Rebuild = {
        let (data, on_change, on_dead, slot) =
            (data.to_path_buf(), on_change.clone(), on_dead, slot.clone());
        Arc::new(
            move || match watcher(&data, on_change.clone(), on_dead.clone()) {
                Some(w) => {
                    *slot.lock().unwrap_or_else(|e| e.into_inner()) = Some(w);
                    true
                }
                None => false,
            },
        )
    };
    *dead.lock().unwrap_or_else(|e| e.into_inner()) = Some({
        let (data, clock, on_change, rebuild) = (
            data.to_path_buf(),
            clock.clone(),
            on_change.clone(),
            rebuild.clone(),
        );
        let poll = Arc::downgrade(&poll);
        Arc::new(move || {
            let Some(poll) = poll.upgrade() else { return };
            // A rebuild that holds is done; one that fails polls. Either way the gap since the last event is read once.
            if rebuild()
                || start_poll(
                    &data,
                    clock.clone(),
                    on_change.clone(),
                    rebuild.clone(),
                    &poll,
                    "stopped",
                )
            {
                on_change();
            }
        })
    });
    if !rebuild() {
        start_poll(data, clock, on_change, rebuild, &poll, "did not start");
    }
    AccountsWatch {
        _watcher: slot,
        _dead: dead,
        _poll: poll,
    }
}

/// Reads Antigravity's conversation stores under `dirs` into `db` once, as `account`'s; the rows added.
pub fn antigravity_once(db: &Path, account: &str, dirs: &[PathBuf]) -> usize {
    seq_usage::Usage::open(db, jiff::tz::TimeZone::system())
        .and_then(|u| u.ingest_antigravity_stores(account, dirs, 0))
        .unwrap_or(0)
}

/// What the Antigravity watcher watches: folders that exist (with everything under them), and for each wanted folder
/// not made yet, its nearest existing parent (only that folder's own entries) with the folder it waits for.
#[derive(Debug, Default, PartialEq)]
pub struct AgWatchSet {
    dirs: Vec<PathBuf>,
    waiting: Vec<(PathBuf, PathBuf)>,
}

impl AgWatchSet {
    /// Whether anything wants watching: an empty set parks quietly, but a set that wants a watcher and has none
    /// is a failure the fallback poll covers.
    fn wants(&self) -> bool {
        !(self.dirs.is_empty() && self.waiting.is_empty())
    }
}

fn antigravity_watch_set(
    data: &Path,
    home: &Path,
    dirs: &[PathBuf],
    accounts: &[Account],
) -> AgWatchSet {
    let mut set = AgWatchSet::default();
    if accounts.is_empty() {
        return set;
    }
    let canon = |p: &Path| std::fs::canonicalize(p).unwrap_or_else(|_| p.to_path_buf());
    let home = canon(home);
    let mut want = |p: &Path, wait: bool| {
        if p.is_dir() {
            let p = canon(p);
            if !set.dirs.contains(&p) {
                set.dirs.push(p);
            }
            return;
        }
        let Some(parent) = p.ancestors().skip(1).find(|a| a.is_dir()) else {
            return;
        };
        let parent_c = canon(parent);
        // The home folder or above would wake the app on every write anywhere under it (FSEvents filters in-process).
        if !wait || home.starts_with(&parent_c) {
            return;
        }
        let w = (
            parent_c.clone(),
            parent_c.join(p.strip_prefix(parent).unwrap_or(p)),
        );
        if !set.waiting.contains(&w) {
            set.waiting.push(w);
        }
    };
    if accounts.iter().any(|a| a.imported) {
        for d in dirs {
            want(d, true);
        }
    }
    for account in accounts.iter().filter(|a| !a.imported) {
        let account_id = &account.id;
        if account_id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-'))
        {
            let profile = data.join("accounts").join(account_id);
            if profile.is_dir() {
                want(&profile, false);
                for d in seq_usage::antigravity::profile_roots(&profile) {
                    want(&d, false);
                }
            }
        }
    }
    set
}

fn is_antigravity_store_event(ev: &notify::Event) -> bool {
    if matches!(ev.kind, notify::EventKind::Access(_)) {
        return false;
    }
    ev.paths.is_empty()
        || ev.paths.iter().any(|p| {
            let name = p.file_name().and_then(|n| n.to_str()).unwrap_or_default();
            name.ends_with(".db")
                || name.ends_with(".db-wal")
                || name.contains("antigravity")
                || name == "conversations"
        })
}

/// What one watcher result does to the Antigravity watch: an `Err` is a dead watcher the supervisor rebuilds
/// (the fallback poll meanwhile), a rescan flag means events were lost and the watch set and stores are read
/// again, and anything else changes the stores only when a path under a wanted folder or a store file moved.
fn ag_signal(
    waiting: &[(PathBuf, PathBuf)],
    res: notify::Result<notify::Event>,
) -> Option<AgSignal> {
    let Ok(ev) = res else {
        return Some(AgSignal::WatchFailed);
    };
    if ev.need_rescan() {
        return Some(AgSignal::StoreChanged);
    }
    // An entry made in a waited-on parent on the way to the folder; the parent's own events (its creation) are not.
    let on_the_way = ev.paths.iter().any(|p| {
        waiting
            .iter()
            .any(|(parent, w)| p != parent && w.starts_with(p))
    });
    (on_the_way || is_antigravity_store_event(&ev)).then_some(AgSignal::StoreChanged)
}

/// What [`watch_antigravity_dirs`] keeps alive: the OS watcher, and whether every wanted path bound to it.
pub type AgWatcher = Option<(notify::RecommendedWatcher, bool)>;

fn watch_antigravity_dirs(set: &AgWatchSet, tx: mpsc::Sender<AgSignal>) -> AgWatcher {
    use notify::{RecursiveMode, Watcher};
    if !set.wants() {
        return None;
    }
    let waiting = set.waiting.clone();
    let mut w = notify::recommended_watcher(move |res: notify::Result<notify::Event>| {
        if let Some(sig) = ag_signal(&waiting, res) {
            let _ = tx.send(sig);
        }
    })
    .ok()?;
    // A watch that would not bind is a failure the supervisor's poll covers until a rebuild does.
    let mut clean = true;
    for d in &set.dirs {
        clean &= w.watch(d, RecursiveMode::Recursive).is_ok();
    }
    for (parent, _) in &set.waiting {
        if !set.dirs.iter().any(|d| parent.starts_with(d)) {
            clean &= w.watch(parent, RecursiveMode::NonRecursive).is_ok();
        }
    }
    Some((w, clean))
}

/// How long Antigravity store events gather before one read.
const STORE_SETTLE: Duration = Duration::from_millis(250);

/// Reads Antigravity stores for every active Antigravity account on startup and whenever notified of an account
/// change (`AgSignal::AccountsChanged`) or a watched conversation store change (`AgSignal::StoreChanged`). Parks on
/// `signals.recv()` with no timer at idle, including when no Antigravity accounts or folders exist. A wanted folder not
/// made yet is waited for on its nearest existing parent below `home`. A store watcher that cannot start, binds only
/// some of its paths, or dies (`AgSignal::WatchFailed`) polls the stores every [`FALLBACK_EVERY`] — each tick retries
/// the watcher, then reads — until a build covers every wanted path.
/// `read(account, dirs)` reads one account's stores ([`antigravity_once`] in the app); `watcher` builds the store watcher
/// ([`watch_antigravity_dirs`] in the app; a test passes one that fails).
#[allow(clippy::too_many_arguments)]
pub fn supervise_antigravity<C: Clock>(
    data: &Path,
    home: &Path,
    dirs: &[PathBuf],
    mut accounts_now: impl FnMut() -> Vec<Account>,
    read: impl Fn(&str, &[PathBuf]) -> usize,
    watcher: impl Fn(&AgWatchSet, mpsc::Sender<AgSignal>) -> AgWatcher,
    store_tx: mpsc::Sender<AgSignal>,
    signals: mpsc::Receiver<AgSignal>,
    clock: &C,
    mut ingested: impl FnMut(usize),
) {
    // With something wanted and no watcher covering all of it, the stores poll until a build does.
    let covered = |w: &AgWatcher, set: &AgWatchSet| {
        !set.wants() || w.as_ref().is_some_and(|(_, clean)| *clean)
    };
    // The reader adds a private profile's stores itself. Never pass it the default profile as well.
    let read = |a: &Account| read(&a.id, if a.imported { dirs } else { &[] });
    let mut accounts = accounts_now();
    let mut watched = antigravity_watch_set(data, home, dirs, &accounts);
    let mut store_watcher = watcher(&watched, store_tx.clone());
    let mut failed = !covered(&store_watcher, &watched);
    if !accounts.is_empty() {
        let n: usize = accounts.iter().map(&read).sum();
        if n > 0 {
            ingested(n);
        }
    }
    loop {
        let first = match clock.recv(&signals, failed.then_some(FALLBACK_EVERY)) {
            Ok(sig) => sig,
            Err(mpsc::RecvTimeoutError::Timeout) => {
                // A poll tick: retry the watcher, then read what a dead or half-bound watcher missed.
                watched = antigravity_watch_set(data, home, dirs, &accounts);
                store_watcher = watcher(&watched, store_tx.clone());
                failed = !covered(&store_watcher, &watched);
                if !accounts.is_empty() {
                    let n: usize = accounts.iter().map(&read).sum();
                    if n > 0 {
                        ingested(n);
                    }
                }
                continue;
            }
            Err(_) => return,
        };
        if first == AgSignal::Stop {
            return;
        }
        let mut refresh_accounts = first == AgSignal::AccountsChanged;
        let mut store_changed = first == AgSignal::StoreChanged;
        let mut watch_failed = first == AgSignal::WatchFailed;
        // A store change waits out [`STORE_SETTLE`] so a session's run of WAL writes is one read.
        let until = store_changed.then(|| clock.now() + STORE_SETTLE);
        loop {
            let left = until
                .map(|u| u.saturating_duration_since(clock.now()))
                .filter(|d| !d.is_zero());
            let sig = match left {
                Some(d) => clock.recv(&signals, Some(d)),
                None => signals
                    .try_recv()
                    .map_err(|_| mpsc::RecvTimeoutError::Timeout),
            };
            match sig {
                Ok(AgSignal::Stop) | Err(mpsc::RecvTimeoutError::Disconnected) => return,
                Ok(AgSignal::AccountsChanged) => refresh_accounts = true,
                Ok(AgSignal::StoreChanged) => store_changed = true,
                Ok(AgSignal::WatchFailed) => watch_failed = true,
                Err(mpsc::RecvTimeoutError::Timeout) => break,
            }
        }
        if refresh_accounts {
            accounts = accounts_now();
        }
        // A folder waited for may have appeared, or the watcher may have died: watch before reading.
        let next = antigravity_watch_set(data, home, dirs, &accounts);
        if next != watched || watch_failed {
            watched = next;
            store_watcher = watcher(&watched, store_tx.clone());
            failed = !covered(&store_watcher, &watched);
        }
        if (refresh_accounts || store_changed || watch_failed) && !accounts.is_empty() {
            let n: usize = accounts.iter().map(&read).sum();
            if n > 0 {
                ingested(n);
            }
        }
    }
}

/// The signal senders and accounts-directory watcher `start` keeps alive for the process.
type Watchers = (mpsc::Sender<Signal>, mpsc::Sender<AgSignal>, AccountsWatch);

static WATCHERS: std::sync::OnceLock<sequence_core::sync::Mutex<Option<Watchers>>> =
    std::sync::OnceLock::new();

/// Wakes both usage watchers immediately when accounts or provider toggles change (`accounts://changed`).
pub fn notify_accounts_changed() {
    if let Some(slot) = WATCHERS.get() {
        let g = slot.lock().unwrap_or_else(|e| e.into_inner());
        if let Some((tx, ag_tx, _)) = g.as_ref() {
            let _ = tx.send(Signal::Refresh);
            let _ = ag_tx.send(AgSignal::AccountsChanged);
        }
    }
}

/// Starts [`run`] on its own thread for the app's data folder; usage lands with `usage://ingested` on `events`.
/// Kept for the life of the process: the signal senders and directory watcher live in a static, so the threads stay
/// parked at idle and end with the app.
pub fn start(data: PathBuf, home: PathBuf, events: std::sync::Arc<dyn seq_shell::Events>) {
    let (tx, rx) = mpsc::channel();
    let (ag_tx, ag_rx) = mpsc::channel();
    let fs_tx = tx.clone();
    let fs_ag_tx = ag_tx.clone();
    let on_change: Change = Arc::new(move || {
        let _ = fs_tx.send(Signal::Refresh);
        let _ = fs_ag_tx.send(AgSignal::AccountsChanged);
    });
    let watcher = watch_accounts_or_poll(&data, Arc::new(RealClock), on_change, watch_accounts);
    let ag_store_tx = ag_tx.clone();
    let slot = WATCHERS.get_or_init(Default::default);
    if let Some((old, old_ag, _old_watcher)) = slot
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .replace((tx, ag_tx, watcher))
    {
        let _ = old.send(Signal::Stop);
        let _ = old_ag.send(AgSignal::Stop);
    }
    // Antigravity keeps its turns in SQLite stores and per-account Gemini profiles, not logs to tail: wake only when
    // accounts or watched Antigravity store files change.
    {
        let (ag_data, ag_home, ag_db, ag_events) = (
            data.clone(),
            home.clone(),
            data.join("usage.db"),
            events.clone(),
        );
        let _ = std::thread::Builder::new()
            .name("usage-antigravity".into())
            .spawn(move || {
                let dirs = seq_usage::antigravity::roots(
                    &ag_home,
                    std::env::var("ANTIGRAVITY_DATA_DIR").ok().as_deref(),
                );
                let mut last_accounts = Vec::new();
                let mut claimed = Vec::new();
                supervise_antigravity(
                    &ag_data,
                    &ag_home,
                    &dirs,
                    || {
                        let set = or_last(usage_set(&ag_data, &ag_home), &mut last_accounts);
                        let accounts: Vec<_> = set
                            .into_iter()
                            .filter(|a| a.provider == "antigravity")
                            .collect();
                        let n = claim_imports(&ag_data, &ag_home, &accounts, &mut claimed, &[]);
                        if n > 0 {
                            ag_events.emit("usage://ingested", serde_json::json!({ "count": n }));
                        }
                        accounts
                    },
                    |account, roots| antigravity_once(&ag_db, account, roots),
                    watch_antigravity_dirs,
                    ag_store_tx,
                    ag_rx,
                    &RealClock,
                    |n| ag_events.emit("usage://ingested", serde_json::json!({ "count": n })),
                );
            });
    }
    let _ = std::thread::Builder::new()
        .name("usage-watch".into())
        .spawn(move || {
            let ingested =
                move |n: usize| events.emit("usage://ingested", serde_json::json!({ "count": n }));
            let mut last = Vec::new();
            supervise(
                &data,
                &home,
                || or_last(usage_set(&data, &home), &mut last),
                rx,
                &RealClock,
                std::sync::Arc::new(ingested),
            );
        });
}

fn same_dir(a: &Path, b: &Path) -> bool {
    let norm = |p: &Path| {
        std::fs::canonicalize(p)
            .unwrap_or_else(|_| p.to_path_buf())
            .to_string_lossy()
            .into_owned()
    };
    seq_usage::same_folder(&norm(a), &norm(b))
}

// Run events and SQLite stores have no transcript folder. Track the imports themselves.
fn claim_imports(
    data: &Path,
    home: &Path,
    set: &[Account],
    claimed: &mut Vec<String>,
    defaults: &[LogRoot],
) -> usize {
    let ids: Vec<_> = set
        .iter()
        .filter(|a| a.imported)
        .map(|a| a.id.clone())
        .collect();
    if *claimed == ids {
        return 0;
    }
    if ids.is_empty() {
        claimed.clear();
        return 0;
    }
    let Ok(accounts) = seq_accounts::Accounts::open(data, home) else {
        return 0;
    };
    let Ok(previous) = accounts.previous_imports() else {
        return 0;
    };
    let Ok(u) = seq_usage::Usage::open(data.join("usage.db"), jiff::tz::TimeZone::system()) else {
        return 0;
    };
    let mut moved = 0;
    let mut complete = true;
    for account in set.iter().filter(|a| a.imported) {
        let resolved = account.home.canonicalize().ok();
        let home = resolved.as_ref().unwrap_or(&account.home);
        let mut from: Vec<_> = previous
            .iter()
            .filter(|(_, path)| {
                path == home
                    || path == &account.home
                    || (cfg!(windows)
                        && seq_usage::same_folder(&path.to_string_lossy(), &home.to_string_lossy()))
            })
            .map(|(id, _)| id.clone())
            .collect();
        // Legacy default log rows need a matching folder because the CLI can change its override.
        let logs = seq_shell::limits_probe::log_roots(std::slice::from_ref(account));
        if logs.iter().any(|r| {
            defaults
                .iter()
                .any(|d| d.provider == r.provider && same_dir(&d.dir, &r.dir))
        }) {
            from.push("default".into());
            from.push(format!("default-{}", account.provider));
        }
        let prior: Vec<_> = from.iter().map(String::as_str).collect();
        match u.claim(&account.provider, &prior, &account.id) {
            Ok(n) => moved += n,
            Err(_) => complete = false,
        }
    }
    if complete {
        *claimed = ids;
    }
    moved
}

/// What a set of roots reads, to tell when it changed.
fn keys(roots: &[LogRoot]) -> Vec<(String, String, PathBuf)> {
    roots
        .iter()
        .map(|r| (r.provider.clone(), r.account_id.clone(), r.dir.clone()))
        .collect()
}

/// [`run`] on the active accounts' roots, started again whenever `signals` notifies of an account or provider change
/// (clean-machine pass, Nov 23: the roots were read once at launch, before the first probe adopted the CLIs already
/// signed in, so a fresh machine read no usage at all; an account added in Settings was not read until the next
/// launch either). Parks on `signals.recv()` with no timer at idle until a refresh or stop arrives.
pub fn supervise<C: Clock>(
    data: &Path,
    home: &Path,
    mut accounts_now: impl FnMut() -> Vec<Account>,
    signals: mpsc::Receiver<Signal>,
    clock: &C,
    ingested: std::sync::Arc<dyn Fn(usize) + Send + Sync>,
) {
    type Watching = (
        Vec<(String, String, PathBuf)>,
        mpsc::Sender<()>,
        std::thread::JoinHandle<()>,
    );
    let mut current: Option<Watching> = None;
    let stop_child = |current: &mut Option<Watching>| {
        if let Some((_, tx, t)) = current.take() {
            let _ = tx.send(());
            let _ = t.join();
        }
    };
    let mut claimed = Vec::new();
    let defaults = seq_usage::habits::default_roots(home);
    loop {
        let mut set = accounts_now();
        set.retain(|a| a.provider != "antigravity");
        let roots = seq_shell::limits_probe::log_roots(&set);
        let next_keys = keys(&roots);
        if current.as_ref().is_some_and(|(k, _, _)| *k != next_keys) {
            stop_child(&mut current);
        }
        // Wait for the retiring scanner's final write before moving its rows and resuming at its cursor.
        let moved = claim_imports(data, home, &set, &mut claimed, &defaults);
        if moved > 0 {
            ingested(moved);
        }
        if current.is_none() && !roots.is_empty() {
            let (tx, rx) = mpsc::channel();
            let (db, heard) = (data.join("usage.db"), ingested.clone());
            let t = std::thread::spawn(move || run(&db, &roots, rx, |n| heard(n)));
            current = Some((next_keys, tx, t));
        }
        match clock.recv(&signals, None) {
            Ok(Signal::Refresh) => {
                while let Ok(sig) = signals.try_recv() {
                    if sig == Signal::Stop {
                        stop_child(&mut current);
                        return;
                    }
                }
            }
            Ok(Signal::Stop) | Err(_) => {
                stop_child(&mut current);
                return;
            }
        }
    }
}

#[cfg(test)]
#[test]
fn reimport_claims_historical_cli_logs_but_not_removed_private_usage() {
    check_reimport("", "");
    check_reimport("child/..", "");
    check_reimport("", "child/..");
}

#[cfg(test)]
fn check_reimport(old_path: &str, new_path: &str) {
    let dir = tempfile::tempdir().unwrap();
    let data = dir.path().join("data");
    let home = dir.path().join("home");
    std::fs::create_dir_all(home.join("child")).unwrap();
    let db = data.join("usage.db");
    let accounts = seq_accounts::Accounts::open(&data, home.join(old_path)).unwrap();
    let private = accounts.add("claude", "Work", None, false).unwrap();
    let imported = accounts.add("claude", "Default", None, true).unwrap();
    let usage = seq_usage::Usage::open(&db, jiff::tz::TimeZone::UTC).unwrap();
    for a in [&private, &imported] {
        let root = LogRoot::claude(&a.id, &a.home);
        std::fs::create_dir_all(&root.dir).unwrap();
        let line = serde_json::json!({
            "timestamp": "2025-01-01T00:00:00Z",
            "message": {"id": a.id, "usage": {"input_tokens": 15}}
        });
        std::fs::write(root.dir.join("chat.jsonl"), format!("{line}\n")).unwrap();
        assert_eq!(usage.scan(&root).unwrap(), 1);
        assert!(accounts.remove(&a.id).unwrap());
    }
    let accounts = seq_accounts::Accounts::open(&data, home.join(new_path)).unwrap();
    let new = accounts.add("claude", "Personal", None, true).unwrap();
    let mut set = usage_set(&data, &home).unwrap();
    set[0].home.push("");
    let roots = seq_shell::limits_probe::log_roots(&set);
    assert_eq!(usage.scan(&roots[0]).unwrap(), 0, "cursor already at EOF");
    let defaults = [LogRoot::claude("default", &imported.home)];
    let mut other = set.clone();
    other[0].home = home.join("different");
    assert_eq!(
        claim_imports(&data, &home, &other, &mut Vec::new(), &defaults),
        0
    );
    assert_eq!(
        claim_imports(&data, &home, &set, &mut Vec::new(), &defaults),
        1
    );
    assert_eq!(
        usage.events(0, Some(&new.id)).unwrap()[0].request_id,
        imported.id
    );
    assert_eq!(usage.events(0, Some(&private.id)).unwrap().len(), 1);

    // The same spelling can point at a different profile after the original one moves.
    let original = new.home.canonicalize().unwrap();
    assert!(accounts.remove(&new.id).unwrap());
    let replacement = home.join("replacement");
    std::fs::create_dir_all(&replacement).unwrap();
    let link = home.join(".claude");
    std::fs::rename(&link, home.join("saved")).unwrap();
    crate::files::tests::redirect_folder(&link, &replacement);
    let next = accounts.add("claude", "New", None, true).unwrap();
    let mut redirected = usage_set(&data, &home).unwrap();
    redirected[0].home = original;
    assert_eq!(
        claim_imports(&data, &home, &redirected, &mut Vec::new(), &[]),
        0
    );
    assert!(usage.events(0, Some(&next.id)).unwrap().is_empty());
    assert_eq!(usage.events(0, Some(&new.id)).unwrap().len(), 1);
}

#[cfg(test)]
#[test]
fn reimport_recovers_usage_without_transcript_folders() {
    for provider in ["opencode", "antigravity"] {
        let dir = tempfile::tempdir().unwrap();
        let data = dir.path().join("data");
        let home = dir.path().join("home");
        let accounts = seq_accounts::Accounts::open(&data, &home).unwrap();
        let usage = seq_usage::Usage::open(data.join("usage.db"), jiff::tz::TimeZone::UTC).unwrap();
        let private = accounts.add(provider, "Work", None, false).unwrap();
        let imported = accounts.add(provider, "Default", None, true).unwrap();
        for a in [&private, &imported] {
            let event = seq_usage::RunUsage {
                provider: provider.into(),
                account_id: a.id.clone(),
                session_id: a.id.clone(),
                project: "p".into(),
                model: "unknown".into(),
                ts: 1_800_000_000_000,
                input: 15,
                output: 0,
                cache_write: 0,
                cache_read: 0,
                reasoning: 0,
                request_id: None,
                task_class: seq_usage::RunClass::ChatTurn,
            }
            .into_event();
            assert!(usage.insert(&event).unwrap());
            assert!(accounts.remove(&a.id).unwrap());
        }
        let new = accounts.add(provider, "Default", None, true).unwrap();
        assert_ne!(new.id, imported.id);
        let set = usage_set(&data, &home).unwrap();
        assert!(seq_shell::limits_probe::log_roots(&set).is_empty());
        let mut claimed = Vec::new();
        assert_eq!(
            claim_imports(&data, &home, &set, &mut claimed, &[]),
            1,
            "{provider}"
        );
        assert_eq!(claim_imports(&data, &home, &set, &mut claimed, &[]), 0);
        assert_eq!(claim_imports(&data, &home, &set, &mut Vec::new(), &[]), 0);
        assert_eq!(
            usage.events(0, Some(&new.id)).unwrap()[0].session_id,
            imported.id
        );
        assert_eq!(usage.events(0, Some(&private.id)).unwrap().len(), 1);
        assert_eq!(usage.events(0, None).unwrap().len(), 2);
    }
}

#[cfg(test)]
#[test]
fn private_antigravity_never_watches_the_default_store() {
    let dir = tempfile::tempdir().unwrap();
    let data = dir.path().join("data");
    let home = dir.path().join("home");
    let defaults = vec![home.join(".gemini/antigravity/conversations")];
    std::fs::create_dir_all(&defaults[0]).unwrap();
    let accounts = seq_accounts::Accounts::open(&data, &home).unwrap();
    let private = accounts.add("antigravity", "Work", None, false).unwrap();
    let imported = accounts.add("antigravity", "Default", None, true).unwrap();
    let watched =
        |a: &Account| antigravity_watch_set(&data, &home, &defaults, std::slice::from_ref(a)).dirs;
    let default = defaults[0].canonicalize().unwrap();
    assert!(watched(&imported).contains(&default));
    let own = watched(&private);
    assert!(own.contains(&private.home.canonicalize().unwrap()));
    assert!(!own.contains(&default));
    let (tx, rx) = mpsc::channel();
    tx.send(AgSignal::Stop).unwrap();
    let seen = std::cell::RefCell::new(Vec::new());
    supervise_antigravity(
        &data,
        &home,
        &defaults,
        || vec![private.clone(), imported.clone()],
        |id, dirs| {
            seen.borrow_mut().push((id.to_owned(), dirs.to_vec()));
            0
        },
        |_, _| None,
        tx,
        rx,
        &RealClock,
        |_| unreachable!(),
    );
    assert_eq!(
        seen.into_inner(),
        [(private.id, vec![]), (imported.id, defaults)]
    );
}

#[cfg(test)]
#[test]
fn reimport_includes_the_retiring_scanners_last_batch() {
    let dir = tempfile::tempdir().unwrap();
    let data = dir.path().join("data");
    let home = dir.path().join("home");
    let accounts = seq_accounts::Accounts::open(&data, &home).unwrap();
    let old = accounts.add("claude", "Default", None, true).unwrap();
    let root = LogRoot::claude(&old.id, &old.home);
    std::fs::create_dir_all(&root.dir).unwrap();
    let log = root.dir.join("chat.jsonl");
    let line = |id: &str| {
        format!(
            "{}\n",
            serde_json::json!({
                "timestamp":"2025-01-01T00:00:00Z","message":{"id":id,"usage":{"input_tokens":15}}
            })
        )
    };
    std::fs::write(&log, line("first")).unwrap();
    let db = data.join("usage.db");
    let (tx, rx) = mpsc::channel();
    let (release, wait) = mpsc::channel();
    let wait = sequence_core::sync::Mutex::new(wait);
    let sent = std::sync::atomic::AtomicBool::new(false);
    let old_db = db.clone();
    let stop = tx.clone();
    // Hold a final scan until the supervisor has observed the new account.
    let heard = Arc::new(move |_: usize| {
        if sent.swap(true, Ordering::SeqCst) {
            return;
        }
        tx.send(Signal::Refresh).unwrap();
        wait.lock()
            .unwrap()
            .recv_timeout(Duration::from_secs(10))
            .unwrap();
        std::fs::write(&log, line("first") + &line("last")).unwrap();
        let usage = seq_usage::Usage::open(&old_db, jiff::tz::TimeZone::UTC).unwrap();
        assert_eq!(usage.scan(&root).unwrap(), 1);
    });
    let first = std::cell::Cell::new(true);
    let read = || {
        let initial = first.replace(false);
        if !initial {
            accounts.remove(&old.id).unwrap();
            accounts.add("claude", "Default", None, true).unwrap();
        }
        let set = usage_set(&data, &home).unwrap();
        if !initial {
            release.send(()).unwrap();
            stop.send(Signal::Stop).unwrap();
        }
        set
    };
    supervise(&data, &home, read, rx, &RealClock, heard);
    let usage = seq_usage::Usage::open(&db, jiff::tz::TimeZone::UTC).unwrap();
    let new = accounts.list().unwrap().pop().unwrap();
    assert_eq!(usage.events(0, None).unwrap().len(), 2);
    assert_eq!(usage.events(0, Some(&new.id)).unwrap().len(), 2);
}
