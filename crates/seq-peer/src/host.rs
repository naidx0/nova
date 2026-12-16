//! The host: the chat owner's machine, where the chat runs.
//!
//! The host is the one sequencer. Every member frame is checked (signature, chat, membership, `speaks_for`,
//! sequence, rate), applied, logged in host order and fanned out to every member with its author's signature
//! intact. A member's message that @-mentions an agent running here becomes a framed [`PeerPrompt`] for the app's
//! [`PromptSink`], subject to the owner's [`Policy`] (default: held until the owner starts it). Tool approvals for
//! those runs stay on this machine; a remote approval record never resolves anything here.
//!
//! The host also streams its agents' runs to every member (batched, flow controlled per member, resumable) and
//! re-streams a member agent's run to the others; and it collects files members add (pulling chunks with
//! `BlobWant`, checking each) and serves them to members that ask.
use crate::approvals::{check_note, ApprovalBook, ApprovalNote, OpenApproval};
use crate::blob::{
    self, Assembler, BlobChunk, BlobError, BlobMeta, BlobStore, BlobWant, Preview, Quota,
};
#[cfg(test)]
use crate::blob_store::{MockBlobStore, UnavailableBlobStore};
use crate::board::{Board, BoardOp};
use crate::consent::{Consent, ConsentError};
use crate::guard::{Bucket, LoopGuard};
use crate::history::{HistoryItem, PAGE_BYTES, PAGE_ENTRIES};
use crate::id::{Identity, KeyId};
use crate::policy::{Inbound, Policy};
use crate::prompt::{
    chain_mode, held_chain, route_mentions, Local, PeerPrompt, PromptSink, Route as PromptRoute,
    RunSettings,
};
use crate::read::{ReadReply, ReadWant};
use crate::roster::{permitted, Access, Action, Change, Denied, MemberOp, OwnerStep, Roster};
use crate::stream::{Accepted, Flow, Out, PeerOutcome, StreamConfig, StreamReceiver, Streamer};
use crate::team::{chat_permitted, Team, TeamRole};
use crate::transport::{LinkEvent, PeerAddr, Received, Route, Transport, TransportError};
use crate::wire::{
    has_unicode_tag_chars, places_shape_ok, valid_emoji, ApprovalNotice, ApprovalRecord,
    CallAttribution, DocCursor, DocUpdate, Frame, HoldWhy, MessageKind, Opened, Payload,
    PlacedFile, Receipt, ReceiptState, Refusal, RunReceipt, SignedEnvelope, TeamNote,
    MAX_TEXT_BYTES, MAX_THREAD_PEOPLE, TEAM_TEXT_MAX, TEAM_TOPIC_MAX, TEAM_UID_MAX,
};
use sequence_core::group::{billing_owner, Envelope, EnvelopeBody};
#[cfg(test)]
use sequence_core::sync::Mutex;
use sequence_core::AgentEvent;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet, HashMap, VecDeque};
use std::sync::Arc;

/// Log entries kept for members that reconnect.
pub const LOG_KEEP: usize = 4096;
/// Log entries in flight to one member beyond what it acknowledged.
pub const LOG_WINDOW: u64 = 64;
/// Receipts remembered per key, to answer a repeated frame without applying it twice.
pub const RECEIPTS_KEPT: usize = 256;
/// Direct frames (receipts, welcomes, forwards) queued per key before the oldest is dropped.
pub const DIRECT_QUEUE: usize = 512;
pub const MAX_JOIN_REQUESTS: usize = 16;
pub const MAX_HELD: usize = 256;
/// Prompts and notes one sender may have waiting on one machine: the cap shared out over the most people a
/// chat has, so even a full chat cannot fill it and no sender crowds out another.
pub const MAX_HELD_PER_SENDER: usize = MAX_HELD / crate::roster::MAX_PEOPLE;

/// Whether `p` may wait on a machine where `held` already wait: under [`MAX_HELD`], and under [`MAX_HELD_PER_SENDER`]
/// from its sender's key unless it is the machine's own person's. Past either it is refused; nothing is evicted.
pub(crate) fn may_hold<'a>(held: impl Iterator<Item = &'a PeerPrompt>, p: &PeerPrompt) -> bool {
    let (mut all, mut theirs) = (0, 0);
    for h in held {
        all += 1;
        theirs += usize::from(!h.own && h.from_key == p.from_key);
    }
    all < MAX_HELD && (p.own || theirs < MAX_HELD_PER_SENDER)
}
/// Runs streaming at once (this machine's and re-streamed ones).
pub const MAX_RUNS: usize = 32;
/// Runs one member may stream to the host at once.
pub const MAX_RUNS_PER_MEMBER: usize = 8;
/// Uploads one member may have in progress.
pub const MAX_UPLOADS_PER_MEMBER: usize = 4;
pub const MAX_UPLOAD_RETRIES: u8 = 5;
/// Finished files the host keeps in memory to serve members.
pub const BLOB_CACHE: u64 = 256 * 1024 * 1024;
/// A chunk request without an answer is asked again after this long.
pub const WANT_RETRY_MS: i64 = 2_000;
/// Log entries sent without an acknowledgement for this long are sent again (go-back-N).
pub const LOG_RESEND_MS: i64 = 2_000;
/// How far past the host's clock a signer may date a frame (Kerberos' default skew). Further, a sequenced frame is
/// refused (`clock_ahead`) and presence or workspace status dropped, so no `sent_at` mark moves past it.
pub const AHEAD_MS: i64 = 5 * 60 * 1000;
/// How long a finished run waits for a member that was receiving it and dropped: it was thrown away the moment it
/// ended whenever nobody was online, so a member back a second later kept half the run (iroh_e2e, a 1 s redial).
pub const RUN_KEEP_MS: i64 = 2 * 60 * 1000;

pub const SESSION_TIMEOUT_MS: u64 = 4000;

/// Whether `at` is dated more than [`AHEAD_MS`] past `clock`.
pub(crate) fn ahead(at: i64, clock: i64) -> bool {
    at > clock.saturating_add(AHEAD_MS)
}

#[derive(Debug, Clone, PartialEq)]
pub enum HostEvent {
    SessionRequest {
        deadline: i64,
        key: KeyId,
        request: String,
    },
    /// An unknown key asked to join (policy HOLD), or presented an invite secret that is not auto-accept
    /// (`via_invite`). The owner or an admin may `admit` it.
    JoinRequest {
        key: KeyId,
        name: String,
        id: String,
        via_invite: bool,
    },
    /// A friend or teammate was invited (`AddKnown`, or `Add` in a team chat); they are in when they accept.
    Invited {
        id: String,
        key: KeyId,
        by: String,
    },
    /// A team admin or technical staff asks to be let in; the owner answers with `resolve_request`.
    AccessRequested {
        request: u64,
        id: String,
        name: String,
        key: KeyId,
        team_role: TeamRole,
    },
    AccessResolved {
        request: u64,
        id: String,
        accepted: bool,
    },
    Joined {
        id: String,
    },
    /// A prompt waits for the owner (`release` or `dismiss`).
    Held {
        held: u64,
        prompt: PeerPrompt,
        why: HoldWhy,
    },
    Delivered {
        prompt: PeerPrompt,
    },
    PromptRefused {
        agent: String,
        from: String,
    },
    LoopStopped {
        agent: String,
        from: String,
    },
    Roster {
        changes: Vec<Change>,
    },
    Refused {
        key: KeyId,
        kind: &'static str,
        refusal: Refusal,
    },
    /// A remote approval record arrived. It is shown, never applied: approvals are local.
    RemoteApprovalIgnored {
        from: KeyId,
        id: String,
    },
    Approval {
        notice: ApprovalNotice,
    },
    /// Not processed: bad signature, wrong chat, carrier and signer differ, not a member.
    Dropped {
        from: KeyId,
        why: String,
    },
    /// New events of a member agent's run, re-streamed to the others (`run` is `<key>/<their run id>`).
    Stream {
        run: String,
        agent: String,
        events: Vec<AgentEvent>,
        outcome: Option<PeerOutcome>,
        terminal: bool,
        /// The terminal batch said the runner's stream refused events mid-run.
        stream_broke: bool,
    },
    /// A member added a file; its bytes are on their way.
    Artifact {
        meta: BlobMeta,
    },
    /// A team-memory note accepted into the log, in host order.
    TeamNote {
        note: TeamNote,
    },
    /// A shared doc's edit accepted into the log, in host order.
    DocUpdate {
        doc: DocUpdate,
    },
    /// Where a member is in one of the chat's shared docs (forwarded to the others too).
    DocCursor {
        cursor: DocCursor,
    },
    /// A member is in without the log entries that carried the chat's doc edits (just let in, or back after the host
    /// dropped entries it missed) and may see the chat's history: the host's machine, which merged every edit, sends
    /// the chat's docs whole (#1677).
    DocSync {
        by: String,
    },
    /// A run's receipt accepted into the log, in host order.
    RunReceipt {
        host_seq: u64,
        receipt: RunReceipt,
    },
    /// A task board change by person `by`, accepted into the log and folded into [`HostSession::board`].
    Board {
        host_seq: u64,
        by: String,
        op: BoardOp,
    },
    /// A member asked this computer for a read of its own memory (MEMORY-SYNC S10: the person's other machine on
    /// its device chat). The app answers with `send_read_reply` after its own grant check — pairing alone never
    /// grants one.
    ReadWant {
        key: KeyId,
        want: ReadWant,
    },
    /// A member's answer to a want this machine sent it.
    ReadReply {
        key: KeyId,
        reply: ReadReply,
    },
    /// A member's file arrived whole and matched its hash.
    BlobReady {
        hash: String,
        name: String,
        from: String,
    },
    BlobFailed {
        hash: String,
        detail: String,
    },
    /// A member's (or a member agent's) text, in host order: plain talk or an agent prompt.
    Message {
        host_seq: u64,
        from: String,
        text: String,
        mentions: Vec<String>,
        kind: MessageKind,
    },
    /// A side thread this machine's person is in.
    Thread {
        host_seq: u64,
        from: String,
        with: Vec<String>,
        text: String,
    },
    /// A note on the thread of an approval waiting in the chat (this machine's person's own notes too). Talk only: it
    /// answers nothing.
    ApprovalNote {
        host_seq: u64,
        run: String,
        id: String,
        from: String,
        text: String,
    },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum HostState {
    Active,
    /// Ownership moved: the chat runs on `host` now. This machine answers every frame with that.
    Retired {
        host: KeyId,
    },
    Deleted,
}

/// A friend or teammate invited into the chat, waiting for them to accept (their Hello).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Invited {
    pub key: KeyId,
    pub id: String,
    pub name: String,
    pub access: Option<Access>,
    /// Who invited them (their member id): the invitation dies with their right to bring people in.
    pub by: String,
    pub at: i64,
    pub expires_at: i64,
}

/// A team admin's or technical staff's request to be let into the chat.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AccessRequest {
    pub request: u64,
    pub key: KeyId,
    pub id: String,
    pub name: String,
    pub team_role: TeamRole,
    pub at: i64,
    /// The requester's frame, for the second receipt.
    seq: u64,
}

/// How long an invitation of a friend or teammate waits for them.
pub const INVITATION_TTL_MS: i64 = 7 * 24 * 3600 * 1000;
pub const MAX_INVITED: usize = 32;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct HeldPrompt {
    pub id: u64,
    pub prompt: PeerPrompt,
    /// Author key and their `seq`, for the second receipt (none for the owner's own agents).
    pub author: Option<(KeyId, u64)>,
    pub host_seq: u64,
    /// `sink_unavailable`: this machine could not take it (no project folder here, say), so it may start once it
    /// can; `awaiting_owner`: the owner's policy holds it for their yes. Saved before this field: `awaiting_owner`
    /// (fail closed: nothing held starts by itself).
    #[serde(default = "awaiting_owner")]
    pub why: HoldWhy,
}

fn awaiting_owner() -> HoldWhy {
    HoldWhy::AwaitingOwner
}

/// The format of [`HostSaved`] and [`crate::member::MemberSaved`].
pub const SAVED_V: u32 = 1;
/// Per-chat metadata used to authorize artifact requests; payloads remain in the machine-wide bounded disk store.
const MAX_AUTHORIZED_ARTIFACTS: usize = 512;

/// What the host knows about one member key across a restart: the next sequence number it takes from it (so nothing
/// it sent before is applied twice) and its last receipts (so a repeat is answered, never applied).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SavedPeer {
    pub key: KeyId,
    pub next_seq: u64,
    #[serde(default)]
    pub joined_at: u64,
    #[serde(default)]
    pub receipts: Vec<(u64, Receipt)>,
    /// The latest log entry this machine said it did not keep (`hold_refused`), so a restart does not let it say so
    /// again. A save from before it starts at 0.
    #[serde(default)]
    pub refused_upto: u64,
    /// The latest `sent_at` of its frames since it was let in ([`HostSaved::left_at`] once it is removed).
    #[serde(default)]
    pub latest_at: Option<i64>,
    /// The newest log entry it acknowledged, so a restart knows what it still owes a machine that is off
    /// ([`HostSession::owed`]). Its next Hello says again. A save from before it starts at 0.
    #[serde(default)]
    pub acked: u64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "state", rename_all = "snake_case")]
pub enum SavedState {
    Active,
    Retired { host: KeyId },
    Deleted,
}

/// A hosted chat as the app keeps it between runs, everything but the log (the app stores the log entry by entry,
/// [`HostSession::log_after`], in the same transaction). Nothing secret: the machine key stays in the OS credential
/// store, and invite links (whose hashes the roster keeps only in memory) do not survive a restart.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct HostSaved {
    pub v: u32,
    pub person: String,
    pub roster: Roster,
    pub policy: Policy,
    pub own_seq: u64,
    pub head: u64,
    pub rosters: Vec<(u64, Roster)>,
    pub peers: Vec<SavedPeer>,
    pub held: Vec<HeldPrompt>,
    pub next_held: u64,
    pub join_requests: Vec<(KeyId, String, String)>,
    pub via_invite: Vec<KeyId>,
    pub invited: Vec<Invited>,
    pub access: Vec<AccessRequest>,
    pub next_request: u64,
    pub state: SavedState,
    pub settings: BTreeMap<String, RunSettings>,
    #[serde(default)]
    pub team: Option<Team>,
    /// Per key removed from the chat, the latest `sent_at` of its frames until then: let in again, its frames must be
    /// dated past it (`Refusal::Backdated`), as every machine that took the earlier ones drops one that is not
    /// ([`crate::member::Seen`]). A save from before it has none (nor [`SavedPeer::latest_at`]): [`HostSession::restore`]
    /// takes both from the kept log as well (a membership ends at the last kept entry letting its key in again), so
    /// only a membership whose entries are all older than the 4096 kept is not held to it.
    #[serde(default)]
    pub left_at: BTreeMap<KeyId, i64>,
    /// When each waiting join request arrived, by this host's clock (964). A save from before it has none: such a
    /// request has no time (shown with no age), never a made-up one.
    #[serde(default)]
    pub join_times: BTreeMap<KeyId, i64>,
    /// The chat's task board as of `head`. A save from before it has none.
    #[serde(default)]
    pub board: Board,
    /// A move not told to members yet ([`HostSession::move_host`]).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub moving: Option<HeldMove>,
    /// The members' files whose bytes this chat had checked: after a restart, bytes still held under one of these
    /// hashes serve again without a pull. A save from before it has none (every file is pulled again).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub checked: Vec<String>,
}

/// A move of the chat to the owner's other computer that no member has been told of: its log entry waits here, out
/// of the log, until the new host has the chat ([`HostSession::release_move`]) or the move is taken back
/// ([`HostSession::undo_move`]).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct HeldMove {
    /// The move's log entry at `head + 1`, as [`SavedEntry::entry`].
    pub entry: String,
    /// The roster and the host's own sequence number from before the move, to take it back.
    pub roster: Roster,
    pub own_seq: u64,
}

/// One kept log entry as the app stores it: the host-signed `log` frame, and for a side thread who may read it and
/// the host-signed `log_skip` everyone else gets.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SavedEntry {
    pub seq: u64,
    pub entry: String,
    #[serde(default)]
    pub only: Option<Vec<KeyId>>,
    #[serde(default)]
    pub skip: Option<String>,
}

/// Why a saved chat cannot be opened again. Fails closed: a chat whose saved state does not check out is not run.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RestoreError {
    Consent(ConsentError),
    /// A format this build does not read.
    Version,
    /// The saved chat is not hosted by this machine's key.
    NotOurs,
    /// A log entry that is not this host's, out of order, or does not match the saved head.
    Log(String),
}

impl std::fmt::Display for RestoreError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            RestoreError::Consent(c) => write!(f, "{c}"),
            RestoreError::Version => f.write_str("saved by a newer version"),
            RestoreError::NotOurs => f.write_str("not a chat of this machine"),
            RestoreError::Log(why) => write!(f, "the saved log does not check out: {why}"),
        }
    }
}

/// The inner envelope of a host-signed `log` (or `log_skip`) frame of chat `chat`, checked: signed by `host`, for this
/// chat, at `seq`. `Ok(None)` for a skip.
fn open_saved(
    bytes: &str,
    host: &KeyId,
    chat: &str,
    seq: u64,
) -> Result<Option<SignedEnvelope>, String> {
    let o = SignedEnvelope::open(bytes.as_bytes()).map_err(|e| format!("entry {seq}: {e}"))?;
    if o.key != *host || o.payload.chat != chat {
        return Err(format!("entry {seq} is not this host's"));
    }
    match o.payload.frame {
        Frame::Log { host_seq, entry } if host_seq == seq => Ok(Some(*entry)),
        Frame::LogSkip { host_seq } if host_seq == seq => Ok(None),
        _ => Err(format!("entry {seq} is not a log entry at {seq}")),
    }
}

#[derive(Debug)]
struct PeerState {
    next_seq: u64,
    acked: u64,
    sent: u64,
    joined_at: u64,
    online: bool,
    receipts: VecDeque<(u64, Receipt)>,
    fresh: HashMap<&'static str, i64>,
    progress_at: i64,
    resend_at: i64,
    /// The latest log entry this member's machine said it did not keep (`hold_refused`): its reports only move forward.
    /// Also the furthest a Hello claimed past `flushed`.
    refused_upto: u64,
    /// The furthest log entry `flush` sent this machine: what it may report on. A Hello does not move it.
    flushed: u64,
    /// The latest `sent_at` of this key's sequenced frames since it was let in.
    latest_at: Option<i64>,
}

impl Default for PeerState {
    /// A key's first sequenced frame is 1.
    fn default() -> PeerState {
        PeerState {
            next_seq: 1,
            acked: 0,
            sent: 0,
            joined_at: 0,
            online: false,
            receipts: VecDeque::new(),
            fresh: HashMap::new(),
            progress_at: 0,
            resend_at: i64::MIN / 2,
            refused_upto: 0,
            flushed: 0,
            latest_at: None,
        }
    }
}

/// The log entry at which `key`'s current membership began, as the kept roster snapshots (oldest first) show it: the
/// start of the LAST unbroken run of them holding the key, never the first (what was said between two memberships
/// stays from a person let in again). A run reaching the oldest kept snapshot starts there, at or after the real
/// join. None when the newest snapshot does not hold the key, or the run starts before any entry.
fn joined_by(rosters: &[(u64, Roster)], key: &KeyId) -> Option<u64> {
    rosters
        .iter()
        .rev()
        .take_while(|(_, r)| r.person_by_key(key).is_some())
        .last()
        .map(|(h, _)| *h)
        .filter(|h| *h > 0)
}

impl PeerState {
    /// Without history access nothing from before the join goes out, whatever the machine acked or asked for: it counts
    /// as having the log up to the entry before its join. True when it still counted from before its join (history
    /// turned off while it caught up): it needs a Welcome at its join to take what comes next.
    fn hold_to_join(&mut self, history: bool) -> bool {
        if history {
            return false;
        }
        let floor = self.joined_at.saturating_sub(1);
        self.sent = self.sent.max(floor);
        let behind = self.acked < floor;
        self.acked = self.acked.max(floor);
        behind
    }
}

/// One log entry as sent. A side thread also keeps who may see it and the skip frame everyone else gets instead.
struct Kept {
    seq: u64,
    bytes: Vec<u8>,
    only: Option<(Vec<KeyId>, Vec<u8>)>,
}

impl Kept {
    /// The bytes `to` gets for this entry.
    fn for_key(&self, to: &KeyId) -> &[u8] {
        match &self.only {
            Some((keys, skip)) if !keys.contains(to) => skip,
            _ => &self.bytes,
        }
    }
}

struct HostRun {
    s: Streamer,
    flows: HashMap<KeyId, Flow>,
    /// The member whose agent this is, for a re-streamed run (it is not streamed back to them).
    origin: Option<KeyId>,
    /// When the host first saw the run finished (ms); members it was streaming to get [`RUN_KEEP_MS`] to come back.
    ended_at: Option<i64>,
}

struct Upload {
    a: Assembler,
    from: KeyId,
    asked: Vec<u32>,
    asked_at: i64,
    started_at: i64,
    unanswered: u8,
    /// A file this host had checked before (restored after a restart or a move): it gives way to new files, and when
    /// it gives up the member keeps its copy.
    again: bool,
    _reservation: blob::BlobReservation,
}

pub struct HostSession {
    id: Identity,
    person: String,
    roster: Roster,
    policy: Policy,
    /// The keys this machine's person trusts (friends and teammates), set by the app; not saved.
    trusted: Option<BTreeSet<KeyId>>,
    own_seq: u64,
    log: VecDeque<Kept>,
    head: u64,
    /// The roster after each logged membership entry (and at 0), so a Welcome can carry the roster as of any kept
    /// log position: a resuming member then applies the later entries itself, exactly once.
    rosters: Vec<(u64, Roster)>,
    peers: HashMap<KeyId, PeerState>,
    direct: HashMap<KeyId, VecDeque<Vec<u8>>>,
    held: Vec<HeldPrompt>,
    next_held: u64,
    join_requests: Vec<(KeyId, String, String)>,
    /// When each of `join_requests` arrived (964); kept beside the list, whose saved shape stays as it was.
    join_times: BTreeMap<KeyId, i64>,
    board: Board,
    /// Join requests that came with an invite secret (not auto-accept).
    via_invite: Vec<KeyId>,
    invited: Vec<Invited>,
    access: Vec<AccessRequest>,
    next_request: u64,
    msgs: Bucket,
    hellos: Bucket,
    loops: LoopGuard,
    state: HostState,
    events: Vec<HostEvent>,
    /// A second receipt that goes right after the first one being answered (`route`: delivered, one queue full).
    then_receipt: Option<(KeyId, Receipt)>,
    stream_cfg: StreamConfig,
    runs: HashMap<String, HostRun>,
    inbound: HashMap<(KeyId, String), StreamReceiver>,
    bytes: Bucket,
    blobs: BlobStore,
    disk_blobs: Option<Arc<dyn blob::BlobPersistence>>,
    in_flight_budget: blob::InFlightBlobBudget,
    /// Each file announced in the chat: its meta, its log entry, whether this host checked its bytes, and the key
    /// that signed the announcement (the only one asked for the bytes again).
    artifacts: HashMap<String, (BlobMeta, u64, bool, KeyId)>,
    uploads: HashMap<String, Upload>,
    /// Files a pull from this key failed for: not asked of it again until it says Hello again.
    pull_failed: BTreeSet<(KeyId, String)>,
    /// Members' files this chat had checked when it was saved ([`HostSaved::checked`]), until the first pull again.
    checked: BTreeSet<String>,
    quota: Quota,
    /// Permission mode, model and effort per agent of this machine, as the owner set them.
    settings: BTreeMap<String, RunSettings>,
    /// The chat's team as this machine last had it (team chats only).
    team: Option<Team>,
    /// Every team chain this machine holds beyond the chat's own (for `BotGrant::Team` checks, 368).
    teams: BTreeMap<String, Team>,
    /// Approvals waiting in the chat's runs and their threads (not saved: a restart ends every run).
    approvals: ApprovalBook,
    /// [`HostSaved::left_at`].
    left_at: BTreeMap<KeyId, i64>,
    /// [`HostSaved::moving`].
    moving: Option<HeldMove>,
}

/// What a new hosted chat is.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ChatSpec {
    pub chat_id: String,
    pub title: String,
    /// The owner's member id and display name (the person at this machine).
    pub owner_id: String,
    pub owner_name: String,
    /// The team the chat belongs to (its state as this machine has it), or `None` for a chat of invite links.
    pub team: Option<Team>,
}

impl ChatSpec {
    pub fn new(chat_id: &str, title: &str, owner_id: &str, owner_name: &str) -> ChatSpec {
        ChatSpec {
            chat_id: chat_id.into(),
            title: title.into(),
            owner_id: owner_id.into(),
            owner_name: owner_name.into(),
            team: None,
        }
    }

    /// A chat in `team`: people are added by roster entry (no links), new people see history as the team's
    /// defaults say.
    pub fn in_team(mut self, team: &Team) -> ChatSpec {
        self.team = Some(team.clone());
        self
    }
}

/// Why a chat cannot be hosted here.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OpenError {
    /// The risk notice is not acknowledged on this machine.
    Consent(ConsentError),
    /// A team chat whose owner is not enrolled in the team with this machine's key (or may not start chats there).
    Team(Denied),
}

impl From<ConsentError> for OpenError {
    fn from(e: ConsentError) -> OpenError {
        OpenError::Consent(e)
    }
}

/// The member id a joiner gets: the one it asked for, else one from its name.
/// "me" is the store's word for a computer's own person: a joiner never gets it.
fn join_id(person_id: Option<String>, name: &str, key: &KeyId) -> String {
    crate::peer_person_id(&person_id.unwrap_or_else(|| default_id(name, key)))
}

fn default_id(name: &str, key: &KeyId) -> String {
    let mut s: String = name
        .trim()
        .to_lowercase()
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() { c } else { '-' })
        .collect();
    s = s.trim_matches('-').chars().take(40).collect();
    if s.is_empty() {
        format!("member-{}", key.short())
    } else {
        s
    }
}

/// The key a membership entry lets in: an `Admit`, or one the host logged on someone's behalf.
fn admitted_key(op: &MemberOp) -> Option<KeyId> {
    match op {
        MemberOp::Admit { key, .. } => Some(*key),
        MemberOp::OnBehalf { request, .. } => match &**request {
            MemberOp::Admit { key, .. } => Some(*key),
            _ => None,
        },
        _ => None,
    }
}

impl HostSession {
    /// Uses the machine-wide persisted blob cache. Standalone sessions retain their bounded in-memory cache.
    pub fn set_blob_store(&mut self, store: Arc<dyn blob::BlobPersistence>) {
        self.disk_blobs = Some(store);
    }

    /// Replaces the standalone budget before this session starts receiving files.
    pub fn set_in_flight_blob_budget(
        &mut self,
        budget: blob::InFlightBlobBudget,
    ) -> Result<(), &'static str> {
        if !self.uploads.is_empty() {
            return Err("cannot replace an in-flight blob budget while uploads are active");
        }
        self.in_flight_budget = budget;
        Ok(())
    }

    fn remember_artifact(&mut self, meta: BlobMeta, host_seq: u64, available: bool, by: KeyId) {
        self.artifacts
            .insert(meta.hash.clone(), (meta, host_seq, available, by));
        while self.artifacts.len() > MAX_AUTHORIZED_ARTIFACTS {
            let oldest = self
                .artifacts
                .iter()
                .min_by_key(|entry| (entry.1 .1, entry.0.to_string()))
                .map(|(hash, _)| hash.clone());
            if let Some(oldest) = oldest {
                self.artifacts.remove(&oldest);
                self.pull_failed.retain(|(_, hash)| *hash != oldest);
            } else {
                break;
            }
        }
    }

    fn may_serve_artifact(&self, key: &KeyId, hash: &str) -> bool {
        let Some((_, seq, available, _)) = self.artifacts.get(hash) else {
            return false;
        };
        if !available || !self.has_blob_bytes(hash) {
            return false;
        }
        let Some(peer) = self.peers.get(key) else {
            return false;
        };
        let has_history = self
            .roster
            .person_by_key(key)
            .is_some_and(|person| person.access.history);
        has_history || (*seq > peer.joined_at && *seq <= peer.sent)
    }

    fn has_chat_blob(&self, hash: &str) -> bool {
        self.uploads.contains_key(hash) || self.verified_chat_blob(hash)
    }

    fn verified_chat_blob(&self, hash: &str) -> bool {
        self.blobs.get(hash).is_some()
            || (self
                .artifacts
                .get(hash)
                .is_some_and(|(_, _, available, _)| *available)
                && self.has_blob_bytes(hash))
    }

    fn has_blob_bytes(&self, hash: &str) -> bool {
        self.blobs.get(hash).is_some()
            || self
                .disk_blobs
                .as_ref()
                .is_some_and(|store| store.contains(hash).unwrap_or(false))
    }

    fn mark_artifact_available(&mut self, hash: &str) {
        if let Some((_, _, available, _)) = self.artifacts.get_mut(hash) {
            *available = true;
        }
    }

    /// Earliest absolute timer the app pump must service for this session.
    pub fn next_deadline(&self, now: i64) -> Option<i64> {
        let mut next = None;
        let mut add = |at: Option<i64>| {
            if let Some(at) = at {
                next = Some(next.map_or(at, |old: i64| old.min(at)));
            }
        };
        for run in self.runs.values() {
            add(run.s.next_deadline());
            for (key, flow) in &run.flows {
                if self.peers.get(key).is_some_and(|peer| peer.online) {
                    add(flow.next_deadline());
                    if flow.needs_send(&run.s) {
                        add(Some(now.saturating_add(20)));
                    }
                }
            }
        }
        for peer in self.peers.values() {
            if peer.online && peer.sent > peer.acked {
                add(Some(peer.progress_at.saturating_add(LOG_RESEND_MS)));
            } else if peer.online
                && peer.sent < self.head
                && peer.sent.saturating_sub(peer.acked.min(peer.sent)) < LOG_WINDOW
            {
                add(Some(now.saturating_add(20)));
            }
        }
        for upload in self.uploads.values() {
            add(Some(
                upload
                    .started_at
                    .saturating_add(blob::MAX_IN_FLIGHT_TRANSFER_MS),
            ));
            if self.peers.get(&upload.from).is_some_and(|peer| peer.online) {
                add(Some(upload.asked_at.saturating_add(WANT_RETRY_MS)));
            }
        }
        if self.direct.iter().any(|(key, queue)| {
            !queue.is_empty() && self.peers.get(key).is_some_and(|peer| peer.online)
        }) {
            add(Some(now.saturating_add(20)));
        }
        next
    }
    /// Host a chat on this machine. Needs this machine's acknowledgement of the risk notice: whatever happens in the
    /// chat runs on this person's plan (fails closed without it).
    pub fn open(
        id: Identity,
        consent: &Consent,
        spec: ChatSpec,
        policy: Policy,
        now: i64,
    ) -> Result<HostSession, OpenError> {
        consent.check(&id.key())?;
        let mut roster = Roster::new(
            &spec.chat_id,
            &spec.title,
            &spec.owner_id,
            &spec.owner_name,
            id.key(),
            now,
        );
        if let Some(team) = &spec.team {
            let enrolled = team
                .person(&spec.owner_id)
                .filter(|p| p.key == id.key())
                .ok_or(OpenError::Team(Denied::NotATeamMember))?;
            crate::team::team_permitted(enrolled.role, crate::team::TeamAction::CreateChat)
                .map_err(OpenError::Team)?;
            if team.deleted {
                return Err(OpenError::Team(Denied::TeamDeleted));
            }
            roster.team = Some(team.id.clone());
            roster.defaults.history = team.defaults.history;
        }
        Ok(HostSession {
            id,
            person: spec.owner_id,
            rosters: vec![(0, roster.clone())],
            roster,
            policy,
            trusted: None,
            own_seq: 0,
            log: VecDeque::new(),
            head: 0,
            peers: HashMap::new(),
            direct: HashMap::new(),
            held: vec![],
            next_held: 1,
            join_requests: vec![],
            join_times: BTreeMap::new(),
            board: Board::default(),
            via_invite: vec![],
            invited: vec![],
            access: vec![],
            next_request: 1,
            msgs: Bucket::messages(),
            hellos: Bucket::new(10, 1),
            loops: LoopGuard::default(),
            state: HostState::Active,
            events: vec![],
            then_receipt: None,
            stream_cfg: StreamConfig::default(),
            runs: HashMap::new(),
            inbound: HashMap::new(),
            bytes: Bucket::bytes(),
            blobs: BlobStore::new(BLOB_CACHE),
            disk_blobs: None,
            in_flight_budget: blob::InFlightBlobBudget::default(),
            artifacts: HashMap::new(),
            uploads: HashMap::new(),
            pull_failed: BTreeSet::new(),
            checked: BTreeSet::new(),
            quota: Quota::default(),
            settings: BTreeMap::new(),
            team: spec.team,
            teams: BTreeMap::new(),
            approvals: ApprovalBook::default(),
            left_at: BTreeMap::new(),
            moving: None,
        })
    }

    /// The chat's team as this machine has it now (the app keeps it current from the team's chain).
    pub fn set_team(&mut self, team: Team) -> Result<(), Denied> {
        if self.roster.team.as_deref() != Some(team.id.as_str()) {
            return Err(Denied::BadRequest);
        }
        if team.person_by_key(&self.key()).is_none() {
            return Err(Denied::NotATeamMember);
        }
        self.team = Some(team);
        Ok(())
    }

    /// A team chain this machine holds (ticket 368: `BotGrant::Team` checks need the team a bot is
    /// granted to, which may not be this chat's own). `false` when this machine's key is not in it.
    pub fn add_team(&mut self, team: Team) -> bool {
        if team.person_by_key(&self.key()).is_none() {
            return false;
        }
        self.teams.insert(team.id.clone(), team);
        true
    }

    /// The team role of `key` in this chat's team (`None` outside a team chat or for a key the team does not have).
    pub fn team_role(&self, key: &KeyId) -> Option<TeamRole> {
        self.roster.team.as_ref()?;
        self.team.as_ref()?.role_of(key)
    }

    /// The member id `key` speaks as: its person in the chat, else its person in the team.
    fn person_id_of(&self, key: &KeyId) -> String {
        self.roster
            .person_by_key(key)
            .map(|p| p.id.clone())
            .or_else(|| {
                self.team
                    .as_ref()
                    .and_then(|t| t.person_by_key(key))
                    .map(|p| p.id.clone())
            })
            .unwrap_or_else(|| format!("key-{}", key.short()))
    }

    /// May `key` do `op` here only through its team role (a power in someone else's chat)?
    fn team_power(&self, key: &KeyId, op: &MemberOp) -> bool {
        let Some(team_role) = self.team_role(key) else {
            return false;
        };
        let actor = self.roster.person_by_key(key);
        let Some(action) = self.roster.action_for(actor.map(|p| p.id.as_str()), op) else {
            return false;
        };
        chat_permitted(actor.map(|p| p.role), Some(team_role), action).is_ok()
    }

    /// A key outside the chat whose team role may manage people in it (its membership requests are taken).
    fn team_manager(&self, key: &KeyId) -> bool {
        use crate::team::{team_permitted, TeamAction};
        self.team_role(key).is_some_and(|r| {
            team_permitted(r, TeamAction::AddToOthersChat).is_ok()
                || team_permitted(r, TeamAction::RemoveFromOthersChat).is_ok()
        })
    }

    /// Team chats: an `Add` becomes the admission of the key the team enrolled, and an `Admit` must name that key.
    fn resolve(&self, op: &MemberOp) -> Result<MemberOp, Denied> {
        let team_chat = self.roster.team.is_some();
        let enrolled = |id: &str| {
            self.team
                .as_ref()
                .and_then(|t| t.person(id))
                .ok_or(Denied::NotATeamMember)
        };
        match op {
            MemberOp::Add { .. } if !team_chat => Err(Denied::BadRequest),
            MemberOp::Add { member_id, access } => {
                let p = enrolled(member_id)?;
                Ok(MemberOp::AddKnown {
                    id: p.id.clone(),
                    name: p.name.clone(),
                    key: p.key,
                    access: *access,
                })
            }
            MemberOp::Admit { id, key, .. } | MemberOp::AddKnown { id, key, .. } if team_chat => {
                if enrolled(id)?.key != *key {
                    return Err(Denied::NotATeamMember);
                }
                Ok(op.clone())
            }
            _ => Ok(op.clone()),
        }
    }

    /// One membership request by `key` (`raw`: its signed frame, for a member's request). Applied and logged; the
    /// log carries the author's own signed request when members can replay it as is, else the host's entry (an
    /// admission from an `Add`, or an `OnBehalf` for a team role's power).
    fn member_op(
        &mut self,
        key: KeyId,
        op: &MemberOp,
        raw: Option<SignedEnvelope>,
        now: i64,
    ) -> Result<(Option<u64>, Vec<Change>), Denied> {
        if matches!(op, MemberOp::OnBehalf { .. }) && key != self.key() {
            // Only the host writes these.
            return Err(Denied::Forbidden);
        }
        if self.adds_self(&key, op) {
            return Err(Denied::SelfAdd);
        }
        if matches!(op, MemberOp::RequestAccess) {
            // A frame of its own (`request_access`), never a roster change.
            return Err(Denied::BadRequest);
        }
        let resolved = self.resolve(op)?;
        if matches!(resolved, MemberOp::AddKnown { .. }) {
            return self.offer(key, &resolved, now).map(|c| (None, c));
        }
        let as_signed = &resolved == op;
        let before = self.roster.clone();
        let host = self.key();
        // Logged as the next entry, or not at all (the roster goes back below).
        let (changes, entry) = match self.roster.apply_at(&key, &resolved, now, self.head + 1) {
            Ok(changes) if matches!(resolved, MemberOp::Invite { .. }) => {
                // Invites stay on the host: not logged, nothing for members to replay.
                self.events.push(HostEvent::Roster {
                    changes: changes.clone(),
                });
                return Ok((None, changes));
            }
            Ok(changes) => {
                let entry = match raw {
                    Some(r) if as_signed => Some(r),
                    _ if key == host => self.seal(
                        Frame::MemberOp {
                            op: resolved.clone(),
                        },
                        true,
                        now,
                    ),
                    _ => {
                        let by = self.person_id_of(&key);
                        let wrapped = MemberOp::OnBehalf {
                            by,
                            request: Box::new(resolved.clone()),
                        };
                        self.seal(Frame::MemberOp { op: wrapped }, true, now)
                    }
                };
                (changes, entry)
            }
            Err(Denied::Forbidden | Denied::NotAMember) if self.team_power(&key, &resolved) => {
                let wrapped = MemberOp::OnBehalf {
                    by: self.person_id_of(&key),
                    request: Box::new(resolved.clone()),
                };
                let changes = self.roster.apply(&host, &wrapped, now)?;
                let entry = self.seal(Frame::MemberOp { op: wrapped }, true, now);
                (changes, entry)
            }
            Err(d) => return Err(d),
        };
        let Some(h) = entry.and_then(|e| self.append(e, now)) else {
            self.roster = before;
            return Err(Denied::BadRequest);
        };
        self.snapshot(h);
        if let Some(k) = admitted_key(&resolved) {
            self.join_requests.retain(|(j, _, _)| *j != k);
            self.join_times.remove(&k);
            self.via_invite.retain(|j| *j != k);
            self.invited.retain(|v| v.key != k);
            self.roster.settle_invite(&k);
            // Welcome the admitted machine from its admission on (it sent a Hello, or will: then it is welcomed again).
            let ps = self.peers.entry(k).or_default();
            ps.online = true;
            ps.acked = h - 1;
            ps.sent = h - 1;
            ps.joined_at = h;
            self.welcome(k, h - 1, now);
            self.docs_wanted(k);
        }
        self.after_changes(&before, &changes);
        Ok((Some(h), changes))
    }

    /// Nobody adds themselves to a chat: not by a team `Add` of their own id, not by
    /// inviting or admitting their own key. They ask the owner instead (`RequestAccess`).
    fn adds_self(&self, key: &KeyId, op: &MemberOp) -> bool {
        match op {
            MemberOp::Add { member_id, .. } => self
                .team
                .as_ref()
                .and_then(|t| t.person_by_key(key))
                .is_some_and(|p| &p.id == member_id),
            MemberOp::AddKnown { key: k, .. } | MemberOp::Admit { key: k, .. } => k == key,
            _ => false,
        }
    }

    /// May the person `by` still bring people in (an invitation dies with that right)?
    fn may_still_invite(&self, by: &str) -> bool {
        if by == self.person {
            return true;
        }
        if let Some(p) = self.roster.person(by) {
            if permitted(p.role, Action::Admit).is_ok() {
                return true;
            }
        }
        if self.roster.team.is_none() {
            return false;
        }
        let team_role = self
            .team
            .as_ref()
            .and_then(|t| t.person(by))
            .map(|p| p.role);
        team_role.is_some_and(|r| {
            crate::team::team_permitted(r, crate::team::TeamAction::AddToOthersChat).is_ok()
        })
    }

    /// Invite a friend or teammate (`AddKnown`, or a team `Add` resolved to the enrolled key): kept on the host until
    /// they accept. Not logged: members see the person when they are in.
    fn offer(&mut self, key: KeyId, op: &MemberOp, now: i64) -> Result<Vec<Change>, Denied> {
        let MemberOp::AddKnown {
            id,
            name,
            key: k,
            access,
        } = op
        else {
            return Err(Denied::BadRequest);
        };
        if self.state != HostState::Active || self.roster.deleted {
            return Err(Denied::ChatDeleted);
        }
        let actor = self.roster.person_by_key(&key).cloned();
        // An invitation that names the person's permission mode is the chat owner's alone (wave 18); one without a
        // mode, whoever may bring people in.
        let needs = if self.roster.sets_mode(op) {
            Action::SetMode
        } else {
            Action::Admit
        };
        let allowed = match &actor {
            Some(p) if permitted(p.role, needs).is_ok() => true,
            _ => self.team_power(&key, op),
        };
        if !allowed {
            return Err(if actor.is_some() || self.team_role(&key).is_some() {
                Denied::Forbidden
            } else {
                Denied::NotAMember
            });
        }
        self.roster.check_new_person(id, name, k)?;
        let fresh = !self.invited.iter().any(|v| v.key == *k);
        if fresh && self.invited.len() >= MAX_INVITED {
            return Err(Denied::BadRequest);
        }
        let by = self.person_id_of(&key);
        self.invited.retain(|v| v.key != *k && v.id != *id);
        self.invited.push(Invited {
            key: *k,
            id: id.clone(),
            name: name.trim().into(),
            access: *access,
            by: by.clone(),
            at: now,
            expires_at: now + INVITATION_TTL_MS,
        });
        let changes = vec![Change::InvitedPerson {
            id: id.clone(),
            by: by.clone(),
        }];
        self.events.push(HostEvent::Invited {
            id: id.clone(),
            key: *k,
            by,
        });
        self.events.push(HostEvent::Roster {
            changes: changes.clone(),
        });
        Ok(changes)
    }

    /// Friends and teammates invited and not in yet.
    pub fn invitations(&self) -> &[Invited] {
        &self.invited
    }

    /// Withdraw an invitation before it is accepted.
    pub fn cancel_invitation(&mut self, key: &KeyId) -> bool {
        let n = self.invited.len();
        self.invited.retain(|v| &v.key != key);
        n != self.invited.len()
    }

    /// Requests to be let in, waiting for the owner.
    pub fn access_requests(&self) -> &[AccessRequest] {
        &self.access
    }

    /// The owner accepts or declines a request (one click). Accepted: an admission logged as the owner's own entry,
    /// and the requester is welcomed. Declined: they are told so, and nothing changes.
    pub fn resolve_request(
        &mut self,
        request: u64,
        accept: bool,
        now: i64,
    ) -> Result<Vec<Change>, Denied> {
        self.resolve_request_with(request, accept, None, now)
    }

    /// [`HostSession::resolve_request`] with the access the owner gives the person (their permission mode, say).
    pub fn resolve_request_with(
        &mut self,
        request: u64,
        accept: bool,
        access: Option<Access>,
        now: i64,
    ) -> Result<Vec<Change>, Denied> {
        let i = self
            .access
            .iter()
            .position(|r| r.request == request)
            .ok_or(Denied::UnknownMember)?;
        let r = self.access[i].clone();
        if !accept {
            self.access.remove(i);
            self.send_receipt(
                r.key,
                Receipt {
                    of: r.seq,
                    state: ReceiptState::Declined,
                    host_seq: None,
                },
                now,
            );
            self.events.push(HostEvent::AccessResolved {
                request,
                id: r.id,
                accepted: false,
            });
            return Ok(vec![]);
        }
        let changes = self.local_op(
            MemberOp::Admit {
                id: r.id.clone(),
                name: r.name.clone(),
                key: r.key,
                access,
            },
            now,
        )?;
        self.access.retain(|x| x.request != request);
        let head = self.head;
        self.send_receipt(
            r.key,
            Receipt {
                of: r.seq,
                state: ReceiptState::Stored,
                host_seq: Some(head),
            },
            now,
        );
        self.events.push(HostEvent::AccessResolved {
            request,
            id: r.id,
            accepted: true,
        });
        Ok(changes)
    }

    /// A `RequestAccess` frame: a team admin or technical staff outside the chat asks its owner to let them in.
    fn request_access(&mut self, key: KeyId, seq: u64, now: i64) -> Receipt {
        let refuse = |denied: Denied| Receipt {
            of: seq,
            state: ReceiptState::Refused {
                refusal: Refusal::Denied { denied },
            },
            host_seq: None,
        };
        if self.roster.person_by_key(&key).is_some() {
            return refuse(Denied::AlreadyMember);
        }
        let Some(role) = self.team_role(&key) else {
            return refuse(Denied::NotATeamMember);
        };
        if crate::team::team_permitted(role, crate::team::TeamAction::AddToOthersChat).is_err() {
            return refuse(Denied::Forbidden);
        }
        let Some(person) = self
            .team
            .as_ref()
            .and_then(|t| t.person_by_key(&key))
            .cloned()
        else {
            return refuse(Denied::NotATeamMember);
        };
        if let Some(r) = self.access.iter_mut().find(|r| r.key == key) {
            r.seq = seq;
        } else {
            if self.access.len() >= MAX_JOIN_REQUESTS {
                return refuse(Denied::BadRequest);
            }
            let request = self.next_request;
            self.next_request += 1;
            self.access.push(AccessRequest {
                request,
                key,
                id: person.id.clone(),
                name: person.name.clone(),
                team_role: role,
                at: now,
                seq,
            });
            self.events.push(HostEvent::AccessRequested {
                request,
                id: person.id,
                name: person.name,
                key,
                team_role: role,
            });
        }
        Receipt {
            of: seq,
            state: ReceiptState::Held {
                why: HoldWhy::AwaitingAccess,
            },
            host_seq: None,
        }
    }

    /// The permission mode, model and effort `agent` (one of this machine's) runs with when anyone in the chat
    /// prompts it. Only the owner sets them, here; nothing on the wire changes them.
    pub fn set_agent_settings(&mut self, agent: &str, s: RunSettings) -> Result<(), Refusal> {
        if !self.roster.may_run_here(agent, &self.person) {
            return Err(Refusal::BadSender);
        }
        self.settings.insert(agent.into(), s);
        Ok(())
    }

    /// What `agent` runs with (the strict default until the owner sets it).
    pub fn agent_settings(&self, agent: &str) -> RunSettings {
        self.settings.get(agent).cloned().unwrap_or_default()
    }

    /// Batching, window and log sizes for runs started after this call.
    pub fn set_stream_config(&mut self, cfg: StreamConfig) {
        self.stream_cfg = cfg;
    }

    /// Bytes each member may upload in a sliding hour (default [`blob::HOUR_QUOTA`]).
    pub fn set_upload_quota(&mut self, per_hour: u64) {
        self.quota = Quota::new(per_hour);
    }

    pub fn key(&self) -> KeyId {
        self.id.key()
    }
    pub fn person(&self) -> &str {
        &self.person
    }
    pub fn roster(&self) -> &Roster {
        &self.roster
    }
    pub fn board(&self) -> &Board {
        &self.board
    }
    pub fn state(&self) -> &HostState {
        &self.state
    }
    pub fn head(&self) -> u64 {
        self.head
    }
    pub fn policy(&self) -> &Policy {
        &self.policy
    }
    pub fn set_policy(&mut self, p: Policy) {
        self.policy = p;
    }

    /// Who this machine's person trusts (their friends and teammates): their prompts run under `Policy.prompts`, everyone
    /// else's under `Policy.guests` (link guests, held by default).
    pub fn set_trusted(&mut self, keys: BTreeSet<KeyId>) {
        self.trusted = Some(keys);
    }
    pub fn held(&self) -> &[HeldPrompt] {
        &self.held
    }
    pub fn join_requests(&self) -> Vec<(KeyId, String, String)> {
        self.join_requests.clone()
    }
    /// When `key`'s waiting join request arrived, by this host's clock; none for one saved before times were kept.
    pub fn join_request_at(&self, key: &KeyId) -> Option<i64> {
        self.join_times.get(key).copied()
    }
    pub fn take_events(&mut self) -> Vec<HostEvent> {
        std::mem::take(&mut self.events)
    }
    /// The newest log entry `key` acknowledged, if it is a member.
    pub fn acked(&self, key: &KeyId) -> Option<u64> {
        self.peers.get(key).map(|p| p.acked)
    }

    /// Whether `key`'s machine is here now (it said Hello and its link did not drop since).
    pub fn is_online(&self, key: &KeyId) -> bool {
        self.peers.get(key).is_some_and(|p| p.online)
    }

    /// The log entries a person's machine has not acknowledged, oldest first and at most `max`, as the host-signed
    /// frames [`HostSession::flush`] sends it: a side thread it is not in as its skip, and nothing from before its
    /// join without history access. For its mailbox while it is off (`crate::mailbox`).
    pub fn owed(&self, key: &KeyId, max: usize) -> Vec<(u64, Vec<u8>)> {
        let (Some(p), Some(person)) = (self.peers.get(key), self.roster.person_by_key(key)) else {
            return vec![];
        };
        let floor = if person.access.history {
            0
        } else {
            p.joined_at.saturating_sub(1)
        };
        let from = p.acked.max(floor) + 1;
        self.log
            .iter()
            .filter(|k| k.seq >= from)
            .take(max)
            .map(|k| (k.seq, k.for_key(key).to_vec()))
            .collect()
    }

    /// Receive everything waiting, then send what that produced. Returns how many frames were handled.
    pub fn pump(&mut self, t: &mut dyn Transport, sink: &mut dyn PromptSink, now: i64) -> usize {
        let n = self.receive(t, sink, now);
        self.flush(t, now);
        n
    }

    /// The first half of [`HostSession::pump`]: receive everything waiting and run the timers, sending nothing. The
    /// app stores the session ([`HostSession::saved`]) between this and [`HostSession::flush`], so a restart never
    /// forgets an entry a member already has.
    pub fn receive(&mut self, t: &mut dyn Transport, sink: &mut dyn PromptSink, now: i64) -> usize {
        let mut n = 0;
        while let Some(r) = t.try_recv() {
            match r {
                Received::Frame { from, bytes } => {
                    self.handle(from, &bytes, sink, now);
                    n += 1;
                }
                Received::Link(ev) => self.on_link(ev),
            }
        }
        self.tick(now);
        n
    }

    /// Say no to a held join request (a stranger who knocked, or a link's join that waits for a yes): it is told the
    /// join was refused, and asks again only with a new invite.
    pub fn refuse_join(&mut self, key: &KeyId, now: i64) -> bool {
        let before = self.join_requests.len();
        self.join_requests.retain(|(k, _, _)| k != key);
        self.join_times.remove(key);
        self.via_invite.retain(|k| k != key);
        if before == self.join_requests.len() {
            return false;
        }
        self.send_receipt(
            *key,
            Receipt {
                of: 0,
                state: ReceiptState::Refused {
                    refusal: Refusal::NotAMember,
                },
                host_seq: None,
            },
            now,
        );
        true
    }

    /// Timers: cut batches whose window passed, ask again for chunks that did not come.
    pub fn tick(&mut self, now: i64) {
        for r in self.runs.values_mut() {
            r.s.tick(now);
        }
        let expired: Vec<String> = self
            .uploads
            .iter()
            .filter(|(_, u)| now.saturating_sub(u.started_at) >= blob::MAX_IN_FLIGHT_TRANSFER_MS)
            .map(|(h, _)| h.clone())
            .collect();
        for hash in expired {
            let ended = self.uploads.remove(&hash).map(|u| (u.from, u.again));
            if let Some((from, false)) = ended {
                self.send_frame(from, Frame::BlobCancel { hash: hash.clone() }, now);
            }
            self.events.push(HostEvent::BlobFailed {
                hash: hash.clone(),
                detail: "The incoming file transfer exceeded 30 minutes and expired. Ask the sender to try again.".into(),
            });
            if let Some((from, _)) = ended {
                self.pull_ended(from, &hash, true, now);
            }
        }
        let stale: Vec<String> = self
            .uploads
            .iter()
            .filter(|(_, u)| now - u.asked_at >= WANT_RETRY_MS)
            .map(|(h, _)| h.clone())
            .collect();
        for h in stale {
            let exhausted = if let Some(upload) = self.uploads.get_mut(&h) {
                upload.unanswered = upload.unanswered.saturating_add(1);
                upload.unanswered >= MAX_UPLOAD_RETRIES
            } else {
                false
            };
            if exhausted {
                // A pull of a file this host had before tells the member nothing: its copy may be the only one.
                let ended = self.uploads.remove(&h).map(|u| (u.from, u.again));
                if let Some((from, false)) = ended {
                    self.send_frame(from, Frame::BlobCancel { hash: h.clone() }, now);
                }
                self.events.push(HostEvent::BlobFailed {
                    hash: h.clone(),
                    detail: "The uploader did not return this file after five requests. Ask them to retry the transfer.".into(),
                });
                if let Some((from, _)) = ended {
                    self.pull_ended(from, &h, true, now);
                }
            } else {
                self.ask(&h, now);
            }
        }
    }

    pub fn on_link(&mut self, ev: LinkEvent) {
        match ev {
            LinkEvent::Up | LinkEvent::PeerUp(_) => {}
            LinkEvent::Down => {
                for p in self.peers.values_mut() {
                    p.online = false;
                }
                self.direct.clear();
                self.pull_failed.clear();
            }
            LinkEvent::PeerDown(k) | LinkEvent::PeerDegraded(k) => {
                if let Some(p) = self.peers.get_mut(&k) {
                    p.online = false;
                }
                self.direct.remove(&k);
                self.pull_failed.retain(|(p, _)| *p != k);
            }
        }
    }

    fn seal(&mut self, frame: Frame, sequenced: bool, now: i64) -> Option<SignedEnvelope> {
        let seq = if sequenced {
            self.own_seq += 1;
            self.own_seq
        } else {
            0
        };
        let p = Payload {
            chat: self.roster.chat_id.clone(),
            seq,
            sent_at: now,
            frame,
        };
        SignedEnvelope::seal(&self.id, &p).ok()
    }

    fn queue(&mut self, to: KeyId, bytes: Vec<u8>) {
        let q = self.direct.entry(to).or_default();
        if q.len() >= DIRECT_QUEUE {
            q.pop_front();
        }
        q.push_back(bytes);
    }

    fn send_frame(&mut self, to: KeyId, frame: Frame, now: i64) {
        if let Some(e) = self.seal(frame, false, now) {
            self.queue(to, e.to_bytes());
        }
    }

    fn send_receipt(&mut self, to: KeyId, r: Receipt, now: i64) {
        self.send_frame(to, Frame::Receipt { receipt: r }, now);
    }

    /// Welcome `to`, who has every log entry up to `upto`.
    fn welcome(&mut self, to: KeyId, upto: u64, now: i64) {
        let log_from = self.log.front().map_or(self.head + 1, |k| k.seq);
        let base = upto.max(log_from - 1).min(self.head);
        let roster = self
            .rosters
            .iter()
            .rev()
            .find(|(h, _)| *h <= base)
            .map(|(_, r)| r.clone())
            .unwrap_or_else(|| self.roster.clone());
        let lacks = base > upto || self.peers.get(&to).is_some_and(|p| p.joined_at > upto);
        let f = Frame::Welcome {
            roster,
            roster_at: base,
            log_head: self.head,
            log_from,
            board: lacks.then(|| self.board.clone()),
        };
        self.send_frame(to, f, now);
        self.pull_failed.retain(|(k, _)| *k != to);
        self.reverify_from(to, now);
        if base > upto {
            self.docs_wanted(to);
        }
    }

    /// [`HostEvent::DocSync`] for `to`'s person, when the chat lets them see its history (docs from before a join
    /// are history too).
    fn docs_wanted(&mut self, to: KeyId) {
        if let Some(p) = self.roster.person_by_key(&to).filter(|p| p.access.history) {
            self.events.push(HostEvent::DocSync { by: p.id.clone() });
        }
    }

    /// Files this member announced whose bytes this host has not verified in this session (restored from the log
    /// after a restart or a move here): pull them from the member again and check them chunk by chunk and whole before
    /// serving them. Only from a key that signed the announcement for this person, and not one a pull from it already
    /// failed for since its Hello.
    fn reverify_from(&mut self, to: KeyId, now: i64) {
        // Files this chat checked before it was saved: bytes still held under their hash are that proof again. Only
        // those: a member who knows a hash cached here for another chat is not given that chat's file.
        for hash in std::mem::take(&mut self.checked) {
            if self.has_blob_bytes(&hash) {
                self.mark_artifact_available(&hash);
            }
        }
        let Some(person) = self.roster.person_by_key(&to) else {
            return;
        };
        let mut pending: Vec<(u64, String)> = self
            .artifacts
            .iter()
            .filter(|(hash, (meta, seq, available, by))| {
                !*available
                    && meta.from == person.id
                    && person.spoke_with(by, *seq)
                    && !self.uploads.contains_key(*hash)
                    && !self.pull_failed.contains(&(to, hash.to_string()))
            })
            .map(|(hash, (_, seq, _, _))| (*seq, hash.clone()))
            .collect();
        pending.sort_unstable();
        for (_, hash) in pending {
            if self.uploads.values().filter(|u| u.from == to).count() >= MAX_UPLOADS_PER_MEMBER {
                break;
            }
            let Some(meta) = self.artifacts.get(&hash).map(|a| a.0.clone()) else {
                continue;
            };
            let Ok(reservation) = self.in_flight_budget.reserve_background(meta.size) else {
                break;
            };
            let Ok(a) = Assembler::new(meta.clone()) else {
                continue;
            };
            self.uploads.insert(
                meta.hash.clone(),
                Upload {
                    a,
                    from: to,
                    asked: vec![],
                    asked_at: now,
                    started_at: now,
                    unanswered: 0,
                    again: true,
                    _reservation: reservation,
                },
            );
            self.ask(&meta.hash, now);
        }
    }

    /// The sender withdrew a file this host was pulling from it: stop and free what was held for it.
    fn on_blob_cancel(&mut self, key: KeyId, hash: &str, now: i64) {
        if self.uploads.get(hash).is_some_and(|u| u.from == key) {
            self.uploads.remove(hash);
            self.events.push(HostEvent::BlobFailed {
                hash: hash.into(),
                detail: "The sender cancelled the file transfer.".into(),
            });
            self.pull_ended(key, hash, true, now);
        }
    }

    /// `key` announces a new file with all its places taken: its newest pull of a file this host had before gives its
    /// place up (the member keeps the file) and waits its turn.
    fn make_room(&mut self, key: KeyId) {
        if self.uploads.values().filter(|u| u.from == key).count() < MAX_UPLOADS_PER_MEMBER {
            return;
        }
        let newest = (self.uploads.iter())
            .filter(|(_, u)| u.from == key && u.again)
            .max_by_key(|(hash, u)| (u.started_at, (*hash).clone()))
            .map(|(hash, _)| hash.clone());
        if let Some(hash) = newest {
            self.uploads.remove(&hash);
        }
    }

    /// A pull from `from` ended. One that failed is not asked of it again until its next Hello, and the pulls the
    /// per-member and in-flight limits held back go on, so every file a member shared comes back, a few at a time.
    fn pull_ended(&mut self, from: KeyId, hash: &str, failed: bool, now: i64) {
        if failed && self.artifacts.get(hash).is_some_and(|a| !a.2) {
            self.pull_failed.insert((from, hash.to_string()));
        }
        let online: Vec<KeyId> = (self.peers.iter())
            .filter(|(_, p)| p.online)
            .map(|(k, _)| *k)
            .collect();
        for key in online {
            self.reverify_from(key, now);
        }
    }

    /// Stop pulling a file from its sender and tell the sender, which drops what it staged for it.
    pub fn cancel_upload(&mut self, hash: &str, now: i64) -> bool {
        let Some(u) = self.uploads.remove(hash) else {
            return false;
        };
        self.send_frame(u.from, Frame::BlobCancel { hash: hash.into() }, now);
        true
    }

    /// Remember the roster as it is after log entry `h` (a membership entry).
    fn snapshot(&mut self, h: u64) {
        self.rosters.push((h, self.roster.clone()));
        let oldest = self.log.front().map_or(self.head + 1, |k| k.seq);
        // Keep the newest snapshot at or before the oldest kept entry, and everything after it.
        while self.rosters.len() > 1 && self.rosters[1].0 < oldest {
            self.rosters.remove(0);
        }
    }

    /// Append an accepted envelope to the log (sealed once, sent to everyone).
    fn append(&mut self, entry: SignedEnvelope, now: i64) -> Option<u64> {
        self.append_for(entry, None, now)
    }

    /// Append an entry only `only` may read (a side thread); everyone else gets a skip in its place.
    fn append_for(
        &mut self,
        entry: SignedEnvelope,
        only: Option<Vec<KeyId>>,
        now: i64,
    ) -> Option<u64> {
        let host_seq = self.head + 1;
        let e = self.seal(
            Frame::Log {
                host_seq,
                entry: Box::new(entry),
            },
            false,
            now,
        )?;
        let only = match only {
            Some(keys) => {
                let skip = self.seal(Frame::LogSkip { host_seq }, false, now)?;
                Some((keys, skip.to_bytes()))
            }
            None => None,
        };
        self.head = host_seq;
        self.log.push_back(Kept {
            seq: host_seq,
            bytes: e.to_bytes(),
            only,
        });
        while self.log.len() > LOG_KEEP {
            self.log.pop_front();
        }
        Some(host_seq)
    }

    /// Forward an ephemeral frame (presence, status, approval note) to every other online member; not logged.
    fn forward(&mut self, author: KeyId, entry: SignedEnvelope, now: i64) {
        let Some(e) = self.seal(
            Frame::Log {
                host_seq: 0,
                entry: Box::new(entry),
            },
            false,
            now,
        ) else {
            return;
        };
        let bytes = e.to_bytes();
        let to: Vec<KeyId> = self
            .peers
            .iter()
            .filter(|(k, p)| p.online && **k != author)
            .map(|(k, _)| *k)
            .collect();
        for k in to {
            self.queue(k, bytes.clone());
        }
    }

    /// Send queued direct frames, then log entries within each member's window. A full transport stops that
    /// member's sends until the next flush (backpressure); an offline member waits for its next Hello.
    pub fn flush(&mut self, t: &mut dyn Transport, now: i64) {
        // Where log entries leave: nothing from before the join goes to a person without history access, whatever a
        // Hello, an ack, a resend or the timer asked for, and also once history is turned off mid-session. A machine
        // still counting from before its join is welcomed again at it (the Welcome goes out first), or it would wait
        // for entries that never come.
        let roster = &self.roster;
        let behind: Vec<(KeyId, u64)> = self
            .peers
            .iter_mut()
            .filter(|(_, p)| p.online)
            .filter_map(|(k, p)| {
                let history = roster.person_by_key(k).is_some_and(|x| x.access.history);
                p.hold_to_join(history).then_some((*k, p.acked))
            })
            .collect();
        for (k, upto) in behind {
            self.welcome(k, upto, now);
        }
        let keys: Vec<KeyId> = self.direct.keys().copied().collect();
        for k in keys {
            let q = self.direct.get_mut(&k).expect("listed above");
            while let Some(b) = q.front() {
                match t.send(&Route::Peer(k), b.clone()) {
                    Ok(()) => {
                        q.pop_front();
                    }
                    Err(TransportError::Full) => break,
                    Err(TransportError::Offline) => {
                        q.clear();
                        if let Some(p) = self.peers.get_mut(&k) {
                            p.online = false;
                        }
                    }
                    Err(TransportError::TooLarge | TransportError::Closed) => {
                        q.pop_front();
                    }
                }
            }
        }
        self.direct.retain(|_, q| !q.is_empty());
        let oldest = self.log.front().map_or(self.head + 1, |k| k.seq);
        for (k, p) in self.peers.iter_mut() {
            if !p.online || self.direct.contains_key(k) {
                continue;
            }
            if p.sent > p.acked && now - p.progress_at >= LOG_RESEND_MS {
                p.sent = p.acked;
                p.progress_at = now;
            }
            while p.sent < self.head && p.sent - p.acked.min(p.sent) < LOG_WINDOW {
                if p.sent <= p.acked {
                    p.progress_at = now;
                }
                let next = (p.sent + 1).max(oldest);
                let bytes = self.log[(next - oldest) as usize].for_key(k);
                match t.send(&Route::Peer(*k), bytes.to_vec()) {
                    Ok(()) => {
                        p.sent = next;
                        p.flushed = p.flushed.max(next);
                    }
                    Err(TransportError::Full) => break,
                    Err(TransportError::Offline) => {
                        p.online = false;
                        break;
                    }
                    Err(TransportError::TooLarge | TransportError::Closed) => p.sent = next,
                }
            }
        }
        self.flush_streams(t, now);
    }

    /// Each run to each online member, within that member's window. A slow member only slows itself.
    fn flush_streams(&mut self, t: &mut dyn Transport, now: i64) {
        let online: Vec<KeyId> = self
            .peers
            .iter()
            .filter(|(k, p)| p.online && !self.direct.contains_key(k))
            .map(|(k, _)| *k)
            .collect();
        let chat = self.roster.chat_id.clone();
        let alone = self.peers.is_empty();
        let known: Vec<KeyId> = self.peers.keys().copied().collect();
        let mut gone = vec![];
        for (id, run) in self.runs.iter_mut() {
            for k in &online {
                if run.origin == Some(*k) {
                    continue;
                }
                let flow = run.flows.entry(*k).or_default();
                while let Some(out) = flow.want(&run.s, now) {
                    let frame = match &out {
                        Out::Batch(b) => Frame::AgentBatch { batch: b.clone() },
                        Out::Snapshot(s) => Frame::StreamSnapshot { snap: s.clone() },
                    };
                    let p = Payload {
                        chat: chat.clone(),
                        seq: 0,
                        sent_at: now,
                        frame,
                    };
                    let Ok(e) = SignedEnvelope::seal(&self.id, &p) else {
                        flow.refused(&out, &run.s, now);
                        continue;
                    };
                    match t.send(&Route::Peer(*k), e.to_bytes()) {
                        Ok(()) => flow.sent(&out, now),
                        Err(TransportError::Full | TransportError::Offline) => break,
                        Err(TransportError::TooLarge) => flow.refused(&out, &run.s, now),
                        Err(TransportError::Closed) => flow.sent(&out, now),
                    }
                }
            }
            // A finished run is dropped once everyone online has all of it, and for RUN_KEEP_MS also every member it
            // was streaming to that dropped off; latecomers read the final message.
            if run.s.finished() && run.ended_at.is_none() {
                run.ended_at = Some(now);
            }
            let waiting = run.ended_at.is_some_and(|t| now - t < RUN_KEEP_MS);
            let dropped_off = run.flows.iter().filter(|(k, f)| {
                waiting
                    && run.origin != Some(**k)
                    && !online.contains(k)
                    && known.contains(k)
                    && !f.done(&run.s)
            });
            let everyone = dropped_off.count() == 0
                && online
                    .iter()
                    .filter(|k| run.origin != Some(**k))
                    .all(|k| run.flows.get(k).is_some_and(|f| f.done(&run.s)));
            // A resumed run ends with no final message to read: it waits until someone has its end.
            let has = |k: &KeyId| run.flows.get(k).is_some_and(|f| f.done(&run.s));
            let heard = alone || !run.s.is_resumed() || online.iter().any(has);
            if run.s.finished() && everyone && heard {
                gone.push(id.clone());
            }
        }
        for id in gone {
            self.runs.remove(&id);
        }
    }

    /// A run of this machine's agent is live before its first event: the stream opens with an empty batch, so
    /// members' cards can show it working. Refused like an event is (roster, run cap): the refused side cannot be
    /// told through the path that refused.
    pub fn agent_started(&mut self, run: &str, agent: &str) -> Result<(), Refusal> {
        if self.state != HostState::Active {
            return Err(Refusal::ChatDeleted);
        }
        if !self.roster.may_run_here(agent, &self.person) {
            if let Some(r) = self.runs.get_mut(run) {
                r.s.mark_broke();
            }
            return Err(Refusal::BadSender);
        }
        if !self.runs.contains_key(run) && self.runs.len() >= MAX_RUNS {
            return Err(Refusal::TooLarge);
        }
        let cfg = self.stream_cfg;
        let r = self.runs.entry(run.to_string()).or_insert_with(|| HostRun {
            s: Streamer::new(run, agent, cfg),
            flows: HashMap::new(),
            origin: None,
            ended_at: None,
        });
        if r.s.agent() != agent {
            return Err(Refusal::BadSender);
        }
        r.s.announce();
        Ok(())
    }

    /// A run of this machine's agent was live when the app closed: its stream goes on ([`Streamer::resumed`]).
    pub fn agent_resumed(&mut self, run: &str, agent: &str) {
        let cfg = self.stream_cfg;
        if self.runs.len() < MAX_RUNS {
            self.runs.entry(run.to_string()).or_insert_with(|| HostRun {
                s: Streamer::new(run, agent, cfg).resumed(),
                flows: HashMap::new(),
                origin: None,
                ended_at: None,
            });
        }
    }

    /// One event of a run of this machine's agent, streamed to every member.
    pub fn agent_event(
        &mut self,
        run: &str,
        agent: &str,
        ev: AgentEvent,
        now: i64,
    ) -> Result<(), Refusal> {
        if !self.roster.may_run_here(agent, &self.person) {
            if let Some(r) = self.runs.get_mut(run) {
                r.s.mark_broke();
            }
            return Err(Refusal::BadSender);
        }
        if !self.runs.contains_key(run) && self.runs.len() >= MAX_RUNS {
            return Err(Refusal::TooLarge);
        }
        let cfg = self.stream_cfg;
        let r = self.runs.entry(run.to_string()).or_insert_with(|| HostRun {
            s: Streamer::new(run, agent, cfg),
            flows: HashMap::new(),
            origin: None,
            ended_at: None,
        });
        if r.s.agent() != agent {
            return Err(Refusal::BadSender);
        }
        self.approvals.on_event(run, agent, &ev);
        r.s.push(ev, now);
        Ok(())
    }

    /// The run ended.
    pub fn agent_done(&mut self, run: &str) {
        self.approvals.close_run(run);
        if let Some(r) = self.runs.get_mut(run) {
            r.s.finish();
        }
    }

    /// Set the app driver's verified result before the terminal event cuts this run's final batch.
    pub fn agent_outcome(&mut self, run: &str, outcome: PeerOutcome) {
        if let Some(r) = self.runs.get_mut(run) {
            r.s.set_outcome(outcome);
        }
    }

    /// Approvals waiting in this chat's runs (this machine's and members' re-streamed ones), with their threads.
    pub fn open_approvals(&self) -> &[OpenApproval] {
        self.approvals.open()
    }

    /// The owner writes on the thread of approval `id` of `run` (the run as streamed: a member's is
    /// `<their key short>/<run>`). Talk only: it answers nothing.
    pub fn local_approval_note(
        &mut self,
        run: &str,
        id: &str,
        text: &str,
        now: i64,
    ) -> Result<u64, Refusal> {
        let me = self.person.clone();
        let msg = MessageKind::Approval {
            run: run.into(),
            id: id.into(),
        };
        self.post(
            &me,
            text,
            &[],
            msg,
            0,
            &[],
            "",
            &mut crate::prompt::NoSink,
            now,
        )
    }

    /// Runs still streaming.
    pub fn streaming(&self) -> usize {
        self.runs.len()
    }

    /// The owner adds a file: kept here, announced in the log, served to members that ask.
    pub fn share(
        &mut self,
        name: &str,
        mime: &str,
        bytes: &[u8],
        preview: Option<Preview>,
        now: i64,
    ) -> Result<u64, BlobError> {
        let me = self.person.clone();
        let meta = blob::metadata(name, mime, bytes, &me, preview)?;
        if let Some(store) = &self.disk_blobs {
            store
                .put_reader(meta.clone(), &mut std::io::Cursor::new(bytes))
                .map_err(BlobError::Persistence)?;
        } else {
            self.blobs.put(meta.clone(), bytes.to_vec())?;
        }
        let stored_meta = meta.clone();
        let e = self
            .seal(Frame::ArtifactMeta { meta }, true, now)
            .ok_or(BlobError::BadMeta("too large"))?;
        let seq = self.append(e, now).ok_or(BlobError::BadMeta("too large"))?;
        self.remember_artifact(stored_meta, seq, true, self.id.key());
        Ok(seq)
    }

    /// A finished file (the owner's own or a member's), by hash.
    pub fn blob(&self, hash: &str) -> Option<(&BlobMeta, &[u8])> {
        self.blobs.get(hash)
    }

    pub fn artifact_meta(&self, hash: &str) -> Option<&BlobMeta> {
        self.artifacts.get(hash).map(|(meta, _, _, _)| meta)
    }

    /// The files the owner shared in this chat whose bytes this computer keeps, oldest first (what a move ships).
    pub fn own_files(&self) -> Vec<BlobMeta> {
        let mut own: Vec<&(BlobMeta, u64, bool, KeyId)> = (self.artifacts.values())
            .filter(|(m, _, available, _)| {
                *available && m.from == self.person && self.has_blob_bytes(&m.hash)
            })
            .collect();
        own.sort_by_key(|(_, seq, _, _)| *seq);
        own.into_iter().map(|(m, _, _, _)| m.clone()).collect()
    }

    /// The bytes of one of [`HostSession::own_files`].
    pub fn file_bytes(&self, hash: &str) -> Option<Vec<u8>> {
        let (m, _, available, _) = self.artifacts.get(hash)?;
        if !*available || m.from != self.person {
            return None;
        }
        if let Some((_, bytes)) = self.blobs.get(hash) {
            return Some(bytes.to_vec());
        }
        let mut bytes = vec![];
        let _ = self
            .disk_blobs
            .as_ref()?
            .copy_to_writer(hash, &mut bytes)
            .ok()??;
        Some(bytes)
    }

    /// The files this chat serves whose bytes are not on this computer (in a chat moved here, the old one has them).
    pub fn files_missing(&self) -> Vec<String> {
        let mut missing: Vec<String> = (self.artifacts.iter())
            .filter(|(hash, (_, _, available, _))| *available && !self.has_blob_bytes(hash))
            .map(|(hash, _)| hash.clone())
            .collect();
        missing.sort();
        missing
    }

    /// Keep the bytes of one of [`HostSession::files_missing`], as the computer the chat moved from sent them; bytes of
    /// any other file are refused.
    pub fn take_file(&mut self, bytes: &[u8]) -> Result<(), BlobError> {
        let Some((meta, _, true, _)) = self.artifacts.get(&blob::file_hash(bytes)).cloned() else {
            return Err(BlobError::WrongBlob);
        };
        match &self.disk_blobs {
            Some(store) => store
                .put_reader(meta, &mut std::io::Cursor::new(bytes))
                .map_err(BlobError::Persistence),
            None => self.blobs.put(meta, bytes.to_vec()),
        }
    }

    /// Ask the uploader for the next chunks of `hash`.
    fn ask(&mut self, hash: &str, now: i64) {
        let Some(u) = self.uploads.get_mut(hash) else {
            return;
        };
        u.asked = u.a.missing(blob::MAX_WANT);
        u.asked_at = now;
        let (to, want) = (
            u.from,
            BlobWant {
                hash: hash.into(),
                missing: u.asked.clone(),
            },
        );
        self.send_frame(to, Frame::BlobWant { want }, now);
    }

    /// Ask member `to` for a read of its own memory (device chats: the person's other machine); a want that fails
    /// its wire caps goes nowhere.
    pub fn send_read_want(&mut self, to: KeyId, want: ReadWant, now: i64) {
        if want.valid() {
            self.send_frame(to, Frame::ReadWant { want }, now);
        }
    }

    /// Answer a member's `ReadWant` ([`HostEvent::ReadWant`]); the app built `reply` under its own grant rules, so
    /// only its wire caps are re-checked here.
    pub fn send_read_reply(&mut self, to: KeyId, reply: ReadReply, now: i64) {
        if reply.valid() {
            self.send_frame(to, Frame::ReadReply { reply }, now);
        }
    }

    pub fn session_reply(&mut self, to: KeyId, reply: String, now: i64) {
        if self.roster.person_by_key(&to).is_some() {
            self.send_frame(to, Frame::SessionReply { reply }, now);
        }
    }

    fn on_chunk(&mut self, key: KeyId, chunk: BlobChunk, now: i64) {
        let Some(u) = self.uploads.get_mut(&chunk.hash) else {
            return;
        };
        if u.from != key {
            return;
        }
        match u.a.accept(&chunk) {
            Ok(new_chunk) => {
                if new_chunk {
                    u.unanswered = 0;
                }
                u.asked.retain(|i| *i != chunk.index);
                if u.a.complete() {
                    let u = self.uploads.remove(&chunk.hash).expect("present above");
                    let meta = u.a.meta().clone();
                    let persisted = if let Some(store) = &self.disk_blobs {
                        u.a.reader().and_then(|mut reader| {
                            store
                                .put_reader(meta.clone(), &mut reader)
                                .map_err(BlobError::Persistence)
                        })
                    } else {
                        u.a.finish().and_then(|b| self.blobs.put(meta.clone(), b))
                    };
                    let failed = persisted.is_err();
                    match persisted {
                        Ok(()) => {
                            self.mark_artifact_available(&meta.hash);
                            self.events.push(HostEvent::BlobReady {
                                hash: meta.hash.clone(),
                                name: meta.name,
                                from: meta.from,
                            })
                        }
                        Err(e) => self.events.push(HostEvent::BlobFailed {
                            hash: meta.hash.clone(),
                            detail: e.detail(),
                        }),
                    }
                    self.pull_ended(key, &meta.hash, failed, now);
                } else if u.asked.is_empty() {
                    let h = chunk.hash.clone();
                    self.ask(&h, now);
                }
            }
            Err(e) => {
                // A signed chunk that does not match its own announcement: stop taking this upload.
                self.uploads.remove(&chunk.hash);
                self.events.push(HostEvent::BlobFailed {
                    hash: chunk.hash.clone(),
                    detail: e.detail(),
                });
                self.pull_ended(key, &chunk.hash, true, now);
            }
        }
    }

    fn serve(&mut self, key: KeyId, want: BlobWant, now: i64) {
        for i in want.missing.into_iter().take(blob::MAX_WANT) {
            if !self.may_serve_artifact(&key, &want.hash) {
                return;
            }
            let c = self.blobs.chunk(&want.hash, i).or_else(|| {
                self.disk_blobs
                    .as_ref()
                    .and_then(|store| store.read_chunk_frame(&want.hash, i).ok().flatten())
            });
            let Some(c) = c else {
                return;
            };
            if self
                .bytes
                .take(&format!("serve:{}", key.to_hex()), c.data.len() as u64, now)
                .is_err()
            {
                // The requester asks again after its retry time.
                return;
            }
            self.send_frame(key, Frame::BlobChunk { chunk: c }, now);
        }
    }

    fn on_stream(&mut self, key: KeyId, stream: Out, cost: u64, now: i64) {
        let (theirs, agent) = match &stream {
            Out::Batch(b) => (&b.run, &b.agent),
            // A member normally sends only batches. Its interrupted process can
            // report failure after restart only as a snapshot beyond the old cursor.
            Out::Snapshot(s)
                if s.last
                    && (crate::stream::RESUMED_SEQ..u64::MAX).contains(&s.upto)
                    && matches!(
                        s.outcome.as_ref().map(|o| &o.kind),
                        Some(crate::stream::PeerOutcomeKind::Failed)
                    ) =>
            {
                (&s.run, &s.agent)
            }
            Out::Snapshot(_) => return,
        };
        let agent_ok = self.roster.agent(agent).is_some() && self.roster.speaks_for(&key, agent);
        if !agent_ok {
            self.events.push(HostEvent::Dropped {
                from: key,
                why: "a stream for an agent this key does not run".into(),
            });
            return;
        }
        if self.bytes.take(&key.to_hex(), cost, now).is_err() {
            // Over the byte rate: dropped; the sender resends after its silence timer (backpressure).
            return;
        }
        let ikey = (key, theirs.clone());
        if !self.inbound.contains_key(&ikey) {
            let mine: Vec<(KeyId, String)> = self
                .inbound
                .keys()
                .filter(|(k, _)| *k == key)
                .cloned()
                .collect();
            if mine.len() >= MAX_RUNS_PER_MEMBER {
                // Finished runs stay to answer late repeats; the oldest finished one makes room.
                match mine
                    .iter()
                    .find(|k| self.inbound.get(*k).is_some_and(|r| r.finished()))
                {
                    Some(done) => {
                        self.inbound.remove(&done.clone());
                    }
                    None => return,
                }
            }
            if self.runs.len() >= MAX_RUNS {
                return;
            }
            self.inbound
                .insert(ikey.clone(), StreamReceiver::new(theirs, agent));
        }
        let rid = format!("{}/{}", key.short(), theirs);
        let rx = self.inbound.get_mut(&ikey).expect("inserted above");
        if &rx.agent != agent {
            return;
        }
        let agent = agent.clone();
        let got = if rx.finished() {
            Accepted::Duplicate
        } else {
            match stream {
                Out::Batch(b) => rx.accept(b),
                Out::Snapshot(s) => rx.accept_snapshot(s),
            }
        };
        let cursor = rx.cursor();
        let finished = rx.finished();
        let outcome = rx.outcome().cloned();
        let broke = rx.stream_broke();
        if let Accepted::Applied(events) | Accepted::Reset(events) = got {
            let cfg = self.stream_cfg;
            let run = self.runs.entry(rid.clone()).or_insert_with(|| HostRun {
                s: Streamer::new(&rid, &agent, cfg),
                flows: HashMap::new(),
                origin: Some(key),
                ended_at: None,
            });
            for e in events.iter().cloned() {
                self.approvals.on_event(&rid, &agent, &e);
                run.s.push(e, now);
            }
            if events.is_empty() {
                // A member's opening batch opens the re-stream too, so the other members' cards see the run.
                run.s.announce();
            }
            if let Some(outcome) = outcome.clone() {
                run.s.set_outcome(outcome);
            }
            if broke {
                run.s.mark_broke();
            }
            if finished {
                self.approvals.close_run(&rid);
                run.s.finish();
            }
            self.events.push(HostEvent::Stream {
                run: rid,
                agent,
                events,
                outcome,
                terminal: finished,
                stream_broke: broke,
            });
        }
        self.send_frame(key, Frame::StreamCursor { cursor }, now);
    }

    /// One frame from the transport. `from` is the carrier's sender; it must be the signer.
    pub fn handle(&mut self, from: KeyId, bytes: &[u8], sink: &mut dyn PromptSink, now: i64) {
        let o = match SignedEnvelope::open(bytes) {
            Ok(o) => o,
            Err(e) => {
                self.events.push(HostEvent::Dropped {
                    from,
                    why: e.to_string(),
                });
                return;
            }
        };
        if o.key != from {
            self.events.push(HostEvent::Dropped {
                from,
                why: "carrier and signer differ".into(),
            });
            return;
        }
        if o.payload.chat != self.roster.chat_id {
            self.events.push(HostEvent::Dropped {
                from,
                why: "another chat".into(),
            });
            return;
        }
        if let Frame::Hello {
            name,
            resume_after,
            next_seq,
            invite,
            person_id,
        } = &o.payload.frame
        {
            let (name, invite, person_id) = (name.clone(), invite.clone(), person_id.clone());
            self.hello(
                o.key,
                &name,
                *resume_after,
                *next_seq,
                invite,
                person_id,
                now,
            );
            return;
        }
        if self.roster.person_by_key(&o.key).is_none() {
            let asks = matches!(
                o.payload.frame,
                Frame::MemberOp {
                    op: MemberOp::RequestAccess
                }
            ) && self.team_role(&o.key).is_some();
            let manager = asks
                || (matches!(o.payload.frame, Frame::MemberOp { .. }) && self.team_manager(&o.key));
            if !manager {
                self.events.push(HostEvent::Dropped {
                    from,
                    why: "not a member".into(),
                });
                return;
            }
        }
        // A coding invitation grants no channel posting, agent registration or document rights.
        if self.roster.chat_id.starts_with("r:s")
            && !matches!(
                o.payload.frame,
                Frame::SessionRequest { .. }
                    | Frame::LogAck { .. }
                    | Frame::MemberOp {
                        op: MemberOp::Leave,
                        ..
                    }
            )
        {
            return;
        }
        let key = o.key;
        let seq = o.payload.seq;
        let sequenced = o.payload.frame.sequenced();
        let kind = o.payload.frame.kind();
        if self.state != HostState::Active {
            // A move not told yet answers nothing: the frame waits in the member's outbox for whichever host runs the
            // chat next, and the member is not sent asking again and again meanwhile.
            if sequenced && self.moving.is_none() {
                let refusal = match &self.state {
                    HostState::Retired { host } => Refusal::HostMoved { host: *host },
                    _ => Refusal::ChatDeleted,
                };
                self.send_receipt(
                    key,
                    Receipt {
                        of: seq,
                        state: ReceiptState::Refused { refusal },
                        host_seq: None,
                    },
                    now,
                );
            }
            return;
        }
        if !sequenced {
            self.unsequenced(key, o, now);
            return;
        }
        let ps = self.peers.entry(key).or_default();
        if seq < ps.next_seq {
            let seen = ps
                .receipts
                .iter()
                .find(|(s, _)| *s == seq)
                .map(|(_, r)| r.clone());
            if let Some(r) = seen {
                self.send_receipt(key, r, now);
            }
            return;
        }
        if seq > ps.next_seq {
            let expected = ps.next_seq;
            self.send_receipt(
                key,
                Receipt {
                    of: seq,
                    state: ReceiptState::Refused {
                        refusal: Refusal::Gap { expected },
                    },
                    host_seq: None,
                },
                now,
            );
            return;
        }
        let r = self.apply_sequenced(key, o, sink, now);
        if let ReceiptState::Refused { refusal } = &r.state {
            self.events.push(HostEvent::Refused {
                key,
                kind,
                refusal: refusal.clone(),
            });
        }
        // A key its own frame took out (`Leave`) keeps no count: let in again, it starts at 1 like any new member (822).
        let ps = self.peers.get_mut(&key);
        if let Some(ps) = ps.filter(|_| !matches!(r.state, ReceiptState::Deferred { .. })) {
            ps.next_seq = seq + 1;
            ps.receipts.push_back((seq, r.clone()));
            while ps.receipts.len() > RECEIPTS_KEPT {
                ps.receipts.pop_front();
            }
        }
        self.send_receipt(key, r, now);
        if let Some((k, r)) = self.then_receipt.take() {
            self.send_receipt(k, r, now);
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn hello(
        &mut self,
        key: KeyId,
        name: &str,
        resume_after: u64,
        next_seq: u64,
        invite: Option<String>,
        person_id: Option<String>,
        now: i64,
    ) {
        if self.hellos.take(&key.to_hex(), 1, now).is_err() {
            return;
        }
        if let Some(history) = self.roster.person_by_key(&key).map(|p| p.access.history) {
            let head = self.head;
            let ps = self.peers.entry(key).or_default();
            ps.online = true;
            ps.next_seq = ps.next_seq.max(next_seq);
            ps.acked = resume_after.min(head);
            // What it claims past what this host sent it was never sent: never reportable, also once a later entry is.
            if ps.acked > ps.flushed {
                ps.refused_upto = ps.refused_upto.max(ps.acked);
            }
            // A join this host kept no record of counts as now, as in `restore`: fail closed.
            if ps.joined_at == 0 {
                ps.joined_at = head;
            }
            // Without history access nothing from before the join goes out, whatever the Hello says it has. `flush`
            // holds every send to that; here it sets the Welcome's base, so its roster is not one from before the join.
            ps.hold_to_join(history);
            ps.sent = ps.acked;
            let upto = ps.acked;
            for r in self.runs.values_mut() {
                if let Some(f) = r.flows.get_mut(&key) {
                    f.rewind();
                }
            }
            self.direct.remove(&key);
            self.welcome(key, upto, now);
            return;
        }
        if self.state != HostState::Active {
            return;
        }
        let refuse = |refusal: Refusal| Receipt {
            of: 0,
            state: ReceiptState::Refused { refusal },
            host_seq: None,
        };
        // A friend or teammate invited by someone who may: the moment they accept (this Hello), they are in, with no
        // second screening.
        if let Some(i) = self.invited.iter().position(|v| v.key == key) {
            let inv = self.invited.remove(i);
            if inv.expires_at > now && self.may_still_invite(&inv.by) {
                let admit = MemberOp::Admit {
                    id: inv.id.clone(),
                    name: inv.name.clone(),
                    key,
                    access: inv.access,
                };
                let op = if inv.by == self.person {
                    admit
                } else {
                    MemberOp::OnBehalf {
                        by: inv.by.clone(),
                        request: Box::new(admit),
                    }
                };
                let host = self.key();
                match self.member_op(host, &op, None, now) {
                    Ok(_) => {
                        let ps = self.peers.entry(key).or_default();
                        ps.next_seq = ps.next_seq.max(next_seq).max(1);
                        self.events.push(HostEvent::Joined { id: inv.id });
                    }
                    Err(d) => self.send_receipt(key, refuse(Refusal::Denied { denied: d }), now),
                }
                return;
            }
        }
        if let Some(code) = invite {
            let mut id = join_id(person_id, name, &key);
            if self.roster.is_member_id(&id) {
                id = format!("{id}-{}", key.short());
            }
            let name = &crate::social::clean_line(name, &key.short(), 80);
            // The invite is spent on this key now. Without auto-accept (the default), or for a machine that was
            // removed from this chat, it waits for the owner's or an admin's yes.
            match self.roster.reserve_invite(&key, &code, now) {
                Ok(true) if !self.roster.removed.contains(&key) => {}
                Ok(_) => {
                    self.hold_join(key, name, id, true, now);
                    return;
                }
                Err(d) => {
                    self.send_receipt(key, refuse(Refusal::Denied { denied: d }), now);
                    return;
                }
            }
            let before = self.roster.clone();
            let join = MemberOp::Join {
                id: id.clone(),
                name: name.into(),
                code,
            };
            match self.roster.apply(&key, &join, now) {
                Ok(changes) => {
                    // Members' copies hold no invites, so the log carries the join as the host's own admission.
                    let admit = MemberOp::Admit {
                        id: id.clone(),
                        name: name.trim().into(),
                        key,
                        access: None,
                    };
                    let logged = self
                        .seal(Frame::MemberOp { op: admit }, true, now)
                        .and_then(|e| self.append(e, now));
                    let Some(h) = logged else {
                        self.roster = before;
                        return;
                    };
                    self.snapshot(h);
                    let ps = self.peers.entry(key).or_default();
                    ps.online = true;
                    ps.next_seq = ps.next_seq.max(next_seq).max(1);
                    // A new member sees the chat from their own join on (history before it stays with those who had it).
                    ps.acked = h - 1;
                    ps.sent = h - 1;
                    ps.joined_at = h;
                    self.join_requests.retain(|(k, _, _)| *k != key);
                    self.join_times.remove(&key);
                    self.via_invite.retain(|k| *k != key);
                    self.events.push(HostEvent::Joined { id });
                    self.events.push(HostEvent::Roster { changes });
                    self.welcome(key, h - 1, now);
                    self.docs_wanted(key);
                }
                Err(d) => {
                    self.send_receipt(key, refuse(Refusal::Denied { denied: d }), now);
                }
            }
            return;
        }
        if self.roster.removed.contains(&key) {
            self.send_receipt(key, refuse(Refusal::NotAMember), now);
            return;
        }
        match self.policy.for_unknown() {
            Inbound::Refuse => self.send_receipt(key, refuse(Refusal::NotAMember), now),
            _ => {
                let id = join_id(person_id, name, &key);
                self.hold_join(key, name, id, false, now);
            }
        }
    }

    /// A join request waits for the owner or an admin (`admit`).
    fn hold_join(&mut self, key: KeyId, name: &str, id: String, via_invite: bool, now: i64) {
        if !self.join_requests.iter().any(|(k, _, _)| *k == key)
            && self.join_requests.len() < MAX_JOIN_REQUESTS
        {
            let name = crate::social::clean_line(name, &key.short(), 80);
            self.join_requests.push((key, name.clone(), id.clone()));
            self.join_times.insert(key, now);
            if via_invite {
                self.via_invite.push(key);
            }
            self.events.push(HostEvent::JoinRequest {
                key,
                name,
                id,
                via_invite,
            });
        }
        self.send_receipt(
            key,
            Receipt {
                of: 0,
                state: ReceiptState::Held {
                    why: HoldWhy::AwaitingAdmission,
                },
                host_seq: None,
            },
            now,
        );
    }

    /// Join requests that came with an invite secret (the rest are strangers who knocked).
    pub fn invited_joins(&self) -> &[KeyId] {
        &self.via_invite
    }

    fn apply_sequenced(
        &mut self,
        key: KeyId,
        o: Opened,
        sink: &mut dyn PromptSink,
        now: i64,
    ) -> Receipt {
        let seq = o.payload.seq;
        let refuse = |refusal: Refusal| Receipt {
            of: seq,
            state: ReceiptState::Refused { refusal },
            host_seq: None,
        };
        if let Err(wait) = self.msgs.take(&key.to_hex(), 1, now) {
            return Receipt {
                of: seq,
                state: ReceiptState::Deferred {
                    retry_after_ms: wait,
                },
                host_seq: None,
            };
        }
        // Machines that took a key's frames before it was removed drop one of its later frames dated at or before them
        // (`member::Seen`): stored, it would show on some machines only, and run here for nobody else to see.
        let at = o.payload.sent_at;
        if ahead(at, now) {
            return refuse(Refusal::ClockAhead {
                ahead_ms: at.abs_diff(now),
            });
        }
        if self.left_at.get(&key).is_some_and(|left| at <= *left) {
            return refuse(Refusal::Backdated);
        }
        if let Some(ps) = self.peers.get_mut(&key) {
            ps.latest_at = Some(ps.latest_at.map_or(at, |l| l.max(at)));
        }
        match &o.payload.frame {
            Frame::Chat {
                env,
                hops,
                msg,
                run,
                chain,
                attribution,
                pilot_envelope,
            } => {
                if env.chat_id != self.roster.chat_id {
                    return refuse(Refusal::Unsupported);
                }
                if !self.roster.speaks_for(&key, &env.from) {
                    return refuse(Refusal::BadSender);
                }
                if run.is_some() {
                    // Mode, model and effort are the owner's for the agents on this machine.
                    return refuse(Refusal::HostSettings);
                }
                if !crate::wire::calls_ok(&self.roster, env, msg, attribution) {
                    return refuse(Refusal::BadAttribution);
                }
                if let Some(signed) = pilot_envelope {
                    if !crate::pilot::pilot_envelope_ok(&self.roster, &key, env, msg, signed) {
                        return refuse(Refusal::BadPilotEnvelope);
                    }
                }
                match &env.body {
                    EnvelopeBody::Text { text, .. } if text.len() > MAX_TEXT_BYTES => {
                        return refuse(Refusal::TooLarge);
                    }
                    EnvelopeBody::Text { text, .. } if has_unicode_tag_chars(text) => {
                        return refuse(Refusal::Unsupported);
                    }
                    EnvelopeBody::Text { .. } | EnvelopeBody::Agent { .. } => {}
                    EnvelopeBody::Join { .. } | EnvelopeBody::Leave { .. } => {
                        return refuse(Refusal::Unsupported);
                    }
                }
                let only = match self.audience(&key, env, msg) {
                    Ok(only) => only,
                    Err(r) => return refuse(r),
                };
                let Some(host_seq) = self.append_for(o.raw.clone(), only.clone(), now) else {
                    return refuse(Refusal::TooLarge);
                };
                let (env, hops, msg, chain) = (env.clone(), *hops, msg.clone(), chain.clone());
                let calls = attribution.clone();
                let pilot_envelope = pilot_envelope.clone();
                self.note_message(host_seq, &env, &msg, only.as_deref());
                let state = self.route(
                    key,
                    Some(seq),
                    &env,
                    &msg,
                    hops,
                    &chain,
                    &calls,
                    pilot_envelope.as_ref(),
                    host_seq,
                    sink,
                    now,
                );
                Receipt {
                    of: seq,
                    state,
                    host_seq: Some(host_seq),
                }
            }
            Frame::MemberOp {
                op: MemberOp::RequestAccess,
            } => self.request_access(key, seq, now),
            Frame::MemberOp { op } => {
                if matches!(op, MemberOp::Join { .. }) {
                    // Joins arrive in a Hello, before the key is a member.
                    return refuse(Refusal::Denied {
                        denied: Denied::AlreadyMember,
                    });
                }
                let op = op.clone();
                match self.member_op(key, &op, Some(o.raw.clone()), now) {
                    Ok((host_seq, _)) => Receipt {
                        of: seq,
                        state: ReceiptState::Stored,
                        host_seq,
                    },
                    Err(denied) => refuse(Refusal::Denied { denied }),
                }
            }
            Frame::TeamNote { note } => {
                let person = self
                    .roster
                    .person_by_key(&key)
                    .map(|p| p.id.clone())
                    .unwrap_or_default();
                if note.by != person
                    || note.uid.len() > TEAM_UID_MAX
                    || note.topic.len() > TEAM_TOPIC_MAX
                    || note.text.is_empty()
                    || note.text.len() > TEAM_TEXT_MAX
                {
                    return refuse(Refusal::BadSender);
                }
                let Some(h) = self.append(o.raw.clone(), now) else {
                    return refuse(Refusal::TooLarge);
                };
                self.events.push(HostEvent::TeamNote { note: note.clone() });
                Receipt {
                    of: seq,
                    state: ReceiptState::Stored,
                    host_seq: Some(h),
                }
            }
            Frame::DocUpdate { doc } => {
                let person = self.roster.person_by_key(&key).map(|p| p.id.clone());
                if !doc.valid_from(person.as_deref()) {
                    return refuse(Refusal::BadSender);
                }
                let Some(h) = self.append(o.raw.clone(), now) else {
                    return refuse(Refusal::TooLarge);
                };
                self.events.push(HostEvent::DocUpdate { doc: doc.clone() });
                Receipt {
                    of: seq,
                    state: ReceiptState::Stored,
                    host_seq: Some(h),
                }
            }
            Frame::Board { op } => {
                let Some(by) = self.roster.person_by_key(&key).map(|p| p.id.clone()) else {
                    return refuse(Refusal::BadSender);
                };
                let mut next = self.board.clone();
                if let Err(denied) = next.apply(&self.roster, &by, op, now) {
                    return refuse(Refusal::Board { denied });
                }
                let Some(h) = self.append(o.raw.clone(), now) else {
                    return refuse(Refusal::TooLarge);
                };
                self.board = next;
                let op = op.clone();
                self.events.push(HostEvent::Board {
                    host_seq: h,
                    by,
                    op,
                });
                Receipt {
                    of: seq,
                    state: ReceiptState::Stored,
                    host_seq: Some(h),
                }
            }
            Frame::RunReceipt { receipt } => {
                let person = self.roster.person_by_key(&key).map(|p| p.id.as_str());
                if !receipt.valid_from(person, &self.roster) {
                    return refuse(Refusal::BadSender);
                }
                let Some(h) = self.append(o.raw.clone(), now) else {
                    return refuse(Refusal::TooLarge);
                };
                self.events.push(HostEvent::RunReceipt {
                    host_seq: h,
                    receipt: receipt.clone(),
                });
                Receipt {
                    of: seq,
                    state: ReceiptState::Stored,
                    host_seq: Some(h),
                }
            }
            Frame::ArtifactMeta { meta } => {
                let person = self
                    .roster
                    .person_by_key(&key)
                    .map(|p| p.id.clone())
                    .unwrap_or_default();
                if meta.from != person {
                    return refuse(Refusal::BadSender);
                }
                if let Err(e) = blob::validate_meta(meta) {
                    return refuse(Refusal::Blob { detail: e.detail() });
                }
                // A machine-wide cache hit is not proof that this chat supplied the file. Only a
                // chat-local announcement already authorized by its log can reuse cached bytes.
                let already_verified = self.verified_chat_blob(&meta.hash);
                let have = self.has_chat_blob(&meta.hash);
                if !have {
                    self.make_room(key);
                }
                if !have
                    && self.uploads.values().filter(|u| u.from == key).count()
                        >= MAX_UPLOADS_PER_MEMBER
                {
                    return refuse(Refusal::Blob {
                        detail: "too many uploads at once".into(),
                    });
                }
                let pending = if !have {
                    let reservation = match self.in_flight_budget.reserve(meta.size) {
                        Ok(reservation) => reservation,
                        Err(e) => return refuse(Refusal::Blob { detail: e.detail() }),
                    };
                    let a = match Assembler::new(meta.clone()) {
                        Ok(a) => a,
                        Err(e) => return refuse(Refusal::Blob { detail: e.detail() }),
                    };
                    Some((a, reservation))
                } else {
                    None
                };
                if !have {
                    if let Err(e) = self.quota.charge(&person, meta.size, now) {
                        return refuse(Refusal::Blob { detail: e.detail() });
                    }
                }
                let Some(h) = self.append(o.raw.clone(), now) else {
                    return refuse(Refusal::TooLarge);
                };
                self.events.push(HostEvent::Artifact { meta: meta.clone() });
                self.remember_artifact(meta.clone(), h, already_verified, key);
                if let Some((a, reservation)) = pending {
                    self.uploads.insert(
                        meta.hash.clone(),
                        Upload {
                            a,
                            from: key,
                            asked: vec![],
                            asked_at: now,
                            started_at: now,
                            unanswered: 0,
                            again: false,
                            _reservation: reservation,
                        },
                    );
                    let hash = meta.hash.clone();
                    self.ask(&hash, now);
                }
                Receipt {
                    of: seq,
                    state: ReceiptState::Stored,
                    host_seq: Some(h),
                }
            }
            _ => refuse(Refusal::Unsupported),
        }
    }

    /// A page of the history before `before` for `key`: what people said and shared (membership is in the roster),
    /// side threads only for their people, newest pages first, each page in host order. Refused (an empty page with
    /// `allowed: false`) for a person whose access says no history.
    fn serve_history(&mut self, key: KeyId, before: u64, now: i64) {
        let Some(p) = self.roster.person_by_key(&key) else {
            return;
        };
        let allowed = p.access.history;
        // A page costs a walk over the kept log: a burst of 10, then one a second per member.
        if self
            .hellos
            .take(&format!("history:{}", key.to_hex()), 1, now)
            .is_err()
        {
            return;
        }
        if !allowed {
            let f = Frame::History {
                before,
                items: vec![],
                more: false,
                allowed: false,
            };
            self.send_frame(key, f, now);
            return;
        }
        let (mut items, mut bytes, mut more, mut newest) = (vec![], 0usize, false, now);
        for k in self.log.iter().rev().filter(|k| k.seq < before) {
            if k.only
                .as_ref()
                .is_some_and(|(keys, _)| !keys.contains(&key))
            {
                continue;
            }
            // The host's own log frames: parsed, not verified again.
            let Some((logged_at, entry)) = crate::json_from_slice::<SignedEnvelope>(&k.bytes)
                .ok()
                .and_then(|e| crate::json_from_str::<Payload>(&e.body).ok())
                .and_then(|p| match p.frame {
                    Frame::Log { entry, .. } => Some((p.sent_at, entry)),
                    _ => None,
                })
            else {
                continue;
            };
            // An approval's thread belongs to its card, which is gone by now: not history.
            // An entry dated past its own log frame's bound (an old save's) stays off pages: a later frame's date
            // must not carry it after the host's clock steps back.
            let said = crate::json_from_str::<Payload>(&entry.body).is_ok_and(|p| {
                !ahead(p.sent_at, logged_at)
                    && (matches!(
                        p.frame,
                        Frame::Chat { ref msg, .. } if !matches!(msg, MessageKind::Approval { .. })
                    ) || matches!(p.frame, Frame::ArtifactMeta { .. }))
            });
            // The JSON of an entry once more inside a page: an entry too big for a page on its own is left out.
            let size = crate::json_to_string(&entry.body).map_or(usize::MAX, |s| s.len()) + 64;
            if !said || size > PAGE_BYTES {
                continue;
            }
            if items.len() >= PAGE_ENTRIES || bytes + size > PAGE_BYTES {
                more = true;
                break;
            }
            bytes += size;
            newest = newest.max(logged_at);
            items.push(HistoryItem {
                host_seq: k.seq,
                entry: *entry,
            });
        }
        items.reverse();
        let f = Frame::History {
            before,
            items,
            more,
            allowed: true,
        };
        // Members bound a page's entries by its date: dated no earlier than its newest entry was logged, an entry taken
        // within the bound stays within it after this clock steps back.
        self.send_frame(key, f, newest);
    }

    fn fresh(&mut self, key: KeyId, kind: &'static str, sent_at: i64, now: i64) -> bool {
        if ahead(sent_at, now) {
            return false;
        }
        let ps = self.peers.entry(key).or_default();
        let last = ps.fresh.get(kind).copied().unwrap_or(i64::MIN);
        if sent_at <= last {
            return false;
        }
        ps.fresh.insert(kind, sent_at);
        true
    }

    fn unsequenced(&mut self, key: KeyId, o: Opened, now: i64) {
        let person = self
            .roster
            .person_by_key(&key)
            .map(|p| p.id.clone())
            .unwrap_or_default();
        let sent_at = o.payload.sent_at;
        let dropped = |why: &str| HostEvent::Dropped {
            from: key,
            why: why.into(),
        };
        match &o.payload.frame {
            Frame::SessionRequest { request }
                if request.len() <= 32768
                    && sent_at.abs_diff(now) < SESSION_TIMEOUT_MS
                    && self.fresh(key, "session", sent_at, now) =>
            {
                self.events.push(HostEvent::SessionRequest {
                    deadline: sent_at.saturating_add(SESSION_TIMEOUT_MS as i64),
                    key,
                    request: request.clone(),
                });
            }
            Frame::LogAck { upto, resend } => {
                let oldest = self.log.front().map_or(self.head + 1, |k| k.seq);
                let mut gone = None;
                if let Some(p) = self.peers.get_mut(&key) {
                    let upto = (*upto).min(p.sent);
                    if upto > p.acked {
                        p.acked = upto;
                        p.progress_at = now;
                    }
                    if *resend && now - p.resend_at >= LOG_RESEND_MS / 8 {
                        p.sent = p.acked;
                        p.resend_at = now;
                        // The entry it waits for is no longer kept: only a Welcome takes it past the gap.
                        gone = (p.acked + 1 < oldest).then_some(p.acked);
                    }
                }
                if let Some(upto) = gone {
                    self.welcome(key, upto, now);
                }
            }
            Frame::Presence { presence } => {
                if !self.roster.speaks_for(&key, &presence.member) {
                    self.events
                        .push(dropped("presence for a member this key does not speak for"));
                } else if self.fresh(key, "presence", sent_at, now) {
                    self.forward(key, o.raw, now);
                }
            }
            Frame::DocCursor { cursor } => {
                if !self.roster.speaks_for(&key, &cursor.member) || !cursor.valid() {
                    self.events.push(dropped(
                        "doc cursor for a member this key does not speak for",
                    ));
                } else if self.fresh(key, "doc_cursor", sent_at, now) {
                    self.forward(key, o.raw, now);
                    self.events.push(HostEvent::DocCursor {
                        cursor: cursor.clone(),
                    });
                }
            }
            Frame::WorkspaceStatus { status } => {
                if status.member != person || crate::workspace::validate(status).is_err() {
                    self.events.push(dropped("bad workspace status"));
                } else if self.fresh(key, "workspace", sent_at, now) {
                    self.forward(key, o.raw, now);
                }
            }
            Frame::ApprovalRequest { notice } => {
                if notice.decider == person && self.roster.speaks_for(&key, &notice.agent) {
                    self.forward(key, o.raw, now);
                } else {
                    self.events.push(dropped(
                        "approval notice for an agent this key does not run",
                    ));
                }
            }
            Frame::ApprovalResponse { record } => {
                self.events.push(HostEvent::RemoteApprovalIgnored {
                    from: key,
                    id: record.id.clone(),
                });
                if record.decider == person && self.roster.speaks_for(&key, &record.agent) {
                    self.forward(key, o.raw, now);
                }
            }
            Frame::AgentBatch { batch } => {
                let cost = o.raw.body.len() as u64;
                self.on_stream(key, Out::Batch(batch.clone()), cost, now);
            }
            Frame::StreamSnapshot { snap } => {
                let cost = o.raw.body.len() as u64;
                self.on_stream(key, Out::Snapshot(snap.clone()), cost, now);
            }
            Frame::StreamCursor { cursor } => {
                if let Some(r) = self.runs.get_mut(&cursor.run) {
                    if r.origin != Some(key) {
                        r.flows.entry(key).or_default().on_cursor(cursor, now);
                    }
                }
            }
            Frame::BlobChunk { chunk } => {
                if self
                    .bytes
                    .take(&key.to_hex(), chunk.data.len() as u64, now)
                    .is_ok()
                {
                    self.on_chunk(key, chunk.clone(), now);
                }
            }
            Frame::BlobWant { want } => self.serve(key, want.clone(), now),
            Frame::ReadWant { want } => {
                if want.valid() {
                    self.events.push(HostEvent::ReadWant {
                        key,
                        want: want.clone(),
                    });
                } else {
                    self.events
                        .push(dropped("a read want that does not check out"));
                }
            }
            Frame::ReadReply { reply } => {
                if reply.valid() {
                    self.events.push(HostEvent::ReadReply {
                        key,
                        reply: reply.clone(),
                    });
                } else {
                    self.events
                        .push(dropped("a read reply that does not check out"));
                }
            }
            Frame::BlobCancel { hash } => self.on_blob_cancel(key, hash, now),
            Frame::HistoryWant { before } => self.serve_history(key, *before, now),
            Frame::HoldRefused { host_seq } => self.on_hold_refused(key, &person, *host_seq, now),
            other => {
                let why = format!("{} is not accepted from a member here", other.kind());
                self.events.push(dropped(&why));
            }
        }
    }

    /// Who may read a message of this kind, or why it is refused: `None` is everyone; a side thread is its author
    /// and the people it names. An agent prompt must name an agent of the chat.
    fn audience(
        &self,
        author: &KeyId,
        env: &Envelope,
        msg: &MessageKind,
    ) -> Result<Option<Vec<KeyId>>, Refusal> {
        let mentions = match &env.body {
            EnvelopeBody::Text { mentions, .. } => Some(mentions),
            _ => None,
        };
        match msg {
            MessageKind::Channel => Ok(None),
            MessageKind::Prompt => {
                let names_agent =
                    mentions.is_some_and(|m| m.iter().any(|id| self.roster.agent(id).is_some()));
                if names_agent {
                    Ok(None)
                } else {
                    Err(Refusal::NoAgent)
                }
            }
            MessageKind::Thread { with } => {
                let author_person = self.roster.person_by_key(author).map(|p| p.id.as_str());
                let ok = mentions.is_some()
                    && author_person == Some(env.from.as_str())
                    && !with.is_empty()
                    && with.len() <= MAX_THREAD_PEOPLE
                    && with
                        .iter()
                        .enumerate()
                        .all(|(i, w)| !with[..i].contains(w) && *w != env.from);
                if !ok {
                    return Err(Refusal::BadThread);
                }
                let mut keys = vec![*author];
                for w in with {
                    match self.roster.person(w) {
                        Some(p) => keys.push(p.key),
                        None => return Err(Refusal::BadThread),
                    }
                }
                Ok(Some(keys))
            }
            MessageKind::Approval { run, id } => {
                // A person's own words (never an agent's: an agent does not argue for its own tool call), plain text
                // with no mentions, on an approval that waits in this chat. Everyone in the chat sees the thread.
                let author_person = self.roster.person_by_key(author).map(|p| p.id.as_str());
                let EnvelopeBody::Text { text, mentions } = &env.body else {
                    return Err(Refusal::BadApproval);
                };
                if author_person != Some(env.from.as_str()) || !mentions.is_empty() {
                    return Err(Refusal::BadApproval);
                }
                check_note(text)?;
                self.approvals.may_note(run, id, &env.from)?;
                Ok(None)
            }
            MessageKind::Reaction {
                target,
                emoji,
                on: _,
            } => {
                // A reaction carries no text and no mentions; it keeps its target's own readers (one inside a
                // side thread stays in it).
                let EnvelopeBody::Text { text, mentions } = &env.body else {
                    return Err(Refusal::BadReaction);
                };
                if !text.is_empty() || !mentions.is_empty() || !valid_emoji(emoji) {
                    return Err(Refusal::BadReaction);
                }
                self.reaction_audience(author, *target)
            }
            MessageKind::Note { to } if crate::wire::note_ok(&self.roster, author, env, to) => {
                Ok(None)
            }
            MessageKind::Note { .. } => Err(Refusal::BadNote),
            MessageKind::Places { repo, files } => {
                // Checked when the frame is applied, not only by the sender: a person, no message, clean paths.
                let EnvelopeBody::Text { text, mentions } = &env.body else {
                    return Err(Refusal::BadPlaces);
                };
                let author_person = self.roster.person_by_key(author).map(|p| p.id.as_str());
                if author_person != Some(env.from.as_str())
                    || !places_shape_ok(repo, files, text, mentions)
                {
                    return Err(Refusal::BadPlaces);
                }
                Ok(None)
            }
        }
    }

    /// Who may read a reaction on `target`: the target entry's own readers, when `target` is a kept chat message
    /// the author may read. Everyone else gets a skip, so a reaction inside a side thread stays in it.
    fn reaction_audience(
        &self,
        author: &KeyId,
        target: u64,
    ) -> Result<Option<Vec<KeyId>>, Refusal> {
        let oldest = self.log.front().map_or(self.head + 1, |k| k.seq);
        if target < oldest || target > self.head {
            return Err(Refusal::BadReaction);
        }
        let kept = &self.log[(target - oldest) as usize];
        let only = kept.only.as_ref().map(|(keys, _)| keys.clone());
        if only.as_ref().is_some_and(|keys| !keys.contains(author)) {
            return Err(Refusal::BadReaction);
        }
        let reactable = crate::json_from_slice::<SignedEnvelope>(&kept.bytes)
            .ok()
            .and_then(|e| crate::json_from_str::<Payload>(&e.body).ok())
            .and_then(|p| match p.frame {
                Frame::Log { entry, .. } => Some(entry),
                _ => None,
            })
            .and_then(|entry| crate::json_from_str::<Payload>(&entry.body).ok())
            .is_some_and(|p| {
                matches!(p.frame, Frame::Chat { ref msg, .. }
                    if matches!(msg, MessageKind::Channel | MessageKind::Prompt | MessageKind::Thread { .. }))
            });
        if !reactable {
            return Err(Refusal::BadReaction);
        }
        Ok(only)
    }

    /// A note accepted on an approval's thread: kept with the approval and shown on this machine.
    fn keep_note(&mut self, host_seq: u64, env: &Envelope, msg: &MessageKind) -> bool {
        let (MessageKind::Approval { run, id }, EnvelopeBody::Text { text, .. }) = (msg, &env.body)
        else {
            return false;
        };
        self.approvals.add(
            run,
            id,
            ApprovalNote {
                host_seq,
                from: env.from.clone(),
                text: text.clone(),
            },
        );
        self.events.push(HostEvent::ApprovalNote {
            host_seq,
            run: run.clone(),
            id: id.clone(),
            from: env.from.clone(),
            text: text.clone(),
        });
        true
    }

    /// Show a member's text on this machine: plain talk and prompts for everyone, a side thread only to its people,
    /// a reaction only to its target's readers.
    fn note_message(
        &mut self,
        host_seq: u64,
        env: &Envelope,
        msg: &MessageKind,
        only: Option<&[KeyId]>,
    ) {
        if self.keep_note(host_seq, env, msg) {
            return;
        }
        let EnvelopeBody::Text { text, mentions } = &env.body else {
            return;
        };
        match msg {
            MessageKind::Thread { with } => {
                if env.from == self.person || with.contains(&self.person) {
                    self.events.push(HostEvent::Thread {
                        host_seq,
                        from: env.from.clone(),
                        with: with.clone(),
                        text: text.clone(),
                    });
                }
            }
            MessageKind::Reaction { .. }
                if only.is_some_and(|keys| !keys.contains(&self.key())) => {}
            MessageKind::Places { .. } => self.events.push(HostEvent::Message {
                host_seq,
                from: env.from.clone(),
                text: String::new(),
                mentions: vec![],
                kind: msg.clone(),
            }),
            kind => self.events.push(HostEvent::Message {
                host_seq,
                from: env.from.clone(),
                text: text.clone(),
                mentions: mentions.clone(),
                kind: kind.clone(),
            }),
        }
    }

    /// Prompts for this machine's agents from an accepted chat message.
    #[allow(clippy::too_many_arguments)]
    fn route(
        &mut self,
        author: KeyId,
        author_seq: Option<u64>,
        env: &Envelope,
        msg: &MessageKind,
        hops: u8,
        chain: &[String],
        calls: &[CallAttribution],
        pilot_envelope: Option<&crate::pilot::SignedPilotEnvelope>,
        host_seq: u64,
        sink: &mut dyn PromptSink,
        now: i64,
    ) -> ReceiptState {
        let teams: Vec<&Team> = self.team.iter().chain(self.teams.values()).collect();
        let local = Local {
            roster: &self.roster,
            person: &self.person,
            policy: &self.policy,
            settings: &self.settings,
            teams: &teams,
            trusted: self.trusted.as_ref(),
        };
        let routes = route_mentions(
            &local,
            &author,
            env,
            msg,
            hops,
            chain,
            calls,
            pilot_envelope,
            &mut self.loops,
            now,
        );
        let remote = author != self.key();
        let mut state = ReceiptState::Stored;
        let mut full = None;
        for r in routes {
            match r {
                PromptRoute::Deliver(p) => match sink.deliver(&p) {
                    Ok(()) => {
                        self.events.push(HostEvent::Delivered { prompt: p });
                        if state == ReceiptState::Stored {
                            state = ReceiptState::Delivered;
                        }
                    }
                    Err(_) => {
                        let a = remote.then_some(author).zip(author_seq);
                        let agent = p.agent.clone();
                        if self.hold(p, a, host_seq, HoldWhy::SinkUnavailable) {
                            state = ReceiptState::Held {
                                why: HoldWhy::SinkUnavailable,
                            };
                        } else {
                            full = full.or(Some(agent));
                        }
                    }
                },
                PromptRoute::Hold(p) => {
                    let a = remote.then_some(author).zip(author_seq);
                    let agent = p.agent.clone();
                    if !self.hold(p, a, host_seq, HoldWhy::AwaitingOwner) {
                        full = full.or(Some(agent));
                    } else if !matches!(state, ReceiptState::Held { .. }) {
                        state = ReceiptState::Held {
                            why: HoldWhy::AwaitingOwner,
                        };
                    }
                }
                PromptRoute::Refuse { agent } => self.events.push(HostEvent::PromptRefused {
                    agent,
                    from: env.from.clone(),
                }),
                PromptRoute::Loop { agent, .. } => self.events.push(HostEvent::LoopStopped {
                    agent,
                    from: env.from.clone(),
                }),
            }
        }
        let Some(agent) = full else {
            return state;
        };
        // Its sender is told it waits for nobody, never that it is held. Delivered or held for another agent wins: the
        // refused one goes to its sender in a second receipt, after this one.
        let refusal = Refusal::HeldFull { agent: Some(agent) };
        if state == ReceiptState::Stored {
            return ReceiptState::Refused { refusal };
        }
        if let Some((k, of)) = remote.then_some(author).zip(author_seq) {
            let state = ReceiptState::Refused { refusal };
            let host_seq = Some(host_seq);
            self.then_receipt = Some((
                k,
                Receipt {
                    of,
                    state,
                    host_seq,
                },
            ));
        }
        state
    }

    /// Keep a prompt for the owner; `false` (and a refused card) when [`may_hold`] says no.
    fn hold(
        &mut self,
        prompt: PeerPrompt,
        author: Option<(KeyId, u64)>,
        host_seq: u64,
        why: HoldWhy,
    ) -> bool {
        if !may_hold(self.held.iter().map(|h| &h.prompt), &prompt) {
            self.events.push(HostEvent::PromptRefused {
                agent: prompt.agent,
                from: prompt.from,
            });
            return false;
        }
        let id = self.next_held;
        self.next_held += 1;
        self.events.push(HostEvent::Held {
            held: id,
            prompt: prompt.clone(),
            why,
        });
        self.held.push(HeldPrompt {
            id,
            prompt,
            author,
            host_seq,
            why,
        });
        true
    }

    /// A member's machine did not keep log entry `host_seq` for its person: its author gets `held_full`, if the entry
    /// is from the author's current session. Believed only from a machine that runs an agent the entry asks, about an
    /// entry this host sent it (not one its Hello claims), once: each machine's reports only move forward, so a repeat
    /// or a flood costs a comparison and sends nothing (and nothing is charged to a budget the machine's own stream and
    /// files need).
    fn on_hold_refused(&mut self, key: KeyId, person: &str, host_seq: u64, now: i64) {
        let Some(ps) = self.peers.get_mut(&key) else {
            return;
        };
        if host_seq <= ps.refused_upto || host_seq > ps.flushed {
            return;
        }
        ps.refused_upto = host_seq;
        let oldest = self.log.front().map_or(self.head + 1, |k| k.seq);
        let Some(kept) = host_seq
            .checked_sub(oldest)
            .and_then(|i| self.log.get(i as usize))
        else {
            return;
        };
        // The host's own log frame: parsed, not verified again.
        let Some((author, p)) = crate::json_from_slice::<SignedEnvelope>(&kept.bytes)
            .ok()
            .and_then(|e| crate::json_from_str::<Payload>(&e.body).ok())
            .and_then(|p| match p.frame {
                Frame::Log { entry, .. } => Some(entry),
                _ => None,
            })
            .and_then(|e| Some((e.key, crate::json_from_str::<Payload>(&e.body).ok()?)))
        else {
            return;
        };
        let Frame::Chat { env, msg, .. } = &p.frame else {
            return;
        };
        let asks = match (msg, &env.body) {
            (MessageKind::Note { to }, _) => std::slice::from_ref(to),
            (MessageKind::Prompt, EnvelopeBody::Text { mentions, .. }) => mentions.as_slice(),
            _ => return,
        };
        let Some(agent) = asks.iter().find(|m| self.roster.may_run_here(m, person)) else {
            return;
        };
        if author == key {
            return;
        }
        if author == self.key() {
            let (agent, from) = (agent.clone(), env.from.clone());
            self.events.push(HostEvent::PromptRefused { agent, from });
            return;
        }
        // From before the author's current session (let in again, it numbers from 1): `p.seq` names another frame now.
        if self
            .peers
            .get(&author)
            .is_none_or(|a| host_seq <= a.joined_at)
        {
            return;
        }
        let r = Receipt {
            of: p.seq,
            state: ReceiptState::Refused {
                refusal: Refusal::HeldFull {
                    agent: Some(agent.clone()),
                },
            },
            host_seq: Some(host_seq),
        };
        self.send_receipt(author, r, now);
    }

    /// The owner starts a held prompt. On `Err` it stays held.
    pub fn release(
        &mut self,
        held: u64,
        sink: &mut dyn PromptSink,
        now: i64,
    ) -> Result<(), String> {
        if self.state != HostState::Active {
            return Err("that chat does not run here any more".into());
        }
        let i = self
            .held
            .iter()
            .position(|h| h.id == held)
            .ok_or("no such held prompt")?;
        // It runs with the mode the owner has set for its author now (a change since it was held applies), and not at
        // all for someone who is no longer in the chat (wave 18).
        let mut prompt = self.held[i].prompt.clone();
        if !prompt.own {
            let Some(author) = self.roster.person_by_key(&prompt.from_key).cloned() else {
                let h = self.held.remove(i);
                self.events.push(HostEvent::PromptRefused {
                    agent: h.prompt.agent.clone(),
                    from: h.prompt.from.clone(),
                });
                return Err("the person who asked is no longer in this chat".into());
            };
            let agent_mode = self.agent_settings(&prompt.agent).mode;
            let people = held_chain(&prompt.chain, &author.id);
            prompt.settings.mode = chain_mode(
                &self.roster,
                &self.person,
                &people,
                prompt.origin_unknown,
                agent_mode,
            );
        }
        sink.deliver(&prompt)?;
        let mut h = self.held.remove(i);
        h.prompt = prompt;
        self.events.push(HostEvent::Delivered {
            prompt: h.prompt.clone(),
        });
        if let Some((k, of)) = h.author {
            self.send_receipt(
                k,
                Receipt {
                    of,
                    state: ReceiptState::Delivered,
                    host_seq: Some(h.host_seq),
                },
                now,
            );
        }
        Ok(())
    }

    /// The owner declines a held prompt; the message stays in the chat.
    pub fn dismiss(&mut self, held: u64, now: i64) -> bool {
        let Some(i) = self.held.iter().position(|h| h.id == held) else {
            return false;
        };
        let h = self.held.remove(i);
        if let Some((k, of)) = h.author {
            self.send_receipt(
                k,
                Receipt {
                    of,
                    state: ReceiptState::Declined,
                    host_seq: Some(h.host_seq),
                },
                now,
            );
        }
        true
    }

    fn after_changes(&mut self, before: &Roster, changes: &[Change]) {
        // Members that left or were removed get the entry that says so, then nothing more.
        let gone: Vec<KeyId> = before
            .people
            .iter()
            .filter(|p| self.roster.person(&p.id).is_none())
            .map(|p| p.key)
            .collect();
        if let Some(kept) = self.log.back() {
            let last = kept.bytes.clone();
            for k in &gone {
                if self.peers.get(k).is_some_and(|p| p.online) {
                    self.queue(*k, last.clone());
                }
            }
        }
        for k in gone {
            if let Some(at) = self.peers.remove(&k).and_then(|p| p.latest_at) {
                let left = self.left_at.entry(k).or_insert(at);
                *left = (*left).max(at);
            }
        }
        // Someone else's prompt from a person no longer here can never run (`release` refuses it): it takes no room.
        let (roster, events) = (&self.roster, &mut self.events);
        self.held.retain(|h| {
            let keep = h.prompt.own || roster.person_by_key(&h.prompt.from_key).is_some();
            if !keep {
                let (agent, from) = (h.prompt.agent.clone(), h.prompt.from.clone());
                events.push(HostEvent::PromptRefused { agent, from });
            }
            keep
        });
        for c in changes {
            match c {
                Change::OwnerTransferred { to, .. } => {
                    if let Some(p) = self.roster.person(to) {
                        self.state = HostState::Retired { host: p.key };
                    }
                }
                // The owner's other computer hosts it from here on ([`HostSession::take_over`]).
                Change::HostMoved { key, .. } => self.state = HostState::Retired { host: *key },
                Change::Deleted => self.state = HostState::Deleted,
                _ => {}
            }
        }
        self.events.push(HostEvent::Roster {
            changes: changes.to_vec(),
        });
    }

    /// The owner's own membership action (invite, admit, remove, roles, transfer, rename, delete).
    pub fn local_op(&mut self, mut op: MemberOp, now: i64) -> Result<Vec<Change>, Denied> {
        if self.state != HostState::Active {
            return Err(Denied::ChatDeleted);
        }
        // A join signs its billing record too (ticket 367): what the roster recomputes it to.
        if let MemberOp::AddAgent {
            member,
            attribution,
        } = &mut op
        {
            if attribution.is_none() {
                let mut with = self.roster.members();
                with.push(member.clone());
                if let Some(owner) = billing_owner(&with, &member.id).person() {
                    *attribution = Some(Box::new(CallAttribution {
                        caller: self.person.clone(),
                        agent: member.id.clone(),
                        owner: owner.to_string(),
                        account: member.account.clone().unwrap_or_default(),
                        chat: self.roster.chat_id.clone(),
                        root_run: String::new(),
                    }));
                }
            }
        }
        let key = self.key();
        self.member_op(key, &op, None, now)
            .map(|(_, changes)| changes)
    }

    /// Move the chat to the owner's other computer `key` as [`MemberOp::MoveHost`] does, telling no member yet: the
    /// chat is retired here at once (it sequences nothing more) and its move entry waits out of the log until
    /// [`HostSession::release_move`], once the new host has taken up [`HostSession::move_save`]. Until then
    /// [`HostSession::undo_move`] takes it back: no member followed, so a copy the new host took reaches nobody.
    pub fn move_host(
        &mut self,
        key: KeyId,
        addr: Option<PeerAddr>,
        now: i64,
    ) -> Result<Vec<Change>, Denied> {
        if self.state != HostState::Active {
            return Err(Denied::ChatDeleted);
        }
        let (before, own_seq, me) = (self.roster.clone(), self.own_seq, self.key());
        let op = MemberOp::MoveHost { key, addr };
        let host_seq = self.head + 1;
        // As the entry at `host_seq`: the old key stays the owner's in the log before it.
        let changes = self.roster.apply_at(&me, &op, now, host_seq)?;
        let entry = self.seal(Frame::MemberOp { op }, true, now).and_then(|e| {
            let entry = Box::new(e);
            self.seal(Frame::Log { host_seq, entry }, false, now)
        });
        let Some(entry) = entry else {
            (self.roster, self.own_seq) = (before, own_seq);
            return Err(Denied::BadRequest);
        };
        self.moving = Some(HeldMove {
            entry: String::from_utf8_lossy(&entry.to_bytes()).into_owned(),
            roster: before.clone(),
            own_seq,
        });
        self.after_changes(&before, &changes);
        Ok(changes)
    }

    /// A move [`HostSession::move_host`] holds.
    pub fn move_held(&self) -> bool {
        self.moving.is_some()
    }

    /// What the new host takes up ([`HostSession::take_over`]): the save and the kept log, the move entry last.
    pub fn move_save(&self) -> (HostSaved, Vec<SavedEntry>) {
        let (mut saved, mut log) = (self.saved(), self.log_after(0));
        if let Some(m) = saved.moving.take() {
            saved.head += 1;
            saved.rosters.push((saved.head, self.roster.clone()));
            log.push(SavedEntry {
                seq: saved.head,
                entry: m.entry,
                only: None,
                skip: None,
            });
        }
        (saved, log)
    }

    /// Tell the held move: its entry joins the log and goes to every member, who follow the new host.
    pub fn release_move(&mut self) -> bool {
        let Some(m) = self.moving.take() else {
            return false;
        };
        self.head += 1;
        self.log.push_back(Kept {
            seq: self.head,
            bytes: m.entry.into_bytes(),
            only: None,
        });
        while self.log.len() > LOG_KEEP {
            self.log.pop_front();
        }
        self.snapshot(self.head);
        true
    }

    /// Take the held move back: the chat runs here again as it did before it.
    pub fn undo_move(&mut self) -> bool {
        let Some(m) = self.moving.take() else {
            return false;
        };
        (self.roster, self.own_seq) = (m.roster, m.own_seq);
        self.state = HostState::Active;
        if let Some(o) = self.roster.owner() {
            let (id, key) = (o.id.clone(), o.key);
            self.events.push(HostEvent::Roster {
                changes: vec![Change::HostMoved { id, key }],
            });
        }
        true
    }

    /// Whether the kept log holds any move of this chat from `from` to this computer's key. Not the owner's `earlier`
    /// keys: those name every computer that ever ran the chat, not only the ones that moved it here.
    pub fn ever_took_over_from(&self, from: &KeyId) -> bool {
        let me = self.key();
        self.log.iter().any(|k| {
            let bytes = String::from_utf8_lossy(&k.bytes);
            open_saved(&bytes, &me, &self.roster.chat_id, k.seq)
                .ok()
                .flatten()
                .and_then(|inner| inner.verify().ok())
                .is_some_and(|o| {
                    o.key == *from
                        && matches!(
                            o.payload.frame,
                            Frame::MemberOp { op: MemberOp::MoveHost { key, .. } } if key == me
                        )
                })
        })
    }

    /// Whether an incoming move from `from` continues this copy: every overlapping entry is the same signed inner
    /// entry at the same number. Current entries the caller has trimmed do not block it. With no overlap, only a retired copy may move back, and only
    /// from the computer it moved to or when the incoming owner (`roster`) took that key at this copy's own move: an
    /// older fork that ran past the kept log never passed through it.
    pub fn takeover_continues(&self, from: &KeyId, roster: &Roster, log: &[SavedEntry]) -> bool {
        let me = self.key();
        let chat = &self.roster.chat_id;
        let mut incoming = BTreeMap::new();
        for e in log {
            let Ok(Some(inner)) = open_saved(&e.entry, from, chat, e.seq) else {
                return false;
            };
            incoming.insert(e.seq, inner);
        }
        // The oldest incoming entry, in whatever order the save lists them.
        let Some(first) = log.iter().map(|e| e.seq).min() else {
            return false;
        };
        if !self.log.iter().any(|k| k.seq >= first) {
            let HostState::Retired { host } = &self.state else {
                return false;
            };
            // This copy's move: the held one is not in the log yet.
            let at = self.head + u64::from(self.moving.is_some());
            return host == from
                || roster.owner().is_some_and(|o| {
                    (o.key == *host && o.key_from == at)
                        || o.earlier.iter().any(|e| e.key == *host && e.from == at)
                });
        }
        self.log.iter().filter(|k| k.seq >= first).all(|k| {
            let Some(next) = incoming.get(&k.seq) else {
                return false;
            };
            let bytes = String::from_utf8_lossy(&k.bytes);
            let Ok(Some(current)) = open_saved(&bytes, &me, chat, k.seq) else {
                return false;
            };
            &current == next
        })
    }

    /// Whether this copy took the very move `log` ends with already, and has gone on or moved on since: `from`'s move
    /// to this computer, the same signed entry at the same number, with every entry both keep the same. When this copy
    /// has trimmed that entry, the owner's ranges here show `from` handing the chat to this key at that number.
    pub fn took_move(&self, from: &KeyId, log: &[SavedEntry]) -> bool {
        let me = self.key();
        let chat = &self.roster.chat_id;
        let mut incoming = BTreeMap::new();
        for e in log {
            let Ok(Some(inner)) = open_saved(&e.entry, from, chat, e.seq) else {
                return false;
            };
            incoming.insert(e.seq, inner);
        }
        let Some((&at, last)) = incoming.last_key_value() else {
            return false;
        };
        let moved_here = (last.clone()).verify().ok().is_some_and(|o| {
            o.key == *from
                && matches!(
                    o.payload.frame,
                    Frame::MemberOp { op: MemberOp::MoveHost { key, .. } } if key == me
                )
        });
        if !moved_here || self.head < at {
            return false;
        }
        let mut kept = false;
        for k in &self.log {
            let Some(next) = incoming.get(&k.seq) else {
                continue;
            };
            let bytes = String::from_utf8_lossy(&k.bytes);
            if open_saved(&bytes, &me, chat, k.seq).ok().flatten().as_ref() != Some(next) {
                return false;
            }
            kept |= k.seq == at;
        }
        kept || self.roster.owner().is_some_and(|o| {
            o.earlier.iter().any(|e| e.key == *from && e.until == at)
                && ((o.key == me && o.key_from == at)
                    || o.earlier.iter().any(|e| e.key == me && e.from == at))
        })
    }

    /// Whether this chat is a copy taken by move ([`HostSession::take_over`]) from `from` that no member ever followed
    /// and that has sequenced nothing past the move: safe to drop only when `from` took that move back.
    pub fn stale_takeover_from(&self, from: &KeyId) -> bool {
        let me = self.key();
        if self.state != HostState::Active
            || *from == me
            || self.head == 0
            || self.roster.owner().map(|o| o.key) != Some(me)
            || !self.runs.is_empty()
            || !self.inbound.is_empty()
            || !self.uploads.is_empty()
            || self
                .peers
                .values()
                .any(|p| p.online || p.acked >= self.head)
        {
            return false;
        }
        let Some(last) = self.log.back().filter(|k| k.seq == self.head) else {
            return false;
        };
        let bytes = String::from_utf8_lossy(&last.bytes);
        open_saved(&bytes, &me, &self.roster.chat_id, self.head)
            .ok()
            .flatten()
            .and_then(|inner| inner.verify().ok())
            .is_some_and(|o| {
                o.key == *from
                    && matches!(
                        o.payload.frame,
                        Frame::MemberOp { op: MemberOp::MoveHost { key, .. } } if key == me
                    )
            })
    }

    /// The owner's own note for the chat's shared brain: sealed like a member's, ordered into the same log.
    /// `uid` is the sender's own id (an outbox row's, say): a retried send materializes once.
    pub fn send_team_note(
        &mut self,
        uid: &str,
        topic: &str,
        text: &str,
        now: i64,
    ) -> Result<u64, Refusal> {
        if self.state != HostState::Active {
            return Err(Refusal::ChatDeleted);
        }
        let note = TeamNote {
            uid: uid.into(),
            by: self.person.clone(),
            topic: topic.into(),
            text: text.into(),
        };
        if note.uid.len() > TEAM_UID_MAX
            || note.topic.len() > TEAM_TOPIC_MAX
            || note.text.is_empty()
            || note.text.len() > TEAM_TEXT_MAX
        {
            return Err(Refusal::TooLarge);
        }
        let e = self
            .seal(Frame::TeamNote { note: note.clone() }, true, now)
            .ok_or(Refusal::TooLarge)?;
        let h = self.append(e, now).ok_or(Refusal::TooLarge)?;
        self.events.push(HostEvent::TeamNote { note });
        Ok(h)
    }

    /// The owner's own edit of shared doc `uid`: sealed like a member's, ordered into the same log.
    pub fn send_doc_update(
        &mut self,
        uid: &str,
        title: &str,
        update: &str,
        now: i64,
    ) -> Result<u64, Refusal> {
        if self.state != HostState::Active {
            return Err(Refusal::ChatDeleted);
        }
        let doc = DocUpdate {
            uid: uid.into(),
            by: self.person.clone(),
            title: title.into(),
            update: update.into(),
        };
        if !doc.valid_from(Some(&self.person)) {
            return Err(Refusal::TooLarge);
        }
        let e = self
            .seal(Frame::DocUpdate { doc: doc.clone() }, true, now)
            .ok_or(Refusal::TooLarge)?;
        let h = self.append(e, now).ok_or(Refusal::TooLarge)?;
        self.events.push(HostEvent::DocUpdate { doc });
        Ok(h)
    }

    /// Where this person is in one of the chat's shared docs, sent to every member online now; nothing is logged.
    pub fn send_doc_cursor(&mut self, cursor: DocCursor, now: i64) -> Result<(), Refusal> {
        if self.state != HostState::Active {
            return Err(Refusal::ChatDeleted);
        }
        if cursor.member != self.person || !cursor.valid() {
            return Err(Refusal::TooLarge);
        }
        let e = self
            .seal(Frame::DocCursor { cursor }, false, now)
            .ok_or(Refusal::TooLarge)?;
        self.forward(self.id.key(), e, now);
        Ok(())
    }

    /// Change the task board as this person: refused changes nothing, an accepted one is ordered into the log.
    pub fn board_op(&mut self, op: BoardOp, now: i64) -> Result<u64, Refusal> {
        if self.state != HostState::Active {
            return Err(Refusal::ChatDeleted);
        }
        let mut next = self.board.clone();
        next.apply(&self.roster, &self.person, &op, now)
            .map_err(|denied| Refusal::Board { denied })?;
        let frame = Frame::Board { op: op.clone() };
        let e = self.seal(frame, true, now).ok_or(Refusal::TooLarge)?;
        let host_seq = self.append(e, now).ok_or(Refusal::TooLarge)?;
        self.board = next;
        let by = self.person.clone();
        self.events.push(HostEvent::Board { host_seq, by, op });
        Ok(host_seq)
    }

    /// Post what a run on this machine did ([`RunReceipt`]; `by` is set to this person): ordered into the log.
    pub fn post_run_receipt(&mut self, mut receipt: RunReceipt, now: i64) -> Result<u64, Refusal> {
        if self.state != HostState::Active {
            return Err(Refusal::ChatDeleted);
        }
        receipt.by = self.person.clone();
        if !receipt.valid_from(Some(&self.person), &self.roster) {
            return Err(Refusal::BadSender);
        }
        let frame = Frame::RunReceipt {
            receipt: receipt.clone(),
        };
        let e = self.seal(frame, true, now).ok_or(Refusal::TooLarge)?;
        let host_seq = self.append(e, now).ok_or(Refusal::TooLarge)?;
        self.events
            .push(HostEvent::RunReceipt { host_seq, receipt });
        Ok(host_seq)
    }

    /// Let a held join request in under the id and name it asked for.
    pub fn admit(&mut self, key: &KeyId, now: i64) -> Result<Vec<Change>, Denied> {
        self.admit_with(key, None, now)
    }

    /// [`HostSession::admit`] with the access the owner gives the person (their permission mode, say).
    pub fn admit_with(
        &mut self,
        key: &KeyId,
        access: Option<Access>,
        now: i64,
    ) -> Result<Vec<Change>, Denied> {
        let (_, name, id) = self
            .join_requests
            .iter()
            .find(|(k, _, _)| k == key)
            .cloned()
            .ok_or(Denied::UnknownMember)?;
        self.local_op(
            MemberOp::Admit {
                id,
                // A request saved before names were cleaned at hold (932) is cleaned here.
                name: crate::social::clean_line(&name, &key.short(), 80),
                key: *key,
                access,
            },
            now,
        )
    }

    #[allow(clippy::too_many_arguments)]
    fn post(
        &mut self,
        from: &str,
        text: &str,
        mentions: &[String],
        msg: MessageKind,
        hops: u8,
        chain: &[String],
        root_run: &str,
        sink: &mut dyn PromptSink,
        now: i64,
    ) -> Result<u64, Refusal> {
        self.post_with_pilot(
            from, text, mentions, msg, hops, chain, root_run, None, sink, now,
        )
    }

    #[allow(clippy::too_many_arguments)]
    fn post_with_pilot(
        &mut self,
        from: &str,
        text: &str,
        mentions: &[String],
        msg: MessageKind,
        hops: u8,
        chain: &[String],
        root_run: &str,
        pilot: Option<crate::pilot::PilotEnvelope>,
        sink: &mut dyn PromptSink,
        now: i64,
    ) -> Result<u64, Refusal> {
        if self.state != HostState::Active {
            return Err(Refusal::ChatDeleted);
        }
        if text.len() > MAX_TEXT_BYTES {
            return Err(Refusal::TooLarge);
        }
        let env = Envelope {
            v: 1,
            id: format!("{}-{}", self.key().short(), self.own_seq + 1),
            chat_id: self.roster.chat_id.clone(),
            from: from.into(),
            sent_at: now,
            reply_to: None,
            body: EnvelopeBody::Text {
                text: text.into(),
                mentions: mentions.to_vec(),
            },
        };
        let me = self.key();
        let pilot_envelope = match pilot {
            Some(mut pe) => {
                if pe.chat_id.is_empty() {
                    pe.chat_id = env.chat_id.clone();
                } else if pe.chat_id != env.chat_id {
                    return Err(Refusal::BadPilotEnvelope);
                }
                if pe.message_id.is_empty() {
                    pe.message_id = env.id.clone();
                } else if pe.message_id != env.id {
                    return Err(Refusal::BadPilotEnvelope);
                }
                let signed = crate::pilot::SignedPilotEnvelope::seal(&self.id, &pe)
                    .map_err(|_| Refusal::BadPilotEnvelope)?;
                if !crate::pilot::pilot_envelope_ok(&self.roster, &me, &env, &msg, &signed) {
                    return Err(Refusal::BadPilotEnvelope);
                }
                Some(signed)
            }
            None => None,
        };
        let only = self.audience(&me, &env, &msg)?;
        let calls = if msg == MessageKind::Prompt {
            self.roster.call_records(&env, root_run)
        } else {
            vec![]
        };
        let e = self
            .seal(
                Frame::Chat {
                    env: env.clone(),
                    hops,
                    msg: msg.clone(),
                    run: None,
                    chain: chain.to_vec(),
                    attribution: calls.clone(),
                    pilot_envelope: pilot_envelope.clone(),
                },
                true,
                now,
            )
            .ok_or(Refusal::TooLarge)?;
        let h = self.append_for(e, only, now).ok_or(Refusal::TooLarge)?;
        if self.keep_note(h, &env, &msg) {
            return Ok(h);
        }
        self.route(
            me,
            None,
            &env,
            &msg,
            hops,
            chain,
            &calls,
            pilot_envelope.as_ref(),
            h,
            sink,
            now,
        );
        Ok(h)
    }

    /// The owner prompts a remote agent with an inline signed [`crate::pilot::PilotEnvelope`].
    /// Empty `chat_id`/`message_id` fields on `envelope` are bound to this frame's ids before signing.
    pub fn local_pilot_prompt(
        &mut self,
        text: &str,
        agents: &[String],
        envelope: crate::pilot::PilotEnvelope,
        sink: &mut dyn PromptSink,
        now: i64,
    ) -> Result<u64, Refusal> {
        if has_unicode_tag_chars(text) {
            return Err(Refusal::Unsupported);
        }
        if MessageKind::for_mentions(Some(&self.roster), agents) != MessageKind::Prompt {
            return Err(Refusal::NoAgent);
        }
        let me = self.person.clone();
        self.post_with_pilot(
            &me,
            text,
            agents,
            MessageKind::Prompt,
            0,
            &[],
            "",
            Some(envelope),
            sink,
            now,
        )
    }

    /// The owner writes in the chat: an agent prompt when it @-mentions an agent of the chat (the owner's own agents
    /// run now), plain talk otherwise.
    pub fn local_text(
        &mut self,
        text: &str,
        mentions: &[String],
        sink: &mut dyn PromptSink,
        now: i64,
    ) -> Result<u64, Refusal> {
        let me = self.person.clone();
        let msg = MessageKind::for_mentions(Some(&self.roster), mentions);
        self.post(&me, text, mentions, msg, 0, &[], "", sink, now)
    }

    /// Plain talk: never prompts an agent, whatever it mentions.
    pub fn local_channel(
        &mut self,
        text: &str,
        mentions: &[String],
        sink: &mut dyn PromptSink,
        now: i64,
    ) -> Result<u64, Refusal> {
        let me = self.person.clone();
        self.post(
            &me,
            text,
            mentions,
            MessageKind::Channel,
            0,
            &[],
            "",
            sink,
            now,
        )
    }

    /// The owner reacts on the message at host log entry `target` (`on` puts `emoji`, `!on` takes it back).
    /// Refused when `target` is not a kept chat message or `emoji` is not one.
    pub fn local_reaction(
        &mut self,
        target: u64,
        emoji: &str,
        on: bool,
        sink: &mut dyn PromptSink,
        now: i64,
    ) -> Result<u64, Refusal> {
        if !valid_emoji(emoji) {
            return Err(Refusal::BadReaction);
        }
        let me = self.person.clone();
        let msg = MessageKind::Reaction {
            target,
            emoji: emoji.into(),
            on,
        };
        self.post(&me, "", &[], msg, 0, &[], "", sink, now)
    }

    /// The owner's note to `to` (ticket 474): held on that agent's machine, never run by itself.
    pub fn local_note(
        &mut self,
        to: &str,
        text: &str,
        sink: &mut dyn PromptSink,
        now: i64,
    ) -> Result<u64, Refusal> {
        let me = self.person.clone();
        let msg = MessageKind::Note { to: to.into() };
        self.post(&me, text, &[], msg, 0, &[], "", sink, now)
    }

    /// The owner's live session places for this chat (ticket 466). Refused when a path is bad or there are too many.
    pub fn local_places(
        &mut self,
        repo: &str,
        files: Vec<PlacedFile>,
        sink: &mut dyn PromptSink,
        now: i64,
    ) -> Result<u64, Refusal> {
        let me = self.person.clone();
        let msg = MessageKind::Places {
            repo: repo.into(),
            files,
        };
        self.post(&me, "", &[], msg, 0, &[], "", sink, now)
    }

    /// A side thread with `with` (people of this chat): only they see it, no agent does.
    pub fn local_thread(
        &mut self,
        text: &str,
        with: &[String],
        sink: &mut dyn PromptSink,
        now: i64,
    ) -> Result<u64, Refusal> {
        let me = self.person.clone();
        let msg = MessageKind::Thread {
            with: with.to_vec(),
        };
        self.post(&me, text, &[], msg, 0, &[], "", sink, now)
    }

    /// One of this machine's agents writes in the chat (its reply). `hops` and `chain` are those of the prompt it
    /// answers (`PeerPrompt::hops`, `PeerPrompt::chain`): whoever it prompts runs no looser than any of those people.
    /// `root_run` is that prompt's too (`PeerPrompt::root_run`): the calls this makes sign it.
    #[allow(clippy::too_many_arguments)]
    pub fn agent_text(
        &mut self,
        agent: &str,
        text: &str,
        mentions: &[String],
        hops: u8,
        chain: &[String],
        root_run: &str,
        sink: &mut dyn PromptSink,
        now: i64,
    ) -> Result<u64, Refusal> {
        if !self.roster.may_run_here(agent, &self.person) {
            return Err(Refusal::BadSender);
        }
        let msg = MessageKind::for_mentions(Some(&self.roster), mentions);
        self.post(agent, text, mentions, msg, hops, chain, root_run, sink, now)
    }

    /// One of this machine's agents waits for an approval: shown here by the app, and to members as a note.
    pub fn local_approval(&mut self, notice: ApprovalNotice, now: i64) {
        self.events.push(HostEvent::Approval {
            notice: notice.clone(),
        });
        if let Some(e) = self.seal(Frame::ApprovalRequest { notice }, false, now) {
            let me = self.key();
            self.forward(me, e, now);
        }
    }

    /// The owner decided; members see the record.
    pub fn local_approval_decided(&mut self, record: ApprovalRecord, now: i64) {
        if let Some(e) = self.seal(Frame::ApprovalResponse { record }, false, now) {
            let me = self.key();
            self.forward(me, e, now);
        }
    }

    /// The owner's own checkout of the chat's project: members see it like a member's. Checked
    /// first ([`crate::workspace::validate`]): a path, a credential in the remote or a status for someone else is
    /// refused, never sent.
    pub fn local_workspace(
        &mut self,
        status: crate::workspace::WorkspaceStatus,
        now: i64,
    ) -> Result<(), Refusal> {
        if status.member != self.person || crate::workspace::validate(&status).is_err() {
            return Err(Refusal::BadSender);
        }
        if let Some(e) = self.seal(Frame::WorkspaceStatus { status }, false, now) {
            let me = self.key();
            self.forward(me, e, now);
        }
        Ok(())
    }

    /// Everything but the log, for the app to store (with [`HostSession::log_after`], in one transaction) before
    /// it sends what the last pump produced, so a restart never loses what a member already has.
    pub fn saved(&self) -> HostSaved {
        let mut peers: Vec<SavedPeer> = self
            .peers
            .iter()
            .map(|(k, p)| SavedPeer {
                key: *k,
                next_seq: p.next_seq,
                joined_at: p.joined_at,
                receipts: p.receipts.iter().cloned().collect(),
                refused_upto: p.refused_upto,
                latest_at: p.latest_at,
                acked: p.acked,
            })
            .collect();
        peers.sort_by_key(|p| p.key);
        HostSaved {
            v: SAVED_V,
            person: self.person.clone(),
            roster: self.roster.clone(),
            policy: self.policy.clone(),
            own_seq: self.own_seq,
            head: self.head,
            rosters: self.rosters.clone(),
            peers,
            held: self.held.clone(),
            next_held: self.next_held,
            join_requests: self.join_requests.clone(),
            join_times: self.join_times.clone(),
            board: self.board.clone(),
            via_invite: self.via_invite.clone(),
            invited: self.invited.clone(),
            access: self.access.clone(),
            next_request: self.next_request,
            state: match &self.state {
                HostState::Active => SavedState::Active,
                HostState::Retired { host } => SavedState::Retired { host: *host },
                HostState::Deleted => SavedState::Deleted,
            },
            settings: self.settings.clone(),
            team: self.team.clone(),
            left_at: self.left_at.clone(),
            moving: self.moving.clone(),
            checked: (self.artifacts.iter())
                .filter(|(_, (meta, _, available, _))| *available && meta.from != self.person)
                .map(|(hash, _)| hash)
                .chain(&self.checked)
                .cloned()
                .collect::<BTreeSet<String>>()
                .into_iter()
                .collect(),
        }
    }

    /// The kept log entries after `after` (the app appends them to its store).
    pub fn log_after(&self, after: u64) -> Vec<SavedEntry> {
        let text = |b: &[u8]| String::from_utf8_lossy(b).into_owned();
        self.log
            .iter()
            .filter(|k| k.seq > after)
            .map(|k| SavedEntry {
                seq: k.seq,
                entry: text(&k.bytes),
                only: k.only.as_ref().map(|(keys, _)| keys.clone()),
                skip: k.only.as_ref().map(|(_, skip)| text(skip)),
            })
            .collect()
    }

    /// Take up a chat the owner moved to this computer ([`MemberOp::MoveHost`]): `saved` and `log` are what the
    /// retired host saved, its last entry the move to this key. Every entry the old host signed is signed again by
    /// this one as it was (same log number, same time), so members that follow here take it unchanged and a later
    /// restart reads one key; then the chat opens as [`HostSession::restore`] opens one, and is active here.
    pub fn take_over(
        id: Identity,
        consent: &Consent,
        mut saved: HostSaved,
        mut log: Vec<SavedEntry>,
        now: i64,
    ) -> Result<HostSession, RestoreError> {
        let me = id.key();
        let chat = saved.roster.chat_id.clone();
        if saved.state != (SavedState::Retired { host: me }) {
            return Err(RestoreError::NotOurs);
        }
        log.sort_by_key(|e| e.seq);
        let last = log
            .last()
            .filter(|e| e.seq == saved.head)
            .ok_or_else(|| RestoreError::Log("no move to this computer".into()))?;
        let old = SignedEnvelope::open(last.entry.as_bytes())
            .map_err(|e| RestoreError::Log(e.to_string()))?
            .key;
        let moved = open_saved(&last.entry, &old, &chat, last.seq)
            .map_err(RestoreError::Log)?
            .and_then(|inner| inner.verify().ok())
            .is_some_and(|o| {
                o.key == old
                    && matches!(o.payload.frame, Frame::MemberOp { op: MemberOp::MoveHost { key, .. } } if key == me)
            });
        if !moved {
            return Err(RestoreError::Log(
                "its last entry is not the move here".into(),
            ));
        }
        let again = |bytes: &str, seq: u64| -> Result<String, RestoreError> {
            open_saved(bytes, &old, &chat, seq).map_err(RestoreError::Log)?;
            let payload = SignedEnvelope::open(bytes.as_bytes())
                .map_err(|e| RestoreError::Log(e.to_string()))?
                .payload;
            let sealed = SignedEnvelope::seal(&id, &payload)
                .map_err(|e| RestoreError::Log(format!("entry {seq}: {e}")))?;
            Ok(String::from_utf8_lossy(&sealed.to_bytes()).into_owned())
        };
        for e in log.iter_mut() {
            e.entry = again(&e.entry, e.seq)?;
            if let Some(skip) = &e.skip {
                e.skip = Some(again(skip, e.seq)?);
            }
        }
        saved.state = SavedState::Active;
        saved.moving = None;
        HostSession::restore(id, consent, saved, log, now)
    }

    /// Host a saved chat again after a restart. Everything is checked as if it came from outside: the risk notice
    /// for this machine, the format, that the chat is this machine's, and every log entry (signed by this key, for
    /// this chat, in order, ending at the saved head). Sequence numbers already used are taken from the log too (those
    /// since the key was last let in), so a member frame applied before the restart is never applied again, and so is
    /// how far each signer's clock reached (the `backdated` bound).
    pub fn restore(
        id: Identity,
        consent: &Consent,
        saved: HostSaved,
        log: Vec<SavedEntry>,
        now: i64,
    ) -> Result<HostSession, RestoreError> {
        consent.check(&id.key()).map_err(RestoreError::Consent)?;
        if saved.v != SAVED_V {
            return Err(RestoreError::Version);
        }
        let me = id.key();
        let state = match saved.state {
            SavedState::Active => HostState::Active,
            SavedState::Retired { host } => HostState::Retired { host },
            SavedState::Deleted => HostState::Deleted,
        };
        let ours = saved.roster.owner().is_some_and(|o| o.key == me);
        if state == HostState::Active && !ours {
            return Err(RestoreError::NotOurs);
        }
        let chat = saved.roster.chat_id.clone();
        if let Some(m) = &saved.moving {
            let to = match &state {
                HostState::Retired { host } => Some(*host),
                _ => None,
            };
            let held = open_saved(&m.entry, &me, &chat, saved.head + 1)
                .ok()
                .flatten()
                .and_then(|inner| inner.verify().ok())
                .is_some_and(|o| {
                    o.key == me
                        && matches!(o.payload.frame, Frame::MemberOp { op: MemberOp::MoveHost { key, .. } } if Some(key) == to)
                });
            if !held {
                return Err(RestoreError::Log(
                    "the held move is not this host's move".into(),
                ));
            }
        }
        let mut log = log;
        log.sort_by_key(|e| e.seq);
        let skip = log.len().saturating_sub(LOG_KEEP);
        let mut kept = VecDeque::new();
        let mut artifact_metas: Vec<(KeyId, BlobMeta, u64)> = Vec::new();
        let mut owner_steps: Vec<OwnerStep> = Vec::new();
        let mut own_seq = saved.own_seq;
        let mut next: HashMap<KeyId, u64> = HashMap::new();
        let mut dated: Vec<(KeyId, u64, i64)> = Vec::new();
        // The last kept entry that let each key in (1008).
        let mut admits: HashMap<KeyId, u64> = HashMap::new();
        for e in log.into_iter().skip(skip) {
            if let Some(prev) = kept.back().map(|k: &Kept| k.seq) {
                if e.seq != prev + 1 {
                    return Err(RestoreError::Log(format!("entry {} follows {prev}", e.seq)));
                }
            }
            let inner = open_saved(&e.entry, &me, &chat, e.seq)
                .map_err(RestoreError::Log)?
                .ok_or_else(|| RestoreError::Log(format!("entry {} is a skip", e.seq)))?;
            let only = match (e.only, e.skip) {
                (Some(keys), Some(s)) => {
                    if open_saved(&s, &me, &chat, e.seq)
                        .map_err(RestoreError::Log)?
                        .is_some()
                    {
                        return Err(RestoreError::Log(format!(
                            "entry {}: its skip is not a skip",
                            e.seq
                        )));
                    }
                    Some((keys, s.into_bytes()))
                }
                (None, None) => None,
                _ => return Err(RestoreError::Log(format!("entry {}: half a thread", e.seq))),
            };
            // What the entry says about sequence numbers already used.
            if let Ok(o) = inner.verify() {
                if let Frame::MemberOp { op } = &o.payload.frame {
                    if let Some(k) = admitted_key(op) {
                        admits.insert(k, e.seq);
                        // The numbers its earlier membership used are not this one's: it starts at 1 again (822).
                        next.remove(&k);
                    }
                    match op {
                        MemberOp::MoveHost { key, .. } => {
                            owner_steps.push(OwnerStep::Move {
                                seq: e.seq,
                                from: o.key,
                                to: *key,
                            });
                        }
                        MemberOp::Transfer { .. } => {
                            owner_steps.push(OwnerStep::Transfer { seq: e.seq });
                        }
                        _ => {}
                    }
                }
                if let Frame::ArtifactMeta { meta } = &o.payload.frame {
                    if blob::validate_meta(meta).is_ok() {
                        artifact_metas.push((o.key, meta.clone(), e.seq));
                    }
                }
                if o.payload.frame.sequenced() && o.payload.seq > 0 {
                    if o.key == me {
                        own_seq = own_seq.max(o.payload.seq);
                    } else {
                        let n = next.entry(o.key).or_insert(1);
                        *n = (*n).max(o.payload.seq + 1);
                        dated.push((o.key, e.seq, o.payload.sent_at));
                    }
                }
            }
            kept.push_back(Kept {
                seq: e.seq,
                bytes: e.entry.into_bytes(),
                only,
            });
        }
        match kept.back() {
            Some(k) if k.seq != saved.head => {
                return Err(RestoreError::Log(format!(
                    "the log ends at {} and the chat at {}",
                    k.seq, saved.head
                )));
            }
            None if saved.head != 0 => {
                return Err(RestoreError::Log("no log for a chat with entries".into()));
            }
            _ => {}
        }
        let first_seq = kept.front().map(|k| k.seq);
        let mut roster = saved.roster;
        if saved.moving.is_none() {
            roster.rebuild_earlier(saved.head, first_seq, &owner_steps);
        }
        let mut artifacts = HashMap::new();
        for (key, meta, seq) in artifact_metas {
            // The owner's own file, shared from this computer or, before a move here, from an earlier one.
            let owners = key == me
                || (roster.person(&saved.person)).is_some_and(|p| p.spoke_with(&key, seq));
            artifacts.insert(
                meta.hash.clone(),
                (meta.clone(), seq, owners && meta.from == saved.person, key),
            );
        }
        let mut rosters: Vec<(u64, Roster)> = saved
            .rosters
            .into_iter()
            .filter(|(h, r)| *h <= saved.head && r.chat_id == chat)
            .collect();
        rosters.sort_by_key(|(h, _)| *h);
        if rosters.is_empty() {
            rosters.push((saved.head, roster.clone()));
        } else {
            for (h, r) in &mut rosters {
                r.rebuild_earlier(*h, first_seq, &owner_steps);
            }
        }
        let mut peers = HashMap::new();
        for p in saved.peers {
            let ps: &mut PeerState = peers.entry(p.key).or_default();
            ps.next_seq = ps.next_seq.max(p.next_seq);
            ps.joined_at = p.joined_at.min(saved.head);
            ps.refused_upto = p.refused_upto;
            ps.latest_at = p.latest_at;
            ps.acked = p.acked.min(saved.head);
            ps.receipts = p
                .receipts
                .into_iter()
                .rev()
                .take(RECEIPTS_KEPT)
                .rev()
                .collect();
        }
        for (k, n) in next {
            let ps = peers.entry(k).or_default();
            ps.next_seq = ps.next_seq.max(n);
        }
        // The `backdated` bound from the kept log too (a save from before it has none): an entry from before the last
        // kept entry letting its signer in, or of a key no longer a person, is one every machine that took it holds
        // that key past. Never by the saved `joined_at` (832): a join the save did not know is filled with a restart's
        // head below, and read back by the next restore it turned a never-removed person's own entries into an earlier
        // membership. No such entry kept: the kept log is a suffix, so every kept entry is the current membership.
        let mut left_at = saved.left_at;
        for (k, seq, at) in dated {
            let admitted = admits.get(&k).copied().unwrap_or(0);
            match peers.get_mut(&k) {
                Some(p) if seq > admitted && roster.person_by_key(&k).is_some() => {
                    p.latest_at = Some(p.latest_at.map_or(at, |l| l.max(at)));
                }
                _ => {
                    let left = left_at.entry(k).or_insert(at);
                    *left = (*left).max(at);
                }
            }
        }
        // A join the save does not know (a save from before `joined_at`, or one without this person's state) is taken
        // from the kept roster snapshots (859); one they do not show either counts as now: fail closed. So does one
        // that is not the last kept entry letting that key in (1008): a save with a hole in its snapshots (a removal's
        // missing) reads two memberships as one, and its start is the first join.
        for person in &roster.people {
            if person.key != me && peers.get(&person.key).is_none_or(|p| p.joined_at == 0) {
                let admitted = admits.get(&person.key);
                if let Some(h) = joined_by(&rosters, &person.key).filter(|h| admitted == Some(h)) {
                    peers.entry(person.key).or_default().joined_at = h;
                }
            }
        }
        for peer in peers.values_mut() {
            if peer.joined_at == 0 {
                peer.joined_at = saved.head;
            }
        }
        // Only members and people the host is waiting for keep a peer state.
        peers.retain(|k, _| {
            roster.person_by_key(k).is_some() || saved.access.iter().any(|a| a.key == *k)
        });
        let mut s = HostSession::open(
            id,
            consent,
            ChatSpec::new(&chat, &roster.title, &saved.person, ""),
            saved.policy,
            now,
        )
        .map_err(|e| match e {
            OpenError::Consent(c) => RestoreError::Consent(c),
            OpenError::Team(_) => RestoreError::NotOurs,
        })?;
        s.roster = roster;
        s.own_seq = own_seq;
        s.log = kept;
        s.artifacts = artifacts;
        s.checked = saved.checked.into_iter().collect();
        while s.artifacts.len() > MAX_AUTHORIZED_ARTIFACTS {
            let oldest = s
                .artifacts
                .iter()
                .min_by_key(|entry| (entry.1 .1, entry.0.to_string()))
                .map(|(hash, _)| hash.clone());
            if let Some(oldest) = oldest {
                s.artifacts.remove(&oldest);
            } else {
                break;
            }
        }
        s.head = saved.head;
        s.rosters = rosters;
        s.peers = peers;
        s.held = saved.held.into_iter().take(MAX_HELD).collect();
        s.next_held = saved
            .next_held
            .max(s.held.iter().map(|h| h.id + 1).max().unwrap_or(1));
        s.join_requests = saved
            .join_requests
            .into_iter()
            .take(MAX_JOIN_REQUESTS)
            .collect();
        s.board = saved.board;
        s.join_times = saved.join_times;
        s.join_times
            .retain(|k, _| s.join_requests.iter().any(|(j, _, _)| j == k));
        s.via_invite = saved.via_invite;
        s.via_invite
            .retain(|k| s.join_requests.iter().any(|(j, _, _)| j == k));
        s.invited = saved.invited.into_iter().take(MAX_INVITED).collect();
        s.access = saved.access.into_iter().take(MAX_JOIN_REQUESTS).collect();
        s.next_request = saved
            .next_request
            .max(s.access.iter().map(|a| a.request + 1).max().unwrap_or(1));
        s.state = state;
        s.settings = saved.settings;
        s.team = saved.team;
        s.left_at = left_at;
        s.moving = saved.moving;
        Ok(s)
    }
}

#[cfg(test)]
mod pump_deadline_tests {
    use super::*;

    fn announce_file(
        host: &mut HostSession,
        member: &Identity,
        seq: u64,
        meta: BlobMeta,
        now: i64,
    ) {
        let payload = Payload {
            chat: host.roster.chat_id.clone(),
            seq,
            sent_at: now,
            frame: Frame::ArtifactMeta { meta },
        };
        let bytes = SignedEnvelope::seal(member, &payload).unwrap().to_bytes();
        host.handle(member.key(), &bytes, &mut crate::prompt::NoSink, now);
    }

    fn host_with_member(
        owner: &Identity,
        member: &Identity,
        chat: &str,
        budget: blob::InFlightBlobBudget,
    ) -> HostSession {
        let consent = Consent::acknowledge(owner, 1);
        let mut host = HostSession::open(
            owner.clone(),
            &consent,
            ChatSpec::new(chat, "Chat", "owner", "Owner"),
            Policy::default(),
            1,
        )
        .unwrap();
        host.set_in_flight_blob_budget(budget).unwrap();
        host.local_op(
            MemberOp::Admit {
                id: "member".into(),
                name: "Member".into(),
                key: member.key(),
                access: None,
            },
            2,
        )
        .unwrap();
        host
    }

    #[test]
    fn offline_unacknowledged_peer_does_not_schedule_fast_retries() {
        let id = Identity::from_seed(&[1; 32]);
        let consent = Consent::acknowledge(&id, 1);
        let mut host = HostSession::open(
            id,
            &consent,
            ChatSpec::new("chat", "Chat", "ana", "Ana"),
            Policy::default(),
            1,
        )
        .unwrap();
        let key = Identity::from_seed(&[2; 32]).key();
        let peer = PeerState {
            sent: 1,
            acked: 0,
            progress_at: 0,
            online: false,
            ..PeerState::default()
        };
        host.peers.insert(key, peer);
        assert_eq!(host.next_deadline(100_000), None);
    }

    #[test]
    fn shared_budget_rejects_aggregate_without_charging_and_duplicate_is_idempotent() {
        let budget = blob::InFlightBlobBudget::new(10);
        let owner1 = Identity::from_seed(&[11; 32]);
        let member1 = Identity::from_seed(&[12; 32]);
        let mut host1 = host_with_member(&owner1, &member1, "chat1", budget.clone());
        let bytes1 = b"123456";
        let (meta1, chunks1) =
            blob::chunk("one.txt", "text/plain", bytes1, "member", None).unwrap();
        announce_file(&mut host1, &member1, 1, meta1.clone(), 3);
        assert_eq!(budget.reserved(), 6);
        announce_file(&mut host1, &member1, 2, meta1.clone(), 4);
        assert_eq!(host1.uploads.len(), 1);
        assert_eq!(
            budget.reserved(),
            6,
            "a repeated hash must not reserve twice"
        );

        let owner2 = Identity::from_seed(&[13; 32]);
        let member2 = Identity::from_seed(&[14; 32]);
        let mut host2 = host_with_member(&owner2, &member2, "chat2", budget.clone());
        host2.set_upload_quota(5);
        let bytes2 = b"abcde";
        let (meta2, _) = blob::chunk("two.txt", "text/plain", bytes2, "member", None).unwrap();
        announce_file(&mut host2, &member2, 1, meta2.clone(), 3);
        assert!(host2.uploads.is_empty());
        assert_eq!(budget.reserved(), 6);
        assert!(host2.events.iter().any(|event| matches!(
            event,
            HostEvent::Refused {
                refusal: Refusal::Blob { .. },
                ..
            }
        )));

        for chunk in chunks1 {
            host1.on_chunk(member1.key(), chunk, 5);
        }
        assert_eq!(budget.reserved(), 0, "completion releases the reservation");
        announce_file(&mut host2, &member2, 2, meta2, 6);
        assert_eq!(
            budget.reserved(),
            5,
            "a refusal did not charge the upload quota"
        );
    }

    #[test]
    fn malformed_chunk_and_retry_exhaustion_release_host_reservations() {
        let budget = blob::InFlightBlobBudget::new(32);
        let owner = Identity::from_seed(&[21; 32]);
        let member = Identity::from_seed(&[22; 32]);
        let mut host = host_with_member(&owner, &member, "chat", budget.clone());
        let (bad_meta, mut bad_chunks) =
            blob::chunk("bad.txt", "text/plain", b"bad", "member", None).unwrap();
        announce_file(&mut host, &member, 1, bad_meta.clone(), 3);
        assert_eq!(budget.reserved(), 3);
        bad_chunks[0].data = "!!!!".into();
        host.on_chunk(member.key(), bad_chunks.remove(0), 4);
        assert_eq!(budget.reserved(), 0);

        let (meta, _) = blob::chunk("retry.txt", "text/plain", b"retry", "member", None).unwrap();
        announce_file(&mut host, &member, 2, meta, 5);
        assert_eq!(budget.reserved(), 5);
        for attempt in 1..=MAX_UPLOAD_RETRIES {
            host.tick(5 + i64::from(attempt) * WANT_RETRY_MS);
        }
        assert_eq!(budget.reserved(), 0);
        assert!(host.events.iter().any(|event| matches!(event,
            HostEvent::BlobFailed { detail, .. } if detail.contains("five requests"))));
    }

    #[test]
    fn host_progress_does_not_extend_the_absolute_transfer_lifetime() {
        let budget = blob::InFlightBlobBudget::new(70 * 1024);
        let owner = Identity::from_seed(&[41; 32]);
        let member = Identity::from_seed(&[42; 32]);
        let mut host = host_with_member(&owner, &member, "chat", budget.clone());
        let bytes = vec![7; blob::CHUNK + 1];
        let (meta, mut chunks) =
            blob::chunk("slow.txt", "text/plain", &bytes, "member", None).unwrap();
        announce_file(&mut host, &member, 1, meta, 3);
        assert_eq!(budget.reserved(), bytes.len() as u64);
        host.on_chunk(member.key(), chunks.remove(0), 4);
        assert_eq!(budget.reserved(), bytes.len() as u64);
        host.tick(3 + blob::MAX_IN_FLIGHT_TRANSFER_MS);
        assert_eq!(budget.reserved(), 0);
        assert!(host.events.iter().any(|event| matches!(event,
            HostEvent::BlobFailed { detail, .. } if detail.contains("exceeded 30 minutes"))));
    }

    #[test]
    fn host_persistence_failure_releases_completed_assembler_reservation() {
        let budget = blob::InFlightBlobBudget::new(32);
        let owner = Identity::from_seed(&[51; 32]);
        let member = Identity::from_seed(&[52; 32]);
        let mut host = host_with_member(&owner, &member, "chat", budget.clone());
        host.set_blob_store(Arc::new(UnavailableBlobStore));
        let bytes = b"persist me";
        let (meta, chunks) = blob::chunk("store.txt", "text/plain", bytes, "member", None).unwrap();
        announce_file(&mut host, &member, 1, meta, 3);
        assert_eq!(budget.reserved(), bytes.len() as u64);
        for chunk in chunks {
            host.on_chunk(member.key(), chunk, 4);
        }
        assert_eq!(budget.reserved(), 0);
        assert!(host.events.iter().any(|event| matches!(event,
            HostEvent::BlobFailed { detail, .. } if detail.contains("store poisoned"))));
    }

    #[test]
    fn host_session_drop_releases_in_flight_reservations() {
        let budget = blob::InFlightBlobBudget::new(16);
        let owner = Identity::from_seed(&[31; 32]);
        let member = Identity::from_seed(&[32; 32]);
        let mut host = host_with_member(&owner, &member, "chat", budget.clone());
        let (meta, _) = blob::chunk("held.txt", "text/plain", b"held", "member", None).unwrap();
        announce_file(&mut host, &member, 1, meta, 3);
        assert_eq!(budget.reserved(), 4);
        drop(host);
        assert_eq!(budget.reserved(), 0);
    }

    #[test]
    fn host_restore_keeps_artifact_metadata_and_bytes_outside_session_snapshot() {
        let id = Identity::from_seed(&[9; 32]);
        let consent = Consent::acknowledge(&id, 1);
        let store = Arc::new(Mutex::new(MockBlobStore::new(1024)));
        let bytes = b"persisted host artifact";
        let mut host = HostSession::open(
            id.clone(),
            &consent,
            ChatSpec::new("chat", "Chat", "ana", "Ana"),
            Policy::default(),
            1,
        )
        .unwrap();
        host.set_blob_store(store.clone());
        host.share("notes.txt", "text/plain", bytes, None, 2)
            .unwrap();
        let hash = blob::file_hash(bytes);
        assert!(
            host.blob(&hash).is_none(),
            "disk-backed session avoids its RAM cache"
        );
        let saved = host.saved();
        let log = host.log_after(0);
        drop(host);
        let mut restored = HostSession::restore(id, &consent, saved, log, 3).unwrap();
        restored.set_blob_store(store.clone());
        assert_eq!(restored.artifact_meta(&hash).unwrap().name, "notes.txt");
        let (meta, chunk) = store.lock().unwrap().read_chunk(&hash, 0).unwrap().unwrap();
        assert_eq!(meta.size, bytes.len() as u64);
        assert_eq!(chunk, bytes);
        drop(restored);
        drop(store);
    }

    #[test]
    fn completed_member_upload_requires_chat_reverification_after_restart() {
        let id = Identity::from_seed(&[9; 32]);
        let consent = Consent::acknowledge(&id, 1);
        let member = Identity::from_seed(&[2; 32]);
        let bytes: Vec<u8> = (0..(blob::CHUNK + 29)).map(|i| (i % 251) as u8).collect();
        let (meta, chunks) =
            blob::chunk("member.txt", "text/plain", &bytes, "member", None).unwrap();
        let hash = meta.hash.clone();
        let store = Arc::new(Mutex::new(MockBlobStore::new(1024 * 1024)));
        let mut host = HostSession::open(
            id.clone(),
            &consent,
            ChatSpec::new("chat", "Chat", "ana", "Ana"),
            Policy::default(),
            1,
        )
        .unwrap();
        host.set_blob_store(store.clone());
        let entry = host
            .seal(Frame::ArtifactMeta { meta: meta.clone() }, true, 2)
            .unwrap();
        let host_seq = host.append(entry, 2).unwrap();
        host.remember_artifact(meta.clone(), host_seq, false, member.key());
        let reservation = host.in_flight_budget.reserve(meta.size).unwrap();
        host.uploads.insert(
            hash.clone(),
            Upload {
                a: Assembler::new(meta.clone()).unwrap(),
                from: member.key(),
                asked: (0..chunks.len() as u32).collect(),
                asked_at: 2,
                started_at: 2,
                unanswered: 0,
                again: false,
                _reservation: reservation,
            },
        );
        for chunk in chunks {
            host.on_chunk(member.key(), chunk, 3);
        }
        assert!(host.has_chat_blob(&hash));
        assert!(host
            .events
            .iter()
            .any(|event| matches!(event, HostEvent::BlobReady { hash: got, .. } if got == &hash)));
        let saved = host.saved();
        let log = host.log_after(0);
        drop(host);
        let mut restored = HostSession::restore(id, &consent, saved, log, 4).unwrap();
        restored.set_blob_store(store.clone());
        assert!(
            !restored.has_chat_blob(&hash),
            "remote metadata alone is not proof after restart"
        );
        let (restored_meta, restored_bytes) =
            store.lock().unwrap().read_chunk(&hash, 0).unwrap().unwrap();
        assert_eq!(restored_meta.hash, hash);
        assert_eq!(restored_bytes, &bytes[..blob::CHUNK]);
        drop(restored);
        drop(store);
    }

    #[test]
    fn an_unverified_member_announcement_cannot_reuse_a_cached_hash_after_restart() {
        let id = Identity::from_seed(&[9; 32]);
        let consent = Consent::acknowledge(&id, 1);
        let bytes = b"cached in a different chat";
        let meta = blob::metadata("private.txt", "text/plain", bytes, "member", None).unwrap();
        let hash = meta.hash.clone();
        let store = Arc::new(Mutex::new(MockBlobStore::new(1024)));
        store.lock().unwrap().put(meta.clone(), bytes).unwrap();

        let mut host = HostSession::open(
            id.clone(),
            &consent,
            ChatSpec::new("chat", "Chat", "ana", "Ana"),
            Policy::default(),
            1,
        )
        .unwrap();
        host.set_blob_store(store.clone());
        let entry = host.seal(Frame::ArtifactMeta { meta }, true, 2).unwrap();
        host.append(entry, 2).unwrap();
        let saved = host.saved();
        let log = host.log_after(0);
        drop(host);
        let mut restored = HostSession::restore(id, &consent, saved, log, 3).unwrap();
        restored.set_blob_store(store.clone());
        assert!(restored.artifact_meta(&hash).is_some());
        assert!(!restored.has_chat_blob(&hash));
        drop(restored);
        drop(store);
    }

    #[test]
    fn member_signed_metadata_cannot_claim_host_authorship_on_restore() {
        let host_id = Identity::from_seed(&[9; 32]);
        let member_id = Identity::from_seed(&[2; 32]);
        let consent = Consent::acknowledge(&host_id, 1);
        let bytes = b"member signed private bytes";
        let meta = blob::metadata("claimed.txt", "text/plain", bytes, "ana", None).unwrap();
        let hash = meta.hash.clone();
        let store = Arc::new(Mutex::new(MockBlobStore::new(1024)));
        store.lock().unwrap().put(meta.clone(), bytes).unwrap();
        let mut host = HostSession::open(
            host_id.clone(),
            &consent,
            ChatSpec::new("chat", "Chat", "ana", "Ana"),
            Policy::default(),
            1,
        )
        .unwrap();
        let payload = crate::wire::Payload {
            chat: "chat".into(),
            seq: 1,
            sent_at: 2,
            frame: Frame::ArtifactMeta { meta },
        };
        let member_signed = crate::wire::SignedEnvelope::seal(&member_id, &payload).unwrap();
        host.append(member_signed, 2).unwrap();
        let saved = host.saved();
        let log = host.log_after(0);
        drop(host);
        let mut restored = HostSession::restore(host_id, &consent, saved, log, 3).unwrap();
        restored.set_blob_store(store.clone());
        assert!(restored.artifact_meta(&hash).is_some());
        assert!(!restored.has_chat_blob(&hash));
        drop(restored);
        drop(store);
    }

    #[test]
    fn artifact_authority_excludes_prejoin_and_unsent_history() {
        let id = Identity::from_seed(&[9; 32]);
        let consent = Consent::acknowledge(&id, 1);
        let mut host = HostSession::open(
            id,
            &consent,
            ChatSpec::new("chat", "Chat", "ana", "Ana"),
            Policy::default(),
            1,
        )
        .unwrap();
        let key = Identity::from_seed(&[2; 32]).key();
        let bytes = b"private artifact";
        let meta = blob::metadata("private.txt", "text/plain", bytes, "member", None).unwrap();
        let hash = meta.hash.clone();
        let store = Arc::new(Mutex::new(MockBlobStore::new(1024)));
        store.lock().unwrap().put(meta.clone(), bytes).unwrap();
        host.remember_artifact(meta.clone(), 4, false, key);
        host.set_blob_store(store.clone());
        let peer = PeerState {
            joined_at: 5,
            sent: 8,
            ..PeerState::default()
        };
        host.peers.insert(key, peer);
        assert!(
            !host.has_chat_blob(&hash),
            "a cached hash from an announcement is still unverified"
        );
        assert!(
            !host.may_serve_artifact(&key, &hash),
            "a no-history member joined later"
        );
        host.remember_artifact(meta.clone(), 7, true, key);
        assert!(
            host.may_serve_artifact(&key, &hash),
            "a new artifact has reached this peer"
        );
        let still_verified = host.verified_chat_blob(&hash);
        host.remember_artifact(meta, 8, still_verified, key);
        assert!(
            host.may_serve_artifact(&key, &hash),
            "a duplicate announcement preserves verified bytes"
        );
        host.peers.get_mut(&key).unwrap().sent = 6;
        assert!(
            !host.may_serve_artifact(&key, &hash),
            "do not serve before its log entry was sent"
        );
        drop(host);
        drop(store);
    }

    #[test]
    fn host_does_not_treat_a_poisoned_cache_entry_as_verified() {
        let id = Identity::from_seed(&[9; 32]);
        let consent = Consent::acknowledge(&id, 1);
        let bytes = b"cached content is unavailable";
        let meta = blob::metadata("notes.txt", "text/plain", bytes, "member", None).unwrap();
        let hash = meta.hash.clone();
        let mut host = HostSession::open(
            id,
            &consent,
            ChatSpec::new("chat", "Chat", "ana", "Ana"),
            Policy::default(),
            1,
        )
        .unwrap();
        host.artifacts
            .insert(hash.clone(), (meta, 1, true, host.id.key()));
        host.set_blob_store(Arc::new(UnavailableBlobStore));

        assert!(!host.verified_chat_blob(&hash));
        assert!(!host.has_chat_blob(&hash));
    }

    #[test]
    fn authorization_metadata_is_bounded_and_keeps_newest_artifacts() {
        let id = Identity::from_seed(&[9; 32]);
        let consent = Consent::acknowledge(&id, 1);
        let mut host = HostSession::open(
            id,
            &consent,
            ChatSpec::new("chat", "Chat", "ana", "Ana"),
            Policy::default(),
            1,
        )
        .unwrap();
        let mut first = String::new();
        let mut last = String::new();
        for i in 0..=MAX_AUTHORIZED_ARTIFACTS {
            let data = i.to_le_bytes();
            let meta = blob::metadata("x.txt", "text/plain", &data, "ana", None).unwrap();
            if i == 0 {
                first = meta.hash.clone();
            }
            last = meta.hash.clone();
            host.remember_artifact(meta, i as u64 + 1, true, host.id.key());
        }
        assert_eq!(host.artifacts.len(), MAX_AUTHORIZED_ARTIFACTS);
        assert!(!host.artifacts.contains_key(&first));
        assert!(host.artifacts.contains_key(&last));
    }

    #[test]
    fn a_failed_pull_is_forgotten_with_the_file() {
        let id = Identity::from_seed(&[9; 32]);
        let consent = Consent::acknowledge(&id, 1);
        let mut host = HostSession::open(
            id,
            &consent,
            ChatSpec::new("chat", "Chat", "ana", "Ana"),
            Policy::default(),
            1,
        )
        .unwrap();
        let member = Identity::from_seed(&[2; 32]).key();
        let first = blob::metadata("x.txt", "text/plain", b"first", "ana", None).unwrap();
        host.remember_artifact(first.clone(), 1, false, member);
        host.pull_failed.insert((member, first.hash.clone()));
        for i in 0..MAX_AUTHORIZED_ARTIFACTS {
            let meta =
                blob::metadata("x.txt", "text/plain", &i.to_le_bytes(), "ana", None).unwrap();
            host.remember_artifact(meta, i as u64 + 2, true, member);
        }
        assert!(!host.artifacts.contains_key(&first.hash));
        assert!(host.pull_failed.is_empty(), "{:?}", host.pull_failed);
    }
}

#[cfg(test)]
mod held_share_tests {
    use super::*;

    fn prompt(seed: u8, own: bool) -> PeerPrompt {
        PeerPrompt {
            chat_id: "c1".into(),
            message_id: "m".into(),
            agent: "claude".into(),
            from: "bo".into(),
            from_name: "Bo".into(),
            from_key: Identity::from_seed(&[seed; 32]).key(),
            billed_to: "alex".into(),
            text: "hi".into(),
            hops: 0,
            own,
            chain: vec![],
            origin_unknown: false,
            root_run: String::new(),
            settings: RunSettings::default(),
            pilot_envelope: None,
        }
    }

    #[test]
    fn a_sender_gets_its_share_and_the_whole_queue_still_has_its_cap() {
        let bo = prompt(3, false);
        let share: Vec<PeerPrompt> = (0..MAX_HELD_PER_SENDER).map(|_| bo.clone()).collect();
        assert!(!may_hold(share.iter(), &bo), "past Bo's share");
        assert!(may_hold(share[1..].iter(), &bo), "control: one under it");
        assert!(
            may_hold(share.iter(), &prompt(2, false)),
            "Ana is not crowded out"
        );
        // The machine's own person's prompts take no sender's share, but count toward the cap.
        let own: Vec<PeerPrompt> = (0..MAX_HELD - 1).map(|_| prompt(1, true)).collect();
        assert!(may_hold(own.iter(), &bo) && may_hold(own.iter(), &prompt(1, true)));
        let full: Vec<PeerPrompt> = own.iter().cloned().chain([bo.clone()]).collect();
        assert!(!may_hold(full.iter(), &prompt(1, true)));
        assert!(!may_hold(full.iter(), &prompt(2, false)));
    }
}

#[cfg(test)]
mod join_time_tests {
    use super::*;

    fn open(owner: &Identity) -> HostSession {
        let consent = Consent::acknowledge(owner, 1);
        let spec = ChatSpec::new("chat", "Chat", "ana", "Ana");
        HostSession::open(owner.clone(), &consent, spec, Policy::default(), 1).unwrap()
    }

    /// A stranger's first frame: the host holds it as a join request.
    fn knock(host: &mut HostSession, seed: u8, now: i64) -> KeyId {
        let id = Identity::from_seed(&[seed; 32]);
        let payload = Payload {
            chat: host.roster.chat_id.clone(),
            seq: 0,
            sent_at: now,
            frame: Frame::Hello {
                name: format!("P{seed}"),
                resume_after: 0,
                next_seq: 1,
                invite: None,
                person_id: None,
            },
        };
        let bytes = SignedEnvelope::seal(&id, &payload).unwrap().to_bytes();
        host.handle(id.key(), &bytes, &mut crate::prompt::NoSink, now);
        id.key()
    }

    /// 964: a host saved before join requests kept their time still loads; its request waits with no time.
    #[test]
    fn a_host_saved_before_join_times_loads_and_its_request_has_no_time() {
        let owner = Identity::from_seed(&[1; 32]);
        let mut host = open(&owner);
        let eve = knock(&mut host, 7, 5_000);
        assert_eq!(host.join_request_at(&eve), Some(5_000), "control");
        let (log, mut old) = (
            host.log_after(0),
            serde_json::to_value(host.saved()).unwrap(),
        );
        assert!(old.as_object_mut().unwrap().remove("join_times").is_some());
        let saved: HostSaved = serde_json::from_value(old).expect("the old shape loads");
        let consent = Consent::acknowledge(&owner, 1);
        let back = HostSession::restore(owner, &consent, saved, log, 9_000).unwrap();
        assert!(back.join_requests().iter().any(|(k, _, _)| *k == eve));
        assert_eq!(back.join_request_at(&eve), None);
    }

    /// 964: a request that is answered (yes or no) takes its time with it; a new save round-trips the rest.
    #[test]
    fn an_answered_join_request_drops_its_time() {
        let owner = Identity::from_seed(&[1; 32]);
        let mut host = open(&owner);
        let (eve, bo, cy) = (
            knock(&mut host, 7, 5_000),
            knock(&mut host, 8, 6_000),
            knock(&mut host, 9, 7_000),
        );
        knock(&mut host, 9, 8_000);
        assert_eq!(host.join_request_at(&cy), Some(7_000), "asking again");
        assert_eq!(host.saved().join_times.len(), 3, "control");
        assert!(host.refuse_join(&eve, 8_100));
        host.admit(&bo, 8_200).unwrap();
        let saved = host.saved();
        assert_eq!(saved.join_times, BTreeMap::from([(cy, 7_000)]));
        let again: HostSaved =
            serde_json::from_value(serde_json::to_value(&saved).unwrap()).unwrap();
        assert_eq!(again, saved);
    }
}

#[cfg(test)]
mod read_tests {
    use super::*;
    use crate::read::{ReadRefused, ReadReply, ReadWant};

    fn open(owner: &Identity) -> HostSession {
        let consent = Consent::acknowledge(owner, 1);
        let spec = ChatSpec::new("chat", "Chat", "ana", "Ana");
        HostSession::open(owner.clone(), &consent, spec, Policy::default(), 1).unwrap()
    }

    fn knock(host: &mut HostSession, seed: u8, now: i64) -> KeyId {
        let id = Identity::from_seed(&[seed; 32]);
        let payload = Payload {
            chat: host.roster.chat_id.clone(),
            seq: 0,
            sent_at: now,
            frame: Frame::Hello {
                name: format!("P{seed}"),
                resume_after: 0,
                next_seq: 1,
                invite: None,
                person_id: None,
            },
        };
        let bytes = SignedEnvelope::seal(&id, &payload).unwrap().to_bytes();
        host.handle(id.key(), &bytes, &mut crate::prompt::NoSink, now);
        id.key()
    }

    fn member_frame(member: &Identity, host: &HostSession, frame: Frame, at: i64) -> Vec<u8> {
        SignedEnvelope::seal(
            member,
            &Payload {
                chat: host.roster.chat_id.clone(),
                seq: 0,
                sent_at: at,
                frame,
            },
        )
        .unwrap()
        .to_bytes()
    }

    #[test]
    fn coding_control_is_signed_and_cannot_be_replayed() {
        let owner = Identity::from_seed(&[1; 32]);
        let member = Identity::from_seed(&[2; 32]);
        let mut host = open(&owner);
        let k = knock(&mut host, 2, 5000);
        host.admit(&k, 5100).unwrap();
        host.take_events();
        let bytes = member_frame(
            &member,
            &host,
            Frame::SessionRequest {
                request: "stop".into(),
            },
            6000,
        );
        let late = member_frame(
            &member,
            &host,
            Frame::SessionRequest {
                request: "late".into(),
            },
            5500,
        );
        host.handle(k, &late, &mut crate::prompt::NoSink, 9500);
        assert!(!host
            .take_events()
            .iter()
            .any(|e| matches!(e, HostEvent::SessionRequest { .. })));
        for _ in 0..2 {
            host.handle(k, &bytes, &mut crate::prompt::NoSink, 6000);
        }
        assert_eq!(
            host.take_events()
                .iter()
                .filter(|e| matches!(e,HostEvent::SessionRequest{key,..} if *key==k))
                .count(),
            1
        );
    }

    #[test]
    fn a_members_read_want_surfaces_and_the_reply_goes_to_that_member() {
        let owner = Identity::from_seed(&[1; 32]);
        let member = Identity::from_seed(&[2; 32]);
        let mut host = open(&owner);
        let k = knock(&mut host, 2, 5_000);
        host.admit(&k, 5_100).unwrap();
        host.take_events();

        host.handle(
            k,
            &member_frame(
                &member,
                &host,
                Frame::ReadWant {
                    want: ReadWant::Brain {
                        req: "r".into(),
                        query: "q".into(),
                        limit: 2,
                    },
                },
                6_000,
            ),
            &mut crate::prompt::NoSink,
            6_000,
        );
        assert!(host
            .take_events()
            .iter()
            .any(|e| matches!(e, HostEvent::ReadWant { key, .. } if *key == k)));

        host.handle(
            k,
            &member_frame(
                &member,
                &host,
                Frame::ReadWant {
                    want: ReadWant::Brain {
                        req: String::new(),
                        query: "q".into(),
                        limit: 1,
                    },
                },
                6_100,
            ),
            &mut crate::prompt::NoSink,
            6_100,
        );
        assert!(host.take_events().iter().any(|e| matches!(
            e,
            HostEvent::Dropped { from, why } if *from == k && why.contains("read")
        )));

        let before = host.direct.get(&k).map(VecDeque::len).unwrap_or(0);
        host.send_read_reply(k, ReadReply::refused("r", ReadRefused::NoGrant), 6_200);
        assert_eq!(
            host.direct.get(&k).map(VecDeque::len).unwrap_or(0),
            before + 1,
            "the reply queued to that member"
        );
        host.send_read_want(
            k,
            ReadWant::SessionSearch {
                req: "s".into(),
                query: "x".into(),
                limit: 1,
            },
            6_300,
        );
        assert_eq!(
            host.direct.get(&k).map(VecDeque::len).unwrap_or(0),
            before + 2
        );
        host.send_read_want(
            k,
            ReadWant::SessionSearch {
                req: String::new(),
                query: "x".into(),
                limit: 1,
            },
            6_400,
        );
        assert_eq!(
            host.direct.get(&k).map(VecDeque::len).unwrap_or(0),
            before + 2,
            "an invalid want goes nowhere"
        );
    }
}

#[cfg(test)]
mod reserved_id_tests {
    /// A joiner never gets the id "me", whatever it asks for or its name makes.
    #[test]
    fn a_joiner_is_never_me() {
        let key = crate::id::Identity::from_seed(&[7; 32]).key();
        for asked in ["me", "Me", " me ", "ME"] {
            assert!(
                !super::join_id(Some(asked.into()), "Ada", &key)
                    .trim()
                    .eq_ignore_ascii_case("me"),
                "{asked:?}"
            );
        }
        assert_ne!(super::join_id(None, "Me", &key), "me");
        assert_eq!(super::join_id(Some("ada".into()), "Ada", &key), "ada");
    }
}

#[cfg(test)]
mod pilot_envelope_wire_tests {
    use super::*;
    use crate::pilot::{PilotEnvelope, PilotRoute, SignedPilotEnvelope};
    use crate::prompt::VecSink;
    use sequence_core::approval::Mode;
    use sequence_core::group::{AgentOrigin, ChatMember};

    const PILOT_UUID: &str = "0193a8b2-0000-7000-8000-000000000001";

    fn setup() -> (HostSession, Identity, Identity, Identity) {
        let host_id = Identity::from_seed(&[1; 32]);
        let mac_id = Identity::from_seed(&[2; 32]);
        let other_id = Identity::from_seed(&[3; 32]);
        let consent = Consent::acknowledge(&host_id, 1);
        let spec = ChatSpec::new("chat-1", "Devices", "pc", "PC");
        let mut host =
            HostSession::open(host_id.clone(), &consent, spec, Policy::default(), 1).unwrap();
        host.local_op(
            MemberOp::AddAgent {
                member: ChatMember::agent(
                    "claude",
                    "Claude",
                    "claude",
                    AgentOrigin::AddedBy { by: "pc".into() },
                ),
                attribution: None,
            },
            2,
        )
        .unwrap();
        let hello = Payload {
            chat: "chat-1".into(),
            seq: 0,
            sent_at: 3,
            frame: Frame::Hello {
                name: "Mac".into(),
                resume_after: 0,
                next_seq: 1,
                invite: None,
                person_id: Some("mac".into()),
            },
        };
        let bytes = SignedEnvelope::seal(&mac_id, &hello).unwrap().to_bytes();
        let mut sink = VecSink::default();
        host.handle(mac_id.key(), &bytes, &mut sink, 3);
        host.admit(&mac_id.key(), 4).unwrap();
        host.take_events();
        host.direct.remove(&mac_id.key());
        (host, host_id, mac_id, other_id)
    }

    fn base_pilot(target_key: KeyId, msg_id: &str) -> PilotEnvelope {
        PilotEnvelope {
            chat_id: "chat-1".into(),
            message_id: msg_id.into(),
            target_key,
            route: PilotRoute::Pilot,
            pilot_id: Some(PILOT_UUID.into()),
            name: "Scout".into(),
            instructions: "Be concise.".into(),
            provider: "claude".into(),
            model: "claude-sonnet-4-6".into(),
            effort: None,
            mode: Mode::Auto,
            allowed_tools: None,
            skills: vec![],
            memory_slice: vec![],
            origin_thread: Some(7),
            origin_thread_uid: None,
            origin_title: None,
            work_folder: Some("/tmp/repo".into()),
        }
    }

    fn chat_frame(
        signer: &Identity,
        seq: u64,
        msg_id: &str,
        msg: MessageKind,
        mentions: Vec<String>,
        pilot_envelope: Option<SignedPilotEnvelope>,
        now: i64,
    ) -> Vec<u8> {
        let p = Payload {
            chat: "chat-1".into(),
            seq,
            sent_at: now,
            frame: Frame::Chat {
                env: Envelope {
                    v: 1,
                    id: msg_id.into(),
                    chat_id: "chat-1".into(),
                    from: "mac".into(),
                    sent_at: now,
                    reply_to: None,
                    body: EnvelopeBody::Text {
                        text: "@claude check".into(),
                        mentions,
                    },
                },
                hops: 0,
                msg,
                run: None,
                chain: vec![],
                attribution: vec![],
                pilot_envelope,
            },
        };
        SignedEnvelope::seal(signer, &p).unwrap().to_bytes()
    }

    fn last_receipt(host: &mut HostSession, peer: &KeyId) -> Option<Receipt> {
        host.direct
            .remove(peer)
            .unwrap_or_default()
            .into_iter()
            .find_map(
                |bytes| match SignedEnvelope::open(&bytes).ok()?.payload.frame {
                    Frame::Receipt { receipt } => Some(receipt),
                    _ => None,
                },
            )
    }

    #[test]
    fn host_refuses_bad_pilot_envelopes_before_log_and_accepts_valid_one() {
        let (mut host, host_id, mac_id, other_id) = setup();
        let mut sink = VecSink::default();
        let head_before = host.head();

        let good_1 = SignedPilotEnvelope::seal(&mac_id, &base_pilot(host_id.key(), "m-1")).unwrap();
        let mut tampered = good_1.clone();
        tampered.body = tampered.body.replace("\"auto\"", "\"skip\"");
        let bytes = chat_frame(
            &mac_id,
            1,
            "m-1",
            MessageKind::Prompt,
            vec!["claude".into()],
            Some(tampered),
            10,
        );
        host.handle(mac_id.key(), &bytes, &mut sink, 10);
        assert_eq!(
            last_receipt(&mut host, &mac_id.key()).map(|r| r.state),
            Some(ReceiptState::Refused {
                refusal: Refusal::BadPilotEnvelope
            })
        );
        assert_eq!(host.head(), head_before, "refused frame must not be logged");
        assert!(sink.0.is_empty());

        let wrong_signer =
            SignedPilotEnvelope::seal(&other_id, &base_pilot(host_id.key(), "m-2")).unwrap();
        let bytes = chat_frame(
            &mac_id,
            2,
            "m-2",
            MessageKind::Prompt,
            vec!["claude".into()],
            Some(wrong_signer),
            11,
        );
        host.handle(mac_id.key(), &bytes, &mut sink, 11);
        assert_eq!(
            last_receipt(&mut host, &mac_id.key()).map(|r| r.state),
            Some(ReceiptState::Refused {
                refusal: Refusal::BadPilotEnvelope
            })
        );

        let cross_chat = SignedPilotEnvelope::seal(
            &mac_id,
            &PilotEnvelope {
                chat_id: "other-chat".into(),
                ..base_pilot(host_id.key(), "m-3")
            },
        )
        .unwrap();
        let bytes = chat_frame(
            &mac_id,
            3,
            "m-3",
            MessageKind::Prompt,
            vec!["claude".into()],
            Some(cross_chat),
            12,
        );
        host.handle(mac_id.key(), &bytes, &mut sink, 12);
        assert_eq!(
            last_receipt(&mut host, &mac_id.key()).map(|r| r.state),
            Some(ReceiptState::Refused {
                refusal: Refusal::BadPilotEnvelope
            })
        );

        let bytes = chat_frame(
            &mac_id,
            4,
            "m-4",
            MessageKind::Prompt,
            vec!["claude".into()],
            Some(good_1),
            13,
        );
        host.handle(mac_id.key(), &bytes, &mut sink, 13);
        assert_eq!(
            last_receipt(&mut host, &mac_id.key()).map(|r| r.state),
            Some(ReceiptState::Refused {
                refusal: Refusal::BadPilotEnvelope
            })
        );

        for bad_target in [other_id.key(), mac_id.key()] {
            let seq = if bad_target == other_id.key() { 5 } else { 6 };
            let mid = format!("m-{seq}");
            let cross_target =
                SignedPilotEnvelope::seal(&mac_id, &base_pilot(bad_target, &mid)).unwrap();
            let bytes = chat_frame(
                &mac_id,
                seq,
                &mid,
                MessageKind::Prompt,
                vec!["claude".into()],
                Some(cross_target),
                13 + seq as i64,
            );
            host.handle(mac_id.key(), &bytes, &mut sink, 13 + seq as i64);
            assert_eq!(
                last_receipt(&mut host, &mac_id.key()).map(|r| r.state),
                Some(ReceiptState::Refused {
                    refusal: Refusal::BadPilotEnvelope
                })
            );
        }

        let stripped_body = crate::json_to_string(&PilotEnvelope {
            pilot_id: None,
            ..base_pilot(host_id.key(), "m-7")
        })
        .unwrap();
        let stripped = SignedPilotEnvelope::sign_body(&mac_id, stripped_body).unwrap();
        let bytes = chat_frame(
            &mac_id,
            7,
            "m-7",
            MessageKind::Prompt,
            vec!["claude".into()],
            Some(stripped),
            20,
        );
        host.handle(mac_id.key(), &bytes, &mut sink, 20);
        assert_eq!(
            last_receipt(&mut host, &mac_id.key()).map(|r| r.state),
            Some(ReceiptState::Refused {
                refusal: Refusal::BadPilotEnvelope
            })
        );

        let ch_env = SignedPilotEnvelope::seal(&mac_id, &base_pilot(host_id.key(), "m-8")).unwrap();
        let bytes = chat_frame(
            &mac_id,
            8,
            "m-8",
            MessageKind::Channel,
            vec!["claude".into()],
            Some(ch_env),
            21,
        );
        host.handle(mac_id.key(), &bytes, &mut sink, 21);
        assert_eq!(
            last_receipt(&mut host, &mac_id.key()).map(|r| r.state),
            Some(ReceiptState::Refused {
                refusal: Refusal::BadPilotEnvelope
            })
        );
        assert_eq!(host.head(), head_before, "none of the 8 bad frames logged");
        assert!(sink.0.is_empty());

        let valid = SignedPilotEnvelope::seal(&mac_id, &base_pilot(host_id.key(), "m-9")).unwrap();
        let bytes = chat_frame(
            &mac_id,
            9,
            "m-9",
            MessageKind::Prompt,
            vec!["claude".into()],
            Some(valid.clone()),
            22,
        );
        host.handle(mac_id.key(), &bytes, &mut sink, 22);
        assert_eq!(
            last_receipt(&mut host, &mac_id.key()).map(|r| r.state),
            Some(ReceiptState::Delivered)
        );
        assert_eq!(sink.0.len(), 1);
        assert_eq!(sink.0[0].pilot_envelope.as_ref(), Some(&valid));

        // Frame::Chat::run stays unconditionally refused with Refusal::HostSettings even with a valid pilot_envelope.
        let valid_10 =
            SignedPilotEnvelope::seal(&mac_id, &base_pilot(host_id.key(), "m-10")).unwrap();
        let with_run = SignedEnvelope::seal(
            &mac_id,
            &Payload {
                chat: "chat-1".into(),
                seq: 10,
                sent_at: 23,
                frame: Frame::Chat {
                    env: Envelope {
                        v: 1,
                        id: "m-10".into(),
                        chat_id: "chat-1".into(),
                        from: "mac".into(),
                        sent_at: 23,
                        reply_to: None,
                        body: EnvelopeBody::Text {
                            text: "@claude check".into(),
                            mentions: vec!["claude".into()],
                        },
                    },
                    hops: 0,
                    msg: MessageKind::Prompt,
                    run: Some(RunSettings::default()),
                    chain: vec![],
                    attribution: vec![],
                    pilot_envelope: Some(valid_10),
                },
            },
        )
        .unwrap()
        .to_bytes();
        host.handle(mac_id.key(), &with_run, &mut sink, 23);
        assert_eq!(
            last_receipt(&mut host, &mac_id.key()).map(|r| r.state),
            Some(ReceiptState::Refused {
                refusal: Refusal::HostSettings
            })
        );
    }
}
