//! A member's machine: talks to the host, keeps an outbox until each frame has its receipt, applies the host's
//! log in order (resuming after a reconnect from the last entry it has), and runs its own agents for the chat on
//! its own plan when a log entry @-mentions them. It shows the host's streamed runs (resuming them after a
//! reconnect), streams its own agents' runs to the host, adds files and fetches the files others added.
use crate::approvals::{check_note, ApprovalBook, ApprovalNote, OpenApproval};
use crate::blob::{self, Assembler, BlobChunk, BlobError, BlobMeta, BlobStore, BlobWant, Preview};
#[cfg(test)]
use crate::blob_store::{MockBlobStore, UnavailableBlobStore};
use crate::board::{Board, BoardOp};
use crate::consent::{Consent, ConsentError};
use crate::guard::LoopGuard;
use crate::history::{HistoryItem, Past};
use crate::id::{Identity, KeyId};
use crate::policy::Policy;
use crate::prompt::{
    route_mentions, Local, PeerPrompt, PromptSink, Route as PromptRoute, RunSettings,
};
use crate::read::{ReadReply, ReadWant};
use crate::roster::{Change, MemberOp, Roster};
use crate::stream::{Accepted, Flow, Out, PeerOutcome, StreamConfig, StreamReceiver, Streamer};
use crate::team::Team;
use crate::transport::{LinkEvent, PeerAddr, Received, Route, Transport, TransportError};
use crate::wire::{
    has_unicode_tag_chars, places_shape_ok, valid_emoji, ApprovalNotice, ApprovalRecord, DocCursor,
    DocUpdate, Frame, HoldWhy, MessageKind, Opened, Payload, Presence, Receipt, ReceiptState,
    Refusal, RunReceipt, SignedEnvelope, TeamNote, MAX_TEXT_BYTES, MAX_THREAD_PEOPLE,
    TEAM_TEXT_MAX, TEAM_TOPIC_MAX, TEAM_UID_MAX,
};
use crate::workspace::WorkspaceStatus;
use sequence_core::group::{Envelope, EnvelopeBody};
#[cfg(test)]
use sequence_core::sync::Mutex;
use sequence_core::AgentEvent;
use std::cmp::Ordering;
use std::collections::{BTreeMap, BTreeSet, HashMap, VecDeque};
use std::sync::Arc;

/// Sequenced frames in flight to the host before new ones wait (backpressure on the sender).
pub const OUTBOX_WINDOW: usize = 32;
/// Most frames waiting in the outbox at all; `send_*` refuses beyond this.
pub const OUTBOX_MAX: usize = 1024;
/// Log entries that arrived early, kept until the gap before them fills.
pub const EARLY_MAX: usize = 1024;
/// A sequenced frame without a receipt for this long is sent again (the host answers repeats from its cache).
pub const OUTBOX_RESEND_MS: i64 = 2_000;
/// A Hello without a Welcome for this long is sent again.
pub const HELLO_RETRY_MS: i64 = 2_000;
/// Runs from the host shown at once; the oldest finished one is forgotten past this.
pub const MAX_STREAMS: usize = 64;
/// This machine's own runs streaming to the host at once.
pub const MAX_OWN_RUNS: usize = 8;
/// Bytes of this machine's own files kept to answer the host's chunk requests.
pub const MAX_UPLOAD_BYTES: u64 = 100 * 1024 * 1024;
/// Downloaded files kept in memory.
pub const DOWNLOAD_CACHE: u64 = 128 * 1024 * 1024;

#[derive(Debug, Clone, PartialEq)]
pub enum MemberEvent {
    SessionReply {
        reply: String,
    },
    Welcome {
        epoch: u64,
    },
    /// The owner moved the chat to another of their computers (`MemberOp::MoveHost`): this machine talks to `host`
    /// now, from where it was in the log; `addr` is where the move said it can be reached ([`Roster::host_addr`]).
    HostFollowed {
        host: KeyId,
        addr: Option<PeerAddr>,
    },
    Receipt {
        of: u64,
        state: ReceiptState,
    },
    /// A chat text in host order: plain talk or an agent prompt.
    Message {
        host_seq: u64,
        from: String,
        text: String,
        mentions: Vec<String>,
        kind: MessageKind,
        /// The sender's clock when they sent it (Unix ms): for display, never for ordering.
        at: i64,
    },
    /// A side thread this person is in (only its people get it).
    Thread {
        host_seq: u64,
        from: String,
        with: Vec<String>,
        text: String,
    },
    /// One agent event sent as a chat message.
    Agent {
        host_seq: u64,
        from: String,
        event: AgentEvent,
    },
    Roster {
        changes: Vec<Change>,
    },
    Delivered {
        prompt: PeerPrompt,
    },
    Held {
        held: u64,
        prompt: PeerPrompt,
        /// `sink_unavailable`: this machine could not take it (no project folder here, say); `awaiting_owner`: this
        /// person decides (their policy holds it, or the risk notice is not acknowledged here).
        why: HoldWhy,
    },
    PromptRefused {
        agent: String,
        from: String,
    },
    LoopStopped {
        agent: String,
        from: String,
    },
    Presence {
        presence: Presence,
    },
    /// Where a member is in one of the chat's shared docs.
    DocCursor {
        cursor: DocCursor,
    },
    Workspace {
        status: WorkspaceStatus,
    },
    Approval {
        notice: ApprovalNotice,
    },
    ApprovalRecord {
        record: ApprovalRecord,
    },
    /// Entries `from..=to` are gone from the host's log; this machine never sees them.
    Missed {
        from: u64,
        to: u64,
    },
    Ended {
        why: Ended,
    },
    Dropped {
        why: String,
    },
    /// New events of a run streamed by the host (its own agent's, or another member's re-streamed).
    Stream {
        run: String,
        agent: String,
        events: Vec<AgentEvent>,
        outcome: Option<PeerOutcome>,
        terminal: bool,
        /// The terminal batch said the runner's stream refused events mid-run.
        stream_broke: bool,
    },
    /// The whole run so far: replace what was shown (after missing batches the host no longer kept).
    StreamReset {
        run: String,
        agent: String,
        events: Vec<AgentEvent>,
        outcome: Option<PeerOutcome>,
        terminal: bool,
        /// The terminal snapshot said the runner's stream refused events mid-run.
        stream_broke: bool,
    },
    /// A member added a file (from the log). Fetch it with `fetch`.
    Artifact {
        host_seq: u64,
        meta: BlobMeta,
    },
    /// A team-memory note in host order (from the log): every machine materializes the same brain.
    TeamNote {
        host_seq: u64,
        note: TeamNote,
    },
    /// A shared doc's edit in host order (from the log, this machine's own too): every machine merges it.
    DocUpdate {
        host_seq: u64,
        doc: DocUpdate,
    },
    /// A run's receipt in host order (from the log, this machine's own too), under its runner's signature.
    RunReceipt {
        host_seq: u64,
        receipt: RunReceipt,
    },
    /// The host's Welcome replaced [`MemberSession::board`] whole.
    BoardReset,
    /// A task board change by person `by` in host order, folded into [`MemberSession::board`].
    Board {
        host_seq: u64,
        by: String,
        op: BoardOp,
    },
    BlobReady {
        hash: String,
    },
    BlobFailed {
        hash: String,
        detail: String,
    },
    /// The chat's history from before this person joined, a page at a time (display only: nothing in it runs).
    History {
        items: Vec<Past>,
    },
    /// This person may not see the history from before they joined.
    HistoryDenied,
    /// The host asks this computer for a read of its own memory (device chats: the person's other machine). The
    /// app answers with `send_read_reply` after its own grant check — pairing alone never grants one.
    ReadWant {
        want: ReadWant,
    },
    /// The host's answer to a want this machine sent.
    ReadReply {
        reply: ReadReply,
    },
    /// A note on the thread of an approval waiting in the chat (this person's own notes too, once the host logged
    /// them). Talk only: it answers nothing.
    ApprovalNote {
        host_seq: u64,
        run: String,
        id: String,
        from: String,
        text: String,
    },
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(tag = "why", rename_all = "snake_case")]
pub enum Ended {
    /// This member was removed or left.
    Removed,
    Deleted,
    /// Ownership moved to `host`; reconnect there.
    HostMoved {
        host: KeyId,
    },
    /// The join was refused.
    JoinRefused {
        refusal: Refusal,
    },
}

#[derive(Debug)]
struct Pending {
    seq: u64,
    bytes: Vec<u8>,
    sent: bool,
    sent_at: i64,
    /// This machine's `upto` when it wrote the frame (0 once restored): the host stores the frame past it.
    upto: u64,
}

/// Most frames whose log entry a save keeps (newest first), for the second receipts still to come about them.
pub const STORED_SAVED: usize = 1024;

/// File announcements remembered across a restart (to fetch them later), newest kept.
pub const SAVED_METAS: usize = 256;

/// How far this machine has taken one signer's entries one way, from fields the signer signed: the
/// furthest `seq`, the furthest `sent_at`, and how far in time the signer's other sessions reached. A signer numbers
/// from 1 again only in a new session (a person let in again, a host that lost its state), which starts later on its
/// own clock. So an entry is taken when its number is past the mark, or when its time is past every time taken (a
/// new session), and never when its time is not past the other sessions'. Once taken, an entry is at or behind the
/// mark in both, so a host cannot replay it under another log number, whatever the clocks do.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Mark {
    seq: u64,
    at: i64,
    other: Option<i64>,
}

impl Mark {
    /// Take `(seq, at)` if it lies past `mark` in `dir`: `Greater` for the live log, `Less` for history pages, which
    /// come newest first. `seq` 0 is an unsequenced frame, never a log entry.
    fn take(mark: &mut Option<Mark>, seq: u64, at: i64, dir: Ordering) -> bool {
        let past = |a: i64, b: i64| a.cmp(&b) == dir;
        if seq == 0 {
            return false;
        }
        let Some(m) = mark else {
            *mark = Some(Mark {
                seq,
                at,
                other: None,
            });
            return true;
        };
        if m.other.is_some_and(|o| !past(at, o)) {
            return false;
        }
        if seq.cmp(&m.seq) == dir {
            m.seq = seq;
            if past(at, m.at) {
                m.at = at;
            }
        } else if past(at, m.at) {
            *m = Mark {
                seq,
                at,
                other: Some(m.at),
            };
        } else {
            return false;
        }
        true
    }

    /// Make `mark` refuse `(seq, at)` in `dir` too, as an entry taken the other way. A first entry seeds it; one from
    /// another session (its number past the mark, its time not) only moves the time the mark's entries must be past.
    /// One whose time is past the mark and its number not is of the mark's session, never a later one (live entries come
    /// after every page's in the log), so its signer's clock stepped back: it moves the mark's time only.
    fn cover(mark: &mut Option<Mark>, seq: u64, at: i64, dir: Ordering) {
        let mut taken = *mark;
        if !Mark::take(&mut taken, seq, at, dir) {
            return;
        }
        match mark {
            Some(m) if at.cmp(&m.at) != dir => {
                m.other = Some(
                    m.other
                        .map_or(at, |o| if at.cmp(&o) == dir { at } else { o }),
                );
            }
            Some(m) if seq.cmp(&m.seq) != dir => m.at = at,
            _ => *mark = taken,
        }
    }
}

/// One signer's marks in the live log and in the history pages. Each covers what the other took, so a signed entry is
/// taken once in all: a page cannot show again what came live, and live cannot run what a page showed.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Seen {
    live: Option<Mark>,
    past: Option<Mark>,
    /// The signer was a person of the chat, in this machine's roster, when one of its entries was taken: its mark is never
    /// let go, whatever roster a Welcome brings later.
    #[serde(default)]
    known: bool,
}

impl Seen {
    /// Take `(seq, at)` live (`Greater`) or from a history page (`Less`).
    fn take(&mut self, seq: u64, at: i64, dir: Ordering) -> bool {
        let (mark, other) = if dir == Ordering::Greater {
            (&mut self.live, &mut self.past)
        } else {
            (&mut self.past, &mut self.live)
        };
        if !Mark::take(mark, seq, at, dir) {
            return false;
        }
        Mark::cover(other, seq, at, dir.reverse());
        true
    }
}

/// A joined chat as the app keeps it between runs: the roster, the log position, this machine's own sequence and the
/// frames still waiting for their receipt (so nothing written is lost and nothing is sent under a used number).
/// Nothing secret: an invite link's secret is not kept (a machine that restarts before it is let in asks again).
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct MemberSaved {
    pub v: u32,
    pub person: String,
    pub name: String,
    pub chat_id: String,
    pub host: KeyId,
    pub roster: Option<Roster>,
    pub policy: Policy,
    pub seq: u64,
    /// `(seq, signed envelope)` of each frame without its receipt yet.
    pub outbox: Vec<(u64, String)>,
    pub upto: u64,
    pub held: Vec<(u64, PeerPrompt)>,
    pub next_held: u64,
    /// Held prompts this machine could not take (`HoldWhy::SinkUnavailable`); every other one waits for this person.
    #[serde(default)]
    pub held_unavailable: Vec<u64>,
    #[serde(default)]
    pub ended: Option<Ended>,
    pub joined: bool,
    pub settings: BTreeMap<String, RunSettings>,
    #[serde(default)]
    pub history_floor: Option<u64>,
    #[serde(default)]
    pub history_done: bool,
    /// The chat's task board as of `upto`. A save from before it has none.
    #[serde(default)]
    pub board: Board,
    #[serde(default)]
    pub board_at: u64,
    #[serde(default)]
    pub share_activity: Option<bool>,
    #[serde(default)]
    pub metas: Vec<BlobMeta>,
    /// Each signer's entries taken so far. A save from before it has none: replay protection starts at
    /// the first entry after the upgrade.
    #[serde(default)]
    pub seen: BTreeMap<KeyId, Seen>,
    /// Each answered frame's log entry (the newest [`STORED_SAVED`]), so a second receipt after a restart still applies.
    #[serde(default)]
    pub stored: BTreeMap<u64, u64>,
}

pub struct MemberSession {
    id: Identity,
    person: String,
    name: String,
    chat_id: String,
    host: KeyId,
    invite: Option<String>,
    roster: Option<Roster>,
    policy: Policy,
    /// The keys this machine's person trusts (friends and teammates), set by the app; not saved.
    trusted: Option<BTreeSet<KeyId>>,
    loops: LoopGuard,
    seq: u64,
    outbox: VecDeque<Pending>,
    not_before: i64,
    upto: u64,
    /// Log entries that came before the gap in front of them filled; `None` is a skip (a thread for others).
    early: BTreeMap<u64, (Option<SignedEnvelope>, i64)>,
    /// Frames that go before the outbox; `true` marks one a Hello or a lost link must not drop (`hold_refused`: the
    /// host never sends that entry again, so a report dropped is never made).
    control: VecDeque<(bool, Vec<u8>)>,
    online: bool,
    need_ack: bool,
    receipts: BTreeMap<u64, ReceiptState>,
    /// The log entry each frame is stored at, from its first receipt: a later receipt must name the same one.
    stored: BTreeMap<u64, u64>,
    held: Vec<(u64, PeerPrompt)>,
    next_held: u64,
    held_unavailable: Vec<u64>,
    ended: Option<Ended>,
    /// This key has been in the roster (so leaving it means removal, not a pending join).
    joined: bool,
    /// When the last Hello was queued, until its Welcome (or a receipt about it) arrives.
    hello_at: Option<i64>,
    events: Vec<MemberEvent>,
    stream_cfg: StreamConfig,
    streams: HashMap<String, StreamReceiver>,
    /// Runs owing the host a cursor (and whether to ask for a resend).
    cursors_due: BTreeMap<String, bool>,
    own_runs: HashMap<String, (Streamer, Flow)>,
    uploads: HashMap<String, Vec<BlobChunk>>,
    /// Each offered file's size, and the machine-wide outbound budget it holds while staged in memory.
    upload_held: HashMap<String, (u64, Option<blob::BlobReservation>)>,
    outbound_budget: blob::InFlightBlobBudget,
    upload_bytes: u64,
    metas: HashMap<String, BlobMeta>,
    downloads: HashMap<String, Download>,
    files: BlobStore,
    disk_blobs: Option<Arc<dyn blob::BlobPersistence>>,
    in_flight_budget: blob::InFlightBlobBudget,
    /// This machine's acknowledgement of the risk notice: needed to connect an agent, and to run others' prompts.
    consent: Option<Consent>,
    /// Permission mode, model and effort per agent of this machine, as this person set them.
    settings: BTreeMap<String, RunSettings>,
    /// Team chains this machine holds (for `BotGrant::Team` checks on calls to its agents, 368).
    teams: BTreeMap<String, Team>,
    /// The oldest log entry this machine knows (its join, then the oldest history page), whether the history before
    /// it is done, and when the last page was asked for.
    history_floor: Option<u64>,
    history_done: bool,
    history_asked: Option<i64>,
    board: Board,
    /// The host's entry a Welcome's board was as of: board entries up to it are in the board already.
    board_at: u64,
    /// Whether this chat may see this person's activity (`Presence::doing`): set by the app when everyone in the chat
    /// is a friend or teammate; `None` means only in a team chat (everyone there is a teammate).
    share_activity: Option<bool>,
    /// Approvals waiting in the chat's runs as the host streams them (this machine's own runs under the host's name for
    /// them), and their threads. Not saved: a restart ends every run.
    approvals: ApprovalBook,
    seen: BTreeMap<KeyId, Seen>,
    /// A roster change was dropped as a replay and a Hello sent: no later entry is applied until a Welcome brings the
    /// host's roster as of that change (one applied first would make that Welcome an older roster, thrown away).
    resync: bool,
}

struct Download {
    a: Assembler,
    asked: Vec<u32>,
    at: i64,
    started_at: i64,
    tries: u8,
    _reservation: blob::BlobReservation,
}

impl MemberSession {
    /// Uses the machine-wide persisted blob cache. Standalone sessions retain their bounded in-memory cache.
    pub fn set_blob_store(&mut self, store: Arc<dyn blob::BlobPersistence>) {
        self.disk_blobs = Some(store);
    }

    /// Replaces the standalone budget before this session starts receiving files.
    pub fn set_in_flight_blob_budget(
        &mut self,
        budget: blob::InFlightBlobBudget,
    ) -> Result<(), &'static str> {
        if !self.downloads.is_empty() {
            return Err("cannot replace an in-flight blob budget while downloads are active");
        }
        self.in_flight_budget = budget;
        Ok(())
    }

    /// Replaces the standalone outbound budget (files staged in memory for the host) with the machine's shared one,
    /// before this session shares anything.
    pub fn set_outbound_blob_budget(
        &mut self,
        budget: blob::InFlightBlobBudget,
    ) -> Result<(), &'static str> {
        if self.upload_held.values().any(|(_, r)| r.is_some()) {
            return Err("cannot replace the outbound blob budget while files are staged");
        }
        self.outbound_budget = budget;
        Ok(())
    }

    /// Withdraw a file this machine shared: its staged chunks are dropped (freeing the outbound budget) and the host,
    /// if it is still pulling it, stops. False when this session is not offering that file.
    pub fn cancel_share(&mut self, hash: &str, now: i64) -> bool {
        if !self.drop_upload(hash) {
            return false;
        }
        self.push_control(Frame::BlobCancel { hash: hash.into() }, now);
        true
    }

    /// Stop a fetch: the partial file and its in-flight reservation are dropped; late chunks are ignored.
    pub fn cancel_fetch(&mut self, hash: &str) -> bool {
        self.downloads.remove(hash).is_some()
    }

    fn drop_upload(&mut self, hash: &str) -> bool {
        let Some(chunks) = self.uploads.remove(hash) else {
            return false;
        };
        drop(chunks);
        if let Some((size, _reservation)) = self.upload_held.remove(hash) {
            self.upload_bytes = self.upload_bytes.saturating_sub(size);
        }
        true
    }

    /// Earliest absolute timer the app pump must service for this session.
    pub fn next_deadline(&self, now: i64) -> Option<i64> {
        let mut next = None;
        let mut add = |at: Option<i64>| {
            if let Some(at) = at {
                next = Some(next.map_or(at, |old: i64| old.min(at)));
            }
        };
        if self.not_before > now
            && (!self.control.is_empty() || self.outbox.iter().any(|p| !p.sent))
        {
            add(Some(self.not_before));
        }
        if self.online {
            add(self.hello_at.map(|at| at.saturating_add(HELLO_RETRY_MS)));
            add(self
                .history_asked
                .map(|at| at.saturating_add(HELLO_RETRY_MS)));
        }
        if self.online {
            for p in &self.outbox {
                if p.sent {
                    add(Some(p.sent_at.saturating_add(OUTBOX_RESEND_MS)));
                }
            }
        }
        for (stream, flow) in self.own_runs.values() {
            if self.online || !flow.is_full(stream) || stream.pending_bytes() == 0 {
                add(stream.next_deadline());
            }
            if self.online {
                add(flow.next_deadline());
            }
            if self.online && flow.needs_send(stream) {
                add(Some(now.saturating_add(20)));
            }
        }
        for download in self.downloads.values() {
            add(Some(
                download
                    .started_at
                    .saturating_add(blob::MAX_IN_FLIGHT_TRANSFER_MS),
            ));
            if self.online {
                add(Some(download.at.saturating_add(crate::host::WANT_RETRY_MS)));
            }
        }
        let in_flight = self.outbox.iter().filter(|p| p.sent).count();
        if self.online
            && self.not_before <= now
            && (!self.control.is_empty()
                || (in_flight < OUTBOX_WINDOW && self.outbox.iter().any(|p| !p.sent)))
        {
            add(Some(now.saturating_add(20)));
        }
        next
    }
    /// `invite` is the secret from the link when joining; `None` for a machine that is already a member.
    pub fn new(
        id: Identity,
        person: &str,
        name: &str,
        chat_id: &str,
        host: KeyId,
        invite: Option<String>,
        policy: Policy,
    ) -> MemberSession {
        MemberSession {
            id,
            person: person.into(),
            name: name.into(),
            chat_id: chat_id.into(),
            host,
            invite,
            roster: None,
            policy,
            trusted: None,
            loops: LoopGuard::default(),
            seq: 0,
            outbox: VecDeque::new(),
            not_before: 0,
            upto: 0,
            early: BTreeMap::new(),
            control: VecDeque::new(),
            online: false,
            need_ack: false,
            receipts: BTreeMap::new(),
            stored: BTreeMap::new(),
            held: vec![],
            next_held: 1,
            held_unavailable: vec![],
            ended: None,
            joined: false,
            hello_at: None,
            events: vec![],
            stream_cfg: StreamConfig::default(),
            streams: HashMap::new(),
            cursors_due: BTreeMap::new(),
            own_runs: HashMap::new(),
            uploads: HashMap::new(),
            upload_held: HashMap::new(),
            outbound_budget: blob::InFlightBlobBudget::new(blob::OUTBOUND_BLOB_BUDGET),
            upload_bytes: 0,
            metas: HashMap::new(),
            downloads: HashMap::new(),
            files: BlobStore::new(DOWNLOAD_CACHE),
            disk_blobs: None,
            in_flight_budget: blob::InFlightBlobBudget::default(),
            consent: None,
            settings: BTreeMap::new(),
            teams: BTreeMap::new(),
            history_floor: None,
            history_done: false,
            history_asked: None,
            board: Board::default(),
            board_at: 0,
            share_activity: None,
            approvals: ApprovalBook::default(),
            seen: BTreeMap::new(),
            resync: false,
        }
    }

    /// A team chain this machine holds (ticket 368: `BotGrant::Team` checks on calls to its
    /// agents). `false` when this machine's key is not in it.
    pub fn add_team(&mut self, team: Team) -> bool {
        if team.person_by_key(&self.id.key()).is_none() {
            return false;
        }
        self.teams.insert(team.id.clone(), team);
        true
    }

    /// The name the host streams this machine's own run `run` under (and so the name its approvals' threads use).
    pub fn host_run_id(&self, run: &str) -> String {
        format!("{}/{}", self.key().short(), run)
    }

    /// Approvals waiting in this chat's runs, with their threads.
    pub fn open_approvals(&self) -> &[OpenApproval] {
        self.approvals.open()
    }

    /// Write on the thread of approval `id` of `run` (a run as the host streams it, or one of this machine's own runs by
    /// its own name): "why I need this", or an answer. Talk only: it answers nothing, and no agent sees it.
    pub fn send_approval_note(
        &mut self,
        run: &str,
        id: &str,
        text: &str,
        now: i64,
    ) -> Result<u64, Refusal> {
        check_note(text)?;
        let run = if self.own_runs.contains_key(run) {
            self.host_run_id(run)
        } else {
            run.to_string()
        };
        self.approvals.may_note(&run, id, &self.person)?;
        let msg = MessageKind::Approval { run, id: id.into() };
        self.send_kind(text, &[], msg, now)
    }

    /// May this chat see what this person is doing? The app says yes when every person in the chat is a friend or
    /// a teammate (`Social::all_may_see`). Until it says so, only a team chat does.
    pub fn set_share_activity(&mut self, yes: bool) {
        self.share_activity = Some(yes);
    }

    fn shares_activity(&self) -> bool {
        self.share_activity
            .unwrap_or_else(|| self.roster.as_ref().is_some_and(|r| r.team.is_some()))
    }

    /// The permission mode, model and effort this machine's `agent` runs with when anyone in the chat prompts it.
    /// Set here by this person only; nothing on the wire changes them.
    pub fn set_agent_settings(&mut self, agent: &str, s: RunSettings) -> Result<(), Refusal> {
        let runs_here = self
            .roster
            .as_ref()
            .is_some_and(|r| r.may_run_here(agent, &self.person));
        if !runs_here {
            return Err(Refusal::BadSender);
        }
        self.settings.insert(agent.into(), s);
        Ok(())
    }

    pub fn agent_settings(&self, agent: &str) -> RunSettings {
        self.settings.get(agent).cloned().unwrap_or_default()
    }

    /// Record this machine's acknowledgement of the risk notice (checked against this machine's key).
    pub fn set_consent(&mut self, c: Consent) -> Result<(), ConsentError> {
        c.check(&self.id.key())?;
        self.consent = Some(c);
        Ok(())
    }

    /// The person withdrew the acknowledgement (in settings): others' prompts for this machine's agents wait again,
    /// and no new agent can be connected.
    pub fn clear_consent(&mut self) {
        self.consent = None;
    }

    /// The person acknowledged the risk notice on this machine.
    pub fn consented(&self) -> bool {
        self.consent
            .as_ref()
            .is_some_and(|c| c.check(&self.id.key()).is_ok())
    }

    pub fn key(&self) -> KeyId {
        self.id.key()
    }
    pub fn person(&self) -> &str {
        &self.person
    }
    pub fn roster(&self) -> Option<&Roster> {
        self.roster.as_ref()
    }
    pub fn board(&self) -> &Board {
        &self.board
    }
    /// The newest host log entry applied (everything before it is applied too).
    pub fn upto(&self) -> u64 {
        self.upto
    }
    pub fn ended(&self) -> Option<&Ended> {
        self.ended.as_ref()
    }
    pub fn outbox_len(&self) -> usize {
        self.outbox.len()
    }

    /// Each frame still waiting for its receipt, oldest first: its number and the signed envelope as sent.
    pub fn outbox(&self) -> impl Iterator<Item = (u64, &[u8])> {
        self.outbox.iter().map(|p| (p.seq, p.bytes.as_slice()))
    }
    pub fn receipt(&self, seq: u64) -> Option<&ReceiptState> {
        self.receipts.get(&seq)
    }
    pub fn held(&self) -> &[(u64, PeerPrompt)] {
        &self.held
    }
    /// Why a held prompt waits: `SinkUnavailable` when this machine could not take it, else `AwaitingOwner`.
    pub fn held_why(&self, held: u64) -> HoldWhy {
        if self.held_unavailable.contains(&held) {
            HoldWhy::SinkUnavailable
        } else {
            HoldWhy::AwaitingOwner
        }
    }
    pub fn take_events(&mut self) -> Vec<MemberEvent> {
        std::mem::take(&mut self.events)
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

    fn seal(&self, frame: Frame, seq: u64, now: i64) -> Option<Vec<u8>> {
        let p = Payload {
            chat: self.chat_id.clone(),
            seq,
            sent_at: now,
            frame,
        };
        SignedEnvelope::seal(&self.id, &p)
            .ok()
            .map(|e| e.to_bytes())
    }

    fn push_control(&mut self, frame: Frame, now: i64) {
        let keep = matches!(frame, Frame::HoldRefused { .. });
        if let Some(b) = self.seal(frame, 0, now) {
            self.control.push_back((keep, b));
        }
    }

    fn hello(&mut self, now: i64) {
        let next_seq = self.outbox.front().map_or(self.seq + 1, |p| p.seq);
        let f = Frame::Hello {
            name: self.name.clone(),
            resume_after: self.upto,
            next_seq,
            invite: self.invite.clone(),
            person_id: Some(self.person.clone()),
        };
        self.control.retain(|(keep, _)| *keep);
        self.push_control(f, now);
        self.hello_at = Some(now);
        for p in self.outbox.iter_mut() {
            p.sent = false;
        }
        for (_, f) in self.own_runs.values_mut() {
            f.rewind();
        }
        for download in self.downloads.values_mut() {
            download.at = i64::MIN / 2;
        }
    }

    pub fn on_link(&mut self, ev: LinkEvent, now: i64) {
        match ev {
            LinkEvent::Up => {
                self.online = true;
                self.hello(now);
            }
            LinkEvent::PeerUp(k) if k == self.host => {
                self.online = true;
                self.hello(now);
            }
            LinkEvent::Down => self.offline(),
            LinkEvent::PeerDown(k) if k == self.host => self.offline(),
            _ => {}
        }
    }

    fn offline(&mut self) {
        self.online = false;
        self.control.retain(|(keep, _)| *keep);
        for p in self.outbox.iter_mut() {
            p.sent = false;
        }
    }

    /// Queue a sequenced frame. `Err` when the outbox is full or the frame cannot be sealed (too large).
    fn author(&mut self, frame: Frame, now: i64) -> Result<u64, Refusal> {
        if self.ended.is_some() {
            return Err(Refusal::ChatDeleted);
        }
        if self.outbox.len() >= OUTBOX_MAX {
            return Err(Refusal::TooLarge);
        }
        let seq = self.seq + 1;
        let bytes = self.seal(frame, seq, now).ok_or(Refusal::TooLarge)?;
        self.seq = seq;
        self.outbox.push_back(Pending {
            seq,
            bytes,
            sent: false,
            sent_at: 0,
            upto: self.upto,
        });
        Ok(seq)
    }

    fn text_env(&self, from: &str, text: &str, mentions: &[String], now: i64) -> Envelope {
        Envelope {
            v: 1,
            id: format!("{}-{}", self.key().short(), self.seq + 1),
            chat_id: self.chat_id.clone(),
            from: from.into(),
            sent_at: now,
            reply_to: None,
            body: EnvelopeBody::Text {
                text: text.into(),
                mentions: mentions.to_vec(),
            },
        }
    }

    fn send_kind(
        &mut self,
        text: &str,
        mentions: &[String],
        msg: MessageKind,
        now: i64,
    ) -> Result<u64, Refusal> {
        if text.len() > MAX_TEXT_BYTES {
            return Err(Refusal::TooLarge);
        }
        if has_unicode_tag_chars(text) {
            return Err(Refusal::Unsupported);
        }
        let env = self.text_env(&self.person.clone(), text, mentions, now);
        // Records only on an agent call: plain talk that names an agent carries none (367).
        let attribution = if msg == MessageKind::Prompt {
            self.roster
                .as_ref()
                .map(|r| r.call_records(&env, ""))
                .unwrap_or_default()
        } else {
            vec![]
        };
        let frame = Frame::Chat {
            env,
            hops: 0,
            msg,
            run: None,
            chain: vec![],
            attribution,
            pilot_envelope: None,
        };
        self.author(frame, now)
    }

    /// Ask the @-mentioned agents with an inline signed [`crate::pilot::PilotEnvelope`].
    /// Empty `chat_id`/`message_id` fields on `envelope` are bound to this frame's ids before signing.
    pub fn send_pilot_prompt(
        &mut self,
        text: &str,
        agents: &[String],
        mut envelope: crate::pilot::PilotEnvelope,
        now: i64,
    ) -> Result<u64, Refusal> {
        if MessageKind::for_mentions(self.roster.as_ref(), agents) != MessageKind::Prompt {
            return Err(Refusal::NoAgent);
        }
        if text.len() > MAX_TEXT_BYTES {
            return Err(Refusal::TooLarge);
        }
        if has_unicode_tag_chars(text) {
            return Err(Refusal::Unsupported);
        }
        let env = self.text_env(&self.person.clone(), text, agents, now);
        if envelope.chat_id.is_empty() {
            envelope.chat_id = env.chat_id.clone();
        } else if envelope.chat_id != env.chat_id {
            return Err(Refusal::BadPilotEnvelope);
        }
        if envelope.message_id.is_empty() {
            envelope.message_id = env.id.clone();
        } else if envelope.message_id != env.id {
            return Err(Refusal::BadPilotEnvelope);
        }
        let signed = crate::pilot::SignedPilotEnvelope::seal(&self.id, &envelope)
            .map_err(|_| Refusal::BadPilotEnvelope)?;
        if let Some(roster) = self.roster.as_ref() {
            if !crate::pilot::pilot_envelope_ok(
                roster,
                &self.key(),
                &env,
                &MessageKind::Prompt,
                &signed,
            ) {
                return Err(Refusal::BadPilotEnvelope);
            }
        }
        let attribution = self
            .roster
            .as_ref()
            .map(|r| r.call_records(&env, ""))
            .unwrap_or_default();
        let frame = Frame::Chat {
            env,
            hops: 0,
            msg: MessageKind::Prompt,
            run: None,
            chain: vec![],
            attribution,
            pilot_envelope: Some(signed),
        };
        self.author(frame, now)
    }

    /// Write in the chat as this person: an agent prompt when it @-mentions an agent of the chat, plain talk
    /// otherwise. Returns the frame's `seq` (its receipt arrives later).
    pub fn send_text(&mut self, text: &str, mentions: &[String], now: i64) -> Result<u64, Refusal> {
        let msg = MessageKind::for_mentions(self.roster.as_ref(), mentions);
        self.send_kind(text, mentions, msg, now)
    }

    /// Plain talk: never prompts an agent, whatever it mentions.
    pub fn send_channel(
        &mut self,
        text: &str,
        mentions: &[String],
        now: i64,
    ) -> Result<u64, Refusal> {
        self.send_kind(text, mentions, MessageKind::Channel, now)
    }

    /// Ask the @-mentioned agents. Refused here when none of `agents` is an agent of the chat.
    pub fn send_prompt(&mut self, text: &str, agents: &[String], now: i64) -> Result<u64, Refusal> {
        if MessageKind::for_mentions(self.roster.as_ref(), agents) != MessageKind::Prompt {
            return Err(Refusal::NoAgent);
        }
        self.send_kind(text, agents, MessageKind::Prompt, now)
    }

    /// A side thread with `with` (people of this chat), inside this chat: only they see it, no agent does.
    pub fn send_thread(&mut self, text: &str, with: &[String], now: i64) -> Result<u64, Refusal> {
        if with.is_empty() || with.len() > MAX_THREAD_PEOPLE || with.contains(&self.person) {
            return Err(Refusal::BadThread);
        }
        let msg = MessageKind::Thread {
            with: with.to_vec(),
        };
        self.send_kind(text, &[], msg, now)
    }

    /// `emoji` on (`on`) or off (`!on`) the message at host log entry `target`: this person's reaction. Refused
    /// here when `target` is not a log entry this machine has applied or `emoji` is not one; the host refuses a
    /// target it cannot place as a message or one this person may not read. The receipt answers it.
    pub fn send_reaction(
        &mut self,
        target: u64,
        emoji: &str,
        on: bool,
        now: i64,
    ) -> Result<u64, Refusal> {
        if target == 0 || target > self.upto || !valid_emoji(emoji) {
            return Err(Refusal::BadReaction);
        }
        let msg = MessageKind::Reaction {
            target,
            emoji: emoji.into(),
            on,
        };
        self.send_kind("", &[], msg, now)
    }

    /// A note to `to` (ticket 474): held on that agent's machine, never run by itself; the receipt answers it.
    pub fn send_note(&mut self, to: &str, text: &str, now: i64) -> Result<u64, Refusal> {
        self.send_kind(text, &[], MessageKind::Note { to: to.into() }, now)
    }

    /// One of this machine's agents writes in the chat. `hops` and `chain` are those of the prompt it answers
    /// (`PeerPrompt::hops`, `PeerPrompt::chain`): whoever it prompts runs no looser than any of those people.
    /// `root_run` is that prompt's too (`PeerPrompt::root_run`): the calls this makes sign it.
    #[allow(clippy::too_many_arguments)]
    pub fn send_agent_text(
        &mut self,
        agent: &str,
        text: &str,
        mentions: &[String],
        hops: u8,
        chain: &[String],
        root_run: &str,
        now: i64,
    ) -> Result<u64, Refusal> {
        let runs_here = self
            .roster
            .as_ref()
            .is_some_and(|r| r.may_run_here(agent, &self.person));
        if !runs_here {
            return Err(Refusal::BadSender);
        }
        if text.len() > MAX_TEXT_BYTES {
            return Err(Refusal::TooLarge);
        }
        let env = self.text_env(agent, text, mentions, now);
        let msg = MessageKind::for_mentions(self.roster.as_ref(), mentions);
        let attribution = if msg == MessageKind::Prompt {
            self.roster
                .as_ref()
                .map(|r| r.call_records(&env, root_run))
                .unwrap_or_default()
        } else {
            vec![]
        };
        let frame = Frame::Chat {
            env,
            hops,
            msg,
            run: None,
            chain: chain.to_vec(),
            attribution,
            pilot_envelope: None,
        };
        self.author(frame, now)
    }

    /// Ask the host for a membership change (add my agent, leave, remove, roles...). Connecting an agent needs the
    /// risk notice acknowledged on this machine: other people in the chat can then use it, on this person's plan.
    pub fn send_op(&mut self, mut op: MemberOp, now: i64) -> Result<u64, Refusal> {
        if matches!(op, MemberOp::AddAgent { .. }) && !self.consented() {
            return Err(Refusal::NoConsent);
        }
        // A join signs its billing record too (ticket 367): what the roster will recompute it to.
        if let MemberOp::AddAgent {
            member,
            attribution,
        } = &mut op
        {
            if attribution.is_none() {
                *attribution = self.roster.as_ref().and_then(|r| {
                    let mut with = r.members();
                    with.push(member.clone());
                    sequence_core::group::billing_owner(&with, &member.id)
                        .person()
                        .map(|owner| {
                            Box::new(crate::wire::CallAttribution {
                                caller: self.person.clone(),
                                agent: member.id.clone(),
                                owner: owner.to_string(),
                                account: member.account.clone().unwrap_or_default(),
                                chat: r.chat_id.clone(),
                                root_run: String::new(),
                            })
                        })
                });
            }
        }
        self.author(Frame::MemberOp { op }, now)
    }

    /// One edit of shared doc `uid` (a base64 Yrs update): the host orders it into the log and every machine, this
    /// one too, merges it from [`MemberEvent::DocUpdate`]. Same gate as a team note.
    pub fn send_doc_update(
        &mut self,
        uid: &str,
        title: &str,
        update: &str,
        now: i64,
    ) -> Result<u64, Refusal> {
        if !self.consented() {
            return Err(Refusal::NoConsent);
        }
        let doc = DocUpdate {
            uid: uid.into(),
            by: self.person.clone(),
            title: title.into(),
            update: update.into(),
        };
        self.author(Frame::DocUpdate { doc }, now)
    }

    /// Change the task board as this person: the host says yes or no by its own order, and an accepted change comes
    /// back from the log ([`MemberEvent::Board`]) like everyone else's.
    pub fn board_op(&mut self, op: BoardOp, now: i64) -> Result<u64, Refusal> {
        if !self.consented() {
            return Err(Refusal::NoConsent);
        }
        self.author(Frame::Board { op }, now)
    }

    /// Post what a run on this machine did ([`RunReceipt`]; `by` is set to this person): the host orders it into the
    /// log and every machine gets it from [`MemberEvent::RunReceipt`].
    pub fn post_run_receipt(&mut self, mut receipt: RunReceipt, now: i64) -> Result<u64, Refusal> {
        if !self.consented() {
            return Err(Refusal::NoConsent);
        }
        receipt.by = self.person.clone();
        self.author(Frame::RunReceipt { receipt }, now)
    }

    /// One note for the chat's shared brain: the host orders it into the log, then every machine — this one too —
    /// materializes it from [`MemberEvent::TeamNote`]. `uid` is the sender's own id (an outbox row's, say), so a
    /// retried send materializes once. Same gate as connecting an agent.
    pub fn send_team_note(
        &mut self,
        uid: &str,
        topic: &str,
        text: &str,
        now: i64,
    ) -> Result<u64, Refusal> {
        if !self.consented() {
            return Err(Refusal::NoConsent);
        }
        let note = TeamNote {
            uid: uid.into(),
            by: self.person.clone(),
            topic: topic.into(),
            text: text.into(),
        };
        self.author(Frame::TeamNote { note }, now)
    }

    /// A signed request to the host, outside the channel log.
    pub fn session_request(&mut self, request: String, now: i64) {
        self.push_control(Frame::SessionRequest { request }, now);
    }

    /// This person's presence in the chat. What they are doing (`doing`) is profile information: it is left out
    /// unless everyone in the chat may see it ([`MemberSession::set_share_activity`]), so it never reaches a stranger.
    pub fn send_presence(&mut self, mut presence: Presence, now: i64) {
        presence.agents.clear();
        if !self.shares_activity() {
            presence.doing = None;
        }
        self.push_control(Frame::Presence { presence }, now);
    }

    /// Where this person is in one of the chat's shared docs (`at: None` once they leave it); nothing is logged.
    pub fn send_doc_cursor(&mut self, cursor: DocCursor, now: i64) {
        self.push_control(Frame::DocCursor { cursor }, now);
    }

    pub fn send_workspace(&mut self, status: WorkspaceStatus, now: i64) {
        self.push_control(Frame::WorkspaceStatus { status }, now);
    }

    /// Ask this chat's host for a read of its own memory (MEMORY-SYNC S10: the person's other machine on its
    /// device chat); a want that fails its wire caps goes nowhere.
    pub fn send_read_want(&mut self, want: ReadWant, now: i64) {
        if want.valid() {
            self.push_control(Frame::ReadWant { want }, now);
        }
    }

    /// The reply to a `ReadWant` the host sent ([`MemberEvent::ReadWant`]); the app built `reply` under its own
    /// grant rules, so only its wire caps are re-checked here.
    pub fn send_read_reply(&mut self, reply: ReadReply, now: i64) {
        if reply.valid() {
            self.push_control(Frame::ReadReply { reply }, now);
        }
    }

    /// Send the frame bytes as-is (tests: replays and forgeries).
    pub fn raw_control(&mut self, bytes: Vec<u8>) {
        self.control.push_back((false, bytes));
    }

    /// Send what is queued: control frames first, then the outbox within its window.
    pub fn flush(&mut self, t: &mut dyn Transport, now: i64) {
        if !self.online {
            return;
        }
        let to = Route::Peer(self.host);
        while let Some((_, b)) = self.control.front() {
            match t.send(&to, b.clone()) {
                Ok(()) => {
                    self.control.pop_front();
                }
                Err(TransportError::Full) => return,
                Err(TransportError::Offline) => {
                    self.offline();
                    return;
                }
                Err(_) => {
                    self.control.pop_front();
                }
            }
        }
        if now < self.not_before {
            return;
        }
        for p in self.outbox.iter_mut() {
            if p.sent && now - p.sent_at >= OUTBOX_RESEND_MS {
                p.sent = false;
            }
        }
        let mut in_flight = self.outbox.iter().filter(|p| p.sent).count();
        for p in self.outbox.iter_mut() {
            if p.sent {
                continue;
            }
            if in_flight >= OUTBOX_WINDOW {
                break;
            }
            match t.send(&to, p.bytes.clone()) {
                Ok(()) => {
                    p.sent = true;
                    p.sent_at = now;
                    in_flight += 1;
                }
                Err(TransportError::Full) => break,
                Err(TransportError::Offline) => {
                    self.online = false;
                    break;
                }
                Err(_) => {
                    p.sent = true;
                }
            }
        }
        if !self.online {
            self.offline();
        }
    }

    pub fn pump(&mut self, t: &mut dyn Transport, sink: &mut dyn PromptSink, now: i64) -> usize {
        let n = self.receive(t, sink, now);
        self.send(t, now);
        n
    }

    /// Send what is queued: control frames, the outbox within its window, this machine's streams. The second half of
    /// [`MemberSession::pump`].
    pub fn send(&mut self, t: &mut dyn Transport, now: i64) {
        self.flush(t, now);
        self.flush_streams(t, now);
    }

    /// The first half of [`MemberSession::pump`]: receive everything waiting, queue the acknowledgements and run the
    /// timers, sending nothing. The app stores the session ([`MemberSession::saved`]) before [`MemberSession::send`].
    pub fn receive(&mut self, t: &mut dyn Transport, sink: &mut dyn PromptSink, now: i64) -> usize {
        let mut n = 0;
        while let Some(r) = t.try_recv() {
            match r {
                Received::Frame { from, bytes } => {
                    self.handle(from, &bytes, sink, now);
                    n += 1;
                }
                Received::Link(ev) => self.on_link(ev, now),
            }
        }
        if self.need_ack {
            self.need_ack = false;
            let resend = !self.early.is_empty();
            self.push_control(
                Frame::LogAck {
                    upto: self.upto,
                    resend,
                },
                now,
            );
        }
        for (run, resend) in std::mem::take(&mut self.cursors_due) {
            if let Some(rx) = self.streams.get(&run) {
                let mut cursor = rx.cursor();
                cursor.resend |= resend;
                self.push_control(Frame::StreamCursor { cursor }, now);
            }
        }
        self.tick(now);
        n
    }

    /// Timers: cut batches whose window passed; ask again for chunks that did not come.
    pub fn tick(&mut self, now: i64) {
        if self.online && self.hello_at.is_some_and(|t| now - t >= HELLO_RETRY_MS) {
            self.hello(now);
        }
        if self.online
            && self
                .history_asked
                .is_some_and(|t| now - t >= HELLO_RETRY_MS)
        {
            // The page or the request was lost: ask again.
            self.history_asked = None;
            self.want_history(now);
        }
        for (s, _) in self.own_runs.values_mut() {
            s.tick(now);
        }
        let expired: Vec<String> = self
            .downloads
            .iter()
            .filter(|(_, download)| {
                now.saturating_sub(download.started_at) >= blob::MAX_IN_FLIGHT_TRANSFER_MS
            })
            .map(|(hash, _)| hash.clone())
            .collect();
        for hash in expired {
            self.downloads.remove(&hash);
            self.events.push(MemberEvent::BlobFailed {
                hash,
                detail: "The incoming file transfer exceeded 30 minutes and expired. Fetch it again to retry.".into(),
            });
        }
        let stale: Vec<String> = self
            .downloads
            .iter()
            .filter(|(_, download)| now - download.at >= crate::host::WANT_RETRY_MS)
            .map(|(h, _)| h.clone())
            .collect();
        for h in stale {
            let exhausted = if let Some(download) = self.downloads.get_mut(&h) {
                download.tries += 1;
                download.tries >= 5
            } else {
                false
            };
            if exhausted {
                self.downloads.remove(&h);
                self.events.push(MemberEvent::BlobFailed {
                    hash: h,
                    detail: "The host did not return this file after five requests. Try again when the host is online.".into(),
                });
            } else {
                self.ask(&h, now);
            }
        }
        self.own_runs.retain(|_, (s, f)| !f.done(s));
    }

    fn flush_streams(&mut self, t: &mut dyn Transport, now: i64) {
        if !self.online || !self.control.is_empty() {
            return;
        }
        let to = Route::Peer(self.host);
        for (s, f) in self.own_runs.values_mut() {
            while let Some(out) = f.want(s, now) {
                let frame = match &out {
                    Out::Batch(b) => Frame::AgentBatch { batch: b.clone() },
                    Out::Snapshot(snap) => Frame::StreamSnapshot { snap: snap.clone() },
                };
                let p = Payload {
                    chat: self.chat_id.clone(),
                    seq: 0,
                    sent_at: now,
                    frame,
                };
                let Ok(e) = SignedEnvelope::seal(&self.id, &p) else {
                    f.sent(&out, now);
                    continue;
                };
                match t.send(&to, e.to_bytes()) {
                    Ok(()) => f.sent(&out, now),
                    Err(TransportError::Full | TransportError::Offline) => return,
                    Err(_) => f.sent(&out, now),
                }
            }
        }
    }

    /// Batching and window sizes for this machine's runs started after this call.
    pub fn set_stream_config(&mut self, cfg: StreamConfig) {
        self.stream_cfg = cfg;
    }

    /// A run of this machine's agent is live before its first event: the stream opens with an empty batch, so the
    /// host (and through it the members) can show it working. Refused like an event is (roster, run cap).
    pub fn agent_started(&mut self, run: &str, agent: &str) -> Result<(), Refusal> {
        let runs_here = self
            .roster
            .as_ref()
            .is_some_and(|r| r.may_run_here(agent, &self.person));
        if !runs_here {
            if let Some((s, _)) = self.own_runs.get_mut(run) {
                s.mark_broke();
            }
            return Err(Refusal::BadSender);
        }
        if !self.own_runs.contains_key(run) && self.own_runs.len() >= MAX_OWN_RUNS {
            return Err(Refusal::TooLarge);
        }
        let cfg = self.stream_cfg;
        let (s, _) = self
            .own_runs
            .entry(run.to_string())
            .or_insert_with(|| (Streamer::single(run, agent, cfg), Flow::default()));
        if s.agent() != agent {
            return Err(Refusal::BadSender);
        }
        s.announce();
        Ok(())
    }

    /// A run of this machine's agent was live when the app closed: its stream goes on ([`Streamer::resumed`]).
    pub fn agent_resumed(&mut self, run: &str, agent: &str) {
        let cfg = self.stream_cfg;
        if self.own_runs.len() < MAX_OWN_RUNS {
            let resumed = || (Streamer::single(run, agent, cfg).resumed(), Flow::default());
            self.own_runs.entry(run.to_string()).or_insert_with(resumed);
        }
    }

    /// One event of a run of this machine's agent, streamed to the host (and through it to everyone).
    pub fn agent_event(
        &mut self,
        run: &str,
        agent: &str,
        ev: AgentEvent,
        now: i64,
    ) -> Result<(), Refusal> {
        let runs_here = self
            .roster
            .as_ref()
            .is_some_and(|r| r.may_run_here(agent, &self.person));
        if !runs_here {
            if let Some((s, _)) = self.own_runs.get_mut(run) {
                s.mark_broke();
            }
            return Err(Refusal::BadSender);
        }
        if !self.own_runs.contains_key(run) && self.own_runs.len() >= MAX_OWN_RUNS {
            return Err(Refusal::TooLarge);
        }
        let cfg = self.stream_cfg;
        let (s, _) = self
            .own_runs
            .entry(run.to_string())
            .or_insert_with(|| (Streamer::single(run, agent, cfg), Flow::default()));
        if s.agent() != agent {
            return Err(Refusal::BadSender);
        }
        let host_run = format!("{}/{}", self.id.key().short(), run);
        self.approvals.on_event(&host_run, agent, &ev);
        s.push(ev, now);
        Ok(())
    }

    pub fn agent_done(&mut self, run: &str) {
        let host_run = self.host_run_id(run);
        self.approvals.close_run(&host_run);
        if let Some((s, _)) = self.own_runs.get_mut(run) {
            s.finish();
        }
    }

    /// Set the app driver's verified result before the terminal event cuts this member's final batch.
    pub fn agent_outcome(&mut self, run: &str, outcome: PeerOutcome) {
        if let Some((stream, _)) = self.own_runs.get_mut(run) {
            stream.set_outcome(outcome);
        }
    }

    /// This machine's runs still streaming to the host.
    pub fn own_streaming(&self) -> usize {
        self.own_runs.len()
    }

    /// A run streamed by the host, as received so far.
    pub fn stream(&self, run: &str) -> Option<&StreamReceiver> {
        self.streams.get(run)
    }

    /// Add a file to the chat. Returns the frame's `seq`; the host pulls the chunks.
    pub fn share(
        &mut self,
        name: &str,
        mime: &str,
        bytes: &[u8],
        preview: Option<Preview>,
        now: i64,
    ) -> Result<u64, BlobError> {
        let (meta, chunks) = if self.disk_blobs.is_some() {
            (
                blob::metadata(name, mime, bytes, &self.person.clone(), preview)?,
                Vec::new(),
            )
        } else {
            blob::chunk(name, mime, bytes, &self.person.clone(), preview)?
        };
        let is_new = !self.uploads.contains_key(&meta.hash);
        if is_new && self.upload_bytes + meta.size > MAX_UPLOAD_BYTES {
            return Err(BlobError::TooLarge { size: meta.size });
        }
        let reservation = if is_new && self.disk_blobs.is_none() {
            Some(self.outbound_budget.reserve(meta.size)?)
        } else {
            None
        };
        let seq = self
            .author(Frame::ArtifactMeta { meta: meta.clone() }, now)
            .map_err(|_| BlobError::BadMeta("the outbox is full"))?;
        if let Some(store) = &self.disk_blobs {
            if let Err(error) = store.put_reader(meta.clone(), &mut std::io::Cursor::new(bytes)) {
                self.outbox.pop_back();
                self.seq = seq.saturating_sub(1);
                return Err(BlobError::Persistence(error));
            }
        }
        if is_new {
            self.upload_bytes += meta.size;
            self.upload_held
                .insert(meta.hash.clone(), (meta.size, reservation));
            self.uploads.insert(
                meta.hash.clone(),
                if self.disk_blobs.is_some() {
                    vec![]
                } else {
                    chunks
                },
            );
        }
        Ok(seq)
    }

    /// Fetch a file announced in the chat from the host.
    pub fn fetch(&mut self, hash: &str, now: i64) -> Result<(), BlobError> {
        if !self.metas.contains_key(hash) {
            return Err(BlobError::WrongBlob);
        }
        let disk_has = match &self.disk_blobs {
            Some(store) => store.contains(hash).map_err(BlobError::Persistence)?,
            None => false,
        };
        if self.files.get(hash).is_some() || disk_has || self.downloads.contains_key(hash) {
            return Ok(());
        }
        let meta = self.metas.get(hash).cloned().ok_or(BlobError::WrongBlob)?;
        let reservation = self.in_flight_budget.reserve(meta.size)?;
        let a = Assembler::new(meta)?;
        self.downloads.insert(
            hash.into(),
            Download {
                a,
                asked: vec![],
                at: now,
                started_at: now,
                tries: 0,
                _reservation: reservation,
            },
        );
        self.ask(hash, now);
        Ok(())
    }

    /// A fetched (or own) file's bytes.
    pub fn file(&self, hash: &str) -> Option<&[u8]> {
        self.files.get(hash).map(|(_, b)| b)
    }

    fn ask(&mut self, hash: &str, now: i64) {
        let Some(download) = self.downloads.get_mut(hash) else {
            return;
        };
        download.asked = download.a.missing(blob::MAX_WANT);
        download.at = now;
        let want = BlobWant {
            hash: hash.into(),
            missing: download.asked.clone(),
        };
        self.push_control(Frame::BlobWant { want }, now);
    }

    fn on_chunk(&mut self, chunk: BlobChunk, now: i64) {
        let Some(download) = self.downloads.get_mut(&chunk.hash) else {
            return;
        };
        match download.a.accept(&chunk) {
            Ok(new_chunk) => {
                if new_chunk {
                    download.at = now;
                    download.tries = 0;
                }
                download.asked.retain(|i| *i != chunk.index);
                if download.a.complete() {
                    let download = self.downloads.remove(&chunk.hash).expect("present above");
                    let meta = download.a.meta().clone();
                    let persisted = if let Some(store) = &self.disk_blobs {
                        download.a.reader().and_then(|mut reader| {
                            store
                                .put_reader(meta.clone(), &mut reader)
                                .map_err(BlobError::Persistence)
                        })
                    } else {
                        download
                            .a
                            .finish()
                            .and_then(|b| self.files.put(meta.clone(), b))
                    };
                    match persisted {
                        Ok(()) => self.events.push(MemberEvent::BlobReady { hash: meta.hash }),
                        Err(e) => self.events.push(MemberEvent::BlobFailed {
                            hash: meta.hash,
                            detail: e.detail(),
                        }),
                    }
                } else if download.asked.is_empty() {
                    self.ask(&chunk.hash, now);
                }
            }
            Err(e) => {
                self.downloads.remove(&chunk.hash);
                self.events.push(MemberEvent::BlobFailed {
                    hash: chunk.hash,
                    detail: e.detail(),
                });
            }
        }
    }

    fn serve(&mut self, want: BlobWant, now: i64) {
        // Only files this person announced in this chat: staged ones, or after a restart (the staged map is empty
        // then) ones whose meta says they are theirs and whose bytes the store still has. Content-address knowledge
        // alone — a blob of another chat on this machine — is not authorization.
        let staged = self.uploads.contains_key(&want.hash);
        let mine = (self.metas.get(&want.hash)).is_some_and(|m| m.from == self.person);
        let mine_on_disk = mine
            && self
                .disk_blobs
                .as_ref()
                .is_some_and(|s| s.contains(&want.hash).unwrap_or(false));
        if !staged && !mine_on_disk {
            if mine {
                // A file of this person's that is gone from here: say so, so the host frees the place it holds for
                // it at once instead of asking five times.
                self.push_control(
                    Frame::BlobCancel {
                        hash: want.hash.clone(),
                    },
                    now,
                );
            }
            return;
        }
        let picked: Vec<BlobChunk> = want
            .missing
            .iter()
            .take(blob::MAX_WANT)
            .filter_map(|index| {
                self.uploads
                    .get(&want.hash)
                    .and_then(|chunks| chunks.get(*index as usize).cloned())
                    .or_else(|| {
                        self.disk_blobs.as_ref().and_then(|store| {
                            store.read_chunk_frame(&want.hash, *index).ok().flatten()
                        })
                    })
            })
            .collect();
        for chunk in picked {
            self.push_control(Frame::BlobChunk { chunk }, now);
        }
    }

    fn on_stream(&mut self, run: String, agent: String, got: Accepted) {
        let receiver = self.streams.get(&run);
        let outcome = receiver.and_then(|r| r.outcome()).cloned();
        let terminal = receiver.is_some_and(StreamReceiver::finished);
        let broke = receiver.is_some_and(|r| r.stream_broke());
        match got {
            Accepted::Applied(events) => {
                self.cursors_due.insert(run.clone(), false);
                for e in &events {
                    self.approvals.on_event(&run, &agent, e);
                }
                self.events.push(MemberEvent::Stream {
                    run,
                    agent,
                    events,
                    outcome,
                    terminal,
                    stream_broke: broke,
                });
            }
            Accepted::Reset(events) => {
                self.cursors_due.insert(run.clone(), false);
                // The whole run so far: what waits in it is what its events say.
                let kept: Vec<_> = self
                    .approvals
                    .open()
                    .iter()
                    .filter(|a| a.run == run)
                    .cloned()
                    .collect();
                self.approvals.close_run(&run);
                for e in &events {
                    self.approvals.on_event(&run, &agent, e);
                }
                for a in kept {
                    for n in a.notes {
                        self.approvals.add(&a.run, &a.id, n);
                    }
                }
                self.events.push(MemberEvent::StreamReset {
                    run,
                    agent,
                    events,
                    outcome,
                    terminal,
                    stream_broke: broke,
                });
            }
            Accepted::Early => {
                self.cursors_due.insert(run, true);
            }
            Accepted::Duplicate => {
                self.cursors_due.entry(run).or_insert(false);
            }
        }
    }

    fn receiver(&mut self, run: &str, agent: &str) -> Option<&mut StreamReceiver> {
        if !self.streams.contains_key(run) {
            if self.streams.len() >= MAX_STREAMS {
                let old = self
                    .streams
                    .iter()
                    .find(|(_, r)| r.finished())
                    .map(|(k, _)| k.clone())?;
                self.streams.remove(&old);
            }
            self.streams
                .insert(run.into(), StreamReceiver::new(run, agent));
        }
        self.streams.get_mut(run)
    }

    pub fn handle(&mut self, from: KeyId, bytes: &[u8], sink: &mut dyn PromptSink, now: i64) {
        let o = match SignedEnvelope::open(bytes) {
            Ok(o) => o,
            Err(e) => {
                self.events
                    .push(MemberEvent::Dropped { why: e.to_string() });
                return;
            }
        };
        if o.key != from || o.key != self.host || o.payload.chat != self.chat_id {
            self.events.push(MemberEvent::Dropped {
                why: "not from this chat's host".into(),
            });
            return;
        }
        // The host's clock as it signed this frame: the bound on what its entries may be dated ([`crate::host::ahead`]).
        let at = o.payload.sent_at;
        match o.payload.frame {
            Frame::Welcome {
                roster,
                roster_at,
                log_head,
                log_from,
                board,
            } => {
                let mine = roster.chat_id == self.chat_id;
                self.welcome(roster, roster_at, log_from, now);
                // An older Welcome's board would undo entries folded since.
                if let Some(board) = board.filter(|_| mine && log_head >= self.upto) {
                    (self.board, self.board_at) = (board, log_head);
                    self.events.push(MemberEvent::BoardReset);
                }
            }
            Frame::History {
                before,
                items,
                more,
                allowed,
            } => self.on_history(before, items, more, allowed, at, now),
            Frame::Receipt { receipt } => self.on_receipt(receipt, now),
            Frame::Log { host_seq, entry } => self.on_log(host_seq, Some(*entry), at, sink, now),
            Frame::LogSkip { host_seq } if host_seq > 0 => {
                self.on_log(host_seq, None, at, sink, now)
            }
            Frame::AgentBatch { batch } => {
                let (run, agent) = (batch.run.clone(), batch.agent.clone());
                if let Some(rx) = self.receiver(&run, &agent) {
                    let got = rx.accept(batch);
                    let ended = rx.finished();
                    self.on_stream(run.clone(), agent, got);
                    if ended {
                        // Nothing waits in a run that ended.
                        self.approvals.close_run(&run);
                    }
                }
            }
            Frame::StreamSnapshot { snap } => {
                let (run, agent) = (snap.run.clone(), snap.agent.clone());
                if let Some(rx) = self.receiver(&run, &agent) {
                    let got = rx.accept_snapshot(snap);
                    let ended = rx.finished();
                    self.on_stream(run.clone(), agent, got);
                    if ended {
                        self.approvals.close_run(&run);
                    }
                }
            }
            Frame::StreamCursor { cursor } => {
                if let Some((s, f)) = self.own_runs.get_mut(&cursor.run) {
                    f.on_cursor(&cursor, now);
                    s.ack(cursor.upto);
                }
            }
            Frame::BlobWant { want } => self.serve(want, now),
            Frame::SessionReply { reply } => self.events.push(MemberEvent::SessionReply { reply }),
            Frame::ReadWant { want } => {
                if want.valid() {
                    self.events.push(MemberEvent::ReadWant { want });
                } else {
                    self.events.push(MemberEvent::Dropped {
                        why: "a read want that does not check out".into(),
                    });
                }
            }
            Frame::ReadReply { reply } => {
                if reply.valid() {
                    self.events.push(MemberEvent::ReadReply { reply });
                } else {
                    self.events.push(MemberEvent::Dropped {
                        why: "a read reply that does not check out".into(),
                    });
                }
            }
            Frame::BlobChunk { chunk } => self.on_chunk(chunk, now),
            Frame::BlobCancel { hash } => {
                // The host stopped pulling (it expired or gave up): drop the staged chunks. A file kept on disk stays
                // offered, so the host can pull it again later.
                let staged = self.uploads.get(&hash).is_some_and(|c| !c.is_empty());
                if staged && self.drop_upload(&hash) {
                    self.events.push(MemberEvent::BlobFailed {
                        hash,
                        detail: "The host stopped taking this file. Share it again to retry."
                            .into(),
                    });
                }
            }
            other => self.events.push(MemberEvent::Dropped {
                why: format!("{} from the host is not used here", other.kind()),
            }),
        }
    }

    fn welcome(&mut self, roster: Roster, roster_at: u64, log_from: u64, now: i64) {
        if roster.chat_id != self.chat_id {
            return;
        }
        if log_from > self.upto + 1 {
            if self.roster.is_some() {
                self.events.push(MemberEvent::Missed {
                    from: self.upto + 1,
                    to: log_from - 1,
                });
            }
            self.upto = log_from - 1;
        }
        let was = self.owner_id();
        // The welcome's roster is as of entry `roster_at`; a copy that already applied later entries is newer.
        if self.roster.is_none() || roster_at >= self.upto {
            self.upto = self.upto.max(roster_at);
            self.events.push(MemberEvent::Welcome {
                epoch: roster.epoch,
            });
            self.roster = Some(roster);
            self.resync = false;
        } else {
            self.events.push(MemberEvent::Dropped {
                why: "an older roster".into(),
            });
        }
        let upto = self.upto;
        self.early.retain(|h, _| *h > upto);
        // An older Welcome (an earlier Hello's) leaves a resync's Hello due: asked again until its own Welcome comes.
        if !self.resync {
            self.hello_at = None;
        }
        self.check_membership(was, now);
    }

    fn owner_id(&self) -> Option<String> {
        self.roster.as_ref()?.owner().map(|o| o.id.clone())
    }

    /// After any roster change from a roster whose owner was `was`: am I in, out, or pointed at a new host? The same
    /// owner on another key moved the chat to that computer: follow it. Another owner's key ends the chat here.
    fn check_membership(&mut self, was: Option<String>, now: i64) {
        let Some(r) = self.roster.as_ref() else {
            return;
        };
        // Someone else's prompt from a person no longer here can never run (`release` refuses it): it takes no room.
        let events = &mut self.events;
        self.held.retain(|(_, p)| {
            let keep = p.own || r.person_by_key(&p.from_key).is_some();
            if !keep {
                let (agent, from) = (p.agent.clone(), p.from.clone());
                events.push(MemberEvent::PromptRefused { agent, from });
            }
            keep
        });
        let held = &self.held;
        self.held_unavailable
            .retain(|h| held.iter().any(|(id, _)| id == h));
        let me = r
            .person_by_key(&self.id.key())
            .map(|p| (p.id.clone(), p.access.history));
        let deleted = r.deleted;
        let owner = r.owner().map(|o| (o.key, Some(&o.id) == was.as_ref()));
        match me {
            Some((id, history)) => {
                self.person = id;
                self.invite = None;
                if !self.joined {
                    // The first entry this machine has as a member: history is what came before it.
                    self.history_floor = Some(self.upto.max(1));
                }
                self.joined = true;
                if history {
                    self.want_history(now);
                }
            }
            None if self.joined => self.end(Ended::Removed),
            None => return,
        }
        match owner {
            _ if deleted => self.end(Ended::Deleted),
            Some((o, true)) if o != self.host => self.follow(o, now),
            Some((o, false)) if o != self.host => self.end(Ended::HostMoved { host: o }),
            _ => {}
        }
    }

    /// Talk to `host` from now on, from this machine's place in the log: what the old host did not take goes there.
    fn follow(&mut self, host: KeyId, now: i64) {
        if self.ended.is_some() {
            return;
        }
        self.host = host;
        self.early.clear();
        let addr = (self.roster.as_ref()).and_then(|r| r.host_addr.clone());
        self.events.push(MemberEvent::HostFollowed { host, addr });
        self.hello(now);
    }

    /// Ask for the next page of history before the floor (once at a time; again after a lost answer).
    fn want_history(&mut self, now: i64) {
        let Some(before) = self.history_floor else {
            return;
        };
        if self.history_done || self.history_asked.is_some() || self.ended.is_some() {
            return;
        }
        if before <= 1 {
            self.history_done = true;
            return;
        }
        self.history_asked = Some(now);
        self.push_control(Frame::HistoryWant { before }, now);
    }

    fn on_history(
        &mut self,
        before: u64,
        items: Vec<HistoryItem>,
        more: bool,
        allowed: bool,
        at: i64,
        now: i64,
    ) {
        let Some(floor) = self.history_floor else {
            return;
        };
        if before != floor || self.history_done || self.history_asked.is_none() {
            // A repeat, a late answer to an older request, or a page this machine did not ask for.
            return;
        }
        self.history_asked = None;
        if !allowed {
            // Asked again only when this person's access changes to allow it.
            self.events.push(MemberEvent::HistoryDenied);
            return;
        }
        let me = self.person.clone();
        let (mut past, mut lowest) = (vec![], floor);
        // Newest first: each place once, and each signed entry once (a page cannot replay one).
        for it in items.into_iter().rev() {
            if it.host_seq >= lowest {
                continue;
            }
            let Ok(o) = it.entry.verify() else {
                continue;
            };
            if o.payload.chat != self.chat_id
                || crate::host::ahead(o.payload.sent_at, at)
                || !self.fresh(&o, Ordering::Less)
            {
                continue;
            }
            lowest = it.host_seq;
            // The live log's rule. Someone no longer here cannot be told from any other key: left out, yet taken (its
            // mark stays), so the host cannot show it live later either.
            if !self
                .roster
                .as_ref()
                .is_some_and(|r| signer_is_author(r, &o, it.host_seq))
            {
                self.events.push(MemberEvent::Dropped {
                    why: format!(
                        "history entry {}: the signer does not speak for its author",
                        it.host_seq
                    ),
                });
                continue;
            }
            let host_seq = it.host_seq;
            match o.payload.frame {
                Frame::Chat { env, msg, .. } => match (env.body, msg) {
                    // An approval's thread belongs to its card: not history.
                    (_, MessageKind::Approval { .. }) => {}
                    (EnvelopeBody::Text { text, .. }, MessageKind::Thread { with }) => {
                        if env.from == me || with.contains(&me) {
                            past.push(Past::Thread {
                                host_seq,
                                from: env.from,
                                with,
                                text,
                            });
                        }
                    }
                    (
                        EnvelopeBody::Text { text, mentions },
                        MessageKind::Reaction { target, emoji, on },
                    ) => {
                        if text.is_empty()
                            && mentions.is_empty()
                            && target != 0
                            && target < host_seq
                            && valid_emoji(&emoji)
                        {
                            past.push(Past::Reaction {
                                host_seq,
                                from: env.from,
                                target,
                                emoji,
                                on,
                            });
                        }
                    }
                    (
                        EnvelopeBody::Text { text, mentions },
                        MessageKind::Places { repo, files },
                    ) => {
                        let person_ok = self.roster.as_ref().is_some_and(|r| {
                            r.person_at(&o.key, host_seq).map(|p| p.id.as_str())
                                == Some(env.from.as_str())
                        });
                        if person_ok && places_shape_ok(&repo, &files, &text, &mentions) {
                            past.push(Past::Places {
                                host_seq,
                                from: env.from,
                                repo,
                                files,
                            });
                        }
                    }
                    (EnvelopeBody::Text { text, .. }, _) => past.push(Past::Message {
                        host_seq,
                        from: env.from,
                        text,
                    }),
                    _ => {}
                },
                Frame::ArtifactMeta { meta } if blob::validate_meta(&meta).is_ok() => {
                    past.push(Past::Artifact {
                        host_seq,
                        hash: meta.hash.clone(),
                        name: meta.name.clone(),
                        from: meta.from.clone(),
                    });
                    self.metas.insert(meta.hash.clone(), meta);
                }
                _ => {}
            }
        }
        past.reverse();
        if !past.is_empty() {
            self.events.push(MemberEvent::History { items: past });
        }
        if more && lowest < floor {
            self.history_floor = Some(lowest);
            self.want_history(now);
        } else {
            self.history_done = true;
        }
    }

    fn end(&mut self, why: Ended) {
        if self.ended.is_none() {
            self.events.push(MemberEvent::Ended { why: why.clone() });
            self.ended = Some(why);
        }
    }

    /// Whether receipt `r` about frame `r.of` (not the Hello) applies. One that names a log entry answers a frame in
    /// the outbox only past what this machine had when it wrote it, and that entry is kept; any later receipt for the
    /// frame must name the same entry (a late report from an earlier session, which numbered from 1 too, is about
    /// another frame), and a `held_full` one lands on no frame without one (a number not written yet, or one from
    /// before the save kept it). A `held_full` one leaves a frame delivered, held or declined as it is and names the
    /// agent instead.
    fn receipt_applies(&mut self, r: &Receipt) -> bool {
        let Some(h) = r.host_seq else {
            return true;
        };
        let full = match &r.state {
            ReceiptState::Refused {
                refusal: Refusal::HeldFull { agent },
            } => Some(agent.clone()),
            _ => None,
        };
        let pending = self.outbox.iter().find(|p| p.seq == r.of).map(|p| p.upto);
        match (pending, self.stored.get(&r.of).copied()) {
            (Some(upto), _) if h <= upto => return false,
            (Some(_), _) => {
                self.stored.insert(r.of, h);
                return true;
            }
            (None, Some(s)) if s != h => return false,
            (None, None) => return full.is_none(),
            (None, Some(_)) => {}
        }
        let Some(agent) = full else {
            return true;
        };
        if matches!(self.receipts.get(&r.of), None | Some(ReceiptState::Stored)) {
            return true;
        }
        if let Some(agent) = agent {
            let from = self.person.clone();
            self.events.push(MemberEvent::PromptRefused { agent, from });
        }
        false
    }

    fn on_receipt(&mut self, r: Receipt, now: i64) {
        if r.of != 0 && !self.receipt_applies(&r) {
            return;
        }
        self.events.push(MemberEvent::Receipt {
            of: r.of,
            state: r.state.clone(),
        });
        if r.of == 0 {
            // About the Hello: a refused join, or a hold until the owner lets this key in.
            if let ReceiptState::Refused { refusal } = r.state {
                if self.roster.is_none() {
                    self.invite = None;
                    self.end(Ended::JoinRefused { refusal });
                } else if self.joined && refusal == Refusal::NotAMember {
                    // A removal this machine did not apply (dropped as a replay, say): the host's word is final.
                    self.end(Ended::Removed);
                }
            }
            // A resync's Hello stays due until its Welcome comes (as in `welcome`) or the session ends.
            if !self.resync || self.ended.is_some() {
                self.hello_at = None;
            }
            return;
        }
        match &r.state {
            ReceiptState::Deferred { retry_after_ms } => {
                self.not_before = now + *retry_after_ms as i64;
                for p in self.outbox.iter_mut().filter(|p| p.seq >= r.of) {
                    p.sent = false;
                }
            }
            ReceiptState::Refused {
                refusal: Refusal::Gap { expected },
            } => {
                let oldest = self.outbox.front().map(|p| p.seq);
                if oldest.is_some_and(|o| *expected < o) {
                    // The host lost track of frames this machine no longer has: a Hello moves its cursor forward.
                    self.hello(now);
                } else {
                    for p in self.outbox.iter_mut().filter(|p| p.seq >= *expected) {
                        p.sent = false;
                    }
                }
            }
            ReceiptState::Refused {
                refusal: Refusal::HostMoved { .. },
            } => {
                // The host retired before this machine had the entry saying where to: it still welcomes members and
                // sends its log, which says whether the chat moved to the owner's other computer (followed, and the
                // frame goes there) or to another person (the chat ends here).
                if self.hello_at.is_none() {
                    self.hello(now);
                }
            }
            state => {
                self.receipts.insert(r.of, state.clone());
                self.outbox.retain(|p| p.seq != r.of);
            }
        }
    }

    /// One log entry (`None`: a skip, an entry for others) in host order, logged at `at` on the host's clock.
    fn on_log(
        &mut self,
        host_seq: u64,
        entry: Option<SignedEnvelope>,
        at: i64,
        sink: &mut dyn PromptSink,
        now: i64,
    ) {
        if host_seq == 0 {
            let Some(entry) = entry else {
                return;
            };
            match entry.verify() {
                Ok(o) if o.payload.chat == self.chat_id => self.ephemeral(o),
                _ => self.events.push(MemberEvent::Dropped {
                    why: "bad forwarded frame".into(),
                }),
            }
            return;
        }
        self.need_ack = true;
        // While resyncing, what comes after the dropped roster change waits: the host sends it again after the Welcome.
        if host_seq <= self.upto || self.resync {
            return;
        }
        if host_seq > self.upto + 1 {
            if self.early.len() < EARLY_MAX {
                self.early.insert(host_seq, (entry, at));
            }
            return;
        }
        self.apply(host_seq, entry, at, sink, now);
        while !self.resync {
            let Some((e, at)) = self.early.remove(&(self.upto + 1)) else {
                break;
            };
            let h = self.upto + 1;
            self.apply(h, e, at, sink, now);
        }
    }

    fn apply(
        &mut self,
        host_seq: u64,
        entry: Option<SignedEnvelope>,
        at: i64,
        sink: &mut dyn PromptSink,
        now: i64,
    ) {
        self.upto = host_seq;
        let Some(entry) = entry else {
            return;
        };
        let o = match entry.verify() {
            Ok(o) if o.payload.chat == self.chat_id => o,
            _ => {
                self.events.push(MemberEvent::Dropped {
                    why: format!("log entry {host_seq} does not verify"),
                });
                return;
            }
        };
        // Dated further past the host's clock than the host takes (an older host, or a hostile one): it moves no mark.
        let ahead = crate::host::ahead(o.payload.sent_at, at);
        if ahead || !self.fresh(&o, Ordering::Greater) {
            let why = if ahead {
                "is dated past its host's clock"
            } else {
                "replays an entry this machine already has"
            };
            self.events.push(MemberEvent::Dropped {
                why: format!("log entry {host_seq} {why}"),
            });
            // The host applies a roster change by its frame number alone: take the host's roster as of this entry rather
            // than differ, and nothing after it until then.
            if matches!(o.payload.frame, Frame::MemberOp { .. }) {
                self.resync = true;
                self.hello(now);
            }
            return;
        }
        let Some(roster) = self.roster.as_ref() else {
            self.events.push(MemberEvent::Dropped {
                why: "a log entry before the welcome".into(),
            });
            return;
        };
        let author = signer_is_author(roster, &o, host_seq);
        let sent = o.payload.sent_at;
        match o.payload.frame {
            Frame::Chat {
                env,
                hops,
                msg,
                chain,
                attribution,
                pilot_envelope,
                ..
            } => {
                if !author {
                    self.events.push(MemberEvent::Dropped {
                        why: format!(
                            "entry {host_seq}: the signer does not speak for {}",
                            env.from
                        ),
                    });
                    return;
                }
                // The signed billing records recompute here exactly as on the host (ticket 367).
                if !crate::wire::calls_ok(roster, &env, &msg, &attribution) {
                    self.events.push(MemberEvent::Dropped {
                        why: format!("entry {host_seq}: call attribution that does not check out"),
                    });
                    return;
                }
                if let Some(ref signed) = pilot_envelope {
                    if !crate::pilot::pilot_envelope_ok(roster, &o.key, &env, &msg, signed) {
                        self.events.push(MemberEvent::Dropped {
                            why: format!(
                                "entry {host_seq}: pilot envelope that does not check out"
                            ),
                        });
                        return;
                    }
                }
                if matches!(&msg, MessageKind::Note { to } if !crate::wire::note_ok(roster, &o.key, &env, to))
                {
                    self.events.push(MemberEvent::Dropped {
                        why: format!("entry {host_seq}: a note that does not check out"),
                    });
                    return;
                }
                match (&env.body, &msg) {
                    (EnvelopeBody::Text { text, .. }, MessageKind::Thread { with }) => {
                        if env.from == self.person || with.contains(&self.person) {
                            self.events.push(MemberEvent::Thread {
                                host_seq,
                                from: env.from.clone(),
                                with: with.clone(),
                                text: text.clone(),
                            });
                        } else {
                            self.events.push(MemberEvent::Dropped {
                                why: format!("entry {host_seq}: a side thread for others"),
                            });
                        }
                        // A side thread never reaches an agent.
                        return;
                    }
                    (EnvelopeBody::Text { text, .. }, MessageKind::Approval { run, id }) => {
                        // A person's own note, within its cap: shown on its approval's card, never routed.
                        let by = roster.person_by_key(&o.key).map(|p| p.id.as_str());
                        if by != Some(env.from.as_str()) || check_note(text).is_err() {
                            self.events.push(MemberEvent::Dropped {
                                why: format!(
                                    "entry {host_seq}: an approval note that does not check out"
                                ),
                            });
                            return;
                        }
                        self.approvals.add(
                            run,
                            id,
                            ApprovalNote {
                                host_seq,
                                from: env.from.clone(),
                                text: text.clone(),
                            },
                        );
                        self.events.push(MemberEvent::ApprovalNote {
                            host_seq,
                            run: run.clone(),
                            id: id.clone(),
                            from: env.from.clone(),
                            text: text.clone(),
                        });
                        return;
                    }
                    (
                        EnvelopeBody::Text { text, mentions },
                        MessageKind::Reaction { target, emoji, .. },
                    ) => {
                        // The host checked the target; the shape is checked again here (it is not trusted).
                        if !text.is_empty()
                            || !mentions.is_empty()
                            || *target == 0
                            || *target >= host_seq
                            || !valid_emoji(emoji)
                        {
                            self.events.push(MemberEvent::Dropped {
                                why: format!(
                                    "entry {host_seq}: a reaction that does not check out"
                                ),
                            });
                            return;
                        }
                        self.events.push(MemberEvent::Message {
                            host_seq,
                            from: env.from.clone(),
                            text: String::new(),
                            mentions: vec![],
                            kind: msg.clone(),
                            at: sent,
                        });
                        return;
                    }
                    (
                        EnvelopeBody::Text { text, mentions },
                        MessageKind::Places { repo, files },
                    ) => {
                        let person_ok = roster.person_by_key(&o.key).map(|p| p.id.as_str())
                            == Some(env.from.as_str());
                        if !person_ok || !places_shape_ok(repo, files, text, mentions) {
                            self.events.push(MemberEvent::Dropped {
                                why: format!(
                                    "entry {host_seq}: a places frame that does not check out"
                                ),
                            });
                            return;
                        }
                        self.events.push(MemberEvent::Message {
                            host_seq,
                            from: env.from.clone(),
                            text: String::new(),
                            mentions: vec![],
                            kind: msg.clone(),
                            at: sent,
                        });
                        return;
                    }
                    (EnvelopeBody::Text { text, mentions }, kind) => {
                        self.events.push(MemberEvent::Message {
                            host_seq,
                            from: env.from.clone(),
                            text: text.clone(),
                            mentions: mentions.clone(),
                            kind: kind.clone(),
                            at: sent,
                        })
                    }
                    (EnvelopeBody::Agent { event }, _) => self.events.push(MemberEvent::Agent {
                        host_seq,
                        from: env.from.clone(),
                        event: event.clone(),
                    }),
                    _ => {}
                }
                self.route(
                    host_seq,
                    o.key,
                    &env,
                    &msg,
                    hops,
                    &chain,
                    &attribution,
                    pilot_envelope.as_ref(),
                    sink,
                    now,
                );
            }
            Frame::MemberOp { op } => {
                let mut r = roster.clone();
                let was = roster.owner().map(|o| o.id.clone());
                match r.apply_at(&o.key, &op, now, host_seq) {
                    Ok(changes) => {
                        self.roster = Some(r);
                        self.events.push(MemberEvent::Roster { changes });
                        self.check_membership(was, now);
                    }
                    Err(d) => {
                        // This copy and the host's disagree: ask for a fresh roster.
                        self.events.push(MemberEvent::Dropped {
                            why: format!("entry {host_seq}: {d:?} on this copy of the roster"),
                        });
                        self.hello(now);
                    }
                }
            }
            Frame::ArtifactMeta { meta } => {
                if !author || blob::validate_meta(&meta).is_err() {
                    self.events.push(MemberEvent::Dropped {
                        why: format!(
                            "entry {host_seq}: a file announcement that does not check out"
                        ),
                    });
                    return;
                }
                self.metas.insert(meta.hash.clone(), meta.clone());
                self.events.push(MemberEvent::Artifact { host_seq, meta });
            }
            Frame::TeamNote { note } => {
                let by = roster.person_by_key(&o.key).map(|p| p.id.as_str());
                if by != Some(note.by.as_str())
                    || note.uid.len() > TEAM_UID_MAX
                    || note.topic.len() > TEAM_TOPIC_MAX
                    || note.text.is_empty()
                    || note.text.len() > TEAM_TEXT_MAX
                {
                    self.events.push(MemberEvent::Dropped {
                        why: format!("entry {host_seq}: a team note that does not check out"),
                    });
                    return;
                }
                self.events.push(MemberEvent::TeamNote { host_seq, note });
            }
            Frame::DocUpdate { doc } => {
                if !doc.valid_from(roster.person_by_key(&o.key).map(|p| p.id.as_str())) {
                    self.events.push(MemberEvent::Dropped {
                        why: format!("entry {host_seq}: a doc update that does not check out"),
                    });
                    return;
                }
                self.events.push(MemberEvent::DocUpdate { host_seq, doc });
            }
            Frame::Board { .. } if host_seq <= self.board_at => {}
            Frame::Board { op } => {
                let by = roster.person_by_key(&o.key).map(|p| p.id.clone());
                let folded = by
                    .as_deref()
                    .is_some_and(|p| self.board.apply(roster, p, &op, at).is_ok());
                match by {
                    Some(by) if folded => self.events.push(MemberEvent::Board { host_seq, by, op }),
                    _ => self.events.push(MemberEvent::Dropped {
                        why: format!("entry {host_seq}: a board change that does not check out"),
                    }),
                }
            }
            Frame::RunReceipt { receipt } => {
                let by = roster.person_by_key(&o.key).map(|p| p.id.as_str());
                if !receipt.valid_from(by, roster) {
                    self.events.push(MemberEvent::Dropped {
                        why: format!("entry {host_seq}: a run receipt that does not check out"),
                    });
                    return;
                }
                self.events
                    .push(MemberEvent::RunReceipt { host_seq, receipt });
            }
            other => self.events.push(MemberEvent::Dropped {
                why: format!("entry {host_seq}: {} is not handled yet", other.kind()),
            }),
        }
    }

    /// Whether a signed entry is new to this machine ([`Seen`]). Live, only a person of the chat has a mark (anyone
    /// else's entry is dropped further on), so made-up keys take no room. Marks are kept for as many signers as a
    /// history can name; past that, a new signer's mark takes the place of the one whose latest entry is oldest among
    /// signers that are no person here, were none when this machine took their entries, and were not removed from the
    /// chat. A mark of a person, then or now, or of a removed one is never let go (let in again, its old entries must stay
    /// refused), whatever roster the host's Welcome brings; with no other mark to let go, the new signer's entry is not
    /// taken.
    fn fresh(&mut self, o: &Opened, dir: Ordering) -> bool {
        let Some(r) = self.roster.as_ref() else {
            return dir == Ordering::Greater;
        };
        let person = |k: &KeyId| r.person_by_key(k).is_some();
        if dir == Ordering::Greater && !person(&o.key) {
            return true;
        }
        if !self.seen.contains_key(&o.key) {
            let removed: BTreeSet<&KeyId> = r.removed.iter().collect();
            while self.seen.len() >= crate::host::LOG_KEEP {
                let Some(k) = self
                    .seen
                    .iter()
                    .filter(|(k, s)| !s.known && !person(k) && !removed.contains(k))
                    .min_by_key(|(_, s)| s.live.map_or(i64::MIN, |m| m.at))
                    .map(|(k, _)| *k)
                else {
                    return false;
                };
                self.seen.remove(&k);
            }
        }
        let known = person(&o.key);
        let seen = self.seen.entry(o.key).or_default();
        seen.known |= known;
        seen.take(o.payload.seq, o.payload.sent_at, dir)
    }

    fn ephemeral(&mut self, o: Opened) {
        let Some(roster) = self.roster.as_ref() else {
            return;
        };
        let person = roster
            .person_by_key(&o.key)
            .map(|p| p.id.clone())
            .unwrap_or_default();
        match o.payload.frame {
            Frame::Presence { presence } if roster.speaks_for(&o.key, &presence.member) => {
                self.events.push(MemberEvent::Presence { presence })
            }
            Frame::DocCursor { cursor }
                if roster.speaks_for(&o.key, &cursor.member) && cursor.valid() =>
            {
                self.events.push(MemberEvent::DocCursor { cursor })
            }
            Frame::WorkspaceStatus { status } if status.member == person => {
                if crate::workspace::validate(&status).is_ok() {
                    self.events.push(MemberEvent::Workspace { status })
                }
            }
            Frame::ApprovalRequest { notice }
                if notice.decider == person && roster.speaks_for(&o.key, &notice.agent) =>
            {
                self.events.push(MemberEvent::Approval { notice })
            }
            Frame::ApprovalResponse { record }
                if record.decider == person && roster.speaks_for(&o.key, &record.agent) =>
            {
                self.events.push(MemberEvent::ApprovalRecord { record })
            }
            other => self.events.push(MemberEvent::Dropped {
                why: format!("forwarded {} does not check out", other.kind()),
            }),
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn route(
        &mut self,
        host_seq: u64,
        author: KeyId,
        env: &Envelope,
        msg: &MessageKind,
        hops: u8,
        chain: &[String],
        calls: &[crate::wire::CallAttribution],
        pilot_envelope: Option<&crate::pilot::SignedPilotEnvelope>,
        sink: &mut dyn PromptSink,
        now: i64,
    ) {
        let Some(roster) = self.roster.as_ref() else {
            return;
        };
        let teams: Vec<&Team> = self.teams.values().collect();
        let local = Local {
            roster,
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
        let consented = self.consented();
        for r in routes {
            match r {
                // Without the acknowledgement, someone else's prompt waits for this person (fail closed).
                PromptRoute::Deliver(p) if !p.own && !consented => {
                    self.hold(p, HoldWhy::AwaitingOwner, host_seq, now)
                }
                PromptRoute::Deliver(p) => match sink.deliver(&p) {
                    Ok(()) => self.events.push(MemberEvent::Delivered { prompt: p }),
                    Err(_) => self.hold(p, HoldWhy::SinkUnavailable, host_seq, now),
                },
                PromptRoute::Hold(p) => self.hold(p, HoldWhy::AwaitingOwner, host_seq, now),
                PromptRoute::Refuse { agent } => self.events.push(MemberEvent::PromptRefused {
                    agent,
                    from: env.from.clone(),
                }),
                PromptRoute::Loop { agent, .. } => self.events.push(MemberEvent::LoopStopped {
                    agent,
                    from: env.from.clone(),
                }),
            }
        }
    }

    fn hold(&mut self, p: PeerPrompt, why: HoldWhy, host_seq: u64, now: i64) {
        // Any member can leave a note here (ticket 474), so what waits has the host's bounds; its sender hears of a
        // refusal through the host.
        if !crate::host::may_hold(self.held.iter().map(|(_, h)| h), &p) {
            if !p.own {
                self.push_control(Frame::HoldRefused { host_seq }, now);
            }
            let (agent, from) = (p.agent, p.from);
            self.events.push(MemberEvent::PromptRefused { agent, from });
            return;
        }
        let id = self.next_held;
        self.next_held += 1;
        self.events.push(MemberEvent::Held {
            held: id,
            prompt: p.clone(),
            why,
        });
        self.held.push((id, p));
        if why == HoldWhy::SinkUnavailable {
            self.held_unavailable.push(id);
        }
    }

    /// Start a held prompt on this machine (this person's plan).
    pub fn release(&mut self, held: u64, sink: &mut dyn PromptSink) -> Result<(), String> {
        let i = self
            .held
            .iter()
            .position(|(id, _)| *id == held)
            .ok_or("no such held prompt")?;
        // The mode the chat owner and this person have set now applies, and nothing runs for someone who left.
        let mut prompt = self.held[i].1.clone();
        if !prompt.own {
            let author = self
                .roster
                .as_ref()
                .and_then(|r| r.person_by_key(&prompt.from_key))
                .map(|p| p.id.clone());
            let (Some(author), Some(roster)) = (author, self.roster.as_ref()) else {
                self.held.remove(i);
                self.held_unavailable.retain(|h| *h != held);
                return Err("the person who asked is no longer in this chat".into());
            };
            let agent_mode = self.agent_settings(&prompt.agent).mode;
            let people = crate::prompt::held_chain(&prompt.chain, &author);
            prompt.settings.mode = crate::prompt::chain_mode(
                roster,
                &self.person,
                &people,
                prompt.origin_unknown,
                agent_mode,
            );
        }
        sink.deliver(&prompt)?;
        self.held.remove(i);
        let p = prompt;
        self.held_unavailable.retain(|h| *h != held);
        self.events.push(MemberEvent::Delivered { prompt: p });
        Ok(())
    }

    pub fn dismiss(&mut self, held: u64) -> bool {
        let before = self.held.len();
        self.held.retain(|(id, _)| *id != held);
        self.held_unavailable.retain(|h| *h != held);
        self.held.len() != before
    }

    /// The host this chat runs on.
    pub fn host(&self) -> KeyId {
        self.host
    }

    pub fn chat_id(&self) -> &str {
        &self.chat_id
    }

    /// What the app stores (before it sends what the last pump produced).
    pub fn saved(&self) -> MemberSaved {
        let mut metas: Vec<BlobMeta> = self.metas.values().cloned().collect();
        metas.sort_by(|a, b| a.hash.cmp(&b.hash));
        metas.truncate(SAVED_METAS);
        MemberSaved {
            v: crate::host::SAVED_V,
            person: self.person.clone(),
            name: self.name.clone(),
            chat_id: self.chat_id.clone(),
            host: self.host,
            roster: self.roster.clone(),
            policy: self.policy.clone(),
            seq: self.seq,
            outbox: self
                .outbox
                .iter()
                .map(|p| (p.seq, String::from_utf8_lossy(&p.bytes).into_owned()))
                .collect(),
            upto: self.upto,
            held: self.held.clone(),
            next_held: self.next_held,
            held_unavailable: self.held_unavailable.clone(),
            ended: self.ended.clone(),
            joined: self.joined,
            settings: self.settings.clone(),
            history_floor: self.history_floor,
            history_done: self.history_done,
            board: self.board.clone(),
            board_at: self.board_at,
            share_activity: self.share_activity,
            metas,
            seen: self.seen.clone(),
            stored: self
                .stored
                .iter()
                .rev()
                .take(STORED_SAVED)
                .map(|(s, h)| (*s, *h))
                .collect(),
        }
    }

    /// Open a joined chat again after a restart. Checked like input from outside: the format, the roster's chat, and
    /// every frame in the outbox (signed by this machine, for this chat, under the number it is listed with, no
    /// higher than the saved sequence). The app sets the consent again ([`MemberSession::set_consent`]).
    pub fn restore(
        id: Identity,
        saved: MemberSaved,
    ) -> Result<MemberSession, crate::host::RestoreError> {
        use crate::host::RestoreError;
        if saved.v != crate::host::SAVED_V {
            return Err(RestoreError::Version);
        }
        if saved
            .roster
            .as_ref()
            .is_some_and(|r| r.chat_id != saved.chat_id)
        {
            return Err(RestoreError::NotOurs);
        }
        let mut outbox = VecDeque::new();
        let mut pending_uploads = HashMap::new();
        let mut last = 0;
        for (seq, bytes) in saved.outbox.into_iter().take(OUTBOX_MAX) {
            let o = SignedEnvelope::open(bytes.as_bytes())
                .map_err(|e| RestoreError::Log(format!("outbox {seq}: {e}")))?;
            let ok = o.key == id.key()
                && o.payload.chat == saved.chat_id
                && o.payload.seq == seq
                && o.payload.frame.sequenced()
                && seq > last
                && seq <= saved.seq;
            if !ok {
                return Err(RestoreError::Log(format!(
                    "outbox {seq} is not this machine's"
                )));
            }
            if let Frame::ArtifactMeta { meta } = &o.payload.frame {
                if meta.from == saved.person && blob::validate_meta(meta).is_ok() {
                    pending_uploads
                        .entry(meta.hash.clone())
                        .or_insert_with(|| meta.clone());
                }
            }
            last = seq;
            outbox.push_back(Pending {
                seq,
                bytes: bytes.into_bytes(),
                sent: false,
                sent_at: 0,
                upto: 0,
            });
        }
        let mut m = MemberSession::new(
            id,
            &saved.person,
            &saved.name,
            &saved.chat_id,
            saved.host,
            None,
            saved.policy,
        );
        m.roster = saved.roster;
        m.seq = saved.seq;
        m.outbox = outbox;
        for (hash, meta) in pending_uploads {
            m.upload_bytes = m.upload_bytes.saturating_add(meta.size);
            if m.upload_bytes > MAX_UPLOAD_BYTES {
                return Err(RestoreError::Log(
                    "outbox artifact bytes exceed the upload cap".into(),
                ));
            }
            m.upload_held.insert(hash.clone(), (meta.size, None));
            m.uploads.insert(hash, vec![]);
        }
        m.upto = saved.upto;
        m.stored = saved.stored.into_iter().rev().take(STORED_SAVED).collect();
        m.held = saved.held.into_iter().take(crate::host::MAX_HELD).collect();
        m.next_held = saved
            .next_held
            .max(m.held.iter().map(|(h, _)| h + 1).max().unwrap_or(1));
        // Only ids still held: an id that is not cannot release anything.
        m.held_unavailable = saved
            .held_unavailable
            .into_iter()
            .filter(|h| m.held.iter().any(|(id, _)| id == h))
            .collect();
        m.ended = saved.ended;
        m.joined = saved.joined;
        m.settings = saved.settings;
        m.history_floor = saved.history_floor;
        m.history_done = saved.history_done;
        m.board = saved.board;
        m.board_at = saved.board_at;
        m.share_activity = saved.share_activity;
        m.seen = saved.seen;
        for meta in saved.metas.into_iter().take(SAVED_METAS) {
            if blob::validate_meta(&meta).is_ok() {
                m.metas.insert(meta.hash.clone(), meta);
            }
        }
        Ok(m)
    }
}

/// Whether an entry's signer spoke, in `roster`, for whoever log entry `host_seq` names as its author: a person for
/// themselves and the agents that bill them, a file's sharer for themselves (with a key they had before a move, for the
/// entries before it). Live and on a history page alike.
fn signer_is_author(roster: &Roster, o: &Opened, host_seq: u64) -> bool {
    match &o.payload.frame {
        Frame::Chat { env, .. } => roster.spoke_for(&o.key, &env.from, host_seq),
        Frame::ArtifactMeta { meta } => roster
            .person_at(&o.key, host_seq)
            .is_some_and(|p| p.id == meta.from),
        _ => false,
    }
}

#[cfg(test)]
mod download_retry_tests {
    use super::*;

    fn member_with_budget(chat: &str, budget: blob::InFlightBlobBudget) -> MemberSession {
        let mut session = MemberSession::new(
            Identity::from_seed(&[2; 32]),
            "ana",
            "Ana",
            chat,
            Identity::from_seed(&[1; 32]).key(),
            None,
            Policy::default(),
        );
        session.set_in_flight_blob_budget(budget).unwrap();
        session
    }

    fn add_meta(
        session: &mut MemberSession,
        bytes: &[u8],
        name: &str,
    ) -> (BlobMeta, Vec<BlobChunk>) {
        let (meta, chunks) = blob::chunk(name, "text/plain", bytes, "host", None).unwrap();
        session.metas.insert(meta.hash.clone(), meta.clone());
        (meta, chunks)
    }

    #[test]
    fn shared_download_budget_rejects_aggregate_and_duplicate_fetch_is_idempotent() {
        let budget = blob::InFlightBlobBudget::new(10);
        let mut first = member_with_budget("first", budget.clone());
        let mut second = member_with_budget("second", budget.clone());
        let (meta_a, chunks_a) = add_meta(&mut first, b"123456", "one.txt");
        let (meta_b, _) = add_meta(&mut second, b"abcde", "two.txt");

        first.fetch(&meta_a.hash, 1).unwrap();
        first.fetch(&meta_a.hash, 2).unwrap();
        assert_eq!(budget.reserved(), 6);
        assert_eq!(budget.active_transfers(), 1);
        assert!(matches!(
            second.fetch(&meta_b.hash, 1),
            Err(BlobError::InFlightLimit { size: 5, limit: 10 })
        ));
        assert!(second.downloads.is_empty());
        assert_eq!(budget.reserved(), 6);

        for chunk in chunks_a {
            first.on_chunk(chunk, 3);
        }
        assert_eq!(budget.reserved(), 0, "completion releases the reservation");
        second.fetch(&meta_b.hash, 4).unwrap();
        assert_eq!(budget.reserved(), 5);
        drop(first);
        drop(second);
        assert_eq!(
            budget.reserved(),
            0,
            "session teardown releases reservations"
        );
    }

    #[test]
    fn malformed_download_and_retry_exhaustion_release_reservations() {
        let budget = blob::InFlightBlobBudget::new(32);
        let mut session = member_with_budget("chat", budget.clone());
        let (bad_meta, mut bad_chunks) = add_meta(&mut session, b"bad", "bad.txt");
        session.fetch(&bad_meta.hash, 1).unwrap();
        bad_chunks[0].data = "!!!!".into();
        session.on_chunk(bad_chunks.remove(0), 2);
        assert_eq!(budget.reserved(), 0);

        let (meta, _) = add_meta(&mut session, b"retry", "retry.txt");
        session.fetch(&meta.hash, 3).unwrap();
        assert_eq!(budget.reserved(), 5);
        for attempt in 1..=5 {
            session.tick(3 + i64::from(attempt) * crate::host::WANT_RETRY_MS);
        }
        assert_eq!(budget.reserved(), 0);
        assert!(session.events.iter().any(|event| matches!(event,
            MemberEvent::BlobFailed { detail, .. } if detail.contains("five requests"))));
    }

    #[test]
    fn progressing_download_still_expires_at_its_absolute_deadline() {
        let budget = blob::InFlightBlobBudget::new(70 * 1024);
        let mut session = member_with_budget("chat", budget.clone());
        let bytes = vec![8; blob::CHUNK + 1];
        let (meta, mut chunks) = add_meta(&mut session, &bytes, "slow.txt");
        session.fetch(&meta.hash, 10).unwrap();
        session.on_chunk(chunks.remove(0), 11);
        assert_eq!(budget.reserved(), bytes.len() as u64);
        session.tick(10 + blob::MAX_IN_FLIGHT_TRANSFER_MS);
        assert_eq!(budget.reserved(), 0);
        assert!(session.events.iter().any(|event| matches!(event,
            MemberEvent::BlobFailed { detail, .. } if detail.contains("exceeded 30 minutes"))));
    }
    #[test]
    fn injected_store_member_share_uses_store_chunk_source() {
        let store = Arc::new(Mutex::new(MockBlobStore::new(1024)));
        let id = Identity::from_seed(&[2; 32]);
        let mut session = MemberSession::new(
            id.clone(),
            "ana",
            "Ana",
            "chat",
            Identity::from_seed(&[1; 32]).key(),
            None,
            Policy::default(),
        );
        session.set_blob_store(store.clone());
        let data = b"member source bytes";
        session
            .share("source.txt", "text/plain", data, None, 1)
            .unwrap();
        let hash = blob::file_hash(data);
        assert!(session.uploads.get(&hash).is_some_and(Vec::is_empty));
        assert!(session.file(&hash).is_none());
        session.serve(
            BlobWant {
                hash: hash.clone(),
                missing: vec![0],
            },
            2,
        );
        assert!(
            !session.control.is_empty(),
            "the session's own share is authorized"
        );
        let (_, saved) = store.lock().unwrap().read_chunk(&hash, 0).unwrap().unwrap();
        assert_eq!(saved, data);
        let mut restored = MemberSession::restore(id, session.saved()).unwrap();
        restored.set_blob_store(store.clone());
        restored.serve(
            BlobWant {
                hash: hash.clone(),
                missing: vec![0],
            },
            3,
        );
        assert!(
            !restored.control.is_empty(),
            "signed pending outbox restores source authorization"
        );
        drop(session);
        drop(store);
    }

    #[test]
    fn disk_cache_hash_alone_does_not_authorize_cross_chat_chunk_serving() {
        let bytes = b"another chat's private artifact";
        let meta =
            blob::metadata("private.txt", "text/plain", bytes, "someone-else", None).unwrap();
        let hash = meta.hash.clone();
        let store = Arc::new(Mutex::new(MockBlobStore::new(1024)));
        store.lock().unwrap().put(meta, bytes).unwrap();
        let mut session = MemberSession::new(
            Identity::from_seed(&[2; 32]),
            "ana",
            "Ana",
            "chat",
            Identity::from_seed(&[1; 32]).key(),
            None,
            Policy::default(),
        );
        session.set_blob_store(store.clone());
        session.serve(
            BlobWant {
                hash: hash.clone(),
                missing: vec![0],
            },
            1,
        );
        assert!(
            session.control.is_empty(),
            "content-address knowledge is not authorization"
        );
        drop(session);
        drop(store);
    }

    #[test]
    fn completed_download_uses_injected_store_without_member_ram_cache() {
        let store = Arc::new(Mutex::new(MockBlobStore::new(1024 * 1024)));
        let data: Vec<u8> = (0..(blob::CHUNK + 37)).map(|i| (i % 239) as u8).collect();
        let (meta, chunks) =
            blob::chunk("download.txt", "text/plain", &data, "host", None).unwrap();
        let hash = meta.hash.clone();
        let assembler = Assembler::new(meta.clone()).unwrap();
        let mut session = MemberSession::new(
            Identity::from_seed(&[2; 32]),
            "ana",
            "Ana",
            "chat",
            Identity::from_seed(&[1; 32]).key(),
            None,
            Policy::default(),
        );
        session.set_blob_store(store.clone());
        session.metas.insert(hash.clone(), meta.clone());
        let reservation = session.in_flight_budget.reserve(meta.size).unwrap();
        session.downloads.insert(
            hash.clone(),
            Download {
                a: assembler,
                asked: vec![],
                at: 1,
                started_at: 1,
                tries: 0,
                _reservation: reservation,
            },
        );
        for chunk in chunks {
            session.on_chunk(chunk, 2);
        }
        assert!(
            session.file(&hash).is_none(),
            "completed bytes bypass the per-chat Vec cache"
        );
        assert!(session
            .events
            .contains(&MemberEvent::BlobReady { hash: hash.clone() }));
        drop(session);
        let reopened = store.lock().unwrap();
        let got: Vec<u8> = (0..meta.chunks.len())
            .flat_map(|i| reopened.read_chunk(&hash, i as u32).unwrap().unwrap().1)
            .collect();
        assert_eq!(got, data);
        drop(reopened);
    }

    #[test]
    fn fetch_fails_closed_when_store_health_is_unknown() {
        let mut session = MemberSession::new(
            Identity::from_seed(&[2; 32]),
            "ana",
            "Ana",
            "chat",
            Identity::from_seed(&[1; 32]).key(),
            None,
            Policy::default(),
        );
        let meta = blob::metadata("notes.txt", "text/plain", b"content", "host", None).unwrap();
        let hash = meta.hash.clone();
        session.metas.insert(hash.clone(), meta);
        session.set_blob_store(Arc::new(UnavailableBlobStore));

        assert!(matches!(
            session.fetch(&hash, 10),
            Err(BlobError::Persistence(_))
        ));
        assert!(!session.downloads.contains_key(&hash));
    }

    #[test]
    fn failed_share_does_not_consume_upload_quota_or_publish_bytes() {
        let store = Arc::new(Mutex::new(MockBlobStore::new(1024)));
        let mut session = MemberSession::new(
            Identity::from_seed(&[2; 32]),
            "ana",
            "Ana",
            "chat",
            Identity::from_seed(&[1; 32]).key(),
            None,
            Policy::default(),
        );
        session.set_blob_store(store.clone());
        session.outbox.resize_with(OUTBOX_MAX, || Pending {
            seq: 1,
            bytes: vec![],
            sent: false,
            sent_at: 0,
            upto: 0,
        });
        let result = session.share("never-sent.txt", "text/plain", b"not persisted", None, 1);
        assert!(result.is_err());
        assert_eq!(session.upload_bytes, 0);
        assert!(session.uploads.is_empty());
        assert_eq!(store.lock().unwrap().total(), 0);
        drop(session);
        drop(store);
    }

    #[test]
    fn queued_control_keeps_a_bounded_pump_deadline_after_backpressure() {
        let mut session = MemberSession::new(
            Identity::from_seed(&[2; 32]),
            "ana",
            "Ana",
            "chat",
            Identity::from_seed(&[1; 32]).key(),
            None,
            Policy::default(),
        );
        session.online = true;
        session.control.push_back((false, vec![1]));
        assert_eq!(session.next_deadline(100), Some(120));
        assert_eq!(session.next_deadline(110), Some(130));
    }

    #[test]
    fn cut_stream_batch_keeps_a_bounded_retry_deadline_after_full_send() {
        let mut session = MemberSession::new(
            Identity::from_seed(&[2; 32]),
            "ana",
            "Ana",
            "chat",
            Identity::from_seed(&[1; 32]).key(),
            None,
            Policy::default(),
        );
        session.online = true;
        let mut stream = Streamer::single("run", "ana", StreamConfig::default());
        stream.push(
            AgentEvent::Text {
                delta: "x".into(),
                phase: None,
            },
            0,
        );
        stream.tick(50);
        assert_eq!(stream.pending_bytes(), 0);
        session
            .own_runs
            .insert("run".into(), (stream, Flow::default()));
        assert_eq!(session.next_deadline(100), Some(120));
    }

    #[test]
    fn disconnected_streams_do_not_create_a_fast_retry_loop() {
        let mut session = MemberSession::new(
            Identity::from_seed(&[2; 32]),
            "ana",
            "Ana",
            "chat",
            Identity::from_seed(&[1; 32]).key(),
            None,
            Policy::default(),
        );
        let config = StreamConfig {
            in_flight: 1,
            keep: 1,
            ..StreamConfig::default()
        };
        let mut stream = Streamer::single("run", "ana", config);
        stream.push(
            AgentEvent::Text {
                delta: "x".into(),
                phase: None,
            },
            0,
        );
        stream.tick(50);
        stream.push(
            AgentEvent::Text {
                delta: "y".into(),
                phase: None,
            },
            60,
        );
        stream.tick(110);
        assert!(stream.pending_bytes() > 0);
        let mut flow = Flow::default();
        flow.sent = 1;
        session.own_runs.insert("run".into(), (stream, flow));
        assert_eq!(session.next_deadline(1_000), None);
    }

    #[test]
    fn disconnected_unacknowledged_outbox_waits_for_link_event() {
        let mut session = MemberSession::new(
            Identity::from_seed(&[2; 32]),
            "ana",
            "Ana",
            "chat",
            Identity::from_seed(&[1; 32]).key(),
            None,
            Policy::default(),
        );
        session.outbox.push_back(Pending {
            seq: 1,
            bytes: vec![1],
            sent: true,
            sent_at: 0,
            upto: 0,
        });
        assert_eq!(session.next_deadline(OUTBOX_RESEND_MS + 1), None);
        session.online = true;
        assert_eq!(
            session.next_deadline(OUTBOX_RESEND_MS + 1),
            Some(OUTBOX_RESEND_MS)
        );
    }

    #[test]
    fn accepted_chunks_reset_unanswered_rounds_but_duplicates_do_not() {
        let id = Identity::from_seed(&[2; 32]);
        let host = Identity::from_seed(&[1; 32]);
        let mut session = MemberSession::new(
            id,
            "ana",
            "Ana",
            "chat",
            host.key(),
            None,
            Policy::default(),
        );
        let data = vec![42; blob::CHUNK * 7];
        let (meta, chunks) = blob::chunk("large.txt", "text/plain", &data, "alex", None).unwrap();
        let hash = meta.hash.clone();
        session.metas.insert(hash.clone(), meta);
        let mut now = 0;
        session.fetch(&hash, now).unwrap();
        for chunk in chunks.iter().take(6) {
            for _ in 0..4 {
                now += crate::host::WANT_RETRY_MS;
                session.tick(now);
                assert!(!session
                    .events
                    .iter()
                    .any(|e| matches!(e, MemberEvent::BlobFailed { .. })));
            }
            session.on_chunk(chunk.clone(), now);
        }
        session.on_chunk(chunks[5].clone(), now);
        for _ in 0..4 {
            now += crate::host::WANT_RETRY_MS;
            session.tick(now);
            assert!(!session
                .events
                .iter()
                .any(|e| matches!(e, MemberEvent::BlobFailed { .. })));
        }
        now += crate::host::WANT_RETRY_MS;
        session.tick(now);
        assert!(session
            .events
            .iter()
            .any(|e| matches!(e, MemberEvent::BlobFailed { hash: h, .. } if h == &hash)));
    }
}

#[cfg(test)]
mod mark_tests {
    use super::*;

    #[test]
    fn a_signers_entry_is_taken_once_across_its_sessions_and_both_ways() {
        let mut m = None;
        let mut take = |seq, at| Mark::take(&mut m, seq, at, Ordering::Greater);
        assert!(
            take(1, 10) && take(2, 10) && take(3, 5),
            "in order, same ms, a clock set back"
        );
        assert!(!take(2, 10) && !take(3, 5) && !take(1, 10), "replays");
        assert!(!take(0, 99), "an unsequenced frame is never an entry");
        // Let in again: numbers start at 1, later on the signer's clock.
        assert!(take(1, 20) && take(2, 20));
        assert!(
            !take(3, 5) && !take(9, 10),
            "the earlier session, even past this one's number"
        );
        assert!(!take(2, 20), "and this one's own entries");
        // History pages go back in time: the same rule the other way.
        let mut p = None;
        let mut back = |seq, at| Mark::take(&mut p, seq, at, Ordering::Less);
        assert!(back(2, 20) && back(1, 20) && back(3, 10) && back(2, 9));
        assert!(!back(2, 20) && !back(1, 20) && !back(3, 10));
    }

    #[test]
    fn what_one_way_took_the_other_way_refuses() {
        use Ordering::{Greater as Live, Less as Page};
        // Live first, then the same entry on a page (A1); a page first, then the same entry live (A2).
        let mut s = Seen::default();
        assert!(s.take(2, 20, Live) && !s.take(2, 20, Page));
        assert!(s.take(1, 19, Page), "control: an older one shows");
        let mut s = Seen::default();
        assert!(s.take(2, 20, Page) && !s.take(2, 20, Live));
        assert!(s.take(3, 20, Live), "control: the next one is taken");
        // A page shows the signer's earlier session (a higher number, an earlier time) after live entries: not taken
        // live again, and this session's next entry, in the same millisecond, still is.
        let mut s = Seen::default();
        assert!(s.take(1, 20, Live) && s.take(5, 10, Page));
        assert!(!s.take(5, 10, Live) && s.take(2, 20, Live));
        // A later session live after a page of the earlier one: not shown again, and older entries still are.
        let mut s = Seen::default();
        assert!(s.take(5, 10, Page) && s.take(1, 20, Live));
        assert!(!s.take(1, 20, Page) && s.take(4, 9, Page));
    }

    #[test]
    fn each_later_page_entry_of_an_earlier_session_moves_the_bound_live_keeps() {
        use Ordering::{Greater as Live, Less as Page};
        let mut s = Seen::default();
        assert!(s.take(1, 20, Live) && s.take(5, 10, Page) && s.take(3, 15, Page));
        assert!(!s.take(3, 15, Live), "what the second page entry showed");
    }
}

#[cfg(test)]
mod read_tests {
    use super::*;
    use crate::read::{ReadRefused, ReadRow};

    fn member() -> MemberSession {
        MemberSession::new(
            Identity::from_seed(&[2; 32]),
            "ana",
            "Ana",
            "chat",
            Identity::from_seed(&[1; 32]).key(),
            None,
            Policy::default(),
        )
    }

    fn host_frame(host: &Identity, chat: &str, frame: Frame, at: i64) -> Vec<u8> {
        SignedEnvelope::seal(
            host,
            &Payload {
                chat: chat.into(),
                seq: 0,
                sent_at: at,
                frame,
            },
        )
        .unwrap()
        .to_bytes()
    }

    #[test]
    fn a_read_want_and_reply_ride_control_frames_both_ways() {
        let host = Identity::from_seed(&[1; 32]);
        let mut m = member();
        m.send_read_want(
            ReadWant::Brain {
                req: "r1".into(),
                query: "deploys".into(),
                limit: 4,
            },
            5,
        );
        assert_eq!(m.control.len(), 1, "the want queued to the host");
        m.send_read_want(
            ReadWant::Brain {
                req: String::new(),
                query: "q".into(),
                limit: 1,
            },
            6,
        );
        assert_eq!(m.control.len(), 1, "an invalid want goes nowhere");

        m.handle(
            host.key(),
            &host_frame(
                &host,
                "chat",
                Frame::ReadWant {
                    want: ReadWant::SessionPage {
                        req: "p1".into(),
                        thread: "t-9".into(),
                        cursor: 0,
                    },
                },
                7,
            ),
            &mut crate::prompt::NoSink,
            7,
        );
        assert!(m.take_events().iter().any(|e| matches!(
            e,
            MemberEvent::ReadWant {
                want: ReadWant::SessionPage { req, .. }
            } if req == "p1"
        )));
        m.handle(
            host.key(),
            &host_frame(
                &host,
                "chat",
                Frame::ReadWant {
                    want: ReadWant::Brain {
                        req: String::new(),
                        query: "q".into(),
                        limit: 1,
                    },
                },
                8,
            ),
            &mut crate::prompt::NoSink,
            8,
        );
        assert!(m
            .take_events()
            .iter()
            .any(|e| matches!(e, MemberEvent::Dropped { why } if why.contains("read"))));

        m.send_read_reply(ReadReply::refused("p1", ReadRefused::NoGrant), 9);
        assert_eq!(m.control.len(), 2, "the app's answer goes back to the host");
        m.handle(
            host.key(),
            &host_frame(
                &host,
                "chat",
                Frame::ReadReply {
                    reply: ReadReply {
                        req: "r1".into(),
                        allowed: true,
                        refused: None,
                        items: vec![ReadRow {
                            source: "brain".into(),
                            thread: None,
                            role: None,
                            text: "n".into(),
                            at: 1,
                        }],
                        more: None,
                    },
                },
                10,
            ),
            &mut crate::prompt::NoSink,
            10,
        );
        assert!(m
            .take_events()
            .iter()
            .any(|e| matches!(e, MemberEvent::ReadReply { reply } if reply.req == "r1")));
    }

    #[test]
    fn member_drops_bad_logged_pilot_envelopes_and_accepts_valid_one() {
        use crate::pilot::{PilotEnvelope, PilotRoute, SignedPilotEnvelope};
        use crate::prompt::VecSink;
        use crate::roster::{Access, MemberOp};
        use sequence_core::approval::Mode;
        use sequence_core::group::{AgentOrigin, ChatMember};

        const PILOT_UUID: &str = "0193a8b2-0000-7000-8000-000000000001";

        let host_id = Identity::from_seed(&[1; 32]);
        let pc_id = Identity::from_seed(&[2; 32]);
        let other_id = Identity::from_seed(&[3; 32]);
        let consent = Consent::acknowledge(&pc_id, 1);

        let mut roster = Roster::new("chat-1", "Devices", "mac", "Mac", host_id.key(), 1);
        roster
            .apply(
                &host_id.key(),
                &MemberOp::Admit {
                    id: "pc".into(),
                    name: "PC".into(),
                    key: pc_id.key(),
                    access: Some(Access::default()),
                },
                2,
            )
            .unwrap();
        roster
            .apply(
                &pc_id.key(),
                &MemberOp::AddAgent {
                    member: ChatMember::agent(
                        "claude",
                        "Claude",
                        "claude",
                        AgentOrigin::AddedBy { by: "pc".into() },
                    ),
                    attribution: None,
                },
                3,
            )
            .unwrap();

        let mut m = MemberSession::new(
            pc_id.clone(),
            "pc",
            "PC",
            "chat-1",
            host_id.key(),
            None,
            Policy::default(),
        );
        m.set_consent(consent).unwrap();
        let welcome = host_frame(
            &host_id,
            "chat-1",
            Frame::Welcome {
                roster,
                roster_at: 0,
                log_head: 0,
                log_from: 1,
                board: None,
            },
            2,
        );
        let mut sink = VecSink::default();
        m.handle(host_id.key(), &welcome, &mut sink, 2);
        m.take_events();

        let base_pilot = |target_key: KeyId, msg_id: &str| PilotEnvelope {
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
            origin_thread: Some(9),
            origin_thread_uid: None,
            origin_title: None,
            work_folder: Some("/tmp/repo".into()),
            work_repo: None,
        };

        let log_chat = |host_seq: u64,
                        inner_seq: u64,
                        msg_id: &str,
                        msg: MessageKind,
                        pilot_envelope: Option<SignedPilotEnvelope>,
                        now: i64| {
            let inner = SignedEnvelope::seal(
                &host_id,
                &Payload {
                    chat: "chat-1".into(),
                    seq: inner_seq,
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
                                mentions: vec!["claude".into()],
                            },
                        },
                        hops: 0,
                        msg,
                        run: None,
                        chain: vec![],
                        attribution: vec![],
                        pilot_envelope,
                    },
                },
            )
            .unwrap();
            host_frame(
                &host_id,
                "chat-1",
                Frame::Log {
                    host_seq,
                    entry: Box::new(inner),
                },
                now,
            )
        };

        let assert_dropped =
            |m: &mut MemberSession, sink: &mut VecSink, raw: &[u8], now: i64, label: &str| {
                m.handle(host_id.key(), raw, sink, now);
                let evs = m.take_events();
                assert!(
                    evs.iter().any(|e| matches!(e, MemberEvent::Dropped { .. })),
                    "{label}: expected Dropped, got {evs:?}"
                );
                assert!(
                    !evs.iter().any(|e| matches!(e, MemberEvent::Message { .. })),
                    "{label}: bad envelope must not emit Message"
                );
                assert!(
                    sink.0.is_empty(),
                    "{label}: bad envelope must not deliver prompt"
                );
            };

        let good_1 = SignedPilotEnvelope::seal(&host_id, &base_pilot(pc_id.key(), "m-1")).unwrap();
        let mut tampered = good_1.clone();
        tampered.body = tampered.body.replace("\"auto\"", "\"skip\"");
        assert_dropped(
            &mut m,
            &mut sink,
            &log_chat(1, 1, "m-1", MessageKind::Prompt, Some(tampered), 10),
            10,
            "tampered",
        );

        let wrong_signer =
            SignedPilotEnvelope::seal(&other_id, &base_pilot(pc_id.key(), "m-2")).unwrap();
        assert_dropped(
            &mut m,
            &mut sink,
            &log_chat(2, 2, "m-2", MessageKind::Prompt, Some(wrong_signer), 11),
            11,
            "wrong_signer",
        );

        let cross_chat = SignedPilotEnvelope::seal(
            &host_id,
            &PilotEnvelope {
                chat_id: "chat-other".into(),
                ..base_pilot(pc_id.key(), "m-3")
            },
        )
        .unwrap();
        assert_dropped(
            &mut m,
            &mut sink,
            &log_chat(3, 3, "m-3", MessageKind::Prompt, Some(cross_chat), 12),
            12,
            "cross_chat",
        );

        assert_dropped(
            &mut m,
            &mut sink,
            &log_chat(4, 4, "m-4", MessageKind::Prompt, Some(good_1), 13),
            13,
            "message_transplant",
        );

        let cross_target =
            SignedPilotEnvelope::seal(&host_id, &base_pilot(other_id.key(), "m-5")).unwrap();
        assert_dropped(
            &mut m,
            &mut sink,
            &log_chat(5, 5, "m-5", MessageKind::Prompt, Some(cross_target), 14),
            14,
            "cross_target",
        );

        let stripped_body = crate::json_to_string(&PilotEnvelope {
            pilot_id: None,
            ..base_pilot(pc_id.key(), "m-6")
        })
        .unwrap();
        let stripped = SignedPilotEnvelope::sign_body(&host_id, stripped_body).unwrap();
        assert_dropped(
            &mut m,
            &mut sink,
            &log_chat(6, 6, "m-6", MessageKind::Prompt, Some(stripped), 15),
            15,
            "stripped_pilot_id",
        );

        let on_channel =
            SignedPilotEnvelope::seal(&host_id, &base_pilot(pc_id.key(), "m-7")).unwrap();
        assert_dropped(
            &mut m,
            &mut sink,
            &log_chat(7, 7, "m-7", MessageKind::Channel, Some(on_channel), 16),
            16,
            "non_prompt",
        );

        let valid = SignedPilotEnvelope::seal(&host_id, &base_pilot(pc_id.key(), "m-8")).unwrap();
        let valid_raw = log_chat(8, 8, "m-8", MessageKind::Prompt, Some(valid.clone()), 17);
        m.handle(host_id.key(), &valid_raw, &mut sink, 17);
        let evs = m.take_events();
        assert!(
            evs.iter()
                .any(|e| matches!(e, MemberEvent::Delivered { .. })),
            "valid envelope must deliver: {evs:?}"
        );
        assert_eq!(sink.0.len(), 1);
        assert_eq!(sink.0[0].pilot_envelope.as_ref(), Some(&valid));

        let inner_replay = SignedEnvelope::seal(
            &host_id,
            &Payload {
                chat: "chat-1".into(),
                seq: 8,
                sent_at: 17,
                frame: Frame::Chat {
                    env: Envelope {
                        v: 1,
                        id: "m-8".into(),
                        chat_id: "chat-1".into(),
                        from: "mac".into(),
                        sent_at: 17,
                        reply_to: None,
                        body: EnvelopeBody::Text {
                            text: "@claude check".into(),
                            mentions: vec!["claude".into()],
                        },
                    },
                    hops: 0,
                    msg: MessageKind::Prompt,
                    run: None,
                    chain: vec![],
                    attribution: vec![],
                    pilot_envelope: Some(valid),
                },
            },
        )
        .unwrap();
        let replay_raw = host_frame(
            &host_id,
            "chat-1",
            Frame::Log {
                host_seq: 9,
                entry: Box::new(inner_replay),
            },
            18,
        );
        m.handle(host_id.key(), &replay_raw, &mut sink, 18);
        let evs = m.take_events();
        assert!(
            evs.iter().any(|e| matches!(e, MemberEvent::Dropped { .. })),
            "outer replay must be dropped: {evs:?}"
        );
        assert_eq!(
            sink.0.len(),
            1,
            "replayed frame must not deliver a second prompt"
        );
    }
}
