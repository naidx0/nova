//! The Tauri side of peer chats: the commands (docs/CORE-API.md, "Peer chats (v-next)", "Friends, codes,
//! invitations and profiles", "Direct connections"), the `peer://` and `peers://` events, the pump thread, peer runs
//! through the app's own run path, and the read-only git work. Without the `peers` feature (or when the key or the
//! store cannot be opened) every command answers "not connected yet: <why>", which the UI shows as such.
use super::machine::{Machine, PeersSettings, Redeemed, RelaysSetting, RunRequest};
use super::ops::NOT_CONNECTED;
use crate::{Api, R};
use seq_peer::id::KeyId;
use seq_peer::prompt::RunSettings;
use seq_peer::read::{
    ReadRefused, ReadReply, ReadRow, ReadScope, ReadWant, MAX_READ_ITEMS, MAX_READ_ROW_BYTES,
};
use seq_peer::roster::MemberOp;
use seq_peer::stream::{PeerOutcome, PeerOutcomeKind};
use seq_peer::transport::Wake;
use seq_peer::workspace::FetchConfig;
use sequence_core::approval::Mode;
use sequence_core::rooms::{shared_by, shared_session};
use sequence_core::sync::Mutex;
use serde_json::{json, Value};
use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

/// The machine's peer state, or why there is none.
pub struct PeersApp {
    pub(crate) connect: super::connect::Connect,
    m: Mutex<Option<Machine>>,
    offer_generation: Mutex<u64>,
    pump: Mutex<Option<std::thread::JoinHandle<()>>>,
    why: String,
    wake: Wake,
    /// How this computer asks the person's other computers (`peers/env.rs`), once that runs.
    env: std::sync::OnceLock<super::env::EnvHandle>,
    /// The asks waiting on the host, as this computer last read them (`peers/host.rs`).
    pub(crate) relay: super::host::Relay,
    /// Wakes the always-on keep-awake watcher when peer presence or host ownership changes.
    alwayson: std::sync::OnceLock<Arc<tokio::sync::Notify>>,
}

pub type Peers = Arc<PeersApp>;

pub fn now_ms() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}

impl PeersApp {
    pub fn off(why: &str) -> PeersApp {
        PeersApp {
            m: Mutex::new(None),
            offer_generation: Mutex::new(0),
            pump: Mutex::new(None),
            why: why.into(),
            wake: Wake::new(),
            env: Default::default(),
            connect: Default::default(),
            relay: Default::default(),
            alwayson: Default::default(),
        }
    }

    pub fn on(m: Machine) -> PeersApp {
        PeersApp {
            m: Mutex::new(Some(m)),
            offer_generation: Mutex::new(0),
            pump: Mutex::new(None),
            why: String::new(),
            wake: Wake::new(),
            env: Default::default(),
            connect: Default::default(),
            relay: Default::default(),
            alwayson: Default::default(),
        }
    }

    pub fn with<T>(&self, f: impl FnOnce(&mut Machine) -> R<T>) -> R<T> {
        let result = self.with_quiet(f);
        self.wake.notify();
        result
    }

    /// Without waking the pump (its own thread and the device sync use it).
    pub(crate) fn with_quiet<T>(&self, f: impl FnOnce(&mut Machine) -> R<T>) -> R<T> {
        let mut g = self.m.lock().unwrap_or_else(|e| e.into_inner());
        match g.as_mut() {
            Some(m) => f(m),
            None => Err(format!("{NOT_CONNECTED}: {}", self.why)),
        }
    }

    /// Wake the device channel on membership changes and sync when the circle log grows.
    /// A late device binding lets sync retry refused notes without changing any member key.
    pub(crate) fn with_pump<T>(&self, f: impl FnOnce(&mut Machine) -> R<T>) -> R<T> {
        let mut moved = false;
        let result = self.with_quiet(|m| {
            let circle = |m: &Machine| {
                (
                    m.answering_keys(),
                    m.social.circle().map(|c| c.entries().len()),
                )
            };
            let before = circle(m);
            let result = f(m);
            moved = circle(m) != before;
            result
        });
        if moved {
            self.wake.notify();
        }
        result
    }

    fn pump_wake(&self) -> (Wake, u64) {
        (self.wake.clone(), self.wake.generation())
    }

    /// What wakes the pump and the device sync: a command here, or the network (bridged).
    pub fn wake(&self) -> Wake {
        self.wake.clone()
    }

    pub fn running(&self) -> bool {
        self.m.lock().map(|g| g.is_some()).unwrap_or(false)
    }

    /// How this computer asks its person's other computers, once `peers::env::spawn` runs.
    pub fn env(&self) -> Option<&super::env::EnvHandle> {
        self.env.get()
    }

    pub(crate) fn set_env(&self, h: super::env::EnvHandle) {
        let _ = self.env.set(h);
        self.wake.notify();
    }

    pub(crate) fn attach_alwayson(&self, notify: Arc<tokio::sync::Notify>) {
        let _ = self.alwayson.set(notify);
    }

    pub(crate) fn notify_alwayson(&self) {
        if let Some(notify) = self.alwayson.get() {
            notify.notify_one();
        }
    }

    /// The app exits: the network closes (and the router's port mapping with it).
    pub fn shutdown(&self) {
        // Background services retain Peers. Release the machine and its blob lock here.
        let machine = self.m.lock().unwrap_or_else(|e| e.into_inner()).take();
        if let Some(mut m) = machine {
            m.shutdown();
        }
        self.wake.notify();
        if let Some(pump) = self.pump.lock().unwrap_or_else(|e| e.into_inner()).take() {
            let _ = pump.join();
        }
    }
}

/// Open this machine's peer state (`<data dir>/peers`), its key from the OS credential store (`seq-vault`), and start
/// the network (iroh with the person's settings). Any failure leaves peer chats off with the reason.
pub fn start(name: &str, home: Option<std::path::PathBuf>) -> PeersApp {
    start_in(&crate::live::data_dir().join("peers"), name, home)
}

/// [`start`] on the peer state in `dir` (the native app starts it there on first need, not at launch).
pub fn start_in(dir: &std::path::Path, name: &str, home: Option<std::path::PathBuf>) -> PeersApp {
    #[cfg(feature = "peers")]
    {
        let outbox = dir.join("outbox");
        // iroh with the person's settings, and the circle's seq-relay WebSocket beside it once one is set.
        let factory: super::machine::NetFactory = Box::new(move |id, s| {
            let iroh = super::iroh_net::IrohNet::start(id, s, &outbox)?;
            Ok(super::ws_net::with_relay(Box::new(iroh), id, s))
        });
        let app = start_with(dir, &super::vault::OsVault, factory, name, home);
        // The person's own mailbox and their friends' (deploy/mailbox): reached only once an address is set.
        match super::mailbox_net::MailboxNet::start() {
            Ok(net) => {
                let _ = app.with(|m| {
                    m.set_mailboxes(Box::new(net));
                    Ok(())
                });
            }
            Err(e) => eprintln!("no mailbox client: {e}"),
        }
        app
    }
    #[cfg(not(feature = "peers"))]
    {
        let _ = (dir, name, home);
        PeersApp::off("this build has no peer network")
    }
}

/// [`start_in`] with the key vault and the network given (tests: in memory, never the OS store or the internet).
pub fn start_with(
    dir: &std::path::Path,
    vault: &dyn seq_peer::id::KeyVault,
    factory: super::machine::NetFactory,
    name: &str,
    home: Option<std::path::PathBuf>,
) -> PeersApp {
    match Machine::open(dir, vault, name, factory, now_ms()) {
        Ok(mut m) => {
            m.set_runner(true);
            m.set_home(home);
            m.set_attachments(Some(crate::live::data_dir().join("attachments")));
            m.set_device_frames(Some(crate::computer::frames_dir(&crate::live::data_dir())));
            let app = PeersApp::on(m);
            app.connect
                .set_attachments(super::thread_files::attachments_dir());
            app
        }
        Err(e) => PeersApp::off(&e),
    }
}

/// A link's chat offers the agent CLIs `live` detected on this computer (17d), the list its runs start from: an engine
/// given its CLIs (a test's fakes) offers those, never whatever else is on PATH.
pub fn offer_detected_agents(live: &crate::live::Live, peers: &PeersApp) {
    let kinds = live.cli_kinds();
    let _ = peers.with(|m| {
        m.update_device_offers(Some(&kinds), None);
        Ok(())
    });
}

/// Withdraw immediately. Detection can wait on an installer, so newer choices must be able to supersede it.
pub fn offer_allowed_agents(
    live: &crate::live::Live,
    peers: &PeersApp,
    choices: impl Fn() -> Vec<String>,
) {
    let generation = || {
        peers
            .offer_generation
            .lock()
            .unwrap_or_else(|e| e.into_inner())
    };
    let apply = |detected: Option<&[String]>| {
        let allowed = choices();
        let _ = peers.with(|m| {
            m.update_device_offers(detected, Some(&allowed));
            Ok(())
        });
        !allowed.is_empty()
    };
    let scan = {
        let mut current = generation();
        *current += 1;
        if !apply(None) {
            return;
        }
        *current
    };
    let kinds = live.cli_kinds();
    let current = generation();
    if *current == scan {
        apply(Some(&kinds));
    }
}

/// Time as the peer pump waits on it: real wall time in the app, a fake clock in tests.
pub(crate) trait PumpClock: Send + Sync + 'static {
    fn now_ms(&self) -> i64;
    fn wait(&self, wake: &Wake, observed: u64, limit: Option<Duration>) -> bool;
}

struct RealPumpClock;

impl PumpClock for RealPumpClock {
    fn now_ms(&self) -> i64 {
        now_ms()
    }
    fn wait(&self, wake: &Wake, observed: u64, limit: Option<Duration>) -> bool {
        wake.wait(observed, limit)
    }
}

/// Where a delivered person-to-person line goes in the app: one notification, and one `message` event in the chat's
/// room log (`Store::log_peer_chat_message`). A store that cannot be reached writes neither, never a stuck pump.
pub(crate) fn peer_notice_sink(
    store: Arc<Mutex<sequence_core::Store>>,
) -> Box<dyn FnMut(super::machine::PeerNotice) + Send> {
    Box::new(move |n| {
        let _ = store.lock().map(|s| {
            let _ = s.notify_peer_message(&n.chat_id, n.host_seq, &n.title, &n.sender, &n.text);
            let _ = s.log_peer_chat_message(&n.chat_id, n.host_seq, &n.from, &n.text);
        });
    })
}

/// Pump on transport or command notifications, bounded by the machine's next timer.
pub fn spawn_pump(live: Arc<crate::live::Live>, peers: Peers) {
    let passes = Arc::new(std::sync::atomic::AtomicU64::new(0));
    let stop = Arc::new(std::sync::atomic::AtomicBool::new(false));
    let mut handle = peers.pump.lock().unwrap_or_else(|e| e.into_inner());
    *handle = spawn_pump_with(live, peers.clone(), Arc::new(RealPumpClock), passes, stop);
}

fn spawn_pump_with(
    live: Arc<crate::live::Live>,
    peers: Peers,
    clock: Arc<dyn PumpClock>,
    passes: Arc<std::sync::atomic::AtomicU64>,
    stop: Arc<std::sync::atomic::AtomicBool>,
) -> Option<std::thread::JoinHandle<()>> {
    peers.attach_alwayson(live.alwayson.clone());
    if !peers.running() {
        return None;
    }
    // Delivered person-to-person chat messages notify through the same store the notification center reads; a
    // store that cannot be reached means no row is written (fail closed), never a stuck pump.
    {
        let store = live.store.clone();
        let _ = peers.with(|m| {
            m.set_notify_sink(peer_notice_sink(store));
            Ok(())
        });
    }
    // The chats `peers.db` holds are rooms in the app's store (one room log for local and shared rooms); a second
    // start adds nothing. A store that cannot be read leaves them for the next start.
    {
        let store = live.store.clone();
        let _ = peers.with_quiet(|m| {
            if let Ok(s) = store.lock() {
                for chat in m.joined_ids() {
                    let _ = m.bind_guest(&s, &chat);
                }
                if let Err(e) = m.db.import_into_rooms(&s) {
                    eprintln!("peer chats into rooms: {e}");
                }
            }
            Ok(())
        });
    }
    // The machine takes the host the settings name. A linked computer is a Machine, never a Pilot: no stand-in Pilot is
    // made for it.
    {
        let host = live.store.lock().ok().and_then(|s| {
            sequence_core::settings::device_host(&s).and_then(|k| KeyId::from_hex(&k))
        });
        let _ = peers.with_quiet(|m| {
            m.set_device_host(host);
            Ok(())
        });
    }
    live.notify_alwayson();
    let mut seen = std::collections::HashMap::new();
    let mut mover = super::host_move::Mover::default();
    let bridge_gen = Arc::new(std::sync::atomic::AtomicU64::new(u64::MAX));
    let mut bridged_gen: Option<u64> = None;
    let mut bridge_failed = false;
    std::thread::Builder::new()
        .name("peer-pump".into())
        .spawn(move || {
            // A `memory_write` team note queued by another process (the seqd harness) leaves a sentinel
            // next to the store; watching it wakes the pump to courier the outbox. While the outbox is
            // non-empty the wait below is bounded so a missed signal still retries.
            use notify::Watcher as _;
            // Only a file store can have a writer in another process; an in-memory one has none to watch for.
            let outbox_db = live.store.lock().ok().and_then(|s| s.db_path());
            let outbox_possible = outbox_db.is_some();
            let team_outbox_watch = outbox_db.and_then(|db| {
                let sentinel = std::path::PathBuf::from(format!("{db}.team-outbox"));
                let name = sentinel.file_name()?.to_os_string();
                let dir = sentinel.parent()?.to_path_buf();
                let app_wake = peers.wake.clone();
                notify::recommended_watcher(move |res: notify::Result<notify::Event>| {
                    let hit = matches!(&res, Ok(ev) if ev
                            .paths
                            .iter()
                            .any(|p| p.file_name() == Some(name.as_os_str())));
                    if hit {
                        app_wake.notify();
                    }
                })
                .ok()
                .and_then(|mut w| {
                    w.watch(&dir, notify::RecursiveMode::NonRecursive)
                        .ok()
                        .map(|()| w)
                })
            });
            let outbox_watch_failed = outbox_possible && team_outbox_watch.is_none();
            loop {
                if stop.load(std::sync::atomic::Ordering::SeqCst) {
                    return;
                }
                let (wake, observed) = peers.pump_wake();
                let now = clock.now_ms();
                // The chats this computer hosts go to the person's host when it is another computer.
                mover.tick(&peers, now);
                let Ok((events, runs, git, answers, deadline, links, fresh_wake, requests)) = peers
                    .with_pump(|m| {
                        m.pump(now)?;
                        let net_gen = m.net_gen();
                        let fresh_wake =
                            (Some(net_gen) != bridged_gen).then(|| (net_gen, m.transport_wake()));
                        Ok((
                            m.take_events(),
                            m.take_runs(),
                            m.git_due(now),
                            m.take_device_answers(),
                            m.next_deadline(now),
                            m.net.peers(),
                            fresh_wake,
                            std::mem::take(&mut m.sessions.inbox),
                        ))
                    })
                else {
                    if !peers.running() {
                        return;
                    }
                    passes.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
                    clock.wait(&wake, observed, None);
                    continue;
                };
                for (chat, key, request, deadline) in requests {
                    if let Some(api) = live.api() {
                        super::session::receive(&api, &peers, &chat, key, &request, deadline);
                    }
                }
                if let Some((net_gen, network_wake)) = fresh_wake {
                    bridge_gen.store(net_gen, std::sync::atomic::Ordering::SeqCst);
                    bridged_gen = Some(net_gen);
                    if let Some(network_wake) = network_wake {
                        let app_wake = peers.wake.clone();
                        let cur_gen = bridge_gen.clone();
                        let spawned = std::thread::Builder::new()
                            .name("peer-wake-bridge".into())
                            .spawn(move || {
                                let mut observed = network_wake.generation();
                                // Cover traffic that arrived after the pump's last pass but before this bridge started.
                                app_wake.notify();
                                while cur_gen.load(std::sync::atomic::Ordering::SeqCst) == net_gen {
                                    network_wake.wait(observed, None);
                                    observed = network_wake.generation();
                                    app_wake.notify();
                                }
                            });
                        bridge_failed = spawned.is_err();
                        if let Err(error) = spawned {
                            // Fall back to a bounded safety wake only when the bridge thread cannot start.
                            eprintln!("could not start peer wake bridge: {error}");
                        }
                    } else {
                        bridge_failed = false;
                    }
                }
                // A live peer link is contact too: the person whose contact card carries its key is seen now.
                let due: Vec<KeyId> = links
                    .iter()
                    .map(|l| l.key)
                    .filter(|k| seen_due(&mut seen, *k, now))
                    .collect();
                if !due.is_empty() {
                    if let Ok(store) = live.store.lock() {
                        for k in &due {
                            let _ = store.note_contact_key(&k.to_hex());
                        }
                    }
                }
                // A shared workspace's chain changed here: the store's joined workspaces follow.
                if events.iter().any(|(n, _)| n == "peers://team") {
                    if let Ok(held) = peers.with(|m| Ok(m.ws_held())) {
                        if let Ok(store) = live.store.lock() {
                            let _ = held.reconcile(&store);
                        }
                    }
                }
                for (name, payload) in events {
                    if name == "peers://redeemed" && payload["reply"] == "accepted" {
                        if let Err(e) = bind_accepted_room(&peers, &live.store, &payload) {
                            eprintln!("binding guest room: {e}");
                        }
                    }
                    if name == "peer://team_note" {
                        // A note the chat's host ordered: materialize it into the shared brain (S10). Deduped by
                        // uid; a replayed log entry writes nothing twice.
                        let chat = payload["chat_id"].as_str().unwrap_or_default();
                        if let Ok(store) = live.store.lock() {
                            let _ = store.mem_team_note(
                                chat,
                                payload["uid"].as_str().unwrap_or_default(),
                                payload["by"].as_str().unwrap_or_default(),
                                payload["topic"].as_str().unwrap_or_default(),
                                payload["text"].as_str().unwrap_or_default(),
                                now,
                            );
                        }
                    }
                    if name == "peer://doc_update" {
                        // A shared doc's edit the chat's host ordered: merge it (#1677). A replay merges to the same doc.
                        use base64::Engine;
                        let update = base64::engine::general_purpose::STANDARD
                            .decode(payload["update"].as_str().unwrap_or_default())
                            .unwrap_or_default();
                        if let Ok(store) = live.store.lock() {
                            let _ = crate::docs::apply(
                                &store,
                                payload["uid"].as_str().unwrap_or_default(),
                                payload["chat_id"].as_str().unwrap_or_default(),
                                payload["title"].as_str().unwrap_or_default(),
                                &update,
                                now,
                            );
                        }
                    }
                    if name == "peer://doc_sync" {
                        // A member of a chat this machine hosts lacks its doc edits: the chat's docs go out whole below.
                        if let Ok(store) = live.store.lock() {
                            let _ = crate::docs::resend_chat(
                                &store,
                                payload["chat_id"].as_str().unwrap_or_default(),
                            );
                        }
                    }
                    if name == "peer://message" {
                        // Share-thread S3: a member's line in a shared thread's chat is kept in the thread itself, so
                        // the owner reads it where they work; the open thread draws it at once.
                        let (chat, from) = (
                            payload["chat_id"].as_str().unwrap_or_default(),
                            payload["from"].as_str().unwrap_or_default(),
                        );
                        let author = peers
                            .with_quiet(|m| Ok(m.shared_line_author(chat, from)))
                            .ok()
                            .flatten();
                        if let (Some(who), Some(seq)) = (author, payload["host_seq"].as_u64()) {
                            let text = payload["text"].as_str().unwrap_or_default();
                            let kept =
                                live.store.lock().ok().and_then(|s| {
                                    keep_shared_line(&s, chat, seq, from, &who, text)
                                });
                            if let Some((thread, before, id)) = kept {
                                live.thread_tools_changed(thread, before, id);
                            }
                        }
                    }
                    if name == "peers://device_line" {
                        let kept = live
                            .store
                            .lock()
                            .ok()
                            .and_then(|s| keep_device_line(&s, &payload));
                        if let Some((thread, before, id)) = kept {
                            live.thread_tools_changed(thread, before, id);
                        }
                    }
                    if wakes_alwayson(&name) {
                        live.notify_alwayson();
                    }
                    if let Some(payload) = on_device_event(&live, &peers, &name, &payload) {
                        let _ = live.events.send(&name, payload);
                    }
                }
                // Another computer asked this one to update: the app's own updater takes it from here.
                if let Some(version) = peers.connect.take_update() {
                    let _ = live
                        .events
                        .send("connect://update", json!({ "version": version }));
                }
                // Shared docs edited while their chat was not live go out whole once it is (#1677).
                let unsent = live
                    .store
                    .lock()
                    .ok()
                    .and_then(|s| s.docs_unsent().ok())
                    .unwrap_or_default();
                for d in unsent {
                    let Ok(update) = live
                        .store
                        .lock()
                        .map_err(|e| e.to_string())
                        .and_then(|s| crate::docs::full_update(&s, &d.uid))
                    else {
                        continue;
                    };
                    if peers
                        .with_quiet(|m| m.doc_update(&d.chat, &d.uid, &d.title, &update, now))
                        .is_ok()
                    {
                        if let Ok(s) = live.store.lock() {
                            let _ = s.doc_unsent(&d.uid, false);
                        }
                    }
                }
                // Team notes a `memory_write` queued while its chat was not live go out on the chat's session;
                // a chat that still cannot take them keeps them for the next round. `notes_waiting` bounds the
                // wait below so a note the sentinel missed still retries.
                let mut notes_waiting = false;
                if let Ok((chats, me)) =
                    peers.with_quiet(|m| Ok((m.note_chats(), m.me.person_id.clone())))
                {
                    for chat in chats {
                        // A failed read counts as waiting: the bounded retry below covers it rather
                        // than parking on notes nobody saw.
                        let pending = live.store.lock().ok().map(|s| s.mem_team_pending(&chat));
                        notes_waiting |= !matches!(&pending, Some(Ok(p)) if p.is_empty());
                        let pending = pending.and_then(|r| r.ok()).unwrap_or_default();
                        for (id, topic, text) in pending {
                            let sent = peers
                                .with_quiet(|m| {
                                    m.team_note(&chat, &format!("tn:{me}:{id}"), &topic, &text, now)
                                })
                                .is_ok();
                            if !sent {
                                break;
                            }
                            if let Ok(s) = live.store.lock() {
                                let _ = s.mem_team_sent(id);
                            }
                        }
                    }
                }
                // A linked computer's answers to approvals of runs it started here, checked by the glue.
                if !answers.is_empty() {
                    if let Some(app) = live.api() {
                        for (id, allow) in answers {
                            let d = if allow {
                                sequence_core::approval::Decision::Allow
                            } else {
                                sequence_core::approval::Decision::Deny
                            };
                            app.hub.respond(&id, d);
                        }
                    }
                }
                for r in runs {
                    start_run(&live, peers.clone(), r);
                }
                for (chat, dir, fetch) in git {
                    let peers = peers.clone();
                    std::thread::spawn(move || {
                        let g = super::git::SystemGit;
                        let fetched = fetch.then(|| {
                            super::git::Git::run(&g, &dir, &seq_peer::workspace::FETCH_ARGS)
                                .map(|(ok, _)| ok)
                                .unwrap_or(false)
                        });
                        let state = super::git::read_status(&g, &dir).ok();
                        let _ = peers.with(|m| {
                            m.git_done(&chat, fetched, state, now_ms());
                            Ok(())
                        });
                    });
                }
                passes.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
                if stop.load(std::sync::atomic::Ordering::SeqCst) {
                    return;
                }
                const FALLBACK: Duration = Duration::from_secs(2);
                const OUTBOX_RETRY: Duration = Duration::from_secs(30);
                // Deadlines are wall-clock milliseconds turned into a sleep: a clock jump during the
                // sleep would strand them, so recompute at least once a minute while any is pending.
                const DEADLINE_RECONCILE: Duration = Duration::from_secs(60);
                let next_at = [
                    deadline,
                    mover.next_deadline(&peers, now),
                    seen_next_deadline(&seen, &links),
                ]
                .into_iter()
                .flatten()
                .min();
                let timeout = match (next_at, bridge_failed || outbox_watch_failed) {
                    (Some(at), true) => Some(deadline_wait(at, clock.now_ms()).min(FALLBACK)),
                    (Some(at), false) => {
                        Some(deadline_wait(at, clock.now_ms()).min(DEADLINE_RECONCILE))
                    }
                    (None, true) => Some(FALLBACK),
                    (None, false) => None,
                };
                let timeout = if notes_waiting {
                    Some(timeout.map_or(OUTBOX_RETRY, |t| t.min(OUTBOX_RETRY)))
                } else {
                    timeout
                };
                clock.wait(&wake, observed, timeout);
            }
        })
        .ok()
}

/// How long the pump sleeps for a deadline at `at` (Unix ms) when it is `now`: a deadline still past after the pass
/// that was due for it waits the floor ([`crate::services::PAST_DUE_FLOOR_MS`]), never a 1 ms spin.
fn deadline_wait(at: i64, now: i64) -> Duration {
    let left = at.saturating_sub(now);
    let ms = if left > 0 {
        left
    } else {
        crate::services::PAST_DUE_FLOOR_MS
    };
    Duration::from_millis(ms as u64)
}

/// What a linked computer's events mean here (17d): a run asked of it shows in its side thread and ends it; a new link
/// from the laptop's side becomes an AI teammate.
pub(crate) fn on_device_event(
    live: &Arc<crate::live::Live>,
    peers: &Peers,
    name: &str,
    v: &Value,
) -> Option<Value> {
    let Some(app) = live.api() else {
        return (name != "peers://device_done").then(|| v.clone());
    };
    match name {
        "peers://device_run" => {
            if let (Some(live), Some(t)) = (app.live.get(), v["thread_id"].as_i64()) {
                for ev in v["events"].as_array().into_iter().flatten() {
                    // Do not show the child as finished until its terminal event and status commit in the core Store.
                    if !remote_event_is_nonterminal(ev) {
                        continue;
                    }
                    // A runner's short approval id can also name a local card. Match Home on the thread.
                    if matches!(ev["type"].as_str(), Some("approval" | "approval_resolved")) {
                        let (Some(chat), Some(run), Some(id)) =
                            (v["chat_id"].as_str(), v["run"].as_str(), ev["id"].as_str())
                        else {
                            continue;
                        };
                        let mut event = ev.clone();
                        event["id"] = Value::String(super::devices::device_ask_id(chat, run, id));
                        live.remote_event(t, &event);
                    } else if v["task_id"].is_string() {
                        // Only delegated children stream here. A continuation already has the
                        // owner's watch, which reconciles its deltas with synced message UIDs.
                        live.remote_event(t, ev);
                    }
                }
            }
        }
        "peers://device_done" => {
            // A direct continuation has no child to settle. Its history comes from the owner.
            if v["thread_id"].is_i64() && v["task_id"].is_null() {
                let (chat, run) = (v["chat_id"].as_str()?, v["run"].as_str()?);
                let outcome: PeerOutcome = serde_json::from_value(v["outcome"].clone()).ok()?;
                peers
                    .with(|m| {
                        m.device_receipt_committed_typed(
                            chat,
                            run,
                            None,
                            outcome.kind == PeerOutcomeKind::Finished,
                            outcome.kind != PeerOutcomeKind::Unknown,
                            Some(&outcome),
                        )
                    })
                    .ok()?;
                return Some(v.clone());
            }
            if let (Some(live), Some(task), Some(peer), Some(chat), Some(run), Some(message)) = (
                app.live.get(),
                v["task_id"].as_str(),
                v["peer_key"].as_str(),
                v["chat_id"].as_str(),
                v["run"].as_str(),
                v["message_id"].as_str(),
            ) {
                let outcome = typed_peer_outcome(&v["outcome"]);
                let Some(outcome) = outcome else {
                    let why = "The peer ended without a verified typed outcome. The prompt may still run, so this child result is unresolved.";
                    // Resolve the current-process waiter as an explicit local failure. This never claims that the remote
                    // work stopped or succeeded; if the Store write fails, fail_remote still releases the waiter and
                    // leaves restart recovery to mark the durable task unknown.
                    let _ = live.fail_remote(task, why);
                    if let Err(e) = peers.with(|m| m.device_receipt_unconfirmed(chat, run, task)) {
                        eprintln!("could not record unverified linked-computer result: {e}");
                        return None;
                    }
                    let mut unverified = v.clone();
                    unverified["ok"] = json!(false);
                    unverified["authoritative"] = json!(false);
                    unverified["unknown"] = json!(true);
                    unverified["text"] = json!("The peer did not provide a verified terminal outcome; status remains unknown.");
                    return Some(unverified);
                };
                let ok = outcome.kind == PeerOutcomeKind::Finished;
                let authoritative = true;
                match live.end_remote(
                    task,
                    peer,
                    chat,
                    run,
                    message,
                    v["thread_id"].as_i64(),
                    &outcome,
                    v["text"].as_str().unwrap_or_default(),
                ) {
                    Ok(true) => {
                        if let Err(e) = peers.with(|m| {
                            m.device_receipt_committed_typed(
                                chat,
                                run,
                                Some(task),
                                ok,
                                authoritative,
                                Some(&outcome),
                            )
                        }) {
                            eprintln!("could not acknowledge linked-computer receipt: {e}");
                            if let Some(thread) = v["thread_id"].as_i64() {
                                live.remote_event(thread, &json!(sequence_core::AgentEvent::Error {
                                    message: format!("The remote result is saved, but its People status could not be saved: {e}"),
                                }));
                            }
                            return None;
                        }
                        return Some(v.clone());
                    }
                    Ok(false) => {
                        if let Err(e) =
                            peers.with(|m| m.device_receipt_unconfirmed(chat, run, task))
                        {
                            eprintln!("could not record unconfirmed linked-computer result: {e}");
                            if let Some(thread) = v["thread_id"].as_i64() {
                                live.remote_event(
                                    thread,
                                    &json!(sequence_core::AgentEvent::Error {
                                        message: format!(
                                            "The unconfirmed result could not be saved: {e}"
                                        ),
                                    }),
                                );
                            }
                            return None;
                        }
                        let mut unconfirmed = v.clone();
                        unconfirmed["ok"] = json!(false);
                        unconfirmed["authoritative"] = json!(false);
                        unconfirmed["unknown"] = json!(true);
                        unconfirmed["text"] =
                            json!("The remote result was not attached; this task remains unknown.");
                        return Some(unconfirmed);
                    }
                    Err(_) => return None,
                }
            }
            return None;
        }
        "peer://read_want" => {
            // A granted remote read: only this store-owning layer builds the answer; the session layer routes it
            // back. The want itself never surfaces.
            let want = serde_json::from_value::<ReadWant>(v["want"].clone()).ok();
            let to = v["to"].as_str().and_then(KeyId::from_hex);
            if let (Some(chat), Some(to), Some(want)) = (v["chat_id"].as_str(), to, want) {
                if !peers
                    .with(|m| Ok(m.read_may_answer(&to, &want)))
                    .unwrap_or(false)
                {
                    return None;
                }
                let reply = answer_read(&app.store.lock().unwrap(), &live.home, &want);
                let _ = peers.with(|m| {
                    m.send_read_reply(chat, &to, reply, now_ms());
                    Ok(())
                });
            }
            return None;
        }
        _ => {}
    }
    Some(v.clone())
}

fn typed_peer_outcome(value: &Value) -> Option<PeerOutcome> {
    serde_json::from_value::<PeerOutcome>(value.clone())
        .ok()
        .filter(|outcome| outcome.kind != PeerOutcomeKind::Unknown)
}

fn remote_event_is_nonterminal(event: &Value) -> bool {
    !matches!(event["type"].as_str(), Some("done" | "exit"))
}

/// Where a Pilot placed Auto runs this turn (item 4): `local`, or `device:<key>` of the linked computer
/// [`Machine::auto_route_with`] picks among this computer (its CLIs, `Live::detected`) and the linked computers that
/// said what they run. The provider is the CLI its model runs on. No computer qualifies: refused, never run here on a
/// guess. Without peer chats only this computer is a candidate.
pub fn auto_place(
    live: &Arc<crate::live::Live>,
    t: &sequence_core::teammates::Teammate,
    project: Option<&str>,
) -> R<String> {
    use crate::peers::devices::{select_target_machine, AutoRouteRequest, MachineCandidate};
    let req = AutoRouteRequest {
        provider: sequence_core::providers::agent_for(&t.agent, t.model.as_deref()),
        repo: project.map(String::from),
        min_ram_mb: None,
    };
    let local = seq_clis::capabilities::capabilities_from_detected(&live.detected(), project);
    let choice = match live.peers.get() {
        Some(p) => p.with(|m| m.auto_route_with(&req, local).map_err(|e| e.to_string()))?,
        None => {
            let here = MachineCandidate {
                key: "local".into(),
                name: String::new(),
                is_local: true,
                online: true,
                capabilities: local,
                active_slots: 0,
            };
            select_target_machine(&req, &[here]).map_err(|e| e.to_string())?
        }
    };
    Ok(match choice.is_local {
        true => sequence_core::sandboxes::LOCAL.into(),
        false => format!("device:{}", choice.key),
    })
}

/// A Pilot's place as its turn uses it: [`auto_place`] for `auto`, anything else as `Store::pilot_place` said.
pub fn resolve_place(
    live: &Arc<crate::live::Live>,
    t: &sequence_core::teammates::Teammate,
    place: String,
    project: Option<&str>,
) -> R<String> {
    match place == sequence_core::sandboxes::AUTO {
        true => auto_place(live, t, project),
        false => Ok(place),
    }
}

/// Ask a teammate on a linked computer (17d): a side thread here, the prompt into the link's chat with `mode`, the run
/// there. Refused before anything is made when the link is gone.
pub fn ask_device(
    live: &Arc<crate::live::Live>,
    parent: i64,
    t: &sequence_core::teammates::Teammate,
    prompt: &str,
    mode: Mode,
) -> R<(i64, String)> {
    ask_device_with(live, parent, t, prompt, mode, None, None)
}

/// What an ask to a linked computer sends: the turn's own pick when it names a model; else the default-model order on
/// this computer, where the label is, so the computer that runs never picks its own: thread `parent`'s pick, the
/// Pilot's own, Settings' default for the provider (the thread's workspace, then Main), the provider's first listed.
pub(crate) fn device_pick(
    s: &sequence_core::Store,
    parent: i64,
    t: &sequence_core::teammates::Teammate,
    pick: Option<&crate::peers::devices::DevicePick>,
) -> Option<crate::peers::devices::DevicePick> {
    use sequence_core::groupchat::{default_model, settings_model, MemberModel, ModelAsk, Pinned};
    if let Some(p) = pick.filter(|p| p.model.is_some()) {
        return Some(p.clone());
    }
    let provider = pick.map_or(t.agent.as_str(), |p| p.provider.as_str());
    // The thread's own pick for this agent: a model, or "Agent default" (`turn_clear_model` keeps the agent with no
    // model), which is the agent's first listed and never Settings' or the Pilot's.
    let picked = (s.turn_next_get(parent).ok()).filter(|n| n.agent.as_deref() == Some(provider));
    let pinned = match picked {
        Some(n) => match n.model {
            Some(model) => Pinned::Model(MemberModel {
                model,
                effort: n.effort,
            }),
            None => Pinned::AgentDefault,
        },
        None => Pinned::None,
    };
    let pilot = (t.model.clone().filter(|_| provider == t.agent)).map(|model| MemberModel {
        model,
        effort: t.effort.clone(),
    });
    let ask = ModelAsk {
        agent: Some(provider),
        pinned,
        pilot,
        settings: settings_model(s, Some(parent)),
        kept: None,
        added: &[],
        shown: true,
    };
    let (provider, m) = default_model(&ask, sequence_core::providers::registry())?;
    Some(crate::peers::devices::DevicePick {
        provider,
        model: Some(m.model),
        effort: m.effort,
    })
}

/// [`ask_device`] with the agent, model and effort the person picked for the turn: that computer's agent for
/// the picked provider runs it with that model, in that computer's own work folder ([`device_pick`]).
pub fn ask_device_with(
    live: &Arc<crate::live::Live>,
    parent: i64,
    t: &sequence_core::teammates::Teammate,
    prompt: &str,
    mode: Mode,
    pick: Option<&crate::peers::devices::DevicePick>,
    depth: Option<u32>,
) -> R<(i64, String)> {
    let d = t.device.as_ref().ok_or("that teammate runs here")?;
    let pick = device_pick(
        &*live.store.lock().map_err(|e| e.to_string())?,
        parent,
        t,
        pick,
    );
    ask_target(
        live,
        parent,
        d,
        &t.agent,
        Some(t),
        prompt,
        mode,
        pick.as_ref(),
        depth,
    )
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn ask_pilot_on(
    live: &Arc<crate::live::Live>,
    parent: i64,
    device: &sequence_core::teammates::Device,
    t: &sequence_core::teammates::Teammate,
    prompt: &str,
    mode: Mode,
    direct: Option<&sequence_core::teammates::Teammate>,
    depth: Option<u32>,
) -> R<(i64, String)> {
    use sequence_core::pilots::Permission;
    if t.device.is_some() {
        return ask_device_with(
            live,
            parent,
            t,
            prompt,
            crate::live::setup_mode(mode, t.approval),
            None,
            depth,
        );
    }
    let limit = t
        .pilot
        .permission
        .map(Permission::mode)
        .or(t.approval)
        .unwrap_or(Mode::Auto);
    let mode = seq_peer::roster::stricter(mode, limit);
    let effective = direct.unwrap_or(t);
    let pick = super::devices::DevicePick {
        provider: effective.agent.clone(),
        model: effective.model.clone(),
        effort: effective.effort.clone(),
    };
    let pick = device_pick(
        &*live.store.lock().map_err(|e| e.to_string())?,
        parent,
        t,
        Some(&pick),
    );
    ask_target(
        live,
        parent,
        device,
        &effective.agent,
        Some(t),
        prompt,
        mode,
        pick.as_ref(),
        depth,
    )
}

/// The signed machine request has no field for a provider's permission preset.
pub(crate) fn machine_mode(agent: &str, picked: Option<&str>) -> R<()> {
    if let Some(mode) = picked {
        if !seq_providers::modes::provider_modes(agent).is_some_and(|m| m.default == mode) {
            return Err(format!("Linked computers cannot enforce the {mode} permission mode. Run locally or choose the default mode."));
        }
    }
    Ok(())
}

pub(crate) fn ask_machine(
    live: &Arc<crate::live::Live>,
    parent: i64,
    device: &sequence_core::teammates::Device,
    prompt: &str,
    mode: Mode,
    pick: super::devices::DevicePick,
    depth: Option<u32>,
) -> R<(i64, String)> {
    ask_target(
        live,
        parent,
        device,
        &pick.provider,
        None,
        prompt,
        mode,
        Some(&pick),
        depth,
    )
}

#[allow(clippy::too_many_arguments)]
fn ask_target(
    live: &Arc<crate::live::Live>,
    parent: i64,
    d: &sequence_core::teammates::Device,
    agent: &str,
    mate: Option<&sequence_core::teammates::Teammate>,
    prompt: &str,
    mode: Mode,
    pick: Option<&super::devices::DevicePick>,
    depth: Option<u32>,
) -> R<(i64, String)> {
    // Neither direct nor routed requests can carry a read-only seat or custom approval words.
    use sequence_core::pilots::Permission;
    if let Some(t) = mate {
        if t.pilot.permission == Some(Permission::ReadOnly)
            || (t.pilot.permission != Some(Permission::FullAutonomy)
                && !t.pilot.ask_before.is_empty())
        {
            return Err("This Pilot's restrictions require a local run.".into());
        }
    }
    // Settings, Devices: a linked computer switched off gets no asks (T3 Code's per-environment switch); nothing is made
    // here and nothing is sent. The link, the circle and memory sync stay.
    if sequence_core::settings::device_off(&live.store.lock().unwrap(), &d.key) {
        let name = if d.name.trim().is_empty() {
            agent
        } else {
            d.name.as_str()
        };
        return Err(sequence_core::settings::device_off_line(name));
    }
    let peers: Peers = live
        .peers
        .get()
        .cloned()
        .ok_or("Peer chats are not running on this computer.")?;
    let linked = peers.with(|m| Ok(m.is_linked(&d.key))).unwrap_or(false);
    if !linked {
        return Err(format!("{} is unlinked.", d.name));
    }
    use super::devices::DeviceTarget;
    let (project, place) = {
        let s = live.store.lock().map_err(crate::e)?;
        let thread = s
            .thread(parent)
            .map_err(crate::e)?
            .ok_or("That thread is gone.")?;
        if mate.is_none_or(|t| t.device.is_some()) {
            let provider = pick.map_or(agent, |p| &p.provider);
            if let Some((_, mode)) = s
                .thread_permission_mode(parent)
                .filter(|(p, _)| p == provider)
            {
                machine_mode(provider, Some(&mode))?;
            }
        }
        (
            thread.project,
            super::devices::device_place_of(&s, parent, &d.key)?,
        )
    };
    let portable = if let Some(t) = mate.filter(|t| t.device.is_none()) {
        let s = live.store.lock().map_err(|e| e.to_string())?;
        let mut current = s
            .teammate(&t.id)
            .map_err(|e| e.to_string())?
            .filter(|current| current == t)
            .ok_or("The Pilot changed. Try again.")?;
        sequence_core::pilots::may_start(&current)?;
        crate::home::pilot_cap(&s, Some(&live.data), &current.id)?;
        if current.pilot_uid.is_none() {
            sequence_core::teammates::ensure_pilot_uid(&mut current);
            s.put_teammate(&current).map_err(|e| e.to_string())?;
        }
        let pilot = super::devices::DevicePilot::from_teammate_and_store(
            &s,
            &current,
            project.as_deref(),
            Some(parent),
        );
        Some(pilot)
    } else {
        None
    };
    let target = portable.as_ref().map_or(DeviceTarget::Machine(depth), |p| {
        DeviceTarget::Pilot(p, depth)
    });
    let (tid, task) = live.open_remote_target(parent, agent, mate, Some(&d.name), prompt, pick)?;
    if let (DeviceTarget::Machine(None), Some(pick)) = (target, pick) {
        live.mark_machine_pick(&task, pick);
    }
    let sent = peers.with(|m| {
        let sent = m.device_ask_routed(
            &d.key,
            agent,
            prompt,
            mode,
            Some((tid, task.clone())),
            project,
            pick,
            place,
            target,
            now_ms(),
        )?;
        if let (Some(peer), Some(chat), Some(run), Some(message)) = (
            Some(d.key.as_str()), sent["chat_id"].as_str(), sent["run"].as_str(), sent["id"].as_str(),
        ) {
            if let Err(e) = live.bind_remote_task(&task, peer, chat, run, message) {
                live.remote_event(tid, &json!(sequence_core::AgentEvent::Error {
                    message: format!("The linked-computer task was queued, but its restart binding could not be saved: {e}"),
                }));
            }
        }
        Ok(sent)
    });
    if let Err(e) = sent {
        let why = if e == "unlinked" {
            format!("{} is unlinked.", d.name)
        } else {
            e
        };
        live.fail_remote(&task, &why);
        return Err(why);
    }
    Ok((tid, task))
}

/// Share-thread S3: keep person `from`'s line `host_seq` of thread chat `chat` (`n<id>`) in thread `<id>`, under
/// their name as a person member of the thread's chat. Each line once: a replayed log writes nothing twice. The
/// thread, its last row before and the new row; None for a chat that is not a thread's, or a line already kept.
pub fn keep_shared_line(
    s: &sequence_core::Store,
    chat: &str,
    host_seq: u64,
    from: &str,
    name: &str,
    text: &str,
) -> Option<(i64, i64, i64)> {
    use sequence_core::group::ChatMember;
    // Never "me", the store's word for the owner (`seq_peer::peer_person_id`).
    let from = seq_peer::peer_person_id(from);
    let from = from.as_str();
    let thread = s
        .shared_thread(chat)
        .ok()?
        .or_else(|| chat.strip_prefix('n')?.parse::<i64>().ok())?;
    let local = sequence_core::groupchat::chat_id_of(thread);
    s.thread(thread).ok().flatten()?;
    let mark = format!("share:kept:{chat}");
    let last = s
        .kv(&mark)
        .ok()
        .flatten()
        .and_then(|v| v.parse::<u64>().ok());
    if text.trim().is_empty() || last.is_some_and(|l| host_seq <= l) {
        return None;
    }
    let members = s.chat_members(&local).ok()?;
    if !members.iter().any(|m| m.id == from) {
        s.add_chat_member(&local, &ChatMember::person(from, name))
            .ok()?;
    }
    let before = s.thread_max_id(thread).ok()?;
    let id = s
        .add_message_by(thread, "user", "text", text, Some(from))
        .ok()?;
    let _ = s.set_kv(&mark, &host_seq.to_string());
    let _ = s.set_kv(&kept_key(thread, from), &id.to_string());
    // The owner's resume is over once a friend has spoken: it would send the newest prompt, theirs, as the owner's.
    let _ = s.turn_resume_at(thread, None);
    Some((thread, before, id))
}

/// A linked computer's own turn, from `peers://device_line`: its person's line (`role` user, `host_seq`) or its run's
/// reply (`role` agent, `run`), kept in the thread here that asked it last (the side thread's parent: the thread pinned
/// to that computer). Each once: a replayed log or stream writes nothing twice. The thread, its last row before and
/// the new row; None with no asking thread here.
pub fn keep_device_line(s: &sequence_core::Store, v: &Value) -> Option<(i64, i64, i64)> {
    let chat = v["chat_id"].as_str()?;
    let asked = s.thread(v["thread_id"].as_i64()?).ok().flatten()?;
    let thread = asked.parent_id.unwrap_or(asked.id);
    // A synced copy gets the owner's rows with their original message IDs.
    if s.thread_owner(thread).ok()?.is_some() {
        return None;
    }
    let text = v["text"].as_str().unwrap_or_default().trim();
    let (role, mark, value) = match v["role"].as_str()? {
        "user" => {
            let seq = v["host_seq"].as_u64()?;
            let mark = format!("device:kept:{chat}");
            let last = s
                .kv(&mark)
                .ok()
                .flatten()
                .and_then(|l| l.parse::<u64>().ok());
            if last.is_some_and(|l| seq <= l) {
                return None;
            }
            ("user", mark, seq.to_string())
        }
        "agent" => {
            let mark = format!("device:reply:{chat}:{}", v["run"].as_str()?);
            if s.kv(&mark).ok().flatten().is_some() {
                return None;
            }
            ("agent", mark, "1".to_string())
        }
        _ => return None,
    };
    if text.is_empty() {
        return None;
    }
    let before = s.thread_max_id(thread).ok()?;
    let id = s.add_message(thread, role, "text", text).ok()?;
    let _ = s.set_kv(&mark, &value);
    Some((thread, before, id))
}

fn kept_key(thread: i64, from: &str) -> String {
    format!("share:line:{thread}:{from}")
}

/// The line `who` last said in shared thread `thread`, once: a guest's prompt that runs in the thread is that line,
/// so the turn binds it instead of storing the prompt a second time.
pub(crate) fn take_kept_line(s: &sequence_core::Store, thread: i64, who: &str) -> Option<i64> {
    let key = kept_key(thread, who);
    let id = s.kv(&key).ok().flatten()?.parse().ok()?;
    let _ = s.delete_kv(&key);
    Some(id)
}

/// The owner's own thread, when a guest's prompt comes in its chat (`n<id>`): the guest's turn runs there, as the
/// owner's, whichever agent or Pilot it calls, so everyone reads one conversation (T3 Code's guests) and any ask is the
/// owner's normal approval card in that thread (a guest's Pilot must not ask on a member thread nobody opens). A
/// member thread or a chat that is not a thread keeps its own member thread.
pub(crate) fn guest_thread(s: &sequence_core::Store, chat: &str) -> Option<i64> {
    let id = chat.strip_prefix('n')?.parse::<i64>().ok()?;
    let t = s.thread(id).ok().flatten()?;
    (t.kind != "member").then_some(id)
}

/// The peer chats and the chat the owner's own turn in `thread_id` streams to ([`Machine::tap_chat`]): the thread is
/// shared.
pub(crate) fn shared_chat(app: &Api, thread_id: i64) -> Option<(Peers, String)> {
    let peers = app.peers().ok().filter(|p| p.running())?;
    let bound = app.store.lock().ok()?.shared_session_for(thread_id).ok()?;
    // Coding guests read the same stored text as the desktop, including output before admission.
    // Never also publish it through the channel stream.
    if bound.as_deref().is_some_and(|id| id.starts_with("r:s")) {
        return None;
    }
    let chat = peers
        .with_quiet(|m| {
            Ok(match bound {
                Some(chat) => m.has_chat(&chat).then_some(chat),
                None => m.tap_chat(thread_id),
            })
        })
        .ok()??;
    Some((peers, chat))
}

/// Forwards a plain human message posted by the owner in a shared thread (`n<id>`) to its peer
/// chat as channel talk so invited members see it even when no agent runs. Returns `Ok(false)`
/// when the thread is not shared or peer chats are not running.
pub fn share_human_message(app: &Api, thread_id: i64, text: &str) -> Result<bool, String> {
    {
        let store = app.store.lock().unwrap_or_else(|e| e.into_inner());
        store
            .log_owner_thread_message(thread_id, text)
            .map_err(|e| e.to_string())?;
    }
    let Some((peers, chat)) = shared_chat(app, thread_id) else {
        return Ok(false);
    };
    peer_send(
        &peers,
        chat,
        text.to_string(),
        None,
        Some(json!({ "type": "channel" })),
    )?;
    Ok(true)
}

/// Share-thread S2 (plan 4.1): one run at a time in a shared chat's folder, so two agents never write it at once.
/// A peer's run and the owner's own turn on a shared thread both take the folder's turn and hold it until the run
/// ends (the guard is dropped then, or when the run never starts). Runs in different folders do not wait on each
/// other.
pub(crate) async fn folder_turn(folder: &Path) -> tokio::sync::OwnedMutexGuard<()> {
    use std::collections::HashMap;
    use std::path::PathBuf;
    static TURNS: std::sync::LazyLock<Mutex<HashMap<PathBuf, Arc<tokio::sync::Mutex<()>>>>> =
        std::sync::LazyLock::new(Default::default);
    let key = std::fs::canonicalize(folder).unwrap_or_else(|_| folder.to_path_buf());
    let turn = TURNS.lock().unwrap().entry(key).or_default().clone();
    turn.lock_owned().await
}

/// Share-thread S2 (plan 4.2): the owner's own turn on a thread this computer hosts as a chat (`n<id>`) is copied
/// into the chat's stream as it runs, so members watch it live. The turn runs exactly as before: the tap only copies
/// events. The chat's run opens at the turn's first event (a turn that never emits shows members nothing), and a
/// thread that is not shared, or peer chats that are not running, leave `emit` as it is.
pub(crate) fn share_tap(
    app: &Api,
    thread_id: i64,
    agent: &str,
    turn: &str,
    prompt: &str,
    emit: crate::Emit,
) -> crate::Emit {
    let Some((peers, chat)) = shared_chat(app, thread_id) else {
        return emit;
    };
    let protection = app.live.get().map(|live| live.account_protection(agent));
    let (agent, turn, prompt) = (agent.to_string(), turn.to_string(), prompt.to_string());
    // None until the first event; then the chat's run id, or None for a turn the chat cannot carry.
    let run = Arc::new(Mutex::new(None::<Option<String>>));
    Arc::new(move |ev| {
        let mut opened = run.lock().unwrap();
        if opened.is_none() {
            let started = peers
                .with(|m| {
                    let started = m.own_run_started(&chat, &agent, &turn, &prompt, now_ms());
                    if let (Some(id), Some((paths, ids))) = (&started, &protection) {
                        m.protect_run_accounts(&chat, id, paths, ids);
                    }
                    Ok(started)
                })
                .ok()
                .flatten();
            *opened = Some(started);
        }
        if let Some(Some(id)) = opened.as_ref() {
            let copy = ev.clone();
            let _ = peers.with(|m| {
                m.run_event(&chat, id, copy, now_ms());
                Ok(())
            });
        }
        drop(opened);
        emit(ev)
    })
}

/// The owner chooses the project. Never recover it from a sender's placement or from the device default.
fn reply_project(s: &sequence_core::Store, id: i64, home: Option<&Path>) -> R<std::path::PathBuf> {
    let why = "The original project folder is unavailable.";
    if s.thread_worktree(id).map_err(crate::e)?.is_some() {
        return Err("Continue this worktree thread on its own computer.".into());
    }
    let project = s
        .thread(id)
        .map_err(crate::e)?
        .and_then(|t| t.project)
        .ok_or(why)?;
    let path = Path::new(&project);
    let real = super::devices::vet_work_folder(path, home)?;
    if real != path
        || sequence_core::envapi::thread::display_folder(&real).is_none()
        || s.synced_thread_project(id)? != Some(sequence_core::memlayers::project_key(&project))
    {
        return Err(why.into());
    }
    Ok(real)
}

fn reply_target(
    peers: &Peers,
    store: &Mutex<sequence_core::Store>,
    req: &RunRequest,
    env: &seq_peer::PilotEnvelope,
    provider: &str,
) -> R<(i64, std::path::PathBuf)> {
    let from = req.prompt.from_key;
    let (local, home) = peers.with_quiet(|m| {
        m.check_device_offer(&req.chat_id, &from, provider)?;
        if env.model.starts_with("@thread:") && !m.dev.agents.iter().any(|a| a.2 == provider) {
            return Err(format!("This computer does not offer {provider}."));
        }
        if m.device_of_chat(&req.chat_id) != Some(from)
            || !m.social.circle().is_some_and(|c| c.is_member(&from))
        {
            return Err("Only your linked computer can continue this thread.".into());
        }
        Ok((m.key().to_hex(), m.home.clone()))
    })?;
    let gone = "The original thread is unavailable.";
    let uid = req
        .place
        .thread
        .as_deref()
        .filter(|uid| Some(*uid) == env.origin_thread_uid.as_deref())
        .ok_or(gone)?;
    let s = store.lock().map_err(crate::e)?;
    let id = s.thread_with_uid(uid)?.ok_or(gone)?;
    let t = s.thread(id).map_err(crate::e)?.ok_or(gone)?;
    if s.thread_uid(id)?.as_deref() != Some(uid)
        || !crate::v2_bridge::defaults::local_coding_thread(&s, id, Some(&local))?
        || t.kind != "chat"
        || s.imported_key(id).map_err(crate::e)?.is_some()
        || env.provider != provider
        || req.pilot.is_some()
        || req.place.folder.is_some()
        || env.work_folder.is_some()
    {
        return Err(gone.into());
    }
    Ok((id, reply_project(&s, id, home.as_deref())?))
}

/// The store thread a peer prompt runs in here: the owner's own thread for a guest's prompt in a shared thread's chat;
/// for a linked computer's thread, a thread of its own here named as it is there (`place.thread`), so each of the
/// person's threads keeps its own conversation and session; else the chat agent's thread. Made once (in `folder`, with
/// `provider`); a new thread for a linked computer's asking thread only while it has room
/// ([`super::machine::MAX_ASKED_THREADS`] open here), else the words why not.
pub(crate) fn run_thread(
    peers: &Peers,
    store: &Mutex<sequence_core::Store>,
    req: &RunRequest,
    provider: &str,
    folder: &Path,
) -> Result<i64, String> {
    let (chat, agent) = (req.chat_id.as_str(), req.prompt.agent.as_str());
    let asked = req.place.thread.as_deref();
    if let Some(env) = req.continuation() {
        let (id, expected) = reply_target(peers, store, req, env, provider)?;
        if expected != folder {
            return Err("The original project folder is unavailable.".into());
        }
        return Ok(id);
    }
    // Queued and restored requests can outlive the offer the sender saw.
    peers.with_quiet(|m| m.check_device_offer(chat, &req.prompt.from_key, provider))?;
    if let Some(t) = store.lock().ok().and_then(|s| guest_thread(&s, chat)) {
        return Ok(t);
    }
    // A wire thread id cannot contain '/', so a bare machine ask cannot name this Pilot's session.
    let pilot_thread;
    let asked = match req.envelope.as_ref().filter(|e| e.route.is_pilot()) {
        Some(env) => {
            let uid = env
                .pilot_id
                .as_deref()
                .ok_or("The linked Pilot is missing its identity.")?;
            pilot_thread = format!("pilot/{uid}/{}", asked.unwrap_or_default());
            Some(pilot_thread.as_str())
        }
        None => asked,
    };
    // The threads that computer opened here as they are now: one deleted here is forgotten (its place back, and a new
    // thread if its asking thread asks again), and one archived here gives its place back.
    let mut shut = std::collections::BTreeSet::new();
    if asked.is_some() {
        let mine = peers.with(|m| m.asked_threads(chat))?;
        let mut gone = std::collections::BTreeSet::new();
        {
            let s = store.lock().unwrap();
            for (key, t) in mine {
                match s.thread(t).map_err(|e| e.to_string())? {
                    None => gone.insert((key, t)),
                    Some(row) if row.archived => shut.insert(t),
                    Some(_) => false,
                };
            }
        }
        if !gone.is_empty() {
            peers.with(|m| m.forget_asked_threads(chat, &gone))?;
        }
    }
    if let Some(t) = peers.with(|m| m.thread_asked(chat, agent, asked))? {
        return Ok(t);
    }
    // A thread it asks from that is new here: only while that computer has room for one more.
    if asked.is_some() {
        peers.with(|m| m.asked_thread_room(chat, &shut))?;
    }
    let title = match (asked, req.place.title.as_deref()) {
        (Some(_), Some(title)) => title.to_string(),
        _ => {
            let chat_title = (peers.with(|m| Ok(m.chat_meta_title(chat)))).unwrap_or_default();
            format!("{chat_title} (peer chat)")
        }
    };
    let folder = folder.to_string_lossy().into_owned();
    let t = (store.lock().unwrap())
        .create_thread_as(&title, provider, None, "member", Some(&folder))
        .map_err(|_| "no thread for the run".to_string())?;
    keep_asked(peers, store, (chat, agent, asked), t, &shut)
}

/// Keep `t`, just made, as the thread `chat`'s agent runs in for the thread `asked` from: the thread to run in, which is
/// another when a second ask from that asking thread kept its own first. Not kept, `t` goes again (another ask may also
/// have taken the last place meanwhile).
fn keep_asked(
    peers: &Peers,
    store: &Mutex<sequence_core::Store>,
    (chat, agent, asked): (&str, &str, Option<&str>),
    t: i64,
    shut: &std::collections::BTreeSet<i64>,
) -> Result<i64, String> {
    let kept = peers.with(|m| m.set_thread_asked(chat, agent, asked, t, shut));
    if kept != Ok(t) {
        let _ = store.lock().unwrap().discard_thread(t);
    }
    kept
}

/// Why a run another of the person's computers placed in `folder` here (New on another computer) may not run there: a
/// folder this computer shares with its circle (its home and projects, never its own data or a secret), as the env
/// channel lists them, or the refusal. A run with no placed folder works in the link's work folder, picked here.
fn placed_refusal(
    roots: impl FnOnce() -> sequence_core::envapi::Roots,
    place: &seq_peer::social::DevicePlace,
    folder: &Path,
) -> Option<String> {
    place.folder.as_ref()?;
    roots()
        .allows(&folder.to_string_lossy())
        .err()
        .map(|e| e.message)
}

/// An agent for `thread` is about to work in `cwd`: a process about to start, its slot held, or a warm one about to take
/// the turn. When the thread's current run is a placed one, or it is a side thread of one, `cwd` must still be a folder
/// this computer shares, as it is now ([`placed_refusal`]'s rule): the wait for a slot can last minutes. A writing side
/// thread works in its own worktree, this computer's copy in its own data (never shared) of the folder it was made
/// from, which must be. Any other thread's agent works where it works. An unreadable mark refuses.
pub(crate) fn vet_placed_open(
    store: &Mutex<sequence_core::Store>,
    thread: i64,
    cwd: &Path,
    expected_reply: Option<&str>,
) -> Result<(), String> {
    let s = store.lock().map_err(crate::e)?;
    match s.placed_run(thread) {
        Ok(false) if expected_reply.is_some() => Err("The original thread is unavailable.".into()),
        Ok(false) => Ok(()),
        Ok(true) => {
            // A slot or a usage limit may have kept this reply waiting while the checkout changed.
            let actual = s
                .kv(&sequence_core::store::placed_run_key(thread))
                .map_err(crate::e)?;
            if expected_reply.is_some() && expected_reply != actual.as_deref() {
                return Err("The original thread is unavailable.".into());
            }
            if let Some(mark) = actual.as_deref().and_then(|v| v.strip_prefix(REPLY_MARK)) {
                let (local, uid) = mark
                    .split_once('/')
                    .ok_or("The original thread is unavailable.")?;
                if s.thread_uid(thread)?.as_deref() != Some(uid)
                    || !crate::v2_bridge::defaults::local_coding_thread(&s, thread, Some(local))?
                    || s.imported_key(thread).map_err(crate::e)?.is_some()
                    || reply_project(&s, thread, None)? != seq_clis::strip_verbatim(cwd)
                {
                    return Err("The original project folder is unavailable.".into());
                }
                return Ok(());
            }
            let at = match s.thread_worktree(thread) {
                Ok(Some((dir, from))) if std::fs::canonicalize(&dir).is_ok_and(|d| d == cwd) => {
                    from
                }
                _ => cwd.to_string_lossy().into_owned(),
            };
            (sequence_core::envapi::Roots::here(&s))
                .allows(&at)
                .map(|_| ())
                .map_err(|e| e.message)
        }
        Err(e) => Err(format!("Could not read where this run was placed: {e}")),
    }
}

pub(crate) const REPLY_MARK: &str = "reply:";

pub(crate) fn same_reply(s: &sequence_core::Store, thread: i64, mark: &str) -> bool {
    let Some((_, uid)) = mark
        .strip_prefix(REPLY_MARK)
        .and_then(|v| v.split_once('/'))
    else {
        return false;
    };
    s.thread_uid(thread).ok().flatten().as_deref() == Some(uid)
        && s.kv(&sequence_core::store::placed_run_key(thread))
            .ok()
            .flatten()
            .as_deref()
            == Some(mark)
}

pub(crate) fn reply_mark(env: &seq_peer::PilotEnvelope) -> R<String> {
    let uid = env
        .origin_thread_uid
        .as_deref()
        .ok_or("The original thread is unavailable.")?;
    Ok(format!("{REPLY_MARK}{}/{uid}", env.target_key.to_hex()))
}

/// Marks `thread`'s current run as placed or not (`Store::set_placed_run`): `start_run` sets it for a placed run and
/// removes it for one that is not, and it outlasts a restart, so the resume after a usage limit is covered too
/// ([`vet_placed_open`]).
fn mark_placed(store: &Mutex<sequence_core::Store>, thread: i64, req: &RunRequest) -> R<()> {
    let s = store.lock().map_err(crate::e)?;
    if let Some(env) = req.continuation() {
        let mark = reply_mark(env)?;
        if s.thread_uid(thread)? != env.origin_thread_uid {
            return Err("The original thread is unavailable.".into());
        }
        return s
            .set_kv(&sequence_core::store::placed_run_key(thread), &mark)
            .map_err(crate::e);
    }
    s.set_placed_run(thread, req.place.folder.is_some())
        .map_err(|e| format!("Could not keep where this run was placed: {e}"))
}

/// A peer prompt for this machine's agent: the app's own run path (`start_turn`) in the chat agent's thread here,
/// with this person's settings for it; its events go back to the chat through the glue.
pub(super) fn start_run(live: &Arc<crate::live::Live>, peers: Peers, mut req: RunRequest) {
    if let Some(env) = req.continuation() {
        match reply_target(&peers, &live.store, &req, env, &req.provider) {
            Ok((_, folder)) => {
                let _ = peers.with_quiet(|m| {
                    m.protect_reply_folder(&req, &folder);
                    Ok(())
                });
                req.project = Some(folder);
            }
            Err(why) => {
                let _ = peers.with(|m| {
                    m.fail_run(&req.chat_id, &req.run, &why, now_ms());
                    Ok(())
                });
                return;
            }
        }
    }
    let settings =
        (live.store.lock().ok()).and_then(|s| sequence_core::groupchat::settings_model(&s, None));
    let mut plan = match super::runner::plan(&req, settings) {
        Ok(p) => p,
        Err(why) => {
            let _ = peers.with(|m| {
                m.run_failed(&req.chat_id, &req.run, &why, now_ms());
                Ok(())
            });
            return;
        }
    };
    // A model another of the person's computers sent runs as sent, or is refused in one sentence that names this
    // computer; it is never swapped for another.
    let here = peers.with_quiet(|m| {
        Ok((m.device_of_chat(&req.chat_id) == Some(req.prompt.from_key)).then(|| m.device_name()))
    });
    let resolved = match req.envelope.as_ref().map(|env| &env.route) {
        Some(seq_peer::PilotRoute::DelegateMachine { .. }) => {
            super::runner::resolve_delegate(live, &mut plan)
        }
        Some(seq_peer::PilotRoute::Machine) => super::runner::resolve_machine(live, &mut plan),
        _ => match (
            req.continuation(),
            here,
            req.prompt.settings.model.as_deref(),
        ) {
            (None, Ok(Some(here)), Some(model)) => {
                super::runner::sent_model(&here, &plan.provider, model)
                    .map(|id| plan.model = Some(id))
            }
            _ => Ok(()),
        },
    };
    if let Err(why) = resolved {
        let _ = peers.with(|m| {
            m.fail_run(&req.chat_id, &req.run, &why, now_ms());
            Ok(())
        });
        return;
    }
    let live = live.clone();
    crate::rt::spawn(async move {
        let (chat, run, agent) = (
            req.chat_id.clone(),
            req.run.clone(),
            req.prompt.agent.clone(),
        );
        // The friend's id as their kept line and turn are stored: never "me", the owner's word.
        let asked = seq_peer::peer_person_id(&req.prompt.from);
        let Some(app) = live.api() else {
            let _ = peers.with(|m| {
                m.run_failed(&chat, &run, "the app is still starting", now_ms());
                Ok(())
            });
            return;
        };
        let roots = || sequence_core::envapi::Roots::here(&app.store.lock().unwrap());
        if let Some(why) = placed_refusal(roots, &req.place, &plan.folder) {
            let _ = peers.with(|m| {
                m.run_failed(&chat, &run, &why, now_ms());
                Ok(())
            });
            return;
        }
        let thread_id = match run_thread(&peers, &app.store, &req, &plan.provider, &plan.folder) {
            Ok(t) => t,
            Err(why) => {
                let _ = peers.with(|m| {
                    m.run_failed(&chat, &run, &why, now_ms());
                    Ok(())
                });
                return;
            }
        };
        if let Err(why) = mark_placed(&app.store, thread_id, &req) {
            let _ = peers.with(|m| {
                m.run_failed(&chat, &run, &why, now_ms());
                Ok(())
            });
            return;
        }
        let (account_paths, account_ids) = live.account_protection(&plan.provider);
        let _ = peers.with(|m| {
            m.protect_run_accounts(&chat, &run, &account_paths, &account_ids);
            Ok(())
        });
        // One run at a time in a shared thread's folder (share-thread S2): this one waits for any run or owner's turn
        // there. Other peer chats keep running side by side as before.
        let thread_chat = chat
            .strip_prefix('n')
            .is_some_and(|id| id.parse::<i64>().is_ok());
        let held = match thread_chat {
            true => Some(folder_turn(&plan.folder).await),
            false => None,
        };
        // The Device seat is only for a prompt the link's own key sent into its chat: every other peer prompt
        // (a friend's, a teammate's, a group chat's) keeps the Peer seat.
        let device = peers
            .with_quiet(|m| Ok(m.device_of_chat(&req.chat_id) == Some(req.prompt.from_key)))
            .unwrap_or(false);
        // Losing the link must not turn a verified delegate into a depth-zero peer turn.
        if !device && req.envelope.is_some() {
            let _ = peers.with(|m| {
                m.run_failed(&chat, &run, "The computer is no longer linked.", now_ms());
                Ok(())
            });
            return;
        }
        let (teammate, limits) = plan.turn_actor(&req);
        let turn = crate::Turn {
            thread_id,
            prompt: plan.prompt.clone(),
            agent: plan.provider.clone(),
            mode: plan.mode,
            model: plan.model.clone(),
            effort: plan.effort.clone(),
            project: Some(plan.folder.to_string_lossy().into_owned()),
            unattended: false,
            role: None,
            peer: true,
            device,
            teammate,
            class: seq_usage::RunClass::ChatTurn,
        };
        let _ = live.events.send(
            "peer://run",
            json!({ "chat_id": chat, "run": run, "agent": agent, "thread_id": thread_id, "state": "started" }),
        );
        let (p1, c1, r1) = (peers.clone(), chat.clone(), run.clone());
        let h1 = live.events.clone();
        let pending_exit = Arc::new(Mutex::new(None::<sequence_core::AgentEvent>));
        let saw_error = Arc::new(Mutex::new(false));
        let saw_done = Arc::new(Mutex::new(false));
        let event_exit = pending_exit.clone();
        let event_error = saw_error.clone();
        let event_done = saw_done.clone();
        let emit: crate::Emit = Arc::new(move |ev| {
            if matches!(ev, sequence_core::AgentEvent::Exit { .. }) {
                // Preserve the host's local thread event stream. The network copy is buffered separately until the
                // driver outcome below authoritatively says whether this ask finished, failed, hit a limit or stopped.
                let _ = h1.send(
                    "thread://event",
                    json!({ "thread_id": thread_id, "event": &ev }),
                );
                *event_exit.lock().unwrap() = Some(ev);
                return true;
            }
            if matches!(ev, sequence_core::AgentEvent::Done { .. }) {
                *event_done.lock().unwrap() = true;
            }
            if matches!(ev, sequence_core::AgentEvent::Error { .. }) {
                *event_error.lock().unwrap() = true;
            }
            // A device run's screen card names a frame under this computer's data folder, which the asker does
            // not have (540): offer it as a blob of the link's chat first, so the streamed card's hash is one the
            // asker can pull.
            let hash = match &ev {
                sequence_core::AgentEvent::Widget { kind, data } if kind == "screen" => p1
                    .with(|m| Ok(m.offer_screen_frame(&c1, &r1, data, now_ms())))
                    .ok()
                    .flatten(),
                _ => None,
            };
            let ev = match (ev, hash) {
                (sequence_core::AgentEvent::Widget { kind, mut data }, Some(hash)) => {
                    data["hash"] = json!(hash);
                    sequence_core::AgentEvent::Widget { kind, data }
                }
                (ev, _) => ev,
            };
            let _ = h1.send(
                "thread://event",
                json!({ "thread_id": thread_id, "event": &ev }),
            );
            let _ = p1.with(|m| {
                m.run_event(&c1, &r1, ev, now_ms());
                Ok(())
            });
            true
        });
        let (p2, c2, r2) = (peers.clone(), chat.clone(), run.clone());
        let (store, a2, folder) = (app.store.clone(), agent.clone(), plan.folder.clone());
        let end: Box<dyn FnOnce(Option<seq_providers::failover::Outcome>) + Send> =
            Box::new(move |outcome| {
                let (peer_outcome, events) = peer_terminal_events(
                    outcome,
                    pending_exit.lock().unwrap().take(),
                    *saw_error.lock().unwrap(),
                    *saw_done.lock().unwrap(),
                );
                for ev in events {
                    let _ = p2.with(|m| {
                        m.set_run_outcome(&c2, &r2, peer_outcome.clone());
                        m.run_event(&c2, &r2, ev, now_ms());
                        Ok(())
                    });
                }
                // The person who asked keeps what the run did, under this machine's signature.
                if let Some(receipt) = run_receipt_for_peers(&store, thread_id, &folder) {
                    let kind = peer_outcome.kind;
                    let _ = p2.with(|m| m.post_run_receipt(&c2, &r2, &a2, kind, receipt, now_ms()));
                }
                drop(held);
            });
        if let Err(why) = crate::turn::start_bound_turn(
            &app,
            turn,
            emit,
            Some(end),
            None,
            sequence_core::store::PromptOrigin::Other(Some(&asked)),
            limits,
            device.then_some(&req),
            None,
        )
        .await
        {
            let _ = peers.with(|m| {
                m.run_failed(&chat, &run, &why, now_ms());
                Ok(())
            });
        }
    });
}

/// What the run that just ended on `thread` did, as the chat may read it: its own records only (from its prompt
/// on), and a written file named inside the project `folder` or not at all, never by a path of this computer.
fn run_receipt_for_peers(
    store: &Mutex<sequence_core::Store>,
    thread: i64,
    folder: &Path,
) -> Option<sequence_core::receipt::Receipt> {
    use sequence_core::runlog::{Kind, RunLog};
    let (root, rows) = {
        let s = store.lock().ok()?;
        (
            s.runlog_root()?.to_path_buf(),
            s.connectors().unwrap_or_default(),
        )
    };
    let records = RunLog::at(root).read(thread, 1, None).ok()?;
    let from = records.iter().rposition(|r| r.kind == Kind::User)?;
    let mut receipt = sequence_core::receipt::from_run(&records[from..], &rows);
    let real = std::fs::canonicalize(folder).ok();
    for f in &mut receipt.files_written {
        let p = Path::new(f.as_str());
        let inside = [Some(folder), real.as_deref()]
            .into_iter()
            .flatten()
            .find_map(|root| p.strip_prefix(root).ok())
            .or_else(|| (p.is_relative() && !f.contains("..")).then_some(p));
        *f = match inside {
            Some(rel) => rel.to_string_lossy().replace('\\', "/"),
            None => "outside the project".into(),
        };
    }
    receipt.files_written.dedup();
    receipt.files_written.truncate(200);
    Some(receipt)
}

fn peer_terminal_events(
    outcome: Option<seq_providers::failover::Outcome>,
    pending_exit: Option<sequence_core::AgentEvent>,
    saw_error: bool,
    saw_done: bool,
) -> (PeerOutcome, Vec<sequence_core::AgentEvent>) {
    use sequence_core::AgentEvent;
    let fallback_finished = outcome.is_none()
        && saw_done
        && !saw_error
        && matches!(
            pending_exit.as_ref(),
            Some(AgentEvent::Exit {
                code: Some(0),
                termination: None,
                ..
            })
        );
    let outcome = if fallback_finished {
        Some(seq_providers::failover::Outcome::Finished)
    } else {
        outcome
    };
    let (kind, reason) = match outcome {
        Some(seq_providers::failover::Outcome::Finished) if !saw_error => {
            (PeerOutcomeKind::Finished, None)
        }
        Some(seq_providers::failover::Outcome::Finished) => (
            PeerOutcomeKind::Failed,
            Some("The run reported an error before its terminal outcome.".into()),
        ),
        Some(seq_providers::failover::Outcome::Failed(message)) => {
            (PeerOutcomeKind::Failed, Some(message))
        }
        Some(seq_providers::failover::Outcome::Limit(message)) => {
            (PeerOutcomeKind::Limited, Some(message))
        }
        Some(seq_providers::failover::Outcome::Stopped) => (
            PeerOutcomeKind::Stopped,
            Some("The run was stopped before it finished.".into()),
        ),
        None => (
            PeerOutcomeKind::Unknown,
            Some("The run ended without a verified outcome.".into()),
        ),
    };
    let ok = kind == PeerOutcomeKind::Finished;
    let stopped = kind == PeerOutcomeKind::Stopped;
    let peer_outcome = PeerOutcome {
        kind,
        reason: reason.clone(),
    };
    let (duration_ms, stderr_tail) = match pending_exit {
        Some(AgentEvent::Exit {
            duration_ms,
            stderr_tail,
            ..
        }) => (duration_ms, stderr_tail),
        _ => (0, String::new()),
    };
    let mut events = Vec::new();
    if !ok && !stopped && !saw_error {
        events.push(AgentEvent::Error {
            message: reason.unwrap_or_else(|| "The run failed without a reported reason.".into()),
        });
    }
    events.push(AgentEvent::Exit {
        code: Some(if ok || stopped { 0 } else { 1 }),
        duration_ms,
        stderr_tail,
        termination: stopped.then_some(sequence_core::ExitTermination::Stopped),
    });
    (peer_outcome, events)
}

#[cfg(test)]
pub fn peer_emit(
    thread_id: i64,
    page: impl Fn(&str, Value) + Send + Sync + 'static,
    glue: impl Fn(sequence_core::AgentEvent) + Send + Sync + 'static,
) -> crate::Emit {
    Arc::new(move |ev| {
        page(
            "thread://event",
            json!({ "thread_id": thread_id, "event": &ev }),
        );
        glue(ev);
        true
    })
}

/// The saved permission mode (Settings, Agents): what this person's agents run with in a chat until they change it.
fn saved_mode() -> sequence_core::approval::Mode {
    sequence_core::router::load(&crate::agents::settings_path()).permission
}

/// Host a group chat of this app's store on this machine if it is not hosted yet (inviting into it, or a code for
/// it): its title and its agents from the store; prompts wait until the owner gives it a project folder here.
fn host_if_needed(app: &Api, m: &mut Machine, chat_id: &str) -> R<()> {
    if m.has_chat(chat_id) {
        return Ok(());
    }
    let (title, agents) = {
        let s = app.store.lock().unwrap();
        let chat = s
            .chats()
            .map_err(|e| e.to_string())?
            .into_iter()
            .find(|c| c.id == chat_id)
            .ok_or("no such group chat")?;
        let agents: Vec<(String, String, String)> = s
            .chat_members(chat_id)
            .map_err(|e| e.to_string())?
            .into_iter()
            .filter(|c| c.kind == sequence_core::group::MemberKind::Agent)
            .filter_map(|c| Some((c.id.clone(), c.name.clone(), c.agent.clone()?)))
            .filter(|(id, name, p)| {
                super::views::valid_id(id)
                    && super::views::plain_line(name, 80)
                    && super::views::valid_id(p)
            })
            .collect();
        (chat.title, agents)
    };
    m.host_chat(chat_id, &title, None, &agents, saved_mode(), None, now_ms())
        .map(|_| ())
}

type P<'a> = &'a Peers;

pub fn peer_notice(p: P<'_>) -> R<Value> {
    p.with(|m| Ok(m.notice()))
}

pub fn peer_acknowledge(p: P<'_>) -> R<Value> {
    p.with(|m| m.acknowledge(now_ms()).map(|c| json!(c)))
}

/// A GitHub sign-in's yes to the notice ([`Machine::acknowledge_by_account`]).
pub fn peer_acknowledge_by_account(p: P<'_>) -> R<Value> {
    p.with(|m| m.acknowledge_by_account(now_ms()).map(|c| json!(c)))
}

pub fn create_invite(
    app: &Api,
    p: P<'_>,
    kind: String,
    into: Option<Value>,
    auto_accept: Option<bool>,
    expires_in_ms: Option<i64>,
    uses: Option<u8>,
) -> R<Value> {
    // A friend or device code is made on the host, asked from here when this computer is not it.
    let on_host = match (kind.as_str(), into.as_ref().filter(|v| !v.is_null())) {
        ("friend", None) => Some((
            "host_friend_code",
            json!({ "auto_accept": auto_accept, "expires_in_ms": expires_in_ms, "uses": uses }),
        )),
        ("invitation", Some(v)) if v["into"] == "device" => {
            Some(("host_device_code", json!({ "name": v["name"] })))
        }
        _ => None,
    };
    if let Some(made) = on_host.and_then(|(method, args)| super::host::make(p, method, args)) {
        return made;
    }
    p.with(|m| {
        // A friend or device code is a new link, made on the host; a guest link into a chat here is that chat's.
        match into
            .as_ref()
            .filter(|v| v["into"] == "chat")
            .and_then(|v| v["chat_id"].as_str())
        {
            Some(chat) => host_if_needed(app, m, chat)?,
            None => m.host_refusal()?,
        }
        m.create_invite_for(
            &kind,
            into,
            auto_accept.unwrap_or(false),
            expires_in_ms,
            uses.unwrap_or(1),
            now_ms(),
        )
    })
}

pub fn list_invites(p: P<'_>) -> R<Value> {
    p.with(|m| Ok(m.list_invites()))
}

pub fn revoke_invite(p: P<'_>, id: String) -> R<bool> {
    p.with(|m| Ok(m.revoke_invite(&id, now_ms())))
}

/// Open a code that locked after too many wrong tries.
pub fn unlock_invite(p: P<'_>, id: String) -> R<bool> {
    p.with(|m| Ok(m.unlock_invite(&id, now_ms())))
}

/// Only room capabilities pass these commands. In particular the generic code
/// protocol also carries device, team and friend offers.
pub fn room_state(app: &Api) -> R<Value> {
    let mut state = json!({"notice":super::RISK_NOTICE,"rooms":[],"pending":[],"invites":[]});
    let Some(p) = app.live.get().and_then(|l| l.peers.get()) else {
        return Ok(state);
    };
    if !p.running() {
        return Ok(state);
    }
    p.with_quiet(|m| {
        if m.consented() {
            state["notice"] = Value::Null;
        }
        let s = app.store.lock().map_err(crate::e)?;
        let mut rooms = vec![];
        for chat in m
            .hosted_ids()
            .into_iter()
            .chain(m.joined_ids())
            .filter(|c| c.starts_with("r:"))
        {
            let host = m
                .joined_session(&chat)
                .map_or_else(|| m.key(), |j| j.host());
            if !shared_by(&chat, &host.to_hex()) {
                continue;
            }
            if let Some(thread) = s.shared_thread(&chat).map_err(crate::e)? {
                let mut row = m.chat_status(&chat)?;
                row["thread"] = json!(thread.to_string());
                row["shared"] = json!(chat.starts_with("r:s"));
                rooms.push(row);
            }
        }
        state["rooms"] = json!(rooms);
        let now = now_ms();
        let active = |id: &str| m.room_code(id, now);
        state["pending"] = json!(m
            .book
            .pending()
            .iter()
            .filter(|r| active(&r.code))
            .map(|r| m.code_join_view(r))
            .collect::<Vec<_>>());
        state["invites"] = json!(m
            .book
            .codes()
            .iter()
            .filter(|c| active(&c.id))
            .map(|c| json!({"id":c.id,"target":super::views::target(&c.target)}))
            .collect::<Vec<_>>());
        Ok(state)
    })
}

pub fn create_room_link(app: &Api, p: P<'_>, thread: i64) -> R<Value> {
    create_link(app, p, thread, false)
}

pub fn share_session(app: &Api, p: P<'_>, thread: i64) -> R<Value> {
    if !matches!(app.run_route(thread), super::devices::RunRoute::Local) {
        return Err("Share this thread on its execution computer.".into());
    }
    create_link(app, p, thread, true)
}

fn create_link(app: &Api, p: P<'_>, thread: i64, coding: bool) -> R<Value> {
    let chat = p.with(|m| {
        let host = m.key().to_hex();
        let (chat, title) = {
            let s = app.store.lock().map_err(crate::e)?;
            super::check_shareable(&s, thread)?;
            let t = s
                .thread(thread)
                .map_err(crate::e)?
                .ok_or("Unknown thread")?;
            let local = sequence_core::groupchat::chat_id_of(thread);
            let uid = sequence_core::rooms::room_for_chat(&s, &local)
                .map_err(crate::e)?
                .room_uid;
            let chat = if coding {
                if !matches!(t.kind.as_str(), "chat" | "project")
                    || t.agent.is_empty()
                    || t.agent == "shared"
                    || t.archived
                    || s.dm_teammate(thread).map_err(crate::e)?.is_some()
                {
                    return Err("Choose a local coding thread.".into());
                }
                s.shared_session_for(thread)
                    .map_err(crate::e)?
                    .filter(|id| id.starts_with("r:s"))
                    .unwrap_or_else(|| {
                        sequence_core::rooms::coding_session(
                            &host,
                            &sequence_core::ids::new_id().to_hyphenated(),
                        )
                    })
            } else {
                shared_session(&host, &uid)
            };
            s.bind_shared_room(&chat, &host, Some(thread), &t.title)
                .map_err(crate::e)?;
            (chat, sequence_core::proof::redact_secrets(&t.title))
        };
        if !m.has_chat(&chat) {
            m.host_chat(
                &chat,
                &chat_title(&title),
                None,
                &[],
                Mode::Ask,
                None,
                now_ms(),
            )?;
        }
        Ok(chat)
    })?;
    wait_for_relay(|| {
        p.with(|m| {
            m.create_invite(
                "invitation",
                Some(json!({"into":"chat","chat_id":chat})),
                false,
                Some(600_000),
                now_ms(),
            )
        })
    })
}

fn chat_title(title: &str) -> String {
    if super::views::plain_line(title, 200) {
        title.to_owned()
    } else {
        "Shared room".into()
    }
}

fn bind_accepted_room(p: P<'_>, store: &Mutex<sequence_core::Store>, reply: &Value) -> R<()> {
    if let Some(chat) = reply["target"]["chat_id"].as_str() {
        p.with_quiet(|m| {
            let s = store.lock().map_err(crate::e)?;
            m.bind_guest(&s, chat)
        })?;
    }
    Ok(())
}

/// `raw` as a code or link, refused plainly before anything is done or recorded for it.
pub fn parse_code(raw: &str) -> R<seq_peer::code::Code> {
    if raw.len() > 256 {
        return Err("Check the invitation link or code.".into());
    }
    seq_peer::code::Code::parse(raw).map_err(|_| "Check the invitation link or code.".into())
}

const RELAY_LIMIT: Duration = Duration::from_secs(8);

/// `make` again while this computer is still reaching its relay, for up to 8 seconds: a code made before then would
/// carry no relay to meet at.
pub fn wait_for_relay<T>(mut make: impl FnMut() -> R<T>) -> R<T> {
    let start = std::time::Instant::now();
    loop {
        let result = make();
        if !matches!(&result, Err(e) if e == super::RELAY_WAIT) || start.elapsed() >= RELAY_LIMIT {
            return result;
        }
        std::thread::sleep(Duration::from_millis(150));
    }
}

/// A room invitation or a friend code used where a computer's pairing code goes.
pub const NOT_DEVICE: &str =
    "This is not a pairing code. A room or friend invitation goes in Join.";

/// The second computer's side of a device code. `submit: false` (Check) only previews: a room or friend code is
/// refused and its preview forgotten, so no later use joins with it. `submit: true` (Link) asks to link, only with a
/// device code this computer previewed, and is then the yes to the peer notice (`peer_acknowledge`).
pub async fn link_device(p: P<'_>, raw: String, submit: bool) -> R<Value> {
    let code = parse_code(&raw)?;
    let step = if submit {
        let preview = |m: &Machine| match m.offer_of(&code) {
            Some(Some(t @ seq_peer::codes::Target::Device { .. })) => {
                m.offered_by(&code).map(|maker| (maker, t.clone()))
            }
            _ => None,
        };
        let (device, consented) = p.with_quiet(|m| Ok((preview(m), m.consented())))?;
        let device = device.ok_or("Check the pairing code first.")?;
        if !consented {
            peer_acknowledge(p)?;
        }
        // The join card fixes the return address for the maker's yes. Give the relay time to
        // appear, then let a direct connection work even if the relay stayed down.
        let deadline = tokio::time::Instant::now() + RELAY_LIMIT;
        while tokio::time::Instant::now() < deadline
            && p.with_quiet(|m| Ok(m.net.relays_on() && m.net.relay_hint() == 0))?
        {
            let next = tokio::time::Instant::now() + Duration::from_millis(150);
            tokio::time::sleep_until(next.min(deadline)).await;
        }
        p.with(|m| {
            if preview(m) != Some(device) {
                return Err("Check the pairing code first.".into());
            }
            m.redeem_start(&raw, true, now_ms())
        })?
    } else {
        p.with(|m| m.redeem_start(&raw, false, now_ms()))?
    };
    let v = finish_redeem(p.clone(), step).await?;
    if !submit && v.get("offer").is_some() && v["offer"]["target"]["into"] != "device" {
        p.with(|m| {
            m.forget_offer(&code);
            Ok(())
        })?;
        return Err(NOT_DEVICE.into());
    }
    Ok(v)
}

pub async fn use_room_link(app: &Api, p: P<'_>, raw: String, join: bool) -> R<Value> {
    let code = parse_code(&raw)?;
    let step = p.with(|m| {
        if join {
            m.check_room_offer(&code)?;
        }
        m.redeem_start(&raw, join, now_ms())
    })?;
    let v = finish_redeem(p.clone(), step).await?;
    if join && matches!(v["reply"].as_str(), Some("pending" | "accepted")) {
        if v["reply"] == "accepted" {
            bind_accepted_room(p, &app.store, &v)?;
        }
        return Ok(v);
    }
    if !join
        && v["offer"]["expires_at"]
            .as_i64()
            .is_some_and(|at| at > now_ms())
        && v["offer"]["auto_accept"] == false
    {
        p.with_quiet(|m| m.check_room_offer(&code))?;
        return Ok(v["offer"].clone());
    }
    Err("This invitation is no longer available.".into())
}

pub fn answer_room(p: P<'_>, request: String, yes: bool) -> R<Value> {
    p.with(|m| {
        let now = now_ms();
        if !m
            .book
            .pending()
            .iter()
            .any(|r| r.id == request && m.room_code(&r.code, now))
        {
            return Err("Unknown or expired room request".into());
        }
        m.approve_join_as(&request, yes, Some(Mode::Ask), now)?;
        Ok(json!({"ok":true}))
    })
}

pub fn revoke_room_link(p: P<'_>, id: String) -> R<bool> {
    p.with(|m| {
        let now = now_ms();
        Ok(m.room_code(&id, now) && m.revoke_invite(&id, now))
    })
}

/// A code's steps travel to its maker's machine; the answer is awaited here without holding the machine (its pump
/// keeps running), 30 seconds at most per step.
pub async fn redeem_invite(
    p: P<'_>,
    code: String,
    join: Option<bool>,
    person_id: Option<String>,
    name: Option<String>,
) -> R<Value> {
    let _ = (person_id, name);
    let peers: Peers = p.clone();
    let step = peers.with(|m| m.redeem_start(&code, join.unwrap_or(false), now_ms()))?;
    finish_redeem(peers, step).await
}

async fn finish_redeem(peers: Peers, mut step: Redeemed) -> R<Value> {
    for _ in 0..4 {
        match step {
            Redeemed::Done(v) => return Ok(v),
            Redeemed::Again(mut t) => {
                let started = std::time::Instant::now();
                let reply = loop {
                    if let Some(r) = t.poll() {
                        break r;
                    }
                    if started.elapsed() > Duration::from_secs(30) {
                        break Err("the code's maker did not answer: is their app open?".into());
                    }
                    tokio::time::sleep(Duration::from_millis(50)).await;
                };
                step = peers.with(|m| m.redeem_finish(t, reply, now_ms()))?;
            }
        }
    }
    Err("the code's maker did not answer".into())
}

/// The asks waiting for this person here, and the friends' asks waiting on the host (`host::ON_HOST` ids).
pub fn pending_joins(p: P<'_>) -> R<Vec<Value>> {
    let mut joins = p.with(|m| Ok(m.pending_joins()))?;
    joins.extend(super::host::friend_joins(p));
    Ok(joins)
}

/// `mode`: the permission mode the chat owner gives the person let into a chat (wave 18); a friend code takes none.
/// An ask waiting on the host is answered there.
pub fn approve_join(p: P<'_>, request: String, yes: bool, mode: Option<Mode>) -> R<Value> {
    if let Some(done) = super::host::answer_on_host(p, &request, yes) {
        return done.map(|()| json!({ "ok": true }));
    }
    p.with(|m| {
        m.approve_join_by_person(&request, yes, mode, now_ms())
            .map(|_| json!({ "ok": true }))
    })
}

pub fn list_friends(p: P<'_>) -> R<Value> {
    p.with(|m| Ok(m.list_friends()))
}

pub fn remove_friend(p: P<'_>, key: String) -> R<bool> {
    p.with(|m| m.remove_friend(&key))
}

/// `mode`: the permission mode the chat owner picks for the person in the add-person flow (Auto or Skip; wave 18).
pub fn invite_to_chat(
    app: &Api,
    p: P<'_>,
    chat_id: String,
    key: String,
    mode: Option<Mode>,
) -> R<Value> {
    let invited = p.with(|m| {
        host_if_needed(app, m, &chat_id)?;
        m.invite_to_chat_as(&chat_id, &key, mode, now_ms())?;
        Ok(m.invited(&chat_id, now_ms()).unwrap_or_default())
    })?;
    let store = app.store.lock().unwrap_or_else(|e| e.into_inner());
    let matched = invited.iter().any(|row| {
        row["key"]
            .as_str()
            .is_some_and(|stored| stored.eq_ignore_ascii_case(key.trim()))
    });
    let rows: Vec<(String, String, String)> = if matched {
        invited
            .iter()
            .filter(|row| {
                row["key"]
                    .as_str()
                    .is_some_and(|stored| stored.eq_ignore_ascii_case(key.trim()))
            })
            .map(|row| {
                let id = row["id"].as_str().unwrap_or(key.as_str()).to_string();
                let name = row["name"].as_str().unwrap_or(&id).to_string();
                let by = row["by"].as_str().unwrap_or("me").to_string();
                (id, name, by)
            })
            .collect()
    } else {
        vec![(key.clone(), key.clone(), "me".into())]
    };
    for (id, name, by) in rows {
        store
            .log_chat_invite(&chat_id, &id, &name, &by)
            .map_err(|e| e.to_string())?;
    }
    Ok(json!({ "ok": true }))
}

/// Who is invited into a chat and not in yet (`Machine::invited`): the host's list, empty on a member's machine.
pub fn peer_invited(p: P<'_>, chat_id: String) -> R<Vec<Value>> {
    p.with(|m| m.invited(&chat_id, now_ms()))
}

/// Take an invitation back before it is accepted (`Machine::cancel_invite`).
pub fn cancel_invite(p: P<'_>, chat_id: String, key: String) -> R<bool> {
    p.with(|m| m.cancel_invite(&chat_id, &key))
}

pub fn accept_invite(p: P<'_>, chat_id: String, yes: bool, project: Option<String>) -> R<Value> {
    p.with(|m| {
        m.accept_invite(
            &chat_id,
            yes,
            project.filter(|s| !s.is_empty()).map(Into::into),
            now_ms(),
        )
    })
}

pub fn peer_invitations(p: P<'_>) -> R<Value> {
    p.with(|m| Ok(m.invitations_view()))
}

pub fn request_access(p: P<'_>, chat_id: String) -> R<Value> {
    p.with(|m| m.request_access(&chat_id, now_ms()))
}

pub fn resolve_request(
    p: P<'_>,
    chat_id: String,
    request: Value,
    accept: bool,
    mode: Option<Mode>,
) -> R<Value> {
    let n = request
        .as_u64()
        .or_else(|| request.as_str().and_then(|s| s.parse().ok()))
        .ok_or("not a request")?;
    p.with(|m| m.resolve_request_as(&chat_id, n, accept, mode, now_ms()))
}

pub fn access_requests(p: P<'_>) -> R<Vec<Value>> {
    p.with(|m| Ok(m.access_requests()))
}

pub fn set_profile(
    p: P<'_>,
    name: String,
    status: String,
    activity: Option<String>,
    picture: Option<Value>,
) -> R<Value> {
    let pic = match picture.filter(|v| !v.is_null()) {
        Some(v) => {
            use base64::Engine as _;
            let ct = v["content_type"]
                .as_str()
                .ok_or("a picture needs its type")?;
            let data = v["data"].as_str().ok_or("a picture needs its bytes")?;
            if data.len() > 96 * 1024 {
                return Err("a picture is at most 64 KiB".into());
            }
            let bytes = base64::engine::general_purpose::STANDARD
                .decode(data)
                .map_err(|_| "a picture's bytes are base64")?;
            Some((ct.to_string(), bytes))
        }
        None => None,
    };
    p.with(|m| {
        m.set_profile(&name, &status, activity.as_deref(), pic, now_ms())
            .map(|x| json!(x))
    })
}

pub fn set_status(p: P<'_>, status: String, activity: Option<String>) -> R<Value> {
    p.with(|m| m.set_status(&status, activity.as_deref(), now_ms()))
}

pub fn peers_status(p: P<'_>) -> R<Value> {
    p.with(|m| Ok(m.peers_status()))
}

pub fn peers_settings(
    p: P<'_>,
    relays: Option<Value>,
    lan_discovery: Option<bool>,
    dns_discovery: Option<bool>,
    port_mapping: Option<bool>,
) -> R<Value> {
    p.with(|m| {
        let mut s: PeersSettings = m.settings.clone();
        if let Some(r) = relays.filter(|v| !v.is_null()) {
            s.relays = serde_json::from_value::<RelaysSetting>(r)
                .map_err(|_| "relays are public, off or { custom: [...] }")?;
        }
        if let Some(b) = lan_discovery {
            s.lan_discovery = b;
        }
        if let Some(b) = dns_discovery {
            s.dns_discovery = b;
        }
        if let Some(b) = port_mapping {
            s.port_mapping = b;
        }
        m.set_settings(s)
    })
}

pub fn peer_team_current(p: P<'_>) -> R<Value> {
    p.with(|m| Ok(m.team_current().unwrap_or(Value::Null)))
}

pub fn team_chats(p: P<'_>) -> R<Vec<Value>> {
    p.with(|m| Ok(m.team_chats()))
}

pub fn peer_team_op(p: P<'_>, op: Value) -> R<Value> {
    p.with(|m| m.team_op(&op, now_ms()))
}

pub fn peer_team_create(p: P<'_>, team_id: String, name: String) -> R<Value> {
    p.with(|m| m.team_create(&team_id, &name, now_ms()))
}

/// Host a group chat on this machine (owner), with its project folder here (it never leaves this machine).
pub fn peer_host(
    app: &Api,
    p: P<'_>,
    chat_id: String,
    title: Option<String>,
    project: Option<String>,
    team_id: Option<String>,
) -> R<Value> {
    p.with(|m| {
        if team_id.is_none() && title.is_none() {
            host_if_needed(app, m, &chat_id)?;
        } else {
            m.host_chat(
                &chat_id,
                title.as_deref().unwrap_or(&chat_id),
                None,
                &[],
                saved_mode(),
                team_id.as_deref(),
                now_ms(),
            )?;
        }
        if let Some(dir) = project.filter(|s| !s.is_empty()) {
            m.chat_settings(&chat_id, Some(Some(dir.into())), None)?;
        }
        m.chat_status(&chat_id)
    })
}

pub fn peer_status(p: P<'_>, chat_id: String) -> R<Value> {
    p.with(|m| m.chat_status(&chat_id))
}

pub fn peer_members(p: P<'_>, chat_id: String) -> R<Vec<Value>> {
    p.with(|m| m.members(&chat_id))
}

pub fn peer_send(
    p: P<'_>,
    chat_id: String,
    text: String,
    mentions: Option<Vec<String>>,
    kind: Option<Value>,
) -> R<Value> {
    p.with(|m| {
        m.send(
            &chat_id,
            &text,
            &mentions.unwrap_or_default(),
            kind.as_ref(),
            now_ms(),
        )
    })
}

/// `emoji` on (`on` true) or off the message at host log entry `target` (ticket 214): the reaction rides the
/// chat's signed log like a message; a member's waits for the host's `peer://receipt`.
pub fn peer_react(p: P<'_>, chat_id: String, target: u64, emoji: String, on: bool) -> R<Value> {
    p.with(|m| m.react(&chat_id, target, &emoji, on, now_ms()))
}

pub fn peer_messages(p: P<'_>, chat_id: String, limit: Option<i64>) -> R<Vec<Value>> {
    p.with(|m| m.messages(&chat_id, limit.unwrap_or(500)))
}

/// Search a chat's kept history (`peer_search`): the items `peer_messages` serves, best match first.
pub fn peer_search(p: P<'_>, chat_id: String, query: String, limit: Option<i64>) -> R<Vec<Value>> {
    p.with(|m| m.search(&chat_id, &query, limit.unwrap_or(50)))
}

/// Delete a chat from this machine (`Machine::delete_chat`): ended for everyone when hosted here, left otherwise.
pub fn peer_delete_chat(p: P<'_>, chat_id: String) -> R<Value> {
    p.with(|m| m.delete_chat(&chat_id, now_ms()))
}

/// Share one of this person's Pilots into a chat (`Machine::share_pilot`).
pub fn peer_share_pilot(app: &Api, p: P<'_>, chat_id: String, pilot: String) -> R<Value> {
    let t = app.store.lock().unwrap().teammate(&pilot.to_lowercase());
    let t = t.map_err(|e| e.to_string())?.ok_or("That Pilot is gone.")?;
    p.with(|m| m.share_pilot(&chat_id, &t, now_ms()))
}

/// A chat's task board (`Machine::board`).
pub fn peer_board(p: P<'_>, chat_id: String) -> R<Value> {
    p.with(|m| m.board(&chat_id))
}

/// Change a chat's task board as this person (`Machine::board_op`).
pub fn peer_board_op(p: P<'_>, chat_id: String, op: seq_peer::board::BoardOp) -> R<Value> {
    p.with(|m| m.board_op(&chat_id, op, now_ms()))
}

pub fn peer_member_op(p: P<'_>, chat_id: String, op: MemberOp) -> R<Value> {
    p.with(|m| m.member_op(&chat_id, op, now_ms()))
}

/// The owner overrides one person's tier on this machine (Nov 24); `None` goes back to trusted or guest.
pub fn peer_set_tier(p: P<'_>, key: String, tier: Option<seq_peer::Inbound>) -> R<Value> {
    p.with(|m| m.set_tier(&key, tier))
}

/// Every tier override on this machine.
pub fn peer_tiers(p: P<'_>) -> R<Value> {
    p.with(|m| Ok(m.tiers()))
}

/// This computer's own mailbox (`Machine::mailbox_view`): `{ url, state, error, linked }`.
pub fn peer_mailbox(p: P<'_>) -> R<Value> {
    p.with(|m| Ok(m.mailbox_view()))
}

/// Turn this computer's mailbox on at `url` (a Worker of `deploy/mailbox` the person deployed), or off with `None`.
pub fn peer_mailbox_set(p: P<'_>, url: Option<String>) -> R<Value> {
    p.with(|m| m.set_mailbox(url.as_deref(), now_ms()))
}

/// The chat owner changes a person's permission mode from the roster (wave 18). Their next prompt runs with it.
pub fn peer_set_mode(p: P<'_>, chat_id: String, member_id: String, mode: Mode) -> R<Value> {
    p.with(|m| m.set_mode(&chat_id, &member_id, mode, now_ms()))
}

/// A note on the thread under an approval waiting in the chat (wave 18). Talk only: it answers nothing.
pub fn peer_approval_note(
    p: P<'_>,
    chat_id: String,
    run: String,
    id: String,
    text: String,
) -> R<Value> {
    p.with(|m| m.approval_note(&chat_id, &run, &id, &text, now_ms()))
}

/// This person's other computers (17d): each link with its name, online or not, and its chat.
pub fn peer_devices(p: P<'_>) -> R<Value> {
    p.with(|m| Ok(m.devices()))
}

/// A device code on the host (this computer when it is the host, or there is none): 10 minutes, always waits for this
/// person's yes.
pub fn peer_device_code(p: P<'_>, name: Option<String>) -> R<Value> {
    if let Some(made) = super::host::make(p, "host_device_code", json!({ "name": name })) {
        return made;
    }
    p.with(|m| {
        m.host_refusal()?;
        m.create_invite(
            "invitation",
            Some(json!({ "into": "device", "name": name })),
            false,
            None,
            now_ms(),
        )
    })
}

/// Remove a linked computer, here and (now or when it is next online) on it.
pub fn peer_device_unlink(p: P<'_>, key: String) -> R<bool> {
    p.with(|m| m.unlink(&key, now_ms()))
}

/// Answer an approval of a run this computer started on a linked one.
pub fn peer_device_approve(
    p: P<'_>,
    chat_id: String,
    run: String,
    id: String,
    allow: bool,
) -> R<()> {
    p.with(|m| m.device_approve(&chat_id, &run, &id, allow))
}

/// Approvals waiting in a chat's runs, each with its thread.
pub fn peer_approvals(p: P<'_>, chat_id: String) -> R<Vec<Value>> {
    p.with(|m| m.approvals(&chat_id))
}

pub fn peer_agent_settings(
    p: P<'_>,
    chat_id: String,
    agent: String,
    settings: Option<RunSettings>,
) -> R<RunSettings> {
    p.with(|m| m.agent_settings(&chat_id, &agent, settings))
}

/// This machine's project folder for a chat (`""` clears it) and its read-only fetch timer.
pub fn peer_chat_settings(
    p: P<'_>,
    chat_id: String,
    project: Option<String>,
    fetch: Option<FetchConfig>,
) -> R<Value> {
    let project = project.map(|s| (!s.is_empty()).then(|| s.into()));
    p.with(|m| m.chat_settings(&chat_id, project, fetch))
}

/// The folder prompt's answer: this machine's folder for a chat that needs one (`needs_folder` in `peers_status`,
/// `peer_status` and `peer://needs_folder`). Prompts that waited only for it start at once.
pub fn peer_chat_set_folder(p: P<'_>, chat_id: String, folder: String) -> R<Value> {
    if folder.trim().is_empty() {
        return Err("not a folder".into());
    }
    p.with(|m| m.set_folder(&chat_id, folder.into(), now_ms()))
}

pub fn peer_held(p: P<'_>, chat_id: String) -> R<Value> {
    p.with(|m| m.held(&chat_id))
}

pub fn peer_release(p: P<'_>, chat_id: String, held: u64) -> R<bool> {
    p.with(|m| m.answer_held(&chat_id, held, true, now_ms()))
}

pub fn peer_dismiss(p: P<'_>, chat_id: String, held: u64) -> R<bool> {
    p.with(|m| m.answer_held(&chat_id, held, false, now_ms()))
}

pub fn peer_fetch(p: P<'_>, chat_id: String, hash: String) -> R<Value> {
    p.with(|m| m.fetch_file(&chat_id, &hash, now_ms()))
}

/// A file the person picked (`peer_share`): `{"host_seq"}` on the host's own machine, `{"seq"}` on a member's, and
/// the announcement lands in the log and history like a message does.
pub fn peer_share(p: P<'_>, chat_id: String, path: String) -> R<Value> {
    p.with(|m| m.share_file(&chat_id, Path::new(&path), now_ms()))
}

/// A row's text, bounded to its wire cap on a character edge.
fn bound_row(mut s: String) -> String {
    while s.len() > MAX_READ_ROW_BYTES {
        s.pop();
    }
    s
}

/// The granted reply to a remote read (MEMORY-SYNC S10): built only here, where the store is. Rows are the
/// conversation's text and the person's own brain, with this computer's folders hidden (`home` as `~`, a project as
/// its name) and secrets redacted; approvals, tool records, temporary chats and `local_only` notes never leave.
fn answer_read(store: &sequence_core::store::Store, home: &Path, want: &ReadWant) -> ReadReply {
    let clean = |hide: &super::sanitize::Hide, text: &str| {
        bound_row(sequence_core::proof::redact(&hide.scrub(text)))
    };
    let temporary = |t: i64| store.mem_is_temporary(t).unwrap_or(true);
    let ok = |req: &String, items: Vec<ReadRow>, more: Option<u64>| ReadReply {
        req: req.clone(),
        allowed: true,
        refused: None,
        items,
        more,
    };
    match want {
        ReadWant::SessionSearch { req, query, limit } => {
            let q = query.to_lowercase();
            let items = store
                .threads()
                .unwrap_or_default()
                .into_iter()
                .filter(|t| t.title.to_lowercase().contains(&q) && !temporary(t.id))
                .take(*limit as usize)
                .map(|t| ReadRow {
                    source: "session".into(),
                    thread: Some(t.id.to_string()),
                    role: None,
                    text: clean(
                        &super::sanitize::Hide::for_thread(store, t.id, home),
                        &t.title,
                    ),
                    at: t.updated_at,
                })
                .collect();
            ok(req, items, None)
        }
        ReadWant::SessionPage {
            req,
            thread,
            cursor,
        } => {
            let Some(tid) = thread
                .parse::<i64>()
                .ok()
                .filter(|t| store.thread(*t).ok().flatten().is_some())
            else {
                return ReadReply::refused(req, ReadRefused::Gone);
            };
            if temporary(tid) {
                return ReadReply::refused(req, ReadRefused::LocalOnly);
            }
            let hide = super::sanitize::Hide::for_thread(store, tid, home);
            // `messages` reads 0 as "the newest page"; a remote read pages from the oldest, so 0 starts below every id.
            let after = if *cursor == 0 { -1 } else { *cursor as i64 };
            let ms = store
                .messages(tid, after, MAX_READ_ITEMS as i64 + 1)
                .unwrap_or_default();
            let page = &ms[..ms.len().min(MAX_READ_ITEMS)];
            let more = (ms.len() > MAX_READ_ITEMS)
                .then(|| page.last().map(|m| m.id as u64))
                .flatten();
            let items = page
                .iter()
                .filter(|m| m.kind == "text" && matches!(m.role.as_str(), "user" | "agent"))
                .map(|m| ReadRow {
                    source: "session".into(),
                    thread: Some(thread.clone()),
                    role: Some(m.role.clone()),
                    text: clean(&hide, &m.body),
                    at: m.created_at,
                })
                .collect();
            ok(req, items, more)
        }
        ReadWant::Brain { req, query, limit } => {
            let hide = super::sanitize::Hide::new(None, "", Some(home));
            let me = sequence_core::memlayers::Who::Person("me".into());
            let items = store
                .mem_search(&me, &sequence_core::memlayers::Place::default(), query)
                .unwrap_or_default()
                .into_iter()
                .filter(|(e, _)| !e.local_only)
                .take(*limit as usize)
                .map(|(e, _)| ReadRow {
                    source: "brain".into(),
                    thread: None,
                    role: Some(e.source.clone()),
                    text: clean(&hide, &e.text),
                    at: e.updated_at,
                })
                .collect();
            ok(req, items, None)
        }
    }
}

/// `remote_access` (S10): what `device` may read of this computer's own memory — `true` an allowed grant, `false`
/// a signed never, null not asked; plus its parked reads waiting on this person's card.
pub fn remote_access(p: P<'_>, device: String) -> R<Value> {
    let key = KeyId::from_hex(&device).ok_or("that key does not check out")?;
    p.with(|m| {
        let (session_body, brain, held) = m.remote_access(&key);
        Ok(json!({
            "device": device,
            "session_body": session_body,
            "brain": brain,
            "held": held.iter().map(|h| json!({
                "req": h.want.req(),
                "scope": h.want.scope().name(),
                "at": h.at,
            })).collect::<Vec<_>>(),
        }))
    })
}

/// `remote_access_set` (S10): `allow` or deny `scope` ("session_body" | "brain") for `device`, signed by this
/// computer's key; parked reads of that scope are answered (allow) or refused (deny) at once.
pub fn remote_access_set(p: P<'_>, device: String, scope: String, allow: bool) -> R<Value> {
    let key = KeyId::from_hex(&device).ok_or("that key does not check out")?;
    let scope = match scope.as_str() {
        "session_body" => ReadScope::SessionBody,
        "brain" => ReadScope::Brain,
        _ => return Err("scope is session_body or brain".into()),
    };
    p.with(|m| {
        m.remote_access_set(&key, scope, allow, now_ms());
        Ok(json!({ "ok": true }))
    })
}

/// `remote_read_once` (S10): answer the parked read `req` this once — no grant is written.
pub fn remote_read_once(p: P<'_>, req: String) -> R<Value> {
    p.with(|m| {
        m.remote_read_once(&req, now_ms());
        Ok(json!({ "ok": true }))
    })
}

/// A fresh read id: random, so a reply cannot be guessed and two reads in one millisecond never share one.
fn read_req() -> String {
    let mut b = [0u8; 12];
    getrandom::fill(&mut b).expect("the OS random source");
    format!("rr-{}", seq_peer::id::hex(&b))
}

/// One remote read to a linked computer: mints the `req`, sends the want on the link's chat, and answers with
/// `{ req, device }` — the reply arrives on `peer://read_reply` and `remote_read_reply` takes it once.
fn remote_read_send(p: P<'_>, device: &str, want: ReadWant) -> R<Value> {
    let key = KeyId::from_hex(device).ok_or("that key does not check out")?;
    p.with(|m| {
        if !m.is_linked(device) {
            return Err("that computer is unlinked".into());
        }
        if m.remote_read(&key, want.clone(), now_ms()) {
            Ok(json!({ "req": want.req(), "device": device }))
        } else {
            Err("the link's chat is not live here".into())
        }
    })
}

/// `remote_session_search` (S10): search `device`'s own session index (bounded rows of {thread, text, at}).
pub fn remote_session_search(
    p: P<'_>,
    device: String,
    query: String,
    limit: Option<u32>,
) -> R<Value> {
    let req = read_req();
    let want = ReadWant::SessionSearch {
        req,
        query,
        limit: limit.unwrap_or(8).clamp(1, MAX_READ_ITEMS as u32),
    };
    remote_read_send(p, &device, want)
}

/// `remote_session_read` (S10): the page of `device`'s session `thread` after `cursor` (0 starts; `more` is the
/// next cursor).
pub fn remote_session_read(
    p: P<'_>,
    device: String,
    thread: String,
    cursor: Option<u64>,
) -> R<Value> {
    let req = read_req();
    let want = ReadWant::SessionPage {
        req,
        thread,
        cursor: cursor.unwrap_or(0),
    };
    remote_read_send(p, &device, want)
}

/// `remote_brain_query` (S10): query `device`'s own brain; every row carries its provenance ({device, source}).
pub fn remote_brain_query(p: P<'_>, device: String, query: String, limit: Option<u32>) -> R<Value> {
    let req = read_req();
    let want = ReadWant::Brain {
        req,
        query,
        limit: limit.unwrap_or(8).clamp(1, MAX_READ_ITEMS as u32),
    };
    remote_read_send(p, &device, want)
}

/// `remote_read_reply` (S10): the reply a sent read collected, taken once; null while it is still out.
pub fn remote_read_reply(p: P<'_>, req: String) -> R<Value> {
    p.with(|m| Ok(json!({ "reply": m.read_reply(&req) })))
}
/// Whether the person on a live link is noted as seen now: once every half minute for each key. The roster reads
/// last seen against five minutes, and noting it is a committed write a busy chat would pay on every frame.
fn seen_due(seen: &mut std::collections::HashMap<KeyId, i64>, key: KeyId, now: i64) -> bool {
    let due = seen.get(&key).is_none_or(|at| now - at >= 30_000);
    if due {
        seen.insert(key, now);
    }
    due
}

/// Earliest time a currently connected peer's contact-seen refresh is due (`None` when no peer is connected).
fn seen_next_deadline(
    seen: &std::collections::HashMap<KeyId, i64>,
    links: &[super::net::PeerLinkView],
) -> Option<i64> {
    links
        .iter()
        .filter_map(|l| seen.get(&l.key).map(|at| at.saturating_add(30_000)))
        .min()
}

/// The events that can change the always-on watcher's want(): the device list, and `peers://status` — a
/// computer that dials at the transport layer alone never touches `devices://changed`, but the status carries
/// the live links (`net.peers()`) that presence reads.
fn wakes_alwayson(name: &str) -> bool {
    name == "devices://changed" || name == "peers://status"
}

#[cfg(test)]
mod placed_tests;

#[cfg(test)]
mod room_log_tests;

#[cfg(test)]
mod tests {
    use super::*;

    /// A folder another of the person's computers placed a run in here runs only where the env channel shares: under
    /// the home and the projects, never a secret place. A run with no placed folder is not asked (its folder is the
    /// link's work folder, picked on this computer).
    #[test]
    fn a_placed_folder_runs_only_where_this_computer_shares() {
        use seq_peer::social::DevicePlace;
        let dir = tempfile::tempdir().unwrap();
        let (home, work, elsewhere) = (
            dir.path().join("home"),
            dir.path().join("work").join("app"),
            dir.path().join("elsewhere"),
        );
        let ssh = home.join(".ssh");
        for d in [&home, &work, &elsewhere, &ssh] {
            std::fs::create_dir_all(d).unwrap();
        }
        let roots =
            || sequence_core::envapi::Roots::new(Some(&home), std::slice::from_ref(&work), &[]);
        let placed = DevicePlace {
            folder: Some("picked there".into()),
            repo: None,
            ..Default::default()
        };
        assert_eq!(placed_refusal(roots, &placed, &work), None, "a project");
        assert_eq!(
            placed_refusal(roots, &placed, &home.join("..").join("home")),
            None,
            "the home"
        );
        for (folder, what) in [(&ssh, "a secret place"), (&elsewhere, "outside")] {
            let why = placed_refusal(roots, &placed, folder);
            assert!(
                why.as_deref().is_some_and(|w| !w.is_empty()),
                "{what}: {why:?}"
            );
        }
        let unplaced = DevicePlace::default();
        assert_eq!(
            placed_refusal(roots, &unplaced, &elsewhere),
            None,
            "not placed"
        );
    }

    /// A linked computer's line and reply land in the thread that asked (the side thread's parent),
    /// each once; one with no asking thread here lands nowhere.
    #[test]
    fn a_linked_computers_line_and_reply_are_kept_once_in_the_asking_thread() {
        let s = sequence_core::Store::memory_db().unwrap();
        let pinned = s.create_thread("Pinned", "claude", None).unwrap();
        let (side, _) = s
            .create_remote_task("Ask", "claude", pinned, None, "first", "")
            .unwrap();
        let line = json!({ "chat_id": "dev-1", "thread_id": side, "role": "user", "host_seq": 4, "text": "second" });
        let reply = json!({ "chat_id": "dev-1", "thread_id": side, "role": "agent", "run": "own-t2-claude", "text": "done" });
        assert!(keep_device_line(&s, &line).is_some_and(|(t, ..)| t == pinned));
        assert!(keep_device_line(&s, &reply).is_some_and(|(t, ..)| t == pinned));
        assert_eq!(keep_device_line(&s, &line), None, "a replayed line");
        assert_eq!(keep_device_line(&s, &reply), None, "a replayed reply");
        let mut lost = line.clone();
        lost["thread_id"] = Value::Null;
        lost["host_seq"] = json!(5);
        assert_eq!(keep_device_line(&s, &lost), None, "no asking thread");
        let rows: Vec<(String, String)> = (s.messages(pinned, 0, 10).unwrap().into_iter())
            .map(|m| (m.role, m.body))
            .collect();
        assert_eq!(
            rows,
            vec![
                ("user".into(), "second".into()),
                ("agent".into(), "done".into())
            ]
        );
    }

    /// The receipt a friend gets covers the run that just ended, not the thread's earlier ones, and names a written
    /// file inside the project or not at all: no path of this computer leaves it.
    #[test]
    fn a_peers_receipt_is_this_run_only_and_names_no_path_of_this_computer() {
        use sequence_core::event::{StepKind, StepStatus};
        use sequence_core::runlog::{self, RunLog};
        let dir = std::env::temp_dir().join(format!("seq-peer-receipt-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let project = dir.join("project");
        std::fs::create_dir_all(&project).unwrap();
        let store = Mutex::new(
            sequence_core::Store::memory_db()
                .unwrap()
                .with_runlog(dir.join("runlogs")),
        );
        let log = RunLog::at(dir.join("runlogs"));
        let wrote = |target: String| {
            let step = sequence_core::AgentEvent::Step {
                place: None,
                kind: StepKind::Tool,
                label: "Wrote".into(),
                target,
                status: StepStatus::Running,
                id: None,
                detail: None,
                added: None,
                removed: None,
                patch: None,
                exit_code: None,
                output_hash: None,
                duration_ms: None,
                output: None,
                output_bytes: None,
                tool: None,
                result: None,
            };
            log.append(7, runlog::from_event("claude", &step).unwrap())
                .unwrap();
        };
        assert!(
            run_receipt_for_peers(&store, 7, &project).is_none(),
            "no run yet"
        );
        log.append(7, runlog::user_record_by("claude", "earlier", None))
            .unwrap();
        wrote(project.join("old.rs").to_string_lossy().into_owned());
        log.append(7, runlog::user_record_by("claude", "now", Some("alex")))
            .unwrap();
        wrote(
            project
                .join("src")
                .join("a.rs")
                .to_string_lossy()
                .into_owned(),
        );
        wrote("docs/b.md".into());
        wrote(dir.join("elsewhere.txt").to_string_lossy().into_owned());
        wrote("../up.txt".into());
        let r = run_receipt_for_peers(&store, 7, &project).unwrap();
        assert_eq!(
            r.files_written,
            ["src/a.rs", "docs/b.md", "outside the project"]
        );
        assert_eq!(r.tool_calls.get("Wrote"), Some(&4));
        assert_eq!(r.asked_by.as_deref(), Some("alex"));
        let sent = crate::json_to_string(&r).unwrap();
        assert!(
            !sent.contains(&*dir.to_string_lossy()) && !sent.contains("old.rs"),
            "{sent}"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_live_link_is_noted_as_seen_once_every_half_minute_for_each_key() {
        let (a, b) = (KeyId([1; 32]), KeyId([2; 32]));
        let mut seen = std::collections::HashMap::new();
        assert!(seen_due(&mut seen, a, 1_000), "the first frame");
        assert!(!seen_due(&mut seen, a, 1_020) && !seen_due(&mut seen, a, 30_999));
        assert!(seen_due(&mut seen, b, 1_020), "another person's link");
        assert!(seen_due(&mut seen, a, 31_000) && !seen_due(&mut seen, a, 31_001));
        assert!(30_000 * 2 < sequence_core::teamview::ONLINE_SECS as i64 * 1000);
    }

    #[test]
    fn remote_done_and_exit_are_not_forwarded_before_the_store_receipt() {
        assert!(!remote_event_is_nonterminal(
            &json!({ "type": "done", "summary": "finished" })
        ));
        assert!(!remote_event_is_nonterminal(
            &json!({ "type": "exit", "code": 0 })
        ));
        assert!(remote_event_is_nonterminal(
            &json!({ "type": "text", "delta": "working" })
        ));
    }

    #[test]
    fn absent_or_future_peer_outcome_is_not_authoritative() {
        assert!(typed_peer_outcome(&json!(null)).is_none());
        assert!(typed_peer_outcome(&json!({"kind":"future_kind","reason":"future"})).is_none());
        assert_eq!(
            typed_peer_outcome(&json!({"kind":"stopped"})).unwrap().kind,
            PeerOutcomeKind::Stopped
        );
    }

    #[test]
    fn peer_terminal_status_uses_driver_outcome_not_exit_code_alone() {
        use seq_providers::failover::Outcome;
        use sequence_core::AgentEvent;

        let exit_zero = Some(AgentEvent::Exit {
            code: Some(0),
            duration_ms: 12,
            stderr_tail: String::new(),
            termination: None,
        });
        let (failed_outcome, failed) = peer_terminal_events(
            Some(Outcome::Failed("session ended".into())),
            exit_zero.clone(),
            false,
            false,
        );
        assert_eq!(failed_outcome.kind, PeerOutcomeKind::Failed);
        assert!(matches!(failed.first(), Some(AgentEvent::Error { .. })));
        assert!(matches!(
            failed.last(),
            Some(AgentEvent::Exit { code: Some(1), .. })
        ));

        let (limited_outcome, limited) = peer_terminal_events(
            Some(Outcome::Limit("limit reached".into())),
            exit_zero.clone(),
            false,
            false,
        );
        assert_eq!(limited_outcome.kind, PeerOutcomeKind::Limited);
        assert!(matches!(
            limited.last(),
            Some(AgentEvent::Exit { code: Some(1), .. })
        ));
        let (stopped_outcome, stopped) =
            peer_terminal_events(Some(Outcome::Stopped), exit_zero.clone(), false, false);
        assert_eq!(stopped_outcome.kind, PeerOutcomeKind::Stopped);
        assert_eq!(stopped.len(), 1, "Stop does not synthesize a failure event");
        assert!(matches!(
            stopped.last(),
            Some(AgentEvent::Exit {
                code: Some(0),
                termination: Some(sequence_core::ExitTermination::Stopped),
                ..
            })
        ));
        let (unknown_outcome, unknown) =
            peer_terminal_events(None, exit_zero.clone(), false, false);
        assert_eq!(unknown_outcome.kind, PeerOutcomeKind::Unknown);
        assert!(matches!(
            unknown.last(),
            Some(AgentEvent::Exit { code: Some(1), .. })
        ));

        let (finished_outcome, finished) = peer_terminal_events(
            Some(Outcome::Finished),
            Some(AgentEvent::Exit {
                code: Some(1),
                duration_ms: 22,
                stderr_tail: "tail".into(),
                termination: None,
            }),
            false,
            false,
        );
        assert_eq!(finished_outcome.kind, PeerOutcomeKind::Finished);
        assert!(matches!(finished.last(), Some(AgentEvent::Exit { code: Some(0), duration_ms: 22, .. })),
            "the verified Finished outcome controls the network terminal, not a provisional exit marker");

        let (contradictory, contradictory_events) =
            peer_terminal_events(Some(Outcome::Finished), exit_zero.clone(), true, true);
        assert_eq!(contradictory.kind, PeerOutcomeKind::Failed);
        assert!(matches!(
            contradictory_events.last(),
            Some(AgentEvent::Exit { code: Some(1), .. })
        ));

        let (_, legacy_exit_only) = peer_terminal_events(None, exit_zero.clone(), false, false);
        assert!(
            matches!(
                legacy_exit_only.last(),
                Some(AgentEvent::Exit { code: Some(1), .. })
            ),
            "Exit(0) without structured outcome or Done is insufficient for success"
        );
        let (legacy_outcome, legacy_success) =
            peer_terminal_events(None, exit_zero.clone(), false, true);
        assert_eq!(legacy_outcome.kind, PeerOutcomeKind::Finished);
        assert!(matches!(legacy_success.last(), Some(AgentEvent::Exit { code: Some(0), .. })),
            "a subprocess fallback succeeds only with both its Done marker and successful process exit");
        let (_, legacy_with_error) = peer_terminal_events(None, exit_zero, true, true);
        assert!(
            matches!(
                legacy_with_error.last(),
                Some(AgentEvent::Exit { code: Some(1), .. })
            ),
            "an earlier failure keeps the fallback failed despite Done and Exit(0)"
        );
    }

    #[test]
    fn without_a_peer_network_every_command_says_not_connected_yet() {
        let p = PeersApp::off("this build has no peer network");
        let e = p.with(|m| Ok(m.notice())).unwrap_err();
        assert_eq!(e, "not connected yet: this build has no peer network");
        assert!(!p.running());
        // The UI reads that answer as "not connected yet" (peopleapi.ts tauriPeople).
        assert!(e.starts_with(NOT_CONNECTED));
    }

    #[test]
    fn with_a_machine_the_commands_reach_it() {
        let net = super::super::net::MemNetwork::new();
        let factory: super::super::machine::NetFactory = Box::new(move |id, _| {
            Ok(Box::new(net.join(id.key())) as Box<dyn super::super::net::Net>)
        });
        let m = Machine::with_db(
            super::super::store::PeerDb::memory().unwrap(),
            &super::super::testing::MemVault::default(),
            "Alex",
            factory,
            1,
        )
        .unwrap();
        let p = PeersApp::on(m);
        assert!(p.running());
        let n = p.with(|m| Ok(m.notice())).unwrap();
        assert_eq!(n["text"], seq_peer::RISK_NOTICE);
        assert_eq!(n["given"], Value::Null);
    }

    /// One linked computer has at most so many threads open here for the threads it asks from. Past that a new asking
    /// thread is refused in words that say what to do and nothing is made; one deleted here gives its place back, and so
    /// does one archived here; a known asking thread still runs; another link has room of its own.
    #[test]
    fn a_link_has_at_most_so_many_threads_open_here() {
        use super::super::machine::MAX_ASKED_THREADS;
        let peers = lone_peers();
        let store = Mutex::new(sequence_core::Store::memory_db().unwrap());
        let dir = tempfile::tempdir().unwrap();
        let from = |chat: &str, uid: &str| RunRequest {
            chat_id: chat.into(),
            run: format!("r-{uid}"),
            provider: "claude".into(),
            pilot: None,
            envelope: None,
            prompt: seq_peer::PeerPrompt {
                chat_id: chat.into(),
                message_id: format!("m-{uid}"),
                agent: "claude".into(),
                from: "bo".into(),
                from_name: "Bo".into(),
                from_key: seq_peer::id::Identity::from_seed(&[2; 32]).key(),
                billed_to: "bo".into(),
                text: "hi".into(),
                hops: 0,
                own: true,
                chain: vec!["bo".into()],
                origin_unknown: false,
                root_run: String::new(),
                settings: RunSettings::default(),
                pilot_envelope: None,
            },
            project: Some(dir.path().to_path_buf()),
            place: seq_peer::social::DevicePlace {
                thread: Some(uid.into()),
                title: Some(uid.into()),
                folder: None,
                repo: None,
            },
            fetch: FetchConfig::default(),
            hosted: true,
        };
        let open = |chat: &str, uid: &str| {
            run_thread(&peers, &store, &from(chat, uid), "claude", dir.path())
        };
        let count = || store.lock().unwrap().threads().unwrap().len();
        let threads: Vec<i64> = (0..MAX_ASKED_THREADS)
            .map(|i| open("dev-a", &format!("u{i}")).unwrap())
            .collect();
        assert!(open("dev-a", "one-more").is_err(), "full");
        assert_eq!(count(), MAX_ASKED_THREADS, "nothing made past it");
        store.lock().unwrap().discard_thread(threads[0]).unwrap();
        let more = open("dev-a", "one-more").expect("a deleted thread gives its place back");
        let why = open("dev-a", "two-more").unwrap_err();
        assert!(why.contains(&MAX_ASKED_THREADS.to_string()), "{why}");
        assert!(why.contains("Archive or delete one of them there"), "{why}");
        (store.lock().unwrap())
            .set_archived(threads[1], true, sequence_core::store::ArchiveSource::Menu)
            .unwrap();
        assert!(
            open("dev-a", "two-more").is_ok(),
            "an archived thread gives its place back"
        );
        assert_eq!(open("dev-a", "three-more").unwrap_err(), why, "full again");
        assert_eq!(
            open("dev-a", "u3"),
            Ok(threads[3]),
            "a known asking thread still runs"
        );
        assert_eq!(open("dev-a", "one-more"), Ok(more));
        assert!(open("dev-b", "u0").is_ok(), "another link's room");
    }

    /// Peer chats on a machine of their own, on a network nobody else is on.
    fn lone_peers() -> Peers {
        let net = super::super::net::MemNetwork::new();
        let factory: super::super::machine::NetFactory = Box::new(move |id, _| {
            Ok(Box::new(net.join(id.key())) as Box<dyn super::super::net::Net>)
        });
        let m = Machine::with_db(
            super::super::store::PeerDb::memory().unwrap(),
            &super::super::testing::MemVault::default(),
            "Home",
            factory,
            1,
        )
        .unwrap();
        Arc::new(PeersApp::on(m))
    }

    /// A thread just made for a new asking thread's run is kept once, or goes again: refused because the link took its
    /// last place meanwhile, and made by a second ask from the same asking thread at the same time as the first, whose
    /// thread the run uses instead.
    #[test]
    fn a_thread_made_for_an_ask_and_not_kept_goes_again() {
        use super::super::machine::MAX_ASKED_THREADS;
        let peers = lone_peers();
        let store = Mutex::new(sequence_core::Store::memory_db().unwrap());
        let none = std::collections::BTreeSet::new();
        let made = |title: &str| {
            (store.lock().unwrap())
                .create_thread_as(title, "claude", None, "member", None)
                .unwrap()
        };
        let alive = |t: i64| store.lock().unwrap().thread(t).unwrap().is_some();
        peers
            .with(|m| {
                for i in 0..MAX_ASKED_THREADS {
                    let uid = format!("u{i}");
                    m.set_thread_asked("dev-a", "claude", Some(&uid), 10_000 + i as i64, &none)?;
                }
                Ok(())
            })
            .unwrap();
        let t = made("one-more");
        let why = keep_asked(
            &peers,
            &store,
            ("dev-a", "claude", Some("one-more")),
            t,
            &none,
        )
        .unwrap_err();
        assert!(why.contains("Archive or delete one of them there"), "{why}");
        assert!(!alive(t), "the refused thread is gone");
        let first = made("first");
        let asks = ("dev-b", "claude", Some("u-new"));
        assert_eq!(keep_asked(&peers, &store, asks, first, &none), Ok(first));
        let second = made("second");
        assert_eq!(
            keep_asked(&peers, &store, asks, second, &none),
            Ok(first),
            "the run uses the thread kept first"
        );
        assert!(alive(first) && !alive(second), "the second goes");
    }

    // Changed contract (#1676): the answer used to send every message kind unscrubbed and filtered a memory scope
    // ("local") that nothing writes; it now carries conversation text only, folders hidden and secrets redacted, from
    // the oldest page, and the brain is the person's own layered notes without `local_only` ones.
    #[test]
    fn a_remote_read_answer_carry_only_bounded_rows_and_no_local_memory() {
        let home = Path::new("/Users/al");
        let store = sequence_core::store::Store::memory_db().unwrap();
        let tid = store
            .create_thread("deploy runbook", "claude", None)
            .unwrap();
        for i in 0..(MAX_READ_ITEMS + 5) {
            store
                .add_message(tid, "agent", "text", &format!("step {i}"))
                .unwrap();
        }
        let page = |cursor| {
            answer_read(
                &store,
                home,
                &ReadWant::SessionPage {
                    req: "p".into(),
                    thread: tid.to_string(),
                    cursor,
                },
            )
        };
        let first = page(0);
        assert!(first.allowed && first.valid());
        assert_eq!(
            first.items.len(),
            MAX_READ_ITEMS,
            "pages stay under the wire cap"
        );
        assert_eq!(
            first.items[0].text, "step 0",
            "a read pages from the oldest"
        );
        let second = page(first.more.expect("the next page is named"));
        assert_eq!(second.items.len(), 5);
        assert_eq!(second.items[0].text, format!("step {MAX_READ_ITEMS}"));
        assert_eq!(second.more, None);

        let gone = answer_read(
            &store,
            home,
            &ReadWant::SessionPage {
                req: "g".into(),
                thread: "not-a-thread".into(),
                cursor: 0,
            },
        );
        assert_eq!(gone.refused, Some(ReadRefused::Gone));

        let big = "y".repeat(MAX_READ_ROW_BYTES + 50);
        store.add_message(tid, "agent", "text", &big).unwrap();
        assert!(page(0)
            .items
            .iter()
            .chain(&page(first.more.unwrap()).items)
            .all(|i| i.text.len() <= MAX_READ_ROW_BYTES));
    }

    #[test]
    fn a_session_page_carries_conversation_text_with_folders_hidden_and_secrets_redacted() {
        let home = Path::new("/Users/al");
        let store = sequence_core::store::Store::memory_db().unwrap();
        let tid = store.create_thread("keys", "claude", None).unwrap();
        store
            .add_message(tid, "user", "text", "open /Users/al/notes/plan.md")
            .unwrap();
        store
            .add_message(
                tid,
                "agent",
                "text",
                "token sk-ant-api03-abcdefghijklmnopqrstuvwxyz0123456789 found",
            )
            .unwrap();
        store
            .add_message(tid, "agent", "approval", "run rm in /Users/al/code")
            .unwrap();
        store.add_message(tid, "system", "exit", "exit 0").unwrap();
        let r = answer_read(
            &store,
            home,
            &ReadWant::SessionPage {
                req: "p".into(),
                thread: tid.to_string(),
                cursor: 0,
            },
        );
        let texts: Vec<&str> = r.items.iter().map(|i| i.text.as_str()).collect();
        assert_eq!(
            texts.len(),
            2,
            "approvals and run records stay here: {texts:?}"
        );
        assert_eq!(texts[0], "open ~/notes/plan.md");
        assert!(!texts[1].contains("sk-ant-api03"), "{}", texts[1]);

        store.mem_set_temporary(tid, true).unwrap();
        let t = answer_read(
            &store,
            home,
            &ReadWant::SessionPage {
                req: "t".into(),
                thread: tid.to_string(),
                cursor: 0,
            },
        );
        assert_eq!(t.refused, Some(ReadRefused::LocalOnly));
        let found = answer_read(
            &store,
            home,
            &ReadWant::SessionSearch {
                req: "s".into(),
                query: "keys".into(),
                limit: 8,
            },
        );
        assert!(found.items.is_empty(), "a temporary chat is not listed");
    }

    #[test]
    fn a_brain_read_is_the_persons_own_notes_never_local_only_ones() {
        use sequence_core::memlayers::{Layer, MemOpts, Place, Who};
        let home = Path::new("/Users/al");
        let store = sequence_core::store::Store::memory_db().unwrap();
        let me = Who::Person("me".into());
        let at = Place::default();
        store
            .mem_remember(
                &me,
                &at,
                Layer::Person,
                "deploys are on friday",
                &MemOpts::default(),
            )
            .unwrap();
        let only_here = MemOpts {
            local_only: true,
            ..MemOpts::default()
        };
        store
            .mem_remember(
                &me,
                &at,
                Layer::Person,
                "deploys of the vault stay on this desk",
                &only_here,
            )
            .unwrap();
        store
            .remember("project", "old", "deploys from the legacy table", "a")
            .unwrap();
        let r = answer_read(
            &store,
            home,
            &ReadWant::Brain {
                req: "b".into(),
                query: "deploys".into(),
                limit: 8,
            },
        );
        let texts: Vec<&str> = r.items.iter().map(|i| i.text.as_str()).collect();
        assert_eq!(texts, vec!["deploys are on friday"]);
        assert_eq!(r.items[0].source, "brain");
    }

    /// Share-thread S2: two runs in one shared folder go one after the other (the same folder by another spelling
    /// too); a run in another folder does not wait (the positive control).
    #[test]
    fn runs_in_one_shared_folder_take_turns_and_other_folders_do_not_wait() {
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_time()
            .build()
            .unwrap();
        let (one, other) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
        rt.block_on(async {
            let wait = Duration::from_millis(50);
            let first = folder_turn(one.path()).await;
            let same = one.path().join(".");
            assert!(
                tokio::time::timeout(wait, folder_turn(&same))
                    .await
                    .is_err(),
                "a second run in the same folder waits"
            );
            assert!(
                tokio::time::timeout(wait, folder_turn(other.path()))
                    .await
                    .is_ok(),
                "a run in another folder does not"
            );
            drop(first);
            assert!(
                tokio::time::timeout(wait, folder_turn(one.path()))
                    .await
                    .is_ok(),
                "the next run starts when the first ends"
            );
        });
    }

    /// What an ask to a linked computer sends: the turn's own pick as it is; with no model in it, the default-model order
    /// on this computer, where the label is: the Pilot's own, then Settings' default for its provider (the thread's
    /// workspace, then Main), then its first listed model. Never none, so the computer that runs never picks its own.
    #[test]
    fn an_ask_to_a_linked_computer_sends_the_model_its_label_names() {
        use crate::peers::devices::DevicePick;
        let s = sequence_core::Store::memory_db().unwrap();
        let thread = s.create_thread("work", "claude", None).unwrap();
        let mate = |model: Option<&str>| -> sequence_core::teammates::Teammate {
            let key = "ab".repeat(32);
            serde_json::from_value(json!({ "id": "home", "name": "Home", "agent": "claude", "model": model, "device": { "key": key, "name": "Studio" } })).unwrap()
        };
        let sent = |t: &sequence_core::teammates::Teammate, pick: Option<&DevicePick>| {
            device_pick(&s, thread, t, pick).map(|p| (p.provider, p.model))
        };
        let is = |p: &str, m: &str| Some((p.to_string(), Some(m.to_string())));
        let first = sequence_core::providers::registry()
            .provider("claude")
            .unwrap()
            .models[0]
            .id
            .clone();
        assert_eq!(
            sent(&mate(None), None),
            is("claude", &first),
            "nothing set: the first listed"
        );
        let set = json!({ "default_model": { "provider": "claude", "model": "sonnet" } });
        s.app_settings_set(None, &set).unwrap();
        assert_eq!(
            sent(&mate(None), None),
            is("claude", "sonnet"),
            "Settings' default"
        );
        assert_eq!(
            sent(&mate(Some("opus")), None),
            is("claude", "opus"),
            "the Pilot's own first"
        );
        let codex = DevicePick {
            provider: "codex".into(),
            model: None,
            effort: None,
        };
        let codex_first = sequence_core::providers::registry()
            .provider("codex")
            .unwrap()
            .models[0]
            .id
            .clone();
        assert_eq!(
            sent(&mate(None), Some(&codex)),
            is("codex", &codex_first),
            "a picked provider with no model: its first"
        );
        let picked = DevicePick {
            provider: "codex".into(),
            model: Some("gpt-6-sol".into()),
            effort: Some("high".into()),
        };
        let kept = device_pick(&s, thread, &mate(Some("opus")), Some(&picked)).unwrap();
        assert_eq!(
            (
                kept.provider.as_str(),
                kept.model.as_deref(),
                kept.effort.as_deref()
            ),
            ("codex", Some("gpt-6-sol"), Some("high")),
            "the turn's own pick, as it is"
        );
    }

    /// "Agent default" picked on a thread reaches the computer that runs as the agent's first listed model, never
    /// Settings' default or the Pilot's own: the pick keeps the agent with no model (`turn_clear_model`). Control: with no
    /// pick at all, Settings' model is sent.
    #[test]
    fn an_agent_default_pick_sends_the_first_listed_model_never_settings() {
        use crate::peers::devices::DevicePick;
        let s = sequence_core::Store::memory_db().unwrap();
        let thread = s.create_thread("work", "claude", None).unwrap();
        let key = "ab".repeat(32);
        let t: sequence_core::teammates::Teammate = serde_json::from_value(json!({ "id": "home", "name": "Home", "agent": "claude", "model": "opus", "device": { "key": key, "name": "Studio" } })).unwrap();
        let set = json!({ "default_model": { "provider": "codex", "model": "gpt-6-sol" } });
        s.app_settings_set(None, &set).unwrap();
        let routed = DevicePick {
            provider: "codex".into(),
            model: None,
            effort: None,
        };
        let sent =
            |pick: Option<&DevicePick>| device_pick(&s, thread, &t, pick).and_then(|p| p.model);
        assert_eq!(
            sent(Some(&routed)).as_deref(),
            Some("gpt-6-sol"),
            "control: no pick, Settings' model"
        );
        s.turn_clear_model(thread, "codex").unwrap();
        assert_eq!(
            sent(Some(&routed)).as_deref(),
            Some("gpt-6.1-sol"),
            "Agent default: Codex's first listed"
        );
        s.turn_clear_model(thread, "claude").unwrap();
        assert_eq!(
            sent(None).as_deref(),
            Some("default"),
            "Agent default: Claude's first listed, not the Pilot's opus"
        );
    }

    /// A peer that connects at the transport layer alone — no device-list change — still wakes the always-on
    /// watcher: its want() reads that same presence (device_list's `online` is `net.peers()`), and the links
    /// ride on `peers://status`.
    #[test]
    fn a_transport_only_connect_wakes_the_alwayson_watcher() {
        for name in ["devices://changed", "peers://status"] {
            assert!(wakes_alwayson(name), "{name}");
        }
        for name in ["peers://team", "peer://message", ""] {
            assert!(!wakes_alwayson(name), "{name}");
        }
    }

    struct FakePumpClock {
        ms: std::sync::atomic::AtomicI64,
    }

    impl FakePumpClock {
        fn new(start_ms: i64) -> Arc<Self> {
            Arc::new(Self {
                ms: std::sync::atomic::AtomicI64::new(start_ms),
            })
        }
        fn advance(&self, ms: i64) {
            self.ms.fetch_add(ms, std::sync::atomic::Ordering::SeqCst);
        }
    }

    impl PumpClock for FakePumpClock {
        fn now_ms(&self) -> i64 {
            self.ms.load(std::sync::atomic::Ordering::SeqCst)
        }
        fn wait(&self, wake: &Wake, observed: u64, limit: Option<Duration>) -> bool {
            let until = limit.map(|d| self.now_ms().saturating_add(d.as_millis() as i64));
            loop {
                if wake.generation() != observed {
                    return true;
                }
                if until.is_some_and(|u| self.now_ms() >= u) {
                    return false;
                }
                std::thread::sleep(Duration::from_millis(1));
            }
        }
    }

    /// A deadline the pass just made did not clear stays in the past: waiting the 1 ms it used to spun the pump
    /// (review round 2 MUST-B). A past-due deadline waits at least the floor; a future one waits exactly its time.
    #[test]
    fn a_past_due_deadline_waits_the_floor_not_one_millisecond() {
        let now = 1_700_000_000_000;
        assert!(deadline_wait(now - 60_000, now) >= Duration::from_millis(250));
        assert!(deadline_wait(now, now) >= Duration::from_millis(250));
        assert_eq!(deadline_wait(now + 40, now), Duration::from_millis(40));
    }

    fn wait_passes(passes: &std::sync::atomic::AtomicU64, want: u64) {
        let end = std::time::Instant::now() + Duration::from_secs(5);
        while passes.load(std::sync::atomic::Ordering::SeqCst) < want
            && std::time::Instant::now() < end
        {
            std::thread::sleep(Duration::from_millis(2));
        }
    }

    /// A peer chat saved in `peers.db` is a room in the app's store once the pump starts, with its roster as members:
    /// the app runs the import, not only a test. A second start adds nothing.
    #[test]
    fn starting_the_pump_imports_saved_peer_chats_into_rooms() {
        use std::sync::atomic::{AtomicBool, AtomicU64, Ordering::SeqCst};
        let dir = tempfile::tempdir().unwrap();
        let store = Arc::new(Mutex::new(sequence_core::Store::memory_db().unwrap()));
        let live = crate::live::Live::new_in(
            store.clone(),
            sequence_core::approval::ApprovalHub::new(Mode::Auto).0,
            Default::default(),
            std::path::PathBuf::new(),
            std::path::PathBuf::new(),
            Arc::new(crate::NoEvents),
            dir.path().to_path_buf(),
            dir.path().to_path_buf(),
            Box::new(Vec::new),
        );
        let net = super::super::net::MemNetwork::new();
        let vault = crate::peers::testing::MemVault::default();
        let peers_dir = dir.path().join("peers");
        let n = net.clone();
        let peers = Arc::new(start_with(
            &peers_dir,
            &vault,
            Box::new(move |id, _| Ok(Box::new(n.join(id.key())))),
            "Alex",
            None,
        ));
        peers
            .with_quiet(|m| {
                m.acknowledge(1_700_000_000_000).map(|_| ())?;
                m.host_chat(
                    "c7",
                    "Launch",
                    None,
                    &[],
                    Mode::Ask,
                    None,
                    1_700_000_000_000,
                )
                .map(|_| ())
            })
            .unwrap();
        let uid = sequence_core::rooms::peer_chat_room_uid("c7");
        assert!(
            store.lock().unwrap().room_by_uid(&uid).unwrap().is_none(),
            "control: hosting alone writes no room"
        );

        let passes = Arc::new(AtomicU64::new(0));
        let stop = Arc::new(AtomicBool::new(false));
        let handle = spawn_pump_with(
            live,
            peers.clone(),
            FakePumpClock::new(1_700_000_000_000),
            passes.clone(),
            stop.clone(),
        )
        .unwrap();
        wait_passes(&passes, 1);
        {
            let s = store.lock().unwrap();
            let room = s
                .room_by_uid(&uid)
                .unwrap()
                .expect("the saved chat is a room");
            assert_eq!(room.kind, sequence_core::ids::RoomKind::Channel);
            let members = s.room_member_rows(&uid).unwrap();
            assert!(
                members.iter().any(|m| m.role == "owner"),
                "the host is the room's owner: {members:?}"
            );
        }
        stop.store(true, SeqCst);
        peers.wake().notify();
        handle.join().unwrap();
    }

    /// Ten idle minutes with no peers and nothing pending must produce zero pump passes; a real event wakes at once.
    #[test]
    fn ten_idle_minutes_with_no_peers_produce_zero_pump_passes() {
        use std::sync::atomic::{AtomicBool, AtomicU64, Ordering::SeqCst};
        let dir = tempfile::tempdir().unwrap();
        let store = Arc::new(Mutex::new(sequence_core::Store::memory_db().unwrap()));
        let live = crate::live::Live::new_in(
            store,
            sequence_core::approval::ApprovalHub::new(Mode::Auto).0,
            Default::default(),
            std::path::PathBuf::new(),
            std::path::PathBuf::new(),
            Arc::new(crate::NoEvents),
            dir.path().to_path_buf(),
            dir.path().to_path_buf(),
            Box::new(Vec::new),
        );
        let net = super::super::net::MemNetwork::new();
        let vault = crate::peers::testing::MemVault::default();
        let peers_dir = dir.path().join("peers");
        let n = net.clone();
        let peers = Arc::new(start_with(
            &peers_dir,
            &vault,
            Box::new(move |id, _| Ok(Box::new(n.join(id.key())))),
            "Idle",
            None,
        ));
        peers.with_quiet(|m| m.go_online()).unwrap();

        let clock = FakePumpClock::new(1_700_000_000_000);
        let passes = Arc::new(AtomicU64::new(0));
        let stop = Arc::new(AtomicBool::new(false));
        let handle = spawn_pump_with(
            live,
            peers.clone(),
            clock.clone(),
            passes.clone(),
            stop.clone(),
        )
        .unwrap();

        wait_passes(&passes, 1);
        // Let the wake bridge's initial startup notify settle into at most one pass.
        std::thread::sleep(Duration::from_millis(20));
        let at_start = passes.load(SeqCst);

        // Advance ten fake minutes in 2-second steps: any periodic fallback fires repeatedly.
        for _ in 0..300 {
            clock.advance(2_000);
            std::thread::sleep(Duration::from_millis(2));
        }
        let idle_passes = passes.load(SeqCst) - at_start;
        assert_eq!(
            idle_passes, 0,
            "ten idle minutes with no peers must produce zero pump passes"
        );

        // Control: a real command event still wakes the pump immediately.
        let before_event = passes.load(SeqCst);
        let _ = peers.with(|_| Ok(()));
        wait_passes(&passes, before_event + 1);
        assert!(
            passes.load(SeqCst) > before_event,
            "a real event must wake the idle peer pump at once"
        );

        stop.store(true, SeqCst);
        peers.wake().notify();
        handle.join().unwrap();
    }

    /// Pending peer state-machine deadlines (for example an open pairing code's expiry) still wake the pump on time,
    /// and once nothing remains pending the pump returns to zero idle wakeups.
    #[test]
    fn peer_pump_wakes_for_pending_deadline_and_returns_to_idle_after() {
        use std::sync::atomic::{AtomicBool, AtomicU64, Ordering::SeqCst};
        let dir = tempfile::tempdir().unwrap();
        let store = Arc::new(Mutex::new(sequence_core::Store::memory_db().unwrap()));
        let live = crate::live::Live::new_in(
            store,
            sequence_core::approval::ApprovalHub::new(Mode::Auto).0,
            Default::default(),
            std::path::PathBuf::new(),
            std::path::PathBuf::new(),
            Arc::new(crate::NoEvents),
            dir.path().to_path_buf(),
            dir.path().to_path_buf(),
            Box::new(Vec::new),
        );
        let net = super::super::net::MemNetwork::new();
        let vault = crate::peers::testing::MemVault::default();
        let peers_dir = dir.path().join("peers");
        let n = net.clone();
        let peers = Arc::new(start_with(
            &peers_dir,
            &vault,
            Box::new(move |id, _| Ok(Box::new(n.join(id.key())))),
            "Host",
            None,
        ));
        let start_ms = 1_700_000_000_000;
        peers.with_quiet(|m| m.acknowledge(start_ms)).unwrap();
        peers.with_quiet(|m| m.go_online()).unwrap();

        let clock = FakePumpClock::new(start_ms);
        let passes = Arc::new(AtomicU64::new(0));
        let stop = Arc::new(AtomicBool::new(false));
        let handle = spawn_pump_with(
            live,
            peers.clone(),
            clock.clone(),
            passes.clone(),
            stop.clone(),
        )
        .unwrap();

        wait_passes(&passes, 1);
        std::thread::sleep(Duration::from_millis(20));

        // Open a friend pairing code: its expiry becomes a real deadline on the pump.
        let before_code = passes.load(SeqCst);
        let invite = peers
            .with(|m| {
                m.create_invite(
                    "friend",
                    None,
                    false,
                    Some(seq_peer::codes::MIN_TTL_MS),
                    start_ms,
                )
            })
            .unwrap();
        let expires_at = invite["expires_at"].as_i64().unwrap();
        let ttl = expires_at - start_ms;
        assert!(ttl > 0);
        wait_passes(&passes, before_code + 1);
        let after_open = passes.load(SeqCst);

        // Before the expiry, advancing less than the pump's 60 s DEADLINE_RECONCILE wakes nothing. The old
        // ttl / 2 (150 s) crossed that reconcile, whose one wake per elapsed minute is correct (dbce09dc).
        assert!(ttl > 30_000);
        clock.advance(30_000);
        std::thread::sleep(Duration::from_millis(20));
        assert_eq!(
            passes.load(SeqCst),
            after_open,
            "pump must not wake before the pending code deadline"
        );

        // Reaching the expiry wakes the pump to expire the code.
        clock.advance(expires_at - clock.now_ms() + 1_000);
        wait_passes(&passes, after_open + 1);
        assert!(
            passes.load(SeqCst) > after_open,
            "pump must wake when a pending deadline arrives"
        );

        // Once the code expired and nothing else is pending, 10 more idle minutes wake nothing.
        let after_expiry = passes.load(SeqCst);
        for _ in 0..60 {
            clock.advance(10_000);
            std::thread::sleep(Duration::from_millis(2));
        }
        assert_eq!(
            passes.load(SeqCst) - after_expiry,
            0,
            "pump must return to zero idle wakeups once the deadline has passed"
        );

        stop.store(true, SeqCst);
        peers.wake().notify();
        handle.join().unwrap();
    }
}
