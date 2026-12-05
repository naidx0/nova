//! Usage from the CLIs' own logs, read the whole time the app runs (the Usage page said "No limit data"
//! and showed nothing for the past 30 days, "just copy T3 Code, it works"). T3 Code reads each provider's own
//! transcripts (`apps/server/src/usage`, MIT); so does `seqd watch`, which the Tauri app started and the native app
//! never did once it replaced it (be3d8a6b6). This runs the same scan and tail in the app: every account's config
//! folder plus the default CLI homes (`~/.claude`, `~/.codex`, or `$CLAUDE_CONFIG_DIR` / `$CODEX_HOME`) no account
//! covers, into `<data>/usage.db`, and says `usage://ingested` when rows land so the open page reads them. Antigravity's
//! turns live in SQLite stores, read every minute (`seq_usage::antigravity`, T3 Code's reader).

use std::path::{Path, PathBuf};
use std::sync::mpsc;

use seq_usage::LogRoot;

/// The accounts whose usage is read: the usage set (`limits_probe::usage_accounts`: accounts Nova holds
/// whose provider is on). A CLI home no account covers is never scanned.
fn usage_set(data: &Path, home: &Path) -> Vec<seq_accounts::Account> {
    let list = seq_accounts::Accounts::open(data.to_path_buf(), home.to_path_buf()).and_then(|a| a.list()).unwrap_or_default();
    seq_shell::limits_probe::usage_accounts(data, list)
}

/// The folders whose logs are usage: the usage set's.
pub fn roots(data: &Path, home: &Path) -> Vec<LogRoot> {
    seq_shell::limits_probe::log_roots(&usage_set(data, home))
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

/// How often Antigravity's stores are looked at again (a store that did not change is not opened).
const ANTIGRAVITY_EVERY: std::time::Duration = std::time::Duration::from_secs(60);

/// Reads Antigravity's conversation stores under `dirs` into `db` once, as `account`'s; the rows added.
pub fn antigravity_once(db: &Path, account: &str, dirs: &[PathBuf]) -> usize {
    seq_usage::Usage::open(db, jiff::tz::TimeZone::system())
        .and_then(|u| u.ingest_antigravity_stores(account, dirs, 0))
        .unwrap_or(0)
}

/// Polls `accounts_now()` and reads Antigravity stores for every active Antigravity account, sleeping `active_every`
/// once at least one account exists or `empty_every` while none are connected yet so accounts added after launch start
/// ingesting without a restart.
pub fn supervise_antigravity(
    db: &Path,
    dirs: &[PathBuf],
    accounts_now: impl Fn() -> Vec<String>,
    stop: mpsc::Receiver<()>,
    empty_every: std::time::Duration,
    active_every: std::time::Duration,
    mut ingested: impl FnMut(usize),
) {
    loop {
        let accounts = accounts_now();
        let n: usize = accounts.iter().map(|account| antigravity_once(db, account, dirs)).sum();
        if n > 0 {
            ingested(n);
        }
        let wait = if accounts.is_empty() { empty_every } else { active_every };
        if !matches!(stop.recv_timeout(wait), Err(mpsc::RecvTimeoutError::Timeout)) {
            return;
        }
    }
}

/// The two stop senders `start` keeps.
type Stops = (mpsc::Sender<()>, mpsc::Sender<()>);

/// Starts [`run`] on its own thread for the app's data folder; usage lands with `usage://ingested` on `events`.
/// Kept for the life of the process: the stop senders live in a static, so the threads end with the app.
pub fn start(data: PathBuf, home: PathBuf, events: std::sync::Arc<dyn seq_shell::Events>) {
    static STOP: std::sync::OnceLock<sequence_core::sync::Mutex<Option<Stops>>> = std::sync::OnceLock::new();
    let (tx, rx) = mpsc::channel();
    let (ag_tx, ag_rx) = mpsc::channel();
    let slot = STOP.get_or_init(Default::default);
    if let Some((old, old_ag)) = slot.lock().unwrap().replace((tx, ag_tx)) {
        let _ = old.send(());
        let _ = old_ag.send(());
    }
    // Antigravity keeps its turns in SQLite stores and per-account Gemini profiles, not logs to tail: check `usage_set`
    // periodically so an account added after launch begins ingesting immediately too.
    {
        let (ag_data, ag_home, ag_db, ag_events) = (data.clone(), home.clone(), data.join("usage.db"), events.clone());
        let _ = std::thread::Builder::new().name("usage-antigravity".into()).spawn(move || {
            let dirs = seq_usage::antigravity::roots(&ag_home, std::env::var("ANTIGRAVITY_DATA_DIR").ok().as_deref());
            supervise_antigravity(
                &ag_db,
                &dirs,
                move || usage_set(&ag_data, &ag_home).into_iter().filter(|a| a.provider == "antigravity").map(|a| a.id).collect(),
                ag_rx,
                ROOTS_EVERY,
                ANTIGRAVITY_EVERY,
                |n| ag_events.emit("usage://ingested", serde_json::json!({ "count": n })),
            );
        });
    }
    let _ = std::thread::Builder::new().name("usage-watch".into()).spawn(move || {
        let db = data.join("usage.db");
        let claim_events = events.clone();
        let ingested = move |n: usize| events.emit("usage://ingested", serde_json::json!({ "count": n }));
        let claimed = std::cell::RefCell::new(Vec::new());
        let roots_now = || {
            let r = roots(&data, &home);
            if *claimed.borrow() != keys(&r) {
                let moved = claim_default_homes(&db, &r, &seq_usage::habits::default_roots(&home));
                if moved > 0 {
                    claim_events.emit("usage://ingested", serde_json::json!({ "count": moved }));
                }
                *claimed.borrow_mut() = keys(&r);
            }
            r
        };
        supervise(&db, roots_now, rx, ROOTS_EVERY, std::sync::Arc::new(ingested));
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

/// How often the usage set is looked at again for an account added or removed while the app runs.
const ROOTS_EVERY: std::time::Duration = std::time::Duration::from_secs(10);

/// What a set of roots reads, to tell when it changed.
fn keys(roots: &[LogRoot]) -> Vec<(String, String, PathBuf)> {
    roots.iter().map(|r| (r.provider.clone(), r.account_id.clone(), r.dir.clone())).collect()
}

/// [`run`] on `roots_now()`'s roots, started again whenever they change (clean-machine pass, Nov 23: the roots were read
/// once at launch, before the first probe adopted the CLIs already signed in, so a fresh machine read no usage at all;
/// an account added in Settings was not read until the next launch either). Looks every `every` until `stop` says so
/// or is dropped.
pub fn supervise(
    db: &Path,
    roots_now: impl Fn() -> Vec<LogRoot>,
    stop: mpsc::Receiver<()>,
    every: std::time::Duration,
    ingested: std::sync::Arc<dyn Fn(usize) + Send + Sync>,
) {
    type Watching = (Vec<(String, String, PathBuf)>, mpsc::Sender<()>, std::thread::JoinHandle<()>);
    let mut current: Option<Watching> = None;
    loop {
        let roots = roots_now();
        if current.as_ref().is_none_or(|(k, _, _)| *k != keys(&roots)) {
            if let Some((_, tx, t)) = current.take() {
                let _ = tx.send(());
                let _ = t.join();
            }
            let (tx, rx) = mpsc::channel();
            let (db, k, heard) = (db.to_path_buf(), keys(&roots), ingested.clone());
            let t = std::thread::spawn(move || run(&db, &roots, rx, |n| heard(n)));
            current = Some((k, tx, t));
        }
        if !matches!(stop.recv_timeout(every), Err(mpsc::RecvTimeoutError::Timeout)) {
            if let Some((_, tx, t)) = current.take() {
                let _ = tx.send(());
                let _ = t.join();
            }
            return;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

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
        let roots = roots(&data, &home);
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
        let (stop_tx, stop_rx) = mpsc::channel();
        let (got_tx, got_rx) = mpsc::channel::<usize>();
        let got_tx = sequence_core::sync::Mutex::new(got_tx);
        let (db, d2, h2) = (data.join("usage.db"), data.clone(), home.clone());
        let t = std::thread::spawn(move || {
            let heard = move |n: usize| got_tx.lock().unwrap().send(n).unwrap();
            supervise(&db, || roots(&d2, &h2), stop_rx, std::time::Duration::from_millis(50), std::sync::Arc::new(heard));
        });
        assert!(got_rx.recv_timeout(std::time::Duration::from_millis(300)).is_err(), "no account, nothing read");
        seq_accounts::Accounts::open(data.clone(), home.clone()).unwrap().add("claude", "Default", None, true).unwrap();
        let n = got_rx.recv_timeout(std::time::Duration::from_secs(10)).expect("the added account's logs are read");
        assert_eq!(n, 1);
        stop_tx.send(()).unwrap();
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
        let roots = roots(&data, &home);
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
        let active_roots = roots(&data, &home);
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

    #[test]
    fn antigravity_watcher_picks_up_an_account_added_after_start() {
        let dir = crate::testing::TestDir::new("usage-watch-ag-later").into_inner();
        let db = dir.join("usage.db");
        let calls = std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let seen_calls = calls.clone();
        let (stop_tx, stop_rx) = mpsc::channel();
        let db2 = db.clone();
        let t = std::thread::spawn(move || {
            supervise_antigravity(
                &db2,
                &[],
                move || {
                    let n = seen_calls.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
                    if n == 0 { vec![] } else { vec!["ag-1".into()] }
                },
                stop_rx,
                std::time::Duration::from_millis(10),
                std::time::Duration::from_millis(10),
                |_| {},
            );
        });
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
        while calls.load(std::sync::atomic::Ordering::SeqCst) < 3 && std::time::Instant::now() < deadline {
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        assert!(calls.load(std::sync::atomic::Ordering::SeqCst) >= 3, "re-queries accounts after empty launch");
        stop_tx.send(()).unwrap();
        t.join().unwrap();
    }
}
