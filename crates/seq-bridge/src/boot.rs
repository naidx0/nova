//! The back end the previous app builds in its setup (app/src-tauri/src/lib.rs `run`), on the same folders, minus the
//! windows.

use sequence_core::sync::Mutex;
use std::path::{Path, PathBuf};
use std::sync::{Arc, OnceLock};

use seq_shell::instance::Instance;
use seq_shell::peers::commands::{spawn_pump, Peers, PeersApp};
use seq_shell::{Api, Event};
use sequence_core::approval::ApprovalHub;
use sequence_core::detect::DetectedCli;
use sequence_core::Store;

/// The previous app's identifier: its app-data folder's name.
pub const IDENTIFIER: &str = "app.sequence.next";

/// The folders the app keeps its data in.
#[derive(Clone, Debug, PartialEq)]
pub struct Paths {
    /// The chat store's folder (`sequence.db`, `approvals.sock`, `automation-scheduler.lock`).
    pub store: PathBuf,
    /// seqd's data folder (accounts, usage, agent settings, `ui-settings.json`).
    pub data: PathBuf,
    pub home: PathBuf,
    /// The previous app's identifier when `store` is the store it opens (the person's own): its single-instance guard is
    /// taken too (seq_shell::instance).
    pub guard_id: Option<String>,
}

impl Paths {
    /// The person's folders as the previous app opens them: the store in the OS app-data folder, seqd's data in
    /// `SEQUENCE_DATA` or `~/.sequence`. `SEQUENCE_DEBUG_PROFILE` moves both into a throwaway profile, as the Tauri
    /// app's debug hook lays it out (`<profile>/app`, `<profile>/data`). A fake-CLI run on the person's own store is
    /// refused (sequence_core::fakeguard).
    pub fn app() -> Result<Paths, String> {
        let profile = std::env::var_os("SEQUENCE_DEBUG_PROFILE")
            .filter(|v| !v.is_empty())
            .map(PathBuf::from);
        if cfg!(debug_assertions) {
            let data = std::env::var_os("SEQUENCE_DATA").map(PathBuf::from);
            let home = sequence_core::fakeguard::user_home()?;
            debug_isolation(profile.as_deref(), data.as_deref(), &home)?;
        }
        if let Some(p) = &profile {
            if std::env::var_os("SEQUENCE_DATA").is_none() {
                // Before any thread starts: seq-shell reads SEQUENCE_DATA wherever it needs the data folder.
                std::env::set_var("SEQUENCE_DATA", p.join("data"));
            }
        }
        let store = match &profile {
            Some(p) => p.join("app"),
            None => dirs::data_dir()
                .ok_or("Could not find the app data folder.")?
                .join(IDENTIFIER),
        };
        sequence_core::fakeguard::check_app(
            profile.is_some(),
            std::env::var_os("SEQUENCE_DATA").is_some(),
            &store,
        )?;
        let guard_id = profile.is_none().then(|| IDENTIFIER.to_string());
        Ok(Paths {
            store,
            data: sequence_core::fakeguard::data_dir(None)?,
            home: sequence_core::fakeguard::user_home()?,
            guard_id,
        })
    }
}
/// A debug build opens only a throwaway profile: `SEQUENCE_DEBUG_PROFILE` set, with the data folder and the home inside
/// it, so a development run never reads or writes the person's own store, accounts, usage logs or CLI homes.
pub(crate) fn debug_isolation(
    profile: Option<&Path>,
    data: Option<&Path>,
    home: &Path,
) -> Result<(), String> {
    let profile = profile.ok_or(
        "A development build opens only a throwaway profile: set SEQUENCE_DEBUG_PROFILE to a folder of its own.",
    )?;
    let norm = |p: &Path| p.to_string_lossy().replace('\\', "/").to_ascii_lowercase();
    let root = norm(profile);
    let root = root.trim_end_matches('/');
    let inside = |p: &Path| {
        let p = norm(p);
        !root.is_empty() && (p == root || p.starts_with(&format!("{root}/")))
    };
    if data.is_some_and(|d| !inside(d)) {
        return Err(
            "SEQUENCE_DATA must be inside SEQUENCE_DEBUG_PROFILE in a development build.".into(),
        );
    }
    if !inside(home) {
        return Err(
            "The home folder (HOME, USERPROFILE on Windows) must be inside SEQUENCE_DEBUG_PROFILE in a development build."
                .into(),
        );
    }
    Ok(())
}

/// Why the engine did not start.
#[derive(Debug, PartialEq)]
pub enum BootError {
    /// Another app has the store open: the previous app, or another copy of this one.
    AlreadyOpen,
    Failed(String),
}

impl std::fmt::Display for BootError {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        match self {
            BootError::AlreadyOpen => {
                write!(f, "{} is already open.", sequence_core::brand::PRODUCT)
            }
            BootError::Failed(e) => write!(f, "Could not open your Sequence data: {e}"),
        }
    }
}

/// A started back end: the Api and the events it sends. It holds the store for this app until it is dropped.
pub struct Booted {
    pub detached: Arc<std::sync::atomic::AtomicBool>,
    pub api: Arc<Api>,
    pub paths: Paths,
    pub events: async_channel::Receiver<Event>,
    pub _instance: Instance,
    pub peer_start: Option<PeerStart>,
}
/// Opens this computer's peer state in a folder (`<data>/peers`): its key, its store and its network. The app's opens
/// the OS credential store and iroh; a test's an in-memory key and network.
pub type PeerStart = Arc<dyn Fn(&Path) -> PeersApp + Send + Sync>;

/// The app's peer start: the person's key (seq-vault) and iroh with their settings.
pub fn app_peers() -> PeerStart {
    Arc::new(|dir: &Path| {
        seq_shell::peers::commands::start_in(
            dir,
            &peer_name(dir),
            Some(seq_shell::live::user_home()),
        )
    })
}

/// The name this person's friends see, for peer state in `<data>/peers`: the one they gave themselves (the first run's
/// "What's your name?", Profile), kept as `me.name` in the data folder's `ui-settings.json`; else the login name.
fn peer_name(peers_dir: &Path) -> String {
    let given = (peers_dir.parent())
        .and_then(|d| std::fs::read_to_string(d.join("ui-settings.json")).ok())
        .and_then(|t| serde_json::from_str::<serde_json::Value>(&t).ok())
        .and_then(|v| v["me.name"].as_str().map(|n| n.trim().to_string()));
    given
        .filter(|n| !n.is_empty())
        .unwrap_or_else(Api::user_name)
}

/// Boot with the peer start and account session given (tests: an in-memory key and network, `account` false).
pub fn boot_with(
    opened: Opened,
    detect: Option<Box<dyn Fn() -> Vec<DetectedCli> + Send + Sync>>,
    peer_start: PeerStart,
    account: bool,
) -> Result<Booted, BootError> {
    boot_with_seqd(
        opened,
        detect,
        Some(peer_start),
        seq_shell::seqd_path().into(),
        account,
    )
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

/// Opening the store can overlap the handshake. Session recovery and services wait for authentication.
pub struct Opened {
    pub paths: Paths,
    pub db: Store,
    instance: Instance,
}

pub fn open_store(paths: Paths) -> Result<Opened, BootError> {
    let instance = seq_shell::instance::claim(&paths.store, paths.guard_id.as_deref())
        .map_err(|x| BootError::Failed(x.to_string()))?
        .ok_or(BootError::AlreadyOpen)?;
    let db = Store::open(paths.store.join("sequence.db"))
        .map_err(|x| BootError::Failed(x.to_string()))?;
    Ok(Opened {
        paths,
        db,
        instance,
    })
}

/// [`boot_with`] with the run engine's `seqd` at `seqd` (tests point it into a folder they own, so a shared
/// target dir's deps/seqd.exe cannot leak into the test).
pub(crate) fn boot_with_seqd(
    opened: Opened,
    detect: Option<Box<dyn Fn() -> Vec<DetectedCli> + Send + Sync>>,
    peer_start: Option<PeerStart>,
    seqd: PathBuf,
    account: bool,
) -> Result<Booted, BootError> {
    let Opened {
        paths,
        db,
        instance,
    } = opened;
    let e = |x: &dyn std::fmt::Display| BootError::Failed(x.to_string());
    std::fs::create_dir_all(&paths.data).map_err(|x| e(&x))?;
    // Local agents (#1238) come from this data folder's agents.json.
    sequence_core::providers::set_data_dir(&paths.data);
    let trace_db_path = paths.store.join("sequence.db");
    db.clear_session_prompts().map_err(|x| e(&x))?;
    // Still-open S6: the programs the person pointed providers at, before anything detects a CLI.
    seq_shell::commands::load_program_paths(&db);
    // Connector launch specs live in the credential store; rows an older build wrote move there first (one the store
    // does not keep stays as it was and does not start).
    seq_shell::connectors::use_keychain();
    sequence_core::connectors::move_launch_specs(&db).map_err(|x| e(&x))?;
    // #1051 rule 7: rows the interim build saved turn read only, once, before anything can launch a connector. Fail
    // closed: a store this cannot write does not boot with the old wide grants.
    sequence_core::connectors::flip_interim_grants(&db).map_err(|x| e(&x))?;
    // A tool an older build left on for the three agents it named is on for every agent, once.
    sequence_core::connectors::flip_old_agents(&db).map_err(|x| e(&x))?;
    let store = Arc::new(Mutex::new(db));
    // Chats start with the person's saved permission mode (Full access when nothing is saved; never wider than a broken
    // file's saved mode, `router::load`).
    let (hub, mut asks) = ApprovalHub::new(
        sequence_core::router::load(&paths.data.join("agent-settings.json")).permission,
    );
    // A detached desktop has no approver. Other shells keep their own approval policy.
    let detached = Arc::new(std::sync::atomic::AtomicBool::new(false));
    let offline = detached.clone();
    let broker = Arc::downgrade(&hub);
    seq_shell::rt::spawn(async move {
        while let Some(ask) = asks.recv().await {
            if offline.load(std::sync::atomic::Ordering::Acquire) {
                if let Some(hub) = broker.upgrade() {
                    hub.respond(&ask.id, sequence_core::approval::Decision::Deny);
                }
            }
        }
    });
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
    if peer_start.is_some() {
        // The headless Connect host has no desktop Settings.
        live.provider_choices
            .set(|api| crate::views::refresh_providers(api, None))
            .map_err(|_| BootError::Failed("Provider choices already set".into()))?;
    }
    api.watch_chat_changes();
    if let Some(peer_start) = peer_start.clone() {
        let dir = paths.data.join("peers");
        let on = seq_shell::peers::store::on_record(&dir.join("peers.db")).unwrap_or_default();
        if on.consent
            && (on.devices || account || seq_shell::peers::store::has_rooms(&dir.join("peers.db")))
        {
            let mode = if account {
                PeerMode::Account
            } else {
                PeerMode::Pairing
            };
            start_peers_inner(&live, peer_start, mode, true).map_err(BootError::Failed)?;
        }
    }
    // A signed-in machine binds its session and takes a waiting circle without Settings ever opening.
    if account {
        let api = api.clone();
        std::thread::spawn(move || {
            let _ = seq_shell::account::refresh(&api);
        });
    }
    Ok(Booted {
        detached,
        api,
        paths,
        events: rx,
        _instance: instance,
        peer_start,
    })
}
/// Starts the background services and usage watcher. Only the real app checks for CLI updates.
pub fn start_services(booted: &Booted, cli_updates: bool) {
    if let Some(live) = booted.api.live.get() {
        seq_shell::services::start(live.clone(), &booted.paths.store, cli_updates);
    }
    // The CLIs' own logs into usage.db, as `seqd watch` did for the previous app (the Usage page's 30 days and limits).
    // A test boot reads no person's logs.
    {
        crate::usage_watch::start(
            booted.paths.data.clone(),
            booted.paths.home.clone(),
            booted.api.events.clone(),
        );
    }
}

#[derive(Clone, Copy, Default)]
pub enum PeerMode {
    Pairing,
    #[default]
    Account,
    Headless,
}

/// Start the same sealed peer services on first enrollment and on subsequent launches.
pub fn start_peers(
    live: &Arc<seq_shell::live::Live>,
    peer_start: PeerStart,
    mode: PeerMode,
) -> Result<(), String> {
    start_peers_inner(live, peer_start, mode, false)
}

fn start_peers_inner(
    live: &Arc<seq_shell::live::Live>,
    peer_start: PeerStart,
    mode: PeerMode,
    automatic: bool,
) -> Result<(), String> {
    let connect = !matches!(mode, PeerMode::Pairing);
    static START: Mutex<()> = Mutex::new(());
    let _one = START.lock().map_err(seq_shell::e)?;
    if live.peers.get().is_none() {
        let p: Peers = Arc::new(peer_start(&live.data.join("peers")));
        // Repair a legacy private name before the first card can be made or the peer becomes visible.
        if p.running() {
            if let Err(why) = seq_shell::peers::sync::name_peers(&live.store, &p) {
                // Keep local startup usable and leave the slot free for a retry after repair.
                p.shutdown();
                eprintln!("Peer startup paused while checking the profile: {why}");
                if automatic {
                    return Ok(());
                }
                return Err(
                    "Could not verify your profile name. Check your profile and try again.".into(),
                );
            }
        }
        if connect {
            seq_shell::peers::commands::peer_acknowledge_by_account(&p)?;
        }
        if !matches!(mode, PeerMode::Headless) {
            seq_shell::peers::connect::report_dev_actions(&p, crate::actions::running_dev_actions);
        }
        if live.peers.set(p.clone()).is_ok() {
            match mode {
                PeerMode::Headless => match live.headless_providers.get() {
                    Some(ids) => {
                        seq_shell::peers::commands::offer_allowed_agents(live, &p, || ids.clone())
                    }
                    None => seq_shell::peers::commands::offer_detected_agents(live, &p),
                },
                PeerMode::Account | PeerMode::Pairing => crate::views::refresh_offers(live),
            }
            // A seq-relay WebSocket the person set for their computers; the account's comes with its status.
            seq_shell::teamrelay::apply_ws_relay(&live.store, &p);
            spawn_pump(live.clone(), p.clone());
            // The person's memory goes between their own computers while the node runs (MEMORY-SYNC S7), on events only.
            seq_shell::peers::sync::spawn(live.store.clone(), live.events.clone(), p.clone());
            // The person's computers see each other's threads, projects and folders (peers/env.rs), on events only, and
            // watch each other's runs live through the run engine.
            if let Some(env) = seq_shell::peers::env::spawn(
                live.store.clone(),
                p.clone(),
                Box::new(|s: &Store| sequence_core::envapi::Roots::here(s)),
            ) {
                env.attach(seq_shell::peers::env::Side::of(live));
            }
            // The person's computers signed in to one GitHub account find each other and link (github_link.rs).
            if !connect
                && seq_shell::peers::store::on_record(&live.data.join("peers/peers.db"))
                    .is_ok_and(|on| on.devices)
            {
                let store = live.store.clone();
                let connect = move || {
                    let store = store.lock().ok()?;
                    seq_shell::account::connect_host(&store)
                };
                seq_shell::peers::github_link::spawn(p.clone(), Box::new(connect));
            }
            // The company corpus: served to the circle, kept current from its sources (peers/corpus.rs).
            seq_shell::peers::corpus::spawn(live.data.clone(), p);
            // The window may have looked before the node was up (a GitHub session starts it on its own thread): a
            // computer the account linked that the person was not told of is said now.
            live.events.emit("devices://changed", serde_json::json!({}));
        }
    }
    if connect && !live.peers.get().is_some_and(|p| p.running()) {
        return Err("Could not start the peer listener".into());
    }
    Ok(())
}

#[cfg(test)]
mod isolation_tests {
    use super::debug_isolation;
    use std::path::Path;

    /// Exercise the launch branch a debug profile normally skips. Each process owns its service
    /// loops and releases the profile before the next launch.
    #[test]
    fn startup_leaves_cli_accounts_alone() {
        use crate::room_tests::{call, start, wait};
        use seq_shell::peers::net::MemNetwork;
        use std::sync::Arc;

        const ACTION: &str = "NOVA_TEST_ACCOUNT_LAUNCH";
        if let Ok(action) = std::env::var(ACTION) {
            let paths = super::Paths::app().unwrap();
            let accounts = seq_accounts::Accounts::open(paths.data, paths.home.clone()).unwrap();
            let before = accounts.list().unwrap();
            let app = start(&paths.home, &MemNetwork::new(), Arc::default(), "Aster");
            // Block the update job before it can scan PATH or reach the registry.
            assert!(seq_clis::Clis::open(app.paths.data.join("clis.db")).is_err());
            super::start_services(&app, true);
            // A launch worker takes its Api reference before spawning. Let it finish before reading.
            wait(|| Arc::strong_count(&app.api) == 1);
            assert_eq!(accounts.list().unwrap(), before, "startup changed accounts");
            assert!(app.api.provider_status().is_empty(), "no launch probes");
            if action == "add" {
                let args = serde_json::json!({"provider":"codex","label":"Work","model":"default"});
                call(&app, "account", args).unwrap();
            }
            return;
        }

        let dir = tempfile::tempdir().unwrap();
        let home = dir.path();
        let data = home.join("data");
        std::fs::create_dir_all(data.join("clis.db")).unwrap();
        std::fs::create_dir(home.join(".codex")).unwrap();
        std::fs::write(home.join(".codex/.signed-in"), "").unwrap();
        let accounts = seq_accounts::Accounts::open(data.clone(), home.to_owned()).unwrap();
        let launch = |action: &str| {
            let mut child = std::process::Command::new(std::env::current_exe().unwrap());
            sequence_core::process::hide_console(&mut child);
            let status = child
                .args([
                    "--exact",
                    "boot::isolation_tests::startup_leaves_cli_accounts_alone",
                ])
                .env(ACTION, action)
                .env("SEQUENCE_DEBUG_PROFILE", home)
                .env("SEQUENCE_DATA", &data)
                .env("HOME", home)
                .env("USERPROFILE", home)
                .env_remove("ANTIGRAVITY_DATA_DIR")
                .status()
                .unwrap();
            assert!(status.success(), "{action}: {status}");
            accounts.list().unwrap()
        };
        assert!(launch("fresh").is_empty());
        let added = launch("add");
        assert_eq!(added.len(), 1);
        assert!(added[0].imported);
        assert_eq!(added[0].home, home.join(".codex"));
        assert_eq!(launch("held"), added);
        accounts.remove(&added[0].id).unwrap();
        assert!(launch("removed").is_empty());
        std::fs::write(
            data.join("ui-settings.json"),
            r#"{"providers.off":"codex"}"#,
        )
        .unwrap();
        assert!(launch("off").is_empty());
        std::fs::remove_file(data.join("ui-settings.json")).unwrap();
        assert!(launch("on").is_empty());
    }

    #[test]
    fn a_debug_build_opens_only_its_own_throwaway_profile() {
        let (a, b) = (Path::new("/tmp/nova-a"), Path::new("/tmp/nova-b"));
        let home = |p: &Path| p.join("home");
        // No profile: nothing opens, whatever else is set.
        assert!(debug_isolation(None, None, &home(a)).is_err());
        assert!(debug_isolation(None, Some(&a.join("data")), &home(a)).is_err());
        // The profile with its own data folder and home: each of two profiles opens, on its own folders.
        for p in [a, b] {
            assert_eq!(debug_isolation(Some(p), None, &home(p)), Ok(()));
            assert_eq!(
                debug_isolation(Some(p), Some(&p.join("data")), &home(p)),
                Ok(())
            );
        }
        // A data folder or home outside the profile conflicts with it: the person's own, another profile's, a
        // sibling that only shares the name's start.
        for outside in [
            Path::new("/home/ana/.sequence"),
            &b.join("data"),
            Path::new("/tmp/nova-a2/data"),
        ] {
            assert!(
                debug_isolation(Some(a), Some(outside), &home(a)).is_err(),
                "{outside:?}"
            );
            assert!(
                debug_isolation(Some(a), None, outside).is_err(),
                "{outside:?}"
            );
        }
        assert!(debug_isolation(Some(a), Some(Path::new("")), &home(a)).is_err());
    }
}
