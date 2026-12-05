//! The back end the Tauri app builds in its setup (app/src-tauri/src/lib.rs `run`), on the same folders, minus the
//! windows.

use std::path::{Path, PathBuf};
use std::sync::{Arc, OnceLock};
use sequence_core::sync::Mutex;

use seq_shell::instance::Instance;
use seq_shell::peers::commands::{peer_acknowledge, peer_acknowledge_by_account, spawn_pump, Peers, PeersApp};
use seq_shell::{Api, Event};
use sequence_core::approval::ApprovalHub;
use sequence_core::detect::DetectedCli;
use sequence_core::Store;

/// The Tauri app's identifier: its app-data folder's name.
pub const IDENTIFIER: &str = "app.sequence.next";

/// The folders the app keeps its data in.
#[derive(Clone, Debug, PartialEq)]
pub struct Paths {
    /// The chat store's folder (`sequence.db`, `approvals.sock`, `automation-scheduler.lock`).
    pub store: PathBuf,
    /// seqd's data folder (accounts, usage, agent settings, `ui-settings.json`).
    pub data: PathBuf,
    pub home: PathBuf,
    /// The Tauri app's identifier when `store` is the store it opens (the person's own): its single-instance guard is
    /// taken too (seq_shell::instance).
    pub tauri_id: Option<String>,
}

impl Paths {
    /// The person's folders as the Tauri app opens them: the store in the OS app-data folder, seqd's data in
    /// `SEQUENCE_DATA` or `~/.sequence`. `SEQUENCE_DEBUG_PROFILE` moves both into a throwaway profile, as the Tauri
    /// app's debug hook lays it out (`<profile>/app`, `<profile>/data`). A fake-CLI run on the person's own store is
    /// refused (sequence_core::fakeguard).
    pub fn app() -> Result<Paths, String> {
        let profile = std::env::var_os("SEQUENCE_DEBUG_PROFILE").filter(|v| !v.is_empty()).map(PathBuf::from);
        if let Some(p) = &profile {
            if std::env::var_os("SEQUENCE_DATA").is_none() {
                // Before any thread starts: seq-shell reads SEQUENCE_DATA wherever it needs the data folder.
                std::env::set_var("SEQUENCE_DATA", p.join("data"));
            }
        }
        let store = match &profile {
            Some(p) => p.join("app"),
            None => dirs::data_dir().ok_or("Could not find the app data folder.")?.join(IDENTIFIER),
        };
        sequence_core::fakeguard::check_app(profile.is_some(), std::env::var_os("SEQUENCE_DATA").is_some(), &store)?;
        let tauri_id = profile.is_none().then(|| IDENTIFIER.to_string());
        Ok(Paths { store, data: sequence_core::fakeguard::data_dir(None)?, home: sequence_core::fakeguard::user_home()?, tauri_id })
    }

    /// Everything under one folder (tests). When `root` is so long that neither approvals socket would fit the unix
    /// socket-path limit (a temp root on macOS), the data folder is a short private one of its own instead
    /// ([`short_test_data`]), so the socket still binds inside the boot's data folder (1170).
    pub fn under(root: &Path) -> Paths {
        let store = root.join("app");
        let mut data = root.join("data");
        if store.join("approvals.sock").as_os_str().len() >= 104 && short_socket_path(&store, &data).as_os_str().len() >= 104 {
            data = short_test_data(root);
        }
        Paths { store, data, home: root.join("home"), tauri_id: None }
    }
}

/// A short data folder for the test root `root`: `<temp>/d-<clock>-<n>`, made new and private by
/// [`crate::testing::TestDir`] and removed at process exit, the same one for every `Paths::under` of `root` in this
/// process (a test reopens its store with a second call).
fn short_test_data(root: &Path) -> PathBuf {
    static DIRS: Mutex<Vec<(PathBuf, PathBuf)>> = Mutex::new(Vec::new());
    let mut dirs = DIRS.lock().unwrap();
    if let Some((_, d)) = dirs.iter().find(|(r, _)| r == root) {
        return d.clone();
    }
    let d = crate::testing::TestDir::new("d").into_inner();
    dirs.push((root.to_path_buf(), d.clone()));
    d
}

/// Why [`boot`] did not start.
#[derive(Debug, PartialEq)]
pub enum BootError {
    /// Another app has the store open: the Tauri app, or another copy of this one.
    AlreadyOpen,
    Failed(String),
}

impl std::fmt::Display for BootError {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        match self {
            BootError::AlreadyOpen => write!(f, "{} is already open.", sequence_core::brand::PRODUCT),
            BootError::Failed(e) => write!(f, "Could not open your Sequence data: {e}"),
        }
    }
}

/// A started back end: the Api and the events it sends. It holds the store for this app until it is dropped.
pub struct Booted {
    pub api: Arc<Api>,
    pub paths: Paths,
    pub events: async_channel::Receiver<Event>,
    pub instance: Instance,
    /// How this computer's peer node starts when it is first needed ([`crate::peers`]).
    pub peer_start: PeerStart,
    /// A test boot's throwaway root ([`crate::testing::TestDir`]), removed when the Booted or the
    /// installed app's `Data` drops; `None` for the person's own folders.
    #[doc(hidden)]
    pub test_dir: Option<crate::testing::TestDir>,
}

/// Opens this computer's peer state in a folder (`<data>/peers`): its key, its store and its network. The app's opens
/// the OS credential store and iroh; a test's an in-memory key and network.
pub type PeerStart = Arc<dyn Fn(&Path) -> PeersApp + Send + Sync>;

/// The app's peer start: the person's key (seq-vault) and iroh with their settings.
pub fn app_peers() -> PeerStart {
    Arc::new(|dir: &Path| seq_shell::peers::commands::start_in(dir, &peer_name(dir), Some(seq_shell::live::user_home())))
}

/// The name this person's friends see, for peer state in `<data>/peers`: the one they gave themselves (the first run's
/// "What's your name?", Profile), kept as `me.name` in the data folder's `ui-settings.json`; else the login name.
fn peer_name(peers_dir: &Path) -> String {
    let given = (peers_dir.parent())
        .and_then(|d| std::fs::read_to_string(d.join("ui-settings.json")).ok())
        .and_then(|t| serde_json::from_str::<serde_json::Value>(&t).ok())
        .and_then(|v| v["me.name"].as_str().map(|n| n.trim().to_string()));
    given.filter(|n| !n.is_empty()).unwrap_or_else(Api::user_name)
}

/// Why the peer node is asked for.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Need {
    /// The app opens: started only for a person who accepted the notice and has a computer paired or an account session.
    Boot,
    /// A page uses it (Devices, a peer chat): started once the person accepted the notice.
    Page,
    /// The person accepts the notice now: started, and the consent recorded.
    Accept,
    /// A GitHub sign-in at launch is the yes: started, and the consent recorded, with the notice that says so the first
    /// time ([`seq_shell::peers::machine::Machine::acknowledge_by_account`]).
    GitHub,
}

/// Records the yes `need` carries on the started node `p`.
fn record_yes(p: &Peers, need: Need) -> Result<(), String> {
    match need {
        Need::Accept => peer_acknowledge(p).map(drop),
        Need::GitHub => peer_acknowledge_by_account(p).map(drop),
        Need::Boot | Need::Page => Ok(()),
    }
}

/// This computer's peer node, started once on the first `need` that calls for it (see [`Need`]), with the device sync
/// beside it; `None` when nothing started. Until then nothing of peer chats runs: no key read, no thread, no socket. The consent is recorded before
/// the pump starts, so the pump hears the network that accepting starts. `account` says this machine holds a session (read once, at boot).
pub(crate) fn wake_peers(api: &Api, data: &Path, start: &PeerStart, need: Need, account: bool) -> Result<Option<Peers>, String> {
    let Some(live) = api.live.get() else { return Ok(None) };
    if let Some(p) = live.peers.get() {
        record_yes(p, need)?;
        return Ok(Some(p.clone()));
    }
    let dir = data.join("peers");
    let go = match need {
        Need::Accept | Need::GitHub => true,
        _ => {
            let on = seq_shell::peers::store::on_record(&dir.join("peers.db")).unwrap_or_default();
            starts(&on, need, account)
        }
    };
    if !go {
        return Ok(None);
    }
    let p: Peers = Arc::new(start(&dir));
    record_yes(&p, need)?;
    if live.peers.set(p.clone()).is_ok() {
        spawn_pump(live.clone(), p.clone());
        // The person's memory goes between their own computers while the node runs (MEMORY-SYNC S7), on events only.
        seq_shell::peers::sync::spawn(live.store.clone(), live.events.clone(), p.clone());
        // The person's computers see each other's threads, projects and folders (peers/env.rs), on events only, and
        // watch each other's runs live through the run engine.
        if let Some(env) = seq_shell::peers::env::spawn(live.store.clone(), p.clone(), Box::new(|s: &Store| sequence_core::envapi::Roots::here(s))) {
            env.attach(seq_shell::peers::env::Side::of(live));
        }
        // The person's computers signed in to one GitHub account find each other and link (github_link.rs).
        seq_shell::peers::github_link::spawn(p.clone());
        // The company corpus: served to the circle, kept current from its sources (peers/corpus.rs).
        seq_shell::peers::corpus::spawn(data.to_path_buf(), p);
        // The window may have looked before the node was up (a GitHub session starts it on its own thread): a
        // computer the account linked that the person was not told of is said now.
        live.events.emit("devices://changed", serde_json::json!({}));
    }
    Ok(live.peers.get().cloned())
}

/// Whether the record warrants starting the node for this `need`: `account` is whether the machine holds a session.
pub(crate) fn starts(on: &seq_shell::peers::store::OnRecord, need: Need, account: bool) -> bool {
    match need {
        Need::Accept | Need::GitHub => true,
        Need::Page => on.consent,
        Need::Boot => on.consent && (on.devices || account),
    }
}

/// Opens the store and starts what a turn needs: the approval hub with the saved rules, the harness socket, the run
/// engine, and the chat change events. `detect` names the agent CLIs a turn may start (`None`: this computer's).
/// Nothing is touched while another app has the store open: its runs are not settled and its socket is not taken.
/// Peer chats start here only for a person who accepted their notice and has a computer paired. Computer use starts on
/// this computer's screen ([`start_computer`]).
pub fn boot(paths: Paths, detect: Option<Box<dyn Fn() -> Vec<DetectedCli> + Send + Sync>>) -> Result<Booted, BootError> {
    let booted = boot_with(paths, detect, app_peers(), seq_shell::account::signed_in())?;
    start_computer(&booted, seq_shell::computer::start);
    wake_if_github(&booted, seq_shell::github_app::here::signed_in);
    Ok(booted)
}

/// A computer signed in to GitHub starts its node at boot, so the person's other computers on that GitHub account link
/// to it (github_link) with no page opened. The sign-in is the yes to the notice wherever it was made, so one made on
/// a build whose Profile sign-in did not link is recorded as the yes now, with a notice that says so kept until the
/// person reads it; every launch says it while it is unread (`devices://account_start`), and the window reads it when
/// it opens, so a launch with no window, or a window that opens after the event, does not lose it. The credential store
/// is read off the launch thread; the handle says whether the node runs.
pub(crate) fn wake_if_github(booted: &Booted, signed_in: impl FnOnce() -> bool + Send + 'static) -> std::thread::JoinHandle<bool> {
    let (api, data, start) = (booted.api.clone(), booted.paths.data.clone(), booted.peer_start.clone());
    std::thread::spawn(move || {
        if !signed_in() {
            return false;
        }
        let woke = matches!(wake_peers(&api, &data, &start, Need::GitHub, true), Ok(Some(_)));
        if let (true, Some(live)) = (woke, api.live.get()) {
            if api.devices_account_start() {
                live.events.emit("devices://account_start", serde_json::json!({}));
            }
        }
        woke
    })
}

/// [`boot`] with the peer start and account session given (tests: an in-memory key and network, `account` false).
pub fn boot_with(
    paths: Paths,
    detect: Option<Box<dyn Fn() -> Vec<DetectedCli> + Send + Sync>>,
    peer_start: PeerStart,
    account: bool,
) -> Result<Booted, BootError> {
    boot_with_seqd(paths, detect, peer_start, seq_shell::seqd_path().into(), account)
}

/// Where the harness socket for `store` lives: `<store>/approvals.sock`, unless that passes the unix socket-path
/// limit (104 bytes with the NUL on macOS). Then `<data>/s/<hash of the store>.sock`, in a private folder of the
/// app's own data folder (`~/.sequence`), so its length does not depend on the store and two stores never share one
/// (1145). Never the temp folder: Codex's workspace-write sandbox (Ask, Auto) writes there, so an agent could delete
/// the socket or bind its own and answer approvals (1162).
pub(crate) fn approvals_socket(store: &Path, data: &Path) -> PathBuf {
    let beside = store.join("approvals.sock");
    if beside.as_os_str().len() < 104 {
        return beside;
    }
    // No private folder of ours, or still too long: keep the long path, which fails to bind and is logged, rather
    // than serve agents from a place another party controls.
    short_socket(&short_socket_path(store, data)).unwrap_or(beside)
}

/// The short socket path for `store` under the data folder `data`, before its folder is made.
pub(crate) fn short_socket_path(store: &Path, data: &Path) -> PathBuf {
    use std::hash::{Hash, Hasher};
    let mut h = std::collections::hash_map::DefaultHasher::new();
    store.as_os_str().hash(&mut h);
    data.join("s").join(format!("{:016x}.sock", h.finish()))
}

#[cfg(unix)]
fn short_socket(path: &Path) -> Option<PathBuf> {
    use std::os::unix::fs::{DirBuilderExt, MetadataExt};
    if path.as_os_str().len() >= 104 {
        return None;
    }
    // SAFETY: geteuid has no preconditions and cannot fail.
    let uid = unsafe { libc::geteuid() };
    let dir = path.parent()?;
    let _ = std::fs::DirBuilder::new().mode(0o700).create(dir);
    let m = std::fs::symlink_metadata(dir).ok()?;
    if !m.is_dir() || m.uid() != uid || m.mode() & 0o077 != 0 {
        return None;
    }
    Some(path.to_path_buf())
}

#[cfg(not(unix))]
fn short_socket(_: &Path) -> Option<PathBuf> {
    None
}

/// [`boot_with`] with the run engine's `seqd` at `seqd` (tests point it into a folder they own, so a shared
/// target dir's deps/seqd.exe cannot leak into the test).
pub(crate) fn boot_with_seqd(
    paths: Paths,
    detect: Option<Box<dyn Fn() -> Vec<DetectedCli> + Send + Sync>>,
    peer_start: PeerStart,
    seqd: PathBuf,
    account: bool,
) -> Result<Booted, BootError> {
    let instance = seq_shell::instance::claim(&paths.store, paths.tauri_id.as_deref())
        .map_err(|x| BootError::Failed(x.to_string()))?
        .ok_or(BootError::AlreadyOpen)?;
    let e = |x: &dyn std::fmt::Display| BootError::Failed(x.to_string());
    std::fs::create_dir_all(&paths.store).map_err(|x| e(&x))?;
    std::fs::create_dir_all(&paths.data).map_err(|x| e(&x))?;
    // Local agents (#1238) come from this data folder's agents.json.
    sequence_core::providers::set_data_dir(&paths.data);
    let trace_db_path = paths.store.join("sequence.db");
    let store = Arc::new(Mutex::new(Store::open(&trace_db_path).map_err(|x| e(&x))?));
    // Still-open S6: the programs the person pointed providers at, before anything detects a CLI.
    seq_shell::commands::load_program_paths(&store.lock().unwrap());
    // #1051 rule 7: rows the interim build saved turn read only, once, before anything can launch a connector. Fail
    // closed: a store this cannot write does not boot with the old wide grants.
    sequence_core::connectors::flip_interim_grants(&store.lock().unwrap()).map_err(|x| e(&x))?;
    // A tool an older build left on for the three agents it named is on for every agent, once.
    sequence_core::connectors::flip_old_agents(&store.lock().unwrap()).map_err(|x| e(&x))?;
    // Chats start with the person's saved permission mode (Full access when nothing is saved; never wider than a broken
    // file's saved mode, `router::load`).
    let (hub, mut asks) = ApprovalHub::new(sequence_core::router::load(&paths.data.join("agent-settings.json")).permission);
    // A run no start seated is refused, never judged at that saved mode.
    hub.refuse_unseated();
    let rules = store.lock().unwrap().rules().unwrap_or_default();
    let s2 = store.clone();
    hub.load_rules(rules, move |r| {
        let _ = s2.lock().unwrap().add_rule(r);
    });
    // Asks reach the UI through each run's emit; drain the global stream.
    seq_shell::rt::spawn(async move { while asks.recv().await.is_some() {} });
    let socket = approvals_socket(&paths.store, &paths.data);
    let runs = Arc::new(sequence_core::runs::RunRegistry::default());
    let (events, rx) = seq_shell::channel_events();
    let live = seq_shell::live::Live::new_in(
        store.clone(),
        hub.clone(),
        runs.clone(),
        socket.clone(),
        seqd,
        events.clone(),
        paths.data.clone(),
        paths.home.clone(),
        detect.unwrap_or_else(|| Box::new(seq_clis::detect)),
    );
    // The harness endpoint `seqd mcp` reaches for approvals, delegation and memory.
    let harness: Arc<dyn seq_mcp::Harness> = Arc::new(seq_shell::live::AppHarness(live.clone()));
    let s2 = socket.clone();
    seq_shell::rt::spawn(async move {
        if let Err(e) = seq_mcp::serve_socket(&s2, harness).await {
            eprintln!("The approvals socket stopped: {e}. Agents cannot ask for approval in this session.");
        }
    });
    let api = Arc::new(Api {
        store,
        trace_db_path: Some(trace_db_path),
        hub,
        socket,
        runs,
        events,
        live: OnceLock::from(live.clone()),
    });
    let _ = live.api.set(Arc::downgrade(&api));
    api.watch_chat_changes();
    let _ = wake_peers(&api, &paths.data, &peer_start, Need::Boot, account);
    // A signed-in machine binds its session and takes a waiting circle without Settings ever opening.
    if account {
        let api = api.clone();
        std::thread::spawn(move || {
            let _ = api.account_status();
        });
    }
    Ok(Booted { api, paths, events: rx, instance, peer_start, test_dir: None })
}

/// Computer use for a started back end: the harness `computer` tool (asking per app, as on Windows) and the top bar's
/// take-over use the screen `start` opens, its frames under the data folder. The person's app passes
/// `seq_shell::computer::start` ([`boot`]: Windows and macOS); a test boot passes its own screen or none. `false` when
/// there is no screen, or one was already started.
pub fn start_computer(booted: &Booted, start: impl FnOnce(&Path) -> Option<Arc<seq_shell::computer::Computer>>) -> bool {
    let Some(live) = booted.api.live.get() else { return false };
    if live.computer.get().is_some() {
        return false;
    }
    start(&booted.paths.data).is_some_and(|c| live.computer.set(c).is_ok())
}

/// Starts the background work the Tauri app runs (seq_shell::services): teammate routines, the idle archive, the
/// automation scheduler and, with `cli_updates`, the CLI update check.
pub fn start_services(booted: &Booted, cli_updates: bool) {
    if let Some(live) = booted.api.live.get() {
        seq_shell::services::start(live.clone(), &booted.paths.store, cli_updates);
    }
    // The CLIs' own logs into usage.db, as `seqd watch` did for the Tauri app (the Usage page's 30 days and limits).
    // A test boot reads no person's logs.
    if booted.test_dir.is_none() {
        crate::usage_watch::start(
            booted.paths.data.clone(),
            booted.paths.home.clone(),
            booted.api.events.clone(),
        );
    }
}

/// The reviewer's boundary test for the 104-byte rule (PR 1165), kept in its own file; it reads crate-private paths.
#[cfg(all(test, unix))]
#[path = "../tests/rev1165/boundary.rs"]
mod rev1165_boundary;

/// The reviewer's `Paths::under` cases (PR 1173), kept in their own file; they read crate-private paths.
#[cfg(all(test, unix))]
#[path = "../tests/rev1173/review.rs"]
mod rev1173_review;

#[cfg(test)]
mod peer_name_tests {
    use super::*;

    fn data_dir(tag: &str, settings: Option<&str>) -> PathBuf {
        let d = std::env::temp_dir().join(format!("nova-peer-name-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(d.join("peers")).unwrap();
        if let Some(s) = settings {
            std::fs::write(d.join("ui-settings.json"), s).unwrap();
        }
        d
    }

    /// A friend sees the name the person gave themselves on the first run ("What's your name?"), not the computer's
    /// login (two people on fresh installs saw each other as their login names, or "User").
    #[test]
    fn the_peer_node_starts_with_the_name_the_person_gave() {
        let d = data_dir("given", Some(r#"{"me.name": "  Ana  ", "nav.last_route": "home"}"#));
        assert_eq!(peer_name(&d.join("peers")), "Ana");
        let _ = std::fs::remove_dir_all(&d);
    }

    /// Control: with no name given (no settings yet, or a blank one) it is the login name, as before.
    #[test]
    fn no_name_given_is_the_login_name() {
        for (tag, s) in [("none", None), ("blank", Some(r#"{"me.name": "   "}"#)), ("broken", Some("{"))] {
            let d = data_dir(tag, s);
            assert_eq!(peer_name(&d.join("peers")), Api::user_name(), "{tag}");
            let _ = std::fs::remove_dir_all(&d);
        }
    }
}
