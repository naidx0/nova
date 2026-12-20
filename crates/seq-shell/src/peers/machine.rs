//! One machine's peer chats: the glue between `seq-peer`'s sessions, the network ([`Net`]), the store ([`PeerDb`])
//! and the app. No Tauri here: the app calls [`Machine`] from its commands and pumps it from one thread; tests run
//! several machines in one process on the in-memory network.
//!
//! Order of every pump, so a restart never loses or repeats anything: receive and handle all frames (nothing is
//! sent), act on what happened, store every change in one transaction, and only then send. If the store cannot be
//! written, nothing is sent (fail closed) and the status says why.
use super::blob_store::{AppBlobStore, DiskBlobError};
use super::commands::now_ms;
#[cfg(test)]
use super::net::Refuse;
use super::net::{Chan, CodeOpen, Net, RedeemPoll, Tap, Tapped};
use super::sanitize::{Hide, Stream};
use super::store::PeerDb;
use super::views;
use seq_peer::code::Code;
use seq_peer::codes::{CodeBook, CodeEvent, RedeemReply, RedeemStep, Target, DEVICE_TTL_MS};
use seq_peer::consent::Consent;
use seq_peer::host::{HostSaved, SavedEntry};
use seq_peer::id::{Identity, KeyId, KeyVault};
use seq_peer::member::{Ended, MemberEvent, MemberSaved};
use seq_peer::prompt::{PeerPrompt, PromptSink};
use seq_peer::social::{ChatInvitation, DeviceKind, Friend, Profile, Social, SocialEvent};
use seq_peer::stream::{PeerOutcome, PeerOutcomeKind};
use seq_peer::team::TeamLog;
use seq_peer::transport::{PeerAddr, Transport, Wake};
use seq_peer::wire::{Frame, HoldWhy, MessageKind, Payload, RunReceipt, SignedEnvelope};
use seq_peer::workspace::{FetchConfig, FetchTimer};
use seq_peer::{HostEvent, HostSession, MemberSession, Sealed};
use sequence_core::group::EnvelopeBody;
use sequence_core::AgentEvent;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::Arc;

/// Shared payload quota across every peer chat on this machine.
const PEER_BLOB_QUOTA: u64 = 1024 * 1024 * 1024;

pub type R<T> = Result<T, String>;

/// Starts this machine's network endpoint with the person's connection settings.
pub type NetFactory = Box<dyn Fn(&Identity, &PeersSettings) -> R<Box<dyn Net>> + Send>;

/// Which relays help machines meet. Default: n0's public relays, the most private setting that still connects two
/// friends behind home routers (docs/PEER-CHATS-PLAN.md section 10b).
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RelaysSetting {
    #[default]
    Public,
    Off,
    Custom(Vec<String>),
}

/// The person's connection settings. LAN and DNS discovery are off unless they turn them on.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct PeersSettings {
    #[serde(default)]
    pub relays: RelaysSetting,
    #[serde(default)]
    pub lan_discovery: bool,
    #[serde(default)]
    pub dns_discovery: bool,
    /// Ask the home router to forward this machine's port (NAT-PMP or PCP, docs/PEER-CHATS-PLAN.md 10d). Off: while it
    /// is on, anyone on the internet can see that this computer runs Sequence peer chats, and its key.
    #[serde(default)]
    pub port_mapping: bool,
}

impl PeersSettings {
    /// Refuses what can never work: a custom relay that is not `https://`, an empty custom list.
    pub fn check(&self) -> R<()> {
        if let RelaysSetting::Custom(v) = &self.relays {
            if v.is_empty() || v.len() > 7 {
                return Err("a custom relay list has 1 to 7 relays".into());
            }
            for u in v {
                let ok = u.starts_with("https://")
                    && u.len() <= 200
                    && !u.contains(char::is_whitespace)
                    && !u[8..].contains('@');
                if !ok {
                    return Err(format!("not a relay address: {u}"));
                }
            }
        }
        Ok(())
    }
}

/// The person at this machine: their member id in chats they start, and their name.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Me {
    pub person_id: String,
    pub name: String,
}

/// A member id from a name: lowercase letters, digits and dashes.
pub fn person_id_for(name: &str) -> String {
    let s: String = name
        .trim()
        .to_lowercase()
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() { c } else { '-' })
        .collect();
    let s: String = s.trim_matches('-').chars().take(40).collect();
    // The owner's own id: unchanged for existing chats. A peer's id is reserved where it is stored
    // (`seq_peer::peer_person_id`).
    if s.is_empty() {
        "me".into()
    } else {
        s
    }
}

/// What the app keeps about a chat besides its session. `project` is this machine's folder: it never leaves it
/// (other machines see only [`ChatMeta::display`]).
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct ChatMeta {
    pub title: String,
    #[serde(default)]
    pub project: Option<PathBuf>,
    #[serde(default)]
    pub fetch: FetchConfig,
}

impl ChatMeta {
    /// The project's display name: its folder's name, else the chat's title, never a path.
    pub fn display(&self) -> String {
        let name = self
            .project
            .as_ref()
            .and_then(|p| p.file_name())
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_else(|| self.title.clone());
        let clean: String = name
            .chars()
            .filter(|c| !c.is_control() && !matches!(c, '/' | '\\' | ':'))
            .take(120)
            .collect();
        if clean.trim().is_empty() {
            "project".into()
        } else {
            clean.trim().to_string()
        }
    }
}

/// Where a chat agent's runs are kept here: `chat/agent`, and `chat/agent/<asking thread>` for a linked computer's
/// thread, so each of its threads has a thread here.
/// The most threads one linked computer has open here at once for the threads it asks from (`chat/agent/<thread
/// uid>`), as many as the asks held at once; past it a new one is refused ([`Machine::asked_thread_room`]). One archived
/// or deleted here gives its place back.
pub const MAX_ASKED_THREADS: usize = 256;

/// Whether `key` among the kept threads is one `chat` opened for a thread it asks from (`chat/agent/<thread uid>`).
fn asked_by(key: &str, chat: &str) -> bool {
    key.strip_prefix(chat)
        .and_then(|rest| rest.strip_prefix('/'))
        .is_some_and(|rest| rest.contains('/'))
}

/// Why the chat `chat` may not open another thread for a thread it asks from, among the kept threads `all`: as many as
/// [`MAX_ASKED_THREADS`] are open here. A thread in `shut` (archived here) does not count.
fn asked_full(all: &BTreeMap<String, i64>, chat: &str, shut: &BTreeSet<i64>) -> Option<String> {
    let open = (all.iter())
        .filter(|(k, t)| asked_by(k, chat) && !shut.contains(t))
        .count();
    (open >= MAX_ASKED_THREADS).then(|| {
        format!("it already has {MAX_ASKED_THREADS} threads open from your computer, the most it allows. Archive or delete one of them there to start another.")
    })
}

fn thread_key(chat: &str, agent: &str, asked: Option<&str>) -> String {
    match asked {
        Some(a) => format!("{chat}/{agent}/{a}"),
        None => format!("{chat}/{agent}"),
    }
}

/// A prompt this machine's agent should run now, on this machine's plan, with the settings this person chose.
#[derive(Debug, Clone, PartialEq)]
pub struct RunRequest {
    pub chat_id: String,
    pub run: String,
    /// The provider of the mentioned agent (`claude`, `codex`, ...), from this machine's copy of the roster.
    pub provider: String,
    /// The Pilot the mentioned agent is (its id here), when its owner shared it as one: the run is that Pilot's.
    pub pilot: Option<String>,
    /// The signed envelope a linked computer sent with this prompt, verified for this computer ([`Machine::device_place`]):
    /// the mode, model, effort, route and place of the ask. Nothing else is read as one.
    pub envelope: Option<seq_peer::PilotEnvelope>,
    pub prompt: PeerPrompt,
    /// This machine's folder for the chat (the run works there; it is never sent), or the one a linked computer's
    /// prompt was started in here (`place.folder`, resolved).
    pub project: Option<PathBuf>,
    /// Where a linked computer's prompt runs here: the thread it was asked from (a thread of its own here) and the
    /// folder picked here, as asked; nothing for any other prompt.
    pub place: seq_peer::social::DevicePlace,
    /// The chat's read-only fetch timer (for the shared-project rule the run starts with).
    pub fetch: FetchConfig,
    pub hosted: bool,
}

impl RunRequest {
    pub(crate) fn continuation(&self) -> Option<&seq_peer::PilotEnvelope> {
        self.envelope
            .as_ref()
            .filter(|e| e.route == seq_peer::PilotRoute::Continue)
    }
}

struct Hosted {
    s: HostSession,
    t: Box<dyn Transport>,
    meta: ChatMeta,
    saved: String,
    saved_meta: String,
    saved_head: u64,
    timer: FetchTimer,
    /// Something happened since the last store (a frame, a local change): serialize and compare only then.
    dirty: bool,
}

struct Joined {
    s: MemberSession,
    t: Box<dyn Transport>,
    meta: ChatMeta,
    saved: String,
    saved_meta: String,
    history: Vec<(u64, String)>,
    timer: FetchTimer,
    dirty: bool,
}

#[derive(Default)]
struct DeviceStop {
    requested: bool,
    target: Option<(std::sync::Arc<sequence_core::runs::RunRegistry>, String)>,
}

struct Active {
    stop: DeviceStop,
    agent: String,
    hops: u8,
    /// The people whose prompts led to this run: its answer carries them, so whoever it prompts runs no looser.
    chain: Vec<String>,
    /// The root of this run's delegation chain: the calls its answer makes sign it.
    root_run: String,
    /// The run's answer as members were shown it (already scrubbed).
    text: String,
    hosted: bool,
    /// What members see of the run: this machine's folders hidden across streamed pieces.
    stream: Stream,
    /// A stream event the chat refused was already noted on the run (once, then streaming goes on trying).
    stream_refused: bool,
    /// The machine whose prompt started it, and the approvals of it that wait now (a linked computer answers only
    /// those of runs it started, 17d).
    pub(crate) from_key: KeyId,
    pub(crate) approvals: HashSet<String>,
    /// The Pilot this run is on linked computers' presence heartbeats (`None`: not a Pilot run), and whether it failed.
    presence: Option<String>,
    failed: bool,
}

/// A heartbeat goes out at least this often while there is something to tell (what this computer runs).
const PRESENCE_EVERY_MS: i64 = 30_000;

/// What a code's maker offered, kept while this person decides (never stored).
struct Offered {
    room_deadline: Option<i64>,
    maker: KeyId,
    target: Option<Target>,
}

/// A join waiting for the maker's yes; asked again when the maker connects (its yes) and every 30 seconds while the app
/// is open (in memory only).
struct Waiting {
    code: Code,
    /// The request the join's pending reply named: every answer the wait ends with carries it, so a page knows its own.
    request: String,
    step: RedeemStep,
    poll: Option<Box<dyn RedeemPoll>>,
    next_at: i64,
    room_deadline: Option<i64>,
    /// The code's maker: let in while this waits, so its yes reaches here at once (it dials this machine right after
    /// the yes, see [`Machine::ask_waiting`]).
    maker: KeyId,
    /// The maker is connected now; its connection coming up asks again at once.
    up: bool,
    /// The maker came up while an ask was on its way: ask once more as soon as that one is answered.
    again: bool,
    /// For a computer's device code: the computer whose circle this one is joining (757).
    joins: Option<Joins>,
}

/// The computer whose device code this one used, and when the hold on this computer's own yes ends: a device code's
/// life after the use, so a maker that revoked the code, closed its app or never answers holds it no longer (757).
struct Joins {
    name: String,
    maker: KeyId,
    until: i64,
}

/// A redeem step on its way; poll it without holding the machine, then hand it to [`Machine::redeem_finish`].
pub struct RedeemTicket {
    pub(crate) code: Code,
    pub(crate) join: bool,
    pub(crate) step: RedeemStep,
    pub(crate) poll: Box<dyn RedeemPoll>,
}

impl RedeemTicket {
    pub fn poll(&mut self) -> Option<Result<RedeemReply, String>> {
        self.poll.poll()
    }
}

/// What a redeem step leads to: an answer for the UI, or another step to wait for (a team code's join after its peek).
pub enum Redeemed {
    Done(Value),
    Again(RedeemTicket),
}

/// The id of the run a prompt starts on the machine that runs it (both computers of a link derive it, 17d).
pub fn run_id(message_id: &str, agent: &str) -> String {
    format!("{message_id}-{agent}")
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '-' {
                c
            } else {
                '_'
            }
        })
        .take(96)
        .collect()
}

/// How often a pending join asks the maker again.
pub const REDEEM_RETRY_MS: i64 = 30_000;
/// Code previews kept at once; more than the joins that can wait ([`MAX_WAITING`]), so one can always make room.
const MAX_OFFERS: usize = 33;
/// Joins that can wait for a maker's yes at once; one more is refused before it goes out (843).
const MAX_WAITING: usize = 16;
const _: () = assert!(MAX_WAITING < MAX_OFFERS);
/// Why a join is refused when [`MAX_WAITING`] joins already wait or are on their way (the app words it).
pub(crate) const WAITING_FULL: &str = "waiting_full";
/// How long a join on its way holds its waiting slot when its answer never comes back (a dropped ticket).
const JOIN_HOLD_MS: i64 = 60_000;
/// The prompt sink's queue: prompts waiting for the app to start them.
const RUN_QUEUE: usize = 64;

/// Collects prompts for this machine's agents. A chat without a project folder here (or an app that runs no agents)
/// says no, so the prompt stays held (fail closed) instead of running in some other folder.
struct Sink<'a> {
    out: &'a mut Vec<PeerPrompt>,
    runnable: &'a HashSet<String>,
}

impl PromptSink for Sink<'_> {
    fn deliver(&mut self, p: &PeerPrompt) -> Result<(), String> {
        if !self.runnable.contains(&p.chat_id) {
            return Err("this chat has no project folder on this machine".into());
        }
        if self.out.len() >= RUN_QUEUE {
            return Err("too many runs waiting".into());
        }
        self.out.push(p.clone());
        Ok(())
    }
}

/// A person-to-person chat message someone else sent, delivered here: the app's notification center hears it as a
/// mention-shaped notice naming the chat and the sender. `host_seq` keys it so a replay cannot notify twice.
pub struct PeerNotice {
    pub chat_id: String,
    pub host_seq: u64,
    pub title: String,
    pub sender: String,
    /// The sender's person id in the chat's roster (`sender` is the name shown).
    pub from: String,
    pub text: String,
}

pub struct Machine {
    pub(crate) db: PeerDb,
    /// The data folder `open` was given (corpus.db lives beside peers.db); empty for an in-memory machine.
    pub(crate) dir: PathBuf,
    pub(crate) id: Identity,
    pub(crate) me: Me,
    pub(crate) consent: Option<Consent>,
    pub(crate) settings: PeersSettings,
    start_net: NetFactory,
    pub(crate) net: Box<dyn Net>,
    pub(crate) social: Social,
    social_t: Box<dyn Transport>,
    /// Sealed channel that carries [`seq_peer::PresenceEvent`] heartbeats between linked computers.
    presence_t: Box<dyn Transport>,
    /// Pilot runs this machine is advertising.
    local_runs: Vec<seq_peer::LiveRunPresence>,
    /// Latest live Pilot runs heard from each device id.
    remote_runs: BTreeMap<String, Vec<seq_peer::LiveRunPresence>>,
    presence_dirty: bool,
    /// When this machine last sent its heartbeat (Unix ms).
    presence_sent_at: i64,
    pub(crate) picture: Option<(String, Vec<u8>)>,
    pub(crate) book: CodeBook,
    codes: HashMap<String, (Code, Box<dyn CodeOpen>)>,
    /// Previews by code, oldest first: a new preview or a join makes one the newest; another preview of it does not.
    /// At most [`MAX_OFFERS`].
    offers: Vec<(String, Offered)>,
    waiting: Vec<Waiting>,
    /// Joins sent and not yet answered, by code, with when they went: each holds a waiting slot (843).
    joining: HashMap<String, i64>,
    hosted: BTreeMap<String, Hosted>,
    joined: BTreeMap<String, Joined>,
    pub(crate) teams: BTreeMap<String, TeamLog>,
    /// The chains changed since they were stored: the next store keeps them, in one write with the chats.
    pub(crate) teams_dirty: bool,
    pub(crate) invitations: Vec<ChatInvitation>,
    /// The owner's override of a person's tier here (`set_tier`, Nov 24): it wins over trusted and guest in every chat.
    pub(crate) tiers: BTreeMap<KeyId, seq_peer::Inbound>,
    allowed: HashSet<KeyId>,
    /// Keys let in only because a join here waits on their yes: a maker that never says yes is not "removed".
    allowed_for_wait: HashSet<KeyId>,
    kept: HashSet<KeyId>,
    pub(super) sessions: super::session::Sessions,
    events: Vec<(String, Value)>,
    runs: Vec<RunRequest>,
    /// Prompts whose run has shown no event yet, by `chat/run`, as stored: a run the app closed before it began is
    /// started at the next launch. Its first event takes it out, so a run that began is never started twice.
    queued: BTreeMap<String, (PeerPrompt, bool)>,
    /// The same for runs that showed an event and have not ended: the next launch ends them with the reason.
    begun: BTreeMap<String, (PeerPrompt, bool)>,
    /// Where a queued run of a linked computer was asked to run ([`seq_peer::social::DevicePlace`]), by `chat/run`,
    /// kept with `queued`: the ask that placed it is held only in memory, and a run started again runs there too.
    placed: BTreeMap<String, seq_peer::social::DevicePlace>,
    queued_dirty: bool,
    active: HashMap<(String, String), Active>,
    runner: bool,
    /// The computer new links and shares are made on (Main's `device_host`, which the device sync carries).
    pub(crate) host: Option<KeyId>,
    tap: Option<Tap>,
    #[cfg(test)]
    refuse: Option<Refuse>,
    /// Tests: this machine acts as a team host of an older build, which drops a place move's frame kind
    /// (`SocialFrame::PlaceMove`) it does not know.
    #[cfg(test)]
    pub(crate) drops_place_moves: bool,
    addr: Option<PeerAddr>,
    status_sent: Option<Value>,
    store_error: Option<String>,
    pub(crate) home: Option<PathBuf>,
    /// Where files from peer chats are saved (the composer's attachments folder); never opened or run by itself.
    attachments: Option<PathBuf>,
    pub(crate) blob_store: Option<Arc<dyn seq_peer::blob::BlobPersistence>>,
    /// Shared by every hosted/joined chat so concurrent incomplete file transfers have one machine-wide cap.
    in_flight_blob_budget: seq_peer::blob::InFlightBlobBudget,
    /// Shared by every joined chat: files staged in memory for a host to pull have one machine-wide cap.
    outbound_blob_budget: seq_peer::blob::InFlightBlobBudget,
    /// Files this person asked for, by chat and hash, saved once they arrive whole.
    fetching: HashSet<(String, String)>,
    /// Teams this machine was just let into: the host whose chain it takes.
    pub(crate) expected_teams: HashMap<String, KeyId>,
    /// Each teammate's list of the team chats it hosts.
    pub(crate) team_dir: HashMap<KeyId, (String, Vec<seq_peer::social::TeamChatCard>)>,
    /// When a team's chain and chat list last went to each teammate.
    pub(crate) team_sent: HashMap<(KeyId, String), i64>,
    /// Requests to the hosts of teams other people run to move this person's place to the host it picked, by team
    /// (`peers/host_move.rs`).
    pub(crate) place_asks: BTreeMap<String, super::host_move::PlaceAsk>,
    /// Workspace invites sent and received (`peers/ws_invites.rs`), when each owed frame last went, and which of
    /// the friends owed one were online at the last tick.
    pub(crate) ws: super::ws_invites::WsBook,
    pub(crate) ws_sent: HashMap<String, i64>,
    pub(crate) ws_online: HashSet<KeyId>,
    /// Open team invitation codes carried with a chat/team host move, kept in memory only (never written to disk):
    /// `staged_codes` waits on the new host until it owns the team; `handing_over_codes` waits on the old host until
    /// `host_move_team` finishes shipping.
    pub(crate) staged_codes: HashMap<String, Vec<super::host_move::MovedCode>>,
    pub(crate) handing_over_codes: HashMap<String, Vec<super::host_move::MovedCode>>,
    /// Shared workspaces whose host move just landed on this computer (`(team_id, name)`), drained once by `ws_held`
    /// so `ws_reconcile` creates a local hosted row only on arrival and never recreates a deleted workspace.
    pub(crate) ws_moved_in: Vec<(String, String)>,
    /// Requests for access this machine sent, by chat: the frame's number, for its answer.
    pub(crate) access_asked: HashMap<String, u64>,
    /// An agent's board change or handoff (chat, frame number) that waits for the host's answer.
    pub(crate) waits: HashMap<(String, u64), super::ops::HostWait>,
    /// The real network runs (it starts when the person first uses peer chats).
    online: bool,
    /// Codes that were open when the app last ran: shown as closed by the restart until they would have expired (or
    /// the person dismisses them). Only what the list shows is kept, never the code, its token or its rendezvous.
    pub(crate) restarted: Vec<CodeRecord>,
    /// The code ids last written to the store (`codes`).
    codes_written: Vec<String>,
    /// Linked computers (17d): this computer's own state for them (`devices.rs`).
    pub(crate) dev: super::devices::DeviceState,
    /// Bumped each time the channels are opened on a network again (the device sync opens its own then).
    net_gen: u64,
    /// The app's notification center ([`PeerNotice`]); unset means peer messages make no notification.
    notify: Option<Box<dyn FnMut(PeerNotice) + Send>>,
    /// This machine's own mailbox and what waits for machines that are away (`mailbox.rs`).
    pub(crate) mail: super::mailbox::MailState,
    pub(super) jobs: super::jobs::Jobs,
    /// Saves of chats moving here from another of this person's computers, part by part (`host_move.rs`).
    pub(crate) taking: super::host_move::Taking,
    /// The `seq-relay` WebSocket the person set (`relay_set_url` with `wss://`); it wins over the account's.
    ws_set: Option<String>,
    /// The account's relay (its Nova Connect server) and the computers it holds active, while bound.
    ws_account: Option<(String, Vec<KeyId>)>,
}

/// What the store keeps of an open code, so the list can say it closed when the app restarted: its id (48 bits of a
/// hash of the token's hash: nothing redeems with it, and after a restart nothing answers it at all), kind, target as
/// the list names it, and times. Never the code, its token, its secret or its rendezvous key.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CodeRecord {
    pub id: String,
    pub kind: seq_peer::code::CodeKind,
    pub target: Value,
    pub auto_accept: bool,
    pub created_at: i64,
    pub expires_at: i64,
}

impl CodeRecord {
    fn of(c: &seq_peer::codes::OpenCode) -> CodeRecord {
        CodeRecord {
            id: c.id.clone(),
            kind: c.kind,
            target: views::target(&c.target),
            auto_accept: c.auto_accept,
            created_at: c.created_at,
            expires_at: c.expires_at,
        }
    }

    /// The list's entry: `state: restarted`.
    pub fn view(&self) -> Value {
        json!({ "id": self.id, "kind": self.kind, "target": self.target, "auto_accept": self.auto_accept,
            "created_at": self.created_at, "expires_at": self.expires_at, "state": { "state": "restarted" },
            "failures": 0 })
    }

    /// A record read back from the store: an id as `code_id` spells it.
    fn valid(&self) -> bool {
        self.id.len() == 12 && self.id.chars().all(|c| c.is_ascii_hexdigit())
    }
}

fn create_attachment_temp(dir: &Path, stamp: u128) -> R<(PathBuf, std::fs::File)> {
    for attempt in 0..1024u32 {
        let path = dir.join(format!(".peer-export-{stamp}-{attempt}.part"));
        match std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&path)
        {
            Ok(file) => return Ok((path, file)),
            Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(error) => return Err(error.to_string()),
        }
    }
    Err("no free temporary peer export name".into())
}

fn publish_attachment_noreplace(
    temp: &Path,
    dir: &Path,
    stamp: u128,
    safe_name: &str,
) -> R<PathBuf> {
    for attempt in 0..1024u32 {
        let name = if attempt == 0 {
            format!("{stamp}-{safe_name}")
        } else {
            format!("{stamp}-{attempt}-{safe_name}")
        };
        let destination = dir.join(name);
        match std::fs::hard_link(temp, &destination) {
            Ok(()) => {
                std::fs::remove_file(temp).map_err(|e| e.to_string())?;
                return Ok(destination);
            }
            Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(error) => return Err(error.to_string()),
        }
    }
    Err("no free peer attachment name".into())
}

impl Machine {
    pub fn transport_wake(&self) -> Option<Wake> {
        self.net.wake()
    }

    /// Earliest known state-machine timer in Unix milliseconds. The app also keeps a bounded safety wake.
    pub fn next_deadline(&self, now: i64) -> Option<i64> {
        let mut next = None;
        let mut add = |at: Option<i64>| {
            if let Some(at) = at {
                // A timer that remains due after this pump (for example a full transport queue) is retried
                // promptly but at a bounded rate instead of spinning.
                let at = at.max(now.saturating_add(20));
                next = Some(next.map_or(at, |old: i64| old.min(at)));
            }
        };
        add(self.book.next_deadline());
        add(self.social.next_deadline(now));
        add(self.team_next_deadline(now));
        add(self.ws_next_deadline(now));
        add(self.restarted.iter().map(|c| c.expires_at).min());
        add(self.mail.next_deadline(now));
        add(self.jobs.deadline());
        add(self.device_next_deadline(now));
        for h in self.hosted.values() {
            add(h.s.next_deadline(now));
            if h.meta.project.is_some() {
                add(h.timer.next_deadline());
            }
        }
        for j in self.joined.values() {
            add(j.s.next_deadline(now));
            if j.s.ended().is_none() && j.meta.project.is_some() {
                add(j.timer.next_deadline());
            }
        }
        for waiting in &self.waiting {
            add(waiting.room_deadline);
            if waiting.poll.is_none() {
                add(Some(waiting.next_at));
            }
        }
        next
    }

    /// Open this machine's peer state from the store at `dir/peers.db`, with its key from the OS credential store
    /// (`vault`), and start its network with `start_net`. `default_name` names a first profile.
    pub fn open(
        dir: &Path,
        vault: &dyn KeyVault,
        default_name: &str,
        start_net: NetFactory,
        now: i64,
    ) -> R<Machine> {
        let db = PeerDb::open(&dir.join("peers.db"))?;
        let (blob_store, blob_store_error) =
            match AppBlobStore::open(dir.join("blobs"), PEER_BLOB_QUOTA) {
                Ok(store) => (
                    Some(Arc::new(store) as Arc<dyn seq_peer::blob::BlobPersistence>),
                    None,
                ),
                Err(DiskBlobError::UnsupportedPlatform) => (
                    None,
                    Some("persistent peer blobs are unavailable on this platform".to_string()),
                ),
                Err(e) => return Err(format!("the peer blob store: {e}")),
            };
        let mut machine =
            Machine::with_db_blob_store(db, vault, default_name, start_net, now, blob_store)?;
        machine.dir = dir.to_path_buf();
        // A standing platform note never hides what opening found (state set aside, a chat left unopened).
        if let Some(error) = blob_store_error.filter(|_| machine.store_error.is_none()) {
            machine.note_error(error);
        }
        Ok(machine)
    }

    pub fn with_db(
        db: PeerDb,
        vault: &dyn KeyVault,
        default_name: &str,
        start_net: NetFactory,
        now: i64,
    ) -> R<Machine> {
        Self::with_db_blob_store(db, vault, default_name, start_net, now, None)
    }

    fn with_db_blob_store(
        db: PeerDb,
        vault: &dyn KeyVault,
        default_name: &str,
        start_net: NetFactory,
        now: i64,
        blob_store: Option<Arc<dyn seq_peer::blob::BlobPersistence>>,
    ) -> R<Machine> {
        let id = seq_peer::id::machine_identity(vault)?;
        let name = if views::plain_line(default_name, 80) {
            default_name.trim().to_string()
        } else {
            "Me".to_string()
        };
        let me: Me = db.get("me")?.unwrap_or(Me {
            person_id: person_id_for(&name),
            name: name.clone(),
        });
        let consent: Option<Consent> = db
            .get::<Consent>("consent")?
            .filter(|c| c.check(&id.key()).is_ok());
        let settings: PeersSettings = db.get("settings")?.unwrap_or_default();
        let picture: Option<(String, Vec<u8>)> =
            db.get::<(String, String)>("picture")?
                .and_then(|(ct, data)| {
                    use base64::Engine as _;
                    let bytes = base64::engine::general_purpose::STANDARD
                        .decode(data)
                        .ok()?;
                    seq_peer::social::check_picture(&ct, &bytes).ok()?;
                    Some((ct, bytes))
                });
        let mut profile: Profile = db
            .get::<Profile>("profile")?
            .filter(|p| p.validate().is_ok())
            .unwrap_or_else(|| Profile::new(&me.name, now));
        if picture.is_none() {
            profile.pfp = None;
        }
        let social = Social::new(
            id.clone(),
            profile.clone(),
            picture.as_ref().map(|(_, b)| b.as_slice()),
        )
        .or_else(|_| Social::new(id.clone(), Profile::new(&me.name, now), None))
        .map_err(|e| format!("the profile does not check out: {e:?}"))?;
        // Until the person uses peer chats, nothing goes on the network (no relay hears of this machine).
        let net: Box<dyn Net> = Box::new(super::net::OfflineNet(id.key()));
        let social_t: Box<dyn Transport> =
            Box::new(Sealed::new(Chan(net.channel("social")?), id.clone()));
        let presence_t: Box<dyn Transport> = Box::new(Sealed::new(
            Chan(net.channel("pilot-presence")?),
            id.clone(),
        ));
        let book = CodeBook::new(id.clone(), &me.person_id, &me.name);
        let mut m = Machine {
            db,
            dir: PathBuf::new(),
            id,
            me,
            consent,
            settings,
            start_net,
            net,
            social,
            social_t,
            presence_t,
            local_runs: Vec::new(),
            remote_runs: BTreeMap::new(),
            presence_dirty: false,
            presence_sent_at: 0,
            picture,
            book,
            codes: HashMap::new(),
            offers: vec![],
            waiting: vec![],
            joining: HashMap::new(),
            hosted: BTreeMap::new(),
            joined: BTreeMap::new(),
            teams: BTreeMap::new(),
            teams_dirty: false,
            invitations: vec![],
            tiers: BTreeMap::new(),
            allowed: HashSet::new(),
            allowed_for_wait: HashSet::new(),
            kept: HashSet::new(),
            sessions: Default::default(),
            events: vec![],
            runs: vec![],
            queued: BTreeMap::new(),
            placed: BTreeMap::new(),
            begun: BTreeMap::new(),
            queued_dirty: false,
            active: HashMap::new(),
            runner: false,
            host: None,
            tap: None,
            #[cfg(test)]
            refuse: None,
            #[cfg(test)]
            drops_place_moves: false,
            addr: None,
            status_sent: None,
            store_error: None,
            home: None,
            attachments: None,
            blob_store: blob_store.clone(),
            in_flight_blob_budget: seq_peer::blob::InFlightBlobBudget::default(),
            outbound_blob_budget: seq_peer::blob::InFlightBlobBudget::new(
                seq_peer::blob::OUTBOUND_BLOB_BUDGET,
            ),
            fetching: HashSet::new(),
            expected_teams: HashMap::new(),
            team_dir: HashMap::new(),
            team_sent: HashMap::new(),
            place_asks: BTreeMap::new(),
            ws: Default::default(),
            ws_sent: HashMap::new(),
            ws_online: HashSet::new(),
            staged_codes: HashMap::new(),
            handing_over_codes: HashMap::new(),
            ws_moved_in: vec![],
            access_asked: HashMap::new(),
            waits: HashMap::new(),
            online: false,
            restarted: vec![],
            codes_written: vec![],
            dev: super::devices::DeviceState::default(),
            notify: None,
            net_gen: 0,
            mail: Default::default(),
            jobs: Default::default(),
            taking: Default::default(),
            ws_set: None,
            ws_account: None,
        };
        if let Some(store) = &m.blob_store {
            m.social.set_blob_store(store.clone());
        }
        m.load(now)?;
        m.restore_jobs()?;
        m.finish_removal(now);
        let used = m.consent.is_some()
            || !m.social.friends().is_empty()
            || !m.hosted.is_empty()
            || !m.joined.is_empty()
            || !m.teams.is_empty()
            || !m.social.device_keys().is_empty();
        if used {
            m.go_online()?;
        }
        Ok(m)
    }

    /// Start the real network (once): the person uses peer chats.
    pub(crate) fn go_online(&mut self) -> R<()> {
        if self.online {
            return Ok(());
        }
        let net = (self.start_net)(&self.id, &self.settings)?;
        self.net = net;
        self.online = true;
        self.allowed.clear();
        self.kept.clear();
        self.addr = None;
        self.restore_addrs();
        self.restore_host_addrs();
        self.reopen_channels()?;
        self.sync_links();
        Ok(())
    }

    /// The network has just started and knows no one: each joined chat's host that a move named an address for goes
    /// back in (a computer this one may never have met, so no other address of it is kept).
    fn restore_host_addrs(&self) {
        for j in self.joined.values() {
            let (host, roster) = (j.s.host(), j.s.roster());
            let moved_here = roster.is_some_and(|r| r.owner().is_some_and(|o| o.key == host));
            if let Some(a) = roster
                .and_then(|r| r.host_addr.clone())
                .filter(|_| moved_here)
            {
                self.net.add_addr(host, a);
            }
        }
    }

    /// Whether the network runs (it starts when the person first uses peer chats).
    pub fn is_online(&self) -> bool {
        self.online
    }

    /// The app is closing: the network goes now (the router's port mapping is deleted before this returns, waiting
    /// for the router at most a second), and nothing starts it again.
    pub fn shutdown(&mut self) {
        let _ = self.persist();
        self.jobs.channel = None;
        self.net = Box::new(super::net::OfflineNet(self.id.key()));
        self.online = true;
        self.net_gen += 1;
    }

    /// Friends, teams, invitations and chats from the store. A chat whose saved state does not check out is left
    /// in the store and not run (fail closed); its reason is in the status.
    fn load(&mut self, now: i64) -> R<()> {
        // Codes open when the app last ran: closed now (neither a code nor its token was kept, so nothing answers them).
        let codes: Vec<CodeRecord> = self.db.get("codes")?.unwrap_or_default();
        self.codes_written = codes.iter().map(|c| c.id.clone()).collect();
        self.restarted = codes
            .into_iter()
            .filter(|c| c.valid() && c.expires_at > now)
            .take(seq_peer::codes::MAX_OPEN_CODES)
            .collect();
        for c in self.restarted.clone() {
            self.emit(
                "peers://invite",
                json!({ "id": c.id, "state": "restarted" }),
            );
        }
        let friends: Vec<Friend> = self.db.get("friends")?.unwrap_or_default();
        for f in friends {
            if views::valid_id(&f.person_id) && views::plain_line(&f.name, 80) {
                self.social.add_friend(f);
            }
        }
        // After the devices: a team whose owner's place moved from here to another of them keeps its people here.
        self.load_devices(now)?;
        let teams: BTreeMap<String, Vec<seq_peer::team::Signed>> =
            self.db.get("teams")?.unwrap_or_default();
        for (tid, entries) in teams {
            match TeamLog::from_entries(&entries) {
                Ok(log) if log.team().id == tid => {
                    self.social.set_team(log.team());
                    self.teams.insert(tid, log);
                }
                _ => self.note_error(format!("the saved team {tid} does not verify")),
            }
        }
        self.place_asks = self
            .db
            .get(super::host_move::ASKS)
            .ok()
            .flatten()
            .unwrap_or_default();
        self.load_ws();
        // A thread map or a sync place that does not read is set aside: runs and the sync go on from empty.
        let _ = super::github_link::kept::<BTreeMap<String, i64>>(self, "threads");
        let _ = super::github_link::kept::<seq_sync::SyncState>(self, "sync");
        self.invitations = self
            .db
            .get::<Vec<ChatInvitation>>("invitations")?
            .unwrap_or_default()
            .into_iter()
            .filter(|i| i.expires_at > now && i.to == self.id.key())
            .collect();
        let tiers: Vec<(KeyId, seq_peer::Inbound)> = self.db.get("tiers")?.unwrap_or_default();
        self.tiers = tiers.into_iter().collect();
        self.mail_load()?;
        for row in self.db.chats()? {
            // Settings that do not read leave the chat as it is on disk, as a saved state that does not read does: it
            // is not opened with made-up ones (fetch on, no title) that the next save would write over them.
            let meta: ChatMeta = match crate::json_from_str(&row.meta) {
                Ok(m) => m,
                Err(e) => {
                    self.note_error(format!(
                        "chat {}: its settings do not read: {e}",
                        row.chat_id
                    ));
                    continue;
                }
            };
            match row.role.as_str() {
                "host" => {
                    let Some(consent) = self.consent.clone() else {
                        self.note_error(format!(
                            "chat {}: the risk notice is not acknowledged here",
                            row.chat_id
                        ));
                        continue;
                    };
                    let saved: HostSaved = match crate::json_from_str(&row.saved) {
                        Ok(s) => s,
                        Err(e) => {
                            self.note_error(format!("chat {}: {e}", row.chat_id));
                            continue;
                        }
                    };
                    let log: Vec<SavedEntry> = self
                        .db
                        .log(&row.chat_id)?
                        .iter()
                        .filter_map(|e| crate::json_from_str(e).ok())
                        .collect();
                    match HostSession::restore(self.id.clone(), &consent, saved, log, now) {
                        Ok(mut s) => {
                            if let Err(e) =
                                s.set_in_flight_blob_budget(self.in_flight_blob_budget.clone())
                            {
                                self.note_error(format!("chat {}: {e}", row.chat_id));
                                continue;
                            }
                            if let Some(store) = &self.blob_store {
                                s.set_blob_store(store.clone());
                            }
                            let t = self.chan(&row.chat_id)?;
                            let head = s.head();
                            let timer = FetchTimer::new(meta.fetch);
                            self.hosted.insert(
                                row.chat_id.clone(),
                                Hosted {
                                    s,
                                    t,
                                    meta,
                                    saved: row.saved,
                                    saved_meta: row.meta,
                                    saved_head: head,
                                    timer,
                                    dirty: false,
                                },
                            );
                        }
                        Err(e) => self.note_error(format!("chat {}: {e}", row.chat_id)),
                    }
                }
                "member" => {
                    let saved: MemberSaved = match crate::json_from_str(&row.saved) {
                        Ok(s) => s,
                        Err(e) => {
                            self.note_error(format!("chat {}: {e}", row.chat_id));
                            continue;
                        }
                    };
                    match MemberSession::restore(self.id.clone(), saved) {
                        Ok(mut s) => {
                            if let Err(e) = s
                                .set_in_flight_blob_budget(self.in_flight_blob_budget.clone())
                                .and_then(|()| {
                                    s.set_outbound_blob_budget(self.outbound_blob_budget.clone())
                                })
                            {
                                self.note_error(format!("chat {}: {e}", row.chat_id));
                                continue;
                            }
                            if let Some(store) = &self.blob_store {
                                s.set_blob_store(store.clone());
                            }
                            if let Some(c) = &self.consent {
                                let _ = s.set_consent(c.clone());
                            }
                            let t = self.chan(&row.chat_id)?;
                            let timer = FetchTimer::new(meta.fetch);
                            self.joined.insert(
                                row.chat_id.clone(),
                                Joined {
                                    s,
                                    t,
                                    meta,
                                    saved: row.saved,
                                    saved_meta: row.meta,
                                    history: vec![],
                                    timer,
                                    dirty: false,
                                },
                            );
                        }
                        Err(e) => self.note_error(format!("chat {}: {e}", row.chat_id)),
                    }
                }
                _ => {}
            }
        }
        self.reconcile_device_asks()?;
        self.sync_links();
        let unstarted: BTreeMap<String, (PeerPrompt, bool)> =
            self.db.get("runs")?.unwrap_or_default();
        let cut: BTreeMap<String, (PeerPrompt, bool)> =
            self.db.get("runs_begun")?.unwrap_or_default();
        self.queued_dirty = !unstarted.is_empty() || !cut.is_empty();
        self.placed = self.db.get("runs_placed")?.unwrap_or_default();
        // The side saved with each run is not read: `queue_runs` takes it from the chat as it is now.
        for (p, _) in unstarted.into_values() {
            self.queue_runs(vec![p]);
        }
        let queued = &self.queued;
        self.placed.retain(|k, _| queued.contains_key(k));
        for (p, _) in cut.into_values() {
            let run = run_id(&p.message_id, &p.agent);
            if let Some(h) = self.hosted.get_mut(&p.chat_id) {
                h.s.agent_resumed(&run, &p.agent);
            } else if let Some(j) = self.joined.get_mut(&p.chat_id) {
                j.s.agent_resumed(&run, &p.agent);
            }
            let chat = p.chat_id.clone();
            self.queue_runs(vec![p]);
            self.runs.retain(|r| r.run != run || r.chat_id != chat);
            let why = "the app closed while this run was working: ask again to run it";
            self.fail_run(&chat, &run, why, now);
        }
        Ok(())
    }

    pub(crate) fn note_error(&mut self, why: String) {
        self.store_error = Some(why);
    }

    /// A sealed channel on the network (and the plaintext tap in tests).
    pub(crate) fn chan(&self, name: &str) -> R<Box<dyn Transport>> {
        let sealed = Sealed::new(Chan(self.net.channel(name)?), self.id.clone());
        Ok(match &self.tap {
            Some(tap) => Box::new(Tapped {
                inner: sealed,
                name: name.into(),
                tap: tap.clone(),
                #[cfg(test)]
                refuse: self.refuse.clone(),
            }),
            None => Box::new(sealed),
        })
    }

    /// Tests: record every frame this machine sends, in plaintext (above sealing). Channels opened before are
    /// reopened so they are recorded too.
    pub fn set_tap(&mut self, tap: Tap) -> R<()> {
        self.tap = Some(tap);
        self.reopen_channels()
    }

    /// Tests: the frames `refuse` picks are answered offline, as iroh answers a frame on a connection that just closed
    /// while another lives. Channels opened before are reopened, as [`Machine::set_tap`] does.
    #[cfg(test)]
    pub fn set_refuse(&mut self, refuse: Refuse) -> R<()> {
        self.refuse = Some(refuse);
        self.tap.get_or_insert_with(Arc::default);
        self.reopen_channels()
    }

    fn reopen_channels(&mut self) -> R<()> {
        self.net_gen += 1;
        self.social_t = self.chan("social")?;
        self.presence_t = self.chan("pilot-presence")?;
        self.presence_dirty =
            !self.local_runs.is_empty() || !self.local_capability_tokens().is_empty();
        self.jobs.channel = Some(self.chan(super::jobs::CHANNEL)?);
        let hosted: Vec<String> = self.hosted.keys().cloned().collect();
        for c in hosted {
            let t = self.chan(&c)?;
            if let Some(h) = self.hosted.get_mut(&c) {
                h.t = t;
            }
        }
        let joined: Vec<String> = self.joined.keys().cloned().collect();
        for c in joined {
            let t = self.chan(&c)?;
            if let Some(j) = self.joined.get_mut(&c) {
                j.t = t;
            }
        }
        Ok(())
    }

    /// The app runs agents for peer prompts (tests and the browser build may not).
    pub fn set_runner(&mut self, yes: bool) {
        self.runner = yes;
    }

    /// The home folder, hidden as `~` in what peers see of this machine's runs.
    pub fn set_home(&mut self, home: Option<PathBuf>) {
        self.home = home;
    }

    /// The folder files from peer chats are saved in.
    pub fn set_attachments(&mut self, dir: Option<PathBuf>) {
        self.attachments = dir;
    }

    /// Fetch a file shared in a chat and save it under the attachments folder (sanitized name, never run): the
    /// path comes back now when this machine has it, else in `peer://blob_ready` once it arrives whole.
    pub fn fetch_file(&mut self, chat: &str, hash: &str, now: i64) -> R<Value> {
        if let Some(h) = self.hosted.get(chat) {
            let meta =
                h.s.artifact_meta(hash)
                    .cloned()
                    .ok_or("that file is not here (yet)")?;
            let path = if self.disk_blob_meta(hash)?.is_some() {
                self.save_disk_blob(&meta.name, hash)?
            } else {
                let (_, bytes) = h.s.blob(hash).ok_or("that file is not here (yet)")?;
                self.save_file(&meta.name, bytes)?
            };
            return Ok(json!({ "path": path }));
        }
        let (name, bytes) = {
            let j = self
                .joined
                .get_mut(chat)
                .ok_or_else(|| format!("chat {chat} is not on this machine"))?;
            let name =
                j.s.saved()
                    .metas
                    .into_iter()
                    .find(|m| m.hash == hash)
                    .map(|m| m.name);
            (name, j.s.file(hash).map(<[u8]>::to_vec))
        };
        let disk_meta = if name.is_some() {
            self.disk_blob_meta(hash)?
        } else {
            None
        };
        if disk_meta.is_some() {
            let path = self.save_disk_blob(name.as_deref().expect("checked"), hash)?;
            return Ok(json!({ "path": path }));
        }
        if let Some(bytes) = bytes {
            let path = self.save_file(name.as_deref().unwrap_or("file"), &bytes)?;
            return Ok(json!({ "path": path }));
        }
        let j = self.joined.get_mut(chat).expect("checked above");
        j.s.fetch(hash, now).map_err(|e| e.detail())?;
        self.fetching.insert((chat.to_string(), hash.to_string()));
        Ok(json!({ "path": null, "fetching": true }))
    }

    fn save_file(&self, name: &str, bytes: &[u8]) -> R<String> {
        let dir = self
            .attachments
            .clone()
            .ok_or("no folder for files on this machine")?;
        std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
        let at = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_millis())
            .unwrap_or(0);
        let safe = seq_peer::blob::safe_name(name);
        let (tmp, mut file) = create_attachment_temp(&dir, at)?;
        let result = (|| {
            file.write_all(bytes).map_err(|e| e.to_string())?;
            file.sync_all().map_err(|e| e.to_string())?;
            let path = publish_attachment_noreplace(&tmp, &dir, at, &safe)?;
            Ok(path.to_string_lossy().into_owned())
        })();
        if result.is_err() {
            let _ = std::fs::remove_file(&tmp);
        }
        result
    }

    fn disk_blob_meta(&self, hash: &str) -> R<Option<seq_peer::blob::BlobMeta>> {
        self.blob_store
            .as_ref()
            .map(|store| store.metadata(hash))
            .transpose()
            .map(Option::flatten)
    }

    fn save_disk_blob(&self, name: &str, hash: &str) -> R<String> {
        let store = self
            .blob_store
            .as_ref()
            .ok_or_else(|| "persistent peer blobs are unavailable".to_string())?;
        let dir = self
            .attachments
            .clone()
            .ok_or("no folder for files on this machine")?;
        std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
        let at = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_millis())
            .unwrap_or(0);
        let safe = seq_peer::blob::safe_name(name);
        let (tmp, mut file) = create_attachment_temp(&dir, at)?;
        let result = (|| {
            let stored = store
                .copy_to_writer(hash, &mut file)?
                .ok_or_else(|| "that file is not here (yet)".to_string())?;
            if stored.hash != hash {
                return Err("peer blob metadata changed while saving".into());
            }
            file.sync_all().map_err(|e| e.to_string())?;
            let path = publish_attachment_noreplace(&tmp, &dir, at, &safe)?;
            Ok(path.to_string_lossy().into_owned())
        })();
        if result.is_err() {
            let _ = std::fs::remove_file(&tmp);
        }
        result
    }

    /// A run that could not start here: members see it end with the reason, and nothing is posted for it.
    pub fn run_failed(&mut self, chat: &str, run: &str, why: &str, now: i64) {
        self.fail_run(
            chat,
            run,
            &format!("could not start on the host: {why}"),
            now,
        );
    }

    /// [`Machine::run_failed`] with `reason` as members read it, word for word.
    pub(crate) fn fail_run(&mut self, chat: &str, run: &str, reason: &str, now: i64) {
        self.set_run_outcome(
            chat,
            run,
            PeerOutcome {
                kind: seq_peer::stream::PeerOutcomeKind::Failed,
                reason: Some(reason.to_string()),
            },
        );
        let msg = AgentEvent::Error {
            message: reason.to_string(),
        };
        self.run_event(chat, run, msg, now);
        if let Some(a) = self.active.get_mut(&(chat.to_string(), run.to_string())) {
            a.text.clear();
        }
        self.run_event(
            chat,
            run,
            AgentEvent::Exit {
                code: Some(1),
                duration_ms: 0,
                stderr_tail: String::new(),
                termination: None,
            },
            now,
        );
        self.run_done(chat, run, now);
    }

    /// The store thread a chat's agent runs in on this machine (`chat/agent`), if one was made.
    pub fn thread_for(&self, chat: &str, agent: &str) -> R<Option<i64>> {
        self.thread_asked(chat, agent, None)
    }

    /// The store thread a chat's agent runs in on this machine for the thread `asked` from (a linked computer's thread,
    /// by its portable id: `chat/agent/asked`, each of the person's threads in its own), else for the chat
    /// (`chat/agent`), if one was made.
    pub fn thread_asked(&self, chat: &str, agent: &str, asked: Option<&str>) -> R<Option<i64>> {
        let all: BTreeMap<String, i64> = self.db.get("threads")?.unwrap_or_default();
        Ok(all.get(&thread_key(chat, agent, asked)).copied())
    }

    /// The chat and the agent whose turns run in store thread `thread` on this machine.
    pub fn chat_agent_of(&self, thread: i64) -> R<Option<(String, String)>> {
        let all: BTreeMap<String, i64> = self.db.get("threads")?.unwrap_or_default();
        let Some((key, _)) = all.into_iter().find(|(_, t)| *t == thread) else {
            return Ok(None);
        };
        // Neither a chat id nor an agent id has a `/` (views::valid_id): `chat/agent`, then the asking thread.
        let mut parts = key.splitn(3, '/');
        Ok(parts
            .next()
            .zip(parts.next())
            .map(|(c, a)| (c.into(), a.into())))
    }

    /// The store threads the chat `chat` opened here for the threads it asks from, each with its key.
    pub fn asked_threads(&self, chat: &str) -> R<Vec<(String, i64)>> {
        let all: BTreeMap<String, i64> = self.db.get("threads")?.unwrap_or_default();
        Ok((all.into_iter())
            .filter(|(k, _)| asked_by(k, chat))
            .collect())
    }

    /// Forget the threads the chat `chat` opened here for threads it asks from that are `gone` (deleted here), by key and
    /// thread together, so a thread made meanwhile with a gone one's id stays: each gives its place back, and its asking
    /// thread gets a new thread if it asks again.
    pub fn forget_asked_threads(&mut self, chat: &str, gone: &BTreeSet<(String, i64)>) -> R<()> {
        let mut all: BTreeMap<String, i64> = self.db.get("threads")?.unwrap_or_default();
        let before = all.len();
        all.retain(|k, t| !(asked_by(k, chat) && gone.contains(&(k.clone(), *t))));
        match all.len() == before {
            true => Ok(()),
            false => self.save("threads", &all),
        }
    }

    /// Whether the chat `chat` may open one more thread here for a thread it asks from: fewer than
    /// [`MAX_ASKED_THREADS`] open (a thread in `shut`, archived here, does not count), or the words to say why not.
    pub fn asked_thread_room(&self, chat: &str, shut: &BTreeSet<i64>) -> R<()> {
        let all: BTreeMap<String, i64> = self.db.get("threads")?.unwrap_or_default();
        asked_full(&all, chat, shut).map_or(Ok(()), Err)
    }

    pub fn set_thread_for(&mut self, chat: &str, agent: &str, thread: i64) -> R<()> {
        self.set_thread_asked(chat, agent, None, thread, &BTreeSet::new())
            .map(|_| ())
    }

    /// [`Machine::set_thread_for`] for the thread `asked` from ([`Machine::thread_asked`]); a new one only while
    /// [`Machine::asked_thread_room`] says so, checked again here so two asks at the limit cannot both get one. A thread
    /// already kept for it stays: that one is returned, and `thread` is not kept.
    pub fn set_thread_asked(
        &mut self,
        chat: &str,
        agent: &str,
        asked: Option<&str>,
        thread: i64,
        shut: &BTreeSet<i64>,
    ) -> R<i64> {
        let mut all: BTreeMap<String, i64> = self.db.get("threads")?.unwrap_or_default();
        let key = thread_key(chat, agent, asked);
        if let Some(kept) = all.get(&key) {
            return Ok(*kept);
        }
        if asked.is_some() {
            if let Some(why) = asked_full(&all, chat, shut) {
                return Err(why);
            }
        }
        all.insert(key, thread);
        self.save("threads", &all)?;
        Ok(thread)
    }

    /// Invitations into chats waiting for this person's answer.
    pub fn invitations_view(&self) -> Value {
        Value::Array(
            self.invitations
                .iter()
                .map(|i| {
                    let mut v = json!({ "chat_id": i.chat_id, "title": i.title, "by": i.by, "by_name": i.by_name,
                        "host": i.host, "fingerprint": i.host.fingerprint(), "expires_at": i.expires_at });
                    // Whose key sent it and when it came (839, 964): neither for one saved before they were kept.
                    if let Some(k) = i.sender {
                        v["by_key"] = json!(k);
                    }
                    if let Some(at) = i.at {
                        v["at"] = json!(at);
                    }
                    v
                })
                .collect(),
        )
    }

    pub fn key(&self) -> KeyId {
        self.id.key()
    }

    pub fn me(&self) -> &Me {
        &self.me
    }

    /// The name `key` goes by now, where this computer knows it: this person's own, or the latest profile that key
    /// sent. A roster keeps the name a person joined with.
    pub(crate) fn current_name(&self, key: &KeyId) -> Option<String> {
        if *key == self.key() {
            return Some(self.me.name.clone());
        }
        self.social.profile_of(key).map(|p| p.name.clone())
    }

    pub fn consented(&self) -> bool {
        self.consent.is_some()
    }

    pub(crate) fn emit(&mut self, name: &str, payload: Value) {
        if self.events.len() < 4096 {
            self.events.push((name.to_string(), payload));
        }
    }

    pub fn take_events(&mut self) -> Vec<(String, Value)> {
        std::mem::take(&mut self.events)
    }

    pub fn take_runs(&mut self) -> Vec<RunRequest> {
        std::mem::take(&mut self.runs)
    }

    pub(crate) fn hide_for(&self, meta: &ChatMeta) -> Hide {
        Hide::new(
            meta.project.as_deref(),
            &meta.display(),
            self.home.as_deref(),
        )
    }

    // ------------------------------------------------------------------------------------------------------------
    // Chats this machine hosts or is in.

    pub(crate) fn hosted(&self, chat: &str) -> Option<&HostSession> {
        self.hosted.get(chat).map(|h| &h.s)
    }

    pub(crate) fn hosted_mut(&mut self, chat: &str) -> Option<&mut HostSession> {
        self.hosted.get_mut(chat).map(|h| &mut h.s)
    }

    pub(crate) fn joined_session(&self, chat: &str) -> Option<&MemberSession> {
        self.joined.get(chat).map(|j| &j.s)
    }

    pub(crate) fn joined_session_mut(&mut self, chat: &str) -> Option<&mut MemberSession> {
        self.joined.get_mut(chat).map(|j| &mut j.s)
    }

    pub(crate) fn device_outbox_has(&self, chat: &str, sequence: u64) -> bool {
        self.joined
            .get(chat)
            .is_some_and(|j| j.s.saved().outbox.iter().any(|(seq, _)| *seq == sequence))
    }

    #[cfg(test)]
    pub(crate) fn replay_member_sequence(
        &mut self,
        chat: &str,
        sequence: u64,
        copies: usize,
    ) -> R<()> {
        let bytes = self
            .joined
            .get(chat)
            .and_then(|j| {
                j.s.saved()
                    .outbox
                    .into_iter()
                    .find(|(seq, _)| *seq == sequence)
            })
            .map(|(_, bytes)| bytes.into_bytes())
            .ok_or("the test sequence is not in the member outbox")?;
        let j = self
            .joined
            .get_mut(chat)
            .ok_or("this machine is not in the chat")?;
        for _ in 0..copies {
            j.s.raw_control(bytes.clone());
        }
        Ok(())
    }

    /// Restore the last committed member session after a failed atomic device ask commit. The caller first persists
    /// any existing dirty changes, so this cannot discard unrelated in-memory work.
    pub(crate) fn restore_committed_member(&mut self, chat: &str) -> R<()> {
        let saved = self
            .joined
            .get(chat)
            .map(|j| j.saved.clone())
            .ok_or("chat disappeared")?;
        let saved: MemberSaved = crate::json_from_str(&saved).map_err(|x| x.to_string())?;
        let mut session =
            MemberSession::restore(self.id.clone(), saved).map_err(|x| format!("{x:?}"))?;
        session
            .set_in_flight_blob_budget(self.in_flight_blob_budget.clone())
            .map_err(str::to_string)?;
        session
            .set_outbound_blob_budget(self.outbound_blob_budget.clone())
            .map_err(str::to_string)?;
        if let Some(consent) = &self.consent {
            let _ = session.set_consent(consent.clone());
        }
        if let Some(joined) = self.joined.get_mut(chat) {
            joined.s = session;
            joined.dirty = false;
            joined.history.clear();
        }
        Ok(())
    }

    /// This machine hosts the chat or is in it.
    pub fn has_chat(&self, chat: &str) -> bool {
        self.hosted.contains_key(chat) || self.joined.contains_key(chat)
    }

    /// The chat's name as this computer shows it: a link chat's is the other computer's Devices name
    /// ([`Machine::link_chat_title`]), any other the stored title.
    pub fn chat_meta_title(&self, chat: &str) -> String {
        self.link_chat_title(chat)
            .or_else(|| self.chat_meta(chat).map(|m| m.title.clone()))
            .unwrap_or_default()
    }

    /// The app's notification center ([`PeerNotice`]), set once at startup; unset means peer messages make no
    /// notification at all.
    pub fn set_notify_sink(&mut self, sink: Box<dyn FnMut(PeerNotice) + Send>) {
        self.notify = Some(sink);
    }

    /// A delivered person-to-person message this machine did not send: the notification center hears it once.
    /// Side threads, prompts and this person's own words never come here (their events are not `Message`, or are
    /// the run path's own notices); a sink that cannot write means no notification, never a lost message.
    fn note_peer_message(&mut self, chat: &str, host_seq: u64, from: &str, text: &str) {
        if from == self.me.person_id {
            return;
        }
        let title = self.chat_meta_title(chat);
        // A notification is a display surface: the sender's name is cleaned like every other shown name (932), the
        // short key standing in when nothing is left; a sender the roster does not know falls back to "Someone".
        let short = self
            .hosted(chat)
            .map(|s| s.roster())
            .or_else(|| self.joined_session(chat).and_then(|s| s.roster()))
            .and_then(|r| r.person(from))
            .map_or_else(|| "Someone".to_string(), |p| p.key.short());
        let sender = views::clean_name(&self.person_name(chat, from), &short, 80);
        if let Some(notify) = self.notify.as_mut() {
            notify(PeerNotice {
                chat_id: chat.into(),
                host_seq,
                title,
                sender,
                from: from.into(),
                text: text.into(),
            });
        }
    }

    /// Share-thread S3: the name a person's line in chat `chat` goes under in the thread the chat shares, when this
    /// machine hosts it and the line is someone else's (the owner's own lines are the thread's already). None for an
    /// agent's line, a chat not hosted here, or the owner.
    pub(crate) fn shared_line_author(&self, chat: &str, from: &str) -> Option<String> {
        if let Some(j) = self.joined.get(chat).filter(|_| chat.starts_with("r:")) {
            let person = j.s.roster()?.person(from)?;
            return (person.key != self.key()).then(|| person.name.clone());
        }
        let h = self.hosted.get(chat)?;
        if from == h.s.person() {
            return None;
        }
        h.s.roster().person(from).map(|p| p.name.clone())
    }

    /// A person's display name in a chat (their roster entry), else their id.
    pub(crate) fn person_name(&self, chat: &str, id: &str) -> String {
        let roster = self
            .hosted(chat)
            .map(|s| s.roster())
            .or_else(|| self.joined_session(chat).and_then(|s| s.roster()));
        roster
            .and_then(|r| r.person(id))
            .map(|p| p.name.clone())
            .unwrap_or_else(|| id.to_string())
    }

    pub(crate) fn chat_meta(&self, chat: &str) -> Option<&ChatMeta> {
        self.hosted
            .get(chat)
            .map(|h| &h.meta)
            .or_else(|| self.joined.get(chat).map(|j| &j.meta))
    }

    /// The roster of `chat` from whichever session holds it here (a member's before its first snapshot: none).
    pub(super) fn chat_roster(&self, chat: &str) -> Option<&seq_peer::roster::Roster> {
        self.hosted
            .get(chat)
            .map(|h| h.s.roster())
            .or_else(|| self.joined.get(chat).and_then(|j| j.s.roster()))
    }

    /// Open `agent`'s run card in `chat` on whichever session holds it; the refusal, when it is refused.
    fn chat_agent_started(
        &mut self,
        chat: &str,
        run: &str,
        agent: &str,
    ) -> Option<seq_peer::wire::Refusal> {
        if let Some(h) = self.hosted.get_mut(chat) {
            return h.s.agent_started(run, agent).err();
        }
        self.joined
            .get_mut(chat)
            .and_then(|j| j.s.agent_started(run, agent).err())
    }

    pub(crate) fn set_chat_meta(&mut self, chat: &str, meta: ChatMeta) {
        if let Some(h) = self.hosted.get_mut(chat) {
            h.timer.set_config(meta.fetch);
            h.meta = meta;
            h.dirty = true;
        } else if let Some(j) = self.joined.get_mut(chat) {
            j.timer.set_config(meta.fetch);
            j.meta = meta;
            j.dirty = true;
        }
    }

    pub(crate) fn hosted_ids(&self) -> Vec<String> {
        self.hosted.keys().cloned().collect()
    }

    pub(crate) fn joined_ids(&self) -> Vec<String> {
        self.joined.keys().cloned().collect()
    }

    /// Host a new chat here (the person acknowledged the risk notice).
    pub(crate) fn insert_hosted(&mut self, mut s: HostSession, meta: ChatMeta) -> R<()> {
        s.set_in_flight_blob_budget(self.in_flight_blob_budget.clone())
            .map_err(str::to_string)?;
        if let Some(store) = &self.blob_store {
            s.set_blob_store(store.clone());
        }
        let chat = s.roster().chat_id.clone();
        let t = self.chan(&chat)?;
        let timer = FetchTimer::new(meta.fetch);
        self.hosted.insert(
            chat,
            Hosted {
                s,
                t,
                meta,
                saved: String::new(),
                saved_meta: String::new(),
                saved_head: 0,
                timer,
                dirty: true,
            },
        );
        self.sync_links();
        self.persist()
    }

    /// Join a chat hosted on another machine (an accepted invitation or code).
    pub(crate) fn insert_joined(&mut self, mut s: MemberSession, meta: ChatMeta) -> R<()> {
        s.set_in_flight_blob_budget(self.in_flight_blob_budget.clone())
            .map_err(str::to_string)?;
        s.set_outbound_blob_budget(self.outbound_blob_budget.clone())
            .map_err(str::to_string)?;
        if let Some(store) = &self.blob_store {
            s.set_blob_store(store.clone());
        }
        if let Some(c) = &self.consent {
            let _ = s.set_consent(c.clone());
        }
        let chat = s.chat_id().to_string();
        if self.hosted.contains_key(&chat) {
            return Err("this machine hosts that chat".into());
        }
        let t = self.chan(&chat)?;
        let timer = FetchTimer::new(meta.fetch);
        self.joined.insert(
            chat,
            Joined {
                s,
                t,
                meta,
                saved: String::new(),
                saved_meta: String::new(),
                history: vec![],
                timer,
                dirty: true,
            },
        );
        self.sync_links();
        self.persist()
    }

    pub(crate) fn with_host<T>(
        &mut self,
        chat: &str,
        f: impl FnOnce(&mut HostSession, &mut dyn PromptSink) -> T,
    ) -> R<T> {
        let runnable = self.runnable();
        let mut out = vec![];
        let h = self
            .hosted
            .get_mut(chat)
            .ok_or_else(|| format!("chat {chat} is not hosted on this machine"))?;
        let mut sink = Sink {
            out: &mut out,
            runnable: &runnable,
        };
        h.dirty = true;
        let r = f(&mut h.s, &mut sink);
        self.queue_runs(out);
        self.after_host_events(chat);
        Ok(r)
    }

    pub(crate) fn with_member<T>(
        &mut self,
        chat: &str,
        f: impl FnOnce(&mut MemberSession) -> T,
    ) -> R<T> {
        let j = self
            .joined
            .get_mut(chat)
            .ok_or_else(|| format!("this machine is not in chat {chat}"))?;
        j.dirty = true;
        let r = f(&mut j.s);
        self.after_member_events(chat);
        Ok(r)
    }

    /// Chats this machine can courier team-memory notes through (S10): hosted chats order their own log,
    /// joined chats send the signed frame to the host.
    pub fn note_chats(&self) -> Vec<String> {
        self.hosted
            .keys()
            .chain(self.joined.keys())
            .cloned()
            .collect()
    }

    /// Send one note into the chat's shared brain. `uid` is the caller's stable id (an outbox row's) so a
    /// retried send materializes once on every machine.
    pub fn team_note(
        &mut self,
        chat: &str,
        uid: &str,
        topic: &str,
        text: &str,
        now: i64,
    ) -> R<u64> {
        let r = if self.hosted.contains_key(chat) {
            self.with_host(chat, |h, _| h.send_team_note(uid, topic, text, now))
        } else {
            self.with_member(chat, |m| m.send_team_note(uid, topic, text, now))
        };
        r.and_then(|r| r.map_err(|e| format!("{e:?}")))
    }

    /// Send one edit of shared doc `uid` (a Yrs update, from `docs::edit`) to the chat; every machine merges it.
    pub fn doc_update(
        &mut self,
        chat: &str,
        uid: &str,
        title: &str,
        update: &[u8],
        now: i64,
    ) -> R<u64> {
        use base64::Engine;
        let update = base64::engine::general_purpose::STANDARD.encode(update);
        let r = if self.hosted.contains_key(chat) {
            self.with_host(chat, |h, _| h.send_doc_update(uid, title, &update, now))
        } else {
            self.with_member(chat, |m| m.send_doc_update(uid, title, &update, now))
        };
        r.and_then(|r| r.map_err(|e| format!("{e:?}")))
    }

    /// Where this person is in doc `uid` of `chat` (`at: None` once they leave it), for whoever is online there now.
    pub fn doc_cursor(
        &mut self,
        chat: &str,
        uid: &str,
        at: Option<u32>,
        len: u32,
        now: i64,
    ) -> R<()> {
        let cursor = seq_peer::wire::DocCursor {
            member: self.me().person_id.clone(),
            uid: uid.into(),
            at,
            len,
        };
        if self.hosted.contains_key(chat) {
            self.with_host(chat, |h, _| h.send_doc_cursor(cursor, now))?
                .map_err(|e| format!("{e:?}"))
        } else {
            self.with_member(chat, |m| m.send_doc_cursor(cursor, now))
        }
    }

    /// Post what `run` of this person's `agent` did to the chat, under this machine's signature ([`RunReceipt`]).
    pub fn post_run_receipt(
        &mut self,
        chat: &str,
        run: &str,
        agent: &str,
        outcome: PeerOutcomeKind,
        receipt: sequence_core::receipt::Receipt,
        now: i64,
    ) -> R<u64> {
        let r = RunReceipt {
            run: run.into(),
            agent: agent.into(),
            by: String::new(),
            outcome,
            receipt,
        };
        let out = if self.hosted.contains_key(chat) {
            self.with_host(chat, |h, _| h.post_run_receipt(r, now))
        } else {
            self.with_member(chat, |m| m.post_run_receipt(r, now))
        };
        out.and_then(|r| r.map_err(|e| format!("{e:?}")))
    }

    pub(crate) fn release_member(&mut self, chat: &str, held: u64) -> R<()> {
        let runnable = self.runnable();
        let mut out = vec![];
        let j = self
            .joined
            .get_mut(chat)
            .ok_or_else(|| format!("this machine is not in chat {chat}"))?;
        let mut sink = Sink {
            out: &mut out,
            runnable: &runnable,
        };
        j.dirty = true;
        let r = j.s.release(held, &mut sink);
        self.queue_runs(out);
        self.after_member_events(chat);
        r
    }

    /// A prompt for this machine's agent was held: the page hears why, and when it waits only because this machine has
    /// no project folder for the chat, that the chat needs one (the UI asks for it; picking it starts what waited).
    fn on_held(&mut self, chat: &str, held: u64, prompt: &PeerPrompt, why: HoldWhy) {
        let folder = why == HoldWhy::SinkUnavailable && self.needs_folder(chat);
        self.emit(
            "peer://held",
            json!({ "chat_id": chat, "held": held, "prompt": prompt, "why": why, "needs_folder": folder }),
        );
        if folder {
            let v = self.folder_view(chat);
            self.emit("peer://needs_folder", v);
        }
    }

    /// This machine runs an agent of the chat (one billed to this person) and has no project folder for it here, or
    /// the folder is gone: prompts for that agent wait (fail closed) until the person picks one.
    pub fn needs_folder(&self, chat: &str) -> bool {
        let has = self
            .chat_meta(chat)
            .and_then(|m| m.project.as_ref())
            .is_some_and(|p| p.is_dir());
        if has {
            return false;
        }
        if let Some(h) = self.hosted.get(chat) {
            let r = h.s.roster();
            return r.agents.iter().any(|a| r.may_run_here(&a.id, h.s.person()));
        }
        if let Some(j) = self.joined.get(chat) {
            return j.s.ended().is_none()
                && j.s
                    .roster()
                    .is_some_and(|r| r.agents.iter().any(|a| r.may_run_here(&a.id, j.s.person())));
        }
        false
    }

    /// Held prompts for this machine's agents that wait only because this machine could not take them (no folder
    /// here); prompts this person's policy holds are not among them.
    pub fn waiting_for_folder(&self, chat: &str) -> Vec<u64> {
        if let Some(h) = self.hosted.get(chat) {
            return h
                .s
                .held()
                .iter()
                .filter(|p| p.why == HoldWhy::SinkUnavailable)
                .map(|p| p.id)
                .collect();
        }
        if let Some(j) = self.joined.get(chat) {
            return j
                .s
                .held()
                .iter()
                .map(|(id, _)| *id)
                .filter(|id| j.s.held_why(*id) == HoldWhy::SinkUnavailable)
                .collect();
        }
        vec![]
    }

    pub(crate) fn folder_view(&self, chat: &str) -> Value {
        json!({ "chat_id": chat, "title": self.chat_meta_title(chat),
            "waiting": self.waiting_for_folder(chat).len() })
    }

    /// Chats that need a project folder on this machine before prompts for its agents can run here.
    pub fn chats_needing_folder(&self) -> Vec<Value> {
        self.hosted
            .keys()
            .chain(self.joined.keys())
            .filter(|c| self.needs_folder(c))
            .map(|c| self.folder_view(c))
            .collect()
    }

    /// Start the prompts that waited only for this machine (its folder was just picked). Each still goes through the
    /// sink, so without a runner, or with its queue full, it stays held; prompts the policy holds are not touched.
    pub(crate) fn release_waiting(&mut self, chat: &str, now: i64) -> usize {
        let ids = self.waiting_for_folder(chat);
        if ids.is_empty() {
            return 0;
        }
        if self.hosted.contains_key(chat) {
            return self
                .with_host(chat, |s, sink| {
                    ids.iter()
                        .filter(|id| s.release(**id, sink, now).is_ok())
                        .count()
                })
                .unwrap_or(0);
        }
        ids.into_iter()
            .filter(|id| self.release_member(chat, *id).is_ok())
            .count()
    }

    fn runnable(&self) -> HashSet<String> {
        if !self.runner {
            return HashSet::new();
        }
        self.hosted
            .iter()
            .map(|(c, h)| (c, &h.meta))
            .chain(self.joined.iter().map(|(c, j)| (c, &j.meta)))
            .filter(|(c, m)| {
                // Either end of a device link can receive a signed checkout. queue_runs validates
                // that placement or refuses a missing folder before starting anything.
                m.project.as_ref().is_some_and(|p| p.is_dir()) || self.device_of_chat(c).is_some()
            })
            .map(|(c, _)| c.clone())
            .collect()
    }

    /// A running agent asks agent `to` of its chat to do `body`: a chat message that mentions it, with the hops and
    /// the people of the prompt the run answers, so the loop guard and every mode cap hold as they do for its reply.
    /// The frame's number on a member's machine; on the host it is ordered at once.
    pub(crate) fn agent_handoff(
        &mut self,
        chat: &str,
        agent: &str,
        to: &str,
        body: &str,
        now: i64,
    ) -> R<Option<u64>> {
        let mine = |((c, _), a): &(&(String, String), &Active)| c == chat && a.agent == agent;
        let Some((_, a)) = self.active.iter().find(mine) else {
            return Err("a handoff needs your turn to be running".into());
        };
        let (hops, chain, root, hosted) = (a.hops, a.chain.clone(), a.root_run.clone(), a.hosted);
        let text = a.stream.hide().scrub(&format!("@{to} {body}"));
        let to = [to.to_string()];
        let gone = || format!("chat {chat} is not on this machine");
        if !hosted {
            let j = self.joined.get_mut(chat).ok_or_else(gone)?;
            j.dirty = true;
            let sent =
                j.s.send_agent_text(agent, &text, &to, hops, &chain, &root, now);
            return sent.map(Some).map_err(super::ops::member_refusal_text);
        }
        let (runnable, mut out) = (self.runnable(), vec![]);
        let h = self.hosted.get_mut(chat).ok_or_else(gone)?;
        h.dirty = true;
        let mut sink = Sink {
            out: &mut out,
            runnable: &runnable,
        };
        h.s.agent_text(agent, &text, &to, hops, &chain, &root, &mut sink, now)
            .map_err(super::ops::member_refusal_text)?;
        self.queue_runs(out);
        Ok(None)
    }

    /// Queue the runs a pump's prompts asked of this machine. One path for the host and a member: the session that
    /// holds the prompt's chat now gives the roster and the card, never the caller (a run saved before the chat moved
    /// host still runs, on the side that holds it).
    pub(crate) fn queue_runs(&mut self, prompts: Vec<PeerPrompt>) {
        for mut p in prompts {
            let hosted = self.hosted.contains_key(&p.chat_id);
            // Host and member alike: a linked computer's prompt runs only with its verified `PilotEnvelope`
            // (mode, model, folder), and a bad or stripped one never runs.
            let (mut place, envelope): (_, Option<seq_peer::PilotEnvelope>) =
                match self.device_place(&mut p) {
                    Some(placed) => placed,
                    None => continue,
                };
            let run = run_id(&p.message_id, &p.agent);
            let key = format!("{}/{run}", p.chat_id);
            // A signed continuation only names a thread. The runner resolves it in the owner's store.
            let continuation = envelope
                .as_ref()
                .is_some_and(|e| e.route == seq_peer::PilotRoute::Continue);
            // Started again at launch: where its ask placed it, kept with the run (a verified envelope already fills
            // `folder`, so merge any missing fields from the saved placement without overriding the envelope's folder).
            if let Some(saved) = self.placed.get(&key).filter(|_| !continuation) {
                if place.thread.is_none() {
                    place.thread.clone_from(&saved.thread);
                }
                if place.title.is_none() {
                    place.title.clone_from(&saved.title);
                }
                if place.folder.is_none() {
                    place.folder.clone_from(&saved.folder);
                }
                if place.repo.is_none() {
                    place.repo.clone_from(&saved.repo);
                }
            }
            let asked = place.clone();
            let mut project = self.chat_meta(&p.chat_id).and_then(|m| m.project.clone());
            // Started on this computer from another of the person's (New on another computer): in the folder picked here.
            let placed = self.placed_folder(place.folder.as_deref(), project.as_deref());
            if placed.is_none() {
                place.folder = None;
            }
            let fetch = self
                .chat_meta(&p.chat_id)
                .map(|m| m.fetch)
                .unwrap_or_default();
            let roster = self.chat_roster(&p.chat_id);
            let member = roster.and_then(|r| r.agent(&p.agent));
            let Some(provider) = member.and_then(|a| a.agent.clone()) else {
                continue;
            };
            let pilot = member.and_then(|a| a.pilot.as_ref()).map(|c| c.id.clone());
            if let Some(Ok(folder)) = &placed {
                project = Some(folder.clone());
            }
            // The run works in the folder it starts with, so that is the folder its stream hides.
            let hide = match (self.chat_meta(&p.chat_id), &placed) {
                (Some(m), Some(Ok(f))) => Hide::new(Some(f), &m.display(), self.home.as_deref()),
                (Some(m), _) => self.hide_for(m),
                (None, _) => Hide::new(None, "", self.home.as_deref()),
            };
            let presence_pilot = envelope
                .as_ref()
                .and_then(|e| e.pilot_id.clone())
                .or(pilot.clone());
            self.active.insert(
                (p.chat_id.clone(), run.clone()),
                Active {
                    stop: DeviceStop::default(),
                    agent: p.agent.clone(),
                    hops: p.hops,
                    chain: p.chain.clone(),
                    root_run: p.root_run.clone(),
                    text: String::new(),
                    hosted,
                    stream: Stream::new(hide),
                    stream_refused: false,
                    from_key: p.from_key,
                    approvals: HashSet::new(),
                    presence: presence_pilot.clone(),
                    failed: false,
                },
            );
            // The run is live on this machine before its first event: open its stream so remote cards show it
            // working, and open this machine's own card the same way. A refusal is named on the card like a
            // refused event is.
            let refused = self.chat_agent_started(&p.chat_id, &run, &p.agent);
            self.emit(
                "peer://stream",
                json!({ "chat_id": &p.chat_id, "run": &run, "agent": &p.agent, "events": [], "local": true }),
            );
            if let Some(why) = refused {
                self.stream_refused(&p.chat_id, &run, &p.agent, &why);
            }
            if !continuation && self.device_of_chat(&p.chat_id).is_some() {
                let why = match placed {
                    Some(Err(why)) => Some(why),
                    _ => self.work_folder_refusal(project.as_deref()),
                }
                .or_else(|| not_the_repository(place.repo.as_deref(), project.as_deref()));
                if let Some(why) = why {
                    self.dev.no_folder.push((p.chat_id.clone(), run, why));
                    continue;
                }
            }
            self.queued.insert(key.clone(), (p.clone(), hosted));
            if !asked.is_none() {
                self.placed.insert(key, asked);
            }
            self.queued_dirty = true;
            let room = p.chat_id.clone();
            self.runs.push(RunRequest {
                chat_id: p.chat_id.clone(),
                run,
                provider,
                pilot,
                envelope,
                prompt: p,
                project,
                place,
                fetch,
                hosted,
            });
            if let Some(id) = presence_pilot {
                self.note_live_pilot(&id, &room, None);
            }
        }
    }

    /// Remember one Pilot run and send it to linked computers on the next pump.
    /// A field that would not survive [`seq_peer::PresenceEvent::validate`] is dropped.
    pub(crate) fn note_live_pilot(&mut self, pilot_id: &str, room_id: &str, step: Option<&str>) {
        let run = seq_peer::LiveRunPresence {
            pilot_id: pilot_id.to_string(),
            room_id: room_id.to_string(),
            status: seq_peer::RunPresenceStatus::Working,
            step: step.map(str::to_string),
        };
        let probe = seq_peer::PresenceEvent {
            device_id: self.presence_device_id(),
            capabilities: Vec::new(),
            active_runs: vec![run.clone()],
        };
        if probe.validate().is_err() {
            return;
        }
        if let Some(slot) = self
            .local_runs
            .iter_mut()
            .find(|r| r.pilot_id == run.pilot_id && r.room_id == run.room_id)
        {
            *slot = run;
        } else {
            self.local_runs.push(run);
        }
        self.presence_dirty = true;
    }

    /// A Pilot run's status changed: its heartbeat entry says so on the next pump (an entry this machine never
    /// noted stays unnoted).
    fn set_live_status(
        &mut self,
        pilot_id: &str,
        room_id: &str,
        status: seq_peer::RunPresenceStatus,
    ) {
        let entry = (self.local_runs.iter_mut())
            .find(|r| r.pilot_id == pilot_id && r.room_id == room_id && r.status != status);
        if let Some(r) = entry {
            r.status = status;
            self.presence_dirty = true;
        }
    }

    /// A Pilot run ended here: idle, or failed, told once on the next heartbeat and then dropped from it.
    fn end_live_run(&mut self, pilot_id: Option<&str>, room_id: &str, failed: bool) {
        use seq_peer::RunPresenceStatus as S;
        if let Some(pilot) = pilot_id {
            self.set_live_status(pilot, room_id, if failed { S::Failed } else { S::Idle });
        }
    }

    /// Tests: put raw bytes on the presence channel to `to`, as a computer that does not follow the rules would.
    #[cfg(test)]
    pub(crate) fn send_presence_raw(&mut self, to: KeyId, bytes: Vec<u8>) -> bool {
        (self.presence_t)
            .send(&seq_peer::transport::Route::Peer(to), bytes)
            .is_ok()
    }

    /// This machine's id on presence heartbeats (its peer key, stable and one line).
    pub fn presence_device_id(&self) -> String {
        self.key().to_hex()
    }

    /// What goes on the heartbeat changed: send it on the next pump.
    pub(crate) fn presence_changed(&mut self) {
        self.presence_dirty = true;
    }

    /// Forget what `key` said of its live runs (its link ended).
    pub(crate) fn forget_presence_of(&mut self, key: &KeyId) {
        self.remote_runs.remove(&key.to_hex());
    }

    /// Where Pilot `pilot_id` is live now, by computer (`presence_device_id`): this one's own runs, then what linked
    /// computers last said, for a Pilot's details on any of the person's computers.
    pub fn live_runs_of_pilot(&self, pilot_id: &str) -> Vec<(String, seq_peer::LiveRunPresence)> {
        let me = self.presence_device_id();
        let mine = self.local_runs.iter().map(|r| (&me, r));
        let theirs =
            (self.remote_runs.iter()).flat_map(|(d, runs)| runs.iter().map(move |r| (d, r)));
        mine.chain(theirs)
            .filter(|(_, r)| r.pilot_id == pilot_id)
            .map(|(d, r)| (d.clone(), r.clone()))
            .collect()
    }

    /// Auto-route ([`super::devices::select_target_machine`]): this computer and every linked computer that said what
    /// it runs, each with its load (runs here; working or waiting Pilot runs a linked computer told). One that never
    /// told is not a candidate, so nothing is sent to a computer on a guess.
    pub fn auto_route(
        &self,
        req: &super::devices::AutoRouteRequest,
    ) -> Result<super::devices::AutoRouteChoice, super::devices::AutoRouteError> {
        self.auto_route_with(req, self.local_capabilities())
    }

    /// [`auto_route`](Self::auto_route) with this computer's own snapshot `local`: a Pilot turn here asks what its
    /// CLIs are (`Live::detected`), not only what it offered its linked computers.
    pub fn auto_route_with(
        &self,
        req: &super::devices::AutoRouteRequest,
        local: seq_clis::MachineCapabilities,
    ) -> Result<super::devices::AutoRouteChoice, super::devices::AutoRouteError> {
        use super::devices::MachineCandidate;
        use seq_peer::RunPresenceStatus as S;
        let online: Vec<KeyId> = self.net.peers().into_iter().map(|p| p.key).collect();
        let mut all = vec![MachineCandidate {
            key: "local".into(),
            name: self.device_name(),
            is_local: true,
            online: true,
            capabilities: local,
            active_slots: self.active.len() as u32,
        }];
        for (key, caps) in self.peer_capabilities() {
            let busy = (self.remote_runs.get(&key.to_hex()).into_iter().flatten())
                .filter(|r| matches!(r.status, S::Working | S::NeedsYou))
                .count();
            all.push(MachineCandidate {
                key: key.to_hex(),
                name: self.device_shown_name(&key).unwrap_or_else(|| key.short()),
                is_local: false,
                online: online.contains(&key),
                capabilities: caps,
                active_slots: busy as u32,
            });
        }
        super::devices::select_target_machine(req, &all)
    }

    /// Live Pilot runs last heard from `device_id`.
    pub fn live_runs_of(&self, device_id: &str) -> Vec<seq_peer::LiveRunPresence> {
        self.remote_runs.get(device_id).cloned().unwrap_or_default()
    }

    fn recv_presence(&mut self) {
        for _ in 0..32 {
            match self.presence_t.try_recv() {
                Some(seq_peer::transport::Received::Frame { from, bytes }) => {
                    // Only a linked computer, about itself: the sealed sender's key is the heartbeat's device id.
                    if !self.social.device_keys().contains(&from) {
                        continue;
                    }
                    if let Ok(ev) = seq_peer::PresenceEvent::decode_wire(&bytes) {
                        if ev.device_id == from.to_hex() {
                            self.note_peer_capabilities(from, &ev.capabilities);
                            self.remote_runs.insert(ev.device_id, ev.active_runs);
                        }
                    }
                }
                Some(seq_peer::transport::Received::Link(_)) => {}
                None => break,
            }
        }
    }

    fn broadcast_presence(&mut self, now: i64) {
        self.recv_presence();
        // Sent when it changed, and again every `PRESENCE_EVERY_MS` to the linked computers online now, so one that
        // came online since hears it too; never to one that is not online.
        let due = now.saturating_sub(self.presence_sent_at) >= PRESENCE_EVERY_MS;
        if !self.presence_dirty && !(due && !self.local_capability_tokens().is_empty()) {
            return;
        }
        let online: Vec<KeyId> = self.net.peers().into_iter().map(|p| p.key).collect();
        let mut peers = self.social.device_keys();
        peers.retain(|k| online.contains(k));
        if peers.is_empty() {
            return;
        }
        use seq_peer::RunPresenceStatus as S;
        let ended = |r: &seq_peer::LiveRunPresence| matches!(r.status, S::Idle | S::Failed);
        // One heartbeat carries at most the cap: what ended first goes, then the oldest, so a long day of runs never
        // stops presence (a list over the cap does not validate and would never be sent again).
        while self.local_runs.len() > seq_peer::pilot::MAX_PRESENCE_ACTIVE_RUNS {
            let at = self.local_runs.iter().position(ended).unwrap_or(0);
            self.local_runs.remove(at);
        }
        let ev = seq_peer::PresenceEvent {
            device_id: self.presence_device_id(),
            capabilities: self.local_capability_tokens(),
            active_runs: self.local_runs.clone(),
        };
        let Ok(bytes) = ev.encode_wire() else {
            return;
        };
        let mut all = true;
        for k in &peers {
            if self
                .presence_t
                .send(&seq_peer::transport::Route::Peer(*k), bytes.clone())
                .is_err()
            {
                all = false;
            }
        }
        self.presence_sent_at = now;
        if all {
            // Told once: an ended run leaves the next heartbeat, which goes out because the list changed.
            let before = self.local_runs.len();
            self.local_runs.retain(|r| !ended(r));
            self.presence_dirty = self.local_runs.len() != before;
        }
    }

    /// The chat the owner's own turn in store thread `thread` streams to (`own_run_started`): the thread's own chat
    /// (`n<id>`) when this machine shares it, or the link's chat it hosts whose asks run in that thread (a line typed
    /// there reaches the computer that asked). None runs the turn as before.
    pub fn tap_chat(&self, thread: i64) -> Option<String> {
        let own = sequence_core::groupchat::chat_id_of(thread);
        if self.hosted.contains_key(&own) {
            return Some(own);
        }
        // A thread map that does not read taps nothing: the turn runs as before, and nothing is written.
        let (chat, _) = self.chat_agent_of(thread).ok().flatten()?;
        (self.hosted.contains_key(&chat) && self.device_of_chat(&chat).is_some()).then_some(chat)
    }

    /// The owner's own turn on a thread this machine hosts as a chat (share-thread plan 4.2): it streams to the
    /// chat's members like a peer-prompted run does, through the same batching, sealing and folder hiding. `provider`
    /// is the turn's agent (`claude`); the run belongs to the chat's agent member that runs it. None when the chat is
    /// not hosted here or no agent member runs `provider`, so a thread that is not shared streams nothing. `turn` is
    /// unique per turn on this machine (the turn's own run key). The owner's prompt goes into the chat first as
    /// their message, scrubbed like the run and with no mentions, so it starts no peer run of its own.
    pub fn own_run_started(
        &mut self,
        chat: &str,
        provider: &str,
        turn: &str,
        prompt: &str,
        now: i64,
    ) -> Option<String> {
        let h = self.hosted.get(chat)?;
        let agent =
            h.s.roster()
                .agents
                .iter()
                .find(|a| a.agent.as_deref() == Some(provider))
                .map(|a| a.id.clone());
        if agent.is_none() && !chat.starts_with("r:") {
            return None;
        }
        let hide = self
            .chat_meta(chat)
            .map(|m| self.hide_for(m))
            .unwrap_or_else(|| Hide::new(None, "", self.home.as_deref()));
        let asked = hide.scrub(prompt.trim());
        if !asked.is_empty() {
            let _ = self.send(chat, &asked, &[], None, now);
        }
        let agent = agent?;
        let run = run_id(&format!("own-{turn}"), &agent);
        let from_key = self.key();
        self.active.insert(
            (chat.to_string(), run.clone()),
            Active {
                stop: DeviceStop::default(),
                agent: agent.clone(),
                hops: 0,
                chain: vec![],
                root_run: run.clone(),
                text: String::new(),
                hosted: true,
                stream: Stream::new(hide),
                stream_refused: false,
                from_key,
                approvals: HashSet::new(),
                presence: None,
                failed: false,
            },
        );
        let refused = self
            .hosted
            .get_mut(chat)
            .and_then(|h| h.s.agent_started(&run, &agent).err());
        if let Some(h) = self.hosted.get_mut(chat) {
            h.dirty = true;
        }
        self.emit(
            "peer://stream",
            json!({ "chat_id": chat, "run": &run, "agent": &agent, "events": [], "local": true }),
        );
        if let Some(why) = refused {
            self.stream_refused(chat, &run, &agent, &why);
        }
        Some(run)
    }

    /// One event of a run this machine started for a peer prompt: streamed to the chat's other machines through
    /// the batching and sealing pipeline, with this machine's folders hidden.
    pub fn run_event(&mut self, chat: &str, run: &str, ev: AgentEvent, now: i64) {
        let key = (chat.to_string(), run.to_string());
        if self.chat_meta(chat).is_none() {
            return;
        }
        // Stored before the event is taken: whatever the run does from here, a restart will not do again.
        let id = format!("{chat}/{run}");
        if let Some(p) = self.queued.remove(&id) {
            self.placed.remove(&id);
            self.begun.insert(id, p);
            let (left, begun, placed) = (&self.queued, &self.begun, &self.placed);
            let stored = (self.db).write(|t| {
                t.put("runs", left)
                    .and(t.put("runs_begun", begun))
                    .and(t.put("runs_placed", placed))
            });
            self.queued_dirty = stored.is_err();
        }
        let Some(a) = self.active.get_mut(&key) else {
            return;
        };
        let (agent, hosted) = (a.agent.clone(), a.hosted);
        let waited = !a.approvals.is_empty();
        // Done can be followed by a failing process Exit; keep the active stream open until Live supplies its final
        // process outcome so peer askers cannot settle successfully too early.
        let done = matches!(ev, AgentEvent::Exit { .. });
        match &ev {
            AgentEvent::Approval { id, .. } => {
                a.approvals.insert(id.clone());
            }
            AgentEvent::ApprovalResolved { id, .. } => {
                a.approvals.remove(id);
            }
            _ => {}
        }
        // A Pilot run that waits on the person needs them on every linked computer; answered, it works again.
        let waits = !a.approvals.is_empty();
        if let (Some(pilot), true) = (a.presence.clone(), waits != waited) {
            let status = if !waits {
                seq_peer::RunPresenceStatus::Working
            } else {
                seq_peer::RunPresenceStatus::NeedsYou
            };
            self.set_live_status(&pilot, chat, status);
        }
        let Some(a) = self.active.get_mut(&key) else {
            return;
        };
        // A run's file goes out whole, so it is scrubbed whole (its text names the folders as any output does).
        let blob = match &ev {
            AgentEvent::Artifact {
                title,
                path,
                content,
                ..
            } => artifact_blob(title, path, &a.stream.hide().scrub(content)),
            _ => None,
        };
        let shown = a.stream.push(ev);
        add_text(&mut a.text, &shown);
        if let Some((name, mime, bytes)) = blob {
            let shared = if hosted {
                self.hosted.get_mut(chat).map(|h| {
                    h.dirty = true;
                    h.s.share(&name, mime, &bytes, None, now).is_ok()
                })
            } else {
                self.joined.get_mut(chat).map(|j| {
                    j.dirty = true;
                    j.s.share(&name, mime, &bytes, None, now).is_ok()
                })
            };
            if shared == Some(false) {
                self.emit(
                    "peer://notice",
                    json!({ "chat_id": chat, "notice": "a file of this run could not be shared" }),
                );
            }
        }
        self.send_shown(chat, run, &agent, hosted, shown, now);
        if done {
            self.run_done(chat, run, now);
        }
    }

    /// The original project is only known after the store lookup, before any agent event.
    pub(super) fn protect_reply_folder(&mut self, req: &RunRequest, folder: &Path) {
        let display = self
            .chat_meta(&req.chat_id)
            .map(|m| m.display())
            .unwrap_or_default();
        if let Some(a) = self.active.get_mut(&(req.chat_id.clone(), req.run.clone())) {
            a.stream = Stream::new(Hide::new(Some(folder), &display, self.home.as_deref()));
        }
    }

    /// Add this machine's account metadata to a run's scrubber before its first event can stream.
    pub fn protect_run_accounts(
        &mut self,
        chat: &str,
        run: &str,
        paths: &[PathBuf],
        ids: &[String],
    ) {
        if let Some(a) = self.active.get_mut(&(chat.to_string(), run.to_string())) {
            a.stream.protect_accounts(paths, ids);
        }
    }

    /// Attach the driver's typed result before forwarding the final Exit into this chat's stream.
    pub fn set_run_outcome(&mut self, chat: &str, run: &str, outcome: PeerOutcome) {
        let key = (chat.to_string(), run.to_string());
        let hide = self
            .active
            .get(&key)
            .map(|a| a.stream.hide().clone())
            .or_else(|| self.chat_meta(chat).map(|meta| self.hide_for(meta)))
            .unwrap_or_else(|| Hide::new(None, "", self.home.as_deref()));
        let outcome = hide.scrub_peer_outcome(outcome);
        if outcome.kind == seq_peer::stream::PeerOutcomeKind::Failed {
            if let Some(a) = self.active.get_mut(&key) {
                a.failed = true;
            }
        }
        if let Some(host) = self.hosted.get_mut(chat) {
            host.s.agent_outcome(run, outcome);
        } else if let Some(member) = self.joined.get_mut(chat) {
            member.s.agent_outcome(run, outcome);
        }
    }

    /// Events of a run as members may see them: to this machine's page and into the chat's stream.
    fn send_shown(
        &mut self,
        chat: &str,
        run: &str,
        agent: &str,
        hosted: bool,
        shown: Vec<AgentEvent>,
        now: i64,
    ) {
        if shown.is_empty() {
            return;
        }
        self.emit(
            "peer://stream",
            json!({ "chat_id": chat, "run": run, "agent": agent, "events": shown, "local": true }),
        );
        for ev in shown {
            let refused = if hosted {
                self.hosted
                    .get_mut(chat)
                    .and_then(|h| h.s.agent_event(run, agent, ev, now).err())
            } else {
                self.joined
                    .get_mut(chat)
                    .and_then(|j| j.s.agent_event(run, agent, ev, now).err())
            };
            if let Some(why) = refused {
                self.stream_refused(chat, run, agent, &why);
            }
        }
    }

    /// A run event the chat refused to stream (the roster turned on the run mid-flight, or the run cap): this
    /// machine's own card gets an error line for it like `run_failed`'s, and the status names it — once per run;
    /// the refused side cannot be told through the path that just refused.
    fn stream_refused(
        &mut self,
        chat: &str,
        run: &str,
        agent: &str,
        why: &seq_peer::wire::Refusal,
    ) {
        let key = (chat.to_string(), run.to_string());
        let Some(a) = self.active.get_mut(&key) else {
            return;
        };
        if a.stream_refused {
            return;
        }
        a.stream_refused = true;
        let detail = serde_json::to_value(why)
            .map(|v| v.to_string())
            .unwrap_or_else(|_| format!("{why:?}"));
        let message = format!("Some of this run's events could not reach the chat.\n{detail}");
        self.note_error(message.clone());
        self.emit(
            "peer://stream",
            json!({ "chat_id": chat, "run": run, "agent": agent, "local": true,
                "events": [AgentEvent::Error { message }] }),
        );
    }

    /// How many joins wait for a maker's yes (tests).
    #[cfg(test)]
    pub(crate) fn waits(&self) -> usize {
        self.waiting.len()
    }

    /// Whether the network lets `k` in now (tests).
    #[cfg(test)]
    pub(crate) fn allows(&self, k: &KeyId) -> bool {
        self.allowed.contains(k)
    }

    /// The root run a live run carries (tests).
    #[cfg(test)]
    pub(crate) fn active_root_run(&self, chat: &str, run: &str) -> Option<&str> {
        self.active
            .get(&(chat.to_string(), run.to_string()))
            .map(|a| a.root_run.as_str())
    }

    /// A turn runs here in `chat` (or waits to start), from a prompt in the chat or the owner's own turn.
    pub(crate) fn turn_runs(&self, chat: &str) -> bool {
        let stored = |key: &String| key.split_once('/').is_some_and(|(c, _)| c == chat);
        let held = self
            .hosted
            .get(chat)
            .is_some_and(|h| h.s.held().iter().any(|p| p.why == HoldWhy::SinkUnavailable))
            || self.joined.get(chat).is_some_and(|j| {
                j.s.held()
                    .iter()
                    .any(|(id, _)| j.s.held_why(*id) == HoldWhy::SinkUnavailable)
            });
        self.active.keys().any(|(c, _)| c == chat)
            || self.queued.keys().chain(self.begun.keys()).any(stored)
            || held
    }

    pub(crate) fn on_device_stop(&mut self, from: KeyId, chat: &str, run: &str, message: &str) {
        if self.device_of_chat(chat) != Some(from) {
            return;
        }
        let id = format!("{chat}/{run}");
        let Some((prompt, _)) = self.queued.get(&id).or_else(|| self.begun.get(&id)) else {
            return;
        };
        if prompt.from_key != from || prompt.message_id != message {
            return;
        }
        let Some(active) = self.active.get_mut(&(chat.to_owned(), run.to_owned())) else {
            return;
        };
        if active.from_key != from || run_id(message, &active.agent) != run {
            return;
        }
        active.stop.requested = true;
        if let Some((registry, local)) = active.stop.target.take() {
            registry.stop_run(&local);
        }
    }

    /// Bind this verified device prompt to its executor's own cancellation channel.
    pub(crate) fn bind_device_stop(
        &mut self,
        req: &RunRequest,
        registry: std::sync::Arc<sequence_core::runs::RunRegistry>,
        local: &str,
    ) {
        let Some(active) = self.active.get_mut(&(req.chat_id.clone(), req.run.clone())) else {
            return;
        };
        if active.from_key != req.prompt.from_key
            || req.envelope.is_none()
            || req.run != run_id(&req.prompt.message_id, &active.agent)
        {
            return;
        }
        if active.stop.requested {
            registry.stop_run(local);
        } else {
            active.stop.target = Some((registry, local.to_owned()));
        }
    }

    /// Approval `id` of run `run` in `chat` waits now, and the run started from `from`'s prompt.
    pub(crate) fn active_approval(&self, chat: &str, run: &str, from: &KeyId, id: &str) -> bool {
        self.active
            .get(&(chat.to_string(), run.to_string()))
            .is_some_and(|a| a.from_key == *from && a.approvals.contains(id))
    }

    /// The run ended: what its stream kept back goes out, the stream is closed and its answer posted in the chat
    /// (folders hidden).
    pub fn run_done(&mut self, chat: &str, run: &str, now: i64) {
        let Some(mut a) = self.active.remove(&(chat.to_string(), run.to_string())) else {
            return;
        };
        self.queued_dirty |= self.begun.remove(&format!("{chat}/{run}")).is_some();
        if self.chat_meta(chat).is_none() {
            self.end_live_run(a.presence.as_deref(), chat, a.failed);
            return;
        }
        let tail = a.stream.finish();
        add_text(&mut a.text, &tail);
        self.send_shown(chat, run, &a.agent, a.hosted, tail, now);
        // Scrubbed as it streamed; once more whole, for a path the pieces' replacements could have put together.
        let text = a.stream.hide().scrub(a.text.trim());
        let mut refused = None;
        if a.hosted {
            let runnable = self.runnable();
            let mut out = vec![];
            if let Some(h) = self.hosted.get_mut(chat) {
                h.dirty = true;
                if !text.is_empty() {
                    let mut sink = Sink {
                        out: &mut out,
                        runnable: &runnable,
                    };
                    if let Err(why) = h.s.agent_text(
                        &a.agent,
                        &text,
                        &[],
                        a.hops,
                        &a.chain,
                        &a.root_run,
                        &mut sink,
                        now,
                    ) {
                        let outcome = post_refused_outcome(&why);
                        h.s.agent_outcome(run, outcome.clone());
                        refused = Some(outcome);
                    }
                }
                h.s.agent_done(run);
            }
            self.queue_runs(out);
        } else if let Some(j) = self.joined.get_mut(chat) {
            j.dirty = true;
            if !text.is_empty() {
                if let Err(why) =
                    j.s.send_agent_text(&a.agent, &text, &[], a.hops, &a.chain, &a.root_run, now)
                {
                    let outcome = post_refused_outcome(&why);
                    j.s.agent_outcome(run, outcome.clone());
                    refused = Some(outcome);
                }
            }
            j.s.agent_done(run);
        }
        self.end_live_run(a.presence.as_deref(), chat, a.failed || refused.is_some());
        // A refused post must not look like a quiet finish: the run's card fails with the reason here (the
        // terminal batch carries it to the chat) and the machine's status names it.
        if let Some(outcome) = refused {
            self.note_error(outcome.reason.clone().unwrap_or_default());
            self.emit(
                "peer://stream",
                json!({ "chat_id": chat, "run": run, "agent": a.agent, "events": [],
                    "outcome": outcome, "terminal": true, "local": true }),
            );
        }
    }

    // ------------------------------------------------------------------------------------------------------------
    // The pump.

    /// Receive, act, store, send. Call every 20 ms or so.
    pub fn pump(&mut self, now: i64) -> R<()> {
        self.net.tick();
        self.recv_presence();
        if self.addr != self.net.addr() {
            self.addr = self.net.addr();
            self.book.set_addr(self.addr.clone());
            if let Some(a) = self.addr.clone() {
                self.social.set_addr(a);
            }
        }
        // Receive everything, sending nothing yet. A waiting join's maker connects on its yes, before this machine has
        // heard it, and a computer whose yes is held stays connected until this person's own: what either sends
        // meanwhile (its profile, an invitation made on its yes, its circle and folder) is kept until it counts here.
        let awaited: Vec<KeyId> = (self.waiting.iter().map(|w| w.maker))
            .chain(self.held_keys())
            .collect();
        self.social.set_awaited(awaited, now);
        self.social.pump(&mut *self.social_t, now);
        // Social events first: a linked computer's mode for a prompt is known before that prompt is taken (17d).
        self.after_social_events(now);
        self.retry_device_terminals();
        self.resend_lost_answers();
        self.mail_in(now);
        self.pump_jobs(now)?;
        let runnable = self.runnable();
        let trusted = self.trusted_keys();
        for h in self.hosted.values_mut() {
            h.s.set_trusted(trusted.clone());
        }
        for j in self.joined.values_mut() {
            j.s.set_trusted(trusted.clone());
        }
        self.apply_tiers(None);
        let mut host_prompts = vec![];
        let mut member_prompts = vec![];
        for (c, h) in self.hosted.iter_mut() {
            let mut sink = Sink {
                out: &mut host_prompts,
                runnable: &runnable,
            };
            let mut t = super::mailbox::WithMail {
                mail: self.mail.inbox.remove(c).unwrap_or_default(),
                t: &mut *h.t,
            };
            if h.s.receive(&mut t, &mut sink, now) > 0 {
                h.dirty = true;
            }
        }
        for (c, j) in self.joined.iter_mut() {
            let mut sink = Sink {
                out: &mut member_prompts,
                runnable: &runnable,
            };
            let mut t = super::mailbox::WithMail {
                mail: self.mail.inbox.remove(c).unwrap_or_default(),
                t: &mut *j.t,
            };
            if j.s.receive(&mut t, &mut sink, now) > 0 {
                j.dirty = true;
            }
        }
        // `mail_in` routed mail only to chats that are here, so nothing is left.
        self.mail.inbox.clear();
        self.queue_runs(host_prompts);
        self.queue_runs(member_prompts);
        self.fail_without_folder(now);
        self.answer_codes(now);
        self.sync_codes(now);
        self.ask_waiting(now);
        self.end_held(now);
        if let Err(e) = super::github_link::end_ask(self, |_, _| false, now) {
            self.note_error(e);
        }
        // Act on what happened.
        for c in self.hosted_ids() {
            self.after_host_events(&c);
        }
        for c in self.joined_ids() {
            self.after_member_events(&c);
        }
        self.offer_device_agents(now);
        self.sync_parting(now);
        self.sync_links();
        self.team_tick(now);
        self.ws_tick(now);
        self.note_presence(now);
        self.broadcast_presence(now);
        // Store, then send.
        match self.persist() {
            Ok(()) => {
                if self
                    .store_error
                    .as_deref()
                    .is_some_and(|e| e.starts_with("the peer store"))
                {
                    self.store_error = None;
                }
                for h in self.hosted.values_mut() {
                    h.s.flush(&mut *h.t, now);
                }
                for j in self.joined.values_mut() {
                    j.s.send(&mut *j.t, now);
                }
                self.mail_out(now);
            }
            Err(e) => self.note_error(e),
        }
        self.status_event();
        Ok(())
    }

    fn answer_codes(&mut self, now: i64) {
        self.book.tick(now);
        let mut n = 0;
        while let Some(call) = self.net.next_redeem() {
            n += 1;
            if n > 64 {
                break;
            }
            let id = self
                .book
                .code_at(&call.rendezvous)
                .map(|c| c.id.clone())
                .unwrap_or_default();
            let reply = self.book.redeem(&id, call.from, &call.step, now);
            (call.answer)(reply);
        }
        for ev in self.book.take_events() {
            match ev {
                CodeEvent::Requested { request } => {
                    let v = self.code_join_view(&request);
                    self.emit("peers://join_request", v);
                    self.emit("devices://changed", json!({}));
                }
                CodeEvent::Admitted { admission } => {
                    let id = admission.code.clone();
                    if let Err(e) = self.admit(admission, now) {
                        self.emit("peers://notice", json!({ "notice": e }));
                    }
                    self.emit("peers://invite", json!({ "id": id, "state": "used" }));
                }
                CodeEvent::Locked { code } => {
                    self.codes.remove(&code);
                    self.emit("peers://invite", json!({ "id": code, "state": "locked" }));
                }
                CodeEvent::Expired { code } => {
                    self.codes.remove(&code);
                    self.emit("peers://invite", json!({ "id": code, "state": "expired" }));
                    self.emit("devices://changed", json!({}));
                }
            }
        }
        // A code's rendezvous stays open while its code is in the book: a joiner may still ask, and a used or
        // declined code keeps giving the same key the same answer until the code itself is locked or expires.
        let book = &self.book;
        self.codes.retain(|id, _| book.code(id).is_some());
    }

    /// Keep the store's list of open codes equal to the codes open now and those the last restart closed (until they
    /// would have expired): written only when it changes, never with a code or a token.
    pub(crate) fn sync_codes(&mut self, now: i64) {
        self.restarted.retain(|c| c.expires_at > now);
        let mut list: Vec<CodeRecord> = self
            .book
            .codes()
            .iter()
            .filter(|c| {
                matches!(
                    c.state,
                    seq_peer::codes::CodeState::Open | seq_peer::codes::CodeState::Pending { .. }
                )
            })
            .map(CodeRecord::of)
            .collect();
        list.extend(self.restarted.iter().cloned());
        let ids: Vec<String> = list.iter().map(|c| c.id.clone()).collect();
        if ids != self.codes_written && self.save("codes", &list).is_ok() {
            self.codes_written = ids;
        }
    }

    /// Forget a code the last restart closed (the person dismissed it from the list).
    pub(crate) fn dismiss_restarted(&mut self, id: &str, now: i64) -> bool {
        let before = self.restarted.len();
        self.restarted.retain(|c| c.id != id);
        let gone = self.restarted.len() != before;
        if gone {
            self.sync_codes(now);
        }
        gone
    }

    /// Ask each waiting join's maker again: when its connection comes up (a maker dials the joiner right after its
    /// yes, the joiner being let in while it waits), and every [`REDEEM_RETRY_MS`] as the fallback.
    fn ask_waiting(&mut self, now: i64) {
        let mut done = vec![];
        let peers: HashSet<KeyId> = if self.waiting.is_empty() {
            HashSet::new()
        } else {
            self.net.peers().into_iter().map(|p| p.key).collect()
        };
        for (i, w) in self.waiting.iter_mut().enumerate() {
            if let Some(p) = w.poll.as_mut() {
                if let Some(r) = p.poll() {
                    w.poll = None;
                    w.next_at = if std::mem::take(&mut w.again) {
                        now
                    } else {
                        now + REDEEM_RETRY_MS
                    };
                    if let Ok(reply) = r {
                        if !matches!(reply, RedeemReply::Pending { .. }) {
                            done.push((i, reply));
                            continue;
                        }
                    }
                }
            }
            if w.room_deadline.is_some_and(|end| now >= end) {
                done.push((
                    i,
                    RedeemReply::Refused {
                        why: seq_peer::codes::RedeemRefusal::Expired,
                    },
                ));
                continue;
            }
            let up = peers.contains(&w.maker);
            if up && !w.up {
                w.next_at = now;
                w.again = w.poll.is_some();
            }
            w.up = up;
            if w.poll.is_none() && now >= w.next_at {
                w.poll = Some(self.net.redeem(&w.code, None, &w.step));
            }
        }
        for (i, reply) in done.into_iter().rev() {
            let w = self.waiting.remove(i);
            // Where the code leads rides with every answer, a refusal too, so a page tells its own code's (840).
            let target = self.offer_of(&w.code).map(views::target);
            let mut v = self.on_reply(&w.code, true, reply, now);
            if v["target"].is_null() {
                v["target"] = target.unwrap_or_default();
            }
            v["request"] = json!(w.request);
            self.emit("peers://redeemed", v);
        }
    }

    /// Hold a waiting slot for a join about to go out; `false` when the waiting joins and those on their way fill
    /// [`MAX_WAITING`]. A code that already waits or is on its way may go again.
    pub(crate) fn reserve_wait(&mut self, code: &Code, now: i64) -> bool {
        let id = code.display();
        self.joining.retain(|_, at| now - *at < JOIN_HOLD_MS);
        let waits = |c: &str| self.waiting.iter().any(|w| w.code.display() == c);
        let flying = self.joining.keys().filter(|c| !waits(c)).count();
        let ok = waits(&id)
            || self.joining.contains_key(&id)
            || self.waiting.len() + flying < MAX_WAITING;
        if ok {
            self.joining.insert(id, now);
        }
        ok
    }

    /// A join's answer came (or failed): its held slot goes back.
    pub(crate) fn unreserve_wait(&mut self, code: &Code) {
        self.joining.remove(&code.display());
    }

    /// Wait for the maker's yes; `false` when [`MAX_WAITING`] joins already wait and this one is not kept.
    pub(crate) fn wait_for_yes(
        &mut self,
        code: Code,
        request: String,
        step: RedeemStep,
        maker: KeyId,
        now: i64,
    ) -> bool {
        self.waiting.retain(|w| w.code != code);
        let joins = match self.offer_of(&code) {
            Some(Some(Target::Device {
                name,
                kind: DeviceKind::Computer,
            })) => Some(Joins {
                name: name.clone(),
                maker,
                until: now + DEVICE_TTL_MS,
            }),
            _ => None,
        };
        if self.waiting.len() < MAX_WAITING {
            self.waiting.push(Waiting {
                room_deadline: self.offer(&code).and_then(|o| o.room_deadline),
                code,
                request,
                step,
                poll: None,
                next_at: now + REDEEM_RETRY_MS,
                maker,
                up: false,
                again: false,
                joins,
            });
            // Let the maker in now, not at the next pump: its yes can come first, and its dial is the only one.
            self.sync_links();
            return true;
        }
        false
    }

    /// The computer whose device code this one used and still waits on (its yes, then the link), by name, while the
    /// hold lasts. A request from that computer itself (each used the other's code) is held only on the computer with
    /// the higher key: holding it on both would hold both forever, and two yeses at once could found two circles.
    pub(crate) fn joining_by_code(&self, from: &KeyId, now: i64) -> Option<&str> {
        let me = self.key();
        (self.waiting.iter().filter_map(|w| w.joins.as_ref()))
            .find(|j| now < j.until && (j.maker != *from || me > j.maker))
            .map(|j| j.name.as_str())
    }

    pub(crate) fn open_code(&mut self, id: String, code: Code) {
        let handle = self.net.open_code(&code);
        self.codes.insert(id, (code, handle));
    }

    pub(crate) fn open_code_of(&self, id: &str) -> Option<&Code> {
        self.codes.get(id).map(|(c, _)| c)
    }

    pub(crate) fn close_code(&mut self, id: &str) {
        self.codes.remove(id);
    }

    fn offer(&self, code: &Code) -> Option<&Offered> {
        let id = code.display();
        self.offers.iter().find(|(c, _)| *c == id).map(|(_, o)| o)
    }

    pub(crate) fn room_joining(&self, code: &Code) -> bool {
        self.joining.contains_key(&code.display())
            || self
                .waiting
                .iter()
                .any(|w| w.code.display() == code.display())
    }

    pub(crate) fn offer_of(&self, code: &Code) -> Option<&Option<Target>> {
        self.offer(code).map(|o| &o.target)
    }

    /// A join starts from this code's preview: it becomes the newest, so previews made while its answer travels do
    /// not push it out before it waits (837).
    pub(crate) fn join_offer(&mut self, code: &Code) -> Option<Option<Target>> {
        let id = code.display();
        let i = self.offers.iter().position(|(c, _)| *c == id)?;
        let o = self.offers.remove(i);
        let target = o.1.target.clone();
        self.offers.push(o);
        Some(target)
    }

    /// Keep a code's preview: a join acts only on it (805). The first preview stays: a later one that names another
    /// maker or target is refused (`false`), so what the person saw and what joins never differ. When full, the
    /// oldest preview no join waits on makes room: a waiting join's retry acts on its preview (837).
    pub(crate) fn remember_offer(
        &mut self,
        code: &Code,
        maker: KeyId,
        target: Option<Target>,
        expires_at: i64,
    ) -> bool {
        if let Some(o) = self.offer(code) {
            return o.maker == maker && o.target == target;
        }
        if self.offers.len() >= MAX_OFFERS {
            let waits = &self.waiting;
            let Some(i) = (self.offers.iter())
                .position(|(c, _)| !waits.iter().any(|w| w.code.display() == *c))
            else {
                return false;
            };
            self.offers.remove(i);
        }
        let room_deadline = target
            .as_ref()
            .is_some_and(Target::is_shared_room)
            .then_some(expires_at);
        self.offers.push((
            code.display(),
            Offered {
                maker,
                target,
                room_deadline,
            },
        ));
        true
    }

    /// Drop this code's preview, unless a join already waits on it: the next use of the code previews it again.
    pub(crate) fn forget_offer(&mut self, code: &Code) {
        if !self.room_joining(code) {
            let id = code.display();
            self.offers.retain(|(c, _)| *c != id);
        }
    }

    /// The maker whose preview of this code a join acts on.
    pub(crate) fn offered_by(&self, code: &Code) -> Option<KeyId> {
        self.offer(code).map(|o| o.maker)
    }

    fn after_host_events(&mut self, chat: &str) {
        let Some(h) = self.hosted.get_mut(chat) else {
            return;
        };
        let evs = h.s.take_events();
        let title = h.s.roster().title.clone();
        for ev in evs {
            match ev {
                HostEvent::SessionRequest{key,request}=>self.sessions.inbox.push((chat.into(),key,request,std::time::Instant::now())),
                HostEvent::JoinRequest {
                    key,
                    name,
                    id,
                    via_invite,
                } => {
                    let at = self.hosted(chat).and_then(|s| s.join_request_at(&key));
                    let v = join_request_event(chat, key, &name, &id, via_invite, at);
                    self.emit("peers://join_request", v);
                }
                HostEvent::AccessRequested {
                    request,
                    id,
                    name,
                    key,
                    team_role,
                } => {
                    let v = json!({ "chat_id": chat, "title": title, "request": request.to_string(), "id": id,
                        "name": name, "key": key, "team_role": team_role });
                    self.emit("peers://access_request", v);
                }
                HostEvent::AccessResolved {
                    request,
                    id,
                    accepted,
                } => self.emit(
                    "peers://access_resolved",
                    json!({ "chat_id": chat, "request": request.to_string(), "id": id, "accepted": accepted }),
                ),
                HostEvent::Held { held, prompt, why } => self.on_held(chat, held, &prompt, why),
                HostEvent::Roster { changes } => {
                    if let Some(host)=self.hosted(chat){
                        let people=host.roster().people.iter().map(|p|p.key).collect::<Vec<_>>();
                        self.sessions.roster_changed(chat,&people);
                    }
                    self.emit("peer://roster", json!({ "chat_id": chat, "changes": changes }))
                }
                HostEvent::Message {
                    host_seq,
                    from,
                    text,
                    mentions,
                    kind,
                } => {
                    if matches!(kind, MessageKind::Channel) {
                        self.note_peer_message(chat, host_seq, &from, &text);
                    }
                    self.emit(
                        "peer://message",
                        json!({ "chat_id": chat, "host_seq": host_seq, "from": from, "text": text,
                            "mentions": mentions, "kind": kind }),
                    )
                }
                HostEvent::Thread {
                    host_seq,
                    from,
                    with,
                    text,
                } => self.emit(
                    "peer://thread",
                    json!({ "chat_id": chat, "host_seq": host_seq, "from": from, "with": with, "text": text }),
                ),
                HostEvent::Stream { run, agent, events, outcome, terminal, stream_broke } => {
                    // A linked computer's run streams to the asker through the host's event set too — without this
                    // a host-side asker never sees the member's terminal receipt. The host namespaces member run
                    // ids `keyshort/run`; the asker's DeviceRun key is the bare run id.
                    let bare = run.split_once('/').map(|(_, r)| r).unwrap_or(&run);
                    self.on_device_stream_typed(
                        chat,
                        bare,
                        &events,
                        outcome.as_ref(),
                        terminal,
                        stream_broke,
                    );
                    self.emit(
                        "peer://stream",
                        json!({ "chat_id": chat, "run": run, "agent": agent, "events": events, "outcome": outcome, "terminal": terminal, "stream_broke": stream_broke }),
                    )
                }
                HostEvent::Artifact { meta } => {
                    self.emit("peer://artifact", json!({ "chat_id": chat, "meta": meta }))
                }
                HostEvent::TeamNote { note } => self.emit(
                    "peer://team_note",
                    json!({ "chat_id": chat, "uid": note.uid, "by": note.by, "topic": note.topic, "text": note.text }),
                ),
                HostEvent::DocUpdate { doc } => self.emit(
                    "peer://doc_update",
                    json!({ "chat_id": chat, "uid": doc.uid, "by": doc.by, "title": doc.title, "update": doc.update }),
                ),
                HostEvent::DocCursor { cursor } => self.emit(
                    "peer://doc_cursor",
                    json!({ "chat_id": chat, "cursor": cursor }),
                ),
                HostEvent::DocSync { by } => {
                    self.emit("peer://doc_sync", json!({ "chat_id": chat, "by": by }))
                }
                HostEvent::Board { host_seq, by, op } => self.emit(
                    "peer://board",
                    json!({ "chat_id": chat, "host_seq": host_seq, "by": by, "op": op }),
                ),
                HostEvent::RunReceipt { host_seq, receipt } => {
                    let mut item = receipt_item(host_seq, &receipt);
                    item["chat_id"] = json!(chat);
                    self.emit("peer://run_receipt", item)
                }
                HostEvent::BlobReady { hash, .. } => {
                    self.emit("peer://blob_ready", json!({ "chat_id": chat, "hash": hash }))
                }
                HostEvent::BlobFailed { hash, detail } => self.emit(
                    "peer://blob_failed",
                    json!({ "chat_id": chat, "hash": hash, "detail": peer_blob_failure_detail(&detail) }),
                ),
                HostEvent::Approval { notice } => {
                    self.emit("peer://approval", json!({ "chat_id": chat, "notice": notice }))
                }
                HostEvent::ApprovalNote {
                    host_seq,
                    run,
                    id,
                    from,
                    text,
                } => {
                    let from_name = self.person_name(chat, &from);
                    self.emit(
                        "peer://approval_note",
                        json!({ "chat_id": chat, "run": run, "id": id, "host_seq": host_seq, "from": from,
                            "from_name": from_name, "text": text }),
                    )
                }
                HostEvent::ReadWant { want, .. } => {
                    let now = now_ms();
                    self.device_read_want(chat, want, now);
                }
                HostEvent::ReadReply { reply, .. } => self.device_read_reply(chat, reply),
                HostEvent::PromptRefused { agent, from } | HostEvent::LoopStopped { agent, from } => {
                    self.emit(
                        "peer://prompt_refused",
                        json!({ "chat_id": chat, "agent": agent, "from": from }),
                    )
                }
                _ => {}
            }
        }
    }

    fn after_member_events(&mut self, chat: &str) {
        let Some(j) = self.joined.get_mut(chat) else {
            return;
        };
        let evs = j.s.take_events();
        let me = j.s.person().to_string();
        let mut history: Vec<(u64, String)> = vec![];
        let mut ended = None;
        let mut declined = false;
        let mut followed = false;
        for ev in evs {
            match ev {
                MemberEvent::SessionReply { reply } => self.sessions.reply(chat, &reply),
                MemberEvent::Welcome { epoch } => {
                    if self.access_asked.remove(chat).is_some() {
                        self.emit(
                            "peers://access_resolved",
                            json!({ "chat_id": chat, "accepted": true }),
                        );
                    }
                    self.emit(
                        "peer://status",
                        json!({ "chat_id": chat, "welcome": epoch }),
                    )
                }
                MemberEvent::Receipt { of, state } => {
                    if let Some(tx) = state
                        .is_final()
                        .then(|| self.waits.remove(&(chat.to_string(), of)))
                        .flatten()
                    {
                        let _ = tx.send(match state.clone() {
                            seq_peer::wire::ReceiptState::Refused { refusal } => {
                                Err(super::ops::member_refusal_text(refusal))
                            }
                            _ => Ok(()),
                        });
                    }
                    if self.access_asked.get(chat) == Some(&of)
                        && state == seq_peer::wire::ReceiptState::Declined
                    {
                        self.access_asked.remove(chat);
                        declined = true;
                        self.emit(
                            "peers://access_resolved",
                            json!({ "chat_id": chat, "accepted": false }),
                        );
                    }
                    self.emit(
                        "peer://receipt",
                        json!({ "chat_id": chat, "of": of, "state": state }),
                    )
                }
                MemberEvent::Message {
                    host_seq,
                    from,
                    text,
                    mentions,
                    kind,
                    at,
                } => {
                    // A reaction is its own history item (the shape `Past::Reaction` pages carry), never an
                    // empty message row: the chat folds it into its target's pills.
                    if let MessageKind::Reaction { target, emoji, on } = &kind {
                        history.push((host_seq, json!({ "kind": "reaction", "host_seq": host_seq, "from": from, "target": target, "emoji": emoji, "on": on }).to_string()));
                    } else {
                        history
                            .push((host_seq, hist(host_seq, "message", &from, &text, &kind, at)));
                    }
                    if matches!(kind, MessageKind::Channel) {
                        self.note_peer_message(chat, host_seq, &from, &text);
                        self.device_line(chat, host_seq, &from, &text);
                    }
                    self.emit(
                        "peer://message",
                        json!({ "chat_id": chat, "host_seq": host_seq, "from": from, "text": text,
                            "mentions": mentions, "kind": kind }),
                    );
                }
                MemberEvent::Thread {
                    host_seq,
                    from,
                    with,
                    text,
                } => {
                    let item = json!({ "kind": "thread", "host_seq": host_seq, "from": from, "with": with,
                        "text": text });
                    history.push((host_seq, item.to_string()));
                    self.emit(
                        "peer://thread",
                        json!({ "chat_id": chat, "host_seq": host_seq, "from": from, "with": with, "text": text }),
                    );
                }
                MemberEvent::Artifact { host_seq, meta } => {
                    let item = json!({ "kind": "artifact", "host_seq": host_seq, "hash": meta.hash,
                        "name": meta.name, "mime": meta.mime, "size": meta.size, "from": meta.from });
                    history.push((host_seq, item.to_string()));
                    self.emit(
                        "peer://artifact",
                        json!({ "chat_id": chat, "host_seq": host_seq, "meta": meta }),
                    );
                }
                MemberEvent::TeamNote { host_seq, note } => self.emit(
                    "peer://team_note",
                    json!({ "chat_id": chat, "host_seq": host_seq, "uid": note.uid,
                        "by": note.by, "topic": note.topic, "text": note.text }),
                ),
                MemberEvent::DocUpdate { host_seq, doc } => self.emit(
                    "peer://doc_update",
                    json!({ "chat_id": chat, "host_seq": host_seq, "uid": doc.uid, "by": doc.by,
                        "title": doc.title, "update": doc.update }),
                ),
                MemberEvent::DocCursor { cursor } => self.emit(
                    "peer://doc_cursor",
                    json!({ "chat_id": chat, "cursor": cursor }),
                ),
                MemberEvent::BoardReset => self.emit("peer://board", json!({ "chat_id": chat })),
                MemberEvent::Board { host_seq, by, op } => self.emit(
                    "peer://board",
                    json!({ "chat_id": chat, "host_seq": host_seq, "by": by, "op": op }),
                ),
                MemberEvent::RunReceipt { host_seq, receipt } => {
                    let mut item = receipt_item(host_seq, &receipt);
                    history.push((host_seq, item.to_string()));
                    item["chat_id"] = json!(chat);
                    self.emit("peer://run_receipt", item);
                }
                MemberEvent::History { items } => {
                    for p in &items {
                        if let Ok(v) = serde_json::to_value(p) {
                            if let Some(h) = v["host_seq"].as_u64() {
                                history.push((h, v.to_string()));
                            }
                        }
                    }
                    self.emit("peer://history", json!({ "chat_id": chat, "items": items }));
                }
                MemberEvent::HistoryDenied => {
                    self.emit("peer://history_denied", json!({ "chat_id": chat }))
                }
                MemberEvent::Roster { changes } => self.emit(
                    "peer://roster",
                    json!({ "chat_id": chat, "changes": changes }),
                ),
                MemberEvent::Held { held, prompt, why } => self.on_held(chat, held, &prompt, why),
                MemberEvent::Presence { presence } => self.emit(
                    "peer://presence",
                    json!({ "chat_id": chat, "presence": presence }),
                ),
                MemberEvent::Workspace { status } => self.emit(
                    "peer://workspace",
                    json!({ "chat_id": chat, "status": status }),
                ),
                MemberEvent::Approval { notice } => self.emit(
                    "peer://approval",
                    json!({ "chat_id": chat, "notice": notice }),
                ),
                // An approval's thread goes to its card, not to the chat's history.
                MemberEvent::ApprovalNote {
                    host_seq,
                    run,
                    id,
                    from,
                    text,
                } => {
                    let from_name = self.person_name(chat, &from);
                    self.emit(
                        "peer://approval_note",
                        json!({ "chat_id": chat, "run": run, "id": id, "host_seq": host_seq, "from": from,
                            "from_name": from_name, "text": text }),
                    )
                }
                MemberEvent::Stream {
                    run,
                    agent,
                    events,
                    outcome,
                    terminal,
                    stream_broke,
                } => {
                    self.on_device_stream_typed(
                        chat,
                        &run,
                        &events,
                        outcome.as_ref(),
                        terminal,
                        false,
                    );
                    self.device_reply(chat, &run, &events, terminal, false);
                    self.emit(
                        "peer://stream",
                        json!({ "chat_id": chat, "run": run, "agent": agent, "events": events, "outcome": outcome, "terminal": terminal, "stream_broke": stream_broke }),
                    )
                }
                MemberEvent::StreamReset {
                    run,
                    agent,
                    events,
                    outcome,
                    terminal,
                    stream_broke,
                } => {
                    self.on_device_stream_typed(
                        chat,
                        &run,
                        &events,
                        outcome.as_ref(),
                        terminal,
                        true,
                    );
                    self.device_reply(chat, &run, &events, terminal, true);
                    self.emit(
                        "peer://stream_reset",
                        json!({ "chat_id": chat, "run": run, "agent": agent, "events": events, "outcome": outcome, "terminal": terminal, "stream_broke": stream_broke }),
                    )
                }
                MemberEvent::BlobReady { hash } => {
                    let mut path = None;
                    if self.fetching.remove(&(chat.to_string(), hash.clone())) {
                        let file = self.joined.get(chat).and_then(|j| {
                            let name = j.s.saved().metas.into_iter().find(|m| m.hash == hash)?.name;
                            let bytes = j.s.file(&hash).map(<[u8]>::to_vec);
                            Some((name, bytes))
                        });
                        if let Some((name, bytes)) = file {
                            path = if self.disk_blob_meta(&hash).ok().flatten().is_some() {
                                self.save_disk_blob(&name, &hash).ok()
                            } else {
                                bytes.and_then(|bytes| self.save_file(&name, &bytes).ok())
                            };
                        }
                    }
                    self.emit(
                        "peer://blob_ready",
                        json!({ "chat_id": chat, "hash": hash, "path": path }),
                    )
                }
                MemberEvent::BlobFailed { hash, detail } => {
                    self.fetching.remove(&(chat.to_string(), hash.clone()));
                    self.emit(
                        "peer://blob_failed",
                        json!({ "chat_id": chat, "hash": hash, "detail": peer_blob_failure_detail(&detail) }),
                    );
                }
                MemberEvent::HostFollowed { host, addr } => {
                    // The new host may be a computer this one never met: the move says where it is.
                    if let Some(a) = addr.filter(PeerAddr::valid) {
                        self.net.add_addr(host, a);
                    }
                    followed = true;
                    self.emit(
                        "peer://host_moved",
                        json!({ "chat_id": chat, "host": host }),
                    )
                }
                MemberEvent::Ended { why } => {
                    ended = Some(why.clone());
                    self.device_chat_ended(chat);
                    self.emit("peer://ended", json!({ "chat_id": chat, "why": why }));
                }
                MemberEvent::Missed { from, to } => self.emit(
                    "peer://missed",
                    json!({ "chat_id": chat, "from": from, "to": to }),
                ),
                MemberEvent::ReadWant { want } => {
                    let now = now_ms();
                    self.device_read_want(chat, want, now);
                }
                MemberEvent::ReadReply { reply } => self.device_read_reply(chat, reply),
                MemberEvent::Agent { .. }
                | MemberEvent::Delivered { .. }
                | MemberEvent::PromptRefused { .. }
                | MemberEvent::LoopStopped { .. }
                | MemberEvent::ApprovalRecord { .. }
                | MemberEvent::Dropped { .. } => {}
            }
        }
        let _ = me;
        if let Some(j) = self.joined.get_mut(chat) {
            j.history.extend(history);
        }
        if declined {
            // The owner said no: this machine was never in the chat, so nothing of it stays.
            let _ = self.forget_chat(chat);
            return;
        }
        // A chat that ended lets its host go; one that followed its owner keeps the new host instead of the old.
        if followed || matches!(ended, Some(Ended::Removed | Ended::Deleted)) {
            self.sync_links();
        }
    }

    fn after_social_events(&mut self, now: i64) {
        for ev in self.social.take_events() {
            match ev {
                SocialEvent::Profile { key } => {
                    let p = self.social.profile_of(&key).cloned();
                    self.emit("peers://profile", json!({ "key": key, "profile": p }));
                    self.mail_note_profile(&key);
                }
                SocialEvent::Presence { key, update } => {
                    self.emit("peers://presence", json!({ "key": key, "update": update }))
                }
                SocialEvent::Picture { key } => self.emit("peers://picture", json!({ "key": key })),
                SocialEvent::Invitation { invitation } => {
                    let ok = views::plain_line(&invitation.title, 200)
                        && views::valid_id(&invitation.by)
                        && invitation.expires_at > now;
                    if !ok || self.hosted.contains_key(&invitation.chat_id) {
                        continue;
                    }
                    if let Some(a) = invitation.host_addr.clone() {
                        self.net.add_addr(invitation.host, a);
                    }
                    self.invitations.retain(|i| i.chat_id != invitation.chat_id);
                    if self.invitations.len() < seq_peer::social::MAX_INVITATIONS {
                        self.invitations.push(invitation.clone());
                        let _ = self.save("invitations", &self.invitations.clone());
                        self.emit("peers://invitation", json!(invitation));
                    }
                }
                SocialEvent::Address { key, addr } => {
                    self.learn_addr(key, addr);
                    let friends = self.social.friends().to_vec();
                    let _ = self.save("friends", &friends);
                }
                SocialEvent::Team { from, entries } => self.on_team_chain(from, entries, now),
                SocialEvent::TeamRequest { from, request } => {
                    self.on_team_request(from, request, now)
                }
                SocialEvent::PlaceMove { from, request } => {
                    #[cfg(test)]
                    if self.drops_place_moves {
                        continue;
                    }
                    self.on_place_move(from, request, now)
                }
                SocialEvent::TeamChats {
                    from,
                    team_id,
                    chats,
                } => self.on_team_chats(from, team_id, chats),
                SocialEvent::TeamHeld {
                    key, team_id, len, ..
                } => self.on_team_held(key, team_id, len),
                SocialEvent::Circle => {
                    if let Err(e) = self.save_devices() {
                        self.note_error(e);
                    }
                    self.emit("devices://changed", json!({}));
                }
                SocialEvent::Joined { key } => super::github_link::note_joined(self, key),
                SocialEvent::EndedThere { key, name, took } => {
                    super::github_link::note_heard(self, key, took);
                    if let Err(e) = self.on_ended_there(key, name) {
                        self.note_error(e);
                    }
                }
                SocialEvent::Unlinked { key } => {
                    if let Err(e) = self.on_unlinked(key, now) {
                        self.note_error(e);
                    }
                }
                // An older computer's side frame for a prompt: nothing in it is read. The mode, model and place ride
                // only in the prompt's signed envelope ([`Machine::device_place`]), so none can race it.
                SocialEvent::DeviceAsk { .. } => {}
                SocialEvent::DeviceStop {
                    key,
                    chat_id,
                    run,
                    message_id,
                } => {
                    self.on_device_stop(key, &chat_id, &run, &message_id);
                }
                SocialEvent::DeviceAnswer {
                    key,
                    chat_id,
                    run,
                    id,
                    allow,
                } => self.on_device_answer(key, &chat_id, &run, &id, allow),
                SocialEvent::DeviceBlobs { .. } => self.emit("blobs://changed", json!({})),
                SocialEvent::DeviceBlobReady { hash, .. } => {
                    self.social.announce_blobs();
                    self.emit("blobs://changed", json!({ "hash": hash }));
                }
                SocialEvent::DeviceBlobFailed { hash, why } => {
                    self.emit("blobs://failed", json!({ "hash": hash, "why": why }))
                }
                SocialEvent::DeviceFolder { .. } => {
                    if let Err(e) = self.save_devices() {
                        self.note_error(e);
                    }
                    self.emit("devices://changed", json!({}));
                }
                SocialEvent::WsInvite { from, invite } => self.on_ws_invite(from, invite, now),
                SocialEvent::WsAnswer { from, answer } => self.on_ws_answer(from, answer, now),
                SocialEvent::WsClosed { from, closed } => self.on_ws_closed(from, closed, now),
                SocialEvent::Dropped { .. } => {}
            }
        }
    }

    /// Keep the network's allow list and kept connections equal to who may reach this machine: friends,
    /// teammates, the people of chats hosted here and those invited to them, and the hosts of chats this machine
    /// is in. Anyone who leaves that set is forbidden at once (their connection closes).
    pub(crate) fn sync_links(&mut self) {
        let me = self.key();
        let mut allow: HashSet<KeyId> = HashSet::new();
        let mut keep: HashSet<KeyId> = HashSet::new();
        for f in self.social.friends() {
            allow.insert(f.key);
            keep.insert(f.key);
        }
        for t in self.social.teammates() {
            allow.insert(t.key);
        }
        for log in self.teams.values() {
            for p in &log.team().people {
                allow.insert(p.key);
            }
        }
        for h in self.hosted.values() {
            for p in &h.s.roster().people {
                allow.insert(p.key);
            }
            for i in h.s.invitations() {
                allow.insert(i.key);
            }
            for a in h.s.access_requests() {
                allow.insert(a.key);
            }
        }
        for j in self.joined.values() {
            if j.s.ended().is_none() {
                allow.insert(j.s.host());
                keep.insert(j.s.host());
            }
        }
        for i in &self.invitations {
            allow.insert(i.host);
        }
        for h in self.expected_teams.values() {
            allow.insert(*h);
            keep.insert(*h);
        }
        // Linked computers and the rest of the circle, and those an unlink still waits for: reachable until it has gone
        // (17d).
        for k in self
            .social
            .device_keys()
            .into_iter()
            .chain(self.social.parting_keys())
            .chain(self.parted_keys())
        {
            allow.insert(k);
            keep.insert(k);
        }
        // The team host sends the chain and its chat list: stay in touch with it.
        for log in self.teams.values() {
            if let Some(o) = log.team().owner() {
                keep.insert(o.key);
            }
        }
        // Computers this corpus's grants name may reach it over the corpus channel: letting one in means letting it
        // dial too (incoming links are refused at `allow`, before the channel's own gate reads the key).
        let cdb = sequence_core::corpus::db_path(&self.dir);
        if !self.dir.as_os_str().is_empty() && cdb.is_file() {
            if let Ok(s) = sequence_core::corpus::CorpusStore::open(&cdb) {
                for (k, _) in s.corpus_grants().unwrap_or_default() {
                    if let Some(key) = KeyId::from_hex(&k) {
                        allow.insert(key);
                    }
                }
            }
        }
        // The maker of a code a join here waits on, so its yes comes at once (it dials this machine after the yes), and
        // a computer whose yes is held for this person's own: cutting the connection its yes opened and dialling again
        // on the person's yes left the other end sending on the dead one (Mac-PC two-computers check).
        let for_wait: HashSet<KeyId> = (self.waiting.iter())
            .map(|w| w.maker)
            .chain(self.held_keys())
            .filter(|k| !allow.contains(k))
            .collect();
        allow.extend(for_wait.iter().copied());
        allow.remove(&me);
        keep.remove(&me);
        // The memory sync channel is the circle's alone (MEMORY-SYNC S7), whoever else is let in for chats.
        let circle: Vec<KeyId> = self
            .social
            .circle()
            .map(|c| c.members().map(|m| m.key).filter(|k| *k != me).collect())
            .unwrap_or_default();
        self.net.restrict(seq_sync::CHANNEL, circle.clone());
        // So is the channel the person's computers see each other's threads and folders on (peers/env.rs).
        self.net.restrict(seq_peer::env::CHANNEL, circle.clone());
        self.net.restrict(super::jobs::CHANNEL, circle.clone());
        // The company corpus's channel (peers/corpus.rs): the circle, every computer let in for chats, and every
        // computer this corpus's grants name — a grant decides the tags it may read, whoever else asks is refused.
        let mut corpus_keys = allow.clone();
        corpus_keys.extend(circle.iter().copied());
        self.net
            .restrict(seq_corpus_net::CHANNEL, corpus_keys.into_iter().collect());
        for k in allow.difference(&self.allowed) {
            self.net.allow(*k);
        }
        let gone: Vec<KeyId> = self.allowed.difference(&allow).copied().collect();
        for k in &gone {
            self.net.forbid(k);
            if !self.allowed_for_wait.contains(k) {
                self.book.note_removed(*k);
            }
        }
        for k in keep.difference(&self.kept) {
            self.net.keep(*k);
        }
        for k in self.kept.difference(&keep) {
            self.net.unkeep(k);
        }
        self.allowed = allow;
        self.allowed_for_wait = for_wait;
        self.kept = keep;
        self.sync_ws_relay();
    }

    /// The person set a `seq-relay` WebSocket for their computers (none: the account's, if any).
    pub fn set_ws_relay(&mut self, url: Option<String>) {
        self.ws_set = url.filter(|u| !u.is_empty());
        self.sync_ws_relay();
    }

    /// The account's word: its relay and the computers it holds active (none: signed out, unbound or another
    /// registry, and the account's relay closes).
    pub(crate) fn set_account_relay(&mut self, account: Option<(String, Vec<KeyId>)>) {
        self.ws_account = account;
        self.sync_ws_relay();
    }

    /// The circle's room on the relay in effect, with the members both the circle and (when signed in) the account
    /// hold: a computer revoked by either is heard no more. No circle, relays off or no relay: none.
    fn sync_ws_relay(&self) {
        let me = self.key();
        let url = self
            .ws_set
            .clone()
            .or_else(|| self.ws_account.as_ref().map(|(u, _)| u.clone()));
        let active = self.ws_account.as_ref().map(|(_, keys)| keys);
        let relay = match (url, self.social.circle()) {
            (Some(url), Some(c))
                if c.is_member(&me)
                    && self.settings.relays != RelaysSetting::Off
                    && active.is_none_or(|a| a.contains(&me)) =>
            {
                let members: Vec<KeyId> = (c.members().map(|m| m.key))
                    .filter(|k| *k != me && active.is_none_or(|a| a.contains(k)))
                    .collect();
                Some(super::net::WsRelay {
                    url,
                    room: super::ws_net::room_for(c.id()),
                    members,
                })
            }
            _ => None,
        };
        self.net.ws_relay(relay);
    }

    // ------------------------------------------------------------------------------------------------------------
    // The store.

    pub(crate) fn save<T: Serialize>(&mut self, key: &str, v: &T) -> R<()> {
        self.db.write(|t| t.put(key, v))
    }

    // ------------------------------------------------------------------------------------------------------------
    // The device sync's view (peers/sync.rs): its channel, the circle and what it keeps.

    /// Which opening of the channels this is: the sync opens its channel again when it changes.
    pub fn net_gen(&self) -> u64 {
        self.net_gen
    }

    /// Force fresh per-peer seals for sync and environment calls after account revocation.
    pub(crate) fn rotate_device_channels(&mut self) {
        self.net_gen += 1;
    }

    /// The memory sync channel on the network now, sealed (and its network's wake), with [`Machine::net_gen`].
    pub fn sync_channel(&self) -> R<(u64, Box<dyn Transport>, Option<Wake>)> {
        Ok((self.net_gen, self.chan(seq_sync::CHANNEL)?, self.net.wake()))
    }

    /// The channel the person's computers see each other on (peers/env.rs), sealed, with its network's wake and
    /// [`Machine::net_gen`].
    pub fn env_channel(&self) -> R<(u64, Box<dyn Transport>, Option<Wake>)> {
        Ok((
            self.net_gen,
            self.chan(seq_peer::env::CHANNEL)?,
            self.net.wake(),
        ))
    }

    /// The company corpus channel on the network now, sealed (and its network's wake), with [`Machine::net_gen`].
    pub fn corpus_channel(&self) -> R<(u64, Box<dyn Transport>, Option<Wake>)> {
        Ok((
            self.net_gen,
            self.chan(seq_corpus_net::CHANNEL)?,
            self.net.wake(),
        ))
    }

    /// Whom this person trusts (their own linked computers, friends and teammates): their prompts run at once, a link
    /// guest's waits (Nov 24).
    pub fn trusted_keys(&self) -> std::collections::BTreeSet<KeyId> {
        self.social
            .friends()
            .iter()
            .map(|f| f.key)
            .chain(self.social.teammates().iter().map(|t| t.key))
            .chain(self.social.devices().iter().map(|d| d.key))
            .chain(self.circle_keys())
            .collect()
    }

    /// Each person's tier override into every chat's policy here, by their member id in that chat (`Policy.per_member`);
    /// `cleared` is a person whose override was just taken off. A changed chat is stored on the next persist.
    pub(crate) fn apply_tiers(&mut self, cleared: Option<&KeyId>) {
        let tiers = &self.tiers;
        let merged = |policy: &seq_peer::Policy, roster: &seq_peer::roster::Roster| {
            let mut p = policy.clone();
            for person in &roster.people {
                match tiers.get(&person.key) {
                    Some(v) => {
                        p.per_member.insert(person.id.clone(), *v);
                    }
                    None if cleared == Some(&person.key) => {
                        p.per_member.remove(&person.id);
                    }
                    None => {}
                }
            }
            (p != *policy).then_some(p)
        };
        for h in self.hosted.values_mut() {
            if let Some(p) = merged(h.s.policy(), h.s.roster()) {
                h.s.set_policy(p);
                h.dirty = true;
            }
        }
        for j in self.joined.values_mut() {
            let Some(p) = j.s.roster().and_then(|r| merged(j.s.policy(), r)) else {
                continue;
            };
            j.s.set_policy(p);
            j.dirty = true;
        }
    }

    /// The computers this one answers as the person's own (their searches, environment questions and mailbox): the
    /// circle's other members, however each was added. The one gate those answers read.
    pub fn answering_keys(&self) -> Vec<KeyId> {
        self.circle_keys()
    }

    /// The other computers of the circle (not this one).
    pub fn circle_keys(&self) -> Vec<KeyId> {
        let me = self.key();
        self.social
            .circle()
            .map(|c| c.members().map(|m| m.key).filter(|k| *k != me).collect())
            .unwrap_or_default()
    }

    /// The device circle as it is now (no circle: nobody).
    pub fn sync_members(&self) -> Box<dyn seq_sync::Members + Send> {
        match self.social.circle() {
            Some(c) => Box::new(c.clone()),
            None => Box::new(seq_sync::Keys::default()),
        }
    }

    pub fn identity(&self) -> &Identity {
        &self.id
    }

    /// What the sync keeps between runs (heads to pass chains on with). One that does not read is set aside when the
    /// machine opens, and the sync starts over: the heads come again with the chains.
    pub fn sync_state(&self) -> R<seq_sync::SyncState> {
        Ok(self.db.get("sync")?.unwrap_or_default())
    }

    pub fn save_sync_state(&mut self, s: &seq_sync::SyncState) -> R<()> {
        self.save("sync", s)
    }

    /// Store every changed chat (its session, new log entries and history) in one transaction.
    pub(crate) fn persist(&mut self) -> R<()> {
        struct Change {
            chat: String,
            role: &'static str,
            saved: String,
            meta: String,
            log: Vec<(u64, String)>,
            history: Vec<(u64, String)>,
            head: u64,
        }
        let mut changes = vec![];
        for (chat, h) in &self.hosted {
            // A new log entry is always stored before it can be sent, whatever made it.
            if !h.dirty && h.s.head() == h.saved_head {
                continue;
            }
            let saved = crate::json_to_string(&h.s.saved()).map_err(|e| e.to_string())?;
            let meta = crate::json_to_string(&h.meta).map_err(|e| e.to_string())?;
            let new = h.s.log_after(h.saved_head);
            if saved == h.saved && meta == h.saved_meta && new.is_empty() {
                continue;
            }
            let me = h.s.person().to_string();
            let history = new
                .iter()
                .filter_map(|e| host_history(e, &me).map(|v| (e.seq, v)))
                .collect();
            let log = new
                .iter()
                .map(|e| (e.seq, crate::json_to_string(e).unwrap_or_default()))
                .collect();
            changes.push(Change {
                chat: chat.clone(),
                role: "host",
                saved,
                meta,
                log,
                history,
                head: h.s.head(),
            });
        }
        for (chat, j) in &self.joined {
            if !j.dirty && j.history.is_empty() {
                continue;
            }
            let saved = crate::json_to_string(&j.s.saved()).map_err(|e| e.to_string())?;
            let meta = crate::json_to_string(&j.meta).map_err(|e| e.to_string())?;
            if saved == j.saved && meta == j.saved_meta && j.history.is_empty() {
                continue;
            }
            changes.push(Change {
                chat: chat.clone(),
                role: "member",
                saved,
                meta,
                log: vec![],
                history: j.history.clone(),
                head: 0,
            });
        }
        let asks_dirty = self.device_asks_dirty();
        if changes.is_empty() && !asks_dirty && !self.queued_dirty && !self.teams_dirty {
            self.clean();
            return Ok(());
        }
        let teams: Option<BTreeMap<&String, &[seq_peer::team::Signed]>> = (self.teams_dirty)
            .then(|| (self.teams.iter()).map(|(k, l)| (k, l.entries())).collect());
        let asks = self.device_asks_snapshot();
        let (queued, begun, queued_dirty) = (&self.queued, &self.begun, self.queued_dirty);
        let placed = &self.placed;
        self.db.write(|t| {
            if queued_dirty {
                t.put("runs", queued)?;
                t.put("runs_begun", begun)?;
                t.put("runs_placed", placed)?;
            }
            for c in &changes {
                t.put_chat(&c.chat, c.role, &c.saved, &c.meta)?;
                t.append_log(&c.chat, &c.log)?;
                t.append_history(&c.chat, &c.history)?;
            }
            if asks_dirty {
                t.put("device_asks", &asks)?;
            }
            if let Some(teams) = &teams {
                t.put("teams", teams)?;
            }
            Ok(())
        })?;
        self.teams_dirty = false;
        for c in changes {
            if let Some(h) = self.hosted.get_mut(&c.chat) {
                h.saved = c.saved;
                h.saved_meta = c.meta;
                h.saved_head = c.head;
            } else if let Some(j) = self.joined.get_mut(&c.chat) {
                j.saved = c.saved;
                j.saved_meta = c.meta;
                j.history.clear();
            }
        }
        self.mark_device_asks_clean();
        self.queued_dirty = false;
        self.clean();
        Ok(())
    }

    /// Everything is stored: nothing to compare until the next frame or change.
    fn clean(&mut self) {
        for h in self.hosted.values_mut() {
            h.dirty = false;
        }
        for j in self.joined.values_mut() {
            j.dirty = false;
        }
    }

    /// Stop running a chat here and forget it (after it ended for this machine, or was deleted).
    pub(crate) fn forget_chat(&mut self, chat: &str) -> R<()> {
        self.hosted.remove(chat);
        self.joined.remove(chat);
        self.db.write(|t| t.drop_chat(chat))?;
        self.sync_links();
        Ok(())
    }

    pub(crate) fn history(&self, chat: &str, limit: i64) -> R<Vec<Value>> {
        Ok(self
            .db
            .history(chat, limit)?
            .iter()
            .filter_map(|s| crate::json_from_str(s).ok())
            .collect())
    }

    // ------------------------------------------------------------------------------------------------------------
    // Network status and settings.

    pub(crate) fn link_name(&self) -> &'static str {
        match self.net.status() {
            seq_peer::transport::LinkStatus::Online => "online",
            seq_peer::transport::LinkStatus::Connecting => "connecting",
            seq_peer::transport::LinkStatus::Offline => "offline",
        }
    }

    pub fn peers_status(&self) -> Value {
        let relays = match &self.settings.relays {
            RelaysSetting::Public => "public",
            RelaysSetting::Off => "off",
            RelaysSetting::Custom(_) => "custom",
        };
        json!({
            "link": self.link_name(),
            "key": self.key(),
            "fingerprint": self.key().fingerprint(),
            "relays": relays,
            "relay": self.net.relay(),
            "relay_list": self.net.relay_list(),
            "lan_discovery": self.settings.lan_discovery,
            "dns_discovery": self.settings.dns_discovery,
            "port_mapping": self.settings.port_mapping,
            "mapping": self.net.mapping(),
            "peers": self.net.peers(),
            "last_error": self.store_error.clone().or_else(|| self.net.last_error()),
            "needs_folder": self.chats_needing_folder(),
            "stats": self.net.stats(),
        })
    }

    fn status_event(&mut self) {
        let mut v = self.peers_status();
        // Counters change with every frame: the event says when the link or the peers change.
        if let Some(o) = v.as_object_mut() {
            o.remove("stats");
        }
        if self.status_sent.as_ref() != Some(&v) {
            self.status_sent = Some(v);
            let full = self.peers_status();
            self.emit("peers://status", full);
        }
    }

    /// New connection settings: stored, then the network restarts with them and every channel reopens.
    pub fn set_settings(&mut self, s: PeersSettings) -> R<Value> {
        s.check()?;
        if !self.online {
            self.save("settings", &s)?;
            self.settings = s;
            return Ok(self.peers_status());
        }
        let net = (self.start_net)(&self.id, &s)?;
        self.save("settings", &s)?;
        self.settings = s;
        self.net = net;
        self.allowed.clear();
        self.kept.clear();
        self.addr = None;
        let open: Vec<(String, Code)> = self
            .codes
            .drain()
            .map(|(id, (code, _))| (id, code))
            .collect();
        for (id, code) in open {
            self.open_code(id, code);
        }
        self.reopen_channels()?;
        self.sync_links();
        Ok(self.peers_status())
    }

    // ------------------------------------------------------------------------------------------------------------
    // The read-only fetch timer and the workspace status.

    /// Projects whose git work is due: `(chat, folder, fetch now)`. The app runs them off the pump thread through
    /// `peers::git` (read-only calls only) and reports back with [`Machine::git_done`].
    pub fn git_due(&mut self, now: i64) -> Vec<(String, PathBuf, bool)> {
        let mut out = vec![];
        for (c, h) in self.hosted.iter_mut() {
            if let Some(p) = h.meta.project.clone() {
                if h.timer.start(now).is_some() {
                    out.push((c.clone(), p, true));
                }
            }
        }
        for (c, j) in self.joined.iter_mut() {
            if let Some(p) = j.meta.project.clone() {
                if j.s.ended().is_none() && j.timer.start(now).is_some() {
                    out.push((c.clone(), p, true));
                }
            }
        }
        out
    }

    /// A fetch finished (`ok`) and the checkout was read: publish this machine's workspace status in the chat.
    pub fn git_done(
        &mut self,
        chat: &str,
        fetched: Option<bool>,
        state: Option<(seq_peer::workspace::GitState, String)>,
        now: i64,
    ) {
        let Some(meta) = self.chat_meta(chat).cloned() else {
            return;
        };
        let display = meta.display();
        if let Some(h) = self.hosted.get_mut(chat) {
            if let Some(ok) = fetched {
                h.timer.done(now, ok);
            }
            if let Some((g, remote)) = state {
                let st = seq_peer::workspace::status_frame(
                    h.s.person(),
                    &display,
                    &remote,
                    &g,
                    &h.timer,
                    now,
                );
                let _ = h.s.local_workspace(st, now);
            }
        } else if let Some(j) = self.joined.get_mut(chat) {
            if let Some(ok) = fetched {
                j.timer.done(now, ok);
            }
            if let Some((g, remote)) = state {
                let st = seq_peer::workspace::status_frame(
                    j.s.person(),
                    &display,
                    &remote,
                    &g,
                    &j.timer,
                    now,
                );
                if seq_peer::workspace::validate(&st).is_ok() {
                    j.s.send_workspace(st, now);
                }
            }
        }
    }
}

/// A refused answer post, worded as `turn::start_failure` words a start failure: the plain line the run's card
/// shows, the refusal's raw detail kept under it.
fn post_refused_outcome(why: &seq_peer::wire::Refusal) -> PeerOutcome {
    let detail = serde_json::to_value(why)
        .map(|v| v.to_string())
        .unwrap_or_else(|_| format!("{why:?}"));
    PeerOutcome {
        kind: seq_peer::stream::PeerOutcomeKind::Failed,
        reason: Some(format!(
            "The agent's answer could not be posted to the chat.\n{detail}"
        )),
    }
}

/// A run's answer so far: the text members were shown (already scrubbed), up to the size of one message.
pub(crate) fn add_text(text: &mut String, shown: &[AgentEvent]) {
    for e in shown {
        if let AgentEvent::Text { delta, .. } = e {
            if text.len() < seq_peer::wire::MAX_TEXT_BYTES {
                text.push_str(delta);
            }
        }
    }
}

/// A display history item.
/// Keep implementation errors local; the peer UI only needs a safe, actionable reason.
fn peer_blob_failure_detail(detail: &str) -> &'static str {
    if detail == "The incoming file transfer exceeded 30 minutes and expired. Ask the sender to try again."
        || detail
            == "The incoming file transfer exceeded 30 minutes and expired. Fetch it again to retry."
    {
        "The transfer expired. Ask the sender to retry."
    } else if detail
        == "The uploader did not return this file after five requests. Ask them to retry the transfer."
        || detail
            == "The host did not return this file after five requests. Try again when the host is online."
    {
        "The sender did not complete the transfer. Ask them to retry."
    } else if detail.starts_with("blob persistence failed:") {
        "The received file could not be saved. Try the transfer again."
    } else {
        "The file transfer could not be completed. Try again."
    }
}

/// A run's receipt as the chat's history and the page carry it: who ran it, how it ended, what it did, its fingerprint.
fn receipt_item(host_seq: u64, r: &RunReceipt) -> Value {
    json!({ "kind": "run_receipt", "host_seq": host_seq, "run": r.run, "agent": r.agent, "by": r.by,
        "outcome": r.outcome, "digest": r.digest(), "receipt": r.receipt })
}

fn hist(host_seq: u64, kind: &str, from: &str, text: &str, msg: &MessageKind, at: i64) -> String {
    json!({ "kind": kind, "host_seq": host_seq, "from": from, "text": text, "msg": msg, "at": at })
        .to_string()
}

/// The host's own history from its log: what people said and shared, side threads only when this person is in them.
fn host_history(e: &SavedEntry, me: &str) -> Option<String> {
    let outer = crate::json_from_str::<SignedEnvelope>(&e.entry).ok()?;
    let p: Payload = crate::json_from_str(&outer.body).ok()?;
    let Frame::Log { entry, .. } = p.frame else {
        return None;
    };
    let inner: Payload = crate::json_from_str(&entry.body).ok()?;
    match inner.frame {
        // An approval's thread belongs to its card (wave 18): not history.
        Frame::Chat {
            msg: MessageKind::Approval { .. },
            ..
        } => None,
        Frame::Chat { env, msg, .. } => {
            let EnvelopeBody::Text { text, .. } = env.body else {
                return None;
            };
            if let MessageKind::Thread { with } = &msg {
                if env.from != me && !with.contains(&me.to_string()) {
                    return None;
                }
                return Some(
                    json!({ "kind": "thread", "host_seq": e.seq, "from": env.from, "with": with, "text": text })
                        .to_string(),
                );
            }
            // A reaction is its own history item (the shape `Past::Reaction` pages carry), never an empty
            // message row: the chat folds it into its target's pills.
            if let MessageKind::Reaction { target, emoji, on } = &msg {
                return Some(
                    json!({ "kind": "reaction", "host_seq": e.seq, "from": env.from, "target": target, "emoji": emoji, "on": on })
                        .to_string(),
                );
            }
            Some(hist(
                e.seq,
                "message",
                &env.from,
                &text,
                &msg,
                inner.sent_at,
            ))
        }
        Frame::ArtifactMeta { meta } => Some(
            json!({ "kind": "artifact", "host_seq": e.seq, "hash": meta.hash, "name": meta.name,
                "mime": meta.mime, "size": meta.size, "from": meta.from })
            .to_string(),
        ),
        Frame::RunReceipt { receipt } => Some(receipt_item(e.seq, &receipt).to_string()),
        _ => None,
    }
}

/// A run's file as members get it: a type the chat allows, and anything active (a page, an image drawn with code,
/// a script) as plain text, so it is read, never run.
pub fn artifact_blob(
    title: &str,
    path: &str,
    content: &str,
) -> Option<(String, &'static str, Vec<u8>)> {
    if content.is_empty() || content.len() as u64 > seq_peer::blob::MAX_BLOB {
        return None;
    }
    let base = Path::new(path)
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .filter(|n| !n.is_empty())
        .unwrap_or_else(|| title.to_string());
    let ext = Path::new(&base)
        .extension()
        .map(|e| e.to_string_lossy().to_ascii_lowercase())
        .unwrap_or_default();
    let (mime, name) = match ext.as_str() {
        "md" | "markdown" => ("text/markdown", base),
        "csv" => ("text/csv", base),
        "json" => ("application/json", base),
        "txt" | "log" => ("text/plain", base),
        _ => ("text/plain", format!("{base}.txt")),
    };
    Some((
        seq_peer::blob::safe_name(&name),
        mime,
        content.as_bytes().to_vec(),
    ))
}

/// The event a hosted chat's join request raises: the row `pending_joins` lists, with the time it arrived when the
/// host recorded one (964).
fn join_request_event(
    chat: &str,
    key: KeyId,
    name: &str,
    id: &str,
    via_invite: bool,
    at: Option<i64>,
) -> Value {
    let mut v = json!({ "source": "chat", "chat_id": chat, "request": key.to_hex(), "key": key,
        "id": id, "name": name, "fingerprint": key.fingerprint(), "via_invite": via_invite });
    if let Some(at) = at {
        v["at"] = json!(at);
    }
    v
}

#[cfg(test)]
mod attachment_export_tests {
    use super::*;

    #[test]
    fn existing_part_and_destination_files_are_never_removed_or_overwritten() {
        let dir = std::env::temp_dir().join(format!("seq-peer-export-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let stamp = 42;
        let planted_part = dir.join(format!(".peer-export-{stamp}-0.part"));
        std::fs::write(&planted_part, b"other operation").unwrap();
        let (temp, mut file) = create_attachment_temp(&dir, stamp).unwrap();
        file.write_all(b"new file").unwrap();
        file.sync_all().unwrap();
        assert_ne!(temp, planted_part);
        assert_eq!(std::fs::read(&planted_part).unwrap(), b"other operation");

        let existing = dir.join(format!("{stamp}-notes.txt"));
        std::fs::write(&existing, b"keep this file").unwrap();
        let published = publish_attachment_noreplace(&temp, &dir, stamp, "notes.txt").unwrap();
        assert_ne!(published, existing);
        assert_eq!(std::fs::read(&existing).unwrap(), b"keep this file");
        assert_eq!(std::fs::read(&published).unwrap(), b"new file");
        assert!(!temp.exists());
        std::fs::remove_dir_all(dir).unwrap();
    }
}

#[cfg(test)]
mod in_flight_blob_budget_tests {
    use super::*;
    use crate::peers::net::{Net, OfflineNet};
    use crate::peers::store::PeerDb;
    use crate::peers::testing::MemVault;

    #[test]
    fn restored_joined_sessions_share_the_machine_budget() {
        let factory: NetFactory =
            Box::new(|id, _| Ok(Box::new(OfflineNet(id.key())) as Box<dyn Net>));
        let mut machine = Machine::with_db(
            PeerDb::memory().unwrap(),
            &MemVault::default(),
            "Ana",
            factory,
            1,
        )
        .unwrap();
        machine.in_flight_blob_budget = seq_peer::blob::InFlightBlobBudget::new(10);

        let first_meta =
            seq_peer::blob::metadata("first.txt", "text/plain", b"123456", "host", None).unwrap();
        let second_meta =
            seq_peer::blob::metadata("second.txt", "text/plain", b"abcde", "host", None).unwrap();
        let host = Identity::from_seed(&[91; 32]).key();
        machine
            .db
            .write(|tx| {
                for (chat, meta) in [("first", first_meta), ("second", second_meta)] {
                    let mut saved = MemberSession::new(
                        machine.id.clone(),
                        "ana",
                        "Ana",
                        chat,
                        host,
                        None,
                        seq_peer::Policy::default(),
                    )
                    .saved();
                    saved.metas.push(meta);
                    let chat_meta = ChatMeta {
                        title: chat.into(),
                        ..ChatMeta::default()
                    };
                    tx.put_chat(
                        chat,
                        "member",
                        &crate::json_to_string(&saved).unwrap(),
                        &crate::json_to_string(&chat_meta).unwrap(),
                    )?;
                }
                Ok(())
            })
            .unwrap();
        machine.load(2).unwrap();
        machine.restore_committed_member("first").unwrap();
        let first_hash = machine.joined["first"].s.saved().metas[0].hash.clone();
        let second_hash = machine.joined["second"].s.saved().metas[0].hash.clone();
        machine.fetch_file("first", &first_hash, 2).unwrap();
        assert_eq!(machine.in_flight_blob_budget.reserved(), 6);
        assert!(machine.fetch_file("first", &first_hash, 3).is_ok());
        assert_eq!(machine.in_flight_blob_budget.reserved(), 6);
        let error = machine.fetch_file("second", &second_hash, 4).unwrap_err();
        assert!(error.contains("in-flight peer file budget"), "{error}");
        assert_eq!(machine.in_flight_blob_budget.reserved(), 6);

        let mut fresh_saved = MemberSession::new(
            machine.id.clone(),
            "ana",
            "Ana",
            "fresh",
            host,
            None,
            seq_peer::Policy::default(),
        )
        .saved();
        let fresh_meta =
            seq_peer::blob::metadata("fresh.txt", "text/plain", b"12345", "host", None).unwrap();
        let fresh_hash = fresh_meta.hash.clone();
        fresh_saved.metas.push(fresh_meta);
        let fresh = MemberSession::restore(machine.id.clone(), fresh_saved).unwrap();
        machine
            .insert_joined(
                fresh,
                ChatMeta {
                    title: "fresh".into(),
                    ..ChatMeta::default()
                },
            )
            .unwrap();
        let error = machine.fetch_file("fresh", &fresh_hash, 5).unwrap_err();
        assert!(error.contains("in-flight peer file budget"), "{error}");
        assert_eq!(machine.in_flight_blob_budget.reserved(), 6);
    }

    #[test]
    fn failed_member_fetch_is_emitted_and_removed_from_pending_state() {
        let factory: NetFactory =
            Box::new(|id, _| Ok(Box::new(OfflineNet(id.key())) as Box<dyn Net>));
        let mut machine = Machine::with_db(
            PeerDb::memory().unwrap(),
            &MemVault::default(),
            "Ana",
            factory,
            1,
        )
        .unwrap();
        let host = Identity::from_seed(&[92; 32]).key();
        let mut saved = MemberSession::new(
            machine.id.clone(),
            "ana",
            "Ana",
            "failed-fetch",
            host,
            None,
            seq_peer::Policy::default(),
        )
        .saved();
        let meta =
            seq_peer::blob::metadata("report.txt", "text/plain", b"report", "host", None).unwrap();
        let hash = meta.hash.clone();
        saved.metas.push(meta);
        machine
            .db
            .write(|tx| {
                tx.put_chat(
                    "failed-fetch",
                    "member",
                    &crate::json_to_string(&saved).unwrap(),
                    &crate::json_to_string(&ChatMeta::default()).unwrap(),
                )?;
                Ok(())
            })
            .unwrap();
        machine.load(2).unwrap();
        machine.restore_committed_member("failed-fetch").unwrap();
        machine.fetch_file("failed-fetch", &hash, 2).unwrap();
        assert!(machine
            .fetching
            .contains(&("failed-fetch".into(), hash.clone())));

        for attempt in 1..=5 {
            machine
                .joined
                .get_mut("failed-fetch")
                .unwrap()
                .s
                .tick(2 + i64::from(attempt) * seq_peer::host::WANT_RETRY_MS);
        }
        machine.after_member_events("failed-fetch");

        assert!(!machine
            .fetching
            .contains(&("failed-fetch".into(), hash.clone())));
        let events = machine.take_events();
        let (_, payload) = events
            .iter()
            .find(|(name, payload)| name == "peer://blob_failed" && payload["hash"] == hash)
            .expect("failed fetch is surfaced to the UI");
        assert_eq!(payload["chat_id"], "failed-fetch");
        assert_eq!(
            payload["detail"],
            "The sender did not complete the transfer. Ask them to retry."
        );
        assert_eq!(
            peer_blob_failure_detail("type expired is not allowed"),
            "The file transfer could not be completed. Try again."
        );
        assert_eq!(
            peer_blob_failure_detail("type application/store is not allowed"),
            "The file transfer could not be completed. Try again."
        );
        assert_eq!(
            peer_blob_failure_detail("blob persistence failed: /private/location"),
            "The received file could not be saved. Try the transfer again."
        );
        machine.fetch_file("failed-fetch", &hash, 20_000).unwrap();
        assert!(machine
            .fetching
            .contains(&("failed-fetch".into(), hash.clone())));
    }
}

#[cfg(test)]
mod waiting_bound_tests {
    // R3/R4 from the PR 845 review, and the 17th join refused up front (843).
    use super::*;
    use crate::peers::net::MemNetwork;
    use crate::peers::testing::MemVault;
    use seq_peer::code::CodeKind;

    const T0: i64 = 1_792_600_000_000;
    const FULL: &str = "waiting_full";

    fn m() -> Machine {
        let net = MemNetwork::new();
        let f: NetFactory = Box::new(move |id, _| Ok(Box::new(net.join(id.key())) as Box<dyn Net>));
        Machine::with_db(PeerDb::memory().unwrap(), &MemVault::default(), "R", f, T0).unwrap()
    }
    fn code(n: u128) -> Code {
        Code::from_parts(CodeKind::Friend, 0, n + 1000)
    }
    fn key(n: u8) -> KeyId {
        Identity::from_seed(&[n; 32]).key()
    }
    fn held(m: &Machine) -> Vec<String> {
        m.offers.iter().map(|(c, _)| c.clone()).collect()
    }

    /// R3: sixteen waiting codes all stay; the 17th wait is not kept and says so; 17 room for others.
    #[test]
    fn r3_sixteen_waiting_all_pinned() {
        let mut m = m();
        for n in 0..17 {
            assert!(m.remember_offer(&code(n), key(2), None, T0 + 600_000));
            let kept = m.wait_for_yes(
                code(n),
                format!("r{n}"),
                RedeemStep::peek(&code(n)),
                key(1),
                T0,
            );
            assert_eq!(kept, n < 16, "wait {n}");
        }
        assert_eq!(m.waiting.len(), 16);
        for n in 17..200 {
            assert!(
                m.remember_offer(&code(n), key(2), None, T0 + 600_000),
                "preview {n} refused"
            );
            assert!(m.offers.len() <= MAX_OFFERS);
        }
        let h = held(&m);
        let want: Vec<String> = (0..16).chain(183..200).map(|n| code(n).display()).collect();
        assert_eq!(h, want);
    }

    /// R4: fail closed when every entry is waited on (forced past the bound): the new preview is refused, nothing goes.
    #[test]
    fn r4_all_waiting_fails_closed() {
        let mut m = m();
        for n in 0..33 {
            assert!(m.remember_offer(&code(n), key(2), None, T0 + 600_000));
            let c = code(n);
            m.waiting.push(Waiting {
                room_deadline: None,
                step: RedeemStep::peek(&c),
                code: c,
                request: format!("r{n}"),
                poll: None,
                next_at: T0,
                maker: key(2),
                up: false,
                again: false,
                joins: None,
            });
        }
        let before = held(&m);
        assert!(!m.remember_offer(&code(99), key(2), None, T0 + 600_000));
        assert_eq!(held(&m), before);
    }

    /// With sixteen joins waiting, a 17th join is refused before it goes out, in plain words; a waiting one may retry.
    #[test]
    fn seventeenth_join_is_refused_up_front() {
        let mut m = m();
        for n in 0..17 {
            assert!(m.remember_offer(&code(n), key(2), None, T0 + 600_000));
        }
        for n in 0..16 {
            assert!(m.wait_for_yes(
                code(n),
                format!("r{n}"),
                RedeemStep::peek(&code(n)),
                key(1),
                T0
            ));
        }
        let Ok(Redeemed::Done(v)) = m.redeem_start(&code(16).display(), true, T0) else {
            panic!("the 17th join went out");
        };
        assert_eq!(v, json!({ "reply": "refused", "why": FULL }));
        assert!(matches!(
            m.redeem_start(&code(3).display(), true, T0),
            Ok(Redeemed::Again(_))
        ));
    }

    /// With fifteen joins waiting, two joins started together (the app awaits each answer off the machine): only one
    /// goes out; once its answer is back its slot is free again.
    #[test]
    fn two_joins_started_together_take_one_last_slot() {
        let mut m = m();
        for n in 0..17 {
            assert!(m.remember_offer(&code(n), key(2), None, T0 + 600_000));
        }
        for n in 0..15 {
            assert!(m.wait_for_yes(
                code(n),
                format!("r{n}"),
                RedeemStep::peek(&code(n)),
                key(1),
                T0
            ));
        }
        let Ok(Redeemed::Again(first)) = m.redeem_start(&code(15).display(), true, T0) else {
            panic!("the first join did not go out");
        };
        let Ok(Redeemed::Done(v)) = m.redeem_start(&code(16).display(), true, T0) else {
            panic!("the second join went out too");
        };
        assert_eq!(v, json!({ "reply": "refused", "why": FULL }));
        assert!(m.redeem_finish(first, Err("no answer".into()), T0).is_err());
        assert!(matches!(
            m.redeem_start(&code(16).display(), true, T0),
            Ok(Redeemed::Again(_))
        ));
    }
}

#[cfg(test)]
mod notice_sender_tests {
    use super::*;
    use crate::peers::net::MemNetwork;
    use crate::peers::testing::MemVault;
    use sequence_core::sync::Mutex;

    /// 932: a hostile sender name (`x` U+202E `gnp.exe` shows as `xexe.png`) reaches the notification center cleaned,
    /// through the store's real title. The roster refuses that name, so the raw path left is a sender the roster does
    /// not know, whose id stands in for the name.
    #[test]
    fn a_hostile_sender_name_reaches_the_notification_cleaned() {
        let net = MemNetwork::new();
        let f: NetFactory = Box::new(move |id, _| Ok(Box::new(net.join(id.key())) as Box<dyn Net>));
        let mut m =
            Machine::with_db(PeerDb::memory().unwrap(), &MemVault::default(), "R", f, 1).unwrap();
        let store = Arc::new(Mutex::new(
            sequence_core::store::Store::memory_db().unwrap(),
        ));
        let s = store.clone();
        m.set_notify_sink(Box::new(move |n: PeerNotice| {
            let _ = s
                .lock()
                .unwrap()
                .notify_peer_message(&n.chat_id, n.host_seq, &n.title, &n.sender, &n.text);
        }));
        m.note_peer_message("c1", 1, "x\u{202E}gnp.exe", "hello");
        let items = store
            .lock()
            .unwrap()
            .notifications_list(None)
            .unwrap()
            .items;
        let title = &items[0].title;
        assert!(title.contains("xgnp.exe"), "{title}");
        assert!(!title.contains('\u{202E}'), "{title:?}");
    }
}

#[cfg(test)]
mod join_request_event_tests {
    use super::*;
    use crate::peers::net::MemNetwork;
    use crate::peers::testing::MemVault;
    use sequence_core::approval::Mode;

    const T0: i64 = 1_792_600_000_000;

    /// 964: the event a stranger's join request raises on a chat hosted here carries the time the host recorded.
    #[test]
    fn the_join_request_event_carries_when_it_arrived() {
        let net = MemNetwork::new();
        let f: NetFactory = Box::new(move |id, _| Ok(Box::new(net.join(id.key())) as Box<dyn Net>));
        let mut a = Machine::with_db(
            PeerDb::memory().unwrap(),
            &MemVault::default(),
            "Alex",
            f,
            T0,
        )
        .unwrap();
        a.acknowledge(T0).unwrap();
        a.host_chat("c1", "Editor", None, &[], Mode::Auto, None, T0)
            .unwrap();
        let eve = Identity::from_seed(&[7; 32]);
        let at = T0 + 90_000;
        let payload = Payload {
            chat: "c1".into(),
            seq: 0,
            sent_at: at,
            frame: Frame::Hello {
                name: "Eve".into(),
                resume_after: 0,
                next_seq: 1,
                invite: None,
                person_id: None,
            },
        };
        let bytes = SignedEnvelope::seal(&eve, &payload).unwrap().to_bytes();
        a.take_events();
        a.with_host("c1", |s, sink| s.handle(eve.key(), &bytes, sink, at))
            .unwrap();
        let evs = a.take_events();
        let asks: Vec<&Value> = evs
            .iter()
            .filter(|(n, _)| n == "peers://join_request")
            .map(|(_, v)| v)
            .collect();
        assert_eq!(asks.len(), 1, "{evs:?}");
        assert_eq!(asks[0]["source"], "chat");
        assert_eq!(asks[0]["request"], json!(eve.key().to_hex()));
        assert_eq!(asks[0]["at"], json!(at), "{}", asks[0]);
    }

    /// 964: a request with no recorded time has no `at` key (not a null), so its row shows no age.
    #[test]
    fn a_join_request_event_with_no_recorded_time_has_no_at() {
        let key = Identity::from_seed(&[7; 32]).key();
        let v = join_request_event("c1", key, "Eve", "p1", false, None);
        assert!(v.as_object().unwrap().get("at").is_none(), "{v}");
        assert_eq!(v["source"], "chat");
        let timed = join_request_event("c1", key, "Eve", "p1", false, Some(7));
        assert_eq!(timed["at"], json!(7), "control");
    }
}

#[cfg(test)]
mod invitations_view_tests {
    use super::*;
    use crate::peers::net::{Net, OfflineNet};
    use crate::peers::store::PeerDb;
    use crate::peers::testing::MemVault;

    /// 839, 964: the page is told whose key sent an invitation and when it came; an invitation saved before those
    /// were kept (the old JSON, by hand) loads and says neither, so it reads as from no friend and shows no age.
    #[test]
    fn an_invitation_says_whose_key_sent_it_and_when() {
        let factory: NetFactory =
            Box::new(|id, _| Ok(Box::new(OfflineNet(id.key())) as Box<dyn Net>));
        let mut m = Machine::with_db(
            PeerDb::memory().unwrap(),
            &MemVault::default(),
            "Bo",
            factory,
            1,
        )
        .unwrap();
        let (host, alex) = (
            Identity::from_seed(&[91; 32]).key(),
            Identity::from_seed(&[92; 32]).key(),
        );
        let old = json!({ "chat_id": "c1", "title": "Docs", "host": host, "by": "alex", "by_name": "Alex",
            "to": m.key(), "expires_at": 9_000 });
        let mut new = old.clone();
        (new["chat_id"], new["sender"], new["at"]) = (json!("c2"), json!(alex), json!(5_000));
        m.save("invitations", &json!([old, new])).unwrap();
        m.invitations = m.db.get("invitations").unwrap().unwrap();
        let v = m.invitations_view();
        let keys = |i: usize| {
            v[i].as_object()
                .unwrap()
                .keys()
                .cloned()
                .collect::<Vec<_>>()
        };
        assert!(
            !keys(0).iter().any(|k| k == "at" || k == "by_key"),
            "{:?}",
            keys(0)
        );
        assert_eq!(
            (&v[1]["by_key"], &v[1]["at"]),
            (&json!(alex.to_hex()), &json!(5_000))
        );
        assert_eq!(
            v[1]["fingerprint"],
            json!(host.fingerprint()),
            "the host's, as before"
        );
    }
}

#[cfg(test)]
mod transport_status_tests {
    use super::*;
    use crate::peers::net::MemNetwork;
    use crate::peers::testing::MemVault;

    const T0: i64 = 1_792_600_000_000;

    /// A computer that dials at the transport layer alone — no link, no chat, no device row — still shows in
    /// `peers://status`: the status carries `net.peers()`, which is the presence the always-on watcher's
    /// `want()` reads. The pump wakes it on this event, not only on `devices://changed` (PR 292 re-review).
    #[test]
    fn a_transport_only_connect_emits_a_status_event() {
        let net = MemNetwork::new();
        let shared = net.clone();
        let f: NetFactory =
            Box::new(move |id, _| Ok(Box::new(shared.join(id.key())) as Box<dyn Net>));
        let mut m = Machine::with_db(
            PeerDb::memory().unwrap(),
            &MemVault::default(),
            "Home",
            f,
            T0,
        )
        .unwrap();
        m.go_online().unwrap();
        m.pump(T0).unwrap();
        let _ = m.take_events();

        let peer = Identity::from_seed(&[7; 32]).key();
        let their = net.join(peer);
        their.allow(m.key());
        m.net.keep(peer);
        m.pump(T0 + 20).unwrap();

        let evs = m.take_events();
        let status = evs.iter().find(|(n, _)| n == "peers://status");
        assert!(
            status.is_some(),
            "a transport-only connect still emits the status the pump wakes on: {evs:?}"
        );
        assert_eq!(
            status.unwrap().1["peers"].as_array().map(Vec::len),
            Some(1),
            "the dialed peer is the change"
        );
        assert!(
            !evs.iter().any(|(n, _)| n == "devices://changed"),
            "nothing but the transport moved: {evs:?}"
        );
    }
}

#[cfg(test)]
mod reserved_id_tests {
    /// The owner's own person id is computed from their name when none is stored yet: it stays what it always was
    /// ("me" for a name that makes none), so existing chats keep it. Only a peer's id is reserved
    /// (`seq_peer::peer_person_id`).
    #[test]
    fn the_owners_own_id_never_changes_and_a_peers_is_never_me() {
        assert_eq!(super::person_id_for(""), "me");
        assert_eq!(super::person_id_for("Me"), "me");
        assert_eq!(super::person_id_for("Ada"), "ada");
        for id in ["me", "Me", " me ", "ME"] {
            assert_eq!(seq_peer::peer_person_id(id), "me-2", "{id:?}");
        }
        assert_eq!(seq_peer::peer_person_id("ada"), "ada");
    }
}

#[cfg(test)]
mod pilot_presence_tests {
    use super::*;
    use crate::peers::net::MemNetwork;
    use crate::peers::testing::MemVault;
    use seq_peer::social::{DeviceKind, DeviceLink};

    const T0: i64 = 1_792_600_000_000;
    const PILOT: &str = "0193a8b2-0000-7000-8000-000000000001";
    const ROOM: &str = "0193a8b2-0000-7000-8000-000000000002";

    fn machine(net: &MemNetwork, name: &str) -> Machine {
        let net = net.clone();
        let f: NetFactory = Box::new(move |id, _| Ok(Box::new(net.join(id.key())) as Box<dyn Net>));
        Machine::with_db(PeerDb::memory().unwrap(), &MemVault::default(), name, f, T0).unwrap()
    }

    #[test]
    fn a_pilot_run_on_one_machine_is_live_run_presence_on_the_other() {
        let net = MemNetwork::new();
        let mut home = machine(&net, "Home");
        let mut laptop = machine(&net, "Laptop");
        assert!(home.social.link_device(DeviceLink {
            key: laptop.key(),
            name: "Laptop".into(),
            since: T0,
            host: true,
            kind: DeviceKind::Computer,
            expires_at: None,
        }));
        assert!(laptop.social.link_device(DeviceLink {
            key: home.key(),
            name: "Home".into(),
            since: T0,
            host: false,
            kind: DeviceKind::Computer,
            expires_at: None,
        }));
        home.go_online().unwrap();
        laptop.go_online().unwrap();
        home.note_live_pilot(PILOT, ROOM, Some("reading the diff"));
        let mut heard = Vec::new();
        for _ in 0..40 {
            home.pump(T0).unwrap();
            laptop.pump(T0).unwrap();
            heard = laptop.live_runs_of(&home.presence_device_id());
            if heard.len() == 1 {
                break;
            }
        }
        assert_eq!(heard.len(), 1, "the laptop never read the pilot run");
        assert_eq!(heard[0].pilot_id, PILOT);
        assert_eq!(heard[0].room_id, ROOM);
        assert_eq!(heard[0].status, seq_peer::RunPresenceStatus::Working);
        assert_eq!(heard[0].step.as_deref(), Some("reading the diff"));
    }
}

/// Why a prompt whose folder was reported as the repository `repo` (`host/owner/repo`) does not run in `folder` here:
/// the folder is no longer a checkout of it (a fork or another clone took its place). Read from this computer's own folder.
fn not_the_repository(repo: Option<&str>, folder: Option<&Path>) -> Option<String> {
    let (repo, folder) = (repo?, folder?);
    let here = sequence_core::memlayers::project_key(&folder.to_string_lossy());
    (sequence_core::memlayers::project_repo(&here) != format!("git:{repo}")).then(|| {
        format!("The folder on that computer is no longer a checkout of {repo}. Open the repository there again, then start a new thread.")
    })
}
