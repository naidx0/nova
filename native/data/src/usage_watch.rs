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

use seq_usage::LogRoot;

/// Time as the watchers wait on it: the real clock in the app, a fake one in tests, so a test runs idle minutes at once.
/// Every timed wait in this module goes through it.
pub trait Clock: Send + Sync + 'static {
    fn now(&self) -> Instant;
    /// The next message on `rx`, waiting at most `limit` (`None`: until one comes or every sender is gone).
    fn recv<T>(&self, rx: &mpsc::Receiver<T>, limit: Option<Duration>) -> Result<T, mpsc::RecvTimeoutError>;
}

pub struct RealClock;

impl Clock for RealClock {
    fn now(&self) -> Instant {
        Instant::now()
    }
    fn recv<T>(&self, rx: &mpsc::Receiver<T>, limit: Option<Duration>) -> Result<T, mpsc::RecvTimeoutError> {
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
    let list = seq_accounts::Accounts::open(data.to_path_buf(), home.to_path_buf()).and_then(|a| a.list()).ok()?;
    Some(seq_shell::limits_probe::usage_accounts(data, list))
}

/// The folders whose logs are usage: the usage set's; `None` when accounts.db cannot be read.
pub fn roots(data: &Path, home: &Path) -> Option<Vec<LogRoot>> {
    Some(seq_shell::limits_probe::log_roots(&usage_set(data, home)?))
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
pub fn run(db: &Path, roots: &[LogRoot], stop: mpsc::Receiver<()>, mut ingested: impl FnMut(usize)) {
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
    let relevant = ev.paths.is_empty() || ev.paths.iter().any(|p| is_accounts_file(p) || p == stamp_dir);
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
pub fn watch_accounts(data: &Path, on_change: Change, on_dead: Change) -> Option<notify::RecommendedWatcher> {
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
fn start_poll<C: Clock>(data: &Path, clock: Arc<C>, on_change: Change, rebuild: Rebuild, slot: &Arc<PollSlot>, why: &str) -> bool {
    let mut g = slot.lock().unwrap_or_else(|e| e.into_inner());
    if g.is_some() {
        return false;
    }
    eprintln!("Account changes are checked every {} seconds: the folder watcher {why}.", FALLBACK_EVERY.as_secs());
    let gen = POLL_GEN.fetch_add(1, Ordering::SeqCst);
    let (tx, rx) = mpsc::channel::<()>();
    let (data, mut last) = (data.to_path_buf(), accounts_stamp(data));
    let slot = Arc::downgrade(slot);
    let spawned = std::thread::Builder::new().name("usage-accounts-poll".into()).spawn(move || {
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
    watcher: impl Fn(&Path, Change, Change) -> Option<notify::RecommendedWatcher> + Send + Sync + 'static,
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
        let (data, on_change, on_dead, slot) = (data.to_path_buf(), on_change.clone(), on_dead, slot.clone());
        Arc::new(move || match watcher(&data, on_change.clone(), on_dead.clone()) {
            Some(w) => {
                *slot.lock().unwrap_or_else(|e| e.into_inner()) = Some(w);
                true
            }
            None => false,
        })
    };
    *dead.lock().unwrap_or_else(|e| e.into_inner()) = Some({
        let (data, clock, on_change, rebuild) = (data.to_path_buf(), clock.clone(), on_change.clone(), rebuild.clone());
        let poll = Arc::downgrade(&poll);
        Arc::new(move || {
            let Some(poll) = poll.upgrade() else { return };
            // A rebuild that holds is done; one that fails polls. Either way the gap since the last event is read once.
            if rebuild() || start_poll(&data, clock.clone(), on_change.clone(), rebuild.clone(), &poll, "stopped") {
                on_change();
            }
        })
    });
    if !rebuild() {
        start_poll(data, clock, on_change, rebuild, &poll, "did not start");
    }
    AccountsWatch { _watcher: slot, _dead: dead, _poll: poll }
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

fn antigravity_watch_set(data: &Path, home: &Path, dirs: &[PathBuf], accounts: &[String]) -> AgWatchSet {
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
        let Some(parent) = p.ancestors().skip(1).find(|a| a.is_dir()) else { return };
        let parent_c = canon(parent);
        // The home folder or above would wake the app on every write anywhere under it (FSEvents filters in-process).
        if !wait || home.starts_with(&parent_c) {
            return;
        }
        let w = (parent_c.clone(), parent_c.join(p.strip_prefix(parent).unwrap_or(p)));
        if !set.waiting.contains(&w) {
            set.waiting.push(w);
        }
    };
    for d in dirs {
        want(d, true);
    }
    for account_id in accounts {
        if account_id.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-')) {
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
            name.ends_with(".db") || name.ends_with(".db-wal") || name.contains("antigravity") || name == "conversations"
        })
}

/// What one watcher result does to the Antigravity watch: an `Err` is a dead watcher the supervisor rebuilds
/// (the fallback poll meanwhile), a rescan flag means events were lost and the watch set and stores are read
/// again, and anything else changes the stores only when a path under a wanted folder or a store file moved.
fn ag_signal(waiting: &[(PathBuf, PathBuf)], res: notify::Result<notify::Event>) -> Option<AgSignal> {
    let Ok(ev) = res else {
        return Some(AgSignal::WatchFailed);
    };
    if ev.need_rescan() {
        return Some(AgSignal::StoreChanged);
    }
    // An entry made in a waited-on parent on the way to the folder; the parent's own events (its creation) are not.
    let on_the_way = ev.paths.iter().any(|p| waiting.iter().any(|(parent, w)| p != parent && w.starts_with(p)));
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
/// `read(account)` reads one account's stores ([`antigravity_once`] in the app); `watcher` builds the store watcher
/// ([`watch_antigravity_dirs`] in the app; a test passes one that fails).
#[allow(clippy::too_many_arguments)]
pub fn supervise_antigravity<C: Clock>(
    data: &Path,
    home: &Path,
    dirs: &[PathBuf],
    accounts_now: impl Fn() -> Vec<String>,
    read: impl Fn(&str) -> usize,
    watcher: impl Fn(&AgWatchSet, mpsc::Sender<AgSignal>) -> AgWatcher,
    store_tx: mpsc::Sender<AgSignal>,
    signals: mpsc::Receiver<AgSignal>,
    clock: &C,
    mut ingested: impl FnMut(usize),
) {
    // With something wanted and no watcher covering all of it, the stores poll until a build does.
    let covered = |w: &AgWatcher, set: &AgWatchSet| !set.wants() || w.as_ref().is_some_and(|(_, clean)| *clean);
    let mut accounts = accounts_now();
    let mut watched = antigravity_watch_set(data, home, dirs, &accounts);
    let mut store_watcher = watcher(&watched, store_tx.clone());
    let mut failed = !covered(&store_watcher, &watched);
    if !accounts.is_empty() {
        let n: usize = accounts.iter().map(|account| read(account)).sum();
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
                    let n: usize = accounts.iter().map(|account| read(account)).sum();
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
            let left = until.map(|u| u.saturating_duration_since(clock.now())).filter(|d| !d.is_zero());
            let sig = match left {
                Some(d) => clock.recv(&signals, Some(d)),
                None => signals.try_recv().map_err(|_| mpsc::RecvTimeoutError::Timeout),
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
            let n: usize = accounts.iter().map(|account| read(account)).sum();
            if n > 0 {
                ingested(n);
            }
        }
    }
}

/// The signal senders and accounts-directory watcher `start` keeps alive for the process.
type Watchers = (mpsc::Sender<Signal>, mpsc::Sender<AgSignal>, AccountsWatch);

static WATCHERS: std::sync::OnceLock<sequence_core::sync::Mutex<Option<Watchers>>> = std::sync::OnceLock::new();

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
    if let Some((old, old_ag, _old_watcher)) = slot.lock().unwrap_or_else(|e| e.into_inner()).replace((tx, ag_tx, watcher)) {
        let _ = old.send(Signal::Stop);
        let _ = old_ag.send(AgSignal::Stop);
    }
    // Antigravity keeps its turns in SQLite stores and per-account Gemini profiles, not logs to tail: wake only when
    // accounts or watched Antigravity store files change.
    {
        let (ag_data, ag_home, ag_db, ag_events) = (data.clone(), home.clone(), data.join("usage.db"), events.clone());
        let _ = std::thread::Builder::new().name("usage-antigravity".into()).spawn(move || {
            let dirs = seq_usage::antigravity::roots(&ag_home, std::env::var("ANTIGRAVITY_DATA_DIR").ok().as_deref());
            let (acc_data, home_for_ag) = (ag_data.clone(), ag_home.clone());
            let last_accounts = std::cell::RefCell::new(Vec::new());
            supervise_antigravity(
                &ag_data,
                &home_for_ag,
                &dirs,
                move || {
                    let read = usage_set(&acc_data, &ag_home).map(|set| {
                        set.into_iter().filter(|a| a.provider == "antigravity").map(|a| a.id).collect()
                    });
                    or_last(read, &mut last_accounts.borrow_mut())
                },
                |account| antigravity_once(&ag_db, account, &dirs),
                watch_antigravity_dirs,
                ag_store_tx,
                ag_rx,
                &RealClock,
                |n| ag_events.emit("usage://ingested", serde_json::json!({ "count": n })),
            );
        });
    }
    let _ = std::thread::Builder::new().name("usage-watch".into()).spawn(move || {
        let db = data.join("usage.db");
        let claim_events = events.clone();
        let ingested = move |n: usize| events.emit("usage://ingested", serde_json::json!({ "count": n }));
        let claimed = std::cell::RefCell::new(Vec::new());
        let last_roots = std::cell::RefCell::new(Vec::new());
        let roots_now = || {
            let r = or_last(roots(&data, &home), &mut last_roots.borrow_mut());
            if *claimed.borrow() != keys(&r) {
                let moved = claim_default_homes(&db, &r, &seq_usage::habits::default_roots(&home));
                if moved > 0 {
                    claim_events.emit("usage://ingested", serde_json::json!({ "count": moved }));
                }
                *claimed.borrow_mut() = keys(&r);
            }
            r
        };
        supervise(&db, roots_now, rx, &RealClock, std::sync::Arc::new(ingested));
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

/// A CLI's default home (`~/.claude`, `~/.codex`) read before as `default`, `default-<cli>`, or a removed account id
/// and now an active account's home: its unowned rows move to that account (`Usage::claim_unowned`) without touching
/// any other active account's rows. Without it the adopted or re-added account showed only chats begun after adoption,
/// since `ingest_cursors` and `dedupe_key` already hold the history (Nov 24, "Claude usage shows one chat").
pub fn claim_default_homes(db: &Path, roots: &[LogRoot], defaults: &[LogRoot]) -> usize {
    let Ok(u) = seq_usage::Usage::open(db, jiff::tz::TimeZone::system()) else { return 0 };
    let mut moved = 0;
    for r in roots.iter().filter(|r| defaults.iter().any(|d| d.provider == r.provider && same_dir(&d.dir, &r.dir))) {
        let keep: Vec<&str> = roots
            .iter()
            .filter(|x| x.provider == r.provider)
            .map(|x| x.account_id.as_str())
            .collect();
        moved += u.claim_unowned(&r.provider, &keep, &r.account_id).unwrap_or(0);
    }
    moved
}

/// What a set of roots reads, to tell when it changed.
fn keys(roots: &[LogRoot]) -> Vec<(String, String, PathBuf)> {
    roots.iter().map(|r| (r.provider.clone(), r.account_id.clone(), r.dir.clone())).collect()
}

/// [`run`] on `roots_now()`'s roots, started again whenever `signals` notifies of an account or provider change
/// (clean-machine pass, Nov 23: the roots were read once at launch, before the first probe adopted the CLIs already
/// signed in, so a fresh machine read no usage at all; an account added in Settings was not read until the next
/// launch either). Parks on `signals.recv()` with no timer at idle until a refresh or stop arrives.
pub fn supervise<C: Clock>(
    db: &Path,
    roots_now: impl Fn() -> Vec<LogRoot>,
    signals: mpsc::Receiver<Signal>,
    clock: &C,
    ingested: std::sync::Arc<dyn Fn(usize) + Send + Sync>,
) {
    type Watching = (Vec<(String, String, PathBuf)>, mpsc::Sender<()>, std::thread::JoinHandle<()>);
    let mut current: Option<Watching> = None;
    let stop_child = |current: &mut Option<Watching>| {
        if let Some((_, tx, t)) = current.take() {
            let _ = tx.send(());
            let _ = t.join();
        }
    };
    loop {
        let roots = roots_now();
        let next_keys = keys(&roots);
        if current.as_ref().is_none_or(|(k, _, _)| *k != next_keys) {
            stop_child(&mut current);
            if !roots.is_empty() {
                let (tx, rx) = mpsc::channel();
                let (db, heard) = (db.to_path_buf(), ingested.clone());
                let t = std::thread::spawn(move || run(&db, &roots, rx, |n| heard(n)));
                current = Some((next_keys, tx, t));
            }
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
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};

    /// A clock that moves only when the test says so; a wait checks its channel every real millisecond.
    struct FakeClock {
        base: Instant,
        ms: AtomicU64,
    }

    impl FakeClock {
        fn new() -> Arc<Self> {
            Arc::new(FakeClock { base: Instant::now(), ms: AtomicU64::new(0) })
        }
        fn advance(&self, by: Duration) {
            self.ms.fetch_add(by.as_millis() as u64, Ordering::SeqCst);
        }
    }

    impl Clock for FakeClock {
        fn now(&self) -> Instant {
            self.base + Duration::from_millis(self.ms.load(Ordering::SeqCst))
        }
        fn recv<T>(&self, rx: &mpsc::Receiver<T>, limit: Option<Duration>) -> Result<T, mpsc::RecvTimeoutError> {
            let until = limit.map(|d| self.now() + d);
            loop {
                match rx.try_recv() {
                    Ok(v) => return Ok(v),
                    Err(mpsc::TryRecvError::Disconnected) => return Err(mpsc::RecvTimeoutError::Disconnected),
                    Err(mpsc::TryRecvError::Empty) => {}
                }
                if until.is_some_and(|u| self.now() >= u) {
                    return Err(mpsc::RecvTimeoutError::Timeout);
                }
                std::thread::sleep(Duration::from_millis(1));
            }
        }
    }

    /// Waits (real time, at most 5 s) until `n` reaches `at_least`.
    fn wait_for(n: &AtomicUsize, at_least: usize) {
        let deadline = Instant::now() + Duration::from_secs(5);
        while n.load(Ordering::SeqCst) < at_least && Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(2));
        }
    }

    /// The done-criterion of the idle work: with nothing changing, ten minutes on the clock open accounts.db once per
    /// watcher (at start) and never again. A periodic re-read on the clock (the old 10 s `ROOTS_EVERY`) fails this.
    #[test]
    fn ten_idle_minutes_open_accounts_db_only_at_start() {
        let dir = crate::testing::TestDir::new("usage-watch-ten-min").into_inner();
        let (data, home) = (dir.join("data"), dir.join("home"));
        std::fs::create_dir_all(&data).unwrap();
        seq_accounts::Accounts::open(data.clone(), home.clone()).unwrap();
        assert!(data.join("accounts.db").exists(), "every usage_set call below opens it");
        let clock = FakeClock::new();
        let (tx, rx) = mpsc::channel();
        let (ag_tx, ag_rx) = mpsc::channel();
        let (fs_tx, fs_ag_tx) = (tx.clone(), ag_tx.clone());
        let on_change: Change = Arc::new(move || {
            let _ = fs_tx.send(Signal::Refresh);
            let _ = fs_ag_tx.send(AgSignal::AccountsChanged);
        });
        let _watch = watch_accounts_or_poll(&data, clock.clone(), on_change, watch_accounts);

        let (opens, ag_opens) = (Arc::new(AtomicUsize::new(0)), Arc::new(AtomicUsize::new(0)));
        let (o, d, h, c) = (opens.clone(), data.clone(), home.clone(), clock.clone());
        let t = std::thread::spawn(move || {
            let roots_now = || {
                o.fetch_add(1, Ordering::SeqCst);
                roots(&d, &h).unwrap_or_default()
            };
            supervise(&d.join("usage.db"), roots_now, rx, c.as_ref(), Arc::new(|_| {}));
        });
        let (o, d, h, c, store_tx) = (ag_opens.clone(), data.clone(), home.clone(), clock.clone(), ag_tx.clone());
        let ag_t = std::thread::spawn(move || {
            let accounts_now = || {
                o.fetch_add(1, Ordering::SeqCst);
                usage_set(&d, &h).unwrap_or_default().into_iter().filter(|a| a.provider == "antigravity").map(|a| a.id).collect()
            };
            supervise_antigravity(&d, &h, &[], accounts_now, |_| 0, watch_antigravity_dirs, store_tx, ag_rx, c.as_ref(), |_| {});
        });
        wait_for(&opens, 1);
        wait_for(&ag_opens, 1);

        for _ in 0..60 {
            clock.advance(Duration::from_secs(10));
            std::thread::sleep(Duration::from_millis(5));
        }
        assert_eq!(opens.load(Ordering::SeqCst), 1, "usage-watch reopened accounts.db with nothing changed");
        assert_eq!(ag_opens.load(Ordering::SeqCst), 1, "usage-antigravity reopened accounts.db with nothing changed");

        // The control: a real change is still heard, so the counters above can move.
        seq_accounts::Accounts::open(data.clone(), home.clone()).unwrap().add("claude", "Default", None, true).unwrap();
        wait_for(&opens, 2);
        assert!(opens.load(Ordering::SeqCst) >= 2, "an account change reopens accounts.db");

        tx.send(Signal::Stop).unwrap();
        ag_tx.send(AgSignal::Stop).unwrap();
        t.join().unwrap();
        ag_t.join().unwrap();
    }

    /// The watchers' own reads must not look like a change: a reader opening accounts.db makes an empty WAL and closing
    /// it removes it. Before, the watcher stamped that and refreshed again, reopening in a loop (3 to 13 opens at idle).
    #[test]
    fn reading_accounts_db_does_not_change_its_stamp() {
        let dir = crate::testing::TestDir::new("usage-watch-own-read").into_inner();
        let (data, home) = (dir.join("data"), dir.join("home"));
        std::fs::create_dir_all(&data).unwrap();
        seq_accounts::Accounts::open(data.clone(), home.clone()).unwrap();
        let at_rest = accounts_stamp(&data);
        let reader = seq_accounts::Accounts::open(data.clone(), home.clone()).unwrap();
        reader.list().unwrap();
        assert_eq!(accounts_stamp(&data), at_rest, "a reader holding accounts.db");
        drop(reader);
        assert_eq!(accounts_stamp(&data), at_rest, "after it closed");
    }

    /// A WAL reused at the same length within one mtime tick is a real change the (length, mtime) stamp
    /// dropped. The stamp reads the content too.
    #[test]
    fn a_same_length_same_mtime_rewrite_changes_the_stamp() {
        let dir = crate::testing::TestDir::new("usage-watch-same-len").into_inner();
        let wal = dir.join("accounts.db-wal");
        let tick = std::time::SystemTime::UNIX_EPOCH + Duration::from_secs(1_800_000_000);
        let write = |body: &[u8]| {
            std::fs::write(&wal, body).unwrap();
            std::fs::File::options().write(true).open(&wal).unwrap().set_modified(tick).unwrap();
        };
        write(b"frame-one");
        let before = accounts_stamp(&dir);
        write(b"frame-two");
        assert_ne!(accounts_stamp(&dir), before, "new content at the same length and mtime");
    }

    /// An active Antigravity session writes its WAL many times a second, and each write read every store
    /// again. Store events in one short window are one read.
    #[test]
    fn a_burst_of_store_writes_is_read_once() {
        let dir = crate::testing::TestDir::new("usage-watch-ag-burst").into_inner();
        let clock = FakeClock::new();
        let reads = Arc::new(AtomicUsize::new(0));
        let (sig_tx, sig_rx) = mpsc::channel();
        let (r, d, c, store_tx) = (reads.clone(), dir.clone(), clock.clone(), sig_tx.clone());
        let t = std::thread::spawn(move || {
            let read = |_: &str| {
                r.fetch_add(1, Ordering::SeqCst);
                0
            };
            supervise_antigravity(&d, &d, &[], || vec!["ag-1".into()], read, watch_antigravity_dirs, store_tx, sig_rx, c.as_ref(), |_| {});
        });
        wait_for(&reads, 1);
        for _ in 0..5 {
            sig_tx.send(AgSignal::StoreChanged).unwrap();
            std::thread::sleep(Duration::from_millis(20));
        }
        assert_eq!(reads.load(Ordering::SeqCst), 1, "no read while the burst goes on");
        clock.advance(Duration::from_secs(1));
        wait_for(&reads, 2);
        std::thread::sleep(Duration::from_millis(50));
        assert_eq!(reads.load(Ordering::SeqCst), 2, "the burst is one read");
        sig_tx.send(AgSignal::Stop).unwrap();
        t.join().unwrap();
    }

    /// The Windows read loop's answer to a completion status is a pure decision in the vendored crate
    /// (the Win32 calls cannot run here): a buffer overflow flags a rescan, any other read error reaches
    /// the handler as an `Err` — never a silent unwatch, which left the accounts side deaf on Windows.
    #[test]
    fn a_windows_read_error_reports_and_a_full_buffer_rescans() {
        use notify::w32_status::{completion, Completion};
        let gone = || false;
        let here = || true;
        assert_eq!(completion(notify::w32_status::ERROR_SUCCESS, here), Completion::Events);
        assert_eq!(completion(notify::w32_status::ERROR_OPERATION_ABORTED, gone), Completion::Abort);
        assert_eq!(completion(notify::w32_status::ERROR_OPERATION_ABORTED, here), Completion::Abort);
        assert_eq!(completion(notify::w32_status::ERROR_ACCESS_DENIED, here), Completion::Events);
        assert_eq!(completion(notify::w32_status::ERROR_ACCESS_DENIED, gone), Completion::Gone);
        assert_eq!(completion(notify::w32_status::ERROR_NOTIFY_ENUM_DIR, here), Completion::Rescan);
        assert_eq!(completion(notify::w32_status::ERROR_NOTIFY_ENUM_DIR, gone), Completion::Rescan);
        assert_eq!(completion(87, here), Completion::Failed(87), "any other read error reports");
    }

    /// A rescan flag means events may have been lost: the accounts files are read at once, not filtered out
    /// the way an unknown-path event is. An `Err` from the watcher is the dead-watcher path.
    #[test]
    fn a_rescan_flag_re_reads_the_accounts_files_at_once() {
        let dir = crate::testing::TestDir::new("usage-watch-rescan").into_inner();
        let data = dir.join("data");
        std::fs::create_dir_all(&data).unwrap();
        let (changes, deads) = (Arc::new(AtomicUsize::new(0)), Arc::new(AtomicUsize::new(0)));
        let (c, d) = (changes.clone(), deads.clone());
        let on_change: Change = Arc::new(move || {
            c.fetch_add(1, Ordering::SeqCst);
        });
        let on_dead: Change = Arc::new(move || {
            d.fetch_add(1, Ordering::SeqCst);
        });
        let last = sequence_core::sync::Mutex::new(accounts_stamp(&data));
        let rescan = notify::Event::new(notify::EventKind::Other)
            .set_flag(notify::event::Flag::Rescan)
            .add_path(data.clone());
        accounts_event(Ok(rescan), &data, &last, &on_change, &on_dead);
        assert_eq!(changes.load(Ordering::SeqCst), 1, "a rescan reads now, with the stamp unmoved");
        assert_eq!(deads.load(Ordering::SeqCst), 0);
        accounts_event(Err(notify::Error::generic("read failed")), &data, &last, &on_change, &on_dead);
        assert_eq!(deads.load(Ordering::SeqCst), 1, "a read error is the dead-watcher path");
        // A quiet unrelated event still says nothing.
        let quiet = notify::Event::new(notify::EventKind::Access(notify::event::AccessKind::Any)).add_path(data.join("other.txt"));
        accounts_event(Ok(quiet), &data, &last, &on_change, &on_dead);
        assert_eq!(changes.load(Ordering::SeqCst), 1);
    }

    /// The Antigravity watcher's error and rescan results used to be dropped: a dead watcher went quiet and
    /// a rescan on a waited-on parent was filtered out by `p != parent`. Both ask for the watch set and the
    /// stores to be read again.
    #[test]
    fn an_antigravity_watcher_error_or_rescan_reads_again() {
        let waiting = vec![(PathBuf::from("/p"), PathBuf::from("/p/wanted"))];
        assert_eq!(
            ag_signal(&waiting, Err(notify::Error::generic("x"))),
            Some(AgSignal::WatchFailed),
            "a dead watcher is a rebuild, not silence"
        );
        let rescan = notify::Event::new(notify::EventKind::Other)
            .set_flag(notify::event::Flag::Rescan)
            .add_path(PathBuf::from("/p"));
        assert_eq!(
            ag_signal(&waiting, Ok(rescan)),
            Some(AgSignal::StoreChanged),
            "a rescan on the waited-on parent itself still reads"
        );
        // A folder appearing on the way to a waited-for store dir is a change; the parent's own events are not.
        let made = notify::Event::new(notify::EventKind::Create(notify::event::CreateKind::Folder))
            .add_path(PathBuf::from("/p/wanted"));
        assert_eq!(ag_signal(&waiting, Ok(made)), Some(AgSignal::StoreChanged));
        let own = notify::Event::new(notify::EventKind::Create(notify::event::CreateKind::Folder))
            .add_path(PathBuf::from("/p"));
        assert_eq!(ag_signal(&waiting, Ok(own)), None);
    }

    /// A watcher with nothing bound to it, for the failure-path tests.
    fn bare_watcher() -> Option<(notify::RecommendedWatcher, bool)> {
        notify::recommended_watcher(|_: notify::Result<notify::Event>| {})
            .ok()
            .map(|w| (w, true))
    }

    /// With no watcher able to start, the Antigravity side went quiet forever: a store written while it was
    /// down was never read. It falls back to the same slow poll as the accounts side — every tick retries
    /// the watcher, then reads — and the first clean build ends the poll.
    #[test]
    fn an_antigravity_watcher_that_cannot_start_polls_until_one_can() {
        let dir = crate::testing::TestDir::new("usage-watch-ag-down").into_inner();
        let (data, home) = (dir.join("data"), dir.join("home"));
        let store = home.join(".gemini/antigravity");
        std::fs::create_dir_all(&store).unwrap();
        std::fs::create_dir_all(&data).unwrap();
        let clock = FakeClock::new();
        let (builds, reads) = (Arc::new(AtomicUsize::new(0)), Arc::new(AtomicUsize::new(0)));
        let (sig_tx, sig_rx) = mpsc::channel();
        let (b, r, d, h, s, c, store_tx) = (
            builds.clone(),
            reads.clone(),
            data.clone(),
            home.clone(),
            store.clone(),
            clock.clone(),
            sig_tx.clone(),
        );
        let t = std::thread::spawn(move || {
            let read = |_: &str| {
                r.fetch_add(1, Ordering::SeqCst);
                0
            };
            let watcher = move |_: &AgWatchSet, _: mpsc::Sender<AgSignal>| {
                match b.fetch_add(1, Ordering::SeqCst) {
                    0 => None,                                   // cannot start at all
                    1 => bare_watcher().map(|(w, _)| (w, false)), // builds but binds nothing
                    _ => bare_watcher(),
                }
            };
            supervise_antigravity(&d, &h, &[s], || vec!["ag-1".into()], read, watcher, store_tx, sig_rx, c.as_ref(), |_| {});
        });
        wait_for(&reads, 1);
        assert_eq!(reads.load(Ordering::SeqCst), 1, "read once at start");

        // The down watcher polls: each tick retries the build and reads.
        clock.advance(FALLBACK_EVERY);
        wait_for(&reads, 2);
        wait_for(&builds, 2);
        clock.advance(FALLBACK_EVERY);
        wait_for(&reads, 3);
        wait_for(&builds, 3);

        // The first clean build ends the poll: an hour passes with no more builds or reads.
        clock.advance(Duration::from_secs(3600));
        std::thread::sleep(Duration::from_millis(50));
        assert_eq!(builds.load(Ordering::SeqCst), 3, "a clean watcher stops the poll");
        assert_eq!(reads.load(Ordering::SeqCst), 3, "and parked again means no reads");
        sig_tx.send(AgSignal::Stop).unwrap();
        t.join().unwrap();
    }

    /// Advances `clock` a minute at a time (at most an hour) until `rx` hears something; whether it did.
    fn heard_within_an_hour(clock: &FakeClock, rx: &mpsc::Receiver<()>) -> bool {
        (0..60).any(|_| {
            clock.advance(Duration::from_secs(60));
            rx.recv_timeout(Duration::from_millis(20)).is_ok()
        })
    }

    /// When the folder watcher cannot start (or stops working) nothing refreshed and nothing said so.
    /// A slow poll takes over then, and only then: an account seqd (or the app's own adoption) adds is still heard.
    #[test]
    fn account_changes_are_heard_when_the_folder_watcher_fails_or_dies() {
        let dir = crate::testing::TestDir::new("usage-watch-fallback").into_inner();
        let (data, home) = (dir.join("data"), dir.join("home"));
        std::fs::create_dir_all(&data).unwrap();
        let accounts = seq_accounts::Accounts::open(data.clone(), home.clone()).unwrap();
        let clock = FakeClock::new();

        let (tx, rx) = mpsc::channel();
        let _failed = watch_accounts_or_poll(&data, clock.clone(), Arc::new(move || tx.send(()).unwrap()), |_, _, _| None);
        accounts.add("claude", "Default", None, true).unwrap();
        assert!(heard_within_an_hour(&clock, &rx), "a watcher that never started: the change is still heard");

        let (tx, rx) = mpsc::channel();
        let dead: Arc<sequence_core::sync::Mutex<Option<Change>>> = Default::default();
        let keep = dead.clone();
        let first = Arc::new(AtomicUsize::new(0));
        let n = first.clone();
        // The first watcher is quiet so the death can be fired by hand; a rebuilt one gets the real callbacks —
        // a successful rebuild stands the poll down, so only a live watcher can hear what comes after.
        let silent = move |d: &Path, on_change: Change, on_dead: Change| {
            *keep.lock().unwrap() = Some(on_dead.clone());
            if n.fetch_add(1, Ordering::SeqCst) == 0 {
                watch_accounts(d, Arc::new(|| {}), Arc::new(|| {}))
            } else {
                watch_accounts(d, on_change, on_dead)
            }
        };
        let _dying = watch_accounts_or_poll(&data, clock.clone(), Arc::new(move || tx.send(()).unwrap()), silent);
        accounts.add("codex", "Default", None, true).unwrap();
        assert!(!heard_within_an_hour(&clock, &rx), "a working watcher: no poll runs beside it");
        let on_dead = dead.lock().unwrap().clone().expect("the watcher was given its on_dead");
        on_dead();
        on_dead();
        assert!(rx.recv_timeout(Duration::from_secs(5)).is_ok(), "the change missed while it died is read once");
        accounts.add("gemini", "Default", None, true).unwrap();
        assert!(heard_within_an_hour(&clock, &rx), "a watcher that died: later changes are heard");
    }

    /// The fallback poll used to be one-way: once an Err started it, PollSlot stayed set and the watcher was never
    /// built again. Now a death rebuilds at once, and a rebuild that fails polls at the slow tick and retries each
    /// tick — the first rebuild that holds stands the poll back down.
    #[test]
    fn a_dead_accounts_watcher_is_rebuilt_and_the_poll_stands_down() {
        let dir = crate::testing::TestDir::new("usage-watch-rebuild").into_inner();
        let (data, home) = (dir.join("data"), dir.join("home"));
        std::fs::create_dir_all(&data).unwrap();
        let accounts = seq_accounts::Accounts::open(data.clone(), home.clone()).unwrap();
        let clock = FakeClock::new();

        let (tx, rx) = mpsc::channel();
        let (builds, dead) = (Arc::new(AtomicUsize::new(0)), Arc::new(sequence_core::sync::Mutex::new(None::<Change>)));
        let (b, d) = (builds.clone(), dead.clone());
        // A factory whose first rebuild fails and whose next one holds: `watch_accounts` here answers Some on
        // every call but the one marked to fail (a bound watcher is not needed for the poll accounting).
        let factory = move |_: &Path, _: Change, on_dead: Change| {
            *d.lock().unwrap() = Some(on_dead);
            match b.fetch_add(1, Ordering::SeqCst) {
                1 => None, // the rebuild attempted on the death itself fails
                _ => notify::recommended_watcher(|_: notify::Result<notify::Event>| {}).ok(),
            }
        };
        let _watch = watch_accounts_or_poll(&data, clock.clone(), Arc::new(move || tx.send(()).unwrap()), factory);
        assert_eq!(builds.load(Ordering::SeqCst), 1, "the watcher built at start");

        // Death: the rebuild fails, so the poll covers it — and the gap is read once.
        let on_dead = dead.lock().unwrap().clone().expect("the watcher was given its on_dead");
        on_dead();
        assert!(rx.recv_timeout(Duration::from_secs(5)).is_ok(), "the death is read once");
        assert_eq!(builds.load(Ordering::SeqCst), 2, "the death tried a rebuild");

        // The first poll tick retries the build; this one holds and the poll ends. A tick's deadline is set
        // when the poll thread enters its wait, so an advance that lands first only moves it further out:
        // advance until a tick has run.
        for _ in 0..60 {
            if builds.load(Ordering::SeqCst) >= 3 {
                break;
            }
            clock.advance(FALLBACK_EVERY);
            std::thread::sleep(Duration::from_millis(5));
        }
        assert!(builds.load(Ordering::SeqCst) >= 3, "a poll tick retried the build");

        // A change after that is heard by nobody: the poll stood down and the placeholder watcher binds nothing
        // (a live poll would tick on each advance and report the stamp change).
        accounts.add("claude", "Default", None, true).unwrap();
        assert!(!heard_within_an_hour(&clock, &rx), "a rebuilt watcher stands the poll down");
        assert_eq!(builds.load(Ordering::SeqCst), 3, "and no further builds happen at idle");
    }

    /// A watcher that never builds: the poll reads the account files each tick and keeps retrying the build —
    /// it neither stops early nor gives up on the watcher.
    #[test]
    fn an_accounts_watcher_that_stays_down_polls_and_keeps_retrying() {
        let dir = crate::testing::TestDir::new("usage-watch-persistent").into_inner();
        let (data, home) = (dir.join("data"), dir.join("home"));
        std::fs::create_dir_all(&data).unwrap();
        let accounts = seq_accounts::Accounts::open(data.clone(), home.clone()).unwrap();
        let clock = FakeClock::new();

        let (tx, rx) = mpsc::channel();
        let builds = Arc::new(AtomicUsize::new(0));
        let b = builds.clone();
        let factory = move |_: &Path, _: Change, _: Change| -> Option<notify::RecommendedWatcher> {
            b.fetch_add(1, Ordering::SeqCst);
            None
        };
        let _watch = watch_accounts_or_poll(&data, clock.clone(), Arc::new(move || tx.send(()).unwrap()), factory);
        assert_eq!(builds.load(Ordering::SeqCst), 1, "the build was attempted at start");

        accounts.add("claude", "Default", None, true).unwrap();
        assert!(heard_within_an_hour(&clock, &rx), "the poll reads the change a dead watcher missed");
        assert!(builds.load(Ordering::SeqCst) >= 2, "the poll tick retried the build");

        accounts.add("codex", "Default", None, true).unwrap();
        assert!(heard_within_an_hour(&clock, &rx), "later changes keep landing while the watcher is down");
        assert!(builds.load(Ordering::SeqCst) >= 3, "every tick retries the build");
    }

    /// The watched folders were fixed at launch, so an Antigravity folder made later (the CLI's first
    /// run) was never read. Its nearest existing parent is watched, and the folder is read once it appears.
    #[test]
    fn an_antigravity_folder_made_after_launch_is_read() {
        let dir = crate::testing::TestDir::new("usage-watch-ag-late-dir").into_inner();
        let (data, home) = (dir.join("data"), dir.join("home"));
        std::fs::create_dir_all(home.join(".gemini")).unwrap();
        std::fs::create_dir_all(&data).unwrap();
        let late = home.join(".gemini/antigravity");
        let reads = Arc::new(AtomicUsize::new(0));
        let (sig_tx, sig_rx) = mpsc::channel();
        let (r, d, h, dirs, store_tx) = (reads.clone(), data.clone(), home.clone(), vec![late.clone()], sig_tx.clone());
        let t = std::thread::spawn(move || {
            let read = |_: &str| {
                r.fetch_add(1, Ordering::SeqCst);
                0
            };
            supervise_antigravity(&d, &h, &dirs, || vec!["ag-1".into()], read, watch_antigravity_dirs, store_tx, sig_rx, &RealClock, |_| {});
        });
        wait_for(&reads, 1);
        assert_eq!(reads.load(Ordering::SeqCst), 1, "read once at start");

        std::fs::create_dir_all(late.join("conversations")).unwrap();
        std::fs::write(late.join("conversations/c1.db"), b"store").unwrap();
        wait_for(&reads, 2);
        assert!(reads.load(Ordering::SeqCst) >= 2, "the folder made after launch is read");
        sig_tx.send(AgSignal::Stop).unwrap();
        t.join().unwrap();
    }

    /// A Claude Code transcript line with usage, as the CLI writes it under `projects/<slug>/<session>.jsonl`.
    fn claude_line(id: &str, ts: &str) -> String {
        serde_json::json!({
            "type": "assistant", "timestamp": ts, "requestId": format!("req-{id}"), "sessionId": "s1",
            "message": { "id": id, "model": "claude-sonnet-4-5", "usage": { "input_tokens": 1200, "output_tokens": 300, "cache_read_input_tokens": 0, "cache_creation_input_tokens": 0 } }
        })
        .to_string()
    }

    /// The bug: nothing in the native app read the CLI logs, so usage.db held only Nova's own runs. A transcript in an
    /// added Claude account's home is usage the page shows, and a line written while the app runs lands too.
    #[test]
    fn an_added_claude_account_is_read_and_tailed_into_usage_db() {
        let dir = crate::testing::TestDir::new("usage-watch").into_inner();
        let (data, home) = (dir.join("data"), dir.join("home"));
        let project = home.join(".claude/projects/-work-site");
        std::fs::create_dir_all(&project).unwrap();
        std::fs::create_dir_all(&data).unwrap();
        let log = project.join("s1.jsonl");
        std::fs::write(&log, format!("{}\n", claude_line("m1", "2026-11-20T10:00:00Z"))).unwrap();

        // The person added their Claude Code sign-in (its default home): that account's logs are the roots.
        seq_accounts::Accounts::open(data.clone(), home.clone()).unwrap().add("claude", "Work", None, true).unwrap();
        let roots = roots(&data, &home).unwrap();
        assert_eq!(roots.iter().map(|r| r.dir.clone()).collect::<Vec<_>>(), [home.join(".claude/projects")]);

        let db = data.join("usage.db");
        let (stop_tx, stop_rx) = mpsc::channel();
        let (got_tx, got_rx) = mpsc::channel();
        let (db2, roots2) = (db.clone(), roots.clone());
        let t = std::thread::spawn(move || run(&db2, &roots2, stop_rx, |n| got_tx.send(n).unwrap()));
        let first = got_rx.recv_timeout(std::time::Duration::from_secs(10)).expect("the history is read");
        assert_eq!(first, 1, "the one usage line already in the log");

        // A line the CLI writes while the app runs.
        use std::io::Write;
        let mut f = std::fs::OpenOptions::new().append(true).open(&log).unwrap();
        writeln!(f, "{}", claude_line("m2", "2026-11-20T10:05:00Z")).unwrap();
        drop(f);
        let next = got_rx.recv_timeout(std::time::Duration::from_secs(10)).expect("a new line is tailed");
        assert_eq!(next, 1);
        stop_tx.send(()).unwrap();
        t.join().unwrap();

        let u = seq_usage::Usage::open(&db, jiff::tz::TimeZone::UTC).unwrap();
        let events = u.events(0, None).unwrap();
        assert_eq!(events.len(), 2, "both turns are usage: {events:?}");
        assert!(events.iter().all(|e| e.model.contains("sonnet")), "with their model");
    }

    /// Clean-machine pass: the app starts with no account (the usage set is empty), then an account is added while it
    /// runs (the first probe adopting a signed-in CLI, or Settings > Add): its logs are read without a relaunch.
    #[test]
    fn an_account_added_while_the_app_runs_is_read() {
        let dir = crate::testing::TestDir::new("usage-watch-later").into_inner();
        let (data, home) = (dir.join("data"), dir.join("home"));
        let project = home.join(".claude/projects/-work-site");
        std::fs::create_dir_all(&project).unwrap();
        std::fs::create_dir_all(&data).unwrap();
        std::fs::write(project.join("s1.jsonl"), format!("{}\n", claude_line("m1", "2026-11-20T10:00:00Z"))).unwrap();
        let (sig_tx, sig_rx) = mpsc::channel();
        let fs_tx = sig_tx.clone();
        let _watcher = watch_accounts(
            &data,
            Arc::new(move || {
                let _ = fs_tx.send(Signal::Refresh);
            }),
            Arc::new(|| {}),
        )
        .expect("accounts watcher starts");
        let (got_tx, got_rx) = mpsc::channel::<usize>();
        let got_tx = sequence_core::sync::Mutex::new(got_tx);
        let (db, d2, h2) = (data.join("usage.db"), data.clone(), home.clone());
        let t = std::thread::spawn(move || {
            let heard = move |n: usize| got_tx.lock().unwrap().send(n).unwrap();
            supervise(&db, || roots(&d2, &h2).unwrap_or_default(), sig_rx, &RealClock, std::sync::Arc::new(heard));
        });
        assert!(got_rx.recv_timeout(std::time::Duration::from_millis(300)).is_err(), "no account, nothing read");
        seq_accounts::Accounts::open(data.clone(), home.clone()).unwrap().add("claude", "Default", None, true).unwrap();
        let n = got_rx.recv_timeout(std::time::Duration::from_secs(10)).expect("the added account's logs are read");
        assert_eq!(n, 1);
        sig_tx.send(Signal::Stop).unwrap();
        t.join().unwrap();
    }

    /// Nov 24, "Claude usage shows one chat": `~/.claude` was read as `default` (the build before the usage set), then
    /// adopted as an account of its own. Its files' cursors said the history was read, so the account held only the chat
    /// begun after adoption. The history moves to the account, its daily rollup with it, and the new chat lands too.
    #[test]
    fn an_adopted_default_home_keeps_the_history_read_before() {
        let dir = crate::testing::TestDir::new("usage-watch-claim").into_inner();
        let (data, home) = (dir.join("data"), dir.join("home"));
        let project = home.join(".claude/projects/-work-site");
        std::fs::create_dir_all(&project).unwrap();
        std::fs::create_dir_all(&data).unwrap();
        let line = |id: &str, session: &str| {
            serde_json::json!({
                "type": "assistant", "timestamp": "2026-11-20T10:00:00Z", "requestId": format!("req-{id}"), "sessionId": session,
                "message": { "id": id, "model": "claude-opus-5-5", "usage": { "input_tokens": 1000, "output_tokens": 100 } }
            })
            .to_string()
        };
        for s in ["s1", "s2"] {
            std::fs::write(project.join(format!("{s}.jsonl")), format!("{}\n", line(&format!("m-{s}"), s))).unwrap();
        }
        let db = data.join("usage.db");
        let defaults = vec![LogRoot::claude("default", &home.join(".claude")), LogRoot::codex("default", &home.join(".codex"))];
        seq_usage::Usage::open(&db, jiff::tz::TimeZone::UTC).unwrap().scan(&defaults[0]).unwrap();

        let acc = seq_accounts::Accounts::open(data.clone(), home.clone()).unwrap().add("claude", "Default", None, true).unwrap();
        let roots = roots(&data, &home).unwrap();
        std::fs::write(project.join("s3.jsonl"), format!("{}\n", line("m-s3", "s3"))).unwrap();
        assert_eq!(claim_default_homes(&db, &roots, &defaults), 2, "the two chats read before");
        assert_eq!(claim_default_homes(&db, &roots, &defaults), 0, "once");
        let u = seq_usage::Usage::open(&db, jiff::tz::TimeZone::UTC).unwrap();
        for r in &roots {
            u.scan(r).unwrap();
        }
        let sessions: std::collections::BTreeSet<String> = u.events(0, Some(&acc.id)).unwrap().into_iter().map(|e| e.session_id).collect();
        assert_eq!(sessions.into_iter().collect::<Vec<_>>(), ["s1", "s2", "s3"], "every chat is the account's");
        assert!(u.events(0, Some("default")).unwrap().is_empty(), "none left under the old id");
        let tokens = u.summary(36500, jiff::Timestamp::now().as_millisecond(), Some(&acc.id)).unwrap().total_tokens.value;
        assert_eq!(tokens, 3 * 1100, "the account's totals count all three");
    }

    /// Re-adding a default-home account after removing an earlier one (and comparing paths with different separators or
    /// casing on Windows) reclaims the orphaned history onto the new default-home account without touching a separate
    /// private account.
    #[test]
    fn re_added_default_home_reclaims_removed_account_history_across_path_spellings() {
        let dir = crate::testing::TestDir::new("usage-watch-reclaim").into_inner();
        let (data, home) = (dir.join("data"), dir.join("home"));
        let project = home.join(".claude/projects/-work-site");
        std::fs::create_dir_all(&project).unwrap();
        std::fs::create_dir_all(&data).unwrap();
        let line = |id: &str, session: &str| {
            serde_json::json!({
                "type": "assistant", "timestamp": "2026-11-20T10:00:00Z", "requestId": format!("req-{id}"), "sessionId": session,
                "message": { "id": id, "model": "claude-opus-5-5", "usage": { "input_tokens": 1000, "output_tokens": 100 } }
            })
            .to_string()
        };
        std::fs::write(project.join("s1.jsonl"), format!("{}\n", line("m1", "s1"))).unwrap();
        let db = data.join("usage.db");
        let accounts = seq_accounts::Accounts::open(data.clone(), home.clone()).unwrap();
        let old = accounts.add("claude", "Default", None, true).unwrap();
        let work = accounts.add("claude", "Work", None, false).unwrap();
        let u = seq_usage::Usage::open(&db, jiff::tz::TimeZone::UTC).unwrap();
        u.scan(&LogRoot::claude(&old.id, &old.home)).unwrap();
        let work_proj = work.home.join("projects/-private");
        std::fs::create_dir_all(&work_proj).unwrap();
        std::fs::write(work_proj.join("w1.jsonl"), format!("{}\n", line("mw", "w1"))).unwrap();
        u.scan(&LogRoot::claude(&work.id, &work.home)).unwrap();
        drop(u);

        // User removes the old default-home account and re-adds it under a fresh id.
        accounts.remove(&old.id).unwrap();
        let fresh = accounts.add("claude", "Main", None, true).unwrap();
        assert_ne!(fresh.id, old.id, "a new id: the same name would give the old one back and orphan nothing");
        let active_roots = roots(&data, &home).unwrap();
        // Flip slash direction (and case on Windows) on the default root to test folder normalization.
        let mut alt = home.join(".claude").to_string_lossy().replace('\\', "/");
        if cfg!(windows) {
            alt = alt.to_ascii_lowercase();
        }
        let defaults = vec![LogRoot::claude("default", Path::new(&alt))];
        assert_eq!(claim_default_homes(&db, &active_roots, &defaults), 1, "orphaned s1 reclaimed");
        let u = seq_usage::Usage::open(&db, jiff::tz::TimeZone::UTC).unwrap();
        assert_eq!(u.events(0, Some(&fresh.id)).unwrap().len(), 1);
        assert_eq!(u.events(0, Some(&work.id)).unwrap().len(), 1, "private account untouched");
        assert!(u.events(0, Some(&old.id)).unwrap().is_empty());
    }

    /// A stop asked before the first slice ends the thread without tailing: the app closing mid-scan is not held up.
    #[test]
    fn a_stop_before_the_scan_ends_the_thread() {
        let dir = crate::testing::TestDir::new("usage-watch-stop").into_inner();
        let project = dir.join("home/.claude/projects/-w");
        std::fs::create_dir_all(&project).unwrap();
        std::fs::write(project.join("s.jsonl"), format!("{}\n", claude_line("m1", "2026-11-20T10:00:00Z"))).unwrap();
        let roots = vec![LogRoot::claude("default", &dir.join("home/.claude"))];
        let (tx, rx) = mpsc::channel();
        tx.send(()).unwrap();
        let mut heard = vec![];
        run(&dir.join("usage.db"), &roots, rx, |n| heard.push(n));
        assert_eq!(heard, vec![1], "the first slice lands, then the stop is seen and the thread returns");
    }

    /// The old polling expectation (`calls >= 3` on a 10ms timer with no change) tested timer polling; `supervise_antigravity`
    /// is now event-driven with zero idle polling, so an account added after start is picked up immediately upon
    /// `AgSignal::AccountsChanged` without polling at idle.
    #[test]
    fn antigravity_watcher_picks_up_an_account_added_after_start() {
        use std::sync::atomic::{AtomicUsize, Ordering};
        let dir = crate::testing::TestDir::new("usage-watch-ag-later").into_inner();
        let db = dir.join("usage.db");
        let calls = std::sync::Arc::new(AtomicUsize::new(0));
        let seen_calls = calls.clone();
        let (sig_tx, sig_rx) = mpsc::channel();
        let store_tx = sig_tx.clone();
        let (dir2, db2) = (dir.clone(), db.clone());
        let t = std::thread::spawn(move || {
            supervise_antigravity(
                &dir2,
                &dir2,
                &[],
                move || {
                    let n = seen_calls.fetch_add(1, Ordering::SeqCst);
                    if n == 0 { vec![] } else { vec!["ag-1".into()] }
                },
                |account| antigravity_once(&db2, account, &[]),
                watch_antigravity_dirs,
                store_tx,
                sig_rx,
                &RealClock,
                |_| {},
            );
        });
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
        while calls.load(Ordering::SeqCst) < 1 && std::time::Instant::now() < deadline {
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        assert_eq!(calls.load(Ordering::SeqCst), 1, "initial startup check only");

        // Adding an account triggers an account-change signal and picks up the new account immediately.
        sig_tx.send(AgSignal::AccountsChanged).unwrap();
        while calls.load(Ordering::SeqCst) < 2 && std::time::Instant::now() < deadline {
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        assert_eq!(calls.load(Ordering::SeqCst), 2, "re-queries accounts on change after empty launch");

        // With no Antigravity folders on disk, stays parked with zero additional wakeups.
        std::thread::sleep(std::time::Duration::from_millis(120));
        assert_eq!(calls.load(Ordering::SeqCst), 2, "no timer polling after account added");

        sig_tx.send(AgSignal::Stop).unwrap();
        t.join().unwrap();
    }

    #[test]
    fn idle_usage_watch_performs_zero_repeated_accounts_opens_and_refreshes_on_change() {
        use std::sync::atomic::{AtomicUsize, Ordering};
        let dir = crate::testing::TestDir::new("usage-watch-idle").into_inner();
        let (data, home) = (dir.join("data"), dir.join("home"));
        let project = home.join(".claude/projects/-work-site");
        std::fs::create_dir_all(&project).unwrap();
        std::fs::create_dir_all(&data).unwrap();
        std::fs::write(project.join("s1.jsonl"), format!("{}\n", claude_line("m1", "2026-11-20T10:00:00Z"))).unwrap();

        let (sig_tx, sig_rx) = mpsc::channel();
        let (ag_tx, ag_rx) = mpsc::channel();
        let fs_tx = sig_tx.clone();
        let fs_ag_tx = ag_tx.clone();
        let _watcher = watch_accounts(
            &data,
            Arc::new(move || {
                let _ = fs_tx.send(Signal::Refresh);
                let _ = fs_ag_tx.send(AgSignal::AccountsChanged);
            }),
            Arc::new(|| {}),
        )
        .expect("accounts watcher starts");

        let opens = std::sync::Arc::new(AtomicUsize::new(0));
        let opens_w = opens.clone();
        let (got_tx, got_rx) = mpsc::channel::<usize>();
        let got_tx = sequence_core::sync::Mutex::new(got_tx);
        let (db, d2, h2) = (data.join("usage.db"), data.clone(), home.clone());
        let t = std::thread::spawn(move || {
            let heard = move |n: usize| got_tx.lock().unwrap().send(n).unwrap();
            supervise(
                &db,
                || {
                    opens_w.fetch_add(1, Ordering::SeqCst);
                    roots(&d2, &h2).unwrap_or_default()
                },
                sig_rx,
                &RealClock,
                std::sync::Arc::new(heard),
            );
        });

        let ag_opens = std::sync::Arc::new(AtomicUsize::new(0));
        let ag_opens_w = ag_opens.clone();
        let ag_store_tx = ag_tx.clone();
        let (ag_db, ag_d, ag_h) = (data.join("usage.db"), data.clone(), home.clone());
        let ag_t = std::thread::spawn(move || {
            let acc_d = ag_d.clone();
            supervise_antigravity(
                &ag_d,
                &ag_h.clone(),
                &[],
                move || {
                    ag_opens_w.fetch_add(1, Ordering::SeqCst);
                    usage_set(&acc_d, &ag_h).unwrap_or_default().into_iter().filter(|a| a.provider == "antigravity").map(|a| a.id).collect()
                },
                |account| antigravity_once(&ag_db, account, &[]),
                watch_antigravity_dirs,
                ag_store_tx,
                ag_rx,
                &RealClock,
                |_| {},
            );
        });

        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
        while (opens.load(Ordering::SeqCst) < 1 || ag_opens.load(Ordering::SeqCst) < 1) && std::time::Instant::now() < deadline {
            std::thread::sleep(std::time::Duration::from_millis(5));
        }

        // Unrelated writes in <data> (e.g. usage.db-wal) and idle time must not reopen accounts.db.
        std::fs::write(data.join("usage.db-wal"), b"unrelated").unwrap();
        std::thread::sleep(std::time::Duration::from_millis(150));
        let watch_at_idle = opens.load(Ordering::SeqCst);
        let ag_at_idle = ag_opens.load(Ordering::SeqCst);
        assert_eq!(watch_at_idle, 1, "usage-watch must not repeatedly reopen accounts.db at idle (opened {watch_at_idle} times)");
        assert_eq!(ag_at_idle, 1, "usage-antigravity must not repeatedly reopen accounts.db at idle (opened {ag_at_idle} times)");

        // Adding an account via accounts.db must refresh promptly via the file watcher and ingest its logs.
        seq_accounts::Accounts::open(data.clone(), home.clone()).unwrap().add("claude", "Default", None, true).unwrap();
        let n = got_rx.recv_timeout(std::time::Duration::from_secs(10)).expect("the added account's logs are read");
        assert_eq!(n, 1);

        // Explicit accounts://changed refresh signal also refreshes promptly.
        let before_signal = opens.load(Ordering::SeqCst);
        sig_tx.send(Signal::Refresh).unwrap();
        let sig_deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
        while opens.load(Ordering::SeqCst) <= before_signal && std::time::Instant::now() < sig_deadline {
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        assert!(opens.load(Ordering::SeqCst) > before_signal, "explicit accounts://changed signal refreshes roots");

        sig_tx.send(Signal::Stop).unwrap();
        ag_tx.send(AgSignal::Stop).unwrap();
        t.join().unwrap();
        ag_t.join().unwrap();
    }

    /// An accounts.db that cannot be opened (a folder where the database file was) is not an empty set: `roots`
    /// says `None` and the caller's last set stands — the tail keeps what it watched — until a read works again.
    #[test]
    fn an_accounts_open_error_keeps_the_last_roots() {
        let dir = crate::testing::TestDir::new("usage-watch-open-error").into_inner();
        let (data, home) = (dir.join("data"), dir.join("home"));
        std::fs::create_dir_all(&data).unwrap();
        seq_accounts::Accounts::open(data.clone(), home.clone()).unwrap().add("claude", "Default", None, true).unwrap();

        let mut last = Vec::new();
        let read = or_last(roots(&data, &home), &mut last);
        assert!(!read.is_empty(), "the account's roots were read");

        // The injected open error: accounts.db is a folder now, not a database.
        for f in ["accounts.db", "accounts.db-wal", "accounts.db-shm"] {
            let p = data.join(f);
            if p.is_file() {
                std::fs::remove_file(&p).unwrap();
            }
        }
        std::fs::create_dir(data.join("accounts.db")).unwrap();
        assert!(roots(&data, &home).is_none(), "the read fails, not folds to empty");
        assert_eq!(keys(&or_last(roots(&data, &home), &mut last)), keys(&read), "the last set stands");

        // And a store that reads again replaces it (the rebuilt db knows only the new account).
        std::fs::remove_dir(data.join("accounts.db")).unwrap();
        seq_accounts::Accounts::open(data.clone(), home.clone()).unwrap().add("claude", "Work", None, false).unwrap();
        let again = or_last(roots(&data, &home), &mut last);
        assert_ne!(keys(&again), keys(&read), "the retry reads the new set");
    }
}
