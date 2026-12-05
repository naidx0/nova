//! Git triggers while the app is open. Each enabled automation whose trigger is git (`scheduler::Trigger::Git`) watches
//! its local repository's refs: the OS file watcher on the repository's git folder (`refs/` and `packed-refs`), half a
//! second of quiet, then the refs it cares about are read once (`git for-each-ref`) and compared with the ones it saw
//! last, kept in `git-triggers.json` beside the store. A change claims one run (`routines::fire`). At start, and on the
//! scheduler's 30 s tick, every automation is compared again, so what moved while the app was closed, or with a file
//! event that came late or never (FSEvents under load), runs once; a new or edited automation starts from the refs as
//! they are. Idle, the watcher waits on the OS and the tick reads each git automation's refs once and writes nothing.
use crate::live::Live;
use notify::{RecursiveMode, Watcher};
use sequence_core::scheduler::{git_occurrence, git_watched};
use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, OnceLock};
use std::time::Duration;
use tokio::sync::mpsc;

const QUIET: Duration = Duration::from_millis(500);

/// What an automation last saw: the refs it watches, as of its `updated_at` (an edit starts it again).
#[derive(serde::Serialize, serde::Deserialize, Clone)]
struct Seen {
    updated_at: i64,
    refs: BTreeMap<String, String>,
}

/// A running watch; `poke` makes it look at every git automation again. Dropping it stops it.
pub struct GitWatch(
    mpsc::UnboundedSender<Option<PathBuf>>,
    tokio::task::JoinHandle<()>,
    Arc<AtomicU64>,
);

impl GitWatch {
    pub fn poke(&self) {
        let _ = self.0.send(None);
    }

    /// Its looks so far that read an automation's refs: the sign that one ran, since one that changes nothing need not
    /// write.
    pub fn looks(&self) -> u64 {
        self.2.load(Ordering::SeqCst)
    }
}

impl Drop for GitWatch {
    fn drop(&mut self) {
        self.1.abort();
    }
}

static WATCH: OnceLock<GitWatch> = OnceLock::new();

/// Starts the app's watch, once per process (by the scheduler's owner).
pub fn start(live: Arc<Live>, state: PathBuf) {
    if WATCH.get().is_none() {
        let _ = WATCH.set(start_in(live, state));
    }
}

/// Looks at every git automation again (the scheduler's tick); nothing before [`start`].
pub fn poke() {
    if let Some(w) = WATCH.get() {
        w.poke();
    }
}

/// A watch on `live`'s store, remembering what it saw in `state`.
pub fn start_in(live: Arc<Live>, state: PathBuf) -> GitWatch {
    start_with(live, state, true)
}

/// `hear` false leaves out the OS file watcher, as when the OS cannot give one: only its own looks see a change.
fn start_with(live: Arc<Live>, state: PathBuf, hear: bool) -> GitWatch {
    let (tx, mut rx) = mpsc::unbounded_channel::<Option<PathBuf>>();
    let events = tx.clone();
    let watcher = notify::recommended_watcher(move |res: notify::Result<notify::Event>| {
        for path in res.map(|e| e.paths).unwrap_or_default() {
            let refs = path.components().any(|c| c.as_os_str() == "refs");
            if refs || path.file_name().is_some_and(|n| n == "packed-refs") {
                let _ = events.send(Some(path));
            }
        }
    });
    let looks = Arc::new(AtomicU64::new(0));
    let counted = looks.clone();
    let task = crate::rt::spawn(async move {
        let mut watching = Watching {
            watcher: watcher.ok().filter(|_| hear),
            dirs: HashSet::new(),
            #[cfg(test)]
            on_add: None,
        };
        let mut seen: HashMap<String, Seen> = std::fs::read(&state)
            .ok()
            .and_then(|b| crate::json_from_slice(&b).ok())
            .unwrap_or_default();
        if pass(&live, &state, &mut seen, &mut watching, None) {
            counted.fetch_add(1, Ordering::SeqCst);
        }
        while let Some(first) = rx.recv().await {
            let (mut dirty, mut all) = (HashSet::new(), false);
            let mut note = |p: Option<PathBuf>| match p {
                Some(p) => dirty.extend(dirty_dir(&watching.dirs, &p)),
                None => all = true,
            };
            note(first);
            while let Ok(Some(next)) = tokio::time::timeout(QUIET, rx.recv()).await {
                note(next);
            }
            if pass(
                &live,
                &state,
                &mut seen,
                &mut watching,
                (!all).then_some(&dirty),
            ) {
                counted.fetch_add(1, Ordering::SeqCst);
            }
        }
    });
    GitWatch(tx, task, looks)
}

/// The watched git folder a changed path is under. `starts_with` alone misses events the backend spells
/// differently than the watched dir: FSEvents resolves symlinks, so a repository under /var is reported
/// under /private/var — every event missed and no commit ran (the standing macOS red, ticket 222).
fn dirty_dir(dirs: &HashSet<PathBuf>, path: &Path) -> Option<PathBuf> {
    dirs.iter()
        .find(|d| path.starts_with(d))
        .or_else(|| {
            dirs.iter()
                .find(|d| std::fs::canonicalize(d).is_ok_and(|cd| path.starts_with(cd)))
        })
        .cloned()
}

/// Runs when a git folder's watch has just gone on: the commit-in-the-gap test's seam.
#[cfg(test)]
type OnAdd = Box<dyn FnMut(&Path) + Send>;

/// The git folders being watched.
struct Watching {
    watcher: Option<notify::RecommendedWatcher>,
    dirs: HashSet<PathBuf>,
    #[cfg(test)]
    on_add: Option<OnAdd>,
}

impl Watching {
    fn set(&mut self, want: HashSet<PathBuf>) {
        let Some(w) = self.watcher.as_mut() else {
            return;
        };
        for dir in self.dirs.difference(&want) {
            let _ = w.unwatch(&dir.join("refs"));
            let _ = w.unwatch(dir);
        }
        for dir in want.difference(&self.dirs) {
            let _ = w.watch(dir, RecursiveMode::NonRecursive);
            let _ = w.watch(&dir.join("refs"), RecursiveMode::Recursive);
            #[cfg(test)]
            if let Some(on_add) = self.on_add.as_mut() {
                on_add(dir);
            }
        }
        self.dirs = want;
    }
}

/// One look: every git automation, reading the refs of those that are new or edited and, with `dirty`, of those whose
/// git folder changed (`None`: all of them, at start and on a poke). A change claims a run; the refs seen are kept, and
/// saved only when they, the automations or their edits changed. Returns whether it read any refs.
fn pass(
    live: &Arc<Live>,
    state: &Path,
    seen: &mut HashMap<String, Seen>,
    watching: &mut Watching,
    dirty: Option<&HashSet<PathBuf>>,
) -> bool {
    let items = match live.store.lock().unwrap().scheduled_automations() {
        Ok(items) => items,
        Err(error) => {
            crate::routines::scheduler_error(live, error);
            return false;
        }
    };
    let (mut keep, mut dirs, mut pending) = (HashSet::new(), HashSet::new(), Vec::new());
    for (project, item) in items {
        let trigger = &item.data["trigger"];
        let Some(dir) = trigger["repo"]
            .as_str()
            .filter(|_| trigger["kind"] == "git")
            .and_then(|r| git_dir(Path::new(r)))
        else {
            continue;
        };
        let key = format!("{project}\n{}", item.id);
        keep.insert(key.clone());
        dirs.insert(dir.clone());
        pending.push((project, item, dir, key));
    }
    // The watch goes on before the refs are read: read-then-watch leaves a window where a commit
    // raises no event and is never seen (ticket 233).
    watching.set(dirs);
    let (mut wrote, mut read) = (false, false);
    for (project, item, dir, key) in pending {
        let trigger = &item.data["trigger"];
        let before = seen
            .get(&key)
            .filter(|s| s.updated_at == item.updated_at)
            .cloned();
        if before.is_some() && dirty.is_some_and(|d| !d.contains(&dir)) {
            continue;
        }
        let Some(now) = refs(&dir).and_then(|r| git_watched(trigger, &r)) else {
            continue;
        };
        read = true;
        // As it saw them last: nothing is owed and nothing is saved, so the tick's look at rest writes nothing.
        if before.as_ref().is_some_and(|b| b.refs == now) {
            continue;
        }
        let at = crate::routines::now_ms();
        let owed = before.and_then(|b| git_occurrence(&b.refs, &now, at));
        if owed.is_some_and(|o| !crate::routines::fire(live, &project, &item, &o, at)) {
            continue;
        }
        seen.insert(
            key,
            Seen {
                updated_at: item.updated_at,
                refs: now,
            },
        );
        wrote = true;
    }
    let count = seen.len();
    seen.retain(|k, _| keep.contains(k));
    if wrote || seen.len() != count {
        let tmp = state.with_extension("json.tmp");
        if let Ok(bytes) = crate::json_to_vec(seen) {
            if std::fs::write(&tmp, bytes).is_ok() {
                let _ = std::fs::rename(&tmp, state);
            }
        }
    }
    read
}

/// The folder a repository keeps its refs in: `.git` (a linked worktree's common one), or the repository itself when
/// it is bare.
fn git_dir(repo: &Path) -> Option<PathBuf> {
    let dot = repo.join(".git");
    if dot.is_dir() {
        return Some(dot);
    }
    if dot.is_file() {
        let text = std::fs::read_to_string(&dot).ok()?;
        let own = repo.join(text.trim().strip_prefix("gitdir:")?.trim());
        return Some(match std::fs::read_to_string(own.join("commondir")) {
            Ok(common) => own.join(common.trim()),
            Err(_) => own,
        });
    }
    (repo.join("HEAD").is_file() && repo.join("refs").is_dir()).then(|| repo.to_path_buf())
}

/// A repository's branches and tags (ref name to object id), loose and packed alike.
fn refs(dir: &Path) -> Option<BTreeMap<String, String>> {
    let mut c = std::process::Command::new("git");
    sequence_core::process::hide_console(&mut c);
    for var in [
        "GIT_DIR",
        "GIT_WORK_TREE",
        "GIT_COMMON_DIR",
        "GIT_INDEX_FILE",
    ] {
        c.env_remove(var);
    }
    let out = c
        .arg("--git-dir")
        .arg(dir)
        .args([
            "for-each-ref",
            "--format=%(objectname) %(refname)",
            "refs/heads",
            "refs/tags",
        ])
        .output()
        .ok()
        .filter(|o| o.status.success())?;
    Some(
        String::from_utf8_lossy(&out.stdout)
            .lines()
            .filter_map(|l| l.split_once(' '))
            .map(|(id, name)| (name.to_string(), id.to_string()))
            .collect(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use sequence_core::approval::{ApprovalHub, Mode};
    use sequence_core::control::ControlItem;
    use sequence_core::detect::DetectedCli;
    use sequence_core::sync::Mutex;
    use sequence_core::Store;
    use serde_json::json;

    fn git(dir: &Path, args: &[&str]) {
        let mut c = std::process::Command::new("git");
        sequence_core::process::hide_console(&mut c);
        let o = c
            .arg("-C")
            .arg(dir)
            .env(
                "GIT_CONFIG_GLOBAL",
                if cfg!(windows) { "NUL" } else { "/dev/null" },
            )
            .env("GIT_CONFIG_NOSYSTEM", "1")
            .args(args)
            .output()
            .expect("git must be installed to run these tests");
        assert!(
            o.status.success(),
            "git {args:?}: {}",
            String::from_utf8_lossy(&o.stderr)
        );
    }

    fn commit(repo: &Path, file: &str) {
        std::fs::write(repo.join(file), file).unwrap();
        git(repo, &["add", "."]);
        git(repo, &["commit", "-q", "-m", file]);
    }

    /// An app on a throwaway store whose only agent CLI is the fake Claude, with a git repository on `main`.
    fn app(dir: &Path) -> (Arc<Live>, Arc<crate::Api>, PathBuf) {
        let _ = std::fs::remove_dir_all(dir);
        let repo = dir.join("repo");
        std::fs::create_dir_all(&repo).unwrap();
        git(&repo, &["init", "-q", "-b", "main"]);
        for (k, v) in [
            ("user.name", "Test Person"),
            ("user.email", "t@example.com"),
            ("commit.gpgsign", "false"),
        ] {
            git(&repo, &["config", k, v]);
        }
        commit(&repo, "a.txt");
        let fake = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../../tests/fixtures/fake-bins/fake-claude")
            .with_extension(if cfg!(windows) { "cmd" } else { "" });
        let found = vec![DetectedCli {
            kind: "claude".into(),
            name: "claude".into(),
            path: fake,
        }];
        let (hub, _asks) = ApprovalHub::new(Mode::Auto);
        let store = Arc::new(Mutex::new(Store::memory_db().unwrap()));
        let runs = Arc::new(sequence_core::runs::RunRegistry::default());
        let live = Live::new_in(
            store.clone(),
            hub.clone(),
            runs.clone(),
            dir.join("approvals.sock"),
            dir.join("seqd-not-built.exe"),
            Arc::new(crate::NoEvents),
            dir.join("data"),
            dir.join("home"),
            Box::new(move || found.clone()),
        );
        let api = Arc::new(crate::Api {
            store,
            trace_db_path: None,
            hub,
            socket: dir.join("approvals.sock"),
            runs,
            events: Arc::new(crate::NoEvents),
            live: std::sync::OnceLock::new(),
        });
        api.live.set(live.clone()).ok();
        live.api.set(Arc::downgrade(&api)).ok();
        (live, api, repo)
    }

    fn runs(live: &Live) -> Vec<sequence_core::scheduler::AutomationRun> {
        live.store
            .lock()
            .unwrap()
            .automation_runs("/project", Some("on-main"), 20)
            .unwrap()
    }

    /// The ticket-222 red on macOS: FSEvents reports the resolved path (/private/var/...) while the watch
    /// registered /var/..., so a plain prefix match drops every event and no commit ever fires. Any
    /// platform whose canonical spelling differs reproduces it (Windows: the \\?\ verbatim form).
    #[test]
    fn an_event_spelled_differently_still_finds_its_watched_dir() {
        let dir = std::env::temp_dir().join(format!("seq-gitwatch-spell-{}", std::process::id()));
        let git = dir.join("repo").join(".git");
        std::fs::create_dir_all(&git).unwrap();
        let dirs = HashSet::from([git.clone()]);
        let under = git.join("refs").join("heads").join("main");
        assert_eq!(dirty_dir(&dirs, &under).as_deref(), Some(git.as_path()));
        let canonical = std::fs::canonicalize(&git).unwrap();
        if canonical != git {
            let under = canonical.join("refs").join("heads").join("main");
            assert_eq!(dirty_dir(&dirs, &under).as_deref(), Some(git.as_path()));
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Waits up to a minute for `done`, poking `tick` every 5 s as the scheduler's tick does: FSEvents loses a commit's
    /// event now and then under load, and the tick's look is what runs it then.
    fn wait_for(
        live: &Live,
        tick: Option<&GitWatch>,
        done: impl Fn(&[sequence_core::scheduler::AutomationRun]) -> bool,
    ) {
        for i in 1..=600 {
            if done(&runs(live)) {
                return;
            }
            if let Some(w) = tick.filter(|_| i % 50 == 0) {
                w.poke();
            }
            std::thread::sleep(Duration::from_millis(100));
        }
        panic!("timed out: {:?}", runs(live));
    }

    /// Waits up to a minute for a step's precondition; running out fails the test instead of going on without it.
    fn until(what: &str, mut ok: impl FnMut() -> bool) {
        let deadline = std::time::Instant::now() + Duration::from_secs(60);
        while !ok() {
            assert!(
                std::time::Instant::now() < deadline,
                "timed out waiting for {what}"
            );
            std::thread::sleep(Duration::from_millis(50));
        }
    }

    /// Adds the automation the tests watch: a commit on `repo`'s `main` runs it.
    fn on_main(live: &Live, repo: &Path) {
        live.store
            .lock()
            .unwrap()
            .control_put(
                "/project",
                &ControlItem {
                    id: "on-main".into(),
                    kind: "automation".into(),
                    name: "Review main".into(),
                    detail: String::new(),
                    agent: "claude".into(),
                    enabled: true,
                    data: json!({"trigger": {"kind": "git", "repo": repo, "events": [false, true, false, false], "branches": "main"},
                                 "prompt": "Review the newest commit."}),
                    created_at: 0,
                    updated_at: 0,
                },
            )
            .unwrap();
    }

    #[test]
    fn a_commit_on_the_watched_branch_runs_once_and_another_branch_does_not() {
        let dir = std::env::temp_dir().join(format!("seq-gitwatch-{}", std::process::id()));
        let (live, _api, repo) = app(&dir);
        on_main(&live, &repo);
        let state = dir.join("git-triggers.json");
        let mut watch = start_in(live.clone(), state.clone());
        // It starts from the refs as they are: the commit made before it owes nothing. Its first look ends once the watch
        // is on and the refs are read; a commit before that is part of the baseline and would never run.
        until("its first look", || watch.looks() > 0);
        assert!(runs(&live).is_empty(), "{:?}", runs(&live));
        // It hears changes: FSEvents can drop one made while its stream starts up under load. A new tag (it runs nothing)
        // makes it read the refs again, which `looks` counts; tag again until one is heard. Under build load FSEvents can
        // stay silent for the whole minute (train 71), so after five unheard tags it pokes as the scheduler's tick does:
        // that look is how the app learns of a change then.
        let first = watch.looks();
        let mut tagged: Option<std::time::Instant> = None;
        let mut tags = 0;
        until("the watch to look again after a new tag", || {
            if tagged.is_none_or(|t| t.elapsed() > Duration::from_secs(2)) {
                tags += 1;
                git(&repo, &["tag", &format!("probe-{tags}")]);
                tagged = Some(std::time::Instant::now());
                if tags > 5 {
                    watch.poke();
                }
            }
            watch.looks() > first
        });
        assert!(
            runs(&live).is_empty(),
            "a tag runs nothing: {:?}",
            runs(&live)
        );

        commit(&repo, "b.txt");
        wait_for(&live, Some(&watch), |r| {
            r.iter().any(|r| r.status == "completed")
        });
        let fired = runs(&live);
        assert_eq!(fired.len(), 1, "one commit, one run: {fired:?}");
        assert!(fired[0].occurrence_id.starts_with("git:main@"), "{fired:?}");
        let thread = fired[0].thread_id.expect("the run's thread");
        let t = live.store.lock().unwrap().thread(thread).unwrap().unwrap();
        assert!(
            t.project
                .as_deref()
                .is_some_and(|p| Path::new(p).ends_with("repo")),
            "it works in the repository: {t:?}"
        );

        // Another branch moves: nothing; poking (the scheduler's tick) does not run it again either.
        git(&repo, &["checkout", "-q", "-b", "feature"]);
        commit(&repo, "c.txt");
        // The watch has read the moved refs: a look counted after the commit.
        let looked = watch.looks();
        watch.poke();
        until("the watch to look at the other branch's commit", || {
            watch.looks() > looked
        });
        assert_eq!(runs(&live).len(), 1, "{:?}", runs(&live));

        // Closed: what moved on main while no watch ran runs once when the next one starts.
        git(&repo, &["checkout", "-q", "main"]);
        // Stopped means its task is gone: a look still running would read the commit below and run it.
        watch.1.abort();
        let _ = crate::rt::block_on(&mut watch.1);
        drop(watch);
        let saved = std::fs::read(&state).unwrap();
        commit(&repo, "d.txt");
        // wait: a stopped watch raises no event to wait on; the claim is that a real file change in this second runs nothing
        std::thread::sleep(Duration::from_secs(1));
        assert_eq!(runs(&live).len(), 1, "a stopped watch runs nothing");
        let _next = start_in(live.clone(), state.clone());
        wait_for(&live, None, |r| {
            r.len() == 2 && r.iter().all(|r| r.status == "completed")
        });
        // The same change seen again from the refs saved before it (a start that died before saving): claimed once.
        let mut old: HashMap<String, Seen> = crate::json_from_slice(&saved).unwrap();
        let mut none = Watching {
            watcher: None,
            dirs: HashSet::new(),
            on_add: None,
        };
        pass(&live, &state, &mut old, &mut none, None);
        let after = runs(&live);
        assert_eq!(after.len(), 2, "{after:?}");
        assert!(
            after[0].occurrence_id.starts_with("git:main@")
                && after[0].occurrence_id != after[1].occurrence_id
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// A file event that comes late or never (FSEvents under load, or no OS watcher at all) cannot drop a trigger: the
    /// scheduler's tick looks at every watched repository again, runs what moved once, and nothing twice.
    #[test]
    fn a_commit_no_file_event_reports_runs_once_on_the_next_tick() {
        let dir = std::env::temp_dir().join(format!("seq-gitwatch-deaf-{}", std::process::id()));
        let (live, _api, repo) = app(&dir);
        on_main(&live, &repo);
        let state = dir.join("git-triggers.json");
        let watch = start_with(live.clone(), state.clone(), false);
        until("its first look", || watch.looks() > 0);
        // Deaf, it looks only when poked: one look per poke, so each count below is that poke's look.
        let first = watch.looks();
        commit(&repo, "b.txt");
        watch.poke();
        wait_for(&live, None, |r| r.iter().any(|r| r.status == "completed"));
        until("the look to save the commit", || watch.looks() > first);
        let head = refs(&repo.join(".git")).unwrap()["refs/heads/main"].clone();
        let saved = std::fs::read_to_string(&state).unwrap();
        assert!(saved.contains(&head), "the look saved the commit: {saved}");
        let looked = watch.looks();
        watch.poke();
        until("the next tick's look", || watch.looks() > looked);
        let fired = runs(&live);
        assert_eq!(fired.len(), 1, "one commit, one run: {fired:?}");
        assert!(fired[0].occurrence_id.starts_with("git:main@"), "{fired:?}");
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Idle, a look that finds the refs as it saw them last writes nothing. The scheduler's tick looks every 30 s, and a
    /// look that rewrote the state each time touched the disk forever on a machine where no ref moved.
    #[test]
    fn a_look_that_finds_nothing_moved_leaves_the_state_alone() {
        let dir = std::env::temp_dir().join(format!("seq-gitwatch-idle-{}", std::process::id()));
        let (live, _api, repo) = app(&dir);
        on_main(&live, &repo);
        let state = dir.join("git-triggers.json");
        let watch = start_in(live.clone(), state.clone());
        until("its first look", || watch.looks() > 0);
        let saved = std::fs::read(&state).unwrap();
        // A time no write gives it, so a rewrite shows however coarse the file system's clock is.
        let pinned = std::time::UNIX_EPOCH + Duration::from_secs(1_000_000_000);
        let file = std::fs::File::options().write(true).open(&state).unwrap();
        file.set_modified(pinned).unwrap();
        drop(file);
        for tick in 1..=3 {
            let looked = watch.looks();
            watch.poke();
            until(&format!("tick {tick}'s look"), || watch.looks() > looked);
        }
        let modified = || std::fs::metadata(&state).unwrap().modified().unwrap();
        assert_eq!(modified(), pinned, "an unchanged look rewrote the state");
        assert_eq!(std::fs::read(&state).unwrap(), saved);
        // Control: an edit (a new `updated_at`) is a change, and the look that sees it saves it.
        on_main(&live, &repo);
        let looked = watch.looks();
        watch.poke();
        until("the edit's look", || watch.looks() > looked);
        assert_ne!(modified(), pinned, "the edit was saved");
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Ticket 233: the pass read the refs, then registered the OS watch — a commit landing in that
    /// window raised no event the matcher could attribute and no later look ever came, so a running
    /// app never saw it. `on_add` puts a commit inside the window deterministically (while `set`
    /// registers the git folder, no sleeping or racing the real watcher). A new automation claims
    /// no run, so the assert is the baseline refs the pass keeps: they must include the commit.
    #[test]
    fn a_commit_landing_while_the_watch_registers_is_seen() {
        let dir = std::env::temp_dir().join(format!("seq-gitwatch-gap-{}", std::process::id()));
        let (live, _api, repo) = app(&dir);
        on_main(&live, &repo);
        let gitdir = repo.join(".git");
        let landing = repo.clone();
        let mut watching = Watching {
            watcher: Some(notify::recommended_watcher(|_| {}).unwrap()),
            dirs: HashSet::new(),
            on_add: Some(Box::new(move |_| commit(&landing, "b.txt"))),
        };
        let mut seen = HashMap::new();
        let state = dir.join("git-triggers.json");
        pass(&live, &state, &mut seen, &mut watching, None);
        let head = refs(&gitdir).unwrap()["refs/heads/main"].clone();
        assert_eq!(
            seen["/project\non-main"].refs["refs/heads/main"], head,
            "the refs it kept predate the commit that landed in the gap"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }
}
