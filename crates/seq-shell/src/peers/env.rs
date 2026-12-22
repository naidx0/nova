//! The person's computers as one place, in the app: this computer tells its person's other computers about its
//! threads, projects and folders (`sequence_core::envapi`) over the sealed `env` channel (`seq_peer::env`), and asks
//! them the same ([`EnvHandle::call`]).
//!
//! It runs on its own thread once the peer node runs ([`spawn`]), on events only: the network, or a question from this
//! computer. Only the device circle is answered: the node keeps the channel to it (`Machine::sync_links`), and the
//! engine refuses any other key before a method runs.
//!
//! Once the app attaches its run engine ([`EnvHandle::attach`]), the computers also watch each other live
//! (`peers/watch.rs`): each watches the shell of every other computer of the circle (its threads' status and the
//! questions its runs wait on) and, for a thread open in a window here that runs on another computer
//! ([`EnvHandle::watch_thread`]), that thread's runs as they stream. What arrives reaches the window as the thread's own
//! `thread://event`s and [`LIVE_EVENT`]; while a thread is watched, the live stream owns its view: the end of a run is
//! told once the device sync has brought its messages here, so a finished turn shows once. When the link to a computer
//! drops, a run there reads as that computer being off ([`OFF`]), never as running.
use super::commands::{now_ms, Peers};
use super::sync::bridge;
use super::watch::{
    self, ends_run, Folded, Runs, ShellFeed, ShellItem, ShellView, Shown, ThreadFeed, ThreadItem,
    ThreadView, SHELL_WATCH, THREAD_WATCH,
};
use crate::live::{Stamped, Taps};
use seq_peer::env::{Answer, Endpoint, Note, Refusal, Serve};
use seq_peer::id::KeyId;
use seq_peer::stream::{is_boundary, StreamCursor};
use seq_peer::transport::{LinkEvent, Transport, Wake};
use sequence_core::envapi::{self, EnvShell, Here, Roots, ShellApproval};
use sequence_core::store::ThreadStatus;
use sequence_core::sync::Mutex;
use sequence_core::{AgentEvent, Store};
use serde_json::{json, Value};
use std::collections::{BTreeSet, HashMap, VecDeque};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering::SeqCst};
use std::sync::mpsc::{channel, Sender};
use std::sync::{Arc, OnceLock};
use std::time::Duration;
use watched::{go, Effect as WatchEffect, Event as WatchEvent, Watched};

/// What the window hears when a watched computer's threads change their status, or its link comes or goes.
pub const LIVE_EVENT: &str = "threads://live";
/// The status a thread reads when it was busy on a computer whose link dropped.
pub const OFF: &str = "off";
/// How long the end of a watched run waits for the device sync to bring its messages before it is told anyway.
pub const HOLD_MS: i64 = 10_000;
/// A watch that could not start is asked again after this long (or when its computer's link comes back).
const RETRY_MS: i64 = 15_000;
/// While another computer watches this one's shell, the shell is read again this often even with no run moving, then on
/// the tick after ([`on_tick`]): a reread falls just after a tick, so in practice every 15 s.
const SHELL_EVERY_MS: i64 = 10_000;
/// After a link comes back, a watch with no sign of life (an item, its end) in this long is let go and started again:
/// the cursor it sent may be lost (one sent on a session the other computer no longer has is).
const PROBE_MS: i64 = 3_000;
/// A watch held that heard nothing from its computer in this long, then on the tick after (so 15 to 20 s), asks whether
/// it is still served, and must show a sign of life in [`PING_MS`]: that computer may have restarted with no link event
/// here, and serve it no more.
const KEEP_MS: i64 = 15_000;
/// A feed that sent nothing in this long (then the next tick: each feed timed on its own) pushes an empty item: a
/// watcher that no longer holds its watch (its network started again, its stop lost, with no link event there) answers
/// with its stop. A tick shorter than [`KEEP_MS`], so a watcher served hears from it before it asks.
const IDLE_MS: i64 = 10_000;
/// A watch that asked waits this long for its answer before it is let go: as long as a question does
/// ([`seq_peer::env::TIMEOUT`]), so a computer stalled a few seconds, or an answer queued behind a large item on a relayed
/// link, does not cost every idle watch the page and run snapshots a new one sends again.
const PING_MS: i64 = seq_peer::env::TIMEOUT.as_millis() as i64;
/// What comes round on its own (a shell read again, a watch asking whether it is still served) waits for a whole tick
/// of the clock, the same on every computer: they come together, and each channel wakes for them once.
const TICK_MS: i64 = 5_000;

/// The first tick at or after `t`.
fn on_tick(t: i64) -> i64 {
    t + (TICK_MS - t.rem_euclid(TICK_MS)) % TICK_MS
}
/// An ask on a computer heard nothing from since its link came up is looked at again at most this long after the last
/// look, the first after [`seq_peer::seal::INIT_RETRY`], twice as long each time nothing came.
const LOOK_MAX: Duration = Duration::from_secs(8);

/// What the channel needs from the app's run engine to serve watches and show them ([`Side::of`]); a test gives its
/// own.
pub struct Side {
    /// The runs' events here, for the computers watching this one.
    pub taps: Arc<Taps>,
    /// Where a watched thread's events and status reach the window.
    pub events: Arc<dyn crate::Events>,
    /// The questions runs here wait on, each with the thread it is asked in.
    pub waiting: Box<dyn Fn() -> Vec<(i64, ShellApproval)> + Send + Sync>,
}

impl Side {
    /// The app's: its run engine's taps and events, and the approval hub's waiting questions by their run's thread.
    pub fn of(live: &Arc<crate::live::Live>) -> Side {
        let l = Arc::downgrade(live);
        Side {
            taps: live.taps.clone(),
            events: live.events.clone(),
            waiting: Box::new(move || {
                let Some(l) = l.upgrade() else {
                    return vec![];
                };
                let runs = l.runs.lock().unwrap_or_else(|e| e.into_inner()).clone();
                (l.hub.pending_requests().into_iter())
                    .filter_map(|q| {
                        let thread = *runs.get(&q.run_id)?;
                        Some((
                            thread,
                            ShellApproval {
                                id: q.id,
                                thread: String::new(),
                                label: q.label,
                                tool: q.tool,
                            },
                        ))
                    })
                    .collect()
            }),
        }
    }
}

/// What the window reads of the threads watched live here, by local thread id.
#[derive(Default)]
struct Seen {
    /// The status the computer that runs it says now, or [`OFF`].
    status: HashMap<i64, String>,
    /// The uids of the messages of the runs shown live: the stored copies of these wait while they are.
    uids: HashMap<i64, BTreeSet<String>>,
}

/// Windows opening (a thread) and closing (none) their watches, by token.
type Opens = Arc<Mutex<Vec<(u64, Option<i64>)>>>;

/// A window's hold on a thread it shows live ([`EnvHandle::watch_thread`]): dropping it stops the watch.
#[must_use = "the watch stops when this is dropped"]
pub struct ThreadWatch {
    copy: i64,
    token: u64,
    opens: Opens,
    open: Arc<AtomicU64>,
    wake: Wake,
}

impl ThreadWatch {
    pub fn token(&self) -> u64 {
        self.token
    }

    /// Recheck an existing hold without replacing its cursor or replaying its stream.
    pub fn check(&self) {
        lock(&self.opens).push((self.token, Some(self.copy)));
        self.wake.notify();
    }
}

impl Drop for ThreadWatch {
    fn drop(&mut self) {
        (self.opens.lock().unwrap_or_else(|e| e.into_inner())).push((self.token, None));
        self.open.fetch_sub(1, SeqCst);
        self.wake.notify();
    }
}

/// What the answering side shares: the folders under which another computer may browse, read from the store each
/// time (its projects change). The app's are `Roots::here`; a test gives its own.
pub type RootsOf = Box<dyn Fn(&Store) -> Roots + Send>;

struct Ask {
    host: KeyId,
    method: String,
    args: Value,
    reply: Sender<Answer>,
}

/// How this computer asks its person's other computers, and what its thread did.
#[derive(Clone)]
pub struct EnvHandle {
    asks: Arc<Mutex<VecDeque<Ask>>>,
    wake: Wake,
    /// Passes the thread made.
    pub passes: Arc<AtomicU64>,
    /// Calls of other computers a method answered, each counted before its answer is sent.
    pub served: Arc<AtomicU64>,
    /// Threads of this computer that other computers watch now, as of the last pass.
    pub watched: Arc<AtomicU64>,
    /// Watches this computer holds on its other computers now (their shells, the threads open here), as of the last
    /// pass.
    pub watches: Arc<AtomicU64>,
    /// Frames the channel dropped since its network started: not for a question or watch of this computer's, or from
    /// a computer outside the circle.
    pub dropped: Arc<AtomicU64>,
    /// Answers to this computer's watches it could not read: each kept what it showed before (a shell's view is not
    /// trusted and is asked again; a thread's run ends wait out [`HOLD_MS`]).
    pub unreadable: Arc<AtomicU64>,
    /// Times the watching side read the store: what the window reads of the threads watched, a held end's messages.
    pub reads: Arc<AtomicU64>,
    /// The device sync brought rows since the last pass ([`EnvHandle::synced`]).
    synced: Arc<AtomicBool>,
    side: Arc<OnceLock<Side>>,
    opens: Opens,
    /// Holds windows have open now ([`EnvHandle::watch_thread`]).
    open: Arc<AtomicU64>,
    tokens: Arc<AtomicU64>,
    seen: Arc<Mutex<Seen>>,
    #[cfg(test)]
    ledger: Arc<Mutex<Ledger>>,
    /// Tests: emulate older shell watches, feeds and machine-only preview requests.
    #[cfg(test)]
    old: Arc<AtomicBool>,
}

/// Tests: the watches the channel served and held as of its last pass.
#[cfg(test)]
#[derive(Default, Clone)]
struct Ledger {
    /// Each watch of this computer another one holds: the watcher and the watch's id.
    served: BTreeSet<(KeyId, u64)>,
    /// Each watch this computer holds on another (asked or answered): the computer watched and the id.
    held: BTreeSet<(KeyId, u64)>,
    /// Of those, the ones whose computer has shown it answers asks ([`watched::Watched::answers`]).
    answers: BTreeSet<(KeyId, u64)>,
    /// The last passes: when each ran, and what it left the channel waiting on.
    passes: VecDeque<String>,
}

impl EnvHandle {
    /// Ask the computer `host` (its key) to run `method` with `args`, waiting at most `wait` for its answer. No answer
    /// in time is `offline`.
    pub fn call(
        &self,
        host: KeyId,
        method: &str,
        args: Value,
        wait: Duration,
    ) -> Result<Value, Refusal> {
        let (tx, rx) = channel();
        self.asks
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .push_back(Ask {
                host,
                method: method.into(),
                args,
                reply: tx,
            });
        self.wake.notify();
        match rx.recv_timeout(wait) {
            Ok(Answer::Value(v)) => Ok(v),
            Ok(Answer::Refused(r)) => Err(r),
            Ok(Answer::TimedOut) | Err(_) => Err(Refusal::new(
                "offline",
                "That computer did not answer. It may be off or offline.",
            )),
        }
    }

    /// The app's run engine is here: this computer serves its runs to the computers watching it, and shows theirs.
    /// The first attach holds.
    pub fn attach(&self, side: Side) {
        let _ = self.side.set(side);
        self.wake.notify();
    }

    /// Show thread `copy` (a copy of a thread another of the person's computers runs, open in a window) live, until the
    /// hold returned is dropped. A thread this computer runs, or one it cannot name the owner of, is not watched.
    pub fn watch_thread(&self, copy: i64) -> ThreadWatch {
        let token = self.tokens.fetch_add(1, SeqCst);
        self.open.fetch_add(1, SeqCst);
        let hold = ThreadWatch {
            copy,
            token,
            opens: self.opens.clone(),
            open: self.open.clone(),
            wake: self.wake.clone(),
        };
        hold.check();
        hold
    }

    /// The device sync brought rows from another computer: a copy the shells named before it was here may read their
    /// status now. Recheck the owners of held copies, including those still waiting for a key.
    pub fn synced(&self) {
        self.synced.store(true, SeqCst);
        self.wake.notify();
    }

    /// The holds windows have open now: one per thread from another computer shown in a window.
    pub fn watching(&self) -> u64 {
        self.open.load(SeqCst)
    }

    /// The status the computer that runs thread `copy` says it has now (`running`, `waiting`, ...), [`OFF`] when it was
    /// busy and that computer's link dropped; `None` when no watch names it.
    pub fn live_status(&self, copy: i64) -> Option<String> {
        (self.seen.lock().unwrap_or_else(|e| e.into_inner()))
            .status
            .get(&copy)
            .cloned()
    }

    /// The uids of the messages of thread `copy`'s runs shown live now: a window leaves their stored copies out until
    /// the run's end is told.
    pub fn live_uids(&self, copy: i64) -> BTreeSet<String> {
        (self.seen.lock().unwrap_or_else(|e| e.into_inner()))
            .uids
            .get(&copy)
            .cloned()
            .unwrap_or_default()
    }
}

/// What the app is told for a key that is none of the person's computers.
pub const NOT_A_COMPUTER: &str = "That is not one of your computers.";
/// What the app is told before this computer's channel to the others runs.
pub const NOT_READY: &str = "Your other computers are not connected on this one yet.";

impl crate::Api {
    /// Ask the person's computer `key` (its key, in hex) to answer `command` with `args` (docs/CORE-API.md "Your
    /// computers as one place"). It waits for the answer, so the app calls it off the window's thread.
    pub fn env_call(&self, key: &str, command: &str, args: Value) -> crate::R<Value> {
        if command.starts_with("connect.") {
            return Err("Use Connect for this action".into());
        }
        if command == "capabilities" {
            let mut card = self.device_capabilities(key)?;
            if matches!(args["client"].as_str(), Some("phone" | "web" | "tablet"))
                && card.online_state == "online"
            {
                card.transport_rung = seq_peer::env::TransportRung::Relay;
            }
            return Ok(json!(card));
        }
        let host = KeyId::from_hex(key).ok_or(NOT_A_COMPUTER)?;
        let env = (self.peers().ok())
            .and_then(|p| p.env().cloned())
            .ok_or(NOT_READY)?;
        env.call(host, command, args, seq_peer::env::TIMEOUT)
            .map_err(|r| r.message)
    }
}

/// This computer answering a call: the host's commands on its peer node (`peers/host.rs`), and the methods of
/// `sequence_core::envapi` over its store, under the roots it shares.
struct Answering<'a> {
    store: &'a Mutex<Store>,
    peers: &'a Peers,
    name: String,
    roots: &'a RootsOf,
    served: &'a AtomicU64,
}

impl Serve for Answering<'_> {
    fn call(&self, method: &str, args: &Value) -> Result<Value, Refusal> {
        self.call_from(KeyId([0; 32]), method, args)
    }

    fn call_from(&self, from: KeyId, method: &str, args: &Value) -> Result<Value, Refusal> {
        self.served.fetch_add(1, SeqCst);
        if method.starts_with("connect.") {
            // Legacy Connect parses only the top-level port, ignoring the thread before dialing.
            #[cfg(test)]
            let legacy;
            #[cfg(test)]
            let args = if matches!(method, "connect.open" | "connect.preview")
                && self.peers.env().is_some_and(|h| h.old.load(SeqCst))
            {
                let port: u16 = serde_json::from_value(args["port"].clone())
                    .map_err(|e| Refusal::new("connect", e.to_string()))?;
                legacy = json!({"port":port});
                &legacy
            } else {
                args
            };
            return self
                .peers
                .connect
                .answer(self.store, self.peers, from, method, args)
                .map_err(|why| Refusal::new("connect", why));
        }
        if matches!(method, "capabilities" | "job_review" | "job_events") {
            return self
                .peers
                .with_quiet(|m| {
                    if method == "capabilities" {
                        let thin =
                            matches!(args["client"].as_str(), Some("phone" | "web" | "tablet"));
                        return Ok(json!(m.capabilities(from, thin)));
                    }
                    let id = args["id"].as_str().ok_or("Missing job id")?;
                    m.job_party(id, from)?;
                    if method == "job_review" {
                        return Ok(json!(m.job_review(id)?));
                    }
                    let after = args["after"]
                        .as_u64()
                        .and_then(|n| usize::try_from(n).ok())
                        .ok_or("Missing cursor")?;
                    let events = m.job_events(id, after)?;
                    Ok(json!({"events":events,"cursor":after+events.len()}))
                })
                .map_err(|e| Refusal::new("invalid", e));
        }
        if let Some(done) = super::host::answer(self.peers, method, args) {
            return done;
        }
        // A chat moving here from another of the person's computers (`host_move.rs`).
        if let Some(r) = super::host_move::answer(self.peers, from, method, args) {
            return r;
        }
        let roots = (self.roots)(&self.store.lock().unwrap_or_else(|e| e.into_inner()));
        let here = Here {
            name: &self.name,
            roots: &roots,
        };
        envapi::call(self.store, &here, method, args).map_err(|e| Refusal::new(e.code, e.message))
    }
}

/// Run the channel for a running peer node: its own thread, on events only. `None` when peer chats are off.
pub fn spawn(store: Arc<Mutex<Store>>, peers: Peers, roots: RootsOf) -> Option<EnvHandle> {
    if !peers.running() {
        return None;
    }
    let handle = EnvHandle {
        asks: Arc::default(),
        wake: peers.wake(),
        passes: Arc::default(),
        served: Arc::default(),
        watched: Arc::default(),
        watches: Arc::default(),
        dropped: Arc::default(),
        unreadable: Arc::default(),
        reads: Arc::default(),
        synced: Arc::default(),
        side: Arc::default(),
        opens: Arc::default(),
        open: Arc::default(),
        tokens: Arc::default(),
        seen: Arc::default(),
        #[cfg(test)]
        ledger: Arc::default(),
        #[cfg(test)]
        old: Arc::default(),
    };
    peers.set_env(handle.clone());
    let h = handle.clone();
    std::thread::Builder::new()
        .name("peer-env".into())
        .spawn(move || serve(h, store, peers, roots))
        .ok()?;
    Some(handle)
}

/// This computer as watched: one stream per run going here, and each watcher's place in what it watches.
#[derive(Default)]
struct Hosting {
    /// The runs going here so far, folded by the every-thread tap as their pumps store them.
    runs: Arc<Mutex<Runs>>,
    /// A run moved in a way the shell may show (a status, a question).
    dirty: Arc<AtomicBool>,
    /// The every-thread tap: only while another computer is in the circle (one computer pays nothing for watching).
    tap: Option<crate::live::Watch>,
    /// A thread here is watched: each event of a run wakes the channel. Else only a run's boundary does, and only
    /// while the shell is watched.
    threads_fed: Arc<AtomicBool>,
    shells_fed: Arc<AtomicBool>,
    shells: HashMap<(KeyId, u64), ShellFeed>,
    threads: HashMap<(KeyId, u64), ThreadFeed>,
    /// Watches of threads no longer here (discarded), let go when the shell was read: their watchers are told next.
    gone: Vec<(KeyId, u64)>,
    /// The shell as last read, and when.
    shell: EnvShell,
    shell_at: i64,
    /// When the feeds sent something ([`IDLE_MS`]).
    quiet: Quiet,
    /// Tests: [`EnvHandle::old`].
    #[cfg(test)]
    old: bool,
}

/// When each feed here last sent something: one that sent nothing in [`IDLE_MS`] (then the next tick) is pushed an
/// empty item.
#[derive(Default)]
struct Quiet {
    last: HashMap<(KeyId, u64), i64>,
}

impl Quiet {
    /// Feed `k` sent something at `at`.
    fn sent(&mut self, k: (KeyId, u64), at: i64) {
        self.last.insert(k, at);
    }

    /// Of the feeds `up` (their watcher's link up), those due an empty item at `at`, taken as sent then. A feed first
    /// seen counts from now; one gone, or whose watcher is away, is forgotten. A time later than now by more than a tick
    /// (the clock was set back) is due.
    fn due(&mut self, at: i64, up: impl Iterator<Item = (KeyId, u64)>) -> Vec<(KeyId, u64)> {
        let mut last = HashMap::new();
        let mut due = vec![];
        for k in up {
            let t = self.last.get(&k).copied().unwrap_or(at);
            if at >= on_tick(t + IDLE_MS) || t > at + TICK_MS {
                due.push(k);
                last.insert(k, at);
            } else {
                last.insert(k, t);
            }
        }
        self.last = last;
        due
    }

    /// When a feed is due next, as [`Quiet::due`] reads the times at `at`.
    fn next(&self, at: i64) -> Option<i64> {
        let next = |t: i64| {
            if t > at + TICK_MS {
                at
            } else {
                on_tick(t + IDLE_MS)
            }
        };
        self.last.values().map(|t| next(*t)).min()
    }
}

/// One other computer's shell, watched from here.
#[derive(Default)]
struct Shelled {
    /// Its watch ([`Watched`]): `up` once heard from since its link last came back, when what the view says holds now.
    w: Watched,
    view: ShellView,
}

/// The end of a watched run, waiting for the device sync to bring its messages.
struct Held {
    run: String,
    events: Vec<AgentEvent>,
    uids: BTreeSet<String>,
    since: i64,
}

impl Held {
    /// Whether it is told at `at`: once the store has its messages, unless `unsure` which they are, or after
    /// [`HOLD_MS`].
    fn due(&self, at: i64, unsure: bool, s: &Store) -> bool {
        let have = |u: &String| s.message_with_uid(u).ok().flatten().is_some();
        at - self.since >= HOLD_MS || (!unsure && self.uids.iter().all(have))
    }
}

/// A thread open in a window here that runs on another computer, watched.
struct Opened {
    copy: i64,
    owner: KeyId,
    uid: String,
    /// The newest message the store here holds of it, by uid: the watch starts after it.
    after: Option<String>,
    /// Its watch ([`Watched`]).
    w: Watched,
    view: ThreadView,
    /// Finished messages the computer watched has that the store here did not when the watch started.
    missing: BTreeSet<String>,
    /// The page its watch started with was not read whole (unreadable, or more than one page): `missing` may not name
    /// every message a run's end needs, so the end waits out [`HOLD_MS`].
    unsure: bool,
    held: Vec<Held>,
    /// The windows' holds on it ([`EnvHandle::watch_thread`]): one watch, however many windows show it.
    holds: BTreeSet<u64>,
    /// What the window is told at the end of the pass, once the uids it reads ([`EnvHandle::live_uids`]) moved.
    out: Vec<(Option<u64>, AgentEvent)>,
}

impl Opened {
    /// A window that opened it now reads the thread as stored: the runs going show again from what came so far, and so
    /// do runs that ended whose end waits for their messages (their stored rows are left out till then).
    fn reshow(&mut self, token: Option<u64>) {
        let runs = self.live(None);
        if !runs.is_empty() {
            self.show_again(runs, token);
        }
    }

    /// The runs shown live, but `but`, each as it came so far: those going, and those whose end is held.
    fn live(&self, but: Option<&str>) -> Vec<(String, Vec<AgentEvent>)> {
        let mut runs = self.view.going();
        for h in &self.held {
            if !runs.iter().any(|(r, _)| *r == h.run) {
                runs.extend(self.view.so_far(&h.run).map(|e| (h.run.clone(), e)));
            }
        }
        runs.retain(|(r, _)| but != Some(r.as_str()));
        runs
    }

    /// The window reads the thread again (an end), then `runs` show from what came so far.
    fn show_again(&mut self, runs: Vec<(String, Vec<AgentEvent>)>, token: Option<u64>) {
        self.out.push((token, ended()));
        for (_, so_far) in runs {
            (self.out).extend(
                so_far
                    .into_iter()
                    .filter(|e| !ends_run(e))
                    .map(|e| (token, e)),
            );
        }
    }

    /// What it showed live ends on screen (the window reads the thread as stored) and its runs are forgotten: its
    /// watch is gone. Whether anything was shown.
    fn drop_live(&mut self) -> bool {
        let shown = !self.view.going().is_empty() || !self.held.is_empty();
        if shown {
            self.out.push((None, ended()));
        }
        self.view = ThreadView::default();
        self.held.clear();
        self.missing.clear();
        self.unsure = false;
        shown
    }
}

/// What this computer watches, and the watches it is waiting to start.
#[derive(Default)]
struct Viewing {
    shells: HashMap<KeyId, Shelled>,
    /// The threads open in windows here, by copy.
    threads: HashMap<i64, Opened>,
    starting: Vec<u64>,
    /// Each link's window: direct or relayed.
    direct: HashMap<KeyId, bool>,
    /// A shell moved (an item, its link, its watch): the status the window reads is read again from the store.
    restatus: bool,
    /// A thread the shells name had no copy here when the status was last read: the device sync may bring it.
    unnamed: bool,
    /// Answers to its watches it could not read ([`EnvHandle::unreadable`]).
    unreadable: u64,
}

fn emit(side: Option<&Side>, copy: i64, token: Option<u64>, ev: &AgentEvent) {
    if let Some(side) = side {
        side.events.emit(
            "thread://event",
            json!({ "thread_id": copy, "watched": true, "watch_token":token, "watch_reset":matches!(ev, AgentEvent::Done { .. }), "event": ev }),
        );
    }
}

/// A watched thread's view ends what it shows live (the window reads the thread again).
fn ended() -> AgentEvent {
    AgentEvent::Done {
        summary: String::new(),
    }
}

/// Tell the window `events` of a run of `o`, holding the run's end (and what follows it) until the store has the run's
/// messages.
fn tell(o: &mut Opened, run: &str, events: Vec<AgentEvent>, at: i64) {
    let cut = events.iter().position(ends_run).unwrap_or(events.len());
    let mut events = events;
    let rest = events.split_off(cut);
    o.out.extend(events.into_iter().map(|e| (None, e)));
    if !rest.is_empty() {
        let uids = o.view.uids_of(run).union(&o.missing).cloned().collect();
        o.held.push(Held {
            run: run.into(),
            events: rest,
            uids,
            since: at,
        });
    }
}

impl Hosting {
    /// Read the shell again when a run moved, or now and then while it or a thread is watched (`now`: whatever the
    /// time). A watched thread no longer here (discarded) is let go then.
    fn reread(&mut self, store: &Mutex<Store>, side: Option<&Side>, at: i64, now: bool) {
        let due = self.dirty.swap(false, SeqCst) || at >= on_tick(self.shell_at + SHELL_EVERY_MS);
        if !now && ((self.shells.is_empty() && self.threads.is_empty()) || !due) {
            return;
        }
        let waiting = side.map(|s| (s.waiting)()).unwrap_or_default();
        let s = store.lock().unwrap_or_else(|e| e.into_inner());
        if let Ok(now) = envapi::shell(&s, &waiting) {
            self.shell = now;
        }
        self.shell_at = at;
        let gone: Vec<(KeyId, u64)> = (self.threads.iter())
            .filter(|(_, f)| matches!(s.thread(f.thread), Ok(None)))
            .map(|(k, _)| *k)
            .collect();
        for k in gone {
            self.threads.remove(&k);
            self.gone.push(k);
        }
    }

    /// `from` asks to watch `method`: where its watch starts, or why not.
    #[allow(clippy::too_many_arguments)]
    fn start(
        &mut self,
        store: &Mutex<Store>,
        side: Option<&Side>,
        from: KeyId,
        id: u64,
        method: &str,
        args: &Value,
        window: i64,
        at: i64,
    ) -> Result<Value, Refusal> {
        match method {
            SHELL_WATCH => {
                self.reread(store, side, at, true);
                let (feed, first) = ShellFeed::start(&self.shell, window, at);
                self.shells.insert((from, id), feed);
                Ok(serde_json::to_value(first).unwrap_or_default())
            }
            THREAD_WATCH if side.is_none() => Err(Refusal::new(
                "unavailable",
                "This computer is not ready to be watched yet.",
            )),
            THREAD_WATCH => {
                let uid = args["thread"].as_str().unwrap_or_default();
                let (page, thread) = {
                    let s = store.lock().unwrap_or_else(|e| e.into_inner());
                    let page = envapi::thread_messages(&s, uid, args["after"].as_str())
                        .map_err(|e| Refusal::new(e.code, e.message))?;
                    let thread = (s.thread_with_uid(uid).ok().flatten())
                        .ok_or_else(|| Refusal::new("not_found", envapi::NO_THREAD))?;
                    (page, thread)
                };
                let feed = ThreadFeed::new(thread, &lock(&self.runs), window, at);
                self.threads.insert((from, id), feed);
                Ok(serde_json::to_value(page).unwrap_or_default())
            }
            other => Err(Refusal::new(
                "unknown_command",
                format!("No watch {other}."),
            )),
        }
    }

    /// Send each watcher what is due. An item counts as sent only when its push went, and one that did not is tried
    /// again after a while (a push answered offline with the link up, on a connection that just closed while another
    /// lives, goes on the next); a watch no longer served goes. The runs are locked (each run's tap waits on them) only
    /// for the threads' feeds.
    fn push(&mut self, ep: &mut Endpoint, t: &mut dyn Transport, at: i64) {
        use seq_peer::transport::TransportError;
        for (to, id) in std::mem::take(&mut self.gone) {
            ep.end(t, to, id);
        }
        let mut gone = vec![];
        let quiet = &mut self.quiet;
        let mut send = |to, id, item: Value| {
            let sent = ep.push(t, to, id, item);
            if let Err(TransportError::Closed) = sent {
                gone.push((to, id));
            }
            sent.is_ok()
        };
        for (&(to, id), feed) in self.shells.iter_mut() {
            feed.due_with(&self.shell, at, |item| {
                quiet.sent((to, id), at);
                send(to, id, serde_json::to_value(item).unwrap_or_default())
            });
        }
        let mut runs = lock(&self.runs);
        runs.tick(at);
        for (&(to, id), feed) in self.threads.iter_mut() {
            feed.due_with(&runs, at, |item| {
                quiet.sent((to, id), at);
                send(to, id, serde_json::to_value(item).unwrap_or_default())
            });
        }
        drop(runs);
        let up = (self
            .shells
            .iter()
            .filter(|(_, f)| !f.is_away())
            .map(|(k, _)| *k))
        .chain(
            self.threads
                .iter()
                .filter(|(_, f)| !f.is_away())
                .map(|(k, _)| *k),
        );
        let due = quiet.due(at, up);
        // An earlier version pushes no empty item.
        #[cfg(test)]
        let due = if self.old { vec![] } else { due };
        for (to, id) in due {
            send(to, id, json!({}));
        }
        for k in gone {
            self.shells.remove(&k);
            self.threads.remove(&k);
        }
    }

    /// A watcher's link went down (`Some`), or every link did: its feeds send nothing until it comes back. The shipped
    /// transport takes a frame for a computer it can dial and loses it if the dial fails, so a push that went says
    /// nothing of the link.
    fn down(&mut self, k: Option<KeyId>) {
        let of = |w: &KeyId| k.is_none_or(|k| *w == k);
        for (_, f) in (self.shells.iter_mut()).filter(|((w, _), _)| of(w)) {
            f.away();
        }
        for (_, f) in (self.threads.iter_mut()).filter(|((w, _), _)| of(w)) {
            f.away();
        }
    }

    /// A watcher's link came back (`Some`), or every link did: what was in flight may be gone, so its feeds go on from
    /// what it acked and its shell goes whole, and each thread watch of it is told once that it is still served. A
    /// watcher that let one go answers with its stop, so a stop lost on the way ends the watch here all the same.
    /// The shell goes whole as it is now: it may have moved while the link was down with nothing to wake this channel,
    /// so this pass reads it again once ([`Hosting::reread`]) before it pushes.
    fn back(&mut self, ep: &mut Endpoint, t: &mut dyn Transport, k: Option<KeyId>) {
        let of = |w: &KeyId| k.is_none_or(|k| *w == k);
        for (_, f) in (self.shells.iter_mut()).filter(|((w, _), _)| of(w)) {
            f.rewind();
            self.dirty.store(true, SeqCst);
        }
        for (&(w, id), f) in (self.threads.iter_mut()).filter(|((w, _), _)| of(w)) {
            f.rewind();
            let _ = ep.push(t, w, id, json!({}));
        }
    }

    /// Whether a watcher of a thread here has its link up: each event of a run here may be due to go.
    fn reached(&self) -> bool {
        self.threads.values().any(|f| !f.is_away())
    }

    fn next_deadline(&self, at: i64) -> Option<i64> {
        let changed = self.dirty.load(SeqCst);
        let runs = lock(&self.runs);
        // A change read already waits in a feed whose window had not passed.
        (self.shells.values())
            .filter_map(|f| f.next_deadline(changed || f.behind(&self.shell)))
            .chain(self.threads.values().filter_map(|f| f.next_deadline(&runs)))
            // A batch waiting its window is due only for a watcher of a thread whose link is up.
            .chain(runs.next_deadline().filter(|_| self.reached()))
            .chain((!self.shells.is_empty()).then_some(on_tick(self.shell_at + SHELL_EVERY_MS)))
            .chain(self.quiet.next(at))
            .min()
    }
}

impl Viewing {
    /// The status the window reads now of each thread the shells name (and whether one of them has no copy here).
    fn status(&mut self, store: &Mutex<Store>) -> HashMap<i64, String> {
        let s = store.lock().unwrap_or_else(|e| e.into_inner());
        let mut status = HashMap::new();
        self.unnamed = false;
        for sh in self.shells.values() {
            for t in sh.view.threads() {
                let Some(copy) = s.thread_with_uid(&t.uid).ok().flatten() else {
                    self.unnamed = true;
                    continue;
                };
                let busy = ThreadStatus::parse(&t.status).is_some_and(ThreadStatus::is_working);
                match (sh.w.up, busy) {
                    (true, _) => {
                        status.insert(copy, t.status.clone());
                    }
                    (false, true) => {
                        status.insert(copy, OFF.into());
                    }
                    (false, false) => {}
                }
            }
        }
        // A run shown live here whose computer is away reads off, whatever that computer's shell last said of its
        // thread (a run that began with words may not have moved it yet, and the shell names only the newest threads).
        for o in self.threads.values().filter(|o| o.view.busy()) {
            if !self.shells.get(&o.owner).is_some_and(|sh| sh.w.up) {
                status.insert(o.copy, OFF.into());
            }
        }
        status
    }

    /// The uids of the runs each open thread shows live now (no store read).
    fn uids(&self) -> HashMap<i64, BTreeSet<String>> {
        let mut out: HashMap<i64, BTreeSet<String>> = HashMap::new();
        for o in self.threads.values() {
            let mut uids: BTreeSet<String> = (o.view.going().into_iter())
                .flat_map(|(run, _)| o.view.uids_of(&run))
                .collect();
            uids.extend(o.held.iter().flat_map(|h| h.uids.iter().cloned()));
            if !uids.is_empty() {
                out.entry(o.copy).or_default().extend(uids);
            }
        }
        out
    }

    fn window(&self, k: &KeyId) -> i64 {
        watch::window(self.direct.get(k).copied().unwrap_or(false))
    }

    /// Start the watches that are not running: each other computer's shell, each open thread. A computer that left the
    /// circle is watched no more: its shell goes, and an open thread of it ends what it showed live. Whether what the
    /// window reads changed.
    fn start(
        &mut self,
        ep: &mut Endpoint,
        t: &mut dyn Transport,
        circle: &[KeyId],
        at: i64,
    ) -> bool {
        let mut changed = false;
        let mut gone = false;
        self.shells.retain(|k, sh| {
            let kept = circle.contains(k);
            if let (false, Some(id)) = (kept, sh.w.watch) {
                ep.unwatch(t, id);
            }
            gone |= !kept;
            kept
        });
        self.restatus |= gone;
        changed |= gone;
        for o in (self.threads.values_mut()).filter(|o| !circle.contains(&o.owner)) {
            for fx in go(&mut o.w, WatchEvent::Close) {
                if let WatchEffect::Unwatch(id) = fx {
                    ep.unwatch(t, id);
                }
            }
            changed |= o.drop_live();
        }
        // A shell refused is asked again only while a thread from another computer is open here.
        let open = !self.threads.is_empty();
        for k in circle {
            let sh = self.shells.entry(*k).or_default();
            if go(&mut sh.w, WatchEvent::Tick { at, open }).contains(&WatchEffect::Ask) {
                if let Ok(id) = ep.watch(t, *k, SHELL_WATCH, json!({})) {
                    go(&mut sh.w, WatchEvent::Asked { id });
                    self.starting.push(id);
                }
            }
        }
        for o in self.threads.values_mut() {
            if !circle.contains(&o.owner) {
                continue;
            }
            if go(&mut o.w, WatchEvent::Tick { at, open: true }).contains(&WatchEffect::Ask) {
                let args = json!({ "thread": o.uid, "after": o.after });
                if let Ok(id) = ep.watch(t, o.owner, THREAD_WATCH, args) {
                    go(&mut o.w, WatchEvent::Asked { id });
                    self.starting.push(id);
                }
            }
        }
        changed
    }

    /// A computer's link came back (`Some`), or every link did (`None`): watches that failed start again, and each
    /// open thread says again where it is, and shows again what its runs did so far. Each watch held, or asked now,
    /// must show a sign of life in [`PROBE_MS`] (the shell sent whole again, a thread's answer to its cursor of no run,
    /// the answer of a watch asked, or the watch's end): the first frames on a link that comes back may be lost. Until
    /// then the shell's view is not taken as what that computer says now. A watch still asked says nothing: the
    /// computer watched may read its cursor before it has started the watch, and would end it.
    fn back(&mut self, ep: &mut Endpoint, t: &mut dyn Transport, k: Option<KeyId>, at: i64) {
        self.restatus = true;
        let asked = &self.starting;
        for (_, sh) in self
            .shells
            .iter_mut()
            .filter(|(key, _)| k.is_none_or(|k| **key == k))
        {
            let waiting = sh.w.watch.is_some_and(|id| asked.contains(&id));
            for fx in go(&mut sh.w, WatchEvent::Back { at, waiting }) {
                if let WatchEffect::Resend(id) = fx {
                    let mut c = sh.view.cursor();
                    c.resend = true;
                    let _ = ep.ack(t, id, c);
                }
            }
        }
        for o in self
            .threads
            .values_mut()
            .filter(|o| k.is_none_or(|k| o.owner == k))
        {
            let waiting = o.w.watch.is_some_and(|id| asked.contains(&id));
            let resend = go(&mut o.w, WatchEvent::Back { at, waiting });
            let Some(WatchEffect::Resend(id)) = resend.first().copied() else {
                continue;
            };
            let going = o.view.going();
            ping(ep, t, id);
            o.reshow(None);
            for (run, _) in going {
                if let Some(mut c) = o.view.cursor(&run) {
                    c.resend = true;
                    let _ = ep.ack(t, id, c);
                }
            }
        }
    }

    /// A computer's link dropped (`Some`), or every link did: its busy threads read as off. What an open thread's runs
    /// showed live stays on screen (the store has none of a reply still being written), and shows again from where it
    /// is when the link comes back ([`Viewing::back`]).
    fn down(&mut self, k: Option<KeyId>) {
        self.restatus = true;
        for (_, sh) in self
            .shells
            .iter_mut()
            .filter(|(key, _)| k.is_none_or(|k| **key == k))
        {
            go(&mut sh.w, WatchEvent::Down);
        }
        for o in (self.threads.values_mut()).filter(|o| k.is_none_or(|k| o.owner == k)) {
            go(&mut o.w, WatchEvent::Down);
        }
    }

    /// Watches with no sign of life since their link came back ([`PROBE_MS`]), or since they asked whether they are
    /// still served, are let go and start again (a thread's live view ends on screen: a new watch starts from the runs
    /// going then). A watch heard nothing from in [`KEEP_MS`] asks. Whether what the window reads changed.
    fn unheard(&mut self, ep: &mut Endpoint, t: &mut dyn Transport, at: i64) -> bool {
        let mut changed = false;
        for sh in self.shells.values_mut() {
            for fx in go(&mut sh.w, WatchEvent::Probe { at }) {
                match fx {
                    WatchEffect::Unwatch(id) => ep.unwatch(t, id),
                    WatchEffect::Lost => self.restatus = true,
                    WatchEffect::Ping(id) => ping(ep, t, id),
                    _ => {}
                }
            }
        }
        for o in self.threads.values_mut() {
            for fx in go(&mut o.w, WatchEvent::Probe { at }) {
                match fx {
                    WatchEffect::Unwatch(id) => ep.unwatch(t, id),
                    WatchEffect::Lost => changed |= o.drop_live(),
                    WatchEffect::Ping(id) => ping(ep, t, id),
                    _ => {}
                }
            }
        }
        changed
    }

    /// When a watch is let go for want of a sign of life, or asks whether it is still served.
    fn next_probe(&self, at: i64) -> Option<i64> {
        let w = (self.shells.values().map(|s| &s.w)).chain(self.threads.values().map(|o| &o.w));
        w.filter_map(|w| w.wake(at)).min()
    }
}

/// A cursor of no run says watch `id` is still wanted: the computer watched answers it with an empty item, or,
/// restarted and no longer serving it, with its end, so it is watched again.
fn ping(ep: &mut Endpoint, t: &mut dyn Transport, id: u64) {
    let idle = StreamCursor {
        run: String::new(),
        upto: 0,
        resend: false,
    };
    let _ = ep.ack(t, id, idle);
}

fn serve(h: EnvHandle, store: Arc<Mutex<Store>>, peers: Peers, roots: RootsOf) {
    let gen = Arc::new(AtomicU64::new(u64::MAX));
    let mut chan: Option<(u64, Box<dyn Transport>)> = None;
    let mut ep = Endpoint::new();
    let mut waiting: Vec<(u64, Sender<Answer>)> = vec![];
    let mut host = Hosting::default();
    let mut view = Viewing::default();
    // A window can hold a copy before sync tells us which computer to watch.
    let mut pending = HashMap::<i64, BTreeSet<u64>>::new();
    let mut look = seq_peer::seal::INIT_RETRY;
    loop {
        let seen = h.wake.generation();
        let have = chan.as_ref().map(|c| c.0);
        // The channel, the circle's keys and this computer's name, read together under the machine's lock. The single
        // gate: every answer (a call, a watch, each push to a watcher) and every watch of this computer takes its keys
        // from this one read, once per pass; a pass runs on every circle change (`Peers::with` wakes it) and before any
        // push, so a computer that leaves the set gets nothing from the next pass on. No other read of the circle here.
        let state = peers.with_quiet(|m| {
            let fresh = match Some(m.net_gen()) == have {
                true => None,
                false => Some(m.env_channel()?),
            };
            Ok((fresh, m.answering_keys(), m.device_name()))
        });
        let Ok((fresh, circle, name)) = state else {
            // The node is not up (yet): wait for an event rather than polling on a timer.
            h.wake.wait(seen, None);
            continue;
        };
        let side = h.side.get();
        let at = now_ms();
        // The runs here are kept for watchers only while another computer is in the circle: one computer pays
        // nothing for watching (no tap, so no uid is looked up and no event wakes this thread).
        match (side, host.tap.is_some(), circle.is_empty()) {
            (Some(side), false, false) => {
                host.tap = Some(side.taps.watch_all(tap(&host, &store, &h.wake)))
            }
            (_, true, true) => {
                host.tap = None;
                *lock(&host.runs) = Runs::default();
            }
            _ => {}
        }
        if let Some((g, t, w)) = fresh {
            // A network (re)started: questions and watches on the old one are lost, and their ids are not used again.
            ep = ep.restarted();
            for (_, reply) in waiting.drain(..) {
                let _ = reply.send(Answer::TimedOut);
            }
            host.shells.clear();
            host.threads.clear();
            // What each shell said holds no more: a computer not reached on the new network reads off.
            for sh in view.shells.values_mut() {
                go(&mut sh.w, WatchEvent::Restart);
            }
            view.restatus = true;
            // What open threads showed live ends on screen: a watch that starts again never carries a run that ended
            // meanwhile, and joins one still going from the run so far.
            for o in view.threads.values_mut() {
                go(&mut o.w, WatchEvent::Restart);
                o.drop_live();
            }
            view.starting.clear();
            gen.store(g, SeqCst);
            if let Some(w) = w {
                bridge(w, h.wake.clone(), g, gen.clone());
            }
            chan = Some((g, t));
            view.direct = links(&peers);
        }
        // Apply closes before resolving owners so sync cannot revive a dropped hold.
        let synced = h.synced.swap(false, SeqCst);
        let mut changed = false;
        let opens = std::mem::take(&mut *lock(&h.opens));
        let mut ended_copies = vec![];
        if synced || !opens.is_empty() {
            for (token, copy) in opens {
                if let Some(copy) = copy {
                    if let Some(o) = view.threads.get_mut(&copy) {
                        if o.holds.insert(token) {
                            o.reshow(Some(token));
                        }
                        // A restarted peer may have lost both feeds without a link event.
                        o.w.check(at, &view.starting);
                        if let Some(sh) = view.shells.get_mut(&o.owner) {
                            sh.w.check(at, &view.starting);
                        }
                    } else {
                        pending.entry(copy).or_default().insert(token);
                    }
                } else if let Some(o) = view.threads.values_mut().find(|o| o.holds.contains(&token))
                {
                    o.holds.remove(&token);
                } else {
                    pending.retain(|_, holds| {
                        holds.remove(&token);
                        !holds.is_empty()
                    });
                }
            }
            // Retire the old feed before taking its queued frames. Only the window holds survive a handover.
            view.threads.retain(|&copy, o| {
                if !o.holds.is_empty() {
                    if !synced {
                        return true;
                    }
                    h.reads.fetch_add(1, SeqCst);
                    if confirmed_owner(&lock(&store), copy) == Some(o.owner) {
                        return true;
                    }
                    pending.insert(copy, std::mem::take(&mut o.holds));
                    view.restatus = true;
                }
                // No more events will reach this copy. End its cached stream even if the
                // owner finishes while the window is showing a different thread.
                if o.drop_live() || !o.out.is_empty() {
                    ended_copies.push(copy);
                }
                if let (Some(id), Some((_, t))) = (o.w.watch, chan.as_mut()) {
                    ep.unwatch(&mut **t, id);
                }
                changed = true;
                false
            });
            pending.retain(|&copy, holds| {
                h.reads.fetch_add(1, SeqCst);
                let Some(mut o) = opened(&lock(&store), copy, at) else {
                    return true;
                };
                o.holds = std::mem::take(holds);
                view.threads.insert(copy, o);
                false
            });
        }
        #[cfg(test)]
        {
            host.old = h.old.load(SeqCst);
        }
        if let Some((_, t)) = chan.as_mut() {
            let answering = Answering {
                store: &store,
                peers: &peers,
                name,
                roots: &roots,
                served: &h.served,
            };
            ep.pump(&mut **t, &answering, &circle);
            // A watcher that left the set is no longer served (`pump`): its feeds go now, not at its next push.
            host.shells.retain(|(k, id), _| ep.serves(*k, *id));
            host.threads.retain(|(k, id), _| ep.serves(*k, *id));
            let asks: Vec<Ask> = (h.asks.lock().unwrap_or_else(|e| e.into_inner()))
                .drain(..)
                .collect();
            for a in asks {
                match ep.ask(&mut **t, a.host, &a.method, a.args) {
                    Ok(id) => waiting.push((id, a.reply)),
                    Err(_) => {
                        let _ = a.reply.send(Answer::TimedOut);
                    }
                }
            }
            waiting.retain(|(id, reply)| match ep.take(*id) {
                Some(a) => {
                    let _ = reply.send(a);
                    false
                }
                None => true,
            });
            // Where this computer's watches start. One the endpoint no longer holds (let go before its answer, or its
            // computer left the circle) waits for nothing.
            let mut started = vec![];
            view.starting.retain(|id| match ep.take(*id) {
                Some(a) => {
                    started.push((*id, a));
                    false
                }
                None => ep.watched(*id).is_some(),
            });
            for (id, a) in started {
                changed |= view_started(&mut view, &mut ep, &mut **t, &store, id, a, at);
            }
            for n in ep.notes() {
                changed |= note(
                    &mut host, &mut view, &mut ep, &mut **t, &store, side, &peers, n, at,
                );
            }
            changed |= view.unheard(&mut ep, &mut **t, at);
            changed |= view.start(&mut ep, &mut **t, &circle, at);
            host.reread(&store, side, at, false);
            host.push(&mut ep, &mut **t, at);
        }
        // The end of a run, told once the store has its messages (or after HOLD_MS).
        for o in view.threads.values_mut().filter(|o| !o.held.is_empty()) {
            h.reads.fetch_add(1, SeqCst);
            let s = store.lock().unwrap_or_else(|e| e.into_inner());
            let (due, keep): (Vec<Held>, Vec<Held>) =
                (std::mem::take(&mut o.held).into_iter()).partition(|h| h.due(at, o.unsure, &s));
            drop(s);
            o.held = keep;
            for h in due {
                o.missing.retain(|u| !h.uids.contains(u));
                o.out.extend(h.events.into_iter().map(|e| (None, e)));
                changed = true;
            }
        }
        changed |= view.threads.values().any(|o| !o.out.is_empty());
        // Rows the device sync brought may hold a copy the shells named before it was here.
        if synced && view.unnamed {
            view.restatus = true;
        }
        if changed || view.restatus {
            // The status is read from the store only when a shell moved; a run's items move only the uids.
            let status = std::mem::take(&mut view.restatus).then(|| {
                h.reads.fetch_add(1, SeqCst);
                view.status(&store)
            });
            let uids = view.uids();
            let moved = {
                let mut was = h.seen.lock().unwrap_or_else(|e| e.into_inner());
                was.uids = uids;
                match status {
                    Some(now) if now != was.status => {
                        was.status = now;
                        true
                    }
                    _ => false,
                }
            };
            if let (true, Some(side)) = (moved, side) {
                side.events.emit(LIVE_EVENT, json!({}));
            }
        }
        // The window is told after what it reads moved: an end it reads the thread again on already leaves out the
        // stored rows of the runs it shows live, and keeps those of a run whose end it was told.
        for copy in ended_copies {
            emit(side, copy, None, &ended());
        }
        for o in view.threads.values_mut() {
            for (token, ev) in o.out.drain(..) {
                emit(side, o.copy, token, &ev);
            }
        }
        (host.threads_fed).store(host.reached(), SeqCst);
        (host.shells_fed).store(!host.shells.is_empty(), SeqCst);
        h.watched.store(host.threads.len() as u64, SeqCst);
        h.watches.store(ep.watches() as u64, SeqCst);
        h.dropped.store(ep.stats().dropped, SeqCst);
        h.unreadable.store(view.unreadable, SeqCst);
        #[cfg(test)]
        {
            let mut l = lock(&h.ledger);
            *l = Ledger {
                passes: std::mem::take(&mut l.passes),
                served: (host.shells.keys().chain(host.threads.keys()))
                    .copied()
                    .collect(),
                held: (view.shells.iter())
                    .filter_map(|(k, s)| Some((*k, s.w.watch?)))
                    .chain((view.threads.values()).filter_map(|o| Some((o.owner, o.w.watch?))))
                    .collect(),
                answers: (view.shells.iter())
                    .filter(|(_, s)| s.w.answers)
                    .filter_map(|(k, s)| Some((*k, s.w.watch?)))
                    .chain(
                        (view.threads.values())
                            .filter(|o| o.w.answers)
                            .filter_map(|o| Some((o.owner, o.w.watch?))),
                    )
                    .collect(),
            };
        }
        h.passes.fetch_add(1, SeqCst);
        // A held end is looked at again when the device sync brings rows ([`EnvHandle::synced`] wakes the channel), and
        // told anyway once it has waited HOLD_MS.
        let held = (view.threads.values())
            .flat_map(|o| o.held.iter().map(|h| h.since + HOLD_MS))
            .min();
        let waits = [
            ("feeds", host.next_deadline(at)),
            ("a held end", held),
            ("a probe", view.next_probe(at)),
            (
                "a retry",
                (view.shells.values())
                    .filter_map(|s| s.w.retry(!view.threads.is_empty()))
                    .chain(
                        // A thread whose computer left the circle is watched no more: nothing waits for it.
                        (view.threads.values())
                            .filter(|o| circle.contains(&o.owner))
                            .filter_map(|o| o.w.retry(true)),
                    )
                    .min()
                    .filter(|_| chan.is_some() && !circle.is_empty()),
            ),
        ];
        let next = (waits.iter().filter_map(|w| w.1).min())
            .map(|d| Duration::from_millis((d - now_ms()).clamp(1, 60_000) as u64));
        // A question or watch asked waits on its answer, which wakes the channel, or on its time out.
        let expiry =
            (ep.next_expiry()).map(|e| e.saturating_duration_since(std::time::Instant::now()));
        // An ask on a computer heard nothing from since its link came up may wait behind a sealed handshake that was
        // lost, which goes again only when the channel is read: look again, less often each time nothing came.
        let unheard = ep.waits_unheard();
        if !unheard {
            look = seq_peer::seal::INIT_RETRY;
        }
        #[cfg(test)]
        {
            let said: Vec<String> = (waits.iter())
                .filter_map(|&(what, d)| Some(format!("{what} in {} ms", d? - at)))
                .chain(expiry.map(|e| format!("a time out in {} ms", e.as_millis())))
                .chain(unheard.then(|| format!("a look in {} ms", look.as_millis())))
                .collect();
            let mut l = lock(&h.ledger);
            if l.passes.len() >= 8 {
                l.passes.pop_front();
            }
            l.passes.push_back(format!("{at}: {}", said.join(", ")));
        }
        let woke = h.wake.wait(
            seen,
            [next, expiry, unheard.then_some(look)]
                .into_iter()
                .flatten()
                .min(),
        );
        if unheard && !woke {
            look = (look * 2).min(LOOK_MAX);
        }
    }
}

fn lock<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

/// The every-thread tap: each event of a run here, as its pump stored it (no store lock held), folded into the runs
/// kept for watchers. It wakes the channel for a thread watched, or for a boundary while the shell is watched.
fn tap(host: &Hosting, store: &Arc<Mutex<Store>>, wake: &Wake) -> crate::live::Tap {
    let (runs, dirty, wake, store) = (
        host.runs.clone(),
        host.dirty.clone(),
        wake.clone(),
        store.clone(),
    );
    let (threads_fed, shells_fed) = (host.threads_fed.clone(), host.shells_fed.clone());
    Arc::new(move |st: &Stamped| {
        // A run first heard names its thread's agent, read with the runs not locked.
        let known = lock(&runs).knows(st);
        // A run that starts is a boundary too: the thread it runs in moved to running, whatever its first event is.
        let boundary = !known || is_boundary(&st.ev);
        if boundary {
            dirty.store(true, SeqCst);
        }
        let agent = (!known).then(|| {
            (lock(&store).thread(st.thread).ok().flatten())
                .map(|t| t.agent)
                .unwrap_or_default()
        });
        lock(&runs).take(st, || agent.unwrap_or_default(), now_ms());
        if threads_fed.load(SeqCst) || (boundary && shells_fed.load(SeqCst)) {
            wake.notify();
        }
    })
}

/// Each linked computer's link: direct (the same network or straight over the internet) or relayed.
pub(crate) fn links(peers: &Peers) -> HashMap<KeyId, bool> {
    let status = peers
        .with_quiet(|m| Ok(m.peers_status()))
        .unwrap_or_default();
    (status["peers"].as_array().into_iter().flatten())
        .filter_map(|p| {
            let key = KeyId::from_hex(p["key"].as_str()?)?;
            Some((key, p["direct"].as_bool().unwrap_or(false)))
        })
        .collect()
}

/// A message writer can have a circle key before a thread op names the owner.
fn confirmed_owner(s: &Store, copy: i64) -> Option<KeyId> {
    let owner = s
        .thread_owner(copy)
        .ok()
        .flatten()
        .filter(|o| o.confirmed)?;
    KeyId::from_hex(owner.key.as_deref()?)
}

fn opened(s: &Store, copy: i64, at: i64) -> Option<Opened> {
    let owner = confirmed_owner(s, copy)?;
    let uid = s.thread_uid(copy).ok().flatten()?;
    let after = (s.messages(copy, 0, 1).ok().into_iter().flatten())
        .next()
        .and_then(|m| s.message_uid(m.id).ok().flatten());
    Some(Opened {
        copy,
        owner,
        uid,
        after,
        w: Watched {
            retry_at: at,
            thread: true,
            ..Watched::default()
        },
        view: ThreadView::default(),
        missing: BTreeSet::new(),
        unsure: false,
        held: vec![],
        holds: BTreeSet::new(),
        out: vec![],
    })
}

/// The answer to one of this computer's watches: where it starts, or why it did not. Whether what the window reads
/// changed.
fn view_started(
    view: &mut Viewing,
    ep: &mut Endpoint,
    t: &mut dyn Transport,
    store: &Mutex<Store>,
    id: u64,
    a: Answer,
    at: i64,
) -> bool {
    if let Some((_, sh)) = view.shells.iter_mut().find(|(_, s)| s.w.watch == Some(id)) {
        // An answer is a sign of life, whatever it says: either arm ends the probe.
        return match a {
            Answer::Value(v) => {
                // One it cannot read keeps the view it had, not trusted, and is let go and asked again: never an
                // empty shell.
                let Ok(item) = serde_json::from_value::<ShellItem>(v) else {
                    view.unreadable += 1;
                    ep.unwatch(t, id);
                    go(&mut sh.w, WatchEvent::Refused { at, gone: false });
                    view.restatus = true;
                    return false;
                };
                go(&mut sh.w, WatchEvent::Answered { at });
                // Where a watch starts replaces what an earlier one held (kept till now, so a computer away reads off):
                // the computer watched numbers the items of each watch from the start.
                sh.view = ShellView::default();
                sh.view.accept(item);
                let _ = ep.ack(t, id, sh.view.cursor());
                view.restatus = true;
                true
            }
            _ => {
                go(&mut sh.w, WatchEvent::Refused { at, gone: false });
                false
            }
        };
    }
    if let Some(o) = view.threads.values_mut().find(|o| o.w.watch == Some(id)) {
        match a {
            Answer::Value(v) => {
                go(&mut o.w, WatchEvent::Answered { at });
                // A page it cannot read, or one with more after it, does not name every message a run's end needs.
                let page = serde_json::from_value::<envapi::EnvMessages>(v);
                view.unreadable += page.is_err() as u64;
                let page = page.unwrap_or(envapi::EnvMessages {
                    messages: vec![],
                    more: true,
                });
                o.unsure = page.more;
                let s = store.lock().unwrap_or_else(|e| e.into_inner());
                o.missing = (page.messages.into_iter())
                    .map(|m| m.uid)
                    .filter(|u| s.message_with_uid(u).ok().flatten().is_none())
                    .collect();
            }
            // A thread not found there was discarded: it is watched no more.
            Answer::Refused(r) => {
                let gone = r.code == "not_found";
                go(&mut o.w, WatchEvent::Refused { at, gone });
            }
            Answer::TimedOut => {
                go(&mut o.w, WatchEvent::Refused { at, gone: false });
            }
        }
    }
    false
}

/// One thing the channel filed. Whether what the window reads changed.
#[allow(clippy::too_many_arguments)]
fn note(
    host: &mut Hosting,
    view: &mut Viewing,
    ep: &mut Endpoint,
    t: &mut dyn Transport,
    store: &Mutex<Store>,
    side: Option<&Side>,
    peers: &Peers,
    n: Note,
    at: i64,
) -> bool {
    match n {
        Note::Watch {
            from,
            id,
            method,
            args,
        } => {
            // A new watch replaces whatever was fed under its id (a watcher that restarted uses its ids again).
            host.shells.remove(&(from, id));
            host.threads.remove(&(from, id));
            let window = view.window(&from);
            let start = host.start(store, side, from, id, &method, &args, window, at);
            if ep.start(t, from, id, start).is_err() || !ep.serves(from, id) {
                host.shells.remove(&(from, id));
                host.threads.remove(&(from, id));
            }
            false
        }
        Note::Ack { from, id, cursor } => {
            // A watcher asks whether its watch is still served (its link came back, or it heard nothing for a while):
            // it is.
            let served =
                host.shells.contains_key(&(from, id)) || host.threads.contains_key(&(from, id));
            #[cfg(test)]
            let served = served && !(host.old && host.shells.contains_key(&(from, id)));
            if served && cursor.run.is_empty() {
                // Its ask came, so its link is up, whatever this end last heard: a feed held as away goes on.
                if let Some(f) = host.shells.get_mut(&(from, id)).filter(|f| f.is_away()) {
                    f.rewind();
                    host.dirty.store(true, SeqCst);
                }
                if let Some(f) = host.threads.get_mut(&(from, id)).filter(|f| f.is_away()) {
                    f.rewind();
                }
                let _ = ep.push(t, from, id, json!({}));
                return false;
            }
            if let Some(f) = host.shells.get_mut(&(from, id)) {
                f.on_cursor(&cursor);
            }
            if let Some(f) = host.threads.get_mut(&(from, id)) {
                f.on_cursor(&cursor, at);
            }
            false
        }
        Note::Unwatched { from, id } => {
            host.shells.remove(&(from, id));
            host.threads.remove(&(from, id));
            false
        }
        Note::Pushed { id, item } => {
            if let Some(sh) = view.shells.values_mut().find(|s| s.w.watch == Some(id)) {
                // Only the empty keepalive demonstrates ping support. An older host can
                // send an unrelated update while a ping is outstanding.
                if item.as_object().is_some_and(|o| o.is_empty()) {
                    go(&mut sh.w, WatchEvent::Speaks);
                    if sh.w.up {
                        go(&mut sh.w, WatchEvent::Heard { at });
                    }
                    return false;
                }
                let Ok(item) = serde_json::from_value::<ShellItem>(item) else {
                    return false;
                };
                let folded = sh.view.accept(item) == Folded::Changed;
                view.restatus |= folded || !sh.w.up;
                go(&mut sh.w, WatchEvent::Read { at });
                let _ = ep.ack(t, id, sh.view.cursor());
                return folded;
            }
            let Some(o) = view.threads.values_mut().find(|o| o.w.watch == Some(id)) else {
                return false;
            };
            go(&mut o.w, WatchEvent::Heard { at });
            let Ok(item) = serde_json::from_value::<ThreadItem>(item) else {
                return false;
            };
            let (run, shown) = o.view.accept(item);
            // An empty item (the answer to its ask, or a quiet feed's) moves nothing the window reads.
            if run.is_empty() {
                go(&mut o.w, WatchEvent::Speaks);
                return false;
            }
            match shown {
                Shown::Events(e) => tell(o, &run, e, at),
                Shown::Reset(e) => {
                    // The run so far replaces what showed of it: the window reads the thread again, the other runs
                    // shown live show again, then this one.
                    o.held.retain(|h| h.run != run);
                    let others = o.live(Some(&run));
                    o.show_again(others, None);
                    tell(o, &run, e, at);
                }
                Shown::Nothing => {}
            }
            if let Some(c) = o.view.cursor(&run) {
                let _ = ep.ack(t, id, c);
            }
            true
        }
        Note::Ended { id } => {
            for sh in view.shells.values_mut().filter(|s| s.w.watch == Some(id)) {
                go(&mut sh.w, WatchEvent::Ended { at });
            }
            // A thread's watch ended (the computer watched restarted, or let it go): what it showed live ends on
            // screen, and the watch starts again.
            let mut changed = false;
            for o in view.threads.values_mut().filter(|o| o.w.watch == Some(id)) {
                go(&mut o.w, WatchEvent::Ended { at });
                changed |= o.drop_live();
            }
            changed
        }
        Note::Link(LinkEvent::PeerUp(k)) => {
            host.back(ep, t, Some(k));
            view.direct = links(peers);
            view.back(ep, t, Some(k), at);
            true
        }
        Note::Link(LinkEvent::Up) => {
            host.back(ep, t, None);
            view.direct = links(peers);
            view.back(ep, t, None, at);
            true
        }
        // A degraded dial is not a live path (frames stay queued in the transport). The shell marks the watch away,
        // the same as a peer that went down, and does not drop what the transport kept.
        Note::Link(LinkEvent::PeerDown(k) | LinkEvent::PeerDegraded(k)) => {
            host.down(Some(k));
            view.down(Some(k));
            true
        }
        Note::Link(LinkEvent::Down) => {
            host.down(None);
            view.down(None);
            true
        }
    }
}

mod watched;

#[cfg(test)]
mod tests;
