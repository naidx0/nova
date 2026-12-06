//! nova-data: what the screens read. The running app links seq-shell in-process and opens the same store and data
//! folder as the Tauri app, so the person's threads, pilots, memory and settings show up; scene renders read the
//! sample data, and `SEQUENCE_EMPTY=1` (first-run screenshots) reads nothing.
//!
//! The pattern every screen area copies: one typed source with a sample, an empty and a real implementation, picked
//! by [`source`] in one function.
//!
//! ```ignore
//! pub fn source(cx: &App) -> Box<dyn HomeSource> {
//!     match nova_data::source(cx) {
//!         nova_data::Source::Sample => Box::new(Fixtures),
//!         nova_data::Source::Empty => Box::new(Empty),
//!         nova_data::Source::Real(api) => Box::new(Real(api)),
//!     }
//! }
//! ```
//!
//! Live updates: subscribe to the [`Bus`] (`cx.subscribe(&nova_data::bus(cx)?, |this, _, ev: &AppEvent, cx| ..)`)
//! and act on the topics the area owns (`pilots://status`, `thread://unread`, `goal://changed`, ...).

mod boot;
pub mod errors;
pub mod peers;
pub mod usage_watch;

use std::sync::Arc;

use gpui::{App, AppContext, Entity, EventEmitter, Global, Task};

pub use boot::{app_peers, boot, boot_with, start_computer, start_services, BootError, Booted, PeerStart, Paths};
pub use seq_shell::peers::commands::Peers;
pub use seq_shell::{self, Api};
pub use sequence_core;
pub use {async_channel, jiff, seq_accounts, seq_clis, seq_mcp, seq_usage, serde_json};

/// The login shell's PATH becomes the app's at launch (T3 Code's `fixPath` / `refreshPathFromLoginShell`, MIT): a
/// Finder-launched app starts on the launcher's sparse PATH, and the runs and `gh` read the process PATH, so without
/// this they miss CLIs Settings finds through [`seq_clis::detect`]. `true` when PATH changed. Call it once, before any
/// thread starts; a shell that fails or hangs past [`seq_clis::LOGIN_SHELL_TIMEOUT`] leaves PATH as it was.
pub fn launch_env() -> bool {
    seq_clis::refresh_path_from_login_shell()
}

/// Where a screen's data comes from.
pub enum Source {
    /// Scene renders and tests: the reference screens' sample data.
    Sample,
    /// Nothing connected yet (`SEQUENCE_EMPTY=1`): every list empty, every page its empty state.
    Empty,
    /// The running app: the person's store through seq-shell.
    Real(Arc<Api>),
}

/// The running app's data, installed once at startup by [`install`].
pub struct Data {
    pub api: Arc<Api>,
    pub paths: Paths,
    pub bus: Entity<Bus>,
    peer_start: PeerStart,
    _pump: Task<()>,
    _instance: seq_shell::instance::Instance,
    /// A test boot's throwaway root, dropped (and its dir removed) with the app.
    _test_dir: Option<testing::TestDir>,
}

impl Global for Data {}

/// Every event the app's back end sends, in order, as entities hear it.
pub struct Bus;

#[derive(Clone, Debug, PartialEq)]
pub struct AppEvent {
    pub topic: String,
    pub payload: serde_json::Value,
}

impl EventEmitter<AppEvent> for Bus {}

/// `SEQUENCE_EMPTY=1`: show the app with nothing connected.
pub fn empty() -> bool {
    std::env::var("SEQUENCE_EMPTY").is_ok_and(|v| v == "1")
}

/// The source the screens read now: real once [`install`] ran, else empty or sample.
pub fn source(cx: &App) -> Source {
    match cx.try_global::<Data>() {
        Some(d) => Source::Real(d.api.clone()),
        None if empty() => Source::Empty,
        None => Source::Sample,
    }
}

/// The Api, when the app runs on real data.
pub fn api(cx: &App) -> Option<Arc<Api>> {
    cx.try_global::<Data>().map(|d| d.api.clone())
}

/// Asks every Claude, Codex and Antigravity account for its plan limits (`Api::limits_probe`), in the background; `usage://limits`
/// says when they are in. A test's data never asks a real CLI.
pub fn limits_probe(cx: &App) {
    if let Some(d) = cx.try_global::<Data>().filter(|d| d._test_dir.is_none()) {
        d.api.limits_probe();
    }
}

/// [`limits_probe`], waited for (the Usage page's refresh): one probe on the background
/// executor, done when its numbers are in. With one already running, the next starts when it ends, so the numbers are
/// read after the press. A test's data never asks a real CLI: done at once.
pub fn limits_probe_now(cx: &App) -> gpui::Task<()> {
    let Some(api) = cx.try_global::<Data>().filter(|d| d._test_dir.is_none()).map(|d| d.api.clone()) else { return gpui::Task::ready(()) };
    let ex = cx.background_executor().clone();
    cx.background_executor().spawn(async move {
        while api.limits_probe_wait().is_none() {
            ex.timer(std::time::Duration::from_millis(200)).await;
        }
    })
}

/// The person pressed "Use my Antigravity sign-in": Nova may read the CLI's keychain entry from now on, and asks now.
pub fn antigravity_use_keychain(cx: &App) {
    if let Some(d) = cx.try_global::<Data>().filter(|d| d._test_dir.is_none()) {
        d.api.antigravity_use_keychain();
    }
}

/// seqd's data folder (the import ledgers live under it), when the app runs on real data.
pub fn data_dir(cx: &App) -> Option<std::path::PathBuf> {
    cx.try_global::<Data>().map(|d| d.paths.data.clone())
}

thread_local! {
    static CURRENT: std::cell::RefCell<Option<Arc<Api>>> = const { std::cell::RefCell::new(None) };
}

/// The Api installed on this (the foreground) thread, for code that has no `App` at hand (a list a function builds).
pub fn current() -> Option<Arc<Api>> {
    CURRENT.with(|c| c.borrow().clone())
}

/// This computer's peer node (device pairing, peer chats), for a page that uses it: Settings > Devices or a peer chat.
/// It starts here on first need once the person has accepted the peer-chats notice; without that this does nothing
/// (no key read, no thread, no socket) and returns `None`, as it does off real data.
pub fn peers(cx: &App) -> Option<Peers> {
    let d = cx.try_global::<Data>()?;
    boot::wake_peers(&d.api, &d.paths.data, &d.peer_start, boot::Need::Page, false).ok().flatten()
}

/// The person accepted the peer-chats notice (617's Accept): the consent is recorded and the node runs.
pub fn accept_peers(cx: &App) -> Result<Peers, String> {
    let d = cx.try_global::<Data>().ok_or("Sequence is not open on your data.")?;
    boot::wake_peers(&d.api, &d.paths.data, &d.peer_start, boot::Need::Accept, false)?.ok_or_else(|| "Peer chats did not start.".into())
}

/// The event bus, when the app runs on real data.
pub fn bus(cx: &App) -> Option<Entity<Bus>> {
    cx.try_global::<Data>().map(|d| d.bus.clone())
}

/// Puts a booted back end in the app: its events go onto the foreground as [`AppEvent`]s on the [`Bus`], with no
/// polling (the pump waits on the channel).
pub fn install(booted: Booted, cx: &mut App) {
    let Booted { api, paths, events, instance, peer_start, test_dir } = booted;
    // A test boot's back end runs on seq-shell's tokio workers, which wake this app's tasks: GPUI's test scheduler is
    // told so here, for every test that installs one (a loaded run read the wake as non-determinism).
    #[cfg(any(test, feature = "test-support"))]
    if test_dir.is_some() {
        if let Some(d) = cx.background_executor().dispatcher().as_test() {
            d.allow_parking();
        }
    }
    let bus = cx.new(|_| Bus);
    let weak = bus.downgrade();
    let pump = cx.spawn(async move |cx| {
        while let Ok((topic, payload)) = events.recv().await {
            if topic == "accounts://changed" {
                usage_watch::notify_accounts_changed();
            }
            if weak.update(cx, |_, cx| cx.emit(AppEvent { topic, payload })).is_err() {
                break;
            }
        }
    });
    CURRENT.with(|c| *c.borrow_mut() = Some(api.clone()));
    // A started peer network closes with the app (and the router's port mapping with it), as in the Tauri app.
    let live = api.live.get().cloned();
    cx.on_app_quit(move |_| {
        if let Some(p) = live.as_ref().and_then(|l| l.peers.get()) {
            p.shutdown();
        }
        async {}
    })
    .detach();
    cx.set_global(Data { api, paths, bus, peer_start, _pump: pump, _instance: instance, _test_dir: test_dir });
}

/// What a person reads when an error has only a raw cause: one short plain line.
pub const PLAIN_ERROR: &str = "Something went wrong reading your data.";

/// A failure as a person reads it (the polish rule): the toast line is always a plain sentence. Only a message
/// written for a person (a sentence with no SQL, no OS or SQLite wording and no raw path) comes back as it is, with no
/// detail; anything else becomes [`PLAIN_ERROR`] with the raw text kept for the hover detail only.
pub fn plain_error(message: &str) -> (String, Option<String>) {
    let m = message;
    if debug_word(m) {
        return (PLAIN_REFUSAL.to_string(), Some(message.to_string()));
    }
    match is_sentence(m) {
        true => (message.to_string(), None),
        false => (PLAIN_ERROR.to_string(), Some(message.to_string())),
    }
}

/// Whether `m` reads as a sentence for a person. SQLite and OS messages carry their wording ("unable to open database
/// file", "os error 2"), a statement keeps SQL's capitals ("Select a ticket from the list" does not), and a path is raw
/// when it is the whole message (it opens the message) or sits in the head before ": " (the OS and SQLite shape). A
/// path inside a sentence the person can act on ("There is no folder ~/code on this computer.") stays. Lower case alone
/// is no sign: refusals written for a person also start that way ("local is what this computer is called here; ...").
fn is_sentence(m: &str) -> bool {
    let sql = (m.contains("SELECT ") && m.contains(" FROM ")) || m.contains("INSERT INTO") || m.contains("DELETE FROM") || (m.contains("UPDATE ") && m.contains(" SET "));
    let l = m.to_ascii_lowercase();
    let worded = ["no such column", "no such table", "sqlite", "constraint failed", "database", "disk image is malformed", "syntax error", "os error", "no such file or directory", "permission denied"].iter().any(|k| l.contains(k));
    let has_path = |s: &str| {
        s.split_whitespace().any(|w| {
            let b = w.as_bytes();
            w.starts_with('/') || w.starts_with("~/") || w.contains('\\') || (b.len() > 2 && b[0].is_ascii_alphabetic() && b[1] == b':' && b[2] == b'/') || w.matches('/').count() > 1
        })
    };
    let t = m.trim();
    // A bare path may hold spaces ("Application Support"), so a message that opens with one is that path.
    let path = t.split_whitespace().next().is_some_and(has_path) || t.split_once(": ").is_some_and(|(head, _)| has_path(head));
    !t.is_empty() && !sql && !worded && !path
}

/// What a person reads when an action was refused with only an internal word for why (932).
pub const PLAIN_REFUSAL: &str = "That could not be done.";

/// A Debug-printed enum (`BadRequest`, `Io("...")`, `Closed { .. }`): one capitalised identifier, alone or followed
/// by its fields. A sentence for a person has spaces between words before any bracket.
fn debug_word(m: &str) -> bool {
    let m = m.trim();
    let head = m.split(['(', ' ']).next().unwrap_or_default();
    let rest = &m[head.len()..];
    head.starts_with(|c: char| c.is_ascii_uppercase())
        && head.chars().all(|c| c.is_ascii_alphanumeric())
        && (rest.is_empty() || rest.starts_with('(') || rest.starts_with(" {"))
}

/// What a file was when it was read: its size and change time, `None` while it does not exist.
pub type Stamp = Vec<Option<(u64, std::time::SystemTime)>>;

/// The stamp of `usage.db` in `data` and of its journal: it changes whenever usage is ingested.
pub fn usage_stamp(data: &std::path::Path) -> Stamp {
    let db = data.join("usage.db");
    let mut wal = db.clone().into_os_string();
    wal.push("-wal");
    [db, wal.into()].iter().map(|p| std::fs::metadata(p).ok().and_then(|m| Some((m.len(), m.modified().ok()?)))).collect()
}

/// A slow read (a page's view of `usage.db`) kept by its source and the version it was read at, so a page that opens
/// again on the same version reads nothing, and [`Kept::warm`] can read it ahead in the background.
pub struct Kept<V, T> {
    slot: sequence_core::sync::Mutex<Option<(std::path::PathBuf, V, T, std::time::Instant)>>,
    busy: std::sync::atomic::AtomicBool,
}

impl<V: PartialEq + Send + 'static, T: Clone + Send + 'static> Default for Kept<V, T> {
    fn default() -> Self {
        Self::new()
    }
}

impl<V: PartialEq + Send + 'static, T: Clone + Send + 'static> Kept<V, T> {
    pub const fn new() -> Self {
        Self { slot: sequence_core::sync::Mutex::new(None), busy: std::sync::atomic::AtomicBool::new(false) }
    }

    /// The value kept for `src`, whether it was read at `ver` (else at an older version), and how long ago its read began.
    pub fn kept(&self, src: &std::path::Path, ver: &V) -> Option<(T, bool, std::time::Duration)> {
        self.slot.lock().unwrap().as_ref().filter(|(p, ..)| p == src).map(|(_, v, t, at)| (t.clone(), v == ver, at.elapsed()))
    }

    /// Keeps `t`, read from `ver` from `started` on, unless a read started later is kept already.
    pub fn keep(&self, src: &std::path::Path, ver: V, t: T, started: std::time::Instant) {
        let mut slot = self.slot.lock().unwrap();
        if !slot.as_ref().is_some_and(|(p, .., at)| p == src && *at > started) {
            *slot = Some((src.to_path_buf(), ver, t, started));
        }
    }

    /// The value at `ver`: the kept one, else read now and kept.
    pub fn get(&self, src: &std::path::Path, ver: V, read: impl FnOnce() -> T) -> T {
        match self.kept(src, &ver) {
            Some((t, true, _)) => t,
            _ => {
                let started = std::time::Instant::now();
                let t = read();
                self.keep(src, ver, t.clone(), started);
                t
            }
        }
    }

    /// Reads `ver` in the background unless it is kept already (or a read is under way).
    pub fn warm(&'static self, src: &std::path::Path, ver: V, read: impl FnOnce() -> T + Send + 'static) {
        if self.kept(src, &ver).is_some_and(|(_, at, _)| at) || self.busy.swap(true, std::sync::atomic::Ordering::SeqCst) {
            return;
        }
        let src = src.to_path_buf();
        seq_shell::rt::spawn_blocking(move || {
            let started = std::time::Instant::now();
            let t = read();
            self.keep(&src, ver, t, started);
            self.busy.store(false, std::sync::atomic::Ordering::SeqCst);
        });
    }
}

/// A store time (epoch ms) in the person's time zone: (year, month, day, hour, minute).
pub fn local_time(ms: i64) -> Option<(i16, i8, i8, u32, u32)> {
    let z = jiff::Timestamp::from_millisecond(ms).ok()?.to_zoned(jiff::tz::TimeZone::system());
    Some((z.year(), z.month(), z.day(), z.hour() as u32, z.minute() as u32))
}

/// The name of [`default_folder`]: plain words for the person's work, never the product's name.
pub const DEFAULT_FOLDER_NAME: &str = "Agent Work";

/// Where [`default_folder`] is, without making it: what first run's folder question shows. A debug profile reads
/// Documents in the home its environment names (`USERPROFILE`, `HOME`), as the agent CLIs it runs do: on Windows
/// Documents is a known folder no variable moves, so a throwaway run would otherwise work in the person's real one.
pub fn default_folder_path() -> Option<std::path::PathBuf> {
    if std::env::var_os("SEQUENCE_DEBUG_PROFILE").is_some_and(|v| !v.is_empty()) {
        return Some(sequence_core::fakeguard::user_home().ok()?.join("Documents").join(DEFAULT_FOLDER_NAME));
    }
    Some(dirs::document_dir()?.join(DEFAULT_FOLDER_NAME))
}

/// The folder a chat works in when the person has not picked one: [`DEFAULT_FOLDER_NAME`] in their Documents, made on the
/// first ask (the Tauri app's `default_folder`).
pub fn default_folder() -> Option<String> {
    let dir = default_folder_path()?;
    std::fs::create_dir_all(&dir).ok()?;
    Some(dir.to_string_lossy().into_owned())
}

/// Now, as the store writes times (epoch ms).
pub fn now_ms() -> i64 {
    jiff::Timestamp::now().as_millisecond()
}

/// Whether this run reads real data: the app proper, not a scene render (`--scene`, `--scenes`, `--shot`) and not an
/// empty-state run.
pub fn wants_real(scene: bool) -> bool {
    !scene && !empty()
}

/// For tests in every lane: a back end on throwaway folders, never the person's.
pub mod testing {
    use std::path::{Path, PathBuf};
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::sync::Arc;

    use seq_shell::peers::commands::start_with;
    use seq_shell::peers::machine::NetFactory;
    use seq_shell::peers::net::{MemNetwork, Net};
    use seq_shell::peers::testing::MemVault;

    use super::{Booted, PeerStart, Paths};

    /// Every temp dir this process's tests own, so the exit sweep can remove what a guard could not
    /// (a file still open on Windows, a Booted leaked past its test).
    static LIVE: sequence_core::sync::Mutex<Vec<PathBuf>> = sequence_core::sync::Mutex::new(Vec::new());

    extern "C" fn sweep() {
        for d in LIVE.lock().unwrap().drain(..) {
            let _ = std::fs::remove_dir_all(d);
        }
    }

    /// Registers `path` for the process-exit sweep, once per process.
    fn track(path: PathBuf) {
        static ONCE: std::sync::Once = std::sync::Once::new();
        ONCE.call_once(|| unsafe {
            libc::atexit(sweep);
        });
        LIVE.lock().unwrap().push(path);
    }

    /// A directory a test owns under the temp root: created new, empty and private, deleted when the guard
    /// drops, pass or fail, and swept at process exit when the drop could not finish. Ticket 328: these piled
    /// up in %TEMP% forever.
    pub struct TestDir(PathBuf);

    impl TestDir {
        /// `%TEMP%/<name>-<clock>-<n>` guarded, made by [`create_private`] like [`isolate`]'s (1134): a fresh
        /// name every call, so a path someone made first is never reused or emptied, and two guards never
        /// share one dir.
        pub fn new(name: impl AsRef<str>) -> TestDir {
            static N: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
            let nanos = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |t| t.as_nanos());
            let mut last = None;
            // A test's `module_path!()` ("integration::providers_page") names its dir: Windows refuses ':' in a name.
            let safe: String = name.as_ref().chars().map(|c| if cfg!(windows) && c == ':' { '-' } else { c }).collect();
            for _ in 0..16 {
                let n = N.fetch_add(1, Ordering::Relaxed);
                let d = std::env::temp_dir().join(format!("{safe}-{nanos}-{n}"));
                match create_private(&d) {
                    Ok(()) => {
                        track(d.clone());
                        return TestDir(d);
                    }
                    Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => last = Some(e),
                    Err(e) => panic!("the test dir {} could not be made new and private: {e}", d.display()),
                }
            }
            panic!("no fresh test dir for {}: {last:?}", name.as_ref());
        }

        pub fn path(&self) -> &Path {
            &self.0
        }

        /// The path without the guard: the dir stays until process exit (the sweep still owns it).
        pub fn into_inner(self) -> PathBuf {
            let p = self.0.clone();
            std::mem::forget(self);
            p
        }
    }

    impl std::ops::Deref for TestDir {
        type Target = PathBuf;
        fn deref(&self) -> &PathBuf {
            &self.0
        }
    }

    impl AsRef<Path> for TestDir {
        fn as_ref(&self) -> &Path {
            &self.0
        }
    }

    impl Drop for TestDir {
        fn drop(&mut self) {
            LIVE.lock().unwrap().retain(|p| p != &self.0);
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    /// The named environment variables as they were when the guard was made, put back when it drops, pass or panic. A
    /// test that points `HOME` (or any other variable) somewhere of its own holds one, so the next test in the same
    /// process (`cargo test --test-threads=1`; nextest gives each test a process) never inherits a swept folder.
    pub struct EnvGuard(Vec<(&'static str, Option<std::ffi::OsString>)>);

    impl EnvGuard {
        pub fn new(names: &[&'static str]) -> EnvGuard {
            EnvGuard(names.iter().map(|n| (*n, std::env::var_os(n))).collect())
        }
    }

    impl Drop for EnvGuard {
        fn drop(&mut self) {
            for (n, v) in &self.0 {
                match v {
                    Some(v) => std::env::set_var(n, v),
                    None => std::env::remove_var(n),
                }
            }
        }
    }

    /// Points `SEQUENCE_DATA` (which seq-shell reads wherever it needs the data folder) at one throwaway folder for
    /// this test process, and returns it. The folder is removed when the process exits.
    pub fn isolate() -> PathBuf {
        static DIR: std::sync::OnceLock<PathBuf> = std::sync::OnceLock::new();
        DIR.get_or_init(|| {
            // A fresh name each process (pid plus the clock), created new and private: on a shared temp root a
            // path someone else made first is refused loudly, never reused or cleaned (1115).
            let nanos = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |t| t.as_nanos());
            let d = std::env::temp_dir().join(format!("nova-data-env-{}-{nanos}", std::process::id()));
            if let Err(e) = create_private(&d) {
                panic!("the test data folder {} could not be made new and private: {e}", d.display());
            }
            track(d.clone());
            std::env::set_var("SEQUENCE_DATA", &d);
            // Every test process is a debug profile from its first boot, so no test's secret reaches the OS credential
            // store, whichever test runs first (a store opened before the variable was set kept the OS backend).
            let profile = d.join("debug-profile");
            std::fs::create_dir_all(&profile).expect("the test profile folder");
            std::env::set_var("SEQUENCE_DEBUG_PROFILE", &profile);
            let _ = FAKE_INSTALLER.set(d.join("no-installer"));
            d
        })
        .clone()
    }

    /// Creates `d` as a new directory only this user can open (0700 on unix): a path already there is an error,
    /// never reused, and no parent is made.
    pub(crate) fn create_private(d: &Path) -> std::io::Result<()> {
        #[cfg(unix)]
        let b = {
            let mut b = std::fs::DirBuilder::new();
            std::os::unix::fs::DirBuilderExt::mode(&mut b, 0o700);
            b
        };
        #[cfg(not(unix))]
        let b = std::fs::DirBuilder::new();
        b.create(d)
    }

    /// Set by [`isolate`]: in this process only, so nothing outside it can redirect an install.
    static FAKE_INSTALLER: std::sync::OnceLock<PathBuf> = std::sync::OnceLock::new();

    /// The program every Install runs on a test back end instead of the offer's own (1098): one that is never there,
    /// so the install fails closed. `None` in the app, which never calls [`isolate`].
    pub fn fake_installer() -> Option<&'static Path> {
        FAKE_INSTALLER.get().map(PathBuf::as_path)
    }

    /// A fresh back end in `%TEMP%/nova-data-<tag>-<pid>`, with no agent CLIs.
    pub fn boot_temp(tag: &str) -> Booted {
        boot_in(tag, Vec::new(), no_peers())
    }

    /// The repo's fake agent CLIs (tests/fixtures/fake-bins): `claude` and `codex` answer turns, never a real account.
    pub fn fake_clis() -> Vec<sequence_core::detect::DetectedCli> {
        let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../tests/fixtures/fake-bins");
        let ext = if cfg!(windows) { "cmd" } else { "" };
        [("claude", "Claude Code"), ("codex", "Codex")]
            .into_iter()
            .map(|(kind, name)| sequence_core::detect::DetectedCli { kind: kind.into(), name: name.into(), path: dir.join(format!("fake-{kind}")).with_extension(ext) })
            .collect()
    }

    /// [`boot_temp`] whose turns run on the fake CLIs.
    pub fn boot_fakes(tag: &str) -> Booted {
        boot_in(tag, fake_clis(), no_peers())
    }

    /// [`boot_fakes_signed_in`] with both fake CLIs added as Add provider's Save adds them: the pickers and the Agents
    /// page offer only providers the person added.
    pub fn boot_fakes_added(tag: &str) -> Booted {
        let booted = boot_fakes_signed_in(tag);
        for (kind, name) in [("claude", "Claude Code"), ("codex", "Codex")] {
            booted.api.accounts_use_default(kind, name, "default").expect("the person added the fake");
        }
        booted
    }

    /// [`boot_fakes`] with both fake CLIs signed in on their own (each fake's login marker in the home folder it runs
    /// from), so the model pickers offer them: they offer only connected providers.
    pub fn boot_fakes_signed_in(tag: &str) -> Booted {
        let booted = boot_fakes(tag);
        std::fs::create_dir_all(&booted.paths.home).expect("the test home");
        std::fs::write(booted.paths.home.join(".signed-in"), "").expect("the fakes' login marker");
        for (dir, what) in [(".claude", "Claude's"), (".codex", "Codex's")] {
            let home = booted.paths.home.join(dir);
            std::fs::create_dir_all(&home).unwrap_or_else(|e| panic!("{what} default home: {e}"));
            std::fs::write(home.join(".signed-in"), "").unwrap_or_else(|e| panic!("{what} login marker: {e}"));
        }
        booted
    }

    /// The app opened again on the folders a first boot left (a restart): the store as that run left it, with no
    /// agent CLIs. The first boot must be closed (its instance lock let go), and the caller keeps its `TestDir` until
    /// this one is done.
    pub fn boot_again(paths: Paths) -> Booted {
        isolate();
        let seqd = paths.data.join("no-seqd").join("seqd");
        let detect: Option<Box<dyn Fn() -> Vec<sequence_core::detect::DetectedCli> + Send + Sync>> = Some(Box::new(Vec::new));
        super::boot::boot_with_seqd(paths, detect, no_peers(), seqd, false).expect("boot the same folders again")
    }

    /// [`boot_temp`] whose turns run on `clis` (the fakes plus any a test adds).
    pub fn boot_with_clis(tag: &str, clis: Vec<sequence_core::detect::DetectedCli>) -> Booted {
        boot_in(tag, clis, no_peers())
    }

    /// A test that does not use peer chats never opens the OS credential store or the internet for them.
    fn no_peers() -> PeerStart {
        mem_peers(&MemNetwork::new(), Arc::default(), Arc::default())
    }

    /// A peer start on an in-memory network with an in-memory key (never the OS credential store or the internet),
    /// counting the nodes it starts.
    pub fn mem_peers(net: &MemNetwork, vault: Arc<MemVault>, starts: Arc<AtomicUsize>) -> PeerStart {
        let net = net.clone();
        Arc::new(move |dir: &std::path::Path| {
            starts.fetch_add(1, Ordering::SeqCst);
            let net = net.clone();
            let f: NetFactory = Box::new(move |id, _| Ok(Box::new(net.join(id.key())) as Box<dyn Net>));
            start_with(dir, &*vault, f, "Ana", None)
        })
    }

    /// The launch's GitHub start as [`super::boot::boot`] runs it beside the window, with the session `signed_in` says
    /// (a test's answer, never the OS credential store).
    pub fn wake_if_github(booted: &Booted, signed_in: impl FnOnce() -> bool + Send + 'static) -> std::thread::JoinHandle<bool> {
        super::boot::wake_if_github(booted, signed_in)
    }

    /// [`boot_temp`] whose peer node starts with `peers` (see [`mem_peers`]).
    pub fn boot_temp_with(tag: &str, peers: PeerStart) -> Booted {
        boot_in(tag, Vec::new(), peers)
    }

    /// A second computer of the person's, Studio, with a store of its own: in the circle of a back end
    /// ([`boot_with_studio`]), its device id named there, so that back end names Studio as the owner of Studio's threads.
    /// It runs no node: the two never connect.
    pub struct Studio {
        pub store: sequence_core::store::Store,
        key: String,
        device: String,
        _dir: TestDir,
    }

    impl Studio {
        /// `to` takes every thread and message written in Studio's store so far, Studio named their owner, as the device
        /// sync does.
        pub fn sync_to(&self, to: &sequence_core::store::Store) -> Result<(), String> {
            to.mem_apply(&self.store.mem_ops_since(&self.device, 0)?)?;
            to.key_thread_owners(|d| (d == self.device).then(|| self.key.clone()))?;
            Ok(())
        }
    }

    /// [`boot_temp`] whose node, once started ([`super::accept_peers`]), is in a circle with [`Studio`].
    pub fn boot_with_studio(tag: &str) -> Result<(Booted, Studio), String> {
        use seq_peer::circle::Circle;
        let vault = Arc::new(MemVault::default());
        let here = seq_peer::id::machine_identity(&*vault)?;
        let studio = seq_peer::id::machine_identity(&MemVault::default())?;
        let dir = TestDir::new(format!("{tag}-studio"));
        let store = sequence_core::store::Store::open(dir.path().join("studio.db")).map_err(|e| e.to_string())?;
        let device = store.mem_device()?;
        let now = super::now_ms();
        let mut c = Circle::found(&here, "Laptop", now);
        c.add(&here, studio.key(), "Studio", now).map_err(|e| format!("{e:?}"))?;
        c.bind(&studio, &device, now).map_err(|e| format!("{e:?}"))?;
        let booted = boot_temp_with(tag, mem_peers(&MemNetwork::new(), vault, Arc::default()));
        let mut db = seq_shell::peers::store::PeerDb::open(&booted.paths.data.join("peers").join("peers.db"))?;
        db.write(|t| t.put("circle", &c.entries()))?;
        Ok((booted, Studio { store, key: studio.key().to_hex(), device, _dir: dir }))
    }

    /// Two of the person's computers in one process, Laptop and Studio: each booted as the app boots, on folders of its
    /// own, both in one circle on one in-memory network (keys in memory, never the OS credential store), so the node, the
    /// device sync and the channel start as boot starts them. [`Pair::close`] stops both nodes.
    pub struct Pair {
        pub laptop: Booted,
        pub studio: Booted,
        pub net: MemNetwork,
        /// Laptop's key, then Studio's.
        pub keys: [seq_peer::id::KeyId; 2],
    }

    impl Pair {
        /// The other computer's copy of thread `t` of `from`'s, once the device sync brought it and named its owner.
        pub fn copy_of(&self, from: &Booted, t: i64, wait: std::time::Duration) -> Option<i64> {
            let to = if std::ptr::eq(from, &self.laptop) { &self.studio } else { &self.laptop };
            let uid = from.api.store.lock().ok()?.sync_uid("thread", &t.to_string()).ok()?;
            let end = std::time::Instant::now() + wait;
            loop {
                let copy = {
                    let s = to.api.store.lock().ok()?;
                    s.thread_with_uid(&uid).ok().flatten().filter(|c| s.thread_owner(*c).ok().flatten().is_some_and(|o| o.key.is_some()))
                };
                if copy.is_some() || std::time::Instant::now() >= end {
                    return copy;
                }
                std::thread::sleep(std::time::Duration::from_millis(10));
            }
        }

        /// `b`'s node stops, as when that computer goes off: its links drop, and nothing dials them again.
        pub fn stop(b: &Booted) {
            if let Some(p) = b.api.live.get().and_then(|l| l.peers.get()) {
                p.shutdown();
            }
        }

        /// Both nodes stop.
        pub fn close(self) {
            Pair::stop(&self.laptop);
            Pair::stop(&self.studio);
        }
    }

    pub fn two_computers(tag: &str) -> Result<Pair, String> {
        use seq_peer::circle::Circle;
        isolate();
        let net = MemNetwork::new();
        let now = super::now_ms();
        let mut boots = vec![];
        let mut ids = vec![];
        for name in ["laptop", "studio"] {
            let root = TestDir::new(format!("nova-data-{tag}-{name}-{}", std::process::id()));
            let vault = Arc::new(MemVault::default());
            // The peer store a person who accepted the notice leaves: this computer's key, the notice accepted.
            let n = net.clone();
            let f: NetFactory = Box::new(move |id, _| Ok(Box::new(n.join(id.key())) as Box<dyn Net>));
            let mut m = seq_shell::peers::machine::Machine::open(&Paths::under(&root).data.join("peers"), &*vault, "Ana", f, now)?;
            m.acknowledge(now)?;
            drop(m);
            ids.push(seq_peer::id::machine_identity(&*vault)?);
            boots.push((root, vault));
        }
        let mut c = Circle::found(&ids[0], "Laptop", now);
        c.add(&ids[0], ids[1].key(), "Studio", now).map_err(|e| format!("{e:?}"))?;
        let mut booted = vec![];
        for ((root, vault), name) in boots.into_iter().zip(["Laptop", "Studio"]) {
            let paths = Paths::under(&root);
            // Each named as the circle names it, never after the machine the test runs on.
            seq_shell::peers::store::PeerDb::open(&paths.data.join("peers").join("peers.db"))?.write(|t| {
                t.put("circle", &c.entries())?;
                t.put("device_name", &Some(name.to_string()))
            })?;
            let detect: Option<Box<dyn Fn() -> Vec<sequence_core::detect::DetectedCli> + Send + Sync>> = Some(Box::new(Vec::new));
            let seqd = root.join("no-seqd").join("seqd");
            let mut b = super::boot::boot_with_seqd(paths, detect, mem_peers(&net, vault, Arc::default()), seqd, false).map_err(|e| format!("{e:?}"))?;
            b.test_dir = Some(root);
            booted.push(b);
        }
        let studio = booted.pop().ok_or("two boots")?;
        let laptop = booted.pop().ok_or("two boots")?;
        Ok(Pair { laptop, studio, net, keys: [ids[0].key(), ids[1].key()] })
    }

    /// [`boot_temp_with`] whose turns run on the fake CLIs (see [`boot_fakes`]): a peer prompt's run can run.
    pub fn boot_fakes_with(tag: &str, peers: PeerStart) -> Booted {
        boot_in(tag, fake_clis(), peers)
    }

    /// [`boot_fakes_with`] whose run engine looks for `seqd` at `seqd`, a path the test owns. The other test
    /// boots get a seqd path under their throwaway folder that is never there (ticket 256).
    pub fn boot_fakes_seqd(tag: &str, seqd: PathBuf) -> Booted {
        boot_in_seqd(tag, fake_clis(), no_peers(), Some(seqd))
    }

    fn boot_in(tag: &str, clis: Vec<sequence_core::detect::DetectedCli>, peers: PeerStart) -> Booted {
        boot_in_seqd(tag, clis, peers, None)
    }

    /// [`boot_temp`] on a store `seed` wrote first, as an older build left it: the boot opens it as the app opens a
    /// store after an upgrade (#1051: `flip_interim_grants` runs on rows the boot did not write).
    pub fn boot_seeded(tag: &str, seed: impl FnOnce(&sequence_core::Store)) -> Booted {
        isolate();
        let root = TestDir::new(format!("nova-data-{tag}-{}", std::process::id()));
        let paths = Paths::under(&root);
        std::fs::create_dir_all(&paths.store).expect("the throwaway store folder");
        seed(&sequence_core::Store::open(paths.store.join("sequence.db")).expect("seed a throwaway store"));
        let seqd = root.join("no-seqd").join("seqd");
        let detect: Option<Box<dyn Fn() -> Vec<sequence_core::detect::DetectedCli> + Send + Sync>> = Some(Box::new(Vec::new));
        let mut booted = super::boot::boot_with_seqd(paths, detect, no_peers(), seqd, false).expect("boot a seeded throwaway store");
        booted.test_dir = Some(root);
        booted
    }

    /// A built, empty store to copy into a test boot's own folder: a fresh `Store::open` parses and migrates the whole
    /// schema (21 to 25 ms on the Mac, Nov 28 2026), a copy opens in about 3. One file per build of this test binary (its
    /// path, size and time), made once and shared by that binary's test processes; `None` builds every store fresh.
    pub fn store_template() -> Option<PathBuf> {
        static T: std::sync::OnceLock<Option<PathBuf>> = std::sync::OnceLock::new();
        T.get_or_init(|| {
            use std::hash::{Hash, Hasher};
            let exe = std::env::current_exe().ok()?;
            let meta = std::fs::metadata(&exe).ok()?;
            let mut h = std::collections::hash_map::DefaultHasher::new();
            (&exe, meta.len(), meta.modified().ok()).hash(&mut h);
            let dir = std::env::temp_dir().join(format!("nova-test-store-{:016x}", h.finish()));
            let file = dir.join("sequence.db");
            if !file.exists() {
                // Built beside it and renamed in, so a test process never copies a half-made one.
                let tmp = dir.join(format!("build-{}", std::process::id()));
                std::fs::create_dir_all(&tmp).ok()?;
                drop(sequence_core::Store::open(tmp.join("sequence.db")).ok()?);
                let done = std::fs::rename(tmp.join("sequence.db"), &file);
                let _ = std::fs::remove_dir_all(&tmp);
                done.ok().or_else(|| file.exists().then_some(()))?;
            }
            Some(file)
        })
        .clone()
    }

    fn boot_in_seqd(tag: &str, clis: Vec<sequence_core::detect::DetectedCli>, peers: PeerStart, seqd: Option<PathBuf>) -> Booted {
        isolate();
        let root = TestDir::new(format!("nova-data-{tag}-{}", std::process::id()));
        let paths = Paths::under(&root);
        // The test's own copy of the built store: what it writes stays in its folder.
        if let Some(t) = store_template() {
            let _ = std::fs::create_dir_all(&paths.store).and_then(|_| std::fs::copy(&t, paths.store.join("sequence.db")));
        }
        let detect: Option<Box<dyn Fn() -> Vec<sequence_core::detect::DetectedCli> + Send + Sync>> =
            Some(Box::new(move || clis.clone()));
        // A test boot has no seqd unless it brings one (boot_fakes_seqd): a shared target dir's
        // deps/seqd.exe must not leak into a turn (ticket 256).
        let seqd = match seqd {
            Some(seqd) => seqd,
            None => {
                let name = std::path::Path::new(&seq_shell::seqd_path())
                    .file_name()
                    .map(|n| n.to_os_string())
                    .unwrap_or_else(|| "seqd".into());
                root.join("no-seqd").join(name)
            }
        };
        let mut booted = super::boot::boot_with_seqd(paths, detect, peers, seqd, false).expect("boot a throwaway store");
        booted.test_dir = Some(root);
        booted
    }

    /// Every worker of the back end's runtime (`seq_shell::rt`) held until the gates are dropped: work sent to it
    /// meanwhile has not begun, as on a loaded machine where its answer comes after the page has settled.
    pub fn hold_runtime() -> Vec<std::sync::mpsc::Sender<()>> {
        let rt = seq_shell::rt::handle();
        let n = rt.metrics().num_workers();
        let (inside, all_in) = std::sync::mpsc::channel::<()>();
        let gates: Vec<_> = (0..n)
            .map(|_| {
                let (gate, wait) = std::sync::mpsc::channel::<()>();
                let inside = inside.clone();
                rt.spawn(async move {
                    let _ = inside.send(());
                    let _ = wait.recv();
                });
                gate
            })
            .collect();
        for _ in 0..n {
            all_in.recv_timeout(std::time::Duration::from_secs(60)).expect("every runtime worker came free");
        }
        gates
    }
}

#[cfg(test)]
mod tests;

// serde_json instantiates each `Deserialize` impl once per deserializer type. Parsing every
// input through `serde_json::Value` keeps one copy per type: the same impl the many `from_value`
// callsites already link (the app binary's 17 MiB cap).
#[allow(dead_code)] // some crates only call it under a feature or a test
pub(crate) fn json_to_string<T: serde::Serialize + ?Sized>(t: &T) -> serde_json::Result<String> {
    serde_json::to_string(&serde_json::to_value(t)?)
}

#[allow(dead_code)] // some crates only call it under a feature or a test
pub(crate) fn json_to_vec<T: serde::Serialize + ?Sized>(t: &T) -> serde_json::Result<Vec<u8>> {
    serde_json::to_vec(&serde_json::to_value(t)?)
}

#[allow(dead_code)] // some crates only call it under a feature or a test
pub(crate) fn json_to_vec_pretty<T: serde::Serialize + ?Sized>(t: &T) -> serde_json::Result<Vec<u8>> {
    serde_json::to_vec_pretty(&serde_json::to_value(t)?)
}

#[allow(dead_code)] // some crates only call it under a feature or a test
pub(crate) fn json_to_string_pretty<T: serde::Serialize + ?Sized>(t: &T) -> serde_json::Result<String> {
    serde_json::to_string_pretty(&serde_json::to_value(t)?)
}

#[allow(dead_code)] // some crates only call it under a feature or a test
pub(crate) fn json_from_slice<T: serde::de::DeserializeOwned>(
    b: &[u8],
) -> serde_json::Result<T> {
    serde_json::from_value(serde_json::from_slice(b)?)
}

#[allow(dead_code)] // some crates only call it under a feature or a test
pub(crate) fn json_from_str<T: serde::de::DeserializeOwned>(
    s: &str,
) -> serde_json::Result<T> {
    serde_json::from_value(serde_json::from_slice(s.as_bytes())?)
}
