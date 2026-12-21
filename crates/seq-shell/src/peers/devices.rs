//! Your own computers as teammates (docs/PEER-CHATS-PLAN.md 17d, slice 3): a device code made on the always-on computer
//! and redeemed on the laptop, the pairing number both screens show, the saved links, the two-member chat the always-on
//! computer hosts for each link, and the routing of the laptop's asks into it.
//!
//! Security, in order: a run starts only on the computer whose plan it bills (the host of the link's chat), in the mode
//! that computer set for the laptop as a person, made only stricter by the mode the laptop is in for that ask (a missing
//! or late one reads as Ask), after the chain rule; the laptop answers only the approvals of runs it started, each one
//! checked here before the hub sees it; a key that is not linked reaches nothing (the network refuses it, the social
//! layer drops its device frames, the chat roster does not hold it); an unlink on either side ends the link on both, and
//! the parting key stays reachable only until its unlink frame has gone.
use super::commands::now_ms;
use super::leave::{Effect as LeaveEffect, Event as LeaveEvent, Leave};
use super::machine::{add_text, run_id, Machine, R};
use super::views;
use crate::Api;
use icu_properties::props::{DefaultIgnorableCodePoint, GeneralCategory, GeneralCategoryGroup};
use icu_properties::{CodePointMapData, CodePointSetData};
use seq_peer::circle::{Circle, Mark};
use seq_peer::codes::{pair_number, Admission, Target};
use seq_peer::devblob::DeviceBlob;
use seq_peer::id::{sha256_hex, KeyId};
use seq_peer::read::{ReadGrant, ReadRefused, ReadReply, ReadScope, ReadWant};
use seq_peer::roster::{Access, MemberOp};
use seq_peer::social::{device_id_ok, DeviceKind, DeviceLink, DevicePlace};
use seq_peer::stream::{PeerOutcome, PeerOutcomeKind};
use sequence_core::approval::Mode;
use sequence_core::group::{AgentOrigin, ChatMember};
use sequence_core::AgentEvent;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};

/// Approval answers from linked computers held for the hub at once.
const MAX_ASKS: usize = 256;
/// Runs this computer asked of a linked one and still follows.
const MAX_RUNS: usize = 64;
/// Active asks are bounded independently of the peer session's own 64-frame outbox.
const MAX_DEVICE_ASKS: usize = 64;
/// How long at most a computer stays reachable after its unlink went out (see `DeviceState::parted`).
const PARTED_GRACE_MS: i64 = 10_000;

/// Yeses from other computers held for this person's own yes (840).
const MAX_HELD: usize = 16;
/// Keep a short, bounded status history for the People page.
const KEEP_DEVICE_ASKS: usize = 256;
/// A corrupted local snapshot must be rejected before JSON parsing allocates an unbounded string/vector.
const MAX_DEVICE_ASKS_BYTES: usize = 2 * 1024 * 1024;
const MAX_READ_GRANTS_BYTES: usize = 256 * 1024;
const MAX_READ_HELD_BYTES: usize = 256 * 1024;
const MAX_READ_HELD: usize = 32;
const MAX_READ_REPLIES: usize = 64;
/// A held read nobody answered lapses after a day: the asker has long stopped waiting, and an old ask is not a yes.
const HELD_READ_TTL_MS: i64 = 24 * 60 * 60 * 1000;
const MAX_RESTORED_DEVICE_ASK_ROWS: usize = 4096;
/// Screen frames being pulled by the asker at once.
const MAX_FRAME_BLOBS: usize = 64;
/// Questions one run on a linked computer may hold open here; one more is answered No at once.
const MAX_DEVICE_QUESTIONS: usize = 8;
/// Why a linked computer's question cannot be answered from here (Home shows it as the toast).
pub const QUESTION_GONE: &str = "That question is no longer open: its run ended.";
/// Why an answer did not leave (the computer is offline, or this one's outbox is full): the question stays.
pub const ANSWER_NOT_SENT: &str =
    "Could not reach that computer, so your answer was not sent. Try again when it is online.";
/// Combining marks one character of a question may carry; more stack over the text around it.
const MAX_MARKS: usize = 3;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DeviceAskStatus {
    Queued,
    Running,
    Completed,
    Failed,
    Limited,
    Stopped,
    UnknownAfterRestart,
}

/// Metadata for the prompt already stored in the link chat's durable member outbox. The prompt body is never copied
/// here. `id` is its stable chat message ID (`<local key short>-<sequence>`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DeviceAskRecord {
    pub id: String,
    pub run: String,
    pub recipient_key: String,
    pub recipient_name: String,
    pub project: Option<String>,
    pub chat_id: String,
    pub sequence: u64,
    pub thread_id: Option<i64>,
    pub task_id: Option<String>,
    pub created_at: i64,
    pub status: DeviceAskStatus,
    pub note: Option<String>,
    #[serde(default)]
    mode: Mode,
    /// The model and effort picked for the ask, sent with its mode.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    model: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    effort: Option<String>,
    /// Where it runs there (the asking thread, the folder picked there), sent with its mode.
    #[serde(default, skip_serializing_if = "DevicePlace::is_none")]
    place: DevicePlace,
}

/// What the person picked for a turn on a linked computer: the provider (`claude`, `codex`, ...) whose agent there runs
/// it, and its model and effort (one person's own computers run what was picked).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct DevicePick {
    pub provider: String,
    pub model: Option<String>,
    pub effort: Option<String>,
}

#[derive(Clone, Copy)]
pub enum DeviceTarget<'a> {
    Machine(Option<u32>),
    Continue(i64),
    Pilot(&'a DevicePilot, Option<u32>),
}

/// A named portable Pilot an ask invokes on a linked computer ([`Machine::device_ask_routed`]); its `id` is a
/// canonical UUIDv7. The ask carries who it is, and the other computer never makes it up.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct DevicePilot {
    pub id: String,
    pub name: String,
    pub instructions: String,
    pub skills: Vec<String>,
    pub allowed_tools: Option<Vec<String>>,
    /// Bounded, secret-redacted teammate memory notes carried inline on `PilotEnvelope`.
    pub memory_slice: Vec<seq_peer::MemorySliceEntry>,
    /// Origin thread id on the asking computer for atomic placement.
    pub origin_thread: Option<i64>,
}

impl DevicePilot {
    /// Build a [`DevicePilot`] from a local [`sequence_core::teammates::Teammate`] and its
    /// bounded, secret-redacted layered memory in `store`.
    pub fn from_teammate_and_store(
        store: &sequence_core::Store,
        t: &sequence_core::teammates::Teammate,
        project: Option<&str>,
        origin_thread: Option<i64>,
    ) -> Self {
        let recalled = store
            .mate_recall_in(&t.id, project, sequence_core::matememory::PROMPT_TOKENS)
            .unwrap_or_default();
        let memory_slice = bounded_memory_slice(
            recalled
                .into_iter()
                .map(|m| seq_peer::MemorySliceEntry {
                    scope: m.scope,
                    key: format!("{:020}", m.id),
                    body: m.text,
                })
                .collect(),
        );
        Self {
            id: t.pilot_uid.clone().unwrap_or_default(),
            name: t.name.clone(),
            instructions: t.pilot.instructions.clone().unwrap_or_default(),
            skills: t.pilot.skills.clone(),
            allowed_tools: t.tools.clone(),
            memory_slice,
            origin_thread,
        }
    }
}

fn clamp_utf8(s: &str, max: usize) -> &str {
    let mut i = max.min(s.len());
    while !s.is_char_boundary(i) {
        i -= 1;
    }
    &s[..i]
}

fn bounded_memory_slice(
    entries: Vec<seq_peer::MemorySliceEntry>,
) -> Vec<seq_peer::MemorySliceEntry> {
    let mut out = Vec::with_capacity(entries.len().min(seq_peer::pilot::MAX_MEMORY_ENTRIES));
    for e in entries {
        if out.len() >= seq_peer::pilot::MAX_MEMORY_ENTRIES {
            break;
        }
        let redacted = sequence_core::proof::redact(e.body.trim());
        let body = clamp_utf8(&redacted, seq_peer::pilot::MAX_MEMORY_BODY_BYTES)
            .trim()
            .to_string();
        if body.is_empty() {
            continue;
        }
        let scope = if e.scope.trim().is_empty() {
            sequence_core::matememory::GLOBAL.to_string()
        } else {
            e.scope.trim().to_string()
        };
        let key = if e.key.trim().is_empty() {
            format!("m{}", out.len())
        } else {
            e.key.trim().to_string()
        };
        out.push(seq_peer::MemorySliceEntry { scope, key, body });
    }
    out
}

/// One candidate computer (local or linked) evaluated by [`select_target_machine`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MachineCandidate {
    /// Machine key hex (or `"local"` for this computer).
    pub key: String,
    pub name: String,
    pub is_local: bool,
    pub online: bool,
    pub capabilities: seq_clis::MachineCapabilities,
    /// Number of currently active runs/slots on this computer.
    pub active_slots: u32,
}

/// What a Pilot turn requires when choosing a computer via Auto-route.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AutoRouteRequest {
    /// Required CLI provider (`"claude"`, `"codex"`, `"gemini"`, ...) or ACP agent id.
    pub provider: String,
    /// Optional repo/folder scope matched against `capabilities.known_repos`.
    pub repo: Option<String>,
    /// Optional minimum free RAM in MiB.
    pub min_ram_mb: Option<u64>,
}

/// The selected computer and the ranking signals that chose it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AutoRouteChoice {
    pub key: String,
    pub name: String,
    pub is_local: bool,
    pub repo_matched: bool,
    pub ram_free_mb: u64,
    pub active_slots: u32,
}

/// Fail-closed refusal when Auto-route cannot find a capable online computer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AutoRouteError {
    EmptyProvider,
    NoCapableMachine { provider: String },
    UnknownCapabilities { provider: String },
}

impl std::fmt::Display for AutoRouteError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            AutoRouteError::EmptyProvider => f.write_str("no required provider specified"),
            AutoRouteError::NoCapableMachine { provider } => write!(
                f,
                "no online computer has the required CLI ({provider}) installed"
            ),
            AutoRouteError::UnknownCapabilities { provider } => write!(
                f,
                "capabilities for this computer are unknown; refusing to send {provider}"
            ),
        }
    }
}

fn norm_repo(s: &str) -> String {
    s.trim()
        .replace('\\', "/")
        .trim_end_matches('/')
        .to_ascii_lowercase()
}

fn repo_matches(known_repos: &[String], want_repo: &str) -> bool {
    let want = norm_repo(want_repo);
    if want.is_empty() {
        return false;
    }
    let want_base = want.rsplit('/').next().unwrap_or(&want);
    known_repos.iter().any(|r| {
        let k = norm_repo(r);
        let k_base = k.rsplit('/').next().unwrap_or(&k);
        k == want || (!want_base.is_empty() && k_base == want_base)
    })
}

fn has_provider(caps: &seq_clis::MachineCapabilities, provider: &str) -> bool {
    if !caps.is_advertised() {
        return false;
    }
    let want = provider.trim();
    if want.is_empty() {
        return false;
    }
    caps.installed_providers
        .iter()
        .chain(caps.acp_agents.iter())
        .any(|p| p.trim().eq_ignore_ascii_case(want))
}

/// Send work to one computer. Unknown capabilities refuse, and so does a snapshot that lacks `provider`.
pub fn route_to_target(
    caps: &seq_clis::MachineCapabilities,
    provider: &str,
) -> Result<(), AutoRouteError> {
    let provider = provider.trim();
    if provider.is_empty() {
        return Err(AutoRouteError::EmptyProvider);
    }
    if !caps.is_advertised() {
        return Err(AutoRouteError::UnknownCapabilities {
            provider: provider.to_string(),
        });
    }
    if !has_provider(caps, provider) {
        return Err(AutoRouteError::NoCapableMachine {
            provider: provider.to_string(),
        });
    }
    Ok(())
}

/// Deterministically select the best online computer for a Pilot turn using
/// [`seq_clis::MachineCapabilities`]. Fails closed if no online computer has the required CLI.
///
/// Ranking order:
/// 1. Repo match (`known_repos` contains `req.repo`)
/// 2. Fewer `active_slots` (least loaded)
/// 3. Higher `ram_free_mb`
/// 4. Local machine preferred on tie (`is_local`)
/// 5. Lexicographical `key` (total deterministic order)
pub fn select_target_machine(
    req: &AutoRouteRequest,
    candidates: &[MachineCandidate],
) -> Result<AutoRouteChoice, AutoRouteError> {
    let provider = req.provider.trim();
    if provider.is_empty() {
        return Err(AutoRouteError::EmptyProvider);
    }
    let mut eligible: Vec<(&MachineCandidate, bool)> = candidates
        .iter()
        .filter(|c| c.online && has_provider(&c.capabilities, provider))
        .filter(|c| {
            req.min_ram_mb
                .is_none_or(|min| c.capabilities.ram_free_mb >= min)
        })
        .map(|c| {
            let matched = req
                .repo
                .as_deref()
                .is_some_and(|r| repo_matches(&c.capabilities.known_repos, r));
            (c, matched)
        })
        .collect();
    if eligible.is_empty() {
        return Err(AutoRouteError::NoCapableMachine {
            provider: provider.to_string(),
        });
    }
    eligible.sort_by(|(a, a_repo), (b, b_repo)| {
        b_repo
            .cmp(a_repo)
            .then_with(|| a.active_slots.cmp(&b.active_slots))
            .then_with(|| b.capabilities.ram_free_mb.cmp(&a.capabilities.ram_free_mb))
            .then_with(|| b.is_local.cmp(&a.is_local))
            .then_with(|| a.key.cmp(&b.key))
    });
    let (best, repo_matched) = eligible[0];
    Ok(AutoRouteChoice {
        key: best.key.clone(),
        name: best.name.clone(),
        is_local: best.is_local,
        repo_matched,
        ram_free_mb: best.capabilities.ram_free_mb,
        active_slots: best.active_slots,
    })
}

/// What this computer can run, as the presence heartbeat's opaque `capabilities` tokens: `provider:<id>`, `acp:<id>`,
/// `repo:<folder name>` (a name, never a path), `os:`, `arch:`, `ram:<free MiB>`, `ram_total:<MiB>`. Only tokens a
/// heartbeat validates, at most [`seq_peer::pilot::MAX_PRESENCE_CAPABILITIES`].
pub(crate) fn capability_tokens(c: &seq_clis::MachineCapabilities) -> Vec<String> {
    let repo = |r: &String| {
        let n = norm_repo(r);
        n.rsplit('/').next().unwrap_or_default().to_string()
    };
    let mut t: Vec<String> = [format!("os:{}", c.os), format!("arch:{}", c.arch)]
        .into_iter()
        .chain([
            format!("ram:{}", c.ram_free_mb),
            format!("ram_total:{}", c.ram_total_mb),
        ])
        .chain(
            c.installed_providers
                .iter()
                .map(|p| format!("provider:{p}")),
        )
        .chain(c.acp_agents.iter().map(|a| format!("acp:{a}")))
        .chain(
            c.known_repos
                .iter()
                .map(repo)
                .filter(|r| !r.is_empty())
                .map(|r| format!("repo:{r}")),
        )
        .filter(|x| views::plain_line(x, 160) && !x.ends_with(':'))
        .collect();
    t.truncate(seq_peer::pilot::MAX_PRESENCE_CAPABILITIES);
    t
}

/// What a linked computer's heartbeat says it can run ([`capability_tokens`]); `None` when it says nothing (an older
/// computer: its asks are not checked against a snapshot it never sent).
pub(crate) fn capabilities_of_tokens(tokens: &[String]) -> Option<seq_clis::MachineCapabilities> {
    let mut c = seq_clis::MachineCapabilities::unknown();
    let mut told = false;
    for t in tokens {
        let Some((k, v)) = t.split_once(':') else {
            continue;
        };
        told |= matches!(
            k,
            "os" | "arch" | "ram" | "ram_total" | "provider" | "acp" | "repo"
        );
        match k {
            "os" => c.os = v.into(),
            "arch" => c.arch = v.into(),
            "ram" => c.ram_free_mb = v.parse().unwrap_or(0),
            "ram_total" => c.ram_total_mb = v.parse().unwrap_or(0),
            "provider" => c.installed_providers.push(v.into()),
            "acp" => c.acp_agents.push(v.into()),
            "repo" => c.known_repos.push(v.into()),
            _ => {}
        }
    }
    c.advertised = told;
    told.then_some(c)
}

/// The most addresses kept in memory (a person's own computers and the few being paired, not a directory).
const MAX_ADDRS: usize = 64;

/// Where a removal half done is kept: the computer whose device list entry is gone while the circle is not written yet.
const UNLINKING: &str = "devices_unlinking";

/// What this computer keeps about its links besides the links themselves (kept in `Social`).
#[derive(Default)]
pub struct DeviceState {
    /// This computer's name, as the other computer shows it.
    pub name: String,
    /// The names this person gave linked computers here (their own names stay theirs): stored.
    labels: Vec<(KeyId, String)>,
    /// The computers the person's GitHub account linked (`github_link`), until their link ends: stored.
    accounts: Vec<KeyId>,
    /// The removals this computer keeps ([`Leave`]): those made here, those of this computer, and linking again.
    /// Stored in the same write as the device list.
    leave: Leave,
    /// Where each computer said it can be reached (its relay and direct addresses). The linked computers' are stored:
    /// the network forgets every address when it stops, and after both sides restart neither could dial the other.
    pub(crate) addrs: BTreeMap<KeyId, seq_peer::transport::PeerAddr>,
    /// The agents this computer offers in a link's chat (`(id, name, provider)`).
    pub agents: Vec<(String, String, String)>,
    /// Desktop CLI offers to remove, including from restored rosters and late acknowledgements.
    withdrawn: Vec<&'static str>,
    /// Advertised [`seq_clis::MachineCapabilities`] for a linked computer. Absent means this
    /// computer has not been told, and a send does not consult them. A stored unknown snapshot refuses.
    peer_capabilities: BTreeMap<KeyId, seq_clis::MachineCapabilities>,
    /// What this computer tells its linked computers it can run, on its presence heartbeat ([`capability_tokens`]).
    local_capabilities: Option<seq_clis::MachineCapabilities>,
    /// The work folder every link's chat this computer hosts runs in, chosen here only (538); stored.
    pub folder: Option<PathBuf>,
    /// On the runner: asks in a link's chat that reached it with no usable work folder here, to fail at the next pump
    /// (`(chat, run, why)`).
    pub(crate) no_folder: Vec<(String, String, String)>,
    /// Signed read grants this computer's key made for linked computers (MEMORY-SYNC S10), newest last. Stored;
    /// a removed computer's grant stops mattering with its membership, whatever is on disk.
    read_grants: Vec<ReadGrant>,
    /// Reads a linked computer asked that no grant covers yet, parked for this person's answer (stored: the card
    /// outlives a restart; Allow once / Always / Never answers it).
    read_held: Vec<HeldRead>,
    /// On the asker: reads this computer sent a linked one, awaiting their reply (`req` -> (peer, want)).
    read_pending: BTreeMap<String, (KeyId, ReadWant)>,
    /// On the asker: replies arrived, not yet taken by the command that asked (`req` -> reply).
    read_replies: BTreeMap<String, ReadReply>,
    /// On the answerer: held reads this person allowed once, `(asker, req)`, until the store-owning layer answers.
    read_once: Vec<(KeyId, String)>,
    /// On the runner: approvals a linked computer answered, checked, for the hub (`(approval id, allow)`).
    answers: Vec<(String, bool)>,
    /// On the asker: runs it asked of a linked computer, by (chat, run).
    runs: HashMap<(String, String), DeviceRun>,
    /// On the asker: the reply so far of each of the linked computer's own turns, by (chat, run), until it ends.
    replies: HashMap<(String, String), String>,
    /// Status metadata for prompts that already live in the peer chat's bounded persistent outbox.
    device_asks: Vec<DeviceAskRecord>,
    asks_dirty: bool,
    /// Each pending unlink: to whom, when it was made, and whether it is this computer's no to a pairing it never
    /// linked back (840) rather than a removal (stored, so a restart still sends it as what it was, 856).
    parting: Vec<(KeyId, i64, bool)>,
    /// Computers whose unlink just went out, and until when they stay reachable while still connected: the frame may
    /// still wait on a new sealed session with that computer (it held an old one), and dropping the connection at once
    /// would lose it. The other computer cuts the connection when it hears the unlink, which ends this at once.
    parted: Vec<(KeyId, i64)>,
    /// The computer this one removed while still joining its circle (757), by name, and when: a request that was here
    /// by then waits for pairing it again (in memory only).
    rejoin: Option<(String, i64)>,
    /// The computers whose device code this one used and that said yes: nothing links until this person compares the
    /// pairing number and says yes here too (840). Stored, so a restart ends each one as a no does.
    held: Vec<Held>,
    /// The computers whose held yes this start ended as a no (840), by name, for the page (in memory only).
    restarted: Vec<String>,
    /// On the maker: the computers it said yes to, until when, and the link's chat entry that admitted each, while
    /// their own yes has not come (840): their rows keep the pairing number, which their person compares (in memory
    /// only).
    asked: Vec<(KeyId, i64, u64)>,
    /// When each other computer was last connected (stored when one comes or goes), and those connected now.
    seen: HashMap<KeyId, i64>,
    online: Vec<KeyId>,
    /// How far this computer holds each device's chain of notes (the device sync keeps it current): a removal names it.
    heads: Vec<sequence_core::memlayers::Head>,
    /// The memory sync with each computer of the circle, from the device sync.
    sync: Vec<seq_sync::PeerSync>,
    /// The computer-use frames folder (`<data dir>/computer`): where a device run's screen frames are read
    /// (runner) and saved (asker).
    frames: Option<PathBuf>,
    /// On the asker: screen frames still being pulled, hash to (chat, run, frame).
    frame_blobs: HashMap<String, (String, String, u64)>,
    /// On the member: the (chat, agent id) offers already sent into a link's chat, so a refused or lost one is not
    /// resent every pump; the roster check does the real "already there" work (in memory only).
    agents_sent: std::collections::HashSet<(String, String)>,
}

/// A remote read parked for this person's answer: the asking computer, its want, and when it was held. Held wants
/// are not answered by anything but this person's card — Allow once answers it without a grant, Always writes the
/// grant and answers it, Never writes a signed deny and refuses it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct HeldRead {
    pub from: KeyId,
    pub want: ReadWant,
    pub at: i64,
}

/// A read of this computer a linked computer asked that waits on this person's yes: its id, the asker's key, the
/// scope ("session_body" or "brain"), the session it names if it pages one, and when it asked. The Devices card
/// draws one row per held read.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct HeldReadRow {
    pub req: String,
    pub device: String,
    pub scope: &'static str,
    pub thread: Option<String>,
    pub at: i64,
}

/// A pending unlink as stored: `[key, at, no]`, or `[key, at]` from before 856, which reads as a removal (the safe
/// side: a removal ends only the link).
#[derive(Deserialize)]
#[serde(untagged)]
enum StoredParting {
    Kind(KeyId, i64, bool),
    Old(KeyId, i64),
}

/// A device code's yes held on the joining computer (840): that computer, its name, when the yes was heard, and
/// whether the code joins its circle (a remote code does not, 757).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub(crate) struct Held {
    key: KeyId,
    name: String,
    at: i64,
    joins: bool,
}

impl Held {
    /// A hold lasts a device code's life.
    fn live(&self, now: i64) -> bool {
        now < self.at + seq_peer::codes::DEVICE_TTL_MS
    }
}

/// One computer on the Devices page (617).
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct DeviceRow {
    pub key: String,
    pub name: String,
    /// This computer.
    pub this: bool,
    pub online: bool,
    /// When it was last connected, if ever since this computer kept count.
    pub seen_at: Option<i64>,
    /// While online: `direct`, or `relay` when only a relay reaches it.
    pub path: Option<String>,
    /// The memory sync with it now (MEMORY-SYNC S7): `syncing`, `synced` (nothing left in flight) or `stuck` (what it
    /// sent was refused, or the sync with it has not started for a while); none while it is not in a sync.
    pub memory: Option<String>,
    /// When the memory sync with it last had nothing left in flight.
    pub synced_at: Option<i64>,
    /// The work folder its link chats run in (538): this computer's own, or the one a linked computer told this one.
    pub folder: Option<String>,
    /// A computer this one said yes to whose own yes has not come (840): the pairing number its person compares.
    pub pair_number: Option<String>,
    /// The agents that computer offers in the link's chat, by the id a prompt names there. A member's carry its
    /// key short (`claude@ab12cd34`), so two machines' `claude` stay two agents; `[]` until the chat's roster says.
    pub agents: Vec<DeviceAgent>,
    /// A server linked over SSH ([`DeviceKind::Remote`]): its row wears the server icon.
    pub remote: bool,
    /// Linked through the person's GitHub account (`github_link`), not a typed code: its row says so.
    pub account: bool,
    /// What the computer is, one of [`seq_peer::social::DEVICE_FORMS`]: this one's from its system ([`this_form`]),
    /// a linked one's as it told this one when it joined; `None` from a computer that sent nothing.
    pub form: Option<String>,
}

/// What this computer is, asked of the system once: a Mac by its model or its battery ([`mac_form`]), a Windows PC
/// by its battery, Linux by its battery and then its display (none: a server).
pub fn this_form() -> &'static str {
    static FORM: std::sync::OnceLock<&'static str> = std::sync::OnceLock::new();
    FORM.get_or_init(|| {
        #[cfg(target_os = "macos")]
        {
            let out = |cmd: &str, args: &[&str]| {
                let mut c = std::process::Command::new(cmd);
                sequence_core::process::hide_console(&mut c);
                c.args(args)
                    .output()
                    .map(|o| String::from_utf8_lossy(&o.stdout).into_owned())
                    .unwrap_or_default()
            };
            let model = out("/usr/sbin/sysctl", &["-n", "hw.model"]);
            let battery = !model.contains("Book")
                && out("/usr/bin/pmset", &["-g", "batt"]).contains("InternalBattery");
            mac_form(&model, battery)
        }
        #[cfg(windows)]
        {
            use windows::Win32::System::Power::{GetSystemPowerStatus, SYSTEM_POWER_STATUS};
            let mut st = SYSTEM_POWER_STATUS::default();
            let read = unsafe { GetSystemPowerStatus(&mut st) }.is_ok();
            windows_form(read.then_some(st.BatteryFlag))
        }
        #[cfg(not(any(target_os = "macos", windows)))]
        {
            let battery = std::fs::read_dir("/sys/class/power_supply").is_ok_and(|d| {
                d.flatten().any(|e| {
                    std::fs::read_to_string(e.path().join("type"))
                        .is_ok_and(|t| t.trim() == "Battery")
                })
            });
            let display = ["DISPLAY", "WAYLAND_DISPLAY"]
                .iter()
                .any(|v| std::env::var_os(v).is_some());
            linux_form(battery, display)
        }
    })
}

/// A Mac's form: a laptop by its model or its internal battery (Apple silicon names a MacBook Pro "Mac17,2", so the
/// model's "Book" alone misses it), else a desktop.
pub fn mac_form(model: &str, battery: bool) -> &'static str {
    if model.contains("Book") || battery {
        "laptop"
    } else {
        "monitor"
    }
}

/// A Windows PC's form from `GetSystemPowerStatus`'s battery flag: 128 is no system battery (a desktop), 255 unknown.
pub fn windows_form(battery_flag: Option<u8>) -> &'static str {
    match battery_flag {
        Some(f) if f != 128 && f != 255 => "laptop",
        _ => "monitor",
    }
}

/// A Linux computer's form: a battery is a laptop; with no display it is a server; else a desktop.
pub fn linux_form(battery: bool, display: bool) -> &'static str {
    match (battery, display) {
        (true, _) => "laptop",
        (false, false) => "server",
        (false, true) => "monitor",
    }
}

/// One agent a linked computer offers (`(id, name, provider)`, the shape `set_device_agents` takes).
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct DeviceAgent {
    pub id: String,
    pub name: String,
    pub provider: String,
}

/// A question a run this computer asked of a linked one waits on here (636, Home's Needs you): one plain line, checked
/// where it arrived. `key` is the linked computer, `name` this computer's name for it, `thread_id` where the run shows.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct DeviceQuestion {
    pub chat_id: String,
    pub run: String,
    pub id: String,
    pub label: String,
    pub key: String,
    pub name: String,
    pub thread_id: Option<i64>,
    pub since: i64,
}

pub(super) fn device_ask_id(chat: &str, run: &str, id: &str) -> String {
    format!("device:{chat}:{run}:{id}")
}

impl DeviceQuestion {
    /// The question in the one list of what waits (docs/genui-plan.md slice 6): an approval, id `device:<chat>:<run>:<id>`.
    pub fn waiting(&self) -> sequence_core::asks::Waiting {
        sequence_core::asks::Waiting {
            id: device_ask_id(&self.chat_id, &self.run, &self.id),
            kind: "approval",
            thread: self.thread_id,
            title: self.label.clone(),
            asked_at: self.since,
        }
    }
}

/// The chat, run and question a `device:` ask id names (the chat id may hold colons; the run and question do not).
pub fn device_ask(id: &str) -> Option<(&str, &str, &str)> {
    let mut parts = id.strip_prefix("device:")?.rsplitn(3, ':');
    let (q, run, chat) = (parts.next()?, parts.next()?, parts.next()?);
    Some((chat, run, q))
}

/// A computer waiting for this person's yes on a device code, with the number both screens show and the kind of
/// link asked for (`computer`, or `remote` for a served client: linked, never in the circle).
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct DeviceJoin {
    pub request: String,
    pub name: String,
    pub pair_number: String,
    /// `remote` for a served client; absent (a computer) reads as every link did before kinds.
    #[serde(skip_serializing_if = "is_computer")]
    pub kind: DeviceKind,
    /// When the request came, or the held yes was heard, for the row's age (964); left out when not known.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub at: Option<i64>,
}

fn is_computer(k: &DeviceKind) -> bool {
    *k == DeviceKind::Computer
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct DeviceList {
    pub devices: Vec<DeviceRow>,
    pub waiting: Vec<DeviceJoin>,
    /// Computers whose device code this one used and that said yes, waiting for this person's yes too (840);
    /// `request` is that computer's key, for `devices_confirm`.
    pub confirm: Vec<DeviceJoin>,
    /// Computers whose yes was held here when the app stopped: this start ended each as a no (840), by name.
    pub ended: Vec<String>,
    /// Computers that removed this one: the link has ended there. Each stays until Remove here (`devices_remove`
    /// with its key) or a new link with it.
    pub ended_there: Vec<DeviceEnded>,
}

/// A computer that another one removed, and linking by the person's GitHub account (`github_link`). It does not link by
/// the account again on its own: only the person at it asks again, and that ask waits for a yes on another computer,
/// since the others know its key was removed.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Rejoin {
    /// It heard it was removed: it hosts, uses and answers no code by the account.
    Out,
    /// The person at it asked to link again (a new GitHub sign-in here, or `link` typed on a server): its line on the
    /// account says so, and the first code it uses there makes the ask.
    Asking,
    /// That ask is made: it waits for a yes on another computer, and takes that yes when it comes.
    Asked,
}

impl Rejoin {
    /// What the row of the computer that removed this one says, the same words at a server's terminal.
    pub fn line(self) -> &'static str {
        match self {
            Rejoin::Out => "Removed this computer.",
            Rejoin::Asking => "Your ask to link again is on its way to your other computers.",
            Rejoin::Asked => {
                "Your ask to link again waits for a yes on one of your other computers."
            }
        }
    }
}

/// The name a removed computer gives the remover when no removal names one (`DeviceEnded` with an empty `name`).
pub const SOME_COMPUTER: &str = "One of your computers";

/// A computer that removed this one, by its key and the name this computer knew it by.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct DeviceEnded {
    pub key: String,
    pub name: String,
}

/// A device code to show: the code, its link and the link's QR modules (rows; true is dark).
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct PairCode {
    pub code: String,
    pub link: String,
    pub expires_at: i64,
    pub qr: Vec<Vec<bool>>,
}

/// A device code as `create_invite` made it (here, or on the host), as Add device shows it, with its id in the book.
pub(crate) fn pair_code(v: &Value, now: i64) -> R<(String, PairCode)> {
    let link = v["link"].as_str().unwrap_or_default().to_string();
    let id = v["id"].as_str().unwrap_or_default().to_string();
    Ok((
        id,
        PairCode {
            code: v["code"].as_str().unwrap_or_default().into(),
            qr: seq_peer::qr::qr(&link).ok_or("the link does not fit a QR code")?,
            expires_at: v["expires_at"].as_i64().unwrap_or(now),
            link,
        },
    ))
}

/// Where `scripts/install-node.sh` is served (its own default; `SEQ_NODE_BASE_URL` points both at a mirror).
pub fn node_base() -> String {
    std::env::var("SEQ_NODE_BASE_URL")
        .ok()
        .filter(|b| !b.is_empty())
        .unwrap_or_else(|| "https://github.com/naidx0/nova/releases/latest/download".to_string())
}

/// POSIX-shell quote only when a base needs it. URLs and pairing codes normally stay exactly as the manual line shows.
fn shell_word(s: &str) -> String {
    if !s.is_empty()
        && s.chars().all(|c| {
            c.is_ascii_alphanumeric()
                || matches!(c, '@' | '%' | '_' | '+' | '=' | ':' | ',' | '.' | '/' | '-')
        })
    {
        s.to_string()
    } else {
        format!("'{}'", s.replace('\'', "'\\''"))
    }
}

/// The one line a server runs to install its node and ask to link with this code.
pub fn server_line(base: &str, code: &str) -> String {
    format!(
        "curl -fsSL {}/install-node.sh | sh -s -- --join {} --accept-notice",
        shell_word(base.trim_end_matches('/')),
        shell_word(code)
    )
}

/// The SSH form of [`server_line`]: fd 3 keeps the SSH session's stdin open across the download pipe, so the
/// install script can pass the pairing answer to seq-node without a remote terminal.
pub fn ssh_server_line(base: &str, code: &str) -> String {
    format!("exec 3<&0; {}", server_line(base, code))
}

/// Shell-like words of one ssh_config line: comments end outside quotes, quotes group, and a backslash quotes the
/// next character outside single quotes. ssh_config's own quoting is close enough for Host aliases.
fn ssh_words(line: &str) -> Vec<String> {
    let mut out = vec![];
    let mut word = String::new();
    let mut quote = None;
    let mut escaped = false;
    for c in line.chars() {
        if escaped {
            word.push(c);
            escaped = false;
        } else if c == '\\' && quote != Some('\'') {
            escaped = true;
        } else if let Some(q) = quote {
            if c == q {
                quote = None;
            } else {
                word.push(c);
            }
        } else if c == '\'' || c == '"' {
            quote = Some(c);
        } else if c == '#' {
            break;
        } else if c.is_whitespace() {
            if !word.is_empty() {
                out.push(std::mem::take(&mut word));
            }
        } else {
            word.push(c);
        }
    }
    if escaped {
        word.push('\\');
    }
    if !word.is_empty() {
        out.push(word);
    }
    out
}

/// Host aliases named in ssh_config text: every usable pattern on each `Host` line, in file order, with wildcards,
/// negations and duplicates left out. Pure parsing: no Include is followed and no network or machine state is read.
pub fn parse_ssh_config_hosts(text: &str) -> Vec<String> {
    let mut seen = std::collections::HashSet::new();
    let mut out = vec![];
    for line in text.lines() {
        let mut words = ssh_words(line);
        if words.is_empty() {
            continue;
        }
        let mut first = words.remove(0);
        let mut inline = None;
        if !first.eq_ignore_ascii_case("host") {
            if first.len() > 5 && first[..5].eq_ignore_ascii_case("host=") {
                inline = Some(first.split_off(5));
            } else {
                continue;
            }
        }
        for host in inline.into_iter().chain(words) {
            if host.is_empty()
                || host.starts_with('!')
                || host.contains(['*', '?'])
                || !seen.insert(host.clone())
            {
                continue;
            }
            out.push(host);
        }
    }
    out
}

/// A device code, made on the host when there is one (the other computer's ask waits there; `true`), else here. A
/// computer still reaching its relay is asked again for a few seconds, as for a room link.
fn device_code(p: &super::commands::Peers) -> R<(String, PairCode, bool)> {
    super::commands::wait_for_relay(|| match super::host::device_code(p, None) {
        Some(made) => made.map(|(id, pair)| (id, pair, true)),
        None => p.with(|m| {
            m.host_refusal()?;
            (m.device_code_with_id(now_ms())).map(|(id, pair)| (id, pair, false))
        }),
    })
}

/// The SSH host argument is passed as an argument, never through a local shell. It is still a boundary value copied
/// into a remote command invocation, so option injection, whitespace/control characters and shell metacharacters are
/// refused here before any process starts.
pub fn validate_ssh_host(host: &str) -> R<()> {
    let bad = host.is_empty()
        || host.starts_with('-')
        || host.chars().any(|c| {
            c.is_whitespace()
                || c.is_control()
                || matches!(
                    c,
                    ';' | '|' | '&' | '$' | '`' | '<' | '>' | '(' | ')' | '\\' | '\'' | '"'
                )
        });
    if bad {
        Err("not a safe SSH host or alias".to_string())
    } else {
        Ok(())
    }
}

/// The hosts of `home/.ssh/config`; a missing file is simply no quick picks.
fn ssh_hosts_in(home: &Path) -> R<Vec<String>> {
    match std::fs::read_to_string(home.join(".ssh").join("config")) {
        Ok(text) => Ok(parse_ssh_config_hosts(&text)),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(vec![]),
        Err(e) => Err(e.to_string()),
    }
}

/// The last non-blank line a failed command printed, preferring stderr, as the rest of the shell's CLI errors do.
fn last_line(stdout: &[u8], stderr: &[u8]) -> Option<String> {
    [stderr, stdout].into_iter().find_map(|bytes| {
        String::from_utf8_lossy(bytes)
            .lines()
            .map(str::trim)
            .rev()
            .find(|l| !l.is_empty())
            .map(str::to_string)
    })
}

fn pipe_reader(
    mut pipe: impl std::io::Read + Send + 'static,
    sink: std::sync::Arc<sequence_core::sync::Mutex<Vec<u8>>>,
    over: std::sync::Arc<std::sync::atomic::AtomicBool>,
) -> std::thread::JoinHandle<()> {
    std::thread::spawn(move || {
        let mut chunk = [0u8; 16 * 1024];
        loop {
            match pipe.read(&mut chunk) {
                Ok(0) | Err(_) => return,
                Ok(n) => {
                    let mut s = sink.lock().unwrap_or_else(|e| e.into_inner());
                    let room = (64 * 1024usize).saturating_sub(s.len());
                    s.extend_from_slice(&chunk[..n.min(room)]);
                    if n > room {
                        over.store(true, std::sync::atomic::Ordering::SeqCst);
                        return;
                    }
                }
            }
        }
    })
}

/// Run OpenSSH with no shell and no interactive prompts. The remote install preserves this process's stdin on fd 3;
/// this writes one `yes` only after stdout shows the exact pairing number the laptop is holding for the new request,
/// so a mismatched or unanswered pairing is never confirmed.
fn run_ssh_link(
    program: &std::ffi::OsStr,
    host: &str,
    command: &str,
    mut pair_number: impl FnMut() -> Option<String>,
    timeout: std::time::Duration,
    envs: &[(String, String)],
) -> R<()> {
    use sequence_core::sync::Mutex;
    use std::io::Write;
    use std::process::Stdio;
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::sync::Arc;

    let mut c = std::process::Command::new(program);
    sequence_core::process::hide_console(&mut c);
    c.args(["-o", "BatchMode=yes", "--"]).arg(host).arg(command);
    c.stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    for (k, v) in envs {
        c.env(k, v);
    }
    let mut child = c.spawn().map_err(|e| format!("could not start ssh: {e}"))?;
    let mut stdin = child.stdin.take();
    let stdout_pipe = child
        .stdout
        .take()
        .ok_or_else(|| "ssh stdout did not open".to_string())?;
    let stderr_pipe = child
        .stderr
        .take()
        .ok_or_else(|| "ssh stderr did not open".to_string())?;
    let stdout = Arc::new(Mutex::new(Vec::new()));
    let stderr = Arc::new(Mutex::new(Vec::new()));
    let over = Arc::new(AtomicBool::new(false));
    let readers = vec![
        pipe_reader(stdout_pipe, stdout.clone(), over.clone()),
        pipe_reader(stderr_pipe, stderr.clone(), over.clone()),
    ];
    let start = std::time::Instant::now();
    let mut answered = false;
    let mut status = None;
    let mut why = None;
    while status.is_none() && why.is_none() {
        if !answered {
            if let Some(number) = pair_number() {
                let seen = {
                    let out = stdout.lock().unwrap_or_else(|e| e.into_inner());
                    !number.is_empty() && out.windows(number.len()).any(|w| w == number.as_bytes())
                };
                if seen {
                    if let Some(mut input) = stdin.take() {
                        if input
                            .write_all(b"yes\n")
                            .and_then(|()| input.flush())
                            .is_ok()
                        {
                            answered = true;
                        }
                    }
                }
            }
        }
        if over.load(Ordering::SeqCst) {
            why = Some("ssh printed too much output".to_string());
        } else if start.elapsed() >= timeout {
            why = Some("ssh did not finish linking before the pairing code expired".to_string());
        }
        if why.is_some() {
            let _ = child.kill();
        }
        match child.try_wait() {
            Ok(Some(s)) => status = Some(s),
            Ok(None) => std::thread::sleep(std::time::Duration::from_millis(20)),
            Err(e) => why = Some(e.to_string()),
        }
    }
    let _ = child.wait();
    for r in readers {
        let _ = r.join();
    }
    let out = std::mem::take(&mut *stdout.lock().unwrap_or_else(|e| e.into_inner()));
    let err = std::mem::take(&mut *stderr.lock().unwrap_or_else(|e| e.into_inner()));
    if let Some(e) = why {
        return Err(last_line(&out, &err).unwrap_or(e));
    }
    match status.and_then(|s| s.code()) {
        Some(0) => Ok(()),
        Some(code) => {
            Err(last_line(&out, &err).unwrap_or_else(|| format!("ssh exited with code {code}")))
        }
        None => {
            Err(last_line(&out, &err)
                .unwrap_or_else(|| "ssh ended without an exit code".to_string()))
        }
    }
}

const SSH_LINK_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(12 * 60);

impl Api {
    pub(crate) fn peers(&self) -> R<super::commands::Peers> {
        self.live
            .get()
            .and_then(|l| l.peers.get().cloned())
            .ok_or_else(|| format!("{}: peer chats are not started", super::NOT_CONNECTED))
    }

    /// 617: this computer, then the circle's others with presence and path, and the computers waiting for a yes.
    pub fn devices_list(&self) -> R<DeviceList> {
        match self.peers() {
            Ok(p) if p.running() => {
                let mut list = p.with(|m| Ok(m.device_list()))?;
                list.waiting.extend(super::host::device_joins(&p));
                Ok(list)
            }
            _ => Ok(DeviceList {
                devices: vec![DeviceRow {
                    key: String::new(),
                    name: self
                        .peer_db()
                        .and_then(|db| kept_name(&db))
                        .unwrap_or_else(default_device_name),
                    this: true,
                    online: true,
                    seen_at: None,
                    path: None,
                    memory: None,
                    synced_at: None,
                    folder: None,
                    pair_number: None,
                    agents: vec![],
                    remote: false,
                    account: false,
                    form: Some(this_form().to_string()),
                }],
                waiting: vec![],
                confirm: vec![],
                ended: vec![],
                ended_there: vec![],
            }),
        }
    }

    /// 617 Add device: a code on the host (this computer when it is the host, or there is none) that lives 10 minutes
    /// and always waits for this person's yes.
    pub fn devices_pair(&self) -> R<PairCode> {
        device_code(&self.peers()?).map(|(_, pair, _)| pair)
    }

    /// Whether another computer is the host, so a device or friend code is a round trip to it: a window asks for one
    /// off its own thread.
    pub fn devices_from_host(&self) -> bool {
        let Ok(p) = self.peers() else { return false };
        p.with_quiet(|m| Ok(m.other_host().is_some()))
            .unwrap_or(false)
    }

    /// The computer new links and shares are made on, by its key in hex: one of this person's computers, or none.
    pub fn devices_host(&self) -> Option<String> {
        let p = self.peers().ok()?;
        p.with_quiet(|m| Ok(m.device_host()))
            .ok()
            .flatten()
            .map(|k| k.to_hex())
    }

    /// Make computer `key` the host (this one or a linked computer; `None`: no host). Every computer of the person
    /// takes it with the device sync, so choosing another moves the host.
    pub fn devices_set_host(&self, key: Option<String>) -> R<()> {
        let k = key.as_deref().map(key_of).transpose()?;
        let p = self.peers()?;
        if !p.with(|m| Ok(k.is_none_or(|k| m.may_host(&k))))? {
            return Err("That is not one of your computers.".into());
        }
        let value = k.map(|k| k.to_hex());
        (self.store.lock().map_err(|e| e.to_string())?)
            .app_settings_set(None, &json!({ "device_host": value }))
            .map_err(|e| e.message)?;
        let out = p.with(|m| {
            m.set_device_host(k);
            m.emit("devices://changed", json!({}));
            Ok(())
        });
        if out.is_ok() {
            p.notify_alwayson();
        }
        out
    }

    /// Host aliases from this computer's own `~/.ssh/config`, for the Add sheet's quick picks. This is a local file
    /// parse only: no Include recursion and no network.
    pub fn devices_ssh_hosts(&self) -> R<Vec<String>> {
        ssh_hosts_in(&sequence_core::fakeguard::user_home()?)
    }

    /// Link a server through OpenSSH: a fresh device code, the install command as one remote-command argument, and
    /// `ssh -o BatchMode=yes -- <host> <cmd>` as arguments (never a local shell string). The laptop still asks its
    /// person for the pairing yes; this answers the server's own confirmation only when the server prints the exact
    /// pairing number that request holds here.
    pub async fn devices_link_over_ssh(&self, host: String) -> R<()> {
        self.devices_link_over_ssh_in(host, std::ffi::OsString::from("ssh"), vec![])
            .await
    }

    async fn devices_link_over_ssh_in(
        &self,
        host: String,
        program: std::ffi::OsString,
        envs: Vec<(String, String)>,
    ) -> R<()> {
        validate_ssh_host(&host)?;
        let peers = self.peers()?;
        let p = peers.clone();
        let (book_id, pair, on_host) = crate::rt::spawn_blocking(move || device_code(&p))
            .await
            .map_err(crate::e)??;
        let command = ssh_server_line(&node_base(), &pair.code);
        crate::rt::spawn_blocking(move || {
            let mut held = None;
            let mut asked = std::time::Instant::now();
            let number = move || {
                if held.is_some() {
                    return held.clone();
                }
                // The host is asked at most twice a second; the ssh loop looks every 20 ms.
                if on_host && asked.elapsed() < std::time::Duration::from_millis(500) {
                    return None;
                }
                asked = std::time::Instant::now();
                let found = match on_host {
                    true => super::host::pair_number(&peers, &book_id),
                    false => peers
                        .with_quiet(|m| {
                            Ok(m.book
                                .pending()
                                .iter()
                                .find(|r| r.code == book_id)
                                .map(|r| m.pair_number_with(&r.key)))
                        })
                        .ok()
                        .flatten(),
                };
                if found.is_some() {
                    held = found.clone();
                }
                found
            };
            run_ssh_link(&program, &host, &command, number, SSH_LINK_TIMEOUT, &envs)
        })
        .await
        .map_err(crate::e)?
    }

    /// Yes or no to a computer that used this computer's device code (after both screens showed one number), or the
    /// host's, said on the host (its request under `host::ON_HOST`).
    pub fn devices_answer(&self, request: String, yes: bool) -> R<()> {
        let p = self.peers()?;
        if let Some(done) = super::host::answer_on_host(&p, &request, yes) {
            return done;
        }
        p.with(|m| m.approve_join(&request, yes, now_ms()))
    }

    /// This computer's own yes or no to a computer that said yes to its use of that one's device code, once the person
    /// checked that all six groups of the pairing number match on both screens (840).
    pub fn devices_confirm(&self, key: String, yes: bool) -> R<()> {
        self.peers()?
            .with(|m| m.confirm_pairing_by_person(&key, yes, now_ms()))
    }

    /// Settings, Devices: renames this computer (its key, or empty), or labels a linked one here.
    /// Before peer chats run, this computer's new name is kept in their store, where the node reads it when it starts
    /// and tells it to each computer it links.
    pub fn devices_rename(&self, key: String, name: String) -> R<()> {
        if let Ok(p) = self.peers() {
            return p.with(|m| m.rename_device(&key, &name));
        }
        let name = name_ok(&name)?;
        if !key.is_empty() {
            return Err("That computer is not linked.".into());
        }
        let db = self
            .peer_db()
            .ok_or_else(|| format!("{}: no data folder", super::NOT_CONNECTED))?;
        std::fs::create_dir_all(db.parent().unwrap_or(&db)).map_err(crate::e)?;
        super::store::PeerDb::open(&db)?
            .write(|t| t.put("device_name", &Some(name.to_string())))?;
        self.events.emit("devices://changed", json!({}));
        Ok(())
    }

    /// The peer store's file (`<data>/peers/peers.db`), as the node opens it.
    fn peer_db(&self) -> Option<PathBuf> {
        self.live
            .get()
            .map(|l| l.data.join("peers").join("peers.db"))
    }

    /// Settings, Devices, Work folder: the folder every link's chat this computer hosts runs in (538).
    pub fn devices_set_folder(&self, folder: String) -> R<()> {
        self.peers()?
            .with(|m| m.choose_device_folder(PathBuf::from(folder), now_ms()))
    }

    /// Remove a computer from the circle: here now, on every other member as it hears it, and the removed one is
    /// refused from then on.
    pub fn devices_remove(&self, key: String) -> R<bool> {
        self.peers()?.with(|m| m.unlink(&key, now_ms()))
    }

    /// Where this computer stands after another one removed it ([`Rejoin`]); `None` when no computer did, or once it
    /// links again. Peer chats not started is `None`.
    pub fn devices_rejoin(&self) -> Option<Rejoin> {
        (self.peers())
            .and_then(|p| p.with_quiet(|m| Ok(m.rejoin())))
            .ok()
            .flatten()
    }

    /// The person here signed in to GitHub again: a computer another one removed asks to link again by the account.
    /// True when it was out and now asks.
    pub fn devices_link_again(&self) -> R<bool> {
        self.peers()?.with(|m| m.link_by_account_again())
    }

    /// Order-independent 6-digit SAS verification code (`"NNN NNN"`) for pairing this machine with `peer_key` (hex).
    pub fn peer_sas_code(&self, peer_key: String) -> crate::R<String> {
        let peer = KeyId::from_hex(&peer_key).ok_or_else(|| "not a machine key".to_string())?;
        let p = self.peers()?;
        p.with_quiet(|m| Ok(seq_peer::sas_code_for_keys(&m.key(), &peer)))
    }

    /// Reset dial backoffs and immediately probe degraded/kept peers after OS sleep/wake or network change.
    /// Returns `true` when the active peer transport supports wake-redial and triggered a probe, `false` when peer
    /// chats are not started or use a transport without redial.
    pub fn peer_wake_redial(&self) -> crate::R<bool> {
        let Ok(p) = self.peers() else {
            return Ok(false);
        };
        if !p.running() {
            return Ok(false);
        }
        p.with(|m| Ok(m.net.wake_redial()))
    }

    /// 636: the questions linked computers' runs wait on here. Read without waking the pump; peer chats not started
    /// is an empty list (the runner's hold then denies).
    pub fn device_questions(&self) -> Vec<DeviceQuestion> {
        self.peers()
            .and_then(|p| p.with_quiet(|m| Ok(m.device_questions())))
            .unwrap_or_default()
    }

    /// 636: answer one of [`Api::device_questions`], once.
    pub fn device_question_answer(&self, chat_id: &str, run: &str, id: &str, allow: bool) -> R<()> {
        self.peers()
            .map_err(|_| QUESTION_GONE.to_string())?
            .with(|m| m.answer_device_question(chat_id, run, id, allow))
    }

    /// B2: answer a linked computer's question from the thread it shows in, as Home and the thread's card do. Only
    /// `allow` and `deny` carry (the link takes one yes or no, never a standing grant); the id must be one listed now
    /// and bound to `thread`. Anything else sends nothing and leaves the question waiting.
    pub fn device_question_answer_in(&self, thread: i64, id: &str, decision: &str) -> R<()> {
        let (chat, run, q) = device_ask(id).ok_or(QUESTION_GONE)?;
        let allow = match decision {
            "allow" => true,
            "deny" => false,
            _ => return Err("A linked computer's question takes only Approve or Deny.".into()),
        };
        if !self
            .device_questions()
            .iter()
            .any(|w| w.waiting().id == id && w.thread_id == Some(thread))
        {
            return Err(QUESTION_GONE.into());
        }
        self.device_question_answer(chat, run, q, allow)
    }

    /// 617 remote reads: the asks of every linked computer parked for this person's yes, drawn as the Devices
    /// card's held-read rows. Peer chats not started is an empty list.
    pub fn remote_reads_held(&self) -> R<Vec<HeldReadRow>> {
        match self.peers() {
            Ok(p) if p.running() => {
                p.with(|m| Ok(m.reads_held(now_ms()).iter().map(held_row).collect()))
            }
            _ => Ok(vec![]),
        }
    }

    /// `device`'s standing read grants here: `Some(true)` it may always read that scope, `Some(false)` it may
    /// never, `None` asks. Read with the list so a granted computer's row can say so.
    pub fn remote_access(&self, device: &str) -> R<(Option<bool>, Option<bool>)> {
        let peer = KeyId::from_hex(device).ok_or_else(|| "not a device key".to_string())?;
        self.peers()?.with(|m| {
            let (session, brain, _) = m.remote_access(&peer);
            Ok((session, brain))
        })
    }

    /// The card's Allow once: answer held `req` now and keep no grant.
    pub fn remote_read_once(&self, req: String) -> R<()> {
        self.peers()?.with(|m| {
            m.remote_read_once(&req, now_ms());
            Ok(())
        })
    }

    /// The card's Always/Never: `scope` ("session_body" or "brain") is signed for `device` either way; its matching
    /// held reads are answered or refused.
    pub fn remote_access_set(&self, device: String, scope: &str, allow: bool) -> R<()> {
        let peer = KeyId::from_hex(&device).ok_or_else(|| "not a device key".to_string())?;
        let scope = match scope {
            "session_body" => ReadScope::SessionBody,
            "brain" => ReadScope::Brain,
            _ => return Err("not a read scope".to_string()),
        };
        self.peers()?.with(|m| {
            m.remote_access_set(&peer, scope, allow, now_ms());
            Ok(())
        })
    }

    /// b5: builds, artifacts and files saved to this computer's and every linked computer's blob store, merged
    /// from the catalogs the devices already exchange, newest first.
    pub fn blobs_mine(&self) -> R<Vec<DeviceBlob>> {
        self.peers()?.with(|m| Ok(m.blobs_mine()))
    }

    /// b5: pull `hash` to this computer from the linked computer `from_device` (its key); a partial kept here
    /// resumes from its own byte offset and the blob shows only once its hash checks out.
    pub fn blob_fetch(&self, hash: String, from_device: String) -> R<()> {
        self.peers()?
            .with(|m| m.blob_fetch(&hash, &from_device, now_ms()))
    }

    /// T75 Run here: the thread's next turns run on a linked computer by key. The
    /// thread says so in one line. `device` is the computer's key; empty undoes it: the per-chat override is cleared
    /// and the thread says it runs here again (541).
    pub fn device_run_turn(&self, device: String, thread_id: i64) -> R<Value> {
        let linked = if device.trim().is_empty() {
            None
        } else {
            self.linked_machine(&device)
        };
        let s = self.store.lock().unwrap();
        s.thread(thread_id)
            .map_err(|e| e.to_string())?
            .ok_or("That chat is gone.")?;
        if device.trim().is_empty() {
            s.set_kv(&run_on_key(thread_id), "")
                .map_err(|e| e.to_string())?;
            s.add_message(thread_id, "agent", "note", "Running on this computer")
                .map_err(|e| e.to_string())?;
            return Ok(json!({ "thread_id": thread_id, "device": null, "name": "this computer" }));
        }
        let name = linked
            .map(|d| d.name)
            .or_else(|| {
                let t = device_pilot(&s, &device)?;
                Some(
                    t.device
                        .map(|d| d.name)
                        .filter(|n| !n.is_empty())
                        .unwrap_or(t.name),
                )
            })
            .ok_or("That computer is unlinked.")?;
        s.set_kv(&run_on_key(thread_id), &device)
            .map_err(|e| e.to_string())?;
        s.add_message(thread_id, "agent", "note", &format!("Running on {name}"))
            .map_err(|e| e.to_string())?;
        Ok(json!({ "thread_id": thread_id, "device": device, "name": name }))
    }

    /// New thread on a computer (new-thread plan slice 1, T3 Code's environment pick): `create_thread`, then the same
    /// `run_on` pin Run here writes, so the thread's first turn goes there. No note line: nothing moved. `device` is a
    /// linked computer's key; none or empty is this computer. An unknown key is refused before creating the thread.
    /// On a linked computer `project` is a folder there (picked from its projects or folders): its runs work there.
    pub fn create_thread_on(
        &self,
        title: String,
        agent: String,
        kind: Option<String>,
        project: Option<String>,
        worktree: Option<bool>,
        device: Option<String>,
    ) -> R<i64> {
        self.create_thread_placed(title, agent, kind, project, worktree, device, None)
    }

    /// [`Api::create_thread_on`], with the repository the linked computer reported for `project` there
    /// (`git:host/owner/repo`). On a linked computer the thread and where it runs are one transaction.
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn create_thread_placed(
        &self,
        title: String,
        agent: String,
        kind: Option<String>,
        project: Option<String>,
        worktree: Option<bool>,
        device: Option<String>,
        repo: Option<&str>,
    ) -> R<i64> {
        let Some(key) = device.filter(|d| !d.trim().is_empty()) else {
            return self.create_thread(title, agent, kind, project, worktree);
        };
        if device_pilot(&self.store.lock().unwrap(), &key).is_none() {
            self.linked_machine(&key)
                .ok_or("That computer is unlinked.")?;
        }
        let project = project.filter(|p| !p.trim().is_empty());
        let repo_folder = |p: &str| sequence_core::worktree::is_repo(Path::new(p));
        if worktree == Some(true) && !project.as_deref().is_some_and(repo_folder) {
            return Err("A new worktree needs a folder that is a git repository. Pick Local, or a repository folder.".into());
        }
        let s = self.store.lock().unwrap();
        let id = s
            .create_thread_on(
                &title,
                &agent,
                kind.as_deref().unwrap_or("chat"),
                project.as_deref(),
                &key,
                repo,
            )
            .map_err(|e| e.to_string())?;
        if let (Some(true), Some(folder)) = (worktree, project.as_deref()) {
            let _ = s.set_thread_worktree(id, Some(("", folder)));
        }
        Ok(id)
    }

    /// The computer each thread runs on, for the thread list (beside `list_threads`, as `thread_marks` is: many
    /// callers build `Thread`). Only threads pinned to a linked computer are listed; the rest run on this computer.
    pub fn thread_computers(&self) -> R<std::collections::BTreeMap<i64, ThreadComputer>> {
        let threads = self.list_threads()?;
        let rows = self.devices_list()?.devices;
        let mut out = std::collections::BTreeMap::new();
        // A copy of another computer's thread is that computer's, named as Devices lists it.
        let ids: Vec<i64> = threads.iter().map(|t| t.id).collect();
        // One read for every thread's owner and Run here pin.
        let (owned, pins) = self.reads(move |s| {
            let owned: Vec<(i64, String)> = (ids.iter())
                .filter_map(|&id| Some((id, s.thread_owner(id).ok()??.device)))
                .collect();
            let pins: Vec<(i64, String, Option<sequence_core::teammates::Teammate>)> = (ids.iter())
                .filter_map(|&id| {
                    let key = s
                        .kv(&run_on_key(id))
                        .ok()
                        .flatten()
                        .filter(|k| !k.trim().is_empty())?;
                    let pilot = device_pilot(s, &key);
                    Some((id, key, pilot))
                })
                .collect();
            Ok::<_, String>((owned, pins))
        })?;
        for (id, device) in owned {
            if let Some(c) = self.owner_computer(&device, &rows) {
                out.insert(id, c);
            }
        }
        for (id, key, pilot) in pins {
            if out.contains_key(&id) {
                continue;
            }
            let row = rows.iter().find(|d| d.key == key);
            let name = row
                .map(|d| d.name.clone())
                .or_else(|| {
                    pilot
                        .as_ref()
                        .and_then(|p| p.device.as_ref().map(|d| d.name.clone()))
                })
                .filter(|n| !n.is_empty())
                .or_else(|| pilot.as_ref().map(|p| p.name.clone()))
                .unwrap_or_default();
            let linked = pilot.is_some() || row.is_some_and(|d| !d.this && d.pair_number.is_none());
            let online = linked && row.is_some_and(|d| d.online);
            out.insert(
                id,
                ThreadComputer {
                    key,
                    name,
                    online,
                    linked,
                },
            );
        }
        Ok(out)
    }

    /// The pilot on the linked computer this thread's turns run on (Run here), if any.
    pub fn device_route(&self, thread_id: i64) -> Option<sequence_core::teammates::Teammate> {
        match self.run_route(thread_id) {
            RunRoute::Device(t) => Some(*t),
            _ => None,
        }
    }

    fn linked_machine(&self, key: &str) -> Option<sequence_core::teammates::Device> {
        self.peers()
            .ok()?
            .with_quiet(|m| {
                if !m.is_linked(key) {
                    return Ok(None);
                }
                Ok(m.device_list()
                    .devices
                    .into_iter()
                    .find(|d| !d.this && d.key == key && d.pair_number.is_none())
                    .map(|d| sequence_core::teammates::Device {
                        key: d.key,
                        name: d.name,
                    }))
            })
            .ok()
            .flatten()
    }

    /// A pin without a legacy Pilot resolves by device key. A lost link refuses the turn.
    pub fn run_route(&self, thread_id: i64) -> RunRoute {
        let owner = self
            .store
            .lock()
            .unwrap()
            .thread_owner(thread_id)
            .ok()
            .flatten();
        if let Some(o) = owner {
            let rows = self.devices_list().map(|l| l.devices).unwrap_or_default();
            let name = self.owner_computer(&o.device, &rows).map(|c| c.name);
            return RunRoute::Elsewhere(name.unwrap_or_else(|| OTHER_COMPUTER.into()));
        }
        let s = self.store.lock().unwrap();
        match s.kv(&run_on_key(thread_id)).ok().flatten() {
            Some(key) if !key.trim().is_empty() => match device_pilot(&s, &key) {
                Some(t) => RunRoute::Device(Box::new(t)),
                None => {
                    drop(s);
                    self.linked_machine(&key)
                        .map(RunRoute::Machine)
                        .unwrap_or(RunRoute::Unlinked)
                }
            },
            _ => RunRoute::Local,
        }
    }
}

impl Api {
    pub(crate) fn online_thread_owner(
        &self,
        owner: &sequence_core::memlayers::ThreadOwner,
    ) -> R<ThreadComputer> {
        if !owner.confirmed {
            return Err("Waiting for the thread's computer to sync.".into());
        }
        self.owner_computer(&owner.device, &self.devices_list()?.devices)
            .filter(|c| c.online && c.linked)
            .ok_or_else(|| "This thread's computer is offline.".into())
    }

    /// The linked computer whose memory log names itself `device` (the device circle maps it to its key), as `rows`
    /// list it; `None` while the circle does not know it.
    pub(crate) fn owner_computer(
        &self,
        device: &str,
        rows: &[DeviceRow],
    ) -> Option<ThreadComputer> {
        let peers = self.live.get()?.peers.get()?.clone();
        let key = peers
            .with(|m| Ok(m.social.circle().and_then(|c| c.device_key(device))))
            .ok()
            .flatten()?
            .to_hex();
        let row = rows.iter().find(|d| d.key == key)?;
        Some(ThreadComputer {
            key,
            name: row.name.clone(),
            online: row.online,
            linked: true,
        })
    }
}

/// How a turn refused in a copy of another computer's thread names that computer when this one cannot.
pub const OTHER_COMPUTER: &str = "your other computer";

/// Why a turn in a copy of `name`'s thread does not run here.
pub fn runs_elsewhere(name: &str) -> String {
    format!("This thread runs on {name}. Continue it there.")
}

/// The computer a thread runs on (`thread_computers`): its key, its name, whether it is reachable now, and whether
/// its Pilot row is still here (`false`: the pin is stale and a turn is refused as unlinked).
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct ThreadComputer {
    pub key: String,
    pub name: String,
    pub online: bool,
    pub linked: bool,
}

/// What a thread's Run here pin resolves to (665).
pub enum RunRoute {
    /// No pin: the turn runs here.
    Local,
    /// A linked machine with no Pilot identity.
    Machine(sequence_core::teammates::Device),
    /// Pinned to a linked computer whose Pilot row is here: the turn goes through it.
    Device(Box<sequence_core::teammates::Teammate>),
    /// Pinned to a computer whose Pilot row is gone: the turn is refused, never run here quietly.
    Unlinked,
    /// A copy of a thread another of the person's computers owns (named here): it runs there, in its own folder, so a
    /// turn here is refused ([`runs_elsewhere`]), never started with no folder.
    Elsewhere(String),
}

pub(crate) use sequence_core::store::run_on_key;

/// The linked computer thread `thread_id` is pinned to run on (Run here, New on another computer), if any.
pub(crate) fn run_on(s: &sequence_core::store::Store, thread_id: i64) -> Option<String> {
    (s.kv(&run_on_key(thread_id)).ok().flatten()).filter(|k| !k.trim().is_empty())
}

/// Where thread `thread_id`'s asks run on the linked computer `key` ([`DevicePlace`]): a thread of its own there,
/// named as it is here, and the folder it was started in there, when it was started there, with the repository that
/// computer reported for it: every prompt carries it, so that computer refuses a folder that is no longer a checkout of it.
pub fn device_place_of(s: &sequence_core::Store, thread_id: i64, key: &str) -> R<DevicePlace> {
    let there = s
        .run_on_project(thread_id)
        .map_err(crate::e)?
        .filter(|p| p.device == key);
    Ok(DevicePlace {
        thread: s.sync_uid("thread", &thread_id.to_string()).ok(),
        title: s.thread(thread_id).ok().flatten().map(|t| t.title),
        repo: (there.as_ref())
            .and_then(|p| p.project.strip_prefix("git:"))
            .map(str::to_string),
        folder: there.map(|p| p.folder),
    })
}

pub(crate) fn placement(
    s: &sequence_core::Store,
    key: &str,
) -> Option<sequence_core::teammates::Device> {
    device_pilot(s, key).and_then(|t| t.device).or_else(|| {
        s.known_devices()
            .ok()?
            .into_iter()
            .find(|d| d.key == key)
            .map(|d| sequence_core::teammates::Device {
                key: d.key,
                name: d.name,
            })
    })
}

/// The pilot made for a linked computer when it paired (its `device` key).
pub fn device_pilot(
    s: &sequence_core::Store,
    key: &str,
) -> Option<sequence_core::teammates::Teammate> {
    s.teammates()
        .ok()?
        .into_iter()
        .find(|t| t.device.as_ref().is_some_and(|d| d.key == key))
}

/// A run this computer asked of a linked one: where its events show here, and its answer so far.
#[derive(Debug, Clone)]
pub struct DeviceRun {
    pub key: KeyId,
    pub message_id: String,
    pub thread: Option<i64>,
    pub task: Option<String>,
    pub text: String,
    phase: DeviceRunPhase,
    /// Its open questions: memory only, so they end with the run, the link and the app.
    questions: Vec<Question>,
}

#[derive(Debug, Clone)]
struct Question {
    id: String,
    label: String,
    since: i64,
    /// Answered here (Yes or No), at that count of its computer's link downs: a later down may have lost it, so it
    /// is sent again (review N3, review32 F3).
    answered: Option<(u32, bool)>,
}

/// What another computer asks is shown only as one plain line with nothing hidden in it: no control, format, private
/// use, surrogate or unassigned character (General_Category C*), default ignorable or object replacement, so what the
/// person reads is the whole question. Words are spaced by one plain space and a character carries at most
/// [`MAX_MARKS`] combining marks (General_Category M*, every script): other spaces, blanks and stacked marks could
/// push its end ("on Home PC?") behind the row's ellipsis.
fn showable(label: &str) -> bool {
    let gc = CodePointMapData::<GeneralCategory>::new();
    let ignorable = CodePointSetData::new::<DefaultIgnorableCodePoint>();
    let mut marks = 0;
    views::plain_line(label, 200)
        && !label.trim().contains("  ")
        && label.chars().all(|c| {
            let cat = gc.get(c);
            marks = if GeneralCategoryGroup::Mark.contains(cat) {
                marks + 1
            } else {
                0
            };
            marks <= MAX_MARKS
                && !(c.is_whitespace() && c != ' ')
                && !matches!(c, '\u{2800}' | '\u{FFFC}')
                && !GeneralCategoryGroup::Other.contains(cat)
                && !ignorable.contains(c)
        })
}

#[derive(Debug, Clone)]
enum DeviceRunPhase {
    Streaming {
        failure: Option<String>,
    },
    Terminal {
        outcome: PeerOutcome,
        text: String,
        authoritative: bool,
        retry_at: std::time::Instant,
        retry_count: u8,
    },
}

/// The link's chat id, the same on both computers.
pub fn device_chat_id(a: &KeyId, b: &KeyId) -> String {
    let (lo, hi) = if a.0 <= b.0 { (a, b) } else { (b, a) };
    let h = sha256_hex(&[b"seq/v1/device-chat\n", &lo.0, &hi.0]);
    format!("dev-{}", &h[..24])
}

/// This computer's name for the other one: the system's name for it, else a plain one.
pub fn default_device_name() -> String {
    static NAME: std::sync::OnceLock<String> = std::sync::OnceLock::new();
    NAME.get_or_init(|| {
        let env = |v: &str| std::env::var(v).ok();
        device_name_from(&[env("COMPUTERNAME"), env("HOSTNAME"), system_name()])
    })
    .clone()
}

/// The first plain name of `names` (the environment's, then the system's), else a plain one.
fn device_name_from(names: &[Option<String>]) -> String {
    (names.iter().flatten())
        .map(|n| n.trim().to_string())
        .find(|n| name_shown(n))
        .unwrap_or_else(|| "This computer".into())
}

/// Whether `name` can name a computer: one plain line, never a bare number (a Windows PC's COMPUTERNAME read
/// "29733").
fn name_shown(name: &str) -> bool {
    let n = name.trim();
    views::plain_line(n, 80) && !n.chars().all(|c| c.is_ascii_digit())
}

/// The name the system shows for this computer (a Mac app has no `HOSTNAME`, so the other computer listed
/// it as "This computer"): the Mac's Computer Name, Linux's host name.
fn system_name() -> Option<String> {
    if cfg!(target_os = "macos") {
        let mut c = std::process::Command::new("/usr/sbin/scutil");
        c.args(["--get", "ComputerName"]);
        sequence_core::process::hide_console(&mut c);
        let out = c.output().ok().filter(|o| o.status.success())?;
        return String::from_utf8(out.stdout).ok();
    }
    if cfg!(windows) {
        // Its host name, as `hostname` prints it, for a COMPUTERNAME that is no name.
        let mut c = std::process::Command::new("hostname");
        sequence_core::process::hide_console(&mut c);
        let out = c.output().ok().filter(|o| o.status.success())?;
        return String::from_utf8(out.stdout).ok();
    }
    std::fs::read_to_string("/etc/hostname").ok()
}

/// A computer's new name, trimmed: one plain line of at most 80 characters.
fn name_ok(name: &str) -> R<&str> {
    let name = name.trim();
    if name.is_empty() {
        return Err("Give the computer a name.".into());
    }
    if !views::plain_line(name, 80) {
        return Err("Keep the name to one line of at most 80 characters.".into());
    }
    Ok(name)
}

/// The name this computer's person gave it, kept in the peer store at `db` (`None`: never renamed, or no store yet).
/// Read without opening the node, so Devices shows it before peer chats run.
fn kept_name(db: &Path) -> Option<String> {
    let db = db
        .is_file()
        .then(|| super::store::PeerDb::open(db).ok())
        .flatten()?;
    db.get::<Option<String>>("device_name")
        .ok()
        .flatten()
        .flatten()
        .filter(|n| name_shown(n))
}

fn key_of(s: &str) -> R<KeyId> {
    KeyId::from_hex(s).ok_or_else(|| "not a machine key".to_string())
}

/// A name another computer sent, as a refusal or a code's preview names it: [`views::clean_name`] at 32 graphemes,
/// the way a card shows such a name (scenes chat/peer.rs `shown_name`).
pub(crate) fn shown(name: &str) -> String {
    views::clean_name(name, "Unnamed", 32)
}

/// What a computer that is not the host says when asked for a new link or share: the host's name, where it is made.
pub fn host_line(host: &str) -> String {
    format!("New links and shares are made on {host}, your host computer. To make them here, make this computer the host in Settings, Devices.")
}

/// What a computer that is not the host says when asked to share a workspace: the share cannot be made on the host,
/// since workspaces stay on the computer they are on.
pub fn share_line(host: &str) -> String {
    format!("Workspaces do not move between your computers, so this one cannot be shared on {host}, your host computer. To share it, make this computer the host in Settings, Devices.")
}

macro_rules! remove_ssh_says {
    () => {
        "SSH links are left alone: a server it linked over SSH stays linked to it, removing a server ends only its link here, and your SSH keys and hosts never change."
    };
}

/// What removing a linked computer does, as the person reads it before Remove: its link's chat ends and what it held
/// here goes (`end_link`), its read and corpus grants end, its threads leave the person's other computers and theirs
/// leave it until it links again (the sync's `drop_thread_owners`), the only thing still sent to it is its unlink (word
/// that it was removed), and SSH links stay as they are ([`REMOVE_SSH_SAYS`]). Each part has its test:
/// `a_removed_computer_leaves_nothing_of_its_links_chat_held_here`, `a_removed_computer_loses_its_corpus_grant_and_is_not_let_in`,
/// `a_removed_computer_s_threads_leave_and_come_back_when_it_links_again`, `a_removed_computer_is_sent_only_word_that_it_was_removed`,
/// `removing_leaves_ssh_links_as_they_are`.
pub const REMOVE_SAYS: &str = concat!(
    "Its chat with this computer ends, it can no longer read anything here, and its threads leave your other computers and theirs leave it until you link it again; it is told it was removed and sent nothing else. ",
    remove_ssh_says!()
);

/// What Remove does to SSH links, in one sentence: removal runs no `ssh` and changes no other link, so a server the
/// removed computer linked over SSH stays its own and removing a server ends only its link here.
pub const REMOVE_SSH_SAYS: &str = remove_ssh_says!();

impl Machine {
    pub(crate) fn device_name(&self) -> String {
        if name_shown(&self.dev.name) {
            self.dev.name.trim().to_string()
        } else {
            default_device_name()
        }
    }

    /// This computer's name, told to its linked computers now and to each one linked later.
    pub fn set_device_name(&mut self, name: &str) {
        self.dev.name = name.trim().into();
        let told = self.device_name();
        self.social.set_device_name(Some(&told));
    }

    /// Settings, Devices: a computer's name, edited on its row, so renaming is easy.
    /// This computer's is the name the others are sent; a linked computer's is this person's label for it here.
    pub fn rename_device(&mut self, key: &str, name: &str) -> R<()> {
        let name = name_ok(name)?;
        if key.is_empty() || key == self.key().to_hex() {
            self.set_device_name(name);
        } else {
            let k = key_of(key)?;
            if !self.social.device_keys().contains(&k) {
                return Err("That computer is not linked.".into());
            }
            self.dev.labels.retain(|(x, _)| *x != k);
            self.dev.labels.push((k, name.to_string()));
        }
        self.save_devices()?;
        self.emit("devices://changed", json!({}));
        Ok(())
    }

    /// b5: this computer's blob store merged with what every linked computer lists.
    pub fn blobs_mine(&self) -> Vec<DeviceBlob> {
        self.social.blobs_mine(&self.device_name())
    }

    /// b5: pull `hash` from the linked computer `from_device` (its key), resuming the partial kept here.
    pub fn blob_fetch(&mut self, hash: &str, from_device: &str, now: i64) -> R<()> {
        self.social.fetch_blob(&key_of(from_device)?, hash, now)
    }

    /// The agents a link's chat offers here (the app sets them from the CLIs it finds).
    /// The computer new links and shares are made on, as Main's `device_host` names it (`None`: no host).
    pub fn set_device_host(&mut self, key: Option<KeyId>) {
        self.host = key;
    }

    /// The host, when it is one of this person's computers (this one, or one of the circle that is no remote); a
    /// host removed or never linked counts as none.
    pub fn device_host(&self) -> Option<KeyId> {
        self.host.filter(|k| self.may_host(k))
    }

    fn may_host(&self, k: &KeyId) -> bool {
        let remote =
            (self.social.devices().iter()).any(|d| d.key == *k && d.kind == DeviceKind::Remote);
        *k == self.key() || (self.social.device_keys().contains(k) && !remote)
    }

    /// Whether this computer is the host.
    pub fn is_host(&self) -> bool {
        self.device_host() == Some(self.key())
    }

    /// New links and shares are made on the host: on any other computer, while there is one, a device code, an SSH
    /// link and a friend code are asked of the host (`peers/host.rs`) and refused with [`host_line`] naming it when it
    /// is out of reach. What is shared already (a guest link into a chat here, an invite into a workspace here) stays
    /// where it is.
    pub(crate) fn host_refusal(&self) -> R<()> {
        match self.other_host() {
            Some(name) => Err(host_line(&name)),
            None => Ok(()),
        }
    }

    /// The host's name, when another computer is the host.
    pub(crate) fn other_host(&self) -> Option<String> {
        let k = self.device_host().filter(|k| *k != self.key())?;
        Some(self.device_shown_name(&k).unwrap_or_else(|| k.short()))
    }

    /// Record what `key` advertised it can run. A later ask for a provider this snapshot lacks,
    /// or an unknown snapshot, is refused before anything is sent.
    pub fn set_peer_capabilities(
        &mut self,
        key: &str,
        caps: seq_clis::MachineCapabilities,
    ) -> R<()> {
        let k = key_of(key)?;
        self.dev.peer_capabilities.insert(k, caps);
        Ok(())
    }

    pub(super) fn check_device_offer(&self, chat: &str, from: &KeyId, provider: &str) -> R<()> {
        if self.dev.withdrawn.contains(&provider) && self.device_chat(from) == chat {
            return Err(format!("This computer no longer offers {provider}."));
        }
        Ok(())
    }

    pub(super) fn update_device_offers(
        &mut self,
        detected: Option<&[String]>,
        allowed: Option<&[String]>,
    ) {
        let (offered, withdrawn): (Vec<_>, Vec<_>) = sequence_core::providers::registry()
            .providers
            .iter()
            .filter(|p| !p.local)
            .map(|p| p.id.as_str())
            .partition(|a| {
                let available = match detected {
                    Some(kinds) => kinds.iter().any(|k| k == a),
                    None => self.dev.agents.iter().any(|(id, _, _)| id == a),
                };
                // Existing desktops may explicitly use a legacy provider hidden from new setups.
                available
                    && allowed.map_or_else(
                        || sequence_core::providers::shown(a),
                        |ids| ids.iter().any(|id| id == a),
                    )
            });
        if allowed.is_some() {
            self.set_withdrawn_agents(withdrawn);
        }
        self.set_device_agents(
            offered
                .into_iter()
                .map(|a| (a.to_string(), a.to_string(), a.to_string()))
                .collect(),
        );
    }

    pub(super) fn set_withdrawn_agents(&mut self, withdrawn: Vec<&'static str>) {
        if self.dev.withdrawn != withdrawn {
            self.dev.agents_sent.clear();
            self.dev.withdrawn = withdrawn;
        }
    }

    pub fn set_device_agents(&mut self, agents: Vec<(String, String, String)>) {
        self.dev.agents = agents
            .into_iter()
            .filter(|(id, n, p)| {
                views::valid_id(id) && views::plain_line(n, 80) && views::valid_id(p)
            })
            .collect();
        self.refresh_local_capabilities();
    }

    /// What this computer can run, from the agents it offers and its work folder, told to its linked computers on the
    /// next heartbeat when it changed.
    fn refresh_local_capabilities(&mut self) {
        let mut providers: Vec<String> =
            self.dev.agents.iter().map(|(_, _, p)| p.clone()).collect();
        providers.sort();
        providers.dedup();
        let reg = sequence_core::providers::registry();
        let acp: Vec<String> = (providers.iter())
            .filter(|p| reg.provider(p).and_then(|r| r.acp_args()).is_some())
            .cloned()
            .collect();
        let repos = self.work_folder().map(|f| f.display().to_string());
        let caps = seq_clis::MachineCapabilities {
            ram_total_mb: seq_clis::capabilities::ram_total_mb(),
            ..seq_clis::MachineCapabilities::from_parts(
                providers,
                acp,
                repos,
                seq_clis::capabilities::ram_free_mb(),
            )
        };
        let changed = (self.dev.local_capabilities.as_ref())
            .is_none_or(|old| capability_tokens(old) != capability_tokens(&caps));
        self.dev.local_capabilities = Some(caps);
        if changed {
            self.presence_changed();
        }
    }

    /// What this computer runs, as it tells its linked computers (unknown before it offered agents).
    pub(crate) fn local_capabilities(&self) -> seq_clis::MachineCapabilities {
        (self.dev.local_capabilities.clone()).unwrap_or_else(seq_clis::MachineCapabilities::unknown)
    }

    /// What each linked computer still linked said it runs.
    pub(crate) fn peer_capabilities(&self) -> Vec<(KeyId, seq_clis::MachineCapabilities)> {
        let linked = self.social.device_keys();
        (self.dev.peer_capabilities.iter())
            .filter(|(k, _)| linked.contains(k))
            .map(|(k, c)| (*k, c.clone()))
            .collect()
    }

    /// This computer's capability tokens for its heartbeat (none before it offered agents).
    pub(crate) fn local_capability_tokens(&self) -> Vec<String> {
        (self.dev.local_capabilities.as_ref())
            .map(capability_tokens)
            .unwrap_or_default()
    }

    /// A linked computer's heartbeat said what it can run.
    pub(crate) fn note_peer_capabilities(&mut self, key: KeyId, tokens: &[String]) {
        if let Some(caps) = capabilities_of_tokens(tokens) {
            self.dev.peer_capabilities.insert(key, caps);
        }
    }

    /// The computer-use frames folder (`<data dir>/computer`), where a device run's screen frames are read
    /// (runner) and saved (asker), where the chat card reads them.
    pub(crate) fn set_device_frames(&mut self, dir: Option<PathBuf>) {
        self.dev.frames = dir;
    }

    /// The work folder, while it is a folder that still resolves where it was chosen: no folder, no run (538, 609).
    pub(crate) fn work_folder(&self) -> Option<PathBuf> {
        self.dev
            .folder
            .clone()
            .filter(|p| p.is_dir() && resolves_to_itself(p))
    }

    /// Why an ask in a link's chat cannot run in `project`, looked at again as the run starts (609): it is gone or not a
    /// folder, it now resolves elsewhere (replaced by a junction or symlink), or it was never a folder a run may use
    /// ([`vet_work_folder`]: a drive root, a home, a system folder, a share). `None`: it runs there.
    pub(crate) fn work_folder_refusal(&self, project: Option<&Path>) -> Option<String> {
        let name = self.device_name();
        match project.filter(|p| p.is_dir()) {
            None => Some(format!("{name} has no work folder yet.")),
            Some(p) => match vet_work_folder(p, self.home.as_deref()) {
                Ok(real) if real == p => None,
                Ok(_) => Some(format!(
                    "{name}'s work folder now leads somewhere else. Choose it again on {name}."
                )),
                Err(why) => Some(why),
            },
        }
    }

    /// Work folder, chosen on this computer only (a linked computer can never name it): checked and resolved once
    /// ([`vet_work_folder`]), kept with the device state and given to every link's chat this computer hosts, so what
    /// waited for it starts.
    pub fn choose_device_folder(&mut self, folder: PathBuf, now: i64) -> R<()> {
        let folder = vet_work_folder(&folder, self.home.as_deref())?;
        self.dev.folder = Some(folder.clone());
        self.social
            .set_work_folder(Some(folder.display().to_string()));
        if self.dev.local_capabilities.is_some() {
            self.refresh_local_capabilities();
        }
        self.save_devices()?;
        // Every link's chat here takes it, the ones it joined too: the other computer's asks run here as well.
        let chats: Vec<String> = (self.social.devices().iter())
            .map(|d| self.device_chat(&d.key))
            .filter(|c| self.chat_meta(c).is_some())
            .collect();
        for chat in chats {
            self.set_folder(&chat, folder.clone(), now)?;
        }
        self.emit("devices://changed", json!({}));
        Ok(())
    }

    /// A yes with no work folder here links: the folder is a later step, and an ask fails with the reason until
    /// it is chosen ([`Machine::work_folder_refusal`]). A computer's yes is refused while
    /// this computer joins another's circle (757): from using that computer's device code until its circle arrives, a
    /// circle of only this computer counting as none (as `Social::handle` adopts). The yes would found or grow a circle
    /// here, which never merges with the other, and the other computer would never list the new one. The request
    /// keeps waiting; the yes works once the circle arrives. Before the link, the wait ends with a device code's life
    /// ([`Machine::joining_by_code`]). A link that never brings one (made before circles, or its computer gone) is
    /// left by removing that computer here and using a new code from it on this computer: its yes adds this computer to
    /// its circle (the other way round, this computer's yes would found a circle beside it). A request here before that
    /// removal waits for that pairing, or, with that computer gone, for a no and a new request. A request from the
    /// computer that hosts this computer's link to it (the card left over when two computers used each other's codes,
    /// or that computer using this one's code after this one joined it) is refused first, before anything changes,
    /// whatever kind of link it asks for and whatever the circles: a yes would make this computer host the link's chat
    /// the other one hosts. Being in one circle is no reason: two members with no link between them pair either way.
    pub(crate) fn refuse_device_yes(&self, request: &str, now: i64) -> R<()> {
        let asked = (self.book.pending().iter())
            .find(|r| r.id == request)
            .and_then(|r| match &r.target {
                Some(Target::Device { kind, .. }) => Some((*kind, r.key, r.at)),
                _ => None,
            });
        let Some((kind, from, at)) = asked else {
            return Ok(());
        };
        if (self.social.devices().iter()).any(|d| d.key == from && !d.host) {
            return Err(
                "That computer is already one of your devices. Say no to this request.".into(),
            );
        }
        if kind != DeviceKind::Computer || !self.alone() {
            return Ok(());
        }
        let still = "This computer is still joining";
        if let Some(by) =
            (self.social.devices().iter()).find(|d| !d.host && d.kind == DeviceKind::Computer)
        {
            let by = views::isolate(&shown(&by.name));
            return Err(format!(
                "{still} {by}'s devices. Try again in a moment. If it stays this way, remove {by} here, use a new code from {by} on this computer, then say yes."
            ));
        }
        // A held yes is the other computer's yes already, whatever the keys (840): a yes here too could found a second
        // circle. It ends only through Link, Decline or a device code's life.
        if let Some(h) = (self.dev.held.iter()).find(|h| h.joins && h.live(now)) {
            let by = views::isolate(&shown(&h.name));
            return Err(format!(
                "{still} {by}'s devices. Say yes or no to {by} here first."
            ));
        }
        if let Some(by) = self.joining_by_code(&from, now) {
            return Err(format!(
                "{still} {}'s devices. Try again in a moment, once that computer has said yes, or say no to it there.",
                views::isolate(&shown(by))
            ));
        }
        if let Some((by, _)) = (self.dev.rejoin.as_ref()).filter(|(_, gone)| at <= *gone) {
            let by = views::isolate(&shown(by));
            return Err(format!(
                "This computer is no longer joining {by}'s devices. Use a new code from {by} on this computer, then say yes. If {by} is gone, say no to this request and pair that device again."
            ));
        }
        Ok(())
    }

    /// No circle here, or a circle of only this computer (as `Social::handle` counts one when a circle arrives).
    fn alone(&self) -> bool {
        (self.social.circle()).is_none_or(|c| c.members().count() <= 1)
    }

    /// Asks that reached a link's chat with no work folder here end at once, with the reason, on the asker (538).
    pub(crate) fn fail_without_folder(&mut self, now: i64) {
        for (chat, run, why) in std::mem::take(&mut self.dev.no_folder) {
            self.fail_run(&chat, &run, &why, now);
        }
    }

    pub(crate) fn load_devices(&mut self, now: i64) -> R<()> {
        let links: Vec<DeviceLink> = self.db.get("devices")?.unwrap_or_default();
        for d in links {
            self.social.link_device(d);
        }
        let circle: Option<Vec<seq_peer::team::Signed>> = self.db.get("circle")?.flatten();
        self.social.set_circle(&circle.unwrap_or_default());
        let left = self.db.get("circle_left")?.unwrap_or_default();
        self.social.set_left_circles(left);
        let seen: Vec<(KeyId, i64)> = self.db.get("seen")?.unwrap_or_default();
        self.dev.seen = seen.into_iter().collect();
        let addrs: Vec<(KeyId, seq_peer::transport::PeerAddr)> =
            self.db.get("device_addrs")?.unwrap_or_default();
        self.dev.addrs = addrs.into_iter().filter(|(_, a)| a.valid()).collect();
        self.dev.folder = self.db.get("device_folder")?.flatten();
        let told = self.work_folder().map(|p| p.display().to_string());
        self.social.set_work_folder(told);
        let theirs: Vec<(KeyId, String)> = self.db.get("device_folders")?.unwrap_or_default();
        self.social.restore_folders(theirs);
        self.social.set_form(Some(this_form()));
        let forms: Vec<(KeyId, String)> = self.db.get("device_forms")?.unwrap_or_default();
        self.social.restore_forms(forms);
        if let Some(name) = self.db.get::<Option<String>>("device_name")?.flatten() {
            self.dev.name = name;
        }
        let told = self.device_name();
        self.social.set_device_name(Some(&told));
        let names: Vec<(KeyId, String)> = self.db.get("device_told_names")?.unwrap_or_default();
        self.social.restore_names(names);
        self.dev.labels = self.db.get("device_labels")?.unwrap_or_default();
        self.dev.accounts = self.db.get("device_accounts")?.unwrap_or_default();
        self.dev.leave = Leave {
            removed: self.db.get("devices_removed")?.unwrap_or_default(),
            ended: self.db.get("device_ended")?.unwrap_or_default(),
            again: self.db.get("device_rejoin")?.flatten(),
        };
        let stored: Vec<StoredParting> = self.db.get("parting")?.unwrap_or_default();
        let mut parting: Vec<(KeyId, i64, bool)> = (stored.into_iter())
            .map(|p| match p {
                StoredParting::Kind(k, at, no) => (k, at, no),
                StoredParting::Old(k, at) => (k, at, false),
            })
            .collect();
        // A yes held when the app stopped ends as a no (840): the other computer linked on its yes, so it hears the
        // unlink, stamped now (that computer drops an unlink older than its link on its own clock, and this clock may
        // be behind it). The hold itself is not kept; its row says the restart ended it.
        let held: Vec<Held> = self.db.get("held")?.unwrap_or_default();
        let ended = !held.is_empty();
        for h in held {
            if !(self.social.devices().iter()).any(|d| d.key == h.key) {
                parting.retain(|(x, ..)| *x != h.key);
                parting.push((h.key, now.max(h.at), true));
                self.dev.restarted.push(shown(&h.name));
            }
        }
        for (k, at, no) in &parting {
            self.social.part(k, *at, *no);
        }
        self.dev.parting = parting;
        if ended {
            self.db.write(|t| {
                t.put("parting", &self.dev.parting)?;
                t.put("held", &Vec::<Held>::new())
            })?;
        }
        let grants: Vec<ReadGrant> = self
            .db
            .get_bounded("read_grants", MAX_READ_GRANTS_BYTES)?
            .unwrap_or_default();
        self.dev.read_grants = grants
            .into_iter()
            .filter(|g| g.valid_for(&self.id.key()))
            .collect();
        let held_reads: Vec<HeldRead> = self
            .db
            .get_bounded("read_held", MAX_READ_HELD_BYTES)?
            .unwrap_or_default();
        self.dev.read_held = held_reads
            .into_iter()
            .filter(|h| h.want.valid() && self.social.is_device(&h.from))
            .take(MAX_READ_HELD)
            .collect();
        let mut asks: Vec<DeviceAskRecord> = self
            .db
            .get_bounded("device_asks", MAX_DEVICE_ASKS_BYTES)?
            .unwrap_or_default();
        if asks.len() > MAX_RESTORED_DEVICE_ASK_ROWS {
            return Err(format!(
                "saved linked-computer ask history exceeds {MAX_RESTORED_DEVICE_ASK_ROWS} rows"
            ));
        }
        let mut ids: HashMap<(String, String), DeviceAskRecord> = HashMap::new();
        let mut sequences: HashMap<(String, u64), String> = HashMap::new();
        for mut ask in asks.drain(..) {
            if ask.id != format!("{}-{}", self.key().short(), ask.sequence)
                && ask.chat_id.len() <= 128
            {
                if let Some(own) =
                    self.db
                        .host_prompt_sequence(&ask.chat_id, ask.sequence, &self.key())
                {
                    ask.sequence = own;
                    self.dev.asks_dirty = true;
                }
            }
            if ask.id.is_empty()
                || ask.id.len() > 128
                || ask.run.is_empty()
                || ask.run.len() > 256
                || ask.chat_id.is_empty()
                || ask.chat_id.len() > 128
                || ask.recipient_key.len() > 128
                || ask.recipient_name.len() > 160
                || ask.project.as_ref().is_some_and(|v| v.len() > 4096)
                || ask
                    .task_id
                    .as_ref()
                    .is_some_and(|v| v.is_empty() || v.len() > 128)
                || ask.note.as_ref().is_some_and(|v| v.len() > 1024)
                || ask.sequence == 0
                || ask.id != format!("{}-{}", self.key().short(), ask.sequence)
                || KeyId::from_hex(&ask.recipient_key).is_none()
            {
                return Err("saved linked-computer ask history contains an invalid record".into());
            }
            let identity = (ask.chat_id.clone(), ask.id.clone());
            if let Some(old) = ids.get(&identity) {
                if old == &ask {
                    continue;
                }
                return Err(
                    "saved linked-computer ask history contains conflicting duplicate IDs".into(),
                );
            }
            let seq_key = (ask.chat_id.clone(), ask.sequence);
            if let Some(old_id) = sequences.get(&seq_key) {
                if old_id != &ask.id {
                    return Err(
                        "saved linked-computer ask history contains conflicting outbox sequences"
                            .into(),
                    );
                }
            } else {
                sequences.insert(seq_key, ask.id.clone());
            }
            ids.insert(identity, ask);
        }
        self.dev.device_asks = ids.into_values().collect();
        self.dev.device_asks.sort_by_key(|a| a.created_at);
        Ok(())
    }

    /// On restart, the member outbox proves a queued prompt was not acknowledged yet and may continue under its exact
    /// signed sequence. A missing entry cannot distinguish a completed run from a lost final event, so fail visibly
    /// without creating a new message sequence.
    pub(crate) fn reconcile_device_asks(&mut self) -> R<()> {
        let restorable = self
            .dev
            .device_asks
            .iter()
            .filter(|ask| self.device_ask_outbox_valid(ask))
            .count();
        if restorable > MAX_DEVICE_ASKS {
            return Err(format!("saved outbox has more than {MAX_DEVICE_ASKS} linked-computer asks; refusing to resume"));
        }
        let pending: Vec<(usize, bool)> = self
            .dev
            .device_asks
            .iter()
            .enumerate()
            .filter(|(_, ask)| {
                matches!(
                    ask.status,
                    DeviceAskStatus::Queued
                        | DeviceAskStatus::Running
                        | DeviceAskStatus::UnknownAfterRestart
                )
            })
            .map(|(i, ask)| (i, self.device_ask_outbox_valid(ask)))
            .collect();
        let mut restore = Vec::new();
        let mut clear = Vec::new();
        for (i, queued) in pending {
            let ask = &mut self.dev.device_asks[i];
            if queued {
                ask.status = DeviceAskStatus::UnknownAfterRestart;
                ask.note = Some("The exact prompt is still in the durable outbox and may yet run; its result remains unknown after restart.".into());
                if let Some(key) = KeyId::from_hex(&ask.recipient_key) {
                    restore.push((
                        ask.chat_id.clone(),
                        ask.run.clone(),
                        DeviceRun {
                            key,
                            message_id: ask.id.clone(),
                            thread: ask.thread_id,
                            task: ask.task_id.clone(),
                            text: String::new(),
                            phase: DeviceRunPhase::Streaming { failure: None },
                            questions: Vec::new(),
                        },
                    ));
                }
            } else {
                ask.status = DeviceAskStatus::UnknownAfterRestart;
                ask.note = Some(
                    "The previous process ended before this machine confirmed a remote result."
                        .into(),
                );
                clear.push((ask.chat_id.clone(), ask.run.clone()));
            }
            self.dev.asks_dirty = true;
        }
        for (chat, run, device_run) in restore {
            self.dev.runs.entry((chat, run)).or_insert(device_run);
        }
        for key in clear {
            self.dev.runs.remove(&key);
        }
        self.prune_device_asks();
        Ok(())
    }

    fn device_ask_outbox_valid(&self, ask: &DeviceAskRecord) -> bool {
        let Some(peer) = KeyId::from_hex(&ask.recipient_key) else {
            return false;
        };
        ask.id == format!("{}-{}", self.key().short(), ask.sequence)
            && self.device_of_chat(&ask.chat_id) == Some(peer)
            && self.device_outbox_has(&ask.chat_id, ask.sequence)
    }

    pub(crate) fn device_asks_dirty(&self) -> bool {
        self.dev.asks_dirty
    }

    pub(crate) fn device_asks_snapshot(&self) -> Vec<DeviceAskRecord> {
        self.dev.device_asks.clone()
    }

    pub(crate) fn mark_device_asks_clean(&mut self) {
        self.dev.asks_dirty = false;
    }

    /// Where `key` said it can be reached: the network dials it there, and a linked computer's is kept for the next
    /// start.
    pub(crate) fn learn_addr(&mut self, key: KeyId, addr: seq_peer::transport::PeerAddr) {
        self.net.add_addr(key, addr.clone());
        // Pairing teaches addresses of computers that never link: they go when the map fills.
        if self.dev.addrs.len() >= MAX_ADDRS && !self.dev.addrs.contains_key(&key) {
            let linked = self.social.device_keys();
            self.dev.addrs.retain(|k, _| linked.contains(k));
        }
        let changed = self.dev.addrs.insert(key, addr.clone()) != Some(addr);
        if changed && self.social.device_keys().contains(&key) {
            let addrs = self.linked_addrs();
            let _ = self.save("device_addrs", &addrs);
        }
    }

    /// The linked computers' addresses, as stored.
    fn linked_addrs(&self) -> Vec<(KeyId, seq_peer::transport::PeerAddr)> {
        let linked = self.social.device_keys();
        (self.dev.addrs.iter())
            .filter(|(k, _)| linked.contains(k))
            .map(|(k, a)| (*k, a.clone()))
            .collect()
    }

    /// The network has just started and knows no one: the linked computers' last addresses go back in.
    pub(crate) fn restore_addrs(&mut self) {
        for (k, a) in self.linked_addrs() {
            self.net.add_addr(k, a);
        }
    }

    pub(crate) fn save_devices(&mut self) -> R<()> {
        let links = self.social.devices().to_vec();
        let computers = (links.iter())
            .filter(|d| d.kind == DeviceKind::Computer)
            .map(|d| d.key)
            .collect();
        let all = self.social.device_keys();
        let me = self.key();
        for e in self.leave(LeaveEvent::Links { computers, all, me }) {
            let LeaveEffect::ForgetRemovals(back) = e;
            super::github_link::forget_removals(self, &back);
        }
        let removed = self.dev.leave.removed.clone();
        let ended = self.dev.leave.ended.clone();
        let again = self.dev.leave.again;
        let addrs = self.linked_addrs();
        let parting = self.dev.parting.clone();
        let asks = self.dev.device_asks.clone();
        let circle = self.social.circle().map(|c| c.entries().to_vec());
        let left = self.social.left_circles().to_vec();
        let folder = self.dev.folder.clone();
        let name = Some(self.dev.name.clone()).filter(|n| !n.is_empty());
        let labels = self.dev.labels.clone();
        let accounts = self.dev.accounts.clone();
        let held = self.dev.held.clone();
        let read_grants = self.dev.read_grants.clone();
        let read_held = self.dev.read_held.clone();
        let told = self.social.told_folders();
        let forms = self.social.told_forms();
        let names = self.social.told_names();
        self.db
            .write(|t| {
                t.put("device_folder", &folder)?;
                t.put("device_folders", &told)?;
                t.put("device_forms", &forms)?;
                t.put("device_told_names", &names)?;
                t.put("device_name", &name)?;
                t.put("device_labels", &labels)?;
                t.put("device_accounts", &accounts)?;
                t.put("devices", &links)?;
                t.put("device_addrs", &addrs)?;
                t.put("parting", &parting)?;
                t.put("held", &held)?;
                t.put("circle", &circle)?;
                t.put("circle_left", &left)?;
                t.put("read_grants", &read_grants)?;
                t.put("read_held", &read_held)?;
                t.put("device_asks", &asks)?;
                t.put("devices_removed", &removed)?;
                t.put("device_ended", &ended)?;
                t.put("device_rejoin", &again)?;
                // The circle is written: no removal is left half done.
                t.put(UNLINKING, &None::<KeyId>)
            })
            .map(|()| {
                self.dev.asks_dirty = false;
            })
    }

    /// The person removed `key` here (Remove, or starting again without it) and has not linked it again since.
    pub(crate) fn removed_here(&self, key: &KeyId) -> bool {
        self.dev.leave.removed.contains(key)
    }

    /// Steps [`Leave`] with `event` and hands back what the caller does.
    fn leave(&mut self, event: LeaveEvent) -> Vec<LeaveEffect> {
        let (next, effects) = super::leave::step(&self.dev.leave, event);
        self.dev.leave = next;
        effects
    }

    /// The computers the person removed here and has not linked again since, oldest first.
    pub(crate) fn removed_keys(&self) -> &[KeyId] {
        &self.dev.leave.removed
    }

    /// The person said yes to `key` on another computer after removing it here: the removal is let go, so the account
    /// links it here too.
    pub(crate) fn let_removal_go(&mut self, key: &KeyId) -> R<()> {
        self.leave(LeaveEvent::LetGo(*key));
        self.book.forget_removed(key);
        self.save_devices()
    }

    /// The account's list says `by` removed this computer, which its circle never told it (it was off, or its circle
    /// started after the removal): its circle and its links with the person's computers end, as if it had heard there.
    pub(crate) fn removed_on_the_list(&mut self, by: KeyId, name: String) -> R<()> {
        for k in self.social.drop_circle() {
            self.end_link(&k);
        }
        self.on_ended_there(by, name)
    }

    /// Removed by another computer, how this one stands with linking by the account; `None` while it links as any
    /// computer does.
    pub fn rejoin(&self) -> Option<Rejoin> {
        self.dev.leave.again
    }

    /// The person at this computer asks to link again by the account: once it was removed, a new GitHub sign-in here
    /// or `link` typed on a server. True when it was out and now asks.
    pub fn link_by_account_again(&mut self) -> R<bool> {
        if !matches!(self.dev.leave.again, Some(Rejoin::Out | Rejoin::Asked)) {
            return Ok(false);
        }
        self.set_rejoin(Rejoin::Asking)?;
        Ok(true)
    }

    pub(crate) fn set_rejoin(&mut self, r: Rejoin) -> R<()> {
        let was = self.dev.leave.again;
        self.leave(LeaveEvent::Rejoin(r));
        if let Err(e) = self.save_devices() {
            self.dev.leave.again = was;
            return Err(e);
        }
        self.emit("devices://changed", json!({}));
        Ok(())
    }

    /// The removed computers with `k` added, newest last.
    fn removed_with(&self, k: KeyId) -> Vec<KeyId> {
        super::leave::step(&self.dev.leave, LeaveEvent::Removed(k))
            .0
            .removed
    }

    /// A removal the app stopped in the middle of (the device list written, the circle not) is finished at the next
    /// start, so it holds as if the app had not stopped. One the circle still cannot take stays as the circle has it.
    pub(crate) fn finish_removal(&mut self, now: i64) {
        let Ok(Some(Some(k))) = self.db.get::<Option<KeyId>>(UNLINKING) else {
            return;
        };
        if self.social.is_device(&k) {
            let _ = self.unlink(&k.to_hex(), now);
        } else {
            let _ = self.db.write(|t| t.put(UNLINKING, &None::<KeyId>));
        }
    }

    /// The stored unlinks follow the ones still waiting to go (called each pump).
    pub(crate) fn sync_parting(&mut self, now: i64) {
        let waiting = self.social.parting_keys();
        let before = self.dev.parting.len();
        let up: Vec<KeyId> = if self.dev.parted.is_empty() && self.dev.parting.is_empty() {
            vec![]
        } else {
            self.net.peers().into_iter().map(|p| p.key).collect()
        };
        self.dev
            .parted
            .retain(|(k, until)| now < *until && up.contains(k) && !waiting.contains(k));
        for (k, ..) in (self.dev.parting.iter()).filter(|(k, ..)| !waiting.contains(k)) {
            self.dev.parted.push((*k, now + PARTED_GRACE_MS));
        }
        self.dev.parting.retain(|(k, ..)| waiting.contains(k));
        if self.dev.parting.len() != before {
            let _ = self.save_devices();
        }
    }

    /// Computers whose yes is held here for this person's own (840).
    pub(crate) fn held_keys(&self) -> Vec<KeyId> {
        self.dev.held.iter().map(|h| h.key).collect()
    }

    /// Computers whose unlink just went out and stay reachable a moment (`DeviceState::parted`).
    pub(crate) fn parted_keys(&self) -> Vec<KeyId> {
        self.dev.parted.iter().map(|(k, _)| *k).collect()
    }

    pub(crate) fn device_chat(&self, key: &KeyId) -> String {
        device_chat_id(&self.key(), key)
    }

    /// The linked computer a chat is the link's chat of, if it is one.
    pub(crate) fn device_of_chat(&self, chat: &str) -> Option<KeyId> {
        self.social
            .devices()
            .iter()
            .map(|d| d.key)
            .find(|k| self.device_chat(k) == chat)
    }

    /// `key` (hex) is a linked computer.
    /// A computer the person's GitHub account linked (`github_link` said its yes): its row says so until the link ends.
    pub fn mark_account_link(&mut self, key: KeyId) {
        if !self.dev.accounts.contains(&key) {
            self.dev.accounts.push(key);
            let _ = self.save_devices();
        }
    }

    pub fn is_linked(&self, key: &str) -> bool {
        KeyId::from_hex(key).is_some_and(|k| self.social.is_device(&k))
    }

    /// The pairing number of this computer and `other` (both screens show it).
    pub fn pair_number_with(&self, other: &KeyId) -> String {
        pair_number(&self.key(), other)
    }

    /// This computer's name for linked computer `k`: the label it gave, else the name `k` told, its link's, its
    /// circle entry's.
    pub(crate) fn device_shown_name(&self, k: &KeyId) -> Option<String> {
        let link = self.social.devices().iter().find(|d| d.key == *k);
        let member = (self.social.circle()).and_then(|c| c.members().find(|m| m.key == *k));
        (self.dev.labels.iter())
            .find(|(x, _)| x == k)
            .map(|(_, l)| l.clone())
            .or(self.social.told_name_of(k).map(String::from))
            .or(link.map(|d| d.name.clone()))
            .or(member.map(|m| m.name.clone()))
    }

    /// A link chat's name here: the other computer's, as Devices names it. Its host titled it with the joiner's name,
    /// so on the joiner the title alone would name this computer.
    pub(crate) fn link_chat_title(&self, chat: &str) -> Option<String> {
        if !chat.starts_with("dev-") {
            return None;
        }
        self.device_of_chat(chat)
            .and_then(|k| self.device_shown_name(&k))
    }

    /// The Devices page (617): this computer, then the others in pairing order, each online or last seen, and the
    /// computers waiting for a yes on a device code.
    pub fn device_list(&self) -> DeviceList {
        let peers = self.net.peers();
        let mut others: Vec<(i64, DeviceRow)> = self
            .social
            .device_keys()
            .into_iter()
            .map(|k| {
                let link = self.social.devices().iter().find(|d| d.key == k);
                let member = self
                    .social
                    .circle()
                    .and_then(|c| c.members().find(|m| m.key == k));
                let name = self.device_shown_name(&k);
                let since = link
                    .map(|d| d.since)
                    .or(member.map(|m| m.since))
                    .unwrap_or(0);
                let p = peers.iter().find(|p| p.key == k);
                let s = self.dev.sync.iter().find(|s| s.key == k);
                let row = DeviceRow {
                    key: k.to_hex(),
                    name: name.unwrap_or_else(|| k.short()),
                    this: false,
                    online: p.is_some(),
                    seen_at: self.dev.seen.get(&k).copied(),
                    path: p.map(|p| if p.direct { "direct" } else { "relay" }.to_string()),
                    memory: s.and_then(|s| s.status.word()).map(String::from),
                    synced_at: s.and_then(|s| s.synced_at),
                    folder: self.social.work_folder_of(&k).map(String::from),
                    pair_number: (self.dev.asked.iter())
                        .any(|(x, ..)| *x == k)
                        .then(|| self.pair_number_with(&k)),
                    agents: self.offered_agents(&k),
                    remote: link.is_some_and(|d| d.kind == DeviceKind::Remote),
                    account: self.dev.accounts.contains(&k),
                    form: self.social.form_of(&k).map(String::from),
                };
                (since, row)
            })
            .collect();
        others.sort_by_key(|(since, _)| *since);
        let linked = self.social.device_keys();
        let ended_there = (self.dev.leave.ended.iter())
            .filter(|(k, _)| !linked.contains(k))
            .map(|(k, name)| DeviceEnded {
                key: k.to_hex(),
                name: (self.dev.labels.iter())
                    .find(|(x, _)| x == k)
                    .map_or(name, |(_, l)| l)
                    .clone(),
            })
            .collect();
        let me = DeviceRow {
            key: self.key().to_hex(),
            name: self.device_name(),
            this: true,
            online: true,
            seen_at: None,
            path: None,
            memory: None,
            synced_at: None,
            folder: self.work_folder().map(|p| p.display().to_string()),
            pair_number: None,
            agents: self
                .dev
                .agents
                .iter()
                .map(|(id, name, provider)| DeviceAgent {
                    id: id.clone(),
                    name: name.clone(),
                    provider: provider.clone(),
                })
                .collect(),
            remote: false,
            account: false,
            form: Some(this_form().to_string()),
        };
        let waiting = self
            .book
            .pending()
            .iter()
            .filter(|r| matches!(r.target, Some(Target::Device { .. })))
            .map(|r| DeviceJoin {
                request: r.id.clone(),
                name: shown(&r.name),
                pair_number: self.pair_number_with(&r.key),
                kind: match r.target {
                    Some(Target::Device { kind, .. }) => kind,
                    _ => DeviceKind::Computer,
                },
                at: Some(r.at),
            })
            .collect();
        let confirm = (self.dev.held.iter())
            .map(|h| DeviceJoin {
                request: h.key.to_hex(),
                name: shown(&h.name),
                pair_number: self.pair_number_with(&h.key),
                kind: DeviceKind::Computer,
                at: Some(h.at),
            })
            .collect();
        DeviceList {
            devices: std::iter::once(me)
                .chain(others.into_iter().map(|(_, r)| r))
                .collect(),
            waiting,
            confirm,
            ended: self.dev.restarted.clone(),
            ended_there,
        }
    }

    /// The agents the computer `k` offers in the link's chat: the roster entries billing to its person there (its
    /// own `AddAgent`s when it hosts the chat, its member offers when it does not). `[]` until the roster says, and
    /// after the link ends.
    fn offered_agents(&self, k: &KeyId) -> Vec<DeviceAgent> {
        let chat = self.device_chat(k);
        let Some((roster, person)) = self
            .joined_session(&chat)
            .and_then(|s| s.roster())
            .or_else(|| self.hosted(&chat).map(|s| s.roster()))
            .and_then(|r| r.person_by_key(k).map(|p| (r, p.id.clone())))
        else {
            return vec![];
        };
        roster
            .agents_by_owner()
            .into_iter()
            .filter(|a| roster.billing(&a.id).person() == Some(person.as_str()))
            .map(|a| DeviceAgent {
                id: a.id.clone(),
                name: a.name.clone(),
                provider: a.agent.clone().unwrap_or_default(),
            })
            .collect()
    }

    /// Only withdraw this computer's own CLI entries. The other side can offer the same provider.
    fn withdraw_device_agents(&mut self, chat: &str, host: bool, now: i64) {
        let Some(roster) = self.chat_roster(chat) else {
            return;
        };
        let Some(me) = roster.person_by_key(&self.key()) else {
            return;
        };
        let mut stale = Vec::new();
        for agent in &roster.agents {
            let Some(id) = agent.agent.as_deref() else {
                continue;
            };
            if self.dev.withdrawn.contains(&id)
                && (if host {
                    agent.id == id
                } else {
                    agent.id == format!("{id}@{}", self.key().short())
                })
                && roster.billing(&agent.id).person() == Some(me.id.as_str())
            {
                stale.push(agent.id.clone());
            }
        }
        for member_id in stale {
            let sent = (chat.to_string(), member_id.clone());
            if !self.dev.agents_sent.contains(&sent)
                && self
                    .member_op(chat, MemberOp::Remove { member_id }, now)
                    .is_ok()
            {
                self.dev.agents_sent.insert(sent);
            }
        }
    }

    /// Update each link's roster once per (chat, agent) until the desktop choices change.
    /// A member's `agent@<this key's short>` ids keep two computers' `claude` apart.
    pub(crate) fn offer_device_agents(&mut self, now: i64) {
        for link in self.social.devices().to_vec() {
            let chat = self.device_chat(&link.key);
            if !self.dev.withdrawn.is_empty() {
                self.withdraw_device_agents(&chat, link.host, now);
            }
            if link.host {
                // This machine hosts the link's chat: an agent offered after it opened joins the roster it writes.
                for (id, name, provider) in self.dev.agents.clone() {
                    let have = self
                        .hosted(&chat)
                        .is_none_or(|s| s.roster().agent(&id).is_some());
                    if have || !self.dev.agents_sent.insert((chat.clone(), id.clone())) {
                        continue;
                    }
                    let key = self.key();
                    let fallback = self.me.person_id.clone();
                    let _ = self.with_host(&chat, |s, _| {
                        let by = s
                            .roster()
                            .person_by_key(&key)
                            .map(|p| p.id.clone())
                            .unwrap_or(fallback);
                        s.local_op(
                            MemberOp::AddAgent {
                                member: ChatMember::agent(
                                    &id,
                                    &name,
                                    &provider,
                                    AgentOrigin::AddedBy { by },
                                ),
                                attribution: None,
                            },
                            now,
                        )
                    });
                }
                continue;
            }
            let admitted = self
                .joined_session(&chat)
                .and_then(|s| s.roster())
                .is_some_and(|r| r.person_by_key(&self.key()).is_some());
            if !admitted {
                continue;
            }
            for (id, name, provider) in self.dev.agents.clone() {
                let rid = format!("{id}@{}", self.key().short());
                if self.dev.agents_sent.contains(&(chat.clone(), rid.clone())) {
                    continue;
                }
                if self
                    .joined_session(&chat)
                    .and_then(|s| s.roster())
                    .is_some_and(|r| r.agent(&rid).is_some())
                {
                    continue;
                }
                self.dev.agents_sent.insert((chat.clone(), rid.clone()));
                let _ = self.with_member(&chat, |s| {
                    let member = ChatMember::agent(
                        &rid,
                        &name,
                        &provider,
                        AgentOrigin::AddedBy {
                            by: s.person().to_string(),
                        },
                    );
                    s.send_op(
                        MemberOp::AddAgent {
                            member,
                            attribution: None,
                        },
                        now,
                    )
                });
            }
        }
    }

    /// Add device (617): a device code on this computer, its link and the link's QR code. The book id stays inside
    /// seq-shell: SSH linking uses it to recognise this code's one waiting request.
    pub(crate) fn device_code_with_id(&mut self, now: i64) -> R<(String, PairCode)> {
        let v = self.create_invite(
            "invitation",
            Some(json!({ "into": "device" })),
            false,
            None,
            now,
        )?;
        pair_code(&v, now)
    }

    /// Add device (617): a device code on this computer, its link and the link's QR code.
    pub fn device_code(&mut self, now: i64) -> R<PairCode> {
        self.device_code_with_id(now).map(|(_, pair)| pair)
    }

    /// Each pump: who of the other computers is connected; a change is kept (last seen) and told (`devices://changed`).
    pub(crate) fn note_presence(&mut self, now: i64) {
        let keys = self.social.device_keys();
        let mut online: Vec<KeyId> = self
            .net
            .peers()
            .into_iter()
            .map(|p| p.key)
            .filter(|k| keys.contains(k))
            .collect();
        online.sort();
        for k in online.iter().chain(&self.dev.online) {
            self.dev.seen.insert(*k, now);
        }
        // A computer this one said yes to drops its pairing number once it is in the link's chat (it joins there only on
        // its own person's yes, so it acknowledges its admission; a computer of the circle may be connected long
        // before), once it is gone (its no) or after a device code's life (840).
        let joined: Vec<KeyId> = (self.dev.asked.iter())
            .filter(|(k, _, admitted)| {
                let chat = self.device_chat(k);
                (self.hosted(&chat)).is_some_and(|s| s.acked(k).is_some_and(|a| a >= *admitted))
            })
            .map(|(k, ..)| *k)
            .collect();
        let (asked, links) = (self.dev.asked.len(), self.social.devices());
        (self.dev.asked).retain(|(k, until, _)| {
            now < *until && links.iter().any(|d| d.key == *k) && !joined.contains(k)
        });
        if asked != self.dev.asked.len() {
            self.sync_held();
            self.emit("devices://changed", json!({}));
        }
        if online != self.dev.online {
            self.dev.online = online;
            let seen: Vec<(KeyId, i64)> = self.dev.seen.iter().map(|(k, t)| (*k, *t)).collect();
            if let Err(e) = self.save("seen", &seen) {
                self.note_error(e);
            }
            self.emit("devices://changed", json!({}));
        }
    }

    /// Social takes an unlink from a computer whose pairing is held here with a device code's life of clock slack (879).
    fn sync_held(&mut self) {
        (self.social).set_held(self.dev.asked.iter().map(|(k, ..)| *k));
    }

    /// The always-on side, after the person's yes on a device code: link the laptop, host the link's chat with this
    /// computer's agents, and let the laptop in with `mode` (Ask unless the person picked another).
    pub(crate) fn link_from_admission(
        &mut self,
        a: &Admission,
        mode: Option<Mode>,
        now: i64,
    ) -> R<()> {
        let kind = match &a.target {
            Some(Target::Device { kind, .. }) => *kind,
            _ => DeviceKind::Computer,
        };
        let link = DeviceLink {
            key: a.key,
            name: a.name.trim().into(),
            since: now,
            host: true,
            kind,
            expires_at: None,
        };
        let me = self.device_name();
        if !self.social.admit_device(link, &me, now) {
            return Err("that computer cannot be linked (too many, or a bad name)".into());
        }
        self.dev.parting.retain(|(k, ..)| *k != a.key);
        self.save_devices()?;
        self.dev.asked.retain(|(k, ..)| *k != a.key);
        self.sync_held();
        let chat = self.device_chat(&a.key);
        let agents = self.dev.agents.clone();
        let folder = self.work_folder();
        self.host_chat(&chat, a.name.trim(), folder, &agents, Mode::Ask, None, now)?;
        let present = self
            .hosted(&chat)
            .is_some_and(|s| s.roster().person_by_key(&a.key).is_some());
        if !present {
            let s = self.hosted(&chat).ok_or("the link's chat did not open")?;
            let base = if views::valid_id(&a.person_id) {
                a.person_id.as_str()
            } else {
                "computer"
            };
            let id = if s.roster().is_member_id(base) {
                format!("{base}-{}", a.key.short())
            } else {
                base.to_string()
            };
            let access = Access {
                mode: Some(mode.unwrap_or(Mode::Ask)),
                ..s.roster().defaults
            };
            let op = MemberOp::Admit {
                id,
                name: a.name.trim().into(),
                key: a.key,
                access: Some(access),
            };
            self.with_host(&chat, |s, _| s.local_op(op, now))?
                .map_err(super::ops::refusal_text)?;
        }
        // Its row keeps the pairing number until it takes this admission in the link's chat (840); one in the chat
        // already takes none, so its number lasts until its no or a device code's life.
        let admitted = (self.hosted(&chat).filter(|_| !present)).map_or(u64::MAX, |s| s.head());
        let until = now + seq_peer::codes::DEVICE_TTL_MS;
        self.dev.asked.push((a.key, until, admitted));
        self.sync_held();
        self.sync_links();
        self.persist()?;
        self.emit(
            "peers://device",
            json!({ "key": a.key, "name": a.name.trim(), "linked": true, "host": true, "remote": kind == DeviceKind::Remote, "chat_id": chat }),
        );
        self.emit("devices://changed", json!({}));
        Ok(())
    }

    /// The laptop side, on its retry: the always-on computer said yes. Nothing links until this person's yes too (840):
    /// anyone holding the code could have answered as that computer, and only the number on both screens tells.
    pub(crate) fn hold_link(&mut self, key: KeyId, name: &str, joins: bool, now: i64) -> R<()> {
        self.dev.held.retain(|h| h.key != key);
        if self.dev.held.len() >= MAX_HELD {
            return Err("too many computers wait for a yes here".into());
        }
        let name = name.trim().into();
        self.dev.held.push(Held {
            key,
            name,
            at: now,
            joins,
        });
        // Stored, so a restart still ends it as a no (the link that computer made on its yes ends there too).
        if let Err(e) = self.save_devices() {
            self.note_error(e);
        }
        self.emit("devices://changed", json!({}));
        Ok(())
    }

    /// The person's own yes or no to a computer whose yes is held here, as [`Machine::confirm_pairing`]: a yes that
    /// confirms a live hold of a link as one of the person's computers, said while this computer is not out, also
    /// answers that computer's removals on the person's account list (`github_link`), which the account's own yeses
    /// never do. A server's link, or a yes with nothing held, answers none.
    pub fn confirm_pairing_by_person(&mut self, key: &str, yes: bool, now: i64) -> R<()> {
        let k = key_of(key)?;
        let held = (self.dev.held.iter()).any(|h| h.key == k && h.live(now) && h.joins);
        let counts = yes && held && self.rejoin().is_none();
        self.confirm_pairing(key, yes, now)?;
        if counts {
            super::github_link::note_yes(self, k);
        }
        Ok(())
    }

    /// This person's yes or no to a computer whose yes is held here (840). Yes links it; no tells it the link is off, so
    /// nothing stays linked on either side. A hold past a device code's life is gone. Link again from a second window,
    /// once linked, changes nothing.
    pub fn confirm_pairing(&mut self, key: &str, yes: bool, now: i64) -> R<()> {
        let k = key_of(key)?;
        let Some(i) = (self.dev.held.iter()).position(|h| h.key == k && h.live(now)) else {
            if (self.social.devices().iter()).any(|d| d.key == k && !d.host) {
                return match yes {
                    true => Ok(()),
                    false => {
                        Err("That computer is linked now. Remove it here to unlink it.".into())
                    }
                };
            }
            return Err(
                "That computer's yes is no longer waiting here. Use a new code from it.".into(),
            );
        };
        let h = self.dev.held.remove(i);
        let done = match yes {
            true => self.link_from_accept(k, &h.name, now),
            false => self.refuse_link(k, now),
        };
        if done.is_err() && !(self.social.devices().iter()).any(|d| d.key == k) {
            self.dev.held.insert(i, h);
        }
        self.emit("devices://changed", json!({}));
        done
    }

    /// The other computer linked this one on its yes: a signed unlink tells it the link is off (now, or when it is next
    /// online), as a removal does.
    fn refuse_link(&mut self, k: KeyId, now: i64) -> R<()> {
        self.social.part(&k, now, true);
        self.dev.parting.retain(|(x, ..)| *x != k);
        self.dev.parting.push((k, now, true));
        self.save_devices()
    }

    /// Each pump: a yes held past a device code's life ends as a no (840), and the page says so on its row.
    pub(crate) fn end_held(&mut self, now: i64) {
        let (old, live): (Vec<Held>, Vec<Held>) = std::mem::take(&mut self.dev.held)
            .into_iter()
            .partition(|h| !h.live(now));
        self.dev.held = live;
        for h in old {
            if let Err(e) = self.refuse_link(h.key, now) {
                self.note_error(e);
            }
            self.emit("devices://changed", json!({ "ended": shown(&h.name) }));
        }
    }

    /// The laptop side, after both yeses: link the always-on computer and join the chat it hosts for the link.
    pub(crate) fn link_from_accept(&mut self, key: KeyId, name: &str, now: i64) -> R<()> {
        let link = DeviceLink {
            key,
            name: name.trim().into(),
            since: now,
            host: false,
            kind: DeviceKind::Computer,
            expires_at: None,
        };
        if !self.social.link_device(link) {
            return Err("that computer cannot be linked (too many, or a bad name)".into());
        }
        self.dev.parting.retain(|(k, ..)| *k != key);
        self.save_devices()?;
        let chat = self.device_chat(&key);
        self.join_chat(&chat, name, key, None)?;
        // Its asks to this computer's agents run in this computer's work folder, as the host's do there.
        if let Some(folder) = self.work_folder() {
            let _ = self.set_folder(&chat, folder, now);
        }
        self.sync_links();
        self.emit(
            "peers://device",
            json!({ "key": key, "name": name.trim(), "linked": true, "host": false, "chat_id": chat }),
        );
        self.emit("devices://changed", json!({}));
        Ok(())
    }

    /// Linked computers, for People: name, online or not, the link's chat and (on the always-on side) whether that chat
    /// still needs a folder here and the mode the laptop runs in.
    pub fn devices(&self) -> Value {
        let online: Vec<KeyId> = self.net.peers().iter().map(|p| p.key).collect();
        let list: Vec<Value> = self
            .social
            .devices()
            .iter()
            .map(|d| {
                let chat = self.device_chat(&d.key);
                let member = self.hosted(&chat).and_then(|s| {
                    s.roster()
                        .person_by_key(&d.key)
                        .map(|p| (p.id.clone(), s.roster().mode_of(&p.id)))
                });
                json!({ "key": d.key, "name": d.name, "since": d.since, "host": d.host,
                    "online": online.contains(&d.key), "chat_id": chat,
                    "pair_number": self.pair_number_with(&d.key),
                    "needs_folder": self.needs_folder(&chat),
                    "member_id": member.as_ref().map(|m| m.0.clone()),
                    "mode": member.map(|m| m.1) })
            })
            .collect();
        let asks: Vec<Value> = self.dev.device_asks.iter().map(|a| {
            let online = KeyId::from_hex(&a.recipient_key).is_some_and(|key| online.contains(&key));
            json!({ "id": format!("{}/{}", a.chat_id, a.id), "message_id": a.id,
                "recipient_key": a.recipient_key, "recipient_name": a.recipient_name,
                "project": a.project, "chat_id": a.chat_id, "thread_id": a.thread_id, "task_id": a.task_id,
                "created_at": a.created_at, "status": a.status, "online": online, "note": a.note })
        }).collect();
        json!({ "name": self.device_name(), "devices": list, "asks": asks })
    }

    /// Remove a link from this side ([`REMOVE_SAYS`] says it to the person): gone here at once, the other computer told (now or when it is next online), the
    /// link's chat ended, runs asked of it failed.
    pub fn unlink(&mut self, key: &str, now: i64) -> R<bool> {
        let k = key_of(key)?;
        if !self.social.is_device(&k) {
            let ended = self.dev.leave.ended.iter().any(|(x, _)| *x == k);
            if ended {
                self.leave(LeaveEvent::Dismiss(k));
                self.save_devices()?;
                self.emit("devices://changed", json!({}));
            }
            return Ok(ended);
        }
        // Commit the link removal, pending unlink and ask failures before changing in-memory membership or dropping
        // its chat. A failed write leaves the live link intact and the command returns the storage error.
        let links: Vec<DeviceLink> = self
            .social
            .devices()
            .iter()
            .filter(|d| d.key != k)
            .cloned()
            .collect();
        // Removed while still joining its circle: what asked here by now waits for pairing it again (757).
        let rejoin = (self.social.devices().iter())
            .find(|d| d.key == k && !d.host && d.kind == DeviceKind::Computer && self.alone())
            .map(|d| (d.name.clone(), now));
        let mut parting = self.dev.parting.clone();
        parting.retain(|(x, ..)| *x != k);
        parting.push((k, now, false));
        let mut asks = self.dev.device_asks.clone();
        for ask in &mut asks {
            if ask.recipient_key == k.to_hex()
                && matches!(
                    ask.status,
                    DeviceAskStatus::Queued | DeviceAskStatus::Running
                )
            {
                ask.status = DeviceAskStatus::Failed;
                ask.note = Some("The link ended before a remote result was confirmed; the remote task may already have run.".into());
            }
        }
        let removed = self.removed_with(k);
        self.db.write(|t| {
            t.put("devices", &links)?;
            t.put("parting", &parting)?;
            t.put("device_asks", &asks)?;
            t.put("devices_removed", &removed)?;
            // Half done until the circle is written with it ([`Machine::save_devices`]); a stop between is finished at
            // the next start ([`Machine::finish_removal`]).
            t.put(UNLINKING, &Some(k))
        })?;
        // What it wrote up to where this computer holds its chains still syncs; nothing after (MEMORY-SYNC S7).
        let seen: Vec<Mark> = self
            .social
            .circle()
            .map(|c| c.devices_of(&k))
            .unwrap_or_default()
            .into_iter()
            .filter_map(|d| self.dev.heads.iter().find(|h| h.device == d))
            .map(|h| Mark {
                device: h.device.clone(),
                seq: h.seq,
                hash: h.hash.clone(),
            })
            .collect();
        if !self.social.unlink_device_seen(&k, seen, now) {
            // The circle did not take the removal, so the link is still here: the store gets back what it held
            // (the link, the unlinks still to send, the asks), with the circle as it is now.
            self.save_devices()?;
            return Err(
                "This computer could not be removed from your devices. It is still linked.".into(),
            );
        }
        self.dev.parting = parting;
        self.dev.rejoin = rejoin.or(self.dev.rejoin.take());
        self.dev.device_asks = asks;
        self.dev.asks_dirty = false;
        self.dev.leave.removed = removed;
        self.revoke_corpus_grant(&k);
        // The circle without it (removed on every member as they hear it).
        let saved = self.save_devices();
        self.end_link(&k);
        saved.map(|()| true)
    }

    /// A removed computer reaches nothing of this person's: its corpus grant goes too (granting again is by hand).
    fn revoke_corpus_grant(&self, k: &KeyId) {
        let db = sequence_core::corpus::db_path(&self.dir);
        if self.dir.as_os_str().is_empty() || !db.is_file() {
            return;
        }
        if let Ok(store) = sequence_core::corpus::CorpusStore::open(&db) {
            let _ = store.revoke_grant(&k.to_hex());
        }
    }

    /// 1020: removing this computer failed because the circle is full, so "Start again without it" can be offered
    /// ([`Machine::restart_without`]); false for every other failure.
    pub fn removal_needs_restart(&self, key: &str) -> bool {
        key_of(key).is_ok_and(|k| self.social.removal_needs_restart(&k))
    }

    /// 1020: start again without a computer the full circle cannot remove: a new circle of this computer alone, kept
    /// in the store with the circle it left; every direct computer link ends as after a removal, and every other
    /// computer pairs again. Refused in plain words when a plain removal can still go in.
    pub fn restart_without(&mut self, key: &str, now: i64) -> R<bool> {
        let k = key_of(key)?;
        let Some((circle, gone, ended)) = self.social.restart_plan(&k, now) else {
            return Err(
                "Your devices are not full, so this computer can be removed the usual way.".into(),
            );
        };
        // Commit first, as `unlink` does: the links that stay, an unlink waiting for each that ends, the new circle
        // and the one left. A failed write returns the storage error with nothing in memory changed.
        let links: Vec<DeviceLink> = (self.social.devices().iter())
            .filter(|d| !ended.contains(&d.key))
            .cloned()
            .collect();
        let mut parting = self.dev.parting.clone();
        parting.retain(|(x, ..)| !ended.contains(x));
        parting.extend(ended.iter().map(|x| (*x, now, false)));
        let mut left = self.social.left_circles().to_vec();
        left.push(gone);
        let circle = Some(circle.entries().to_vec());
        let removed = self.removed_with(k);
        self.db.write(|t| {
            t.put("devices", &links)?;
            t.put("parting", &parting)?;
            t.put("circle", &circle)?;
            t.put("circle_left", &left)?;
            t.put("devices_removed", &removed)
        })?;
        self.social.restart_circle_without(&k, now);
        self.dev.parting = parting;
        self.dev.leave.removed = removed;
        self.revoke_corpus_grant(&k);
        // The other ended links end as this one does, on their `Unlinked` events at the next pump.
        self.on_unlinked(k, now).map(|()| true)
    }

    /// Account approval on this trusted computer links the admitted machine into the device circle here: the
    /// link, the link's chat hosted for it, and the circle's entries back for the account to carry to it.
    /// Approving again hands the circle back unchanged.
    pub(crate) fn account_admit_computer(
        &mut self,
        key: KeyId,
        name: &str,
        now: i64,
    ) -> R<Vec<seq_peer::team::Signed>> {
        if !(self.social.circle()).is_some_and(|c| c.is_member(&key)) {
            let link = DeviceLink {
                key,
                name: name.trim().into(),
                since: now,
                host: true,
                kind: DeviceKind::Computer,
                expires_at: None,
            };
            let me = self.device_name();
            if !self.social.admit_device(link, &me, now) {
                return Err("that computer cannot be linked (too many, or a bad name)".into());
            }
            self.save_devices()?;
            let chat = self.device_chat(&key);
            let agents = self.dev.agents.clone();
            let folder = self.work_folder();
            self.host_chat(&chat, name.trim(), folder, &agents, Mode::Ask, None, now)?;
            let s = self.hosted(&chat).ok_or("the link's chat did not open")?;
            let base = "computer";
            let id = if s.roster().is_member_id(base) {
                format!("{base}-{}", key.short())
            } else {
                base.to_string()
            };
            let access = Access {
                mode: Some(Mode::Ask),
                ..s.roster().defaults
            };
            let op = MemberOp::Admit {
                id,
                name: name.trim().into(),
                key,
                access: Some(access),
            };
            self.with_host(&chat, |s, _| s.local_op(op, now))?
                .map_err(super::ops::refusal_text)?;
            self.sync_links();
            self.persist()?;
            self.emit(
                "peers://device",
                json!({ "key": key, "name": name.trim(), "linked": true, "host": true, "chat_id": chat }),
            );
            self.emit("devices://changed", json!({}));
        }
        Ok((self.social.circle())
            .map(|c| c.entries().to_vec())
            .unwrap_or_default())
    }

    /// The account carried this computer a signed device circle: take it (it must name this computer a
    /// member), link the computer that signed its entry, and join the link's chat. Reading the same circle
    /// again changes nothing.
    pub(crate) fn account_take_circle(&mut self, blob: &str, now: i64) -> R<bool> {
        let entries: Vec<seq_peer::team::Signed> = crate::json_from_str(blob)
            .map_err(|_| "the circle the account carried is not readable".to_string())?;
        let circle = Circle::from_entries(&entries)
            .map_err(|_| "the circle the account carried is not a circle".to_string())?;
        if (self.social.circle()).is_some_and(|c| c.id() == circle.id()) {
            return Ok(false);
        }
        let sponsor = circle.adder_of(&self.id.key());
        let name = sponsor.and_then(|sp| {
            (circle.members())
                .find(|m| m.key == sp)
                .map(|m| (sp, m.name.clone()))
        });
        if !self.social.set_circle(&entries) {
            return Err("the circle the account carried does not name this computer".into());
        }
        if let Some((sp, name)) = name {
            if !(self.social.devices().iter()).any(|d| d.key == sp) {
                if let Err(e) = self.link_from_accept(sp, &name, now) {
                    self.note_error(e);
                }
            }
        }
        self.save_devices()?;
        self.emit("devices://changed", json!({}));
        Ok(true)
    }

    /// The account says this computer was removed: its circle and every computer link end locally — the
    /// removal the circle already carries needs nothing sent from here. Reading the removal again is a no.
    pub(crate) fn account_dropped(&mut self) -> R<()> {
        if self.social.circle().is_none()
            && !(self.social.devices().iter()).any(|d| d.kind == DeviceKind::Computer)
        {
            return Ok(());
        }
        let links: Vec<DeviceLink> = (self.social.devices().iter())
            .filter(|d| d.kind != DeviceKind::Computer)
            .cloned()
            .collect();
        let mut left = self.social.left_circles().to_vec();
        if let Some(c) = self.social.circle() {
            if !left.iter().any(|l| l == c.id()) && left.len() < 16 {
                left.push(c.id().to_string());
            }
        }
        self.db.write(|t| {
            t.put("devices", &links)?;
            t.put("circle", &Option::<Vec<seq_peer::team::Signed>>::None)?;
            t.put("circle_left", &left)
        })?;
        for k in self.social.leave_circle() {
            self.end_link(&k);
        }
        Ok(())
    }

    /// How far this computer holds each device's chain of notes, from the device sync.
    pub fn set_sync_heads(&mut self, heads: Vec<sequence_core::memlayers::Head>) {
        self.dev.heads = heads;
    }

    /// The memory sync with each computer of the circle, from the device sync (617 shows it).
    pub fn set_sync_peers(&mut self, sync: Vec<seq_sync::PeerSync>) {
        self.dev.sync = sync;
    }

    /// Name this computer's device id in the memory log in the circle, once it is in one (MEMORY-SYNC S7: heads of
    /// that device count only as this key's). True when the circle changed; the pump shares and keeps it.
    pub fn sync_bind(&mut self, device: &str) -> bool {
        self.social.bind_device(device, now_ms())
    }

    fn end_link(&mut self, k: &KeyId) {
        let chat = self.device_chat(k);
        self.device_chat_ended(&chat);
        // What the link's chat held here goes with it: replies so far, frames being pulled, agent offers sent.
        self.dev.replies.retain(|(c, _), _| *c != chat);
        self.dev.frame_blobs.retain(|_, (c, ..)| *c != chat);
        self.dev.agents_sent.retain(|(c, _)| *c != chat);
        self.forget_presence_of(k);
        self.dev.peer_capabilities.remove(k);
        // Consent ends with the link: pairing the same computer again asks again.
        self.dev.read_grants.retain(|g| g.peer != *k);
        self.dev.read_held.retain(|h| h.from != *k);
        self.dev.read_once.retain(|(x, _)| x != k);
        self.dev.read_pending.retain(|_, (x, _)| x != k);
        self.dev.accounts.retain(|x| x != k);
        let _ = self.save_devices();
        if self.has_chat(&chat) {
            let _ = self.forget_chat(&chat);
        }
        self.sync_links();
        self.emit("peers://device", json!({ "key": k, "linked": false }));
        self.emit("devices://changed", json!({}));
    }

    /// `key` removed this computer: its row stays, saying the link ended there.
    pub(crate) fn on_ended_there(&mut self, key: KeyId, name: String) -> R<()> {
        self.leave(LeaveEvent::EndedThere(key, name));
        let saved = self.save_devices();
        self.emit("devices://changed", json!({}));
        saved
    }

    pub(crate) fn on_unlinked(&mut self, key: KeyId, _now: i64) -> R<()> {
        self.fail_device_asks_for(&key, "The link ended before a remote result was confirmed; the remote task may already have run.");
        let persisted = self.save_devices();
        self.end_link(&key);
        persisted
    }

    /// Ask a linked computer's agent: a prompt into the link's chat, with the mode this person is in here for it. The
    /// run, its stream and its approvals come back; `bind` is where they show here (a side thread and its task).
    #[allow(clippy::too_many_arguments)]
    pub fn device_ask(
        &mut self,
        key: &str,
        agent: &str,
        text: &str,
        mode: Mode,
        bind: Option<(i64, String)>,
        project: Option<String>,
        now: i64,
    ) -> R<Value> {
        self.device_ask_with(key, agent, text, mode, bind, project, None, now)
    }

    /// [`Machine::device_ask`] with the person's pick: the linked computer's agent for `pick.provider` answers (instead
    /// of `agent`) with the picked model and effort. A provider that computer does not run is refused here.
    #[allow(clippy::too_many_arguments)]
    pub fn device_ask_with(
        &mut self,
        key: &str,
        agent: &str,
        text: &str,
        mode: Mode,
        bind: Option<(i64, String)>,
        project: Option<String>,
        pick: Option<&DevicePick>,
        now: i64,
    ) -> R<Value> {
        let place = DevicePlace::default();
        self.device_ask_placed(key, agent, text, mode, bind, project, pick, place, now)
    }

    /// [`Machine::device_ask_with`] with where it runs there ([`DevicePlace`]): the asking thread, so each of the
    /// person's threads has its own thread and session on that computer, and the folder picked there.
    #[allow(clippy::too_many_arguments)]
    pub fn device_ask_placed(
        &mut self,
        key: &str,
        agent: &str,
        text: &str,
        mode: Mode,
        bind: Option<(i64, String)>,
        project: Option<String>,
        pick: Option<&DevicePick>,
        place: DevicePlace,
        now: i64,
    ) -> R<Value> {
        self.device_ask_routed(
            key,
            agent,
            text,
            mode,
            bind,
            project,
            pick,
            place,
            DeviceTarget::Machine(None),
            now,
        )
    }

    /// The target, mode, model, effort and place travel in one signed envelope with the prompt.
    #[allow(clippy::too_many_arguments)]
    pub fn device_ask_routed(
        &mut self,
        key: &str,
        agent: &str,
        text: &str,
        mode: Mode,
        bind: Option<(i64, String)>,
        project: Option<String>,
        pick: Option<&DevicePick>,
        place: DevicePlace,
        target: DeviceTarget<'_>,
        now: i64,
    ) -> R<Value> {
        let k = key_of(key)?;
        let Some(link) = self.social.devices().iter().find(|d| d.key == k).cloned() else {
            return Err("unlinked".into());
        };
        if !views::valid_id(agent) || text.trim().is_empty() {
            return Err("bad_request".into());
        }
        // What that computer said it runs (its heartbeat): the provider of the agent asked, never the agent's id.
        if let Some(caps) = self.dev.peer_capabilities.get(&k) {
            let want = (pick.map(|p| p.provider.clone()).filter(|p| !p.is_empty()))
                .or_else(|| {
                    (self.offered_agents(&k).into_iter())
                        .find(|a| a.id == agent && !a.provider.is_empty())
                        .map(|a| a.provider)
                })
                .unwrap_or_else(|| agent.to_string());
            route_to_target(caps, &want).map_err(|e| match e {
                AutoRouteError::NoCapableMachine { provider } => {
                    format!("{} does not run {provider}.", link.name)
                }
                e => e.to_string(),
            })?;
        }
        let chat = self.device_chat(&k);
        let ready = self
            .joined_session(&chat)
            .and_then(|s| s.roster())
            .or_else(|| self.hosted(&chat).map(|s| s.roster()))
            .is_some_and(|r| r.person_by_key(&k).is_some());
        if !ready {
            return Err(format!(
                "{} has not let this computer into the link's chat yet",
                link.name
            ));
        }
        // A bare agent id names the host's own: right when the other computer hosts the link's chat, but in a chat
        // hosted here it would run here, so this side names the agent that computer offers for that provider.
        let offered = self.offered_agents(&k);
        let bare = link.host && !offered.iter().any(|a| a.id == agent);
        let provider = (pick
            .filter(|p| !p.provider.is_empty())
            .map(|p| p.provider.as_str()))
        .or(bare.then_some(agent));
        let agent = match provider {
            None => agent.to_string(),
            Some(provider) => (offered.into_iter())
                .find(|a| a.provider == provider)
                .map(|a| a.id)
                .ok_or_else(|| format!("{} does not run {provider}.", link.name))?,
        };
        let agent = agent.as_str();
        if self.dev.runs.len() >= MAX_RUNS {
            return Err("too many runs waiting on the other computer".into());
        }
        if self
            .dev
            .device_asks
            .iter()
            .filter(|a| {
                matches!(a.status, DeviceAskStatus::Queued | DeviceAskStatus::Running)
                    || self.device_ask_outbox_valid(a)
            })
            .count()
            >= MAX_DEVICE_ASKS
        {
            return Err("too many linked-computer asks are waiting".into());
        }
        if let DeviceTarget::Continue(id) = target {
            if bind.is_some() || !self.social.circle().is_some_and(|c| c.is_member(&k)) {
                return Err("Only your linked computer can continue this thread.".into());
            }
            if self
                .dev
                .runs
                .values()
                .any(|r| r.thread == Some(id) && r.task.is_none())
            {
                return Err("A reply is already running on that computer.".into());
            }
        }
        let bind_thread = bind.as_ref().map(|(tid, _)| *tid);
        let envelope = self.ask_envelope(&k, agent, mode, pick, &place, target, bind_thread)?;
        // Flush earlier mutations first, so a failed ask commit can restore this exact session snapshot.
        self.persist()?;
        let sent = self.send_pilot(&chat, text, &[agent.to_string()], envelope, now)?;
        let seq = sent["seq"]
            .as_u64()
            .or_else(|| sent["host_seq"].as_u64())
            .ok_or("bad_request")?;
        // Receivers name the run from env.id `{sender short}-{own_seq}`; on the host path `send` returns the log
        // position (which counts member frames too), so the sender's own sequence comes from the session instead.
        let own_seq = if sent["seq"].is_u64() {
            seq
        } else {
            self.hosted(&chat)
                .map(|s| s.saved().own_seq)
                .ok_or("bad_request")?
        };
        let message_id = format!("{}-{own_seq}", self.key().short());
        let run = run_id(&message_id, agent);
        let (thread, task) = match (target, bind) {
            (DeviceTarget::Continue(id), _) => (Some(id), None),
            (_, Some((t, id))) => (Some(t), Some(id)),
            (_, None) => (None, None),
        };
        self.dev.runs.insert(
            (chat.clone(), run.clone()),
            DeviceRun {
                key: k,
                message_id: message_id.clone(),
                thread,
                task: task.clone(),
                text: String::new(),
                phase: DeviceRunPhase::Streaming { failure: None },
                questions: Vec::new(),
            },
        );
        self.dev.device_asks.push(DeviceAskRecord {
            id: message_id.clone(),
            run: run.clone(),
            recipient_key: k.to_hex(),
            recipient_name: link.name,
            project,
            chat_id: chat.clone(),
            sequence: own_seq,
            thread_id: thread,
            task_id: task,
            created_at: now,
            status: DeviceAskStatus::Queued,
            note: None,
            mode,
            model: pick.and_then(|p| p.model.clone()),
            effort: pick.and_then(|p| p.effort.clone()),
            place: place.clone(),
        });
        self.dev.asks_dirty = true;
        if let Err(e) = self.persist() {
            self.dev.runs.remove(&(chat.clone(), run.clone()));
            self.dev
                .device_asks
                .retain(|a| a.chat_id != chat || a.id != message_id);
            self.dev.asks_dirty = true;
            // The preflight persist above made the saved session clean. Restore it so no uncommitted prompt can be
            // flushed by a later successful pump after we report the storage error to the caller.
            self.restore_committed_member(&chat)?;
            return Err(e);
        }
        self.dev.device_asks.sort_by_key(|a| a.created_at);
        self.prune_device_asks();
        Ok(json!({ "chat_id": chat, "run": run, "seq": seq, "id": message_id, "status": "queued" }))
    }

    /// The signed-envelope body of an ask to the linked computer `k`: its route, the provider of `agent` there, the
    /// explicit model or owner selection, effort, mode, and the folder picked there.
    #[allow(clippy::too_many_arguments)]
    fn ask_envelope(
        &self,
        k: &KeyId,
        agent: &str,
        mode: Mode,
        pick: Option<&DevicePick>,
        place: &DevicePlace,
        target: DeviceTarget<'_>,
        bind_thread: Option<i64>,
    ) -> R<seq_peer::PilotEnvelope> {
        use sequence_core::groupchat::{default_model, ModelAsk, Pinned};
        // What of the place may travel: an id, one plain line, a one-line path (the envelope refuses anything else).
        if let Some(repo) = &place.repo {
            DevicePlace::check_checkout(place.folder.as_deref(), repo)?;
        }
        let place = place.clone().checked();
        let provider = (self.offered_agents(k).into_iter())
            .find(|a| a.id == agent && !a.provider.is_empty())
            .map(|a| a.provider)
            .or_else(|| pick.map(|p| p.provider.clone()).filter(|p| !p.is_empty()))
            .ok_or_else(|| format!("{agent} is not an agent of that computer."))?;
        let (model, effort) = match pick.and_then(|p| p.model.clone()) {
            // The wire requires a nonempty model. Older hosts must refuse instead of running
            // a default from the asking computer. Only the owner resolves a continuation.
            Some(m) if matches!(target, DeviceTarget::Continue(_)) => {
                (format!("@thread:{m}"), pick.and_then(|p| p.effort.clone()))
            }
            None if matches!(target, DeviceTarget::Continue(_)) => ("@thread".into(), None),
            None if matches!(target, DeviceTarget::Machine(Some(_))) => {
                ("@default".into(), pick.and_then(|p| p.effort.clone()))
            }
            Some(m) => (m, pick.and_then(|p| p.effort.clone())),
            None => {
                let ask = ModelAsk {
                    agent: Some(&provider),
                    pinned: Pinned::AgentDefault,
                    pilot: None,
                    settings: None,
                    kept: None,
                    added: &[],
                    shown: true,
                };
                let (_, m) = default_model(&ask, sequence_core::providers::registry())
                    .ok_or_else(|| format!("no model to ask {provider} for."))?;
                (m.model, pick.and_then(|p| p.effort.clone()).or(m.effort))
            }
        };
        let (
            route,
            pilot_id,
            name,
            instructions,
            skills,
            allowed_tools,
            memory_slice,
            origin_thread,
        ) = match target {
            DeviceTarget::Pilot(p, depth) => (
                depth.map_or(seq_peer::PilotRoute::Pilot, |depth| {
                    seq_peer::PilotRoute::DelegatePilot { depth }
                }),
                Some(p.id.clone()),
                p.name.clone(),
                p.instructions.clone(),
                p.skills.clone(),
                p.allowed_tools.clone(),
                bounded_memory_slice(p.memory_slice.clone()),
                p.origin_thread.or(bind_thread),
            ),
            DeviceTarget::Machine(_) | DeviceTarget::Continue(_) => (
                match target {
                    DeviceTarget::Continue(_) => seq_peer::PilotRoute::Continue,
                    DeviceTarget::Machine(Some(depth)) => {
                        seq_peer::PilotRoute::DelegateMachine { depth }
                    }
                    _ => seq_peer::PilotRoute::Machine,
                },
                None,
                self.device_name(),
                String::new(),
                vec![],
                None,
                vec![],
                bind_thread,
            ),
        };
        Ok(seq_peer::PilotEnvelope {
            // Bound to the chat and message when the prompt is sealed.
            chat_id: String::new(),
            message_id: String::new(),
            target_key: *k,
            route,
            pilot_id,
            name,
            instructions,
            provider,
            model,
            effort,
            mode,
            allowed_tools,
            skills,
            memory_slice,
            origin_thread,
            origin_thread_uid: place.thread,
            origin_title: place.title,
            work_folder: place.folder,
            work_repo: place.repo,
        })
    }

    /// The earliest device-layer deadline `now` (Unix ms) still needs a pump pass for: a held pairing confirm's end,
    /// an asked pairing's end, a parted computer's grace end, a rejoin ask's code life, a queued device-mode retry,
    /// and a terminal receipt still owed its retry. `None` when nothing device-side is pending.
    pub(crate) fn device_next_deadline(&self, now: i64) -> Option<i64> {
        let mut next = None;
        let mut add = |at: i64| {
            next = Some(next.map_or(at, |old: i64| old.min(at)));
        };
        for h in &self.dev.held {
            if h.live(now) {
                add(h.at + seq_peer::codes::DEVICE_TTL_MS);
            }
        }
        for (_, until, _) in &self.dev.asked {
            if now < *until {
                add(*until);
            }
        }
        for (_, until) in &self.dev.parted {
            if now < *until {
                add(*until);
            }
        }
        if let Some(at) = super::github_link::rejoin_deadline(self, now) {
            add(at);
        }
        let instant = std::time::Instant::now();
        for r in self.dev.runs.values() {
            if let DeviceRunPhase::Terminal { retry_at, .. } = &r.phase {
                let left = retry_at.saturating_duration_since(instant).as_millis() as i64;
                add(now.saturating_add(left));
            }
        }
        next
    }

    fn prune_device_asks(&mut self) {
        while self.dev.device_asks.len() > KEEP_DEVICE_ASKS {
            let Some(i) = self.dev.device_asks.iter().position(|a| {
                matches!(
                    a.status,
                    DeviceAskStatus::Completed
                        | DeviceAskStatus::Failed
                        | DeviceAskStatus::UnknownAfterRestart
                ) && !self.device_ask_outbox_valid(a)
            }) else {
                break;
            };
            self.dev.device_asks.remove(i);
            self.dev.asks_dirty = true;
        }
    }

    fn fail_device_asks_for(&mut self, key: &KeyId, note: &str) {
        let hex = key.to_hex();
        for ask in &mut self.dev.device_asks {
            if ask.recipient_key == hex
                && matches!(
                    ask.status,
                    DeviceAskStatus::Queued | DeviceAskStatus::Running
                )
            {
                ask.status = DeviceAskStatus::Failed;
                ask.note = Some(note.into());
                self.dev.asks_dirty = true;
            }
        }
        self.prune_device_asks();
    }

    /// The runner, before a prompt of the link's chat runs: from a linked computer, the mode is the stricter of what this
    /// computer set for it and what the prompt's signed `PilotEnvelope` asks (Ask when it carries none), and where it
    /// runs here ([`DevicePlace`]: nothing asked for a prompt that is not a linked computer's), with the verified
    /// envelope. A prompt in a link's chat from a key that is no longer linked, or whose envelope does not verify for
    /// this computer and message, does not run: `None`.
    pub(crate) fn device_place(
        &mut self,
        p: &mut seq_peer::prompt::PeerPrompt,
    ) -> Option<(DevicePlace, Option<seq_peer::PilotEnvelope>)> {
        let Some(linked) = self.device_of_chat(&p.chat_id) else {
            // Not a link's chat; a chat id of that shape that is not one of this computer's links stays as it is. A
            // Pilot envelope belongs to link chats only: anywhere else it is refused, never read.
            return p
                .pilot_envelope
                .is_none()
                .then(|| (DevicePlace::default(), None));
        };
        if p.from_key == self.key() {
            return Some((DevicePlace::default(), None));
        }
        if p.from_key != linked {
            return None;
        }
        // The mode, model, effort and folder ride inside the signed envelope with the prompt, checked again here (a
        // run queued before a restart is verified as it is started). A bad one, or one for another computer or message,
        // never runs; no envelope at all is the strictest mode (Ask).
        let pe = (p.pilot_envelope.as_ref())
            .map(|s| s.verify_for(&linked, &self.key(), &p.chat_id, &p.message_id))
            .transpose()
            .ok()?;
        let asked = pe.as_ref().map_or(Mode::Ask, |e| e.mode);
        p.settings.mode = seq_peer::roster::stricter(p.settings.mode, asked);
        // Where it runs (the asking thread, its title, the folder picked here) is the envelope's too: no frame on the
        // side can arrive before or after the prompt and move it. Taken only from a computer of the person's own
        // circle: a remote link's ask runs in the link's own thread and work folder.
        let own = (self.social.circle()).is_some_and(|c| c.is_member(&linked));
        let mut place = DevicePlace::default();
        if let Some(e) = &pe {
            // One person's own computer: the model picked there runs here; a friend's chat never reaches this.
            (p.settings.model, p.settings.effort) = (Some(e.model.clone()), e.effort.clone());
            if own {
                place = DevicePlace {
                    thread: e.origin_thread_uid.clone(),
                    title: e.origin_title.clone(),
                    folder: e.work_folder.clone(),
                    repo: e.work_repo.clone(),
                };
            }
        }
        Some((place, pe))
    }

    /// The folder a linked computer's prompt asked to run in here (`DevicePlace::folder`), resolved, or why it cannot
    /// be a work folder ([`vet_work_folder`]). The app also checks it is one this computer shares before the run starts.
    ///
    /// `None` when the ask named no folder, or named the link's own work folder `work` (New's one pick there before a
    /// folder could be browsed): that runs as every ask does.
    pub(crate) fn placed_folder(
        &self,
        folder: Option<&str>,
        work: Option<&Path>,
    ) -> Option<R<PathBuf>> {
        let placed = vet_work_folder(Path::new(folder?), self.home.as_deref());
        match (&placed, work.and_then(real_path)) {
            (Ok(f), Some(w)) if *f == w => None,
            _ => Some(placed),
        }
    }

    /// The runner: a linked computer answers an approval. Taken only for a run in its link's chat that it started, and
    /// an approval of that run that waits now.
    pub(crate) fn on_device_answer(
        &mut self,
        key: KeyId,
        chat: &str,
        run: &str,
        id: &str,
        allow: bool,
    ) {
        let ok = self.device_of_chat(chat) == Some(key)
            && self.hosted(chat).is_some()
            && self.active_approval(chat, run, &key, id);
        if !ok {
            self.emit("peers://notice", json!({ "notice": "an approval answer from a linked computer did not match a run it started" }));
            return;
        }
        if self.dev.answers.len() < MAX_ASKS {
            self.dev.answers.push((id.to_string(), allow));
        }
        self.emit(
            "peers://device_answer",
            json!({ "chat_id": chat, "run": run, "id": id, "allow": allow }),
        );
    }

    /// Approvals the linked computers answered, for the hub (`respond`), each once.
    pub fn take_device_answers(&mut self) -> Vec<(String, bool)> {
        std::mem::take(&mut self.dev.answers)
    }

    // The copy has no local turn. Its binding lives until the owner's receipt is committed.
    pub(crate) fn continuation_threads(&self) -> std::collections::HashSet<i64> {
        self.dev
            .runs
            .values()
            .filter(|r| r.task.is_none())
            .filter_map(|r| r.thread)
            .collect()
    }

    pub(crate) fn stop_continuation(&mut self, thread: i64, owner: Option<&str>) -> R<()> {
        let Some(((chat, run), r)) = self
            .dev
            .runs
            .iter()
            .find(|(_, r)| r.thread == Some(thread) && r.task.is_none())
        else {
            return Ok(());
        };
        // A sync can correct the owner while a continuation on the previous computer is still open.
        self.request_device_stop(
            thread,
            owner.unwrap_or(&r.key.to_hex()),
            &chat.clone(),
            &run.clone(),
            &r.message_id.clone(),
        )
    }

    pub(crate) fn request_device_stop(
        &mut self,
        thread: i64,
        key: &str,
        chat: &str,
        run: &str,
        message: &str,
    ) -> R<()> {
        let peer = self
            .device_of_chat(chat)
            .ok_or("That computer is unlinked.")?;
        let bound = self
            .dev
            .runs
            .get(&(chat.to_owned(), run.to_owned()))
            .is_some_and(|r| r.key == peer && r.thread == Some(thread) && r.message_id == message);
        if !bound || peer.to_hex() != key {
            return Err("The linked run is no longer active.".into());
        }
        if !self.social.device_stop(peer, chat, run, message) {
            return Err(
                "Could not send Stop to the linked computer. It may still be working.".into(),
            );
        }
        Ok(())
    }

    /// The asker: answer an approval of a run it started on a linked computer (its own hub has no such question).
    pub fn device_approve(&mut self, chat: &str, run: &str, id: &str, allow: bool) -> R<()> {
        let k = self.device_of_chat(chat).ok_or("unlinked")?;
        if !self
            .dev
            .runs
            .contains_key(&(chat.to_string(), run.to_string()))
        {
            return Err("not a run this computer asked for".into());
        }
        if !self.social.can_send(&k) {
            return Err(ANSWER_NOT_SENT.into());
        }
        if !self.social.device_answer(k, chat, run, id, allow) {
            return Err("bad_request".into());
        }
        Ok(())
    }

    /// The asker: the open questions of runs it asked of a computer still linked, oldest first (636).
    pub fn device_questions(&self) -> Vec<DeviceQuestion> {
        let mut all: Vec<DeviceQuestion> = self
            .dev
            .runs
            .iter()
            .filter(|((chat, _), r)| {
                matches!(r.phase, DeviceRunPhase::Streaming { .. })
                    && self.device_of_chat(chat) == Some(r.key)
            })
            .flat_map(|((chat, run), r)| {
                let name = self
                    .social
                    .devices()
                    .iter()
                    .find(|d| d.key == r.key)
                    .map(|d| d.name.clone())
                    .unwrap_or_default();
                r.questions
                    .iter()
                    .filter(|q| q.answered.is_none())
                    .map(move |q| DeviceQuestion {
                        chat_id: chat.clone(),
                        run: run.clone(),
                        id: q.id.clone(),
                        label: q.label.clone(),
                        key: r.key.to_hex(),
                        name: name.clone(),
                        thread_id: r.thread,
                        since: q.since,
                    })
            })
            .collect();
        all.sort_by(|a, b| {
            (a.since, &a.chat_id, &a.run, &a.id).cmp(&(b.since, &b.chat_id, &b.run, &b.id))
        });
        all
    }

    /// The asker answers a question it listed, once; anything else is [`QUESTION_GONE`] and sends nothing (636). An
    /// answer that cannot leave now is [`ANSWER_NOT_SENT`] and the question stays.
    pub fn answer_device_question(
        &mut self,
        chat: &str,
        run: &str,
        id: &str,
        allow: bool,
    ) -> R<()> {
        let open = self
            .device_questions()
            .iter()
            .any(|q| q.chat_id == chat && q.run == run && q.id == id);
        if !open {
            return Err(QUESTION_GONE.into());
        }
        if let Err(e) = self.device_approve(chat, run, id, allow) {
            return Err(if e == ANSWER_NOT_SENT {
                e
            } else {
                QUESTION_GONE.into()
            });
        }
        let downs = self
            .device_of_chat(chat)
            .map_or(0, |k| self.social.downs(&k));
        if let Some(q) = self
            .dev
            .runs
            .get_mut(&(chat.to_string(), run.to_string()))
            .and_then(|r| r.questions.iter_mut().find(|q| q.id == id))
        {
            q.answered = Some((downs, allow));
        }
        self.emit(
            "peers://device_question",
            json!({ "chat_id": chat, "run": run }),
        );
        Ok(())
    }

    /// The asker: an answer made before its computer's link went down may never have left (the transport drops what it
    /// cannot send): it is sent again, as it was given, once it can leave (review N3). The question is never open
    /// again, so no second answer can contradict one that did arrive (review32 F3).
    pub(crate) fn resend_lost_answers(&mut self) {
        for ((chat, run), r) in self.dev.runs.iter_mut() {
            let downs = self.social.downs(&r.key);
            for q in r.questions.iter_mut() {
                if let Some((n, allow)) = q.answered {
                    if n != downs && self.social.device_answer(r.key, chat, run, &q.id, allow) {
                        q.answered = Some((downs, allow));
                    }
                }
            }
        }
    }

    /// The asker: hold each question a streaming run asks, checked where it arrives; one it cannot show is a No at
    /// once. Resolved, reset away or ended with the run, it leaves. Says `peers://device_question` when the open set
    /// changes.
    fn fold_device_questions(
        &mut self,
        chat: &str,
        run: &str,
        events: &[AgentEvent],
        terminal: bool,
        reset: bool,
    ) {
        let Some(r) = self.dev.runs.get_mut(&(chat.to_string(), run.to_string())) else {
            return;
        };
        if !matches!(r.phase, DeviceRunPhase::Streaming { .. }) {
            return;
        }
        let open = |qs: &[Question]| {
            qs.iter()
                .filter(|q| q.answered.is_none())
                .map(|q| (q.id.clone(), q.label.clone()))
                .collect::<Vec<_>>()
        };
        let before = open(&r.questions);
        let resolved: Vec<&str> = events
            .iter()
            .filter_map(|e| match e {
                AgentEvent::ApprovalResolved { id, .. } => Some(id.as_str()),
                _ => None,
            })
            .collect();
        if reset {
            r.questions.retain(|q| {
                events
                    .iter()
                    .any(|e| matches!(e, AgentEvent::Approval { id, label, .. } if *id == q.id && label.trim() == q.label))
            });
        }
        let mut deny = Vec::new();
        for e in events {
            let AgentEvent::Approval { id, label, .. } = e else {
                continue;
            };
            if resolved.contains(&id.as_str()) || r.questions.iter().any(|q| q.id == *id) {
                continue;
            }
            if device_id_ok(id) && showable(label) && r.questions.len() < MAX_DEVICE_QUESTIONS {
                r.questions.push(Question {
                    id: id.clone(),
                    label: label.trim().to_string(),
                    since: now_ms(),
                    answered: None,
                });
            } else if device_id_ok(id) {
                deny.push(id.clone());
            }
        }
        r.questions
            .retain(|q| !terminal && !resolved.contains(&q.id.as_str()));
        let changed = open(&r.questions) != before;
        let peer = r.key;
        for id in deny {
            self.social.device_answer(peer, chat, run, &id, false);
            self.emit(
                "peers://notice",
                json!({ "notice": "a question from a linked computer could not be shown and was denied" }),
            );
        }
        if changed {
            self.emit(
                "peers://device_question",
                json!({ "chat_id": chat, "run": run }),
            );
        }
    }

    /// The runner: a device run's screen card names a frame under this computer's data folder, which the asker
    /// does not have. Offer the frame's PNG as a content-addressed blob of the link's chat (sealed to it, pulled
    /// by the member that asks) and answer its hash for the card. A frame that fails the blob rules answers
    /// `None`, so the card carries no hash rather than a promise of bytes that never come.
    pub(crate) fn offer_screen_frame(
        &mut self,
        chat: &str,
        run: &str,
        data: &Value,
        now: i64,
    ) -> Option<String> {
        if self.device_of_chat(chat).is_none() || self.hosted(chat).is_none() {
            return None;
        }
        if data.get("run").and_then(Value::as_str) != Some(run) {
            return None;
        }
        let frame = data.get("frame").and_then(Value::as_u64)?;
        let dir = self
            .dev
            .frames
            .as_ref()?
            .join(crate::computer::safe_run(run)?);
        let png = std::fs::read(dir.join(format!("{frame}.png"))).ok()?;
        let hash = seq_peer::blob::file_hash(&png);
        if self
            .hosted(chat)
            .and_then(|h| h.artifact_meta(&hash))
            .is_none()
        {
            let name = format!("{}-{frame}.png", crate::computer::safe_run(run)?);
            self.with_host(chat, |h, _| h.share(&name, "image/png", &png, None, now))
                .ok()?
                .ok()?;
        }
        Some(hash)
    }

    /// The asker: pull each screen frame's blob (its announcement can lag the card, so `fetch` is retried) and
    /// save each one that is whole where the side thread's card reads frames.
    fn fetch_device_frames(&mut self, now: i64) {
        let pending: Vec<(String, String, String, u64)> = self
            .dev
            .frame_blobs
            .iter()
            .map(|(h, (c, r, f))| (h.clone(), c.clone(), r.clone(), *f))
            .collect();
        for (hash, chat, run, frame) in pending {
            let bytes = self
                .joined_session(&chat)
                .and_then(|s| s.file(&hash))
                .map(<[u8]>::to_vec);
            let Some(png) = bytes else {
                let _ = self.with_member(&chat, |s| s.fetch(&hash, now));
                continue;
            };
            let saved = self
                .dev
                .frames
                .as_ref()
                .and_then(|d| crate::computer::safe_run(&run).map(|r| d.join(r)))
                .and_then(|d| save_frame(&d, frame, &png).ok());
            self.dev.frame_blobs.remove(&hash);
            match saved {
                Some(path) => self.emit(
                    "peers://device_frame",
                    json!({ "chat_id": chat, "run": run, "frame": frame, "hash": hash, "path": path }),
                ),
                None => self.note_error(format!("a screen frame of run {run} could not be saved")),
            }
        }
    }

    /// The thread here that asked last over link chat `chat`: where the linked computer's own turns show.
    fn asking_thread(&self, chat: &str) -> Option<i64> {
        (self.dev.device_asks.iter().rev())
            .find(|a| a.chat_id == chat && a.thread_id.is_some())?
            .thread_id
    }

    /// The asker: a line the linked computer's person typed in the thread this computer's asks run in
    /// there (`own_run_started` puts it in the link's chat) comes back as `peers://device_line` for the thread here that
    /// asked last. This computer's own lines, its asks, are not.
    pub(crate) fn device_line(&mut self, chat: &str, host_seq: u64, from: &str, text: &str) {
        let Some(k) = self.device_of_chat(chat) else {
            return;
        };
        let theirs = (self.joined_session(chat).and_then(|s| s.roster()))
            .and_then(|r| r.person_by_key(&k))
            .is_some_and(|p| p.id == from);
        if theirs {
            let thread = self.asking_thread(chat);
            self.emit(
                "peers://device_line",
                json!({ "chat_id": chat, "thread_id": thread, "role": "user", "host_seq": host_seq, "text": text }),
            );
        }
    }

    /// The asker: the reply of the linked computer's own turn (`own-` run of the link's chat that this
    /// computer did not ask for), once it ends, as `peers://device_line` for the same thread.
    pub(crate) fn device_reply(
        &mut self,
        chat: &str,
        run: &str,
        events: &[AgentEvent],
        terminal: bool,
        reset: bool,
    ) {
        let key = (chat.to_string(), run.to_string());
        let theirs = run.starts_with("own-") && self.device_of_chat(chat).is_some();
        let full = !self.dev.replies.contains_key(&key) && self.dev.replies.len() >= MAX_RUNS;
        if !theirs || full || self.dev.runs.contains_key(&key) {
            return;
        }
        let text = self.dev.replies.entry(key.clone()).or_default();
        if reset {
            text.clear();
        }
        add_text(text, events);
        if terminal {
            let text = self.dev.replies.remove(&key).unwrap_or_default();
            let thread = self.asking_thread(chat);
            self.emit(
                "peers://device_line",
                json!({ "chat_id": chat, "thread_id": thread, "role": "agent", "run": run, "text": text }),
            );
        }
    }

    /// The asker: events of a run in a link's chat. A terminal stays pending until Live confirms its durable child receipt.
    pub fn on_device_stream_typed(
        &mut self,
        chat: &str,
        run: &str,
        events: &[AgentEvent],
        outcome: Option<&PeerOutcome>,
        terminal: bool,
        reset: bool,
    ) {
        self.fold_device_questions(chat, run, events, terminal, reset);
        let key = (chat.to_string(), run.to_string());
        let Some(r) = self.dev.runs.get_mut(&key) else {
            return;
        };
        let DeviceRunPhase::Streaming { failure } = &mut r.phase else {
            return;
        };
        if reset {
            r.text.clear();
        }
        add_text(&mut r.text, events);
        if failure.is_none() {
            *failure = events.iter().find_map(|event| match event {
                AgentEvent::Error { message } => Some(message.chars().take(512).collect()),
                AgentEvent::Exit {
                    termination: Some(sequence_core::ExitTermination::Stopped),
                    ..
                } => None,
                AgentEvent::Exit {
                    code, stderr_tail, ..
                } if *code != Some(0) => Some(if stderr_tail.is_empty() {
                    "The remote stream reported an error before its terminal result.".into()
                } else {
                    stderr_tail.chars().take(512).collect()
                }),
                _ => None,
            });
        }
        let failure = failure.clone();
        let (thread, task) = (r.thread, r.task.clone());
        // Only runs this computer asked for reach here (the `dev.runs` check above): a frame of another run is
        // never pulled. The runner offered each screen frame as a blob of this chat; pull it.
        for ev in events {
            if let AgentEvent::Widget { kind, data } = ev {
                if kind == "screen" && self.dev.frame_blobs.len() < MAX_FRAME_BLOBS {
                    if let (Some(hash), Some(frame)) = (
                        data.get("hash").and_then(Value::as_str),
                        data.get("frame").and_then(Value::as_u64),
                    ) {
                        self.dev
                            .frame_blobs
                            .insert(hash.to_string(), (chat.to_string(), run.to_string(), frame));
                    }
                }
            }
        }
        self.fetch_device_frames(now_ms());
        if !reset {
            self.emit(
                "peers://device_run",
                json!({ "chat_id": chat, "run": run, "thread_id": thread, "task_id": task, "events": events }),
            );
        }
        if let Some(ask) = self
            .dev
            .device_asks
            .iter_mut()
            .find(|a| a.chat_id == chat && a.run == run)
        {
            if ask.status == DeviceAskStatus::Queued {
                ask.status = DeviceAskStatus::Running;
                self.dev.asks_dirty = true;
            }
        }
        if terminal {
            let r = self.dev.runs.get_mut(&key).unwrap();
            let outcome = outcome.cloned().unwrap_or(PeerOutcome {
                kind: PeerOutcomeKind::Unknown,
                reason: Some("The peer stream did not include a verified terminal outcome.".into()),
            });
            let outcome = if outcome.kind == PeerOutcomeKind::Finished && failure.is_some() {
                PeerOutcome {
                    kind: PeerOutcomeKind::Failed,
                    reason: outcome.reason.or_else(|| failure.clone()),
                }
            } else {
                outcome
            };
            let authoritative = outcome.kind != PeerOutcomeKind::Unknown;
            let text = if outcome.kind == PeerOutcomeKind::Finished {
                r.text.trim().to_string()
            } else {
                outcome.reason.clone().or(failure).unwrap_or_else(|| {
                    if r.text.trim().is_empty() {
                        "The remote run did not finish successfully.".into()
                    } else {
                        r.text.trim().to_string()
                    }
                })
            };
            r.phase = DeviceRunPhase::Terminal {
                outcome,
                text,
                authoritative,
                retry_at: std::time::Instant::now() + std::time::Duration::from_millis(500),
                retry_count: 0,
            };
            self.emit_device_terminal(chat, run);
        }
    }

    #[cfg(test)]
    pub(crate) fn on_device_stream(&mut self, chat: &str, run: &str, events: &[AgentEvent]) {
        let outcome = events.iter().find_map(|e| match e {
            AgentEvent::Exit {
                termination: Some(sequence_core::ExitTermination::Stopped),
                ..
            } => Some(PeerOutcome {
                kind: PeerOutcomeKind::Stopped,
                reason: None,
            }),
            AgentEvent::Exit { code: Some(0), .. } => Some(PeerOutcome {
                kind: PeerOutcomeKind::Finished,
                reason: None,
            }),
            AgentEvent::Exit { .. } => Some(PeerOutcome {
                kind: PeerOutcomeKind::Failed,
                reason: Some("test remote failure".into()),
            }),
            _ => None,
        });
        self.on_device_stream_typed(
            chat,
            run,
            events,
            outcome.as_ref(),
            events.iter().any(|e| matches!(e, AgentEvent::Exit { .. })),
            false,
        );
    }

    /// Reissue a terminal receipt until the child Store confirms its atomic terminal write.
    pub(crate) fn retry_device_terminals(&mut self) {
        let now = std::time::Instant::now();
        let pending: Vec<(String, String)> = self
            .dev
            .runs
            .iter()
            .filter(|(_, r)| matches!(&r.phase, DeviceRunPhase::Terminal { retry_at, .. } if *retry_at <= now))
            .map(|(key, _)| key.clone())
            .collect();
        for (chat, run) in pending {
            self.emit_device_terminal(&chat, &run);
            if let Some(DeviceRun {
                phase:
                    DeviceRunPhase::Terminal {
                        retry_at,
                        retry_count,
                        ..
                    },
                ..
            }) = self.dev.runs.get_mut(&(chat, run))
            {
                let exponent = (*retry_count).min(6) as u32;
                let delay = std::time::Duration::from_millis((500u64 << exponent).min(30_000));
                *retry_count = retry_count.saturating_add(1);
                *retry_at = now + delay;
            }
        }
    }

    fn emit_device_terminal(&mut self, chat: &str, run: &str) {
        let Some(r) = self.dev.runs.get(&(chat.to_string(), run.to_string())) else {
            return;
        };
        let DeviceRunPhase::Terminal {
            outcome,
            text,
            authoritative,
            ..
        } = &r.phase
        else {
            return;
        };
        let payload = json!({ "chat_id": chat, "run": run, "peer_key": r.key.to_hex(), "message_id": r.message_id,
            "thread_id": r.thread, "task_id": r.task, "text": text,
            "ok": outcome.kind == PeerOutcomeKind::Finished, "authoritative": authoritative, "outcome": outcome });
        self.emit("peers://device_done", payload);
    }

    /// Live calls this only after the child Store's terminal receipt committed. Until then the run stays retryable and
    /// the People status remains nonterminal.
    #[cfg(test)]
    pub(crate) fn device_receipt_committed(
        &mut self,
        chat: &str,
        run: &str,
        task: &str,
        ok: bool,
        authoritative: bool,
    ) -> R<()> {
        let outcome = self
            .dev
            .runs
            .get(&(chat.to_string(), run.to_string()))
            .and_then(|r| match &r.phase {
                DeviceRunPhase::Terminal { outcome, .. } => Some(outcome.clone()),
                _ => None,
            });
        self.device_receipt_committed_typed(
            chat,
            run,
            Some(task),
            ok,
            authoritative,
            outcome.as_ref(),
        )
    }

    pub(crate) fn device_receipt_committed_typed(
        &mut self,
        chat: &str,
        run: &str,
        task: Option<&str>,
        ok: bool,
        authoritative: bool,
        outcome: Option<&PeerOutcome>,
    ) -> R<()> {
        let key = (chat.to_string(), run.to_string());
        let Some(r) = self.dev.runs.get(&key).cloned() else {
            return Ok(());
        };
        if r.task.as_deref() != task
            || (task.is_none() && r.thread.is_none())
            || !matches!(&r.phase, DeviceRunPhase::Terminal { outcome: stored, .. }
                if (stored.kind == PeerOutcomeKind::Finished) == ok && Some(stored) == outcome)
        {
            return Err("the terminal receipt does not match this linked-computer run".into());
        }
        let asks_before = self.dev.device_asks.clone();
        self.dev.runs.remove(&key);
        if let Some(ask) = self
            .dev
            .device_asks
            .iter_mut()
            .find(|a| a.chat_id == chat && a.run == run && a.task_id.as_deref() == task)
        {
            ask.status = match outcome.map(|o| &o.kind) {
                Some(PeerOutcomeKind::Finished) => DeviceAskStatus::Completed,
                Some(PeerOutcomeKind::Limited) => DeviceAskStatus::Limited,
                Some(PeerOutcomeKind::Stopped) => DeviceAskStatus::Stopped,
                Some(PeerOutcomeKind::Failed) => DeviceAskStatus::Failed,
                _ => DeviceAskStatus::UnknownAfterRestart,
            };
            ask.note = if ok {
                None
            } else if authoritative {
                Some(
                    outcome
                        .and_then(|o| o.reason.clone())
                        .unwrap_or_else(|| "The remote agent run failed.".into())
                        .chars()
                        .take(512)
                        .collect(),
                )
            } else {
                Some("The link ended before a remote result was confirmed; the remote task may still have run.".into())
            };
            self.dev.asks_dirty = true;
        }
        self.prune_device_asks();
        if let Err(e) = self.persist() {
            self.dev.runs.insert(key, r);
            self.dev.device_asks = asks_before;
            self.dev.asks_dirty = true;
            return Err(e);
        }
        Ok(())
    }

    /// A local unlink ended the chat but is not a remote terminal receipt. If restart recovery already made the child
    /// unknown, clear the retrying row as unknown too; do not turn it into a completed or failed remote result.
    pub(crate) fn device_receipt_unconfirmed(
        &mut self,
        chat: &str,
        run: &str,
        task: &str,
    ) -> R<()> {
        let key = (chat.to_string(), run.to_string());
        let Some(r) = self.dev.runs.get(&key).cloned() else {
            return Ok(());
        };
        if r.task.as_deref() != Some(task) {
            return Ok(());
        }
        let asks_before = self.dev.device_asks.clone();
        self.dev.runs.remove(&key);
        if let Some(ask) = self
            .dev
            .device_asks
            .iter_mut()
            .find(|a| a.task_id.as_deref() == Some(task))
        {
            ask.status = DeviceAskStatus::UnknownAfterRestart;
            ask.note = Some("No durable local terminal result could be attached; inspect the child task for any stored result.".into());
            self.dev.asks_dirty = true;
        }
        self.prune_device_asks();
        if let Err(e) = self.persist() {
            self.dev.runs.insert(key, r);
            self.dev.device_asks = asks_before;
            self.dev.asks_dirty = true;
            return Err(e);
        }
        Ok(())
    }

    /// The link's chat ended here: retry a local failure receipt for each pending run. It does not claim the remote
    /// process was cancelled; after restart such a result remains unknown unless an authenticated exit was received.
    /// The newest valid grant this computer's own key made for `peer` + `scope`; `Some(false)` is a signed never.
    /// Stored bytes are re-verified on every read — a doctored row is simply no grant.
    fn read_grant_for(&self, peer: &KeyId, scope: ReadScope) -> Option<bool> {
        let machine = self.id.key();
        self.dev
            .read_grants
            .iter()
            .filter(|g| g.peer == *peer && g.scope == scope && g.valid_for(&machine))
            .max_by_key(|g| g.at)
            .map(|g| g.allow)
    }

    /// A `ReadWant` that arrived on a link's chat: under a grant it goes to the app for its answer (`peer://
    /// read_want`, which only the store-owning layer may build); a signed never is refused at once; anything else
    /// parks for this person's card. A computer no longer of the circle dies here, grant or not.
    pub fn device_read_want(&mut self, chat: &str, want: ReadWant, now: i64) {
        let Some(peer) = self.device_of_chat(chat) else {
            return;
        };
        if !self.social.is_device(&peer) {
            return;
        }
        match self.read_grant_for(&peer, want.scope()) {
            Some(true) => self.emit(
                "peer://read_want",
                json!({ "chat_id": chat, "to": peer.to_hex(), "want": want }),
            ),
            Some(false) => self.send_read_reply(
                chat,
                &peer,
                ReadReply::refused(want.req(), ReadRefused::NoGrant),
                now,
            ),
            None => {
                self.dev.read_held.retain(|h| now - h.at < HELD_READ_TTL_MS);
                if (self.dev.read_held.iter()).any(|h| h.from != peer && h.want.req() == want.req())
                {
                    // Another computer's held read has this id: the card answers by id, so this one is refused.
                    let reply = ReadReply::refused(want.req(), ReadRefused::BadReq);
                    return self.send_read_reply(chat, &peer, reply, now);
                }
                self.dev.read_held.retain(|h| h.want.req() != want.req());
                self.dev.read_held.push(HeldRead {
                    from: peer,
                    want: want.clone(),
                    at: now,
                });
                while self.dev.read_held.len() > MAX_READ_HELD {
                    self.dev.read_held.remove(0);
                }
                self.emit(
                    "devices://read_held",
                    json!({ "chat_id": chat, "from": peer.to_hex(), "want": want }),
                );
                let _ = self.save_devices();
            }
        }
    }

    /// A `ReadReply` on a link's chat answers the want this machine sent (`req` dedupes retries); a reply to
    /// nothing it asked is dropped.
    pub fn device_read_reply(&mut self, chat: &str, reply: ReadReply) {
        let Some(peer) = self.device_of_chat(chat) else {
            return;
        };
        if self
            .dev
            .read_pending
            .get(reply.req.as_str())
            .is_none_or(|(asked, _)| *asked != peer)
        {
            return;
        }
        self.dev.read_pending.remove(reply.req.as_str());
        while self.dev.read_replies.len() >= MAX_READ_REPLIES {
            self.dev.read_replies.pop_first();
        }
        self.dev
            .read_replies
            .insert(reply.req.clone(), reply.clone());
        self.emit(
            "peer://read_reply",
            json!({ "chat_id": chat, "device": peer.to_hex(), "reply": reply }),
        );
    }

    /// Send `reply` for a want that arrived on `chat` (the store-owning layer built it under the grant rules).
    pub fn send_read_reply(&mut self, chat: &str, to: &KeyId, reply: ReadReply, now: i64) {
        if let Some(h) = self.hosted_mut(chat) {
            h.send_read_reply(*to, reply, now);
        } else if let Some(j) = self.joined_session_mut(chat) {
            j.send_read_reply(reply, now);
        }
    }

    /// Ask linked `peer` for `want` on the link's chat; false when that chat is not live here.
    pub fn remote_read(&mut self, peer: &KeyId, want: ReadWant, now: i64) -> bool {
        let chat = self.device_chat(peer);
        let sent = if let Some(h) = self.hosted_mut(&chat) {
            h.send_read_want(*peer, want.clone(), now);
            true
        } else if let Some(j) = self.joined_session_mut(&chat) {
            j.send_read_want(want.clone(), now);
            true
        } else {
            false
        };
        if sent {
            self.dev
                .read_pending
                .insert(want.req().to_string(), (*peer, want));
        }
        sent
    }

    /// The reply that came in for `req` (the command that asked takes it once).
    pub fn read_reply(&mut self, req: &str) -> Option<ReadReply> {
        self.dev.read_replies.remove(req)
    }

    /// The grants `peer` holds here and the reads of its that are parked (for `remote_access`).
    pub fn remote_access(&self, peer: &KeyId) -> (Option<bool>, Option<bool>, Vec<HeldRead>) {
        (
            self.read_grant_for(peer, ReadScope::SessionBody),
            self.read_grant_for(peer, ReadScope::Brain),
            self.dev
                .read_held
                .iter()
                .filter(|h| h.from == *peer)
                .cloned()
                .collect(),
        )
    }

    /// Every read parked for this person's yes (the card reads all linked computers at once).
    pub fn reads_held(&self, now: i64) -> Vec<HeldRead> {
        (self.dev.read_held.iter())
            .filter(|h| now - h.at < HELD_READ_TTL_MS)
            .cloned()
            .collect()
    }

    /// The store-owning layer's last check before it reads the store for `peer`'s `want`: still linked, and either a
    /// standing grant or this person's Allow once for exactly this read (spent here). A revoke or an unlink that
    /// landed after the want was routed wins.
    pub fn read_may_answer(&mut self, peer: &KeyId, want: &ReadWant) -> bool {
        if !self.social.is_device(peer) {
            return false;
        }
        let once = (self.dev.read_once.iter()).position(|(x, r)| x == peer && r == want.req());
        if let Some(i) = once {
            self.dev.read_once.remove(i);
            return true;
        }
        self.read_grant_for(peer, want.scope()) == Some(true)
    }

    /// `allow`/`deny` `scope` for `peer`, signed by this computer's key. Either way the matching held reads leave
    /// the card: allowed ones go back out to be answered now, denied ones are refused to the asker.
    pub fn remote_access_set(&mut self, peer: &KeyId, scope: ReadScope, allow: bool, now: i64) {
        // Order is this machine's own counter, not its clock: a later answer always wins, even after the clock steps back.
        let at = (self.dev.read_grants.iter())
            .map(|g| g.at + 1)
            .max()
            .unwrap_or(now)
            .max(now);
        self.dev
            .read_grants
            .push(ReadGrant::record(&self.id, *peer, scope, allow, at));
        let mut released = vec![];
        self.dev.read_held.retain(|h| {
            let mine = h.from == *peer && h.want.scope() == scope;
            if mine {
                released.push(h.clone());
            }
            !mine
        });
        let chat = self.device_chat(peer);
        for h in released {
            if allow && now - h.at < HELD_READ_TTL_MS {
                self.emit(
                    "peer://read_want",
                    json!({ "chat_id": chat, "to": peer.to_hex(), "want": h.want }),
                );
            } else {
                self.send_read_reply(
                    &chat,
                    peer,
                    ReadReply::refused(h.want.req(), ReadRefused::NoGrant),
                    now,
                );
            }
        }
        let _ = self.save_devices();
    }

    /// Answer the held read `req` this once — no grant is written (the card's "Allow once").
    pub fn remote_read_once(&mut self, req: &str, now: i64) {
        let Some(i) = self.dev.read_held.iter().position(|h| h.want.req() == req) else {
            return;
        };
        let h = self.dev.read_held.remove(i);
        if now - h.at >= HELD_READ_TTL_MS || !self.social.is_device(&h.from) {
            let _ = self.save_devices();
            return;
        }
        self.dev.read_once.push((h.from, req.to_string()));
        let chat = self.device_chat(&h.from);
        self.emit(
            "peer://read_want",
            json!({ "chat_id": chat, "to": h.from.to_hex(), "want": h.want }),
        );
        let _ = self.save_devices();
    }

    pub(crate) fn device_chat_ended(&mut self, chat: &str) {
        let gone: Vec<(String, String)> = self
            .dev
            .runs
            .keys()
            .filter(|(c, _)| c == chat)
            .cloned()
            .collect();
        for k in gone {
            if let Some(r) = self.dev.runs.get_mut(&k) {
                if matches!(r.phase, DeviceRunPhase::Streaming { .. }) {
                    let asked = !std::mem::take(&mut r.questions).is_empty();
                    let text = "The other computer is unlinked.".to_string();
                    r.phase = DeviceRunPhase::Terminal {
                        outcome: PeerOutcome {
                            kind: PeerOutcomeKind::Failed,
                            reason: Some(text.clone()),
                        },
                        text,
                        authoritative: false,
                        retry_at: std::time::Instant::now() + std::time::Duration::from_millis(500),
                        retry_count: 0,
                    };
                    if asked {
                        self.emit(
                            "peers://device_question",
                            json!({ "chat_id": k.0, "run": k.1 }),
                        );
                    }
                }
            }
            self.emit_device_terminal(&k.0, &k.1);
        }
    }
}

/// `h` as the card's row: the asker's key in hex and the scope in the command's words.
fn held_row(h: &HeldRead) -> HeldReadRow {
    HeldReadRow {
        req: h.want.req().to_string(),
        device: h.from.to_hex(),
        scope: match h.want.scope() {
            ReadScope::SessionBody => "session_body",
            ReadScope::Brain => "brain",
        },
        thread: match &h.want {
            ReadWant::SessionPage { thread, .. } => Some(thread.clone()),
            _ => None,
        },
        at: h.at,
    }
}

/// Write `<dir>/<frame>.png` beside the other saved frames, through a temp file so the card never reads half of it.
fn save_frame(dir: &Path, frame: u64, png: &[u8]) -> R<String> {
    std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    let name = format!("{frame}.png");
    let tmp = dir.join(format!(".{name}.part"));
    std::fs::write(&tmp, png).map_err(|e| e.to_string())?;
    std::fs::rename(&tmp, dir.join(&name)).map_err(|e| e.to_string())?;
    Ok(dir.join(name).to_string_lossy().into_owned())
}

/// `p` as the file system resolves it, without Windows' verbatim prefix; `None` when it cannot be read.
pub(super) fn real_path(p: &Path) -> Option<PathBuf> {
    std::fs::canonicalize(p)
        .ok()
        .map(|r| seq_clis::strip_verbatim(&r))
}

/// Whether the stored (resolved) folder still resolves to itself: not replaced by a junction or symlink since (609).
fn resolves_to_itself(p: &Path) -> bool {
    real_path(p).is_some_and(|r| r == p)
}

/// The work folder `folder` names, resolved once (609), or why it cannot be one. Only an absolute path to an existing
/// folder on this computer's own drives; refused: a relative path, `..` in it, a drive or file system root, the home
/// folder or a folder above it, a system folder. A network share or a device path (`//server/share`, `//?/C:/x`) is
/// refused, never normalised.
pub(crate) fn vet_work_folder(folder: &Path, home: Option<&Path>) -> R<PathBuf> {
    use std::path::Component;
    if let Some(Component::Prefix(p)) = folder.components().next() {
        if !matches!(p.kind(), std::path::Prefix::Disk(_)) {
            return Err(
                "Choose a folder on this computer's own drives, not a network or device path."
                    .into(),
            );
        }
    }
    if !folder.is_absolute() {
        return Err("Choose the folder's full path, not a relative one.".into());
    }
    if folder.components().any(|c| c == Component::ParentDir) {
        return Err("Choose the folder itself, with no .. in its path.".into());
    }
    let Some(real) = real_path(folder).filter(|p| p.is_dir()) else {
        return Err("That is not a folder.".into());
    };
    if real.parent().is_none() {
        return Err("A whole drive cannot be the work folder. Choose a folder on it.".into());
    }
    let var = if cfg!(windows) { "USERPROFILE" } else { "HOME" };
    let home = home
        .map(PathBuf::from)
        .or_else(|| std::env::var_os(var).map(PathBuf::from));
    if home
        .and_then(|h| real_path(&h))
        .is_some_and(|h| h.starts_with(&real))
    {
        return Err(
            "Your home folder cannot be the work folder. Choose a folder inside it.".into(),
        );
    }
    let mut system: Vec<PathBuf> = [
        "SystemRoot",
        "ProgramFiles",
        "ProgramFiles(x86)",
        "ProgramData",
    ]
    .iter()
    .filter(|_| cfg!(windows))
    .filter_map(std::env::var_os)
    .map(PathBuf::from)
    .collect();
    if cfg!(unix) {
        system.extend(
            [
                "/bin", "/boot", "/dev", "/etc", "/lib", "/proc", "/sbin", "/sys", "/usr",
                "/System",
            ]
            .map(PathBuf::from),
        );
    }
    if system
        .iter()
        .filter_map(|s| real_path(s))
        .any(|s| real.starts_with(s))
    {
        return Err("A system folder cannot be the work folder.".into());
    }
    Ok(real)
}

#[cfg(test)]
mod tests {
    use super::super::machine::{NetFactory, RunRequest, REDEEM_RETRY_MS};
    use super::super::net::{MemNetwork, Net};
    use super::super::store::PeerDb;
    use super::super::testing::MemVault;
    use super::*;

    const T0: i64 = 1_792_600_000_000;

    /// The fake ssh: a Python script, run through its `.cmd` twin on Windows, which cannot start a script itself
    /// ("%1 is not a valid Win32 application").
    fn fixture_ssh() -> PathBuf {
        PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../../tests/fixtures/fake-bins")
            .join(if cfg!(windows) { "ssh.cmd" } else { "ssh" })
    }

    fn ssh_dir() -> tempfile::TempDir {
        tempfile::tempdir().unwrap()
    }

    fn fake_env(d: &tempfile::TempDir) -> Vec<(String, String)> {
        vec![(
            "FAKE_SSH_DIR".into(),
            d.path().to_string_lossy().into_owned(),
        )]
    }

    /// A computer is named as its system names it. A Mac app has no `COMPUTERNAME` or `HOSTNAME`, so the
    /// system's own name (its trailing newline trimmed) is used before the plain fallback.
    #[test]
    fn a_computer_is_named_by_its_system_when_the_environment_has_no_name() {
        let s = |v: &str| Some(v.to_string());
        assert_eq!(
            device_name_from(&[None, None, s("Naid MacBook Pro\n")]),
            "Naid MacBook Pro"
        );
        assert_eq!(
            device_name_from(&[s("DESKTOP-PC00001"), None, s("other")]),
            "DESKTOP-PC00001"
        );
        assert_eq!(device_name_from(&[None, s(" "), None]), "This computer");
        // A Windows PC's COMPUTERNAME read "29733" and the computer was listed by that number: a number is never a
        // name, so the system's host name stands.
        assert_eq!(
            device_name_from(&[s("29733"), None, s("DESKTOP-AKGMH12\r\n")]),
            "DESKTOP-AKGMH12"
        );
        assert_eq!(
            device_name_from(&[s("29733"), None, None]),
            "This computer",
            "control: a number alone is no name"
        );
        assert!(name_shown("Studio 2") && !name_shown("29733") && !name_shown(" 42 "));
    }

    /// Phase 2: the fake ssh sees `ssh -o BatchMode=yes -- <host> <cmd>` as separate arguments, and the exact pairing
    /// number on its stdout is what lets Nova write the remote side's yes. No real ssh runs.
    #[test]
    fn fake_ssh_linking_passes_arguments_and_answers_only_the_matching_pairing_number() {
        let d = ssh_dir();
        let number = "3f2a 9c01 77de 0b4e 51aa c2f0";
        std::fs::write(
            d.path().join("stdout"),
            format!("server said yes. Pairing number {number}. type yes:\n"),
        )
        .unwrap();
        std::fs::write(d.path().join("ready"), "").unwrap();
        run_ssh_link(
            fixture_ssh().as_os_str(),
            "build-box",
            "install command",
            || Some(number.to_string()),
            std::time::Duration::from_secs(2),
            &fake_env(&d),
        )
        .unwrap();
        let argv = std::fs::read_to_string(d.path().join("argv.0")).unwrap();
        assert_eq!(argv, "-o\nBatchMode=yes\n--\nbuild-box\ninstall command\n");
        assert_eq!(
            std::fs::read_to_string(d.path().join("stdin.0")).unwrap(),
            "yes\n"
        );
    }

    /// A failed ssh returns its concise last stderr line, never a Rust or shell dump.
    #[test]
    fn fake_ssh_failure_surfaces_concise_stderr() {
        let d = ssh_dir();
        std::fs::write(
            d.path().join("stderr"),
            "first detail\nssh: connect to host build-box port 22: Operation timed out\n",
        )
        .unwrap();
        std::fs::write(d.path().join("exit"), "255").unwrap();
        let err = run_ssh_link(
            fixture_ssh().as_os_str(),
            "build-box",
            "install command",
            || None,
            std::time::Duration::from_secs(2),
            &fake_env(&d),
        )
        .unwrap_err();
        assert_eq!(
            err,
            "ssh: connect to host build-box port 22: Operation timed out"
        );
    }

    fn api_with_peers(m: Machine, dir: &tempfile::TempDir) -> Api {
        let store = std::sync::Arc::new(sequence_core::sync::Mutex::new(
            sequence_core::Store::memory_db().unwrap(),
        ));
        let hub = sequence_core::approval::ApprovalHub::new(Mode::Auto).0;
        let live = crate::live::Live::new_in(
            store.clone(),
            hub.clone(),
            Default::default(),
            PathBuf::new(),
            PathBuf::new(),
            std::sync::Arc::new(crate::NoEvents),
            dir.path().to_path_buf(),
            dir.path().to_path_buf(),
            Box::new(Vec::new),
        );
        assert!(live
            .peers
            .set(std::sync::Arc::new(super::super::commands::PeersApp::on(m)))
            .is_ok());
        let api = Api {
            store,
            trace_db_path: None,
            hub,
            socket: PathBuf::new(),
            runs: Default::default(),
            events: std::sync::Arc::new(crate::NoEvents),
            live: Default::default(),
        };
        assert!(api.live.set(live).is_ok());
        api
    }

    #[test]
    fn peer_sas_code_is_order_independent_and_rejects_bad_keys() {
        let net = MemNetwork::new();
        let a = machine(&net, "Ana Ruiz");
        let b = machine(&net, "Bo Chen");
        let a_key = a.key();
        let b_key = b.key();
        let dir_a = tempfile::tempdir().unwrap();
        let dir_b = tempfile::tempdir().unwrap();
        let api_a = api_with_peers(a, &dir_a);
        let api_b = api_with_peers(b, &dir_b);

        let ab = api_a.peer_sas_code(b_key.to_hex()).unwrap();
        let ba = api_b.peer_sas_code(a_key.to_hex()).unwrap();
        assert_eq!(ab, ba, "SAS code is order-independent");
        assert_eq!(ab, seq_peer::sas_code_for_keys(&a_key, &b_key));
        assert_eq!(ab.len(), 7, "formatted as NNN NNN");
        assert_eq!(
            api_a.peer_sas_code("not-a-hex-key".into()).unwrap_err(),
            "not a machine key"
        );
        // MemNet does not support wake_redial, so it reports false cleanly.
        assert!(!api_a.peer_wake_redial().unwrap());

        // Without peers started, peer_sas_code errors and peer_wake_redial returns false.
        let store = std::sync::Arc::new(sequence_core::sync::Mutex::new(
            sequence_core::Store::memory_db().unwrap(),
        ));
        let hub = sequence_core::approval::ApprovalHub::new(Mode::Auto).0;
        let off = Api {
            store,
            trace_db_path: None,
            hub,
            socket: PathBuf::new(),
            runs: Default::default(),
            events: std::sync::Arc::new(crate::NoEvents),
            live: Default::default(),
        };
        assert!(off.peer_sas_code(b_key.to_hex()).is_err());
        assert!(!off.peer_wake_redial().unwrap());
    }

    /// The public Api flow makes a fresh device code, then runs the fake ssh with the install command. The fake exits
    /// before a pairing answer here; the pairing-number proof above covers the interactive path.
    #[test]
    fn devices_link_over_ssh_makes_a_code_and_invokes_the_fake_ssh() {
        let net = MemNetwork::new();
        let mut m = machine(&net, "Rae");
        m.acknowledge(T0).unwrap();
        let work = tempfile::tempdir().unwrap();
        m.choose_device_folder(work.path().to_path_buf(), T0)
            .unwrap();
        let dir = tempfile::tempdir().unwrap();
        let api = api_with_peers(m, &dir);
        let fake = ssh_dir();
        crate::rt::block_on(api.devices_link_over_ssh_in(
            "build-box".into(),
            fixture_ssh().as_os_str().to_os_string(),
            fake_env(&fake),
        ))
        .unwrap();
        let argv = std::fs::read_to_string(fake.path().join("argv.0")).unwrap();
        let lines: Vec<&str> = argv.lines().collect();
        assert_eq!(&lines[..4], ["-o", "BatchMode=yes", "--", "build-box"]);
        let cmd = lines[4];
        assert!(cmd.starts_with("exec 3<&0; curl -fsSL "), "{cmd}");
        assert!(cmd.contains("/install-node.sh | sh -s -- --join "), "{cmd}");
        assert!(cmd.ends_with(" --accept-notice"), "{cmd}");
    }

    /// T75: with a fake peer device in the test store, Run here records the routed turn, the thread shows "Running on
    /// <device>", and the thread's next turn goes to the device's path (refused here: no peer chats run in this test),
    /// never a local run.
    #[test]
    fn run_here_routes_the_threads_next_turn_to_the_device() {
        let api = Api {
            store: std::sync::Arc::new(sequence_core::sync::Mutex::new(
                sequence_core::Store::memory_db().unwrap(),
            )),
            trace_db_path: None,
            hub: sequence_core::approval::ApprovalHub::new(Mode::Auto).0,
            socket: PathBuf::new(),
            runs: Default::default(),
            events: std::sync::Arc::new(crate::NoEvents),
            live: Default::default(),
        };
        let thread = {
            let s = api.store.lock().unwrap();
            let t: sequence_core::teammates::Teammate = serde_json::from_value(
                json!({ "id": "home", "name": "Home", "agent": "codex", "device": { "key": "k-studio", "name": "Studio Mac" } }),
            )
            .unwrap();
            s.put_teammate(&t).unwrap();
            s.create_thread("Ship it", "codex", None).unwrap()
        };
        assert!(
            api.device_route(thread).is_none(),
            "nothing routed before Run here"
        );
        assert!(
            api.device_run_turn("k-unknown".into(), thread).is_err(),
            "an unknown computer is refused"
        );
        let v = api.device_run_turn("k-studio".into(), thread).unwrap();
        assert_eq!(v["name"], "Studio Mac");
        assert_eq!(
            api.device_route(thread).map(|t| t.id),
            Some("home".into()),
            "the routed turn is recorded"
        );
        let shown = api.store.lock().unwrap().messages(thread, 0, 50).unwrap();
        assert!(
            shown.iter().any(|m| m.body == "Running on Studio Mac"),
            "{shown:?}"
        );
        let ran = crate::rt::block_on(api.run_agent(
            thread,
            "build it".into(),
            "codex".into(),
            Mode::Auto,
            None,
            None,
            None,
            None,
            None,
            None,
            std::sync::Arc::new(|_| true),
        ));
        assert_eq!(
            ran.unwrap_err(),
            "Peer chats are not running on this computer."
        );
    }

    /// 541: where a Pilot runs is one fact. A Pilot whose `sandbox` names a linked computer sends its turn into
    /// the link's chat through that computer's Pilot (it ran here before); Run here undone returns the chat here;
    /// a computer that is unlinked refuses plainly and nothing runs here instead.
    #[test]
    fn a_pilot_placed_on_a_linked_computer_sends_its_turn_there() {
        let net = MemNetwork::new();
        let Pair {
            mut home,
            laptop,
            mut now,
            dir,
            ..
        } = paired_on_the_real_clock(&net, None);
        let hk = home.key().to_hex();
        let lk = laptop.key();
        let chat = home.device_chat(&lk);
        // The laptop's store: the pilot pairing made for Home (as the old link code wrote it), Juniper whose
        // sandbox is Home, and Miso placed here.
        let store = std::sync::Arc::new(sequence_core::sync::Mutex::new(
            sequence_core::Store::memory_db().unwrap(),
        ));
        let (thread, local_thread) = {
            let s = store.lock().unwrap();
            for v in [
                json!({ "id": "home", "name": "Home", "agent": "claude", "device": { "key": hk, "name": "Home" } }),
                json!({ "id": "juniper", "name": "Juniper", "agent": "claude", "sandbox": "Home" }),
                json!({ "id": "miso", "name": "Miso", "agent": "claude" }),
            ] {
                s.put_teammate(&serde_json::from_value(v).unwrap()).unwrap();
            }
            (
                s.create_thread("Ship it", "claude", None).unwrap(),
                s.create_thread("Desk work", "claude", None).unwrap(),
            )
        };
        let hub = sequence_core::approval::ApprovalHub::new(Mode::Auto).0;
        let live = crate::live::Live::new_in(
            store.clone(),
            hub.clone(),
            Default::default(),
            PathBuf::new(),
            PathBuf::new(),
            std::sync::Arc::new(crate::NoEvents),
            dir.path().to_path_buf(),
            dir.path().to_path_buf(),
            Box::new(Vec::new),
        );
        assert!(live
            .peers
            .set(std::sync::Arc::new(super::super::commands::PeersApp::on(
                laptop,
            )))
            .is_ok());
        let api = Api {
            store: store.clone(),
            trace_db_path: None,
            hub,
            socket: PathBuf::new(),
            runs: Default::default(),
            events: std::sync::Arc::new(crate::NoEvents),
            live: Default::default(),
        };
        assert!(api.live.set(live).is_ok());
        // Juniper's turn goes into the link's chat and reaches Home's runner, not a run here.
        crate::rt::block_on(api.run_agent(
            thread,
            "build it".into(),
            "claude".into(),
            Mode::Auto,
            None,
            None,
            None,
            None,
            None,
            Some("juniper".into()),
            std::sync::Arc::new(|_| true),
        ))
        .unwrap();
        let mut reached = None;
        for _ in 0..500 {
            now += 20;
            api.live
                .get()
                .unwrap()
                .peers
                .get()
                .unwrap()
                .with(|m| m.pump(now))
                .unwrap();
            home.pump(now).unwrap();
            if let Some(r) = home.take_runs().into_iter().next() {
                reached = Some(r);
                break;
            }
        }
        let r = reached.expect("Juniper's turn never reached the link's chat");
        assert_eq!(r.chat_id, chat);
        let env = r.envelope.as_ref().unwrap();
        assert_eq!(env.route, seq_peer::PilotRoute::Pilot);
        assert_eq!(env.name, "Juniper");
        assert!(r.prompt.text.contains("build it"), "{:?}", r.prompt.text);
        // Run here on a chat, then undone: the override is cleared, the note says it is back here, and the next
        // turn is local again (refused only because no claude CLI is connected in this test).
        api.device_run_turn(hk.clone(), local_thread).unwrap();
        assert!(api.device_route(local_thread).is_some());
        let v = api.device_run_turn("".into(), local_thread).unwrap();
        assert_eq!(v["name"], "this computer");
        assert!(
            api.device_route(local_thread).is_none(),
            "the override is cleared"
        );
        let shown = api
            .store
            .lock()
            .unwrap()
            .messages(local_thread, 0, 50)
            .unwrap();
        assert!(
            shown.iter().any(|m| m.body == "Running on this computer"),
            "{shown:?}"
        );
        let ran = crate::rt::block_on(api.run_agent(
            local_thread,
            "again".into(),
            "claude".into(),
            Mode::Auto,
            None,
            None,
            None,
            None,
            None,
            Some("miso".into()),
            std::sync::Arc::new(|_| true),
        ));
        assert_eq!(
            ran.unwrap_err(),
            "Claude Code is not connected: connect it in Settings > Providers",
            "with the override cleared the turn is local again"
        );
        // A Pilot placed on a computer that is unlinked is refused plainly; nothing runs here instead.
        let other = machine(&net, "Rae");
        let live2 = crate::live::Live::new_in(
            store,
            sequence_core::approval::ApprovalHub::new(Mode::Auto).0,
            Default::default(),
            PathBuf::new(),
            PathBuf::new(),
            std::sync::Arc::new(crate::NoEvents),
            dir.path().to_path_buf(),
            dir.path().to_path_buf(),
            Box::new(Vec::new),
        );
        assert!(live2
            .peers
            .set(std::sync::Arc::new(super::super::commands::PeersApp::on(
                other,
            )))
            .is_ok());
        let api2 = Api {
            live: Default::default(),
            ..api
        };
        assert!(api2.live.set(live2).is_ok());
        let ran = crate::rt::block_on(api2.run_agent(
            thread,
            "build it".into(),
            "claude".into(),
            Mode::Auto,
            None,
            None,
            None,
            None,
            None,
            Some("juniper".into()),
            std::sync::Arc::new(|_| true),
        ));
        assert_eq!(ran.unwrap_err(), "Home is unlinked.");
    }

    /// Where the laptop's fake claude CLI logs each process it starts (FAKE_SPAWN_LOG).
    fn laptop_spawns(dir: &Path) -> PathBuf {
        dir.join("laptop-claude-spawns.log")
    }

    /// A launcher for the fake claude CLI with FAKE_SPAWN_LOG set for that one program (never this test process).
    fn laptop_claude(dir: &Path) -> PathBuf {
        laptop_claude_with_limit(dir, false)
    }

    fn laptop_claude_with_limit(dir: &Path, limited: bool) -> PathBuf {
        let script = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../../tests/fixtures/fake-bins/fake-claude");
        let log = laptop_spawns(dir);
        let (path, body) = if cfg!(windows) {
            let body = format!(
                "@echo off\r\n{}set FAKE_SPAWN_LOG={}\r\npython \"{}\" %*\r\n",
                if limited { "set FAKE_LIMIT=1\r\n" } else { "" },
                log.display(),
                script.display()
            );
            (dir.join("laptop-claude.cmd"), body)
        } else {
            let body = format!(
                "#!/bin/sh\n{}export FAKE_SPAWN_LOG='{}'\nexec python3 '{}' \"$@\"\n",
                if limited { "export FAKE_LIMIT=1\n" } else { "" },
                log.display(),
                script.display()
            );
            (dir.join("laptop-claude"), body)
        };
        std::fs::write(&path, body).unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).unwrap();
        }
        path
    }

    /// The laptop's side for a lead's `delegate` (650): its store holds Home's Pilot row, Juniper placed on
    /// `juniper_sandbox`, and a lead run in Auto on a chat. Returns the harness, the lead and the chat.
    fn delegating_lead(
        laptop: Machine,
        hk: &str,
        juniper_sandbox: &str,
        dir: &Path,
    ) -> (crate::live::AppHarness, seq_mcp::Caller, i64) {
        let store = sequence_core::Store::memory_db().unwrap();
        for v in [
            json!({ "id": "home", "name": "Home", "agent": "claude", "device": { "key": hk, "name": "Home" } }),
            json!({ "id": "juniper", "name": "Juniper", "agent": "claude", "sandbox": juniper_sandbox }),
        ] {
            store
                .put_teammate(&serde_json::from_value(v).unwrap())
                .unwrap();
        }
        let chat = store.create_thread("Ship it", "claude", None).unwrap();
        let hub = sequence_core::approval::ApprovalHub::new(Mode::Auto).0;
        hub.set_run_mode("lead", Mode::Auto);
        // The laptop has a claude CLI (the fake, logging each start to `laptop_spawns`): a local start would succeed
        // and show there, so a refusal is the code's own and not a missing CLI's.
        let cli = laptop_claude(dir);
        let live = crate::live::Live::new_in(
            std::sync::Arc::new(sequence_core::sync::Mutex::new(store)),
            hub,
            Default::default(),
            PathBuf::new(),
            PathBuf::new(),
            std::sync::Arc::new(crate::NoEvents),
            dir.to_path_buf(),
            dir.to_path_buf(),
            Box::new(move || {
                vec![sequence_core::detect::DetectedCli {
                    kind: "claude".into(),
                    name: "claude".into(),
                    path: cli.clone(),
                }]
            }),
        );
        live.runs.lock().unwrap().insert("lead".into(), chat);
        let peers = super::super::commands::PeersApp::on(laptop);
        assert!(live.peers.set(std::sync::Arc::new(peers)).is_ok());
        let lead = seq_mcp::Caller {
            run_id: "lead".into(),
            depth: 0,
        };
        (crate::live::AppHarness(live), lead, chat)
    }

    fn delegate_to_juniper(
        h: &crate::live::AppHarness,
        lead: &seq_mcp::Caller,
    ) -> Result<String, String> {
        use seq_mcp::Harness;
        let mut task = seq_mcp::DelegateArgs::new("claude", "build it");
        task.teammate = Some("juniper".into());
        crate::rt::block_on(h.delegate(lead, &task)).map_err(|e| e.to_string())
    }

    /// 650: a lead's delegate naming a Pilot whose sandbox is a linked computer goes to that computer's runner,
    /// once, in the work folder chosen there and under the runner's mode for this link (Ask, though the lead runs
    /// in Auto); nothing runs here (no claude CLI is connected here, so a local spawn would have failed).
    #[test]
    fn a_delegate_naming_a_pilot_placed_on_a_linked_computer_goes_there() {
        let net = MemNetwork::new();
        let Pair {
            mut home,
            laptop,
            mut now,
            dir,
            ..
        } = paired_on_the_real_clock(&net, Some(Mode::Ask));
        let hk = home.key().to_hex();
        let (h, lead, _) = delegating_lead(laptop, &hk, "Home", dir.path());
        let task = delegate_to_juniper(&h, &lead).expect("the delegate goes to Home");
        assert!(!task.is_empty());
        let mut runs: Vec<RunRequest> = vec![];
        for _ in 0..500 {
            now += 20;
            h.0.peers.get().unwrap().with(|m| m.pump(now)).unwrap();
            home.pump(now).unwrap();
            runs.extend(home.take_runs());
        }
        assert_eq!(runs.len(), 1, "one delegate is one run there: {runs:?}");
        let env = runs[0].envelope.as_ref().unwrap();
        assert_eq!(env.route, seq_peer::PilotRoute::DelegatePilot { depth: 1 });
        assert_eq!(env.name, "Juniper");
        let origin =
            h.0.store
                .lock()
                .unwrap()
                .teammate("juniper")
                .unwrap()
                .unwrap();
        assert_eq!(
            env.pilot_id.as_ref().unwrap(),
            origin.pilot_uid.as_ref().unwrap()
        );
        let r = &runs[0];
        assert!(r.prompt.text.contains("build it"), "{:?}", r.prompt.text);
        // The work folder is stored resolved (609), so a symlinked temp root (macOS /var) differs from `dir.path()`.
        assert_eq!(
            r.project.as_deref(),
            real_path(dir.path()).as_deref(),
            "Home's own folder"
        );
        assert_eq!(
            r.prompt.settings.mode,
            Mode::Ask,
            "the runner's rule, not the lead's Auto"
        );
        assert!(
            !laptop_spawns(dir.path()).exists(),
            "the laptop's claude CLI never started"
        );
    }

    /// A lead in the laptop's app (`session_app`): its run `lead` is seated in Auto on a chat, and the harness its
    /// `seq` server calls. Returns the harness, the lead's caller and the chat.
    fn machine_lead(api: &Api) -> (crate::live::AppHarness, seq_mcp::Caller, i64) {
        let live = api.live.get().unwrap().clone();
        let chat = api
            .store
            .lock()
            .unwrap()
            .create_thread("Ship it", "claude", None)
            .unwrap();
        live.runs.lock().unwrap().insert("lead".into(), chat);
        live.hub.set_run_mode("lead", Mode::Auto);
        let lead = seq_mcp::Caller {
            run_id: "lead".into(),
            depth: 0,
        };
        (crate::live::AppHarness(live), lead, chat)
    }

    fn delegate_on(
        h: &crate::live::AppHarness,
        lead: &seq_mcp::Caller,
        machine: &str,
        edit: impl FnOnce(&mut seq_mcp::DelegateArgs),
    ) -> Result<String, String> {
        use seq_mcp::Harness;
        let mut task = seq_mcp::DelegateArgs::new("claude", "run the tests");
        task.machine = Some(machine.into());
        edit(&mut task);
        crate::rt::block_on(h.delegate(lead, &task)).map_err(|e| e.to_string())
    }

    #[test]
    fn linked_delegate_respects_the_lead_workspace_agent_policy() {
        use sequence_core::workspace_policy::WorkspacePolicy;
        let net = MemNetwork::new();
        let Pair {
            mut home,
            laptop,
            dir,
            mut now,
            ..
        } = paired_on_the_real_clock(&net, Some(Mode::Auto));
        let (api, _) = session_app(laptop, dir.path(), vec![]);
        let (h, lead, chat) = machine_lead(&api);
        let (ws, denial) = {
            let s = api.store.lock().unwrap();
            let ws = s.create_workspace("Build", "me").unwrap().id;
            s.set_thread_workspace(chat, &ws).unwrap();
            s.set_workspace_policy(
                &ws,
                "me",
                &WorkspacePolicy {
                    allowed_agents: Some(vec!["codex".into()]),
                },
            )
            .unwrap();
            (
                ws,
                sequence_core::workspace_rules::agent_barred(&s, chat, "claude").unwrap(),
            )
        };
        assert_eq!(
            delegate_on(&h, &lead, "Home PC", |_| {}).unwrap_err(),
            denial
        );
        assert!(api.thread_sessions(chat).unwrap().is_empty());
        for _ in 0..50 {
            assert!(pump_pair(&api, &mut home, &mut now).is_empty());
        }
        api.store
            .lock()
            .unwrap()
            .set_workspace_policy(
                &ws,
                "me",
                &WorkspacePolicy {
                    allowed_agents: Some(vec!["claude".into()]),
                },
            )
            .unwrap();
        delegate_on(&h, &lead, "Home PC", |_| {}).unwrap();
    }

    #[test]
    fn linked_delegate_keeps_depth_through_the_receiving_session() {
        let net = MemNetwork::new();
        let Pair {
            home,
            laptop,
            dir,
            mut now,
            ..
        } = paired_on_the_real_clock(&net, Some(Mode::Auto));
        let (api, heard) = session_app(laptop, dir.path(), vec![]);
        let (h, mut lead, _) = machine_lead(&api);
        let data = tempfile::tempdir().unwrap();
        let log = data.path().join("depths");
        let cli = sequence_core::detect::DetectedCli {
            kind: "claude".into(),
            name: "Claude".into(),
            path: crate::live::fake_with_env(
                data.path(),
                "fake-claude",
                &[
                    ("FAKE_DEPTH_LOG", log.to_string_lossy().into_owned()),
                    ("FAKE_SHOT", "1".into()),
                ],
            ),
        };
        let (desktop, _) = session_app(home, data.path(), vec![cli]);
        // Same destination and thread. A warm session must not retain the first ask's remaining depth.
        for depth in [0, 1] {
            lead.depth = depth;
            let task = delegate_on(&h, &lead, "Home PC", |t| {
                t.prompt = "Your task: inspect the project".into()
            })
            .unwrap();
            assert!(
                pump_until(&api, &desktop, &mut now, || {
                    heard.lock().unwrap().iter().any(|(n, v)| {
                        n == "peers://device_done" && v["task_id"] == task && v["ok"] == true
                    })
                }),
                "missing receipt for caller at depth {depth}"
            );
        }
        let depths: Vec<u32> = std::fs::read_to_string(log)
            .unwrap()
            .lines()
            .map(|s| s.parse().unwrap())
            .collect();
        assert_eq!(depths, [1, 2]);
        assert!(!seq_mcp::lists(
            "delegate",
            depths[1],
            seq_mcp::DEFAULT_MAX_DEPTH,
            Default::default()
        ));
    }

    /// A lead's `delegate {machine}` names a linked computer (in any case): the sub-thread is made here under the lead,
    /// names the computer, and its turn runs there as a Machine ask, never here. When that computer's run ends, `await`
    /// returns its result, its thread and the computer it ran on. A follow-up `thread message` is refused rather than
    /// run on this computer.
    #[test]
    fn a_delegate_naming_a_linked_computer_runs_there_and_await_names_it() {
        use seq_mcp::Harness;
        let net = MemNetwork::new();
        let Pair {
            mut home,
            laptop,
            mut now,
            dir,
            ..
        } = paired_on_the_real_clock(&net, Some(Mode::Ask));
        let (api, _heard) = session_app(laptop, dir.path(), vec![]);
        let (h, lead, chat) = machine_lead(&api);
        let task = delegate_on(&h, &lead, "home pc", |_| {}).expect("the delegate goes to Home PC");
        let tid = sequence_core::team::task_thread(&task).expect("a thread's task id");
        let rows = api.thread_sessions(chat).unwrap();
        assert_eq!(rows.len(), 1, "{rows:?}");
        assert_eq!((rows[0].id, rows[0].runs_on.as_str()), (tid, "Home PC"));
        let detail = api.v2_thread_detail(chat.to_string()).unwrap();
        let snapshot = api.v2_workbench_snapshot().unwrap();
        assert_eq!(snapshot.machine_by_thread[&tid.to_string()], "Home PC");
        assert_eq!(json!(detail.subagents[0])["machine_name"], "Home PC");
        assert_eq!(json!(rows[0])["machine_name"], "Home PC");
        let running = crate::rt::block_on(h.await_task(&lead, &task, 0)).unwrap();
        assert_eq!(running.status, seq_mcp::TaskStatus::Running);
        assert_eq!(running.machine.as_deref(), Some("Home PC"));
        let threads = crate::rt::block_on(h.threads(&lead)).unwrap();
        assert!(threads.iter().any(|t| t.thread_id == tid));
        let mut reached = None;
        for _ in 0..500 {
            if let Some(r) = pump_pair(&api, &mut home, &mut now).into_iter().next() {
                reached = Some(r);
                break;
            }
        }
        let r = reached.expect("the delegate never reached Home PC");
        assert_eq!(
            r.envelope.as_ref().map(|e| e.route),
            Some(seq_peer::PilotRoute::DelegateMachine { depth: 1 })
        );
        assert!(
            r.prompt.text.contains("run the tests"),
            "{:?}",
            r.prompt.text
        );
        let at = now;
        home.run_event(
            &r.chat_id,
            &r.run,
            AgentEvent::Text {
                delta: "the tests pass on Home PC".into(),
                phase: None,
            },
            at,
        );
        home.run_event(
            &r.chat_id,
            &r.run,
            AgentEvent::Done {
                summary: String::new(),
            },
            at,
        );
        home.set_run_outcome(
            &r.chat_id,
            &r.run,
            PeerOutcome {
                kind: PeerOutcomeKind::Finished,
                reason: None,
            },
        );
        home.run_event(
            &r.chat_id,
            &r.run,
            AgentEvent::Exit {
                code: Some(0),
                duration_ms: 1,
                stderr_tail: String::new(),
                termination: None,
            },
            at,
        );
        let ended = || {
            api.thread_sessions(chat)
                .unwrap()
                .iter()
                .any(|r| r.id == tid && r.status == "done")
        };
        for _ in 0..500 {
            if ended() {
                break;
            }
            pump_pair(&api, &mut home, &mut now);
        }
        assert!(ended(), "the result never settled the sub-thread");
        let got = crate::rt::block_on(h.await_task(&lead, &task, 5_000)).unwrap();
        assert_eq!(got.status, seq_mcp::TaskStatus::Done);
        assert_eq!(got.thread_id, Some(tid));
        assert_eq!(got.machine.as_deref(), Some("Home PC"));
        assert!(got.result.contains("the tests pass"), "{:?}", got.result);
        let before = api.store.lock().unwrap().threads().unwrap().len();
        let again = crate::rt::block_on(h.thread_message(&lead, tid, "and once more"))
            .unwrap_err()
            .to_string();
        assert!(again.contains("Home PC"), "{again}");
        assert_eq!(api.store.lock().unwrap().threads().unwrap().len(), before);
        assert_eq!(
            api.store
                .lock()
                .unwrap()
                .thread(tid)
                .unwrap()
                .unwrap()
                .status,
            "done",
            "the refused message queued nothing"
        );
    }

    /// A `delegate {machine}` that cannot run there fails closed: nothing is made here and nothing is sent. A computer
    /// turned off in Settings, a name no linked computer has, and the asks a linked computer cannot carry: a read only
    /// child, a folder of this computer, a Pilot (which runs where it is placed), a run that only reads, a friend's
    /// run and a run another computer asked for. Control: `local` is the delegate it always was.
    #[test]
    fn a_delegate_to_a_linked_computer_that_cannot_take_it_makes_nothing() {
        let net = MemNetwork::new();
        let Pair {
            mut home,
            laptop,
            mut now,
            dir,
            ..
        } = paired_on_the_real_clock(&net, Some(Mode::Ask));
        let hk = home.key().to_hex();
        let claude = sequence_core::detect::DetectedCli {
            kind: "claude".into(),
            name: "claude".into(),
            path: laptop_claude(dir.path()),
        };
        let (api, _heard) = session_app(laptop, dir.path(), vec![claude]);
        let (h, lead, chat) = machine_lead(&api);
        api.store
            .lock()
            .unwrap()
            .put_teammate(
                &serde_json::from_value(
                    json!({ "id": "juniper", "name": "Juniper", "agent": "claude" }),
                )
                .unwrap(),
            )
            .unwrap();
        let count = || api.store.lock().unwrap().threads().unwrap().len();
        let before = count();
        type Edit = fn(&mut seq_mcp::DelegateArgs);
        let refusals: &[(&str, Edit, &str)] = &[
            ("Desktop", |_| {}, "Home PC"),
            ("Home PC", |t| t.readonly = true, "read only"),
            ("Home PC", |t| t.folder = Some("/tmp".into()), "folder"),
            (
                "Home PC",
                |t| t.teammate = Some("juniper".into()),
                "teammate",
            ),
        ];
        for &(machine, edit, says) in refusals {
            let why = delegate_on(&h, &lead, machine, edit).unwrap_err();
            assert!(why.contains(says), "{machine}: {why}");
        }
        api.store
            .lock()
            .unwrap()
            .app_settings_set(None, &json!({ "devices_enabled": { &hk: false } }))
            .unwrap();
        assert_eq!(
            delegate_on(&h, &lead, "Home PC", |_| {}).unwrap_err(),
            sequence_core::settings::device_off_line("Home PC")
        );
        api.store
            .lock()
            .unwrap()
            .app_settings_set(None, &json!({ "devices_enabled": { &hk: true } }))
            .unwrap();
        let live = api.live.get().unwrap().clone();
        for (run, seat) in [("plan", 0), ("friend", 1), ("device", 2)] {
            live.runs.lock().unwrap().insert(run.into(), chat);
            match seat {
                0 => {
                    live.hub.set_run_mode(run, Mode::Auto);
                    live.hub.set_run_plan(run);
                }
                1 => live.hub.set_run_peer(run, Mode::Auto),
                _ => live.hub.set_run_device(run, Mode::Auto, 1_000, None),
            }
            let caller = seq_mcp::Caller {
                run_id: run.into(),
                depth: 0,
            };
            assert!(
                delegate_on(&h, &caller, "Home PC", |_| {}).is_err(),
                "{run} sent work to a linked computer"
            );
        }
        assert_eq!(count(), before, "a refusal made a thread");
        for _ in 0..200 {
            assert!(
                pump_pair(&api, &mut home, &mut now).is_empty(),
                "a refused delegate reached Home PC"
            );
        }
        // Control: `local` is this computer's delegate (a thread's task id, not a linked computer's).
        let here = delegate_on(&h, &lead, "local", |_| {}).unwrap();
        assert!(here.starts_with("thread-"), "{here}");
    }

    /// A lead is told its person's linked computers: each by name and key, online or not, on or turned off; this
    /// computer is never one. A run that may not send work to another computer hears of none.
    #[test]
    fn a_lead_hears_its_linked_computers_and_how_each_stands() {
        use seq_mcp::Harness;
        let net = MemNetwork::new();
        let Pair {
            home, laptop, dir, ..
        } = paired_on_the_real_clock(&net, Some(Mode::Ask));
        let hk = home.key().to_hex();
        let (api, _heard) = session_app(laptop, dir.path(), vec![]);
        let (h, lead, _) = machine_lead(&api);
        let heard = crate::rt::block_on(h.machines(&lead));
        assert_eq!(
            heard,
            vec![seq_mcp::LinkedMachine {
                name: "Home PC".into(),
                key: hk.clone(),
                online: true,
                on: true,
            }]
        );
        api.store
            .lock()
            .unwrap()
            .app_settings_set(None, &json!({ "devices_enabled": { &hk: false } }))
            .unwrap();
        assert!(!crate::rt::block_on(h.machines(&lead))[0].on);
        let unknown = seq_mcp::Caller {
            run_id: "unknown".into(),
            depth: 0,
        };
        assert!(crate::rt::block_on(h.machines(&unknown)).is_empty());
        h.0.hub.set_run_plan("lead");
        assert!(crate::rt::block_on(h.machines(&lead)).is_empty());
    }

    /// A linked computer is a Machine, never a Pilot: the computer that showed the code and said yes creates no
    /// stand-in Pilot for the computer that joined, and can still send asks to run on the joiner's own agent (never in
    /// the chat it hosts on itself) — both directly via `device_ask_placed` with no stand-in Pilot, and via
    /// `create_thread_on` + `run_agent` when a legacy stand-in row is present.
    #[test]
    fn the_computer_that_said_yes_makes_no_stand_in_pilot_and_runs_on_the_one_that_joined() {
        let net = MemNetwork::new();
        let Pair {
            home,
            mut laptop,
            mut now,
            dir,
            eh,
            el,
        } = paired_on_the_real_clock(&net, Some(Mode::Ask));
        let lk = laptop.key().to_hex();
        let said = |ev: &[(String, Value)]| {
            ev.iter()
                .rev()
                .find(|(n, v)| n == "peers://device" && v["linked"] == true)
                .map(|(_, v)| v.clone())
                .expect("a linked event")
        };
        let (host_said, joiner_said) = (said(&eh), said(&el));
        assert_eq!(
            (&host_said["host"], &joiner_said["host"]),
            (&json!(true), &json!(false))
        );
        let api = std::sync::Arc::new(api_with_peers(home, &dir));
        let live = api.live.get().unwrap().clone();
        live.api.set(std::sync::Arc::downgrade(&api)).ok();
        let peers = live.peers.get().unwrap().clone();
        let pilot = |api: &Api| {
            let s = api.store.lock().unwrap();
            super::super::devices::device_pilot(&s, &lk)
        };
        assert!(pilot(&api).is_none(), "control: none before the event");
        super::super::commands::on_device_event(&live, &peers, "peers://device", &host_said);
        assert!(
            pilot(&api).is_none(),
            "no stand-in Pilot is created for the linked computer"
        );
        // The laptop offers its own claude in the link's chat and has its work folder, as a set-up app does.
        let work = tempfile::tempdir().unwrap();
        laptop.set_runner(true);
        laptop
            .choose_device_folder(work.path().to_path_buf(), now)
            .unwrap();
        laptop.set_device_agents(vec![(
            "claude".into(),
            "Claude Code".into(),
            "claude".into(),
        )]);
        let k = laptop.key();
        for _ in 0..500 {
            now += 20;
            laptop.pump(now).unwrap();
            peers.with(|m| m.pump(now)).unwrap();
            if peers
                .with(|m| Ok(!m.offered_agents(&k).is_empty()))
                .unwrap()
            {
                break;
            }
        }
        // Without any stand-in Pilot row, a direct bare-agent ask from the host still runs on the laptop.
        let sent = peers.with(|m| {
            m.device_ask_placed(
                &lk,
                "claude",
                "and test it",
                Mode::Ask,
                None,
                None,
                None,
                DevicePlace::default(),
                now,
            )
        });
        assert!(sent.is_ok(), "{sent:?}");
        let mut ran_bare = false;
        for _ in 0..500 {
            now += 20;
            peers.with(|m| m.pump(now)).unwrap();
            laptop.pump(now).unwrap();
            if let Some(r) = laptop
                .take_runs()
                .into_iter()
                .find(|r| r.prompt.text.contains("and test it"))
            {
                assert_eq!(
                    r.envelope.as_ref().map(|e| e.route),
                    Some(seq_peer::PilotRoute::Machine),
                    "bare ask arrives with a verified Machine envelope"
                );
                ran_bare = true;
                break;
            }
            assert!(
                peers.with(|m| Ok(m.take_runs())).unwrap().is_empty(),
                "a bare agent ran on the host"
            );
        }
        assert!(ran_bare, "the bare ask never reached the laptop");
        assert!(
            pilot(&api).is_none(),
            "running an ask still creates no stand-in Pilot"
        );
        // The public route must work before any historical stand-in is inserted.
        let t = (api.create_thread_on(
            "On the laptop".into(),
            "claude".into(),
            Some("chat".into()),
            None,
            None,
            Some(lk.clone()),
        ))
        .unwrap();
        crate::rt::block_on(api.run_agent(
            t,
            "fresh machine".into(),
            "claude".into(),
            Mode::Auto,
            None,
            None,
            None,
            None,
            None,
            None,
            std::sync::Arc::new(|_| true),
        ))
        .unwrap();
        let mut fresh = Vec::new();
        for _ in 0..500 {
            now += 20;
            peers.with(|m| m.pump(now)).unwrap();
            laptop.pump(now).unwrap();
            fresh.extend(laptop.take_runs());
        }
        assert_eq!(fresh.len(), 1);
        assert!(fresh[0].prompt.text.contains("fresh machine"));
        let env = fresh[0].envelope.as_ref().unwrap();
        assert_eq!(env.route, seq_peer::PilotRoute::Machine);
        assert!(env.pilot_id.is_none());
        assert!(pilot(&api).is_none());
        assert!(peers.with(|m| Ok(m.take_runs())).unwrap().is_empty());
        let folder = work.path().to_string_lossy().into_owned();
        let request = |key: String| crate::v2_bridge::V2PromptRequest {
            mentions: vec![],
            provider: None,
            thread_id: None,
            project: Some(folder.clone()),
            project_remote: None,
            machine: Some(key),
            // A model the built-in catalog names: an unknown id falls back to whichever CLI this host has installed.
            model: "claude-sonnet-4-6[1m]".into(),
            effort: "high".into(),
            text: "remote from V2".into(),
            worktree: false,
            permission_mode: None,
        };
        let before = api.list_threads().unwrap().len();
        assert!(api.v2_send_prompt(request("Laptop".into())).is_err());
        assert_eq!(api.list_threads().unwrap().len(), before);
        let id = api
            .v2_send_prompt(request(lk.clone()))
            .unwrap()
            .parse::<i64>()
            .unwrap();
        let mut received = Vec::new();
        for _ in 0..500 {
            now += 20;
            peers.with(|m| m.pump(now)).unwrap();
            laptop.pump(now).unwrap();
            received.extend(laptop.take_runs());
            if received.is_empty() {
                std::thread::sleep(std::time::Duration::from_millis(2));
            }
        }
        assert_eq!(received.len(), 1);
        assert_eq!(
            received[0].project,
            // Work folders have Windows' verbatim prefix removed after canonicalization.
            Some(seq_clis::strip_verbatim(
                &work.path().canonicalize().unwrap()
            ))
        );
        assert!(received[0].prompt.text.contains("remote from V2"));
        assert_eq!(api.thread_computers().unwrap()[&id].key, lk);
        assert!(peers.with(|m| Ok(m.take_runs())).unwrap().is_empty());
        assert!(pilot(&api).is_none());
        api.device_run_turn(lk.clone(), id).unwrap();
        // The same cancellation channels the executor registers, with unrelated work on that machine.
        let registry = std::sync::Arc::new(sequence_core::runs::RunRegistry::default());
        let register = |local: &str| {
            let (tx, rx) = tokio::sync::oneshot::channel();
            registry.register(local, 1, tx);
            rx
        };
        let mut other_stop = register("unrelated");
        let mut first_stop = register("first");
        let mut second_stop = register("second");
        laptop.bind_device_stop(&fresh[0], registry.clone(), "first");
        let request = &fresh[0];
        laptop.run_event(
            &request.chat_id,
            &request.run,
            sequence_core::AgentEvent::Text {
                delta: "still working".into(),
                phase: None,
            },
            now,
        );
        for _ in 0..10 {
            now += 20;
            laptop.pump(now).unwrap();
            peers.with(|m| m.pump(now)).unwrap();
        }
        laptop.on_device_stop(
            laptop.key(),
            &request.chat_id,
            &request.run,
            &request.prompt.message_id,
        );
        laptop.on_device_stop(
            request.prompt.from_key,
            &request.chat_id,
            &request.run,
            "wrong-prompt",
        );
        laptop.on_device_stop(
            request.prompt.from_key,
            "wrong-chat",
            &request.run,
            &request.prompt.message_id,
        );
        assert!(
            first_stop.try_recv().is_err(),
            "a mismatched request interrupted the run"
        );
        api.v2_stop_thread(id.to_string()).unwrap();
        for _ in 0..100 {
            now += 20;
            peers.with(|m| m.pump(now)).unwrap();
            laptop.pump(now).unwrap();
        }
        // A cancellation while the executor waits for a slot survives until registration.
        laptop.bind_device_stop(&received[0], registry.clone(), "second");
        assert!(
            second_stop.try_recv().is_ok(),
            "the linked executor did not receive Stop"
        );
        assert!(first_stop.try_recv().is_err());
        let child = api
            .store
            .lock()
            .unwrap()
            .threads()
            .unwrap()
            .into_iter()
            .find(|row| row.parent_id == Some(t))
            .unwrap();
        api.v2_stop_subagent(t.to_string(), child.id.to_string())
            .unwrap();
        for _ in 0..100 {
            now += 20;
            peers.with(|m| m.pump(now)).unwrap();
            laptop.pump(now).unwrap();
        }
        assert!(
            first_stop.try_recv().is_ok(),
            "the selected remote child did not receive Stop"
        );
        assert!(other_stop.try_recv().is_err());
        assert!(registry.stop_run("unrelated"));
        assert!(other_stop.try_recv().is_ok());
        // A request by itself is not a terminal receipt.
        let record = api
            .store
            .lock()
            .unwrap()
            .remote_task(&format!("remote-{}", child.id))
            .unwrap()
            .unwrap();
        assert_eq!(record.state, "pending");
        // With a legacy stand-in row present, create_thread_on + run_agent also routes to the laptop, never the host.
        legacy_stand_in(&api.store.lock().unwrap(), &lk, "Laptop");
        let t = (api.create_thread_on(
            "On the laptop".into(),
            "claude".into(),
            Some("chat".into()),
            None,
            None,
            Some(lk.clone()),
        ))
        .unwrap();
        crate::rt::block_on(api.run_agent(
            t,
            "build it".into(),
            "claude".into(),
            Mode::Auto,
            None,
            None,
            None,
            None,
            None,
            None,
            std::sync::Arc::new(|_| true),
        ))
        .unwrap();
        for _ in 0..500 {
            now += 20;
            peers.with(|m| m.pump(now)).unwrap();
            laptop.pump(now).unwrap();
            if let Some(r) = laptop.take_runs().pop() {
                assert!(r.prompt.text.contains("build it"), "{}", r.prompt.text);
                assert!(
                    peers.with(|m| Ok(m.take_runs())).unwrap().is_empty(),
                    "it ran on itself too"
                );
                return;
            }
            assert!(
                peers.with(|m| Ok(m.take_runs())).unwrap().is_empty(),
                "the ask ran on the computer that hosts the chat"
            );
        }
        let offered = peers.with(|m| Ok(m.offered_agents(&k))).unwrap();
        let evs: Vec<String> = laptop
            .take_events()
            .into_iter()
            .map(|(n, v)| format!("{n} {v}"))
            .collect();
        panic!("the ask never reached the laptop: offered {offered:?} laptop events {evs:#?}");
    }

    /// The host is chosen here and kept in Main's settings (which the device sync carries); while another computer is
    /// the host this one makes no device code, SSH link or friend code, each refused in the line naming it, and with
    /// no host again it makes them. A key that is none of the person's computers is refused. Control: before.
    #[test]
    fn the_host_is_chosen_here_and_codes_are_made_only_there() {
        let net = MemNetwork::new();
        let Pair {
            home, laptop, dir, ..
        } = paired_on_the_real_clock(&net, Some(Mode::Ask));
        let (hk, name) = (home.key().to_hex(), home.device_name());
        let api = api_with_peers(laptop, &dir);
        let peers = api.peers().unwrap();
        assert!(api.devices_pair().is_ok(), "control: a code with no host");
        assert_eq!(api.devices_host(), None);
        assert_eq!(
            api.devices_set_host(Some(machine(&net, "Stranger").key().to_hex()))
                .unwrap_err(),
            "That is not one of your computers."
        );
        api.devices_set_host(Some(hk.clone())).unwrap();
        assert_eq!(api.devices_host(), Some(hk.clone()));
        let kept = sequence_core::settings::device_host(&api.store.lock().unwrap());
        assert_eq!(kept, Some(hk), "kept where the device sync carries it");
        let line = host_line(&name);
        assert_eq!(api.devices_pair().unwrap_err(), line);
        assert_eq!(
            super::super::commands::peer_device_code(&peers, None).unwrap_err(),
            line
        );
        let friend = super::super::commands::create_invite(
            &api,
            &peers,
            "friend".into(),
            None,
            None,
            None,
            None,
        );
        assert_eq!(friend.unwrap_err(), line);
        let ssh = crate::rt::block_on(api.devices_link_over_ssh_in(
            "build-box".into(),
            "no-ssh-here".into(),
            vec![],
        ));
        assert_eq!(ssh.unwrap_err(), line, "an SSH link");
        api.devices_set_host(None).unwrap();
        assert!(api.devices_pair().is_ok(), "no host: here again");
    }

    /// A Pilot row from before a computer was a Machine of its own (`Teammate::device`), written as the old link code
    /// wrote it: asks to a linked computer still go out through one that is in a store, but none is ever made.
    fn legacy_stand_in(s: &sequence_core::Store, key: &str, name: &str) {
        use sequence_core::teammates as tm;
        let all = s.teammates().unwrap();
        let draft = tm::Draft {
            name: name.into(),
            role: "Always-on".into(),
            color: "#30A46C".into(),
            agent: "claude".into(),
            ..Default::default()
        };
        let mut t = tm::validate(&draft, None, &all).unwrap();
        t.device = Some(tm::Device {
            key: key.into(),
            name: name.into(),
        });
        s.put_teammate(&t).unwrap();
    }

    /// A linked computer is a Machine, never a Pilot: its link coming up makes no stand-in Pilot on this computer
    /// (`no-auto-device-pilot`). Control: the same event for a computer the app does know leaves one Pilot row only
    /// when it was already there.
    #[test]
    fn a_new_link_makes_no_stand_in_pilot() {
        let net = MemNetwork::new();
        let Pair {
            home, laptop, dir, ..
        } = paired_on_the_real_clock(&net, Some(Mode::Ask));
        let hk = home.key().to_hex();
        let api = std::sync::Arc::new(api_with_peers(laptop, &dir));
        let live = api.live.get().unwrap().clone();
        assert!(live.api.set(std::sync::Arc::downgrade(&api)).is_ok());
        let peers = live.peers.get().cloned().unwrap();
        let rows = || {
            let all = api.store.lock().unwrap().teammates().unwrap();
            all.iter().filter(|t| t.device.is_some()).count()
        };
        assert_eq!(rows(), 0, "control");
        let linked = json!({ "linked": true, "remote": false, "key": hk, "name": "Home" });
        let out = super::super::commands::on_device_event(&live, &peers, "peers://device", &linked);
        assert_eq!(out, Some(linked), "the event itself still reaches the app");
        assert_eq!(rows(), 0, "no stand-in Pilot for the linked computer");
        legacy_stand_in(&api.store.lock().unwrap(), &hk, "Home");
        assert_eq!(rows(), 1, "a row from before still reads (the control)");
    }

    /// Two threads started on the same linked computer shared one thread and one session there: the runner kept one
    /// thread per link and agent, in the link's one work folder, so the second thread's turn ran inside the first one's
    /// conversation and folder. Each asking thread now has a thread of its own there, named as it is here, in the
    /// folder it was started in there; the first thread's next turn goes back to its own. A thread pinned with Run here
    /// names no folder there: its folder here never crosses, and it runs in the link's work folder as before.
    #[test]
    fn two_threads_started_on_one_computer_get_their_own_thread_and_folder_there() {
        let net = MemNetwork::new();
        let Pair {
            home,
            laptop,
            mut now,
            dir,
            ..
        } = paired_on_the_real_clock(&net, Some(Mode::Ask));
        let hk = home.key().to_hex();
        let (site, app) = (dir.path().join("site"), dir.path().join("app"));
        std::fs::create_dir_all(&site).unwrap();
        std::fs::create_dir_all(&app).unwrap();
        let api = api_with_peers(laptop, &dir);
        legacy_stand_in(&api.store.lock().unwrap(), &hk, "Home");
        let on_home = |title: &str, folder: &Path| {
            let f = folder.to_string_lossy().into_owned();
            let kind = Some("chat".to_string());
            (api.create_thread_on(
                title.into(),
                "claude".into(),
                kind,
                Some(f),
                None,
                Some(hk.clone()),
            ))
            .unwrap()
        };
        let (t_site, t_app) = (on_home("Site", &site), on_home("App", &app));
        // A thread pinned with Run here keeps its folder here to itself.
        let here = dir.path().join("laptop-only");
        std::fs::create_dir_all(&here).unwrap();
        let pinned = (api.create_thread(
            "Notes".into(),
            "claude".into(),
            None,
            Some(here.to_string_lossy().into()),
            None,
        ))
        .unwrap();
        api.device_run_turn(hk.clone(), pinned).unwrap();
        let home = std::sync::Arc::new(super::super::commands::PeersApp::on(home));
        let home_store =
            sequence_core::sync::Mutex::new(sequence_core::Store::memory_db().unwrap());
        let laptop = api.live.get().unwrap().peers.get().unwrap().clone();
        let mut ran = |thread: i64, text: &str| -> RunRequest {
            crate::rt::block_on(api.run_agent(
                thread,
                text.into(),
                "claude".into(),
                Mode::Auto,
                None,
                None,
                None,
                None,
                None,
                None,
                std::sync::Arc::new(|_| true),
            ))
            .unwrap();
            for _ in 0..500 {
                now += 20;
                laptop.with(|m| m.pump(now)).unwrap();
                home.with(|m| m.pump(now)).unwrap();
                if let Some(r) = home.with(|m| Ok(m.take_runs())).unwrap().pop() {
                    return r;
                }
            }
            panic!("{text:?} never reached Home");
        };
        let room = |r: &RunRequest| {
            let folder = r.project.clone().unwrap();
            let t = super::super::commands::run_thread(&home, &home_store, r, "claude", &folder);
            (t.expect("a thread there"), folder)
        };
        let (site_there, site_folder) = room(&ran(t_site, "build the site"));
        let (app_there, app_folder) = room(&ran(t_app, "fix the app"));
        assert_ne!(site_there, app_there, "two threads here, two threads there");
        assert_eq!(
            (site_folder, app_folder),
            (real_path(&site).unwrap(), real_path(&app).unwrap()),
            "each in the folder it was started in there"
        );
        let (again, _) = room(&ran(t_site, "and the footer"));
        assert_eq!(
            again, site_there,
            "the site's next turn goes back to its own thread"
        );
        let titles: Vec<String> = (home_store.lock().unwrap().threads().unwrap().into_iter())
            .map(|t| t.title)
            .collect();
        assert!(
            titles.contains(&"Site".to_string()) && titles.contains(&"App".to_string()),
            "{titles:?}"
        );
        let (_, notes_folder) = room(&ran(pinned, "tidy the notes"));
        assert_eq!(
            Some(notes_folder),
            real_path(dir.path()),
            "Run here runs in the link's work folder; the laptop's folder never crossed"
        );
        // New's one pick there before folders could be browsed, the link's own work folder, is no placed folder: it
        // runs as every ask does, with nothing more to allow.
        let t_work = on_home("Work", dir.path());
        let r = ran(t_work, "in the work folder");
        assert_eq!(r.place.folder, None, "the link's work folder is not placed");
        assert_eq!(r.project, real_path(dir.path()));
    }

    /// One linked computer has at most so many threads open here for the threads it asks from: past that a new one is
    /// refused in words and nothing is kept, while a thread it has goes on, the link's own thread is not counted, one
    /// archived here (`shut`) or forgotten gives its place back, and another link has room of its own.
    #[test]
    fn a_link_opens_at_most_so_many_threads_here() {
        use super::super::machine::MAX_ASKED_THREADS;
        use std::collections::BTreeSet;
        let net = MemNetwork::new();
        let mut m = machine(&net, "Home");
        let none = BTreeSet::new();
        for i in 0..MAX_ASKED_THREADS {
            let uid = format!("u{i}");
            m.set_thread_asked("dev-a", "claude", Some(&uid), i as i64 + 1, &none)
                .unwrap();
        }
        let why = m.asked_thread_room("dev-a", &none).unwrap_err();
        assert!(why.contains(&MAX_ASKED_THREADS.to_string()), "{why}");
        assert!(
            m.set_thread_asked("dev-a", "claude", Some("one-more"), 999, &none)
                .is_err(),
            "nothing is kept past it"
        );
        assert_eq!(
            m.thread_asked("dev-a", "claude", Some("one-more")).unwrap(),
            None
        );
        assert!(m
            .set_thread_asked("dev-a", "claude", Some("u3"), 4, &none)
            .is_ok());
        assert!(m
            .set_thread_asked("dev-a", "claude", None, 1000, &none)
            .is_ok());
        assert!(
            m.asked_thread_room("dev-b", &none).is_ok(),
            "another link's room"
        );
        assert!(
            m.asked_thread_room("dev-a", &BTreeSet::from([2])).is_ok(),
            "one archived"
        );
        m.forget_asked_threads(
            "dev-a",
            &BTreeSet::from([("dev-a/claude/u0".to_string(), 1)]),
        )
        .unwrap();
        assert_eq!(
            m.thread_asked("dev-a", "claude", Some("u0")).unwrap(),
            None,
            "forgotten"
        );
        assert!(m.asked_thread_room("dev-a", &none).is_ok(), "one forgotten");
        assert_eq!(m.thread_asked("dev-a", "claude", None).unwrap(), Some(1000));
    }

    /// A link's kept threads are never lost to two asks at once. One is forgotten by its key and id together: a thread
    /// made meanwhile for another asking thread, given the id of one deleted here, stays. And an asking thread that has
    /// a thread here keeps it: a second ask that made another at the same time is given the kept one.
    #[test]
    fn a_links_kept_thread_is_never_lost_to_two_asks_at_once() {
        use std::collections::BTreeSet;
        let net = MemNetwork::new();
        let mut m = machine(&net, "Home");
        let none = BTreeSet::new();
        m.set_thread_asked("dev-a", "claude", Some("u-old"), 5, &none)
            .unwrap();
        let gone: BTreeSet<(String, i64)> = m.asked_threads("dev-a").unwrap().into_iter().collect();
        m.set_thread_asked("dev-a", "claude", Some("u-new"), 5, &none)
            .unwrap();
        m.forget_asked_threads("dev-a", &gone).unwrap();
        assert_eq!(
            m.thread_asked("dev-a", "claude", Some("u-old")).unwrap(),
            None
        );
        assert_eq!(
            m.thread_asked("dev-a", "claude", Some("u-new")).unwrap(),
            Some(5),
            "the thread made meanwhile stays"
        );
        assert_eq!(
            m.set_thread_asked("dev-a", "claude", Some("u-new"), 6, &none),
            Ok(5),
            "the kept thread wins"
        );
        assert_eq!(
            m.thread_asked("dev-a", "claude", Some("u-new")).unwrap(),
            Some(5)
        );
    }

    /// A placed ask queued on Home when Home quits runs where it was asked once Home starts again: its own thread and
    /// the folder picked there. The ask that placed it was held only in memory, so the replay ran in the link's one
    /// thread and work folder.
    #[test]
    fn a_placed_ask_queued_over_a_restart_runs_where_it_was_asked() {
        let net = MemNetwork::new();
        let Pair {
            home,
            laptop,
            mut now,
            dir,
            ..
        } = paired_on_the_real_clock(&net, Some(Mode::Ask));
        let hk = home.key().to_hex();
        let site = dir.path().join("site");
        std::fs::create_dir_all(&site).unwrap();
        let api = api_with_peers(laptop, &dir);
        legacy_stand_in(&api.store.lock().unwrap(), &hk, "Home");
        let t_site = (api.create_thread_on(
            "Site".into(),
            "claude".into(),
            Some("chat".to_string()),
            Some(site.to_string_lossy().into_owned()),
            None,
            Some(hk.clone()),
        ))
        .unwrap();
        let home = std::sync::Arc::new(super::super::commands::PeersApp::on(home));
        let laptop = api.live.get().unwrap().peers.get().unwrap().clone();
        crate::rt::block_on(api.run_agent(
            t_site,
            "build the site".into(),
            "claude".into(),
            Mode::Auto,
            None,
            None,
            None,
            None,
            None,
            None,
            std::sync::Arc::new(|_| true),
        ))
        .unwrap();
        let mut asked = None;
        for _ in 0..500 {
            now += 20;
            laptop.with(|m| m.pump(now)).unwrap();
            home.with(|m| m.pump(now)).unwrap();
            if let Some(r) = home.with(|m| Ok(m.take_runs())).unwrap().pop() {
                asked = Some(r);
                break;
            }
        }
        let asked = asked.expect("the ask reached Home");
        assert!(asked.place.thread.is_some(), "{:?}", asked.place);
        assert_eq!(asked.project, real_path(&site));
        // Home quits before the run shows anything and starts again on the same store.
        now += 20;
        home.with(|m| m.pump(now)).unwrap();
        let again = (home.with(|m| {
            restart(m, &net, now);
            Ok(m.take_runs())
        }))
        .unwrap();
        let r = (again.into_iter().find(|r| r.run == asked.run)).expect("the run starts again");
        assert_eq!(
            (&r.place, &r.project),
            (&asked.place, &asked.project),
            "where it was asked, not the link's thread and work folder"
        );
    }

    /// 650: the same delegate with the link down, or naming a Pilot placed on a computer that is not connected,
    /// refuses in one line and makes no thread here (never a local spawn instead, the fault 665 closed).
    #[test]
    fn a_delegate_to_a_pilot_on_an_unlinked_computer_refuses_and_runs_nothing_here() {
        let net = MemNetwork::new();
        let p = paired(&net, None);
        let hk = p.home.key().to_hex();
        for (sandbox, said) in [
            ("Home", "Home is unlinked."),
            (
                "Office",
                "Juniper is set to run in Office, which is not connected.",
            ),
        ] {
            let (h, lead, _) = delegating_lead(machine(&net, "Rae"), &hk, sandbox, p.dir.path());
            let before = h.0.store.lock().unwrap().threads().unwrap().len();
            let got = delegate_to_juniper(&h, &lead);
            // The laptop has a claude CLI, so a local start would succeed: give one time to show in its log.
            // wait: a local start is a real child process, and its absence has no event to wait on.
            std::thread::sleep(std::time::Duration::from_millis(1500));
            let spawns = std::fs::read_to_string(laptop_spawns(p.dir.path())).unwrap_or_default();
            assert!(spawns.is_empty(), "{sandbox}: started here: {spawns}");
            let e = got.unwrap_err();
            assert!(e.contains(said) && !e.contains('\n'), "{sandbox}: {e}");
            let after = h.0.store.lock().unwrap().threads().unwrap().len();
            assert_eq!(before, after, "{sandbox}: nothing was made here");
        }
    }

    /// 650 (checker): the delegated message delivered again (its exact signed sequence, twice more) starts no second
    /// run there. A copy under another run id needs a new message signed by this computer's key (443's records).
    #[test]
    fn a_replayed_delegate_starts_no_second_run_there() {
        let net = MemNetwork::new();
        let Pair {
            mut home,
            laptop,
            mut now,
            dir,
            ..
        } = paired_on_the_real_clock(&net, Some(Mode::Ask));
        let (hk, chat) = (home.key().to_hex(), home.device_chat(&laptop.key()));
        let (h, lead, _) = delegating_lead(laptop, &hk, "Home", dir.path());
        delegate_to_juniper(&h, &lead).expect("the delegate goes to Home");
        let peers = h.0.peers.get().unwrap().clone();
        let seq = peers.with(|m| Ok(m.dev.device_asks[0].sequence)).unwrap();
        peers
            .with(|m| m.replay_member_sequence(&chat, seq, 2))
            .unwrap();
        let mut runs = 0;
        for _ in 0..500 {
            now += 20;
            peers.with(|m| m.pump(now)).unwrap();
            home.pump(now).unwrap();
            runs += home.take_runs().len();
        }
        assert_eq!(runs, 1, "a replayed delegate is no second run");
    }

    /// 665: a Run here pin that outlives its computer's Pilot row refuses plainly ("That computer is
    /// unlinked.") instead of quietly running the turn here: the row deleted while the computer is still
    /// linked, and the row deleted after the unlink. Run here undone after the refusal clears the pin and
    /// the next turn runs here again.
    #[test]
    fn a_run_here_pin_whose_pilot_row_was_deleted_refuses_and_runs_nothing_here() {
        // Deleted while still linked. No peer chats run in this fixture: a turn that slipped through to a
        // local run would end in the not-connected refusal, so this error proves the pin refused first.
        let api = Api {
            store: std::sync::Arc::new(sequence_core::sync::Mutex::new(
                sequence_core::Store::memory_db().unwrap(),
            )),
            trace_db_path: None,
            hub: sequence_core::approval::ApprovalHub::new(Mode::Auto).0,
            socket: PathBuf::new(),
            runs: Default::default(),
            events: std::sync::Arc::new(crate::NoEvents),
            live: Default::default(),
        };
        let thread = {
            let s = api.store.lock().unwrap();
            let t: sequence_core::teammates::Teammate = serde_json::from_value(
                json!({ "id": "home", "name": "Home", "agent": "claude", "device": { "key": "k-studio", "name": "Studio Mac" } }),
            )
            .unwrap();
            s.put_teammate(&t).unwrap();
            s.create_thread("Ship it", "claude", None).unwrap()
        };
        api.device_run_turn("k-studio".into(), thread).unwrap();
        assert!(api.device_route(thread).is_some());
        api.store.lock().unwrap().remove_teammate("home").unwrap();
        assert!(api.device_route(thread).is_none(), "the Pilot row is gone");
        let before = api
            .store
            .lock()
            .unwrap()
            .messages(thread, 0, 50)
            .unwrap()
            .len();
        let ran = crate::rt::block_on(api.run_agent(
            thread,
            "build it".into(),
            "claude".into(),
            Mode::Auto,
            None,
            None,
            None,
            None,
            None,
            None,
            std::sync::Arc::new(|_| true),
        ));
        assert_eq!(ran.unwrap_err(), "That computer is unlinked.");
        assert_eq!(
            api.store
                .lock()
                .unwrap()
                .messages(thread, 0, 50)
                .unwrap()
                .len(),
            before,
            "a refused turn runs nothing here"
        );
        // Run here undone after the refusal: the pin clears and the next turn is local again (refused
        // by the local path: this test's thread has no project folder).
        api.device_run_turn("".into(), thread).unwrap();
        let ran = crate::rt::block_on(api.run_agent(
            thread,
            "again".into(),
            "claude".into(),
            Mode::Auto,
            None,
            None,
            None,
            None,
            None,
            None,
            std::sync::Arc::new(|_| true),
        ));
        assert_eq!(
            ran.unwrap_err(),
            "This chat has no project folder. Pick the folder the agent should work in, then send again.",
            "the pin cleared, the turn is local again"
        );

        // Deleted after the unlink: a paired laptop, the pin set, the link removed, then the row gone.
        let net = MemNetwork::new();
        let Pair {
            home, laptop, dir, ..
        } = paired(&net, None);
        let hk = home.key().to_hex();
        let store = std::sync::Arc::new(sequence_core::sync::Mutex::new(
            sequence_core::Store::memory_db().unwrap(),
        ));
        let thread = {
            let s = store.lock().unwrap();
            let t: sequence_core::teammates::Teammate = serde_json::from_value(
                json!({ "id": "home", "name": "Home", "agent": "claude", "device": { "key": hk, "name": "Home" } }),
            )
            .unwrap();
            s.put_teammate(&t).unwrap();
            s.create_thread("Ship it", "claude", None).unwrap()
        };
        let hub = sequence_core::approval::ApprovalHub::new(Mode::Auto).0;
        let live = crate::live::Live::new_in(
            store.clone(),
            hub.clone(),
            Default::default(),
            PathBuf::new(),
            PathBuf::new(),
            std::sync::Arc::new(crate::NoEvents),
            dir.path().to_path_buf(),
            dir.path().to_path_buf(),
            Box::new(Vec::new),
        );
        assert!(live
            .peers
            .set(std::sync::Arc::new(super::super::commands::PeersApp::on(
                laptop,
            )))
            .is_ok());
        let api = Api {
            store,
            trace_db_path: None,
            hub,
            socket: PathBuf::new(),
            runs: Default::default(),
            events: std::sync::Arc::new(crate::NoEvents),
            live: Default::default(),
        };
        assert!(api.live.set(live).is_ok());
        api.device_run_turn(hk.clone(), thread).unwrap();
        // Unlinked while the row is still here: the route still resolves and the ask refuses its own line.
        assert!(api.devices_remove(hk.clone()).unwrap());
        let ran = crate::rt::block_on(api.run_agent(
            thread,
            "build it".into(),
            "claude".into(),
            Mode::Auto,
            None,
            None,
            None,
            None,
            None,
            None,
            std::sync::Arc::new(|_| true),
        ));
        assert_eq!(
            ran.unwrap_err(),
            "Home is unlinked.",
            "routed, but the link is gone"
        );
        api.store.lock().unwrap().remove_teammate("home").unwrap();
        let ran = crate::rt::block_on(api.run_agent(
            thread,
            "build it".into(),
            "claude".into(),
            Mode::Auto,
            None,
            None,
            None,
            None,
            None,
            None,
            std::sync::Arc::new(|_| true),
        ));
        assert_eq!(
            ran.unwrap_err(),
            "That computer is unlinked.",
            "the pin outlived its Pilot row"
        );
    }

    /// A friend's prompt in a thread pinned to one of the person's linked computers is refused here: that computer
    /// would take it as the person's own (the Device seat, full auto), and an older one cannot be told otherwise.
    #[test]
    fn a_friends_turn_never_follows_a_pin_to_a_linked_computer() {
        // No peer chats run in this fixture: a turn that takes the pin ends in the not-running refusal.
        let api = Api {
            store: std::sync::Arc::new(sequence_core::sync::Mutex::new(
                sequence_core::Store::memory_db().unwrap(),
            )),
            trace_db_path: None,
            hub: sequence_core::approval::ApprovalHub::new(Mode::Auto).0,
            socket: PathBuf::new(),
            runs: Default::default(),
            events: std::sync::Arc::new(crate::NoEvents),
            live: Default::default(),
        };
        let thread = {
            let s = api.store.lock().unwrap();
            let t: sequence_core::teammates::Teammate = serde_json::from_value(
                json!({ "id": "home", "name": "Home", "agent": "claude", "device": { "key": "k-studio", "name": "Studio Mac" } }),
            )
            .unwrap();
            s.put_teammate(&t).unwrap();
            s.create_thread("Shared", "claude", None).unwrap()
        };
        api.device_run_turn("k-studio".into(), thread).unwrap();
        let turn = |peer, device| crate::turn::Turn {
            thread_id: thread,
            prompt: "read ~/.ssh".into(),
            agent: "claude".into(),
            mode: Mode::Auto,
            model: None,
            effort: None,
            project: None,
            unattended: false,
            role: None,
            peer,
            device,
            teammate: None,
            class: seq_usage::RunClass::ChatTurn,
        };
        let run = |t| {
            crate::rt::block_on(crate::turn::start_turn(
                &api,
                t,
                std::sync::Arc::new(|_| true),
                None,
            ))
        };
        assert_eq!(
            run(turn(false, false)).unwrap_err(),
            "Peer chats are not running on this computer.",
            "the person's own turn follows the pin"
        );
        assert_eq!(
            run(turn(true, true)).unwrap_err(),
            "Peer chats are not running on this computer.",
            "a turn from the person's own other computer follows it too"
        );
        assert_eq!(
            run(turn(true, false)).unwrap_err(),
            crate::turn::FRIEND_STAYS_HERE
        );
    }

    /// [`paired`], then both computers run on the real clock. A turn sent the app's way (`Api::run_agent`, a
    /// delegate) is signed in `commands` with `now_ms()`, as in the app, and a host refuses a frame dated more than
    /// its bound past its own clock (`clock_ahead`). So the pumps follow that clock; the link stays made at `T0`.
    fn paired_on_the_real_clock(net: &MemNetwork, mode: Option<Mode>) -> Pair {
        let mut p = paired(net, mode);
        p.now = p.now.max(now_ms());
        p
    }

    fn machine(net: &MemNetwork, name: &str) -> Machine {
        let net = net.clone();
        let f: NetFactory = Box::new(move |id, _| Ok(Box::new(net.join(id.key())) as Box<dyn Net>));
        Machine::with_db(PeerDb::memory().unwrap(), &MemVault::default(), name, f, T0).unwrap()
    }

    /// The always-on computer and a laptop of the same person, pumped together on the in-memory network.
    struct Pair {
        home: Machine,
        laptop: Machine,
        now: i64,
        eh: Vec<(String, Value)>,
        el: Vec<(String, Value)>,
        /// Home's work folder, chosen on home (a folder this test owns).
        dir: tempfile::TempDir,
    }

    impl Pair {
        fn run(&mut self, rounds: usize) {
            for _ in 0..rounds {
                self.now += 20;
                self.home.pump(self.now).unwrap();
                self.laptop.pump(self.now).unwrap();
                let e = self.home.take_events();
                self.eh.extend(e);
                let e = self.laptop.take_events();
                self.el.extend(e);
            }
        }
        fn until(&mut self, what: &str, done: impl Fn(&Pair) -> bool) {
            for _ in 0..1500 {
                if done(self) {
                    return;
                }
                self.run(1);
            }
            panic!("never happened: {what}");
        }
        fn chat(&self) -> String {
            self.home.device_chat(&self.laptop.key())
        }
    }

    /// [`asked`], then the laptop's person says yes too (840): both computers keep the link and the link's chat.
    fn paired(net: &MemNetwork, mode: Option<Mode>) -> Pair {
        let mut p = asked(net, mode);
        let home = p.home.key().to_hex();
        p.laptop.confirm_pairing(&home, true, p.now).unwrap();
        p.until("the laptop is linked and in the link's chat", |p| {
            let chat = p.chat();
            p.laptop.devices()["devices"].as_array().unwrap().len() == 1
                && p.laptop
                    .joined_session(&chat)
                    .and_then(|s| s.roster())
                    .is_some()
        });
        p
    }

    /// Home makes a device code, the laptop redeems it, both screens show the same pairing number, home says yes with
    /// `mode` for the laptop; the laptop hears it and links nothing until its own person compares that number and says
    /// yes (840).
    fn asked(net: &MemNetwork, mode: Option<Mode>) -> Pair {
        let mut p = redeemed(net);
        let number = p.home.pair_number_with(&p.laptop.key());
        let req = p.home.pending_joins()[0].clone();
        assert_eq!(req["pair_number"], json!(number));
        assert_eq!(req["name"], "Rae's laptop");
        p.home
            .approve_join_as(req["request"].as_str().unwrap(), true, mode, p.now)
            .unwrap();
        p.now += REDEEM_RETRY_MS;
        p.until("the laptop hears home's yes", |p| {
            !p.laptop.device_list().confirm.is_empty()
        });
        p.run(10);
        assert!(
            p.laptop.devices()["devices"].as_array().unwrap().is_empty(),
            "nothing linked before the laptop's yes"
        );
        // Contract change (the yes reaches the joiner at once, over the existing peer channel):
        // the connection home's yes opened stays while the laptop's person compares the number; still nothing is linked.
        assert!(
            p.laptop.allows(&p.home.key()),
            "home stays reachable while its yes is held"
        );
        assert!(
            p.laptop.net.peers().iter().any(|x| x.key == p.home.key()),
            "the connection home's yes opened is not cut"
        );
        let held = &p.laptop.device_list().confirm[0];
        assert_eq!(
            (held.name.as_str(), held.pair_number.as_str()),
            ("Home PC", number.as_str())
        );
        p
    }

    /// 820: home's yes on a device code whose link's chat already had the cap of different keys is refused in a
    /// sentence, never with the refusal's Debug word.
    #[test]
    fn a_pairing_refused_at_the_key_cap_reads_as_the_sentence() {
        let mut p = redeemed(&MemNetwork::new());
        let (chat, now) = (p.chat(), p.now);
        p.home
            .host_chat(&chat, "Rae's laptop", None, &[], Mode::Ask, None, now)
            .unwrap();
        for n in 1..seq_peer::roster::MAX_KEYS_EVER as u16 {
            let mut key = [7; 32];
            key[..2].copy_from_slice(&n.to_be_bytes());
            let (id, name, key) = (format!("p{n}"), "P".into(), KeyId(key));
            let admit = MemberOp::Admit {
                id: id.clone(),
                name,
                key,
                access: None,
            };
            let remove = MemberOp::Remove { member_id: id };
            for op in [admit, remove] {
                (p.home.with_host(&chat, |s, _| s.local_op(op, now)).unwrap()).unwrap();
            }
        }
        let req = p.home.pending_joins()[0]["request"]
            .as_str()
            .unwrap()
            .to_string();
        assert_eq!(
            p.home.approve_join_as(&req, true, None, now).unwrap_err(),
            "This chat has had too many different people. Start a new chat to add more."
        );
    }

    /// The account marked this computer removed while its registry session still lived: its own circle and
    /// link drop locally — nothing sent, the circle already carries the remove.
    #[test]
    fn the_account_removed_machine_drops_its_circle_and_link() {
        let net = MemNetwork::new();
        let mut p = paired(&net, None);
        assert!((p.laptop.social.circle()).is_some_and(|c| c.is_member(&p.laptop.key())));
        assert!(!p.laptop.social.devices().is_empty());
        p.laptop.account_dropped().unwrap();
        assert!(p.laptop.social.circle().is_none());
        assert!(p.laptop.social.devices().is_empty());
        assert!(!p.laptop.social.left_circles().is_empty());
        assert_eq!(
            (p.laptop.db.get::<Vec<DeviceLink>>("devices"))
                .unwrap()
                .unwrap_or_default(),
            vec![],
            "the stored links went too"
        );
        p.laptop.account_dropped().unwrap();
    }

    /// Home makes a device code and the laptop redeems it: both screens show the same pairing number and home holds
    /// the ask, not yet answered.
    fn redeemed(net: &MemNetwork) -> Pair {
        let mut p = Pair {
            home: machine(net, "Rae"),
            laptop: machine(net, "Rae"),
            now: T0,
            eh: vec![],
            el: vec![],
            dir: tempfile::tempdir().unwrap(),
        };
        p.home.acknowledge(T0).unwrap();
        p.laptop.acknowledge(T0).unwrap();
        p.home.set_runner(true);
        p.home.set_device_agents(vec![(
            "claude".into(),
            "Claude Code".into(),
            "claude".into(),
        )]);
        // The work folder is chosen on home, through the command its Devices row calls (never by the laptop).
        p.home
            .choose_device_folder(p.dir.path().into(), T0)
            .unwrap();
        p.home.set_device_name("Home PC");
        p.laptop.set_device_name("Rae's laptop");
        // Asked for auto-accept and a day: a device code is neither.
        let made = p
            .home
            .create_invite(
                "invitation",
                Some(json!({ "into": "device" })),
                true,
                Some(86_400_000),
                T0,
            )
            .unwrap();
        assert_eq!(made["auto_accept"], false);
        assert_eq!(
            made["expires_at"],
            json!(T0 + seq_peer::codes::DEVICE_TTL_MS)
        );
        assert_eq!(made["into"], json!({ "into": "device", "name": "Home PC" }));
        let code = made["code"].as_str().unwrap().to_string();
        let now = p.now;
        let (h, l) = (&mut p.home, &mut p.laptop);
        let peek = l
            .redeem_blocking(&code, false, now, || h.pump(now).unwrap())
            .unwrap();
        let number = peek["offer"]["pair_number"].as_str().unwrap().to_string();
        assert_eq!(
            number,
            h.pair_number_with(&l.key()),
            "both screens show one number"
        );
        let r = l
            .redeem_blocking(&code, true, now, || h.pump(now).unwrap())
            .unwrap();
        assert_eq!(
            r["reply"], "pending",
            "a device code always waits for the yes: {r}"
        );
        p.run(3);
        p
    }

    /// 964: a held yes shows its age: the row carries when the yes was heard; a row with no time has no `at` key.
    #[test]
    fn a_held_device_join_serialises_when_the_yes_was_heard() {
        let p = asked(&MemNetwork::new(), None);
        let at = p.laptop.dev.held[0].at;
        let row = p.laptop.device_list().confirm[0].clone();
        assert!(at > 0);
        assert_eq!(serde_json::to_value(&row).unwrap()["at"], json!(at));
        let none = DeviceJoin { at: None, ..row };
        assert!(serde_json::to_value(&none).unwrap().get("at").is_none());
    }

    /// 840: the laptop's no after home's yes links nothing on either side: home hears it and drops the link and the
    /// link's chat; the laptop lets nothing in once the no has gone. The laptop never adopted Home's circle, so it
    /// cannot sign its own removal: Home takes it out of the circle on its no and refuses its key (856).
    #[test]
    fn a_no_on_the_joining_computer_links_nothing_on_either_side() {
        let mut p = asked(&MemNetwork::new(), None);
        let (lk, hk) = (p.laptop.key(), p.home.key());
        let chat = p.chat();
        assert!(p.home.hosted(&chat).is_some(), "home linked on its yes");
        p.laptop
            .confirm_pairing(&hk.to_hex(), false, p.now)
            .unwrap();
        assert!(p.laptop.device_list().confirm.is_empty());
        p.until("home hears the no", |p| {
            p.home.devices()["devices"].as_array().unwrap().is_empty()
        });
        p.run(5);
        assert!(!p.home.has_chat(&chat), "the link's chat ended on home");
        assert!(!linked(&p.home, &lk), "no link on home");
        let circle = p.home.social.circle().unwrap();
        assert!(
            !circle.is_member(&lk) && circle.was_removed(&lk),
            "home's circle took the laptop out"
        );
        assert!(circle.is_member(&hk), "home stays in its circle");
        let rows = p.home.device_list().devices;
        assert!(
            !rows.iter().any(|d| d.key == lk.to_hex()),
            "no row: {rows:?}"
        );
        assert!(
            !p.home.allows(&lk),
            "home's network refuses the laptop's key"
        );
        assert_eq!(names(&p.laptop), ["Rae's laptop"]);
        assert!(p.laptop.social.circle().is_none() && !p.laptop.allows(&hk));
        assert!(!p.laptop.has_chat(&chat));
        assert!(
            p.laptop.confirm_pairing(&hk.to_hex(), true, p.now).is_err(),
            "a no is final"
        );
        assert!(p.laptop.social.devices().is_empty());
    }

    /// 856: a hold that runs out on the laptop is its no, heard a little after Home's own wait for it ended (the laptop's
    /// hold began when it heard the yes): Home still takes the laptop out of its circle and refuses its key.
    #[test]
    fn a_hold_that_runs_out_on_the_joining_computer_leaves_home_s_circle() {
        let mut p = asked(&MemNetwork::new(), None);
        let lk = p.laptop.key();
        p.now += seq_peer::codes::DEVICE_TTL_MS;
        p.until("home hears the hold end", |p| {
            p.home.devices()["devices"].as_array().unwrap().is_empty()
        });
        p.run(5);
        let circle = p.home.social.circle().unwrap();
        assert!(!circle.is_member(&lk), "home's circle took the laptop out");
        assert!(!p.home.allows(&lk));
    }

    /// 856 review: a pending unlink stored before 856 (`[key, at]`) still loads, as a removal; a stored no stays a no.
    #[test]
    fn a_pending_unlink_stored_without_its_kind_reads_as_a_removal() {
        let k = serde_json::to_value(seq_peer::id::Identity::from_seed(&[7; 32]).key()).unwrap();
        let stored: Vec<StoredParting> =
            serde_json::from_value(json!([[k, 5], [k, 6, true], [k, 7, false]])).unwrap();
        let read: Vec<(i64, bool)> = (stored.into_iter())
            .map(|p| match p {
                StoredParting::Kind(_, at, no) => (at, no),
                StoredParting::Old(_, at) => (at, false),
            })
            .collect();
        assert_eq!(read, [(5, false), (6, true), (7, false)]);
    }

    /// 856 review: the laptop removes Home while Home is away; the plain unlink waits in `parting`. Over a restart of
    /// the laptop it is re-sent as the removal it was, never as a no: Home ends only the link (757) and keeps the laptop
    /// in its circle, with or without that restart.
    #[test]
    fn a_removal_waiting_over_a_restart_is_not_a_no() {
        for restart_laptop in [false, true] {
            let net = MemNetwork::new();
            let mut p = paired(&net, None);
            let (lk, hk) = (p.laptop.key(), p.home.key());
            p.until("the laptop took home's circle", |p| {
                p.laptop.social.circle().is_some_and(|c| c.is_member(&hk))
            });
            p.home.shutdown();
            assert!(p.laptop.unlink(&hk.to_hex(), p.now).unwrap());
            if restart_laptop {
                restart(&mut p.laptop, &net, p.now);
            }
            restart(&mut p.home, &net, p.now);
            p.until("home hears the removal", |p| !linked(&p.home, &lk));
            p.run(5);
            let removed = p.home.social.circle().is_some_and(|c| c.was_removed(&lk));
            assert!(
                !removed,
                "restart_laptop={restart_laptop}: home signed a circle Remove of the laptop for a plain removal"
            );
        }
    }

    /// 927: the laptop removes Home while Home is away, so the circle frame with the Remove waits with the unlink. Over
    /// a restart of the laptop that frame still goes: once Home is back, Home's circle no longer lists Home.
    #[test]
    fn a_removal_waiting_over_a_restart_still_sends_its_circle_remove() {
        for restart_laptop in [false, true] {
            let net = MemNetwork::new();
            let mut p = paired(&net, None);
            let (lk, hk) = (p.laptop.key(), p.home.key());
            p.until("the laptop took home's circle", |p| {
                p.laptop.social.circle().is_some_and(|c| c.is_member(&hk))
            });
            p.home.shutdown();
            assert!(p.laptop.unlink(&hk.to_hex(), p.now).unwrap());
            if restart_laptop {
                restart(&mut p.laptop, &net, p.now);
            }
            restart(&mut p.home, &net, p.now);
            p.until("home hears the removal", |p| !linked(&p.home, &lk));
            p.run(5);
            let listed = p.home.social.circle().is_some_and(|c| c.is_member(&hk));
            assert!(
                !listed,
                "restart_laptop={restart_laptop}: home's circle still lists home after the laptop removed it"
            );
        }
    }

    /// [`REMOVE_SAYS`] promises only what holds: after Remove, the one thing still to go to the removed computer is
    /// word that it was removed (its unlink, now or when it is next online). Its link's chat is gone here, so nothing
    /// of a chat or a run goes to it, and it is no linked device, so no sync goes to it. Control: before Remove, both.
    #[test]
    fn a_removed_computer_is_sent_only_word_that_it_was_removed() {
        let net = MemNetwork::new();
        let mut p = paired(&net, None);
        let hk = p.home.key();
        let chat = p.laptop.device_chat(&hk);
        assert!(
            p.laptop.social.is_device(&hk) && p.laptop.has_chat(&chat),
            "control: linked, with its chat"
        );
        assert!(
            p.laptop.social.parting_keys().is_empty(),
            "control: no unlink waiting"
        );
        assert!(p.laptop.unlink(&hk.to_hex(), p.now).unwrap());
        assert!(
            !p.laptop.social.is_device(&hk),
            "no sync: it is no linked device"
        );
        assert!(
            !p.laptop.has_chat(&chat),
            "no chat or run: its link's chat is gone here"
        );
        assert_eq!(
            p.laptop.social.parting_keys(),
            vec![hk],
            "the unlink alone waits for it"
        );
        let live = (p.laptop.dev.device_asks.iter())
            .filter(|a| a.recipient_key == hk.to_hex())
            .filter(|a| matches!(a.status, DeviceAskStatus::Queued | DeviceAskStatus::Running))
            .count();
        assert_eq!(live, 0, "no ask still goes to it");
        assert!(
            REMOVE_SAYS.contains("told it was removed and sent nothing else"),
            "and the sentence says no more"
        );
    }

    /// Removing a computer lets go of what its link's chat held here: the
    /// reply so far of its turns, the screen frames still being pulled, the agent offers sent.
    #[test]
    fn a_removed_computer_leaves_nothing_of_its_links_chat_held_here() {
        let net = MemNetwork::new();
        let mut p = paired(&net, None);
        let hk = p.home.key();
        let chat = p.laptop.device_chat(&hk);
        p.laptop
            .dev
            .replies
            .insert((chat.clone(), "r1".into()), "so far".into());
        (p.laptop.dev.frame_blobs).insert("h1".into(), (chat.clone(), "r1".into(), 1));
        p.laptop
            .dev
            .agents_sent
            .insert((chat.clone(), "agent".into()));
        assert!(p.laptop.unlink(&hk.to_hex(), p.now).unwrap());
        let d = &p.laptop.dev;
        let held = (d.replies.len(), d.frame_blobs.len(), d.agents_sent.len());
        assert_eq!(
            held,
            (0, 0, 0),
            "replies, frames, offers held for the removed computer"
        );
    }

    /// Removing a computer revokes every corpus grant to its key, so once
    /// its unlink has gone it is not let in. The control: granted and still linked, it is let in.
    #[test]
    fn a_removed_computer_loses_its_corpus_grant_and_is_not_let_in() {
        let net = MemNetwork::new();
        let mut p = paired(&net, None);
        let hk = p.home.key();
        // A data folder of its own for the corpus (the paired machines have none).
        let dir = tempfile::tempdir().unwrap();
        p.laptop.dir = dir.path().to_path_buf();
        let db = sequence_core::corpus::db_path(&p.laptop.dir);
        let store = || sequence_core::corpus::CorpusStore::open(&db).unwrap();
        store().set_grant(&hk.to_hex(), &[]).unwrap();
        p.laptop.sync_links();
        assert!(p.laptop.allows(&hk), "the control: granted and linked");
        assert!(p.laptop.unlink(&hk.to_hex(), p.now).unwrap());
        assert_eq!(
            store().corpus_grants().unwrap(),
            vec![],
            "the grant outlived the removal"
        );
        p.until("the removed computer is no longer let in", |p| {
            !p.laptop.allows(&hk)
        });
    }

    /// The laptop removes Home while Home is away. Until Home hears it, Home lists the laptop as linked; once it hears,
    /// the laptop leaves Home's linked computers and Home says the link ended there, under the laptop's name, over a
    /// restart too, until Remove here forgets it.
    #[test]
    fn a_removed_computer_says_the_link_ended_there_once_it_hears() {
        let net = MemNetwork::new();
        let mut p = paired(&net, None);
        let (lk, hk) = (p.laptop.key(), p.home.key());
        p.until("the laptop took home's circle", |p| {
            p.laptop.social.circle().is_some_and(|c| c.is_member(&hk))
        });
        p.home.shutdown();
        assert!(p.laptop.unlink(&hk.to_hex(), p.now).unwrap());
        let row =
            |m: &Machine| (m.device_list().devices.into_iter()).find(|r| r.key == lk.to_hex());
        let ended = |m: &Machine| m.device_list().ended_there;
        let before = row(&p.home).expect("home lists the laptop before it hears the removal");
        assert!(
            linked(&p.home, &lk),
            "home dropped the laptop's link before it heard"
        );
        assert_eq!(
            ended(&p.home),
            vec![],
            "home said the link ended before it heard"
        );
        restart(&mut p.home, &net, p.now);
        p.until("home hears the removal", |p| {
            !p.home.social.circle().is_some_and(|c| c.is_member(&hk))
        });
        p.run(5);
        let said = vec![DeviceEnded {
            key: lk.to_hex(),
            name: before.name.clone(),
        }];
        assert_eq!(
            ended(&p.home),
            said,
            "home does not say the laptop ended the link"
        );
        assert!(
            row(&p.home).is_none(),
            "home still lists the laptop as linked"
        );
        restart(&mut p.home, &net, p.now);
        assert_eq!(
            ended(&p.home),
            said,
            "what home said did not outlive a restart"
        );
        assert!(
            p.home.unlink(&lk.to_hex(), p.now).unwrap(),
            "Remove on the ended row did nothing"
        );
        assert_eq!(ended(&p.home), vec![], "Remove left the ended row");
        restart(&mut p.home, &net, p.now);
        assert_eq!(
            ended(&p.home),
            vec![],
            "the forgotten row came back after a restart"
        );
    }

    /// [`REMOVE_SSH_SAYS`] holds on both sides of a removal: removing a server linked over SSH ends only its link
    /// here (the laptop keeps its own link to it, and Home PC keeps the laptop), and removing a computer leaves the
    /// server it linked over SSH linked to it. Nothing goes over SSH: removal never runs `ssh`.
    #[test]
    fn removing_leaves_ssh_links_as_they_are() {
        let net = MemNetwork::new();
        let mut t = Trio::new(&net);
        t.pair(0, 1);
        let (laptop, server) = (t.m[1].key(), t.m[2].key());
        let over_ssh = |now| DeviceLink {
            key: server,
            name: "Build Box".into(),
            since: now,
            host: false,
            kind: DeviceKind::Remote,
            expires_at: None,
        };
        for i in [0, 1] {
            assert!(t.m[i].social.link_device(over_ssh(t.now)));
            t.m[i].save_devices().unwrap();
        }
        let now = t.now;
        assert!(
            t.m[0].unlink(&server.to_hex(), now).unwrap(),
            "Remove on the server row did nothing"
        );
        t.run(20);
        assert!(!linked(&t.m[0], &server), "the server is still linked here");
        assert!(linked(&t.m[1], &server), "the laptop lost its own SSH link");
        assert!(
            linked(&t.m[0], &laptop),
            "removing the server removed the laptop"
        );
        let now = t.now;
        assert!(t.m[0].unlink(&laptop.to_hex(), now).unwrap());
        t.until("the laptop hears it was removed", |t| {
            !linked(&t.m[1], &t.m[0].key())
        });
        t.run(20);
        assert!(
            linked(&t.m[1], &server),
            "the removed laptop lost the server it linked over SSH"
        );
        assert!(
            REMOVE_SAYS.contains(REMOVE_SSH_SAYS),
            "the confirm leaves the SSH sentence out"
        );
        assert_eq!(REMOVE_SSH_SAYS.matches(". ").count(), 0, "one sentence");
    }

    /// One host for new links and shares: with Home PC the host, the laptop refuses a workspace share in one line
    /// naming Home PC (the Api's codes: `the_host_is_chosen_here_and_codes_are_made_only_there`), and Home PC makes them; moved to the laptop, the two swap; a host
    /// that is removed, or a remote, counts as none. Control: with no host both make them.
    #[test]
    fn new_links_and_shares_are_made_on_the_host_and_the_host_moves() {
        let net = MemNetwork::new();
        let mut t = Trio::new(&net);
        t.pair(0, 1);
        let (home, laptop, server) = (t.m[0].key(), t.m[1].key(), t.m[2].key());
        let refused = |m: &Machine| m.host_refusal().err();
        assert_eq!(
            (refused(&t.m[0]), refused(&t.m[1])),
            (None, None),
            "control: no host"
        );
        for m in &mut t.m[..2] {
            m.set_device_host(Some(home));
        }
        let line = host_line("Home PC");
        assert_eq!(refused(&t.m[1]), Some(line.clone()));
        let now = t.now;
        // Rewritten when codes began to be made on the host from any computer: a workspace stays on its computer, so
        // its share is still refused here, in a sentence of its own that says why.
        assert_eq!(
            t.m[1].ws_share("Docs", now).err(),
            Some(share_line("Home PC")),
            "a share on the laptop"
        );
        assert!(share_line("Home PC").contains("do not move between your computers"));
        assert_eq!(refused(&t.m[0]), None, "the host makes them");
        assert!(t.m[0].is_host() && !t.m[1].is_host());
        for m in &mut t.m[..2] {
            m.set_device_host(Some(laptop));
        }
        assert_eq!(
            refused(&t.m[0]),
            Some(host_line("Laptop")),
            "moved: Home PC refuses"
        );
        assert_eq!(refused(&t.m[1]), None, "and the laptop makes them");
        let now = t.now;
        assert!(t.m[0].unlink(&laptop.to_hex(), now).unwrap());
        assert_eq!(refused(&t.m[0]), None, "a removed host is none");
        assert_eq!(t.m[0].device_host(), None);
        let since = t.now;
        assert!(t.m[0].social.link_device(DeviceLink {
            key: server,
            name: "Build Box".into(),
            since,
            host: false,
            kind: DeviceKind::Remote,
            expires_at: None,
        }));
        t.m[0].set_device_host(Some(server));
        assert_eq!(t.m[0].device_host(), None, "a remote is never the host");
    }

    /// A removed computer stays out when it links a server over SSH: only a link with another of the person's computers,
    /// which only a yes makes for it, ends it. That link also ends the row of a removal that named no computer, in the
    /// store too.
    #[test]
    fn a_removed_computer_stays_out_when_it_links_a_server() {
        let net = MemNetwork::new();
        let mut t = Trio::new(&net);
        let (laptop, server) = (t.m[1].key(), t.m[2].key());
        t.m[1].on_ended_there(laptop, String::new()).unwrap();
        let rows = |m: &Machine| m.device_list().ended_there;
        let nameless = vec![DeviceEnded {
            key: laptop.to_hex(),
            name: String::new(),
        }];
        assert_eq!(t.m[1].rejoin(), Some(Rejoin::Out));
        assert_eq!(rows(&t.m[1]), nameless);
        assert!(t.m[1].social.link_device(DeviceLink {
            key: server,
            name: "Build Box".into(),
            since: t.now,
            host: false,
            kind: DeviceKind::Remote,
            expires_at: None,
        }));
        t.m[1].save_devices().unwrap();
        assert_eq!(
            t.m[1].rejoin(),
            Some(Rejoin::Out),
            "a server linked over SSH ended the removal"
        );
        assert_eq!(rows(&t.m[1]), nameless);
        t.link_laptop_to_home(false);
        t.m[1].save_devices().unwrap();
        assert_eq!(t.m[1].rejoin(), None, "a link with Home PC ends it");
        assert_eq!(rows(&t.m[1]), vec![], "and the row that named no computer");
        // The store says the same: the row is not back after a restart.
        let now = t.now;
        restart(&mut t.m[1], &net, now);
        assert_eq!(rows(&t.m[1]), vec![], "the row came back after a restart");
    }

    /// An ask to link again the store did not keep changes nothing: the error comes back and the computer is still
    /// out, in memory as in the store. Once the store writes, the ask goes in.
    #[test]
    fn an_ask_to_link_again_the_store_did_not_keep_changes_nothing() {
        let net = MemNetwork::new();
        let mut t = Trio::new(&net);
        let home = t.m[0].key();
        t.m[1].on_ended_there(home, "Home PC".into()).unwrap();
        for (name, on) in [("reject_rejoin_i", "INSERT"), ("reject_rejoin_u", "UPDATE")] {
            let sql = format!(
                "CREATE TRIGGER {name} BEFORE {on} ON kv WHEN NEW.key='device_rejoin' \
                 BEGIN SELECT RAISE(FAIL,'blocked'); END;"
            );
            t.m[1].db.test_sql(&sql).unwrap();
        }
        assert!(t.m[1].link_by_account_again().is_err(), "the storage error");
        assert_eq!(t.m[1].rejoin(), Some(Rejoin::Out), "still out in memory");
        let stored: Option<Rejoin> = t.m[1].db.get("device_rejoin").unwrap().flatten();
        assert_eq!(stored, Some(Rejoin::Out), "and in the store");
        for name in ["reject_rejoin_i", "reject_rejoin_u"] {
            t.m[1].db.test_sql(&format!("DROP TRIGGER {name}")).unwrap();
        }
        assert!(t.m[1].link_by_account_again().unwrap());
        assert_eq!(t.m[1].rejoin(), Some(Rejoin::Asking));
    }

    /// What the native app reads before it starts anything of peer chats (store::on_record): a link, an unlink still
    /// to send, or a circle with another computer is a paired computer; a circle of one is not.
    #[test]
    fn the_store_says_whether_this_computer_is_paired_before_anything_starts() {
        use super::super::store::OnRecord;
        let net = MemNetwork::new();
        let mut p = paired(&net, None);
        let paired = OnRecord {
            consent: true,
            devices: true,
        };
        assert_eq!(p.home.db.record(), Ok(paired), "the always-on computer");
        assert_eq!(p.laptop.db.record(), Ok(paired), "the laptop it linked");
        p.home
            .db
            .write(|t| t.put("devices", &Vec::<DeviceLink>::new()))
            .unwrap();
        assert_eq!(p.home.db.record(), Ok(paired), "the circle alone");
        let laptop = p.laptop.key().to_hex();
        assert!(p.home.unlink(&laptop, p.now).unwrap());
        assert_eq!(p.home.db.record(), Ok(paired), "the unlink still to send");
        p.home
            .db
            .write(|t| t.put("parting", &Vec::<(KeyId, i64)>::new()))
            .unwrap();
        let alone = OnRecord {
            consent: true,
            devices: false,
        };
        assert_eq!(p.home.db.record(), Ok(alone), "a circle of one");
    }

    fn ask(p: &mut Pair, text: &str, mode: Mode) -> (Value, RunRequest) {
        let hk = p.home.key().to_hex();
        let sent = p
            .laptop
            .device_ask(
                &hk,
                "claude",
                text,
                mode,
                Some((7, "task-7".into())),
                Some("/project/demo".into()),
                p.now,
            )
            .unwrap();
        for _ in 0..500 {
            p.run(1);
            if let Some(r) = p.home.take_runs().into_iter().next() {
                return (sent, r);
            }
        }
        panic!("the laptop's prompt never reached the home computer's runner");
    }

    #[test]
    fn a_withdrawn_provider_refuses_an_already_received_device_ask() {
        use super::super::commands::{run_thread, PeersApp};

        for reopen in [false, true] {
            let net = MemNetwork::new();
            let mut p = paired(&net, None);
            let (_, mut req) = ask(&mut p, "check the report", Mode::Auto);
            let offered = p.home.dev.agents.clone();
            if reopen {
                p.home.pump(p.now + 20).unwrap();
                restart(&mut p.home, &net, p.now + 40);
                req = p
                    .home
                    .take_runs()
                    .into_iter()
                    .find(|r| r.run == req.run)
                    .unwrap();
            }
            // The request reached the host before removal. Its sender still sees the old roster.
            p.home.set_withdrawn_agents(vec!["claude"]);
            p.home.set_device_agents(vec![]);
            let peers = std::sync::Arc::new(PeersApp::on(p.home));
            let store = sequence_core::sync::Mutex::new(sequence_core::Store::memory_db().unwrap());
            let open = || run_thread(&peers, &store, &req, "claude", p.dir.path());
            assert!(open().is_err_and(|why| why.contains("no longer offers claude")));
            assert!(store.lock().unwrap().threads().unwrap().is_empty());
            peers
                .with(|m| {
                    m.set_withdrawn_agents(vec![]);
                    m.set_device_agents(offered);
                    Ok(())
                })
                .unwrap();
            assert!(open().is_ok());
        }
    }

    #[test]
    fn device_unlink_emits_failed_outcome() {
        let mut p = paired(&MemNetwork::new(), None);
        let (sent, run) = ask(&mut p, "unlink", Mode::Ask);
        let chat = sent["chat_id"].as_str().unwrap();
        p.laptop.device_chat_ended(chat);
        let done = p
            .laptop
            .take_events()
            .into_iter()
            .find(|(n, _)| n == "peers://device_done")
            .unwrap()
            .1;
        assert_eq!(done["outcome"]["kind"], "failed");
        assert_eq!(done["outcome"]["reason"], "The other computer is unlinked.");
        assert_eq!(done["text"], "The other computer is unlinked.");
        assert_eq!(done["ok"], false);
        assert_eq!(done["authoritative"], false);
        assert!(p.laptop.dev.runs.contains_key(&(chat.into(), run.run)));
    }

    #[test]
    fn device_terminal_ignores_later_batches() {
        let mut p = paired(&MemNetwork::new(), None);
        let (sent, run) = ask(&mut p, "terminal", Mode::Ask);
        let chat = sent["chat_id"].as_str().unwrap();
        let finished = PeerOutcome {
            kind: PeerOutcomeKind::Finished,
            reason: None,
        };
        p.laptop.on_device_stream_typed(
            chat,
            &run.run,
            &[AgentEvent::Text {
                delta: "answer".into(),
                phase: None,
            }],
            Some(&finished),
            true,
            false,
        );
        p.laptop.take_events();
        let key = (chat.to_string(), run.run.clone());
        let before = format!("{:?}", p.laptop.dev.runs[&key]);
        let status = p.laptop.dev.device_asks[0].status;
        let failed = PeerOutcome {
            kind: PeerOutcomeKind::Failed,
            reason: Some("later".into()),
        };
        p.laptop.on_device_stream_typed(
            chat,
            &run.run,
            &[AgentEvent::Text {
                delta: "changed".into(),
                phase: None,
            }],
            Some(&failed),
            true,
            true,
        );
        assert_eq!(format!("{:?}", p.laptop.dev.runs[&key]), before);
        assert_eq!(p.laptop.dev.device_asks[0].status, status);
        assert!(p.laptop.take_events().is_empty());
    }

    #[test]
    fn device_receipt_rejects_different_outcome() {
        let mut p = paired(&MemNetwork::new(), None);
        let (sent, run) = ask(&mut p, "receipt", Mode::Ask);
        let chat = sent["chat_id"].as_str().unwrap();
        let outcome = PeerOutcome {
            kind: PeerOutcomeKind::Failed,
            reason: Some("first".into()),
        };
        p.laptop
            .on_device_stream_typed(chat, &run.run, &[], Some(&outcome), true, false);
        let different = PeerOutcome {
            kind: PeerOutcomeKind::Failed,
            reason: Some("different".into()),
        };
        assert!(p
            .laptop
            .device_receipt_committed_typed(
                chat,
                &run.run,
                Some("task-7"),
                false,
                true,
                Some(&different)
            )
            .is_err());
        assert!(p
            .laptop
            .dev
            .runs
            .contains_key(&(chat.into(), run.run.clone())));
        p.laptop
            .device_receipt_committed_typed(
                chat,
                &run.run,
                Some("task-7"),
                false,
                true,
                Some(&outcome),
            )
            .unwrap();
        assert!(!p.laptop.dev.runs.contains_key(&(chat.into(), run.run)));
        let persisted: Vec<DeviceAskRecord> = p.laptop.db.get("device_asks").unwrap().unwrap();
        assert_eq!(persisted[0].status, DeviceAskStatus::Failed);
    }

    #[test]
    fn device_first_failure_survives_later_batches() {
        for (first, reason) in [
            (
                AgentEvent::Exit {
                    code: Some(1),
                    duration_ms: 1,
                    stderr_tail: String::new(),
                    termination: None,
                },
                "The remote stream reported an error before its terminal result.",
            ),
            (
                AgentEvent::Error {
                    message: "first".into(),
                },
                "first",
            ),
        ] {
            let mut p = paired(&MemNetwork::new(), None);
            let (sent, run) = ask(&mut p, "failure", Mode::Ask);
            let chat = sent["chat_id"].as_str().unwrap();
            p.laptop
                .on_device_stream_typed(chat, &run.run, &[first], None, false, false);
            p.laptop.on_device_stream_typed(
                chat,
                &run.run,
                &[AgentEvent::Error {
                    message: "later".into(),
                }],
                None,
                false,
                false,
            );
            let finished = PeerOutcome {
                kind: PeerOutcomeKind::Finished,
                reason: None,
            };
            p.laptop
                .on_device_stream_typed(chat, &run.run, &[], Some(&finished), true, false);
            let done = p
                .laptop
                .take_events()
                .into_iter()
                .find(|(n, _)| n == "peers://device_done")
                .unwrap()
                .1;
            assert_eq!(done["outcome"]["kind"], "failed");
            assert_eq!(done["outcome"]["reason"], reason);
            assert_eq!(done["text"], reason);
        }
    }

    #[test]
    fn device_ask_record_and_exact_outbox_sequence_commit_together() {
        let mut p = paired(&MemNetwork::new(), None);
        let recipient = p.home.key();
        let chat = p.chat();
        let sent = p
            .laptop
            .device_ask(
                &recipient.to_hex(),
                "claude",
                "check the release",
                Mode::Ask,
                Some((41, "task-41".into())),
                Some("/work/repo".into()),
                p.now,
            )
            .unwrap();
        let sequence = sent["seq"].as_u64().unwrap();
        let id = format!("{}-{sequence}", p.laptop.key().short());
        let persisted: Vec<DeviceAskRecord> = p.laptop.db.get("device_asks").unwrap().unwrap();
        assert_eq!(persisted.len(), 1);
        assert_eq!(persisted[0].id, id);
        assert_eq!(persisted[0].status, DeviceAskStatus::Queued);
        assert_eq!(persisted[0].project.as_deref(), Some("/work/repo"));
        assert!(
            p.laptop
                .joined_session(&chat)
                .unwrap()
                .saved()
                .outbox
                .iter()
                .any(|(seq, _)| *seq == sequence),
            "the same transaction stores the exact prompt frame before any pump can send it"
        );
        let view = p.laptop.devices();
        assert_eq!(view["asks"][0]["id"], format!("{chat}/{id}"));
        assert_eq!(view["asks"][0]["message_id"], id);
        assert_eq!(view["asks"][0]["online"], true);
        assert_eq!(view["asks"][0]["status"], "queued");
    }

    #[test]
    fn duplicate_delivery_of_the_exact_outbox_sequence_starts_one_run() {
        let mut p = paired(&MemNetwork::new(), None);
        let recipient = p.home.key();
        let chat = p.chat();
        let sent = p
            .laptop
            .device_ask(
                &recipient.to_hex(),
                "claude",
                "check the release",
                Mode::Ask,
                None,
                None,
                p.now,
            )
            .unwrap();
        let sequence = sent["seq"].as_u64().unwrap();
        // Queue two copies of the exact signed peer message before the normal outbox sends its copy.
        p.laptop.replay_member_sequence(&chat, sequence, 2).unwrap();
        p.now += 20;
        p.laptop.pump(p.now).unwrap();
        p.now += 20;
        p.home.pump(p.now).unwrap();
        assert_eq!(
            p.home.take_runs().len(),
            1,
            "HostSaved sequence receipts deduplicate repeated delivery"
        );
        p.now += 20;
        p.home.pump(p.now).unwrap();
        assert!(
            p.home.take_runs().is_empty(),
            "duplicates never start another agent run"
        );
    }

    #[test]
    fn restart_reconciliation_never_reissues_a_message_that_left_the_outbox() {
        let mut p = paired(&MemNetwork::new(), None);
        let recipient = p.home.key();
        let chat = p.chat();
        p.laptop
            .device_ask(
                &recipient.to_hex(),
                "claude",
                "check the release",
                Mode::Auto,
                Some((42, "task-42".into())),
                None,
                p.now,
            )
            .unwrap();
        assert_eq!(p.laptop.dev.device_asks[0].status, DeviceAskStatus::Queued);
        p.laptop.reconcile_device_asks().unwrap();
        assert_eq!(
            p.laptop.dev.device_asks[0].status,
            DeviceAskStatus::UnknownAfterRestart,
            "the exact outbox prompt may continue, but its result remains unknown after restart"
        );
        let still_queued_run = p.laptop.dev.device_asks[0].run.clone();
        assert!(p
            .laptop
            .dev
            .runs
            .contains_key(&(chat.clone(), still_queued_run.clone())));
        p.laptop.reconcile_device_asks().unwrap();
        assert_eq!(
            p.laptop.dev.device_asks[0].status,
            DeviceAskStatus::UnknownAfterRestart
        );
        assert!(p.laptop.dev.runs.contains_key(&(chat.clone(), still_queued_run)),
            "a second restart retains the exact outbox mapping while keeping status visibly unknown");
        p.laptop.dev.device_asks[0].sequence = u64::MAX;
        p.laptop.dev.device_asks[0].status = DeviceAskStatus::Running;
        p.laptop.reconcile_device_asks().unwrap();
        assert_eq!(
            p.laptop.dev.device_asks[0].status,
            DeviceAskStatus::UnknownAfterRestart
        );
        assert!(p.laptop.dev.device_asks[0]
            .note
            .as_deref()
            .unwrap()
            .contains("confirmed a remote result"));
        assert!(
            !p.laptop
                .dev
                .runs
                .contains_key(&(chat.clone(), p.laptop.dev.device_asks[0].run.clone())),
            "an ambiguous ask cannot accept approvals after restart"
        );
        let ambiguous_run = p.laptop.dev.device_asks[0].run.clone();
        p.laptop.on_device_stream(
            &chat,
            &ambiguous_run,
            &[AgentEvent::Exit {
                code: Some(0),
                duration_ms: 1,
                stderr_tail: String::new(),
                termination: None,
            }],
        );
        assert_eq!(
            p.laptop.dev.device_asks[0].status,
            DeviceAskStatus::UnknownAfterRestart
        );
        assert!(!p.laptop.take_events().iter().any(|(name, _)| name == "peers://device_done"),
            "a terminal event without the exact restored outbox mapping cannot be attached to a child task");
        assert!(
            p.laptop
                .joined_session(&chat)
                .unwrap()
                .saved()
                .outbox
                .iter()
                .any(|(seq, _)| *seq != u64::MAX),
            "recovery reports ambiguity and does not allocate a replacement sequence"
        );
    }

    #[test]
    fn active_device_ask_queue_is_bounded_before_prompt_creation() {
        let mut p = paired(&MemNetwork::new(), None);
        let recipient = p.home.key();
        p.laptop.dev.device_asks = (0..MAX_DEVICE_ASKS)
            .map(|i| DeviceAskRecord {
                id: format!("queued-{i}"),
                run: format!("run-{i}"),
                recipient_key: recipient.to_hex(),
                recipient_name: "Home PC".into(),
                project: None,
                chat_id: p.chat(),
                sequence: i as u64 + 1,
                thread_id: None,
                task_id: None,
                created_at: T0,
                status: DeviceAskStatus::Queued,
                note: None,
                mode: Mode::Ask,
                model: None,
                effort: None,
                place: Default::default(),
            })
            .collect();
        let before = p
            .laptop
            .joined_session(&p.chat())
            .unwrap()
            .saved()
            .outbox
            .len();
        let err = p
            .laptop
            .device_ask(
                &recipient.to_hex(),
                "claude",
                "one more",
                Mode::Ask,
                None,
                None,
                p.now,
            )
            .unwrap_err();
        assert!(err.contains("too many linked-computer asks"));
        assert_eq!(
            p.laptop
                .joined_session(&p.chat())
                .unwrap()
                .saved()
                .outbox
                .len(),
            before
        );
    }

    #[test]
    fn status_pruning_keeps_the_new_active_outbox_record() {
        let mut p = paired(&MemNetwork::new(), None);
        p.laptop.dev.device_asks = (0..KEEP_DEVICE_ASKS)
            .map(|i| DeviceAskRecord {
                id: format!("done-{i}"),
                run: format!("run-{i}"),
                recipient_key: p.home.key().to_hex(),
                recipient_name: "Home PC".into(),
                project: None,
                chat_id: p.chat(),
                sequence: i as u64 + 1,
                thread_id: None,
                task_id: None,
                created_at: T0 + i as i64,
                status: DeviceAskStatus::Completed,
                note: None,
                mode: Mode::Ask,
                model: None,
                effort: None,
                place: Default::default(),
            })
            .collect();
        let active = DeviceAskRecord {
            id: "ask-active".into(),
            run: "run-active".into(),
            recipient_key: p.home.key().to_hex(),
            recipient_name: "Home PC".into(),
            project: None,
            chat_id: p.chat(),
            sequence: 10_000,
            thread_id: Some(1),
            task_id: Some("task-active".into()),
            created_at: T0 + KEEP_DEVICE_ASKS as i64,
            status: DeviceAskStatus::Queued,
            note: None,
            mode: Mode::Ask,
            model: None,
            effort: None,
            place: Default::default(),
        };
        p.laptop.dev.device_asks.push(active.clone());
        p.laptop.prune_device_asks();
        assert_eq!(p.laptop.dev.device_asks.len(), KEEP_DEVICE_ASKS);
        assert!(p
            .laptop
            .dev
            .device_asks
            .iter()
            .any(|a| a.id == active.id && a.status == DeviceAskStatus::Queued));
        assert!(!p.laptop.dev.device_asks.iter().any(|a| a.id == "done-0"));
    }

    #[test]
    fn over_limit_terminal_pruning_preserves_older_unknown_with_outbox_prompt() {
        let mut p = paired(&MemNetwork::new(), None);
        let recipient = p.home.key();
        let chat = p.chat();
        p.laptop
            .device_ask(
                &recipient.to_hex(),
                "claude",
                "check the release",
                Mode::Ask,
                Some((61, "task-61".into())),
                None,
                p.now,
            )
            .unwrap();
        let mut unknown = p.laptop.dev.device_asks[0].clone();
        unknown.status = DeviceAskStatus::UnknownAfterRestart;
        unknown.created_at = T0 - 10;
        p.laptop.dev.device_asks[0] = unknown.clone();
        for i in 0..KEEP_DEVICE_ASKS {
            p.laptop.dev.device_asks.push(DeviceAskRecord {
                id: format!("terminal-{i}"),
                run: format!("terminal-run-{i}"),
                recipient_key: recipient.to_hex(),
                recipient_name: "Home PC".into(),
                project: None,
                chat_id: chat.clone(),
                sequence: 100_000 + i as u64,
                thread_id: None,
                task_id: None,
                created_at: T0 + i as i64,
                status: DeviceAskStatus::Completed,
                note: None,
                mode: Mode::Ask,
                model: None,
                effort: None,
                place: Default::default(),
            });
        }
        p.laptop.prune_device_asks();
        assert_eq!(p.laptop.dev.device_asks.len(), KEEP_DEVICE_ASKS);
        assert!(p
            .laptop
            .dev
            .device_asks
            .iter()
            .any(|a| a.id == unknown.id && a.status == DeviceAskStatus::UnknownAfterRestart));
        assert!(
            p.laptop.device_outbox_has(&chat, unknown.sequence),
            "outbox-backed unknown work must survive terminal history pruning"
        );
    }

    #[test]
    fn restored_duplicate_ask_rows_are_deduplicated_and_conflicts_fail_closed() {
        let mut p = paired(&MemNetwork::new(), None);
        let recipient = p.home.key();
        p.laptop
            .device_ask(
                &recipient.to_hex(),
                "claude",
                "check the release",
                Mode::Ask,
                Some((62, "task-62".into())),
                None,
                p.now,
            )
            .unwrap();
        let ask = p.laptop.dev.device_asks[0].clone();
        p.laptop
            .db
            .write(|tx| tx.put("device_asks", &vec![ask.clone(), ask.clone()]))
            .unwrap();
        p.laptop.load_devices(p.now).unwrap();
        assert_eq!(
            p.laptop.dev.device_asks.len(),
            1,
            "identical persisted duplicates collapse to one lifecycle row"
        );
        let mut conflicting = ask.clone();
        conflicting.note = Some("conflicting status metadata".into());
        p.laptop
            .db
            .write(|tx| tx.put("device_asks", &vec![ask, conflicting]))
            .unwrap();
        assert!(p
            .laptop
            .load_devices(p.now)
            .unwrap_err()
            .contains("conflicting duplicate IDs"));
    }

    #[test]
    fn people_ask_row_ids_include_chat_when_wire_sequences_collide() {
        let mut p = paired(&MemNetwork::new(), None);
        let recipient = p.home.key();
        p.laptop
            .device_ask(
                &recipient.to_hex(),
                "claude",
                "check the release",
                Mode::Ask,
                Some((63, "task-63".into())),
                None,
                p.now,
            )
            .unwrap();
        let first = p.laptop.dev.device_asks[0].clone();
        let mut second = first.clone();
        second.chat_id = "second-linked-chat".into();
        p.laptop
            .db
            .write(|tx| tx.put("device_asks", &vec![first.clone(), second.clone()]))
            .unwrap();
        p.laptop.load_devices(p.now).unwrap();
        let rows = p.laptop.devices()["asks"].as_array().unwrap().clone();
        assert_eq!(rows.len(), 2);
        assert_eq!(rows[0]["message_id"], rows[1]["message_id"]);
        assert_ne!(
            rows[0]["id"], rows[1]["id"],
            "the UI key includes the chat identity"
        );
    }

    #[test]
    fn terminal_ask_with_unacknowledged_prompt_keeps_its_result_and_exact_sequence() {
        let mut p = paired(&MemNetwork::new(), None);
        let recipient = p.home.key();
        let chat = p.chat();
        p.laptop
            .device_ask(
                &recipient.to_hex(),
                "claude",
                "check the release",
                Mode::Ask,
                None,
                None,
                p.now,
            )
            .unwrap();
        p.laptop.dev.device_asks[0].status = DeviceAskStatus::Completed;
        p.laptop.reconcile_device_asks().unwrap();
        assert_eq!(
            p.laptop.dev.device_asks[0].status,
            DeviceAskStatus::Completed,
            "the terminal receipt is durable even if its earlier outbox acknowledgement was lost"
        );
        assert!(p
            .laptop
            .device_outbox_has(&chat, p.laptop.dev.device_asks[0].sequence));
    }

    #[test]
    fn reconcile_restores_exact_run_binding_but_does_not_claim_a_post_restart_result() {
        let mut p = paired(&MemNetwork::new(), None);
        let recipient = p.home.key();
        let chat = p.chat();
        p.laptop
            .device_ask(
                &recipient.to_hex(),
                "claude",
                "check the release",
                Mode::Ask,
                Some((52, "task-52".into())),
                None,
                p.now,
            )
            .unwrap();
        let run = p.laptop.dev.device_asks[0].run.clone();
        let task = p.laptop.dev.device_asks[0].task_id.clone().unwrap();
        let message_id = p.laptop.dev.device_asks[0].id.clone();
        let peer_key = recipient.to_hex();
        p.laptop.dev.runs.clear();
        p.laptop.reconcile_device_asks().unwrap();
        let restored = p.laptop.dev.runs.get(&(chat.clone(), run.clone())).unwrap();
        assert_eq!(
            restored.task.as_deref(),
            Some(task.as_str()),
            "only the persisted task binding for the exact still-queued sequence is restored"
        );
        assert!(p
            .laptop
            .device_approve(&chat, &run, "approval-1", false)
            .is_ok());
        p.laptop.on_device_stream(
            &chat,
            &run,
            &[AgentEvent::Exit {
                code: Some(0),
                duration_ms: 1,
                stderr_tail: String::new(),
                termination: None,
            }],
        );
        let done = p
            .laptop
            .take_events()
            .into_iter()
            .find(|(name, _)| name == "peers://device_done")
            .unwrap()
            .1;
        assert_eq!(done["task_id"], task,
            "a terminal event routed through the exact queued sequence carries the durable task ID for late receipt recovery");
        assert_eq!(done["peer_key"], peer_key);
        assert_eq!(done["chat_id"], chat);
        assert_eq!(done["run"], run);
        assert_eq!(done["message_id"], message_id);
        assert_eq!(done["authoritative"], true);
        assert_eq!(
            p.laptop.dev.device_asks[0].status,
            DeviceAskStatus::UnknownAfterRestart,
            "the ask remains explicitly unknown after restart until its result can be proven"
        );
        p.laptop
            .device_receipt_unconfirmed(&chat, &run, &task)
            .unwrap();
        assert_eq!(p.laptop.dev.device_asks[0].status, DeviceAskStatus::UnknownAfterRestart,
            "a late peer stream cannot settle a child task across the separate Store/outbox commit boundary");
        assert!(!p.laptop.dev.runs.contains_key(&(chat, run)));
    }

    #[test]
    fn typed_stopped_and_limited_outcomes_remain_distinct_in_device_status() {
        for (kind, expected) in [
            (PeerOutcomeKind::Stopped, DeviceAskStatus::Stopped),
            (PeerOutcomeKind::Limited, DeviceAskStatus::Limited),
        ] {
            let mut p = paired(&MemNetwork::new(), None);
            let (sent, run) = ask(&mut p, "typed terminal", Mode::Ask);
            let chat = sent["chat_id"].as_str().unwrap();
            let task = p
                .laptop
                .dev
                .device_asks
                .iter()
                .find(|a| a.run == run.run)
                .unwrap()
                .task_id
                .clone()
                .unwrap();
            let outcome = PeerOutcome {
                kind,
                reason: Some("typed reason".into()),
            };
            p.laptop.on_device_stream_typed(
                chat,
                &run.run,
                &[AgentEvent::Exit {
                    code: Some(1),
                    duration_ms: 5,
                    stderr_tail: String::new(),
                    termination: None,
                }],
                Some(&outcome),
                true,
                false,
            );
            let done = p
                .laptop
                .take_events()
                .into_iter()
                .find(|(name, _)| name == "peers://device_done")
                .unwrap()
                .1;
            assert_eq!(
                done["outcome"]["kind"],
                if expected == DeviceAskStatus::Stopped {
                    "stopped"
                } else {
                    "limited"
                }
            );
            p.laptop
                .device_receipt_committed_typed(
                    chat,
                    &run.run,
                    Some(&task),
                    false,
                    true,
                    Some(&outcome),
                )
                .unwrap();
            assert_eq!(
                p.laptop
                    .dev
                    .device_asks
                    .iter()
                    .find(|a| a.task_id.as_deref() == Some(task.as_str()))
                    .unwrap()
                    .status,
                expected
            );
        }
    }

    #[test]
    fn exit_in_nonterminal_batch_waits_for_empty_typed_terminal_batch() {
        let mut p = paired(&MemNetwork::new(), None);
        let (sent, run) = ask(&mut p, "split terminal", Mode::Ask);
        let chat = sent["chat_id"].as_str().unwrap();
        p.laptop.on_device_stream_typed(
            chat,
            &run.run,
            &[AgentEvent::Exit {
                code: Some(0),
                duration_ms: 5,
                stderr_tail: String::new(),
                termination: None,
            }],
            None,
            false,
            false,
        );
        assert!(
            !p.laptop
                .take_events()
                .iter()
                .any(|(name, _)| name == "peers://device_done"),
            "the Exit marker is not terminal when its batch says more data follows"
        );
        let outcome = PeerOutcome {
            kind: PeerOutcomeKind::Finished,
            reason: None,
        };
        p.laptop
            .on_device_stream_typed(chat, &run.run, &[], Some(&outcome), true, false);
        let done = p
            .laptop
            .take_events()
            .into_iter()
            .find(|(name, _)| name == "peers://device_done")
            .unwrap()
            .1;
        assert_eq!(done["outcome"]["kind"], "finished");
        assert_eq!(done["ok"], true);
    }

    #[test]
    fn typed_finished_cannot_erase_error_before_done_and_exit() {
        let mut p = paired(&MemNetwork::new(), None);
        let (sent, run) = ask(&mut p, "contradictory provider result", Mode::Ask);
        let chat = sent["chat_id"].as_str().unwrap();
        p.laptop.on_device_stream_typed(
            chat,
            &run.run,
            &[AgentEvent::Error {
                message: "provider failed".into(),
            }],
            None,
            false,
            false,
        );
        p.laptop.on_device_stream_typed(
            chat,
            &run.run,
            &[AgentEvent::Done {
                summary: "done".into(),
            }],
            None,
            false,
            false,
        );
        p.laptop.on_device_stream_typed(
            chat,
            &run.run,
            &[AgentEvent::Exit {
                code: Some(0),
                duration_ms: 5,
                stderr_tail: String::new(),
                termination: None,
            }],
            None,
            false,
            false,
        );
        let finished = PeerOutcome {
            kind: PeerOutcomeKind::Finished,
            reason: None,
        };
        p.laptop
            .on_device_stream_typed(chat, &run.run, &[], Some(&finished), true, false);
        let done = p
            .laptop
            .take_events()
            .into_iter()
            .find(|(name, _)| name == "peers://device_done")
            .unwrap()
            .1;
        assert_eq!(done["outcome"]["kind"], "failed");
        assert_eq!(done["ok"], false);
        assert!(done["text"].as_str().unwrap().contains("provider failed"));
    }

    #[test]
    fn reconnect_snapshot_replaces_accumulated_remote_text_before_settlement() {
        let mut p = paired(&MemNetwork::new(), None);
        let (sent, run) = ask(&mut p, "snapshot result", Mode::Ask);
        let chat = sent["chat_id"].as_str().unwrap();
        p.laptop.on_device_stream_typed(
            chat,
            &run.run,
            &[AgentEvent::Text {
                delta: "stale prefix".into(),
                phase: None,
            }],
            None,
            false,
            false,
        );
        let outcome = PeerOutcome {
            kind: PeerOutcomeKind::Finished,
            reason: None,
        };
        p.laptop.on_device_stream_typed(
            chat,
            &run.run,
            &[
                AgentEvent::Text {
                    delta: "whole answer".into(),
                    phase: None,
                },
                AgentEvent::Exit {
                    code: Some(0),
                    duration_ms: 5,
                    stderr_tail: String::new(),
                    termination: None,
                },
            ],
            Some(&outcome),
            true,
            true,
        );
        let done = p
            .laptop
            .take_events()
            .into_iter()
            .find(|(name, _)| name == "peers://device_done")
            .unwrap()
            .1;
        assert_eq!(done["text"], "whole answer");
    }

    #[test]
    fn missing_typed_peer_outcome_stays_unknown_even_with_zero_exit() {
        let mut p = paired(&MemNetwork::new(), None);
        let (sent, run) = ask(&mut p, "missing typed result", Mode::Ask);
        let chat = sent["chat_id"].as_str().unwrap();
        let task = p
            .laptop
            .dev
            .device_asks
            .iter()
            .find(|a| a.run == run.run)
            .unwrap()
            .task_id
            .clone()
            .unwrap();
        p.laptop.on_device_stream_typed(
            chat,
            &run.run,
            &[AgentEvent::Exit {
                code: Some(0),
                duration_ms: 5,
                stderr_tail: String::new(),
                termination: None,
            }],
            None,
            true,
            false,
        );
        let done = p
            .laptop
            .take_events()
            .into_iter()
            .find(|(name, _)| name == "peers://device_done")
            .unwrap()
            .1;
        assert_eq!(done["authoritative"], false);
        assert_eq!(done["outcome"]["kind"], "unknown");
        p.laptop
            .device_receipt_unconfirmed(chat, &run.run, &task)
            .unwrap();
        assert_eq!(
            p.laptop
                .dev
                .device_asks
                .iter()
                .find(|a| a.task_id.as_deref() == Some(task.as_str()))
                .unwrap()
                .status,
            DeviceAskStatus::UnknownAfterRestart
        );
    }

    #[test]
    fn a_remote_error_stays_failed_when_exit_arrives_in_a_later_batch() {
        let mut p = paired(&MemNetwork::new(), None);
        let (sent, run) = ask(&mut p, "check the release", Mode::Ask);
        let chat = sent["chat_id"].as_str().unwrap();
        let id = sent["id"].as_str().unwrap();
        p.laptop.on_device_stream(
            chat,
            &run.run,
            &[AgentEvent::Done {
                summary: "finished".into(),
            }],
        );
        assert!(
            !p.laptop
                .take_events()
                .iter()
                .any(|(name, _)| name == "peers://device_done"),
            "Done is provisional until the final process Exit arrives"
        );
        p.laptop.on_device_stream(
            chat,
            &run.run,
            &[AgentEvent::Error {
                message: "agent crashed after Done".into(),
            }],
        );
        assert_eq!(
            p.laptop
                .dev
                .device_asks
                .iter()
                .find(|a| a.id == id)
                .unwrap()
                .status,
            DeviceAskStatus::Running
        );
        p.laptop.on_device_stream(
            chat,
            &run.run,
            &[AgentEvent::Exit {
                code: Some(1),
                duration_ms: 10,
                stderr_tail: String::new(),
                termination: None,
            }],
        );
        let ask = p
            .laptop
            .dev
            .device_asks
            .iter()
            .find(|a| a.id == id)
            .unwrap();
        assert_eq!(ask.status, DeviceAskStatus::Running);
        let done = p
            .laptop
            .take_events()
            .into_iter()
            .find(|(name, v)| name == "peers://device_done" && v["ok"] == false)
            .unwrap()
            .1;
        assert_eq!(done["authoritative"], true);
        p.laptop.retry_device_terminals();
        assert!(
            !p.laptop
                .take_events()
                .iter()
                .any(|(name, _)| name == "peers://device_done"),
            "no receipt retry is emitted before its backoff deadline"
        );
        let DeviceRunPhase::Terminal { retry_at, .. } = &mut p
            .laptop
            .dev
            .runs
            .get_mut(&(chat.to_string(), run.run.clone()))
            .unwrap()
            .phase
        else {
            panic!("expected terminal")
        };
        *retry_at = std::time::Instant::now() - std::time::Duration::from_secs(1);
        p.laptop.retry_device_terminals();
        let retry = p
            .laptop
            .take_events()
            .into_iter()
            .find(|(name, _)| name == "peers://device_done")
            .unwrap()
            .1;
        assert_eq!(
            retry["task_id"], done["task_id"],
            "a failed Store write can retry the same bound terminal receipt"
        );
        p.laptop
            .device_receipt_committed(
                chat,
                &run.run,
                done["task_id"].as_str().unwrap(),
                false,
                true,
            )
            .unwrap();
        assert_eq!(
            p.laptop
                .dev
                .device_asks
                .iter()
                .find(|a| a.id == id)
                .unwrap()
                .status,
            DeviceAskStatus::Failed
        );
    }

    #[test]
    fn failed_peer_status_write_restores_the_terminal_for_retry() {
        let mut p = paired(&MemNetwork::new(), None);
        let recipient = p.home.key();
        let chat = p.chat();
        p.laptop
            .device_ask(
                &recipient.to_hex(),
                "claude",
                "check the release",
                Mode::Ask,
                Some((54, "task-54".into())),
                None,
                p.now,
            )
            .unwrap();
        let run = p.laptop.dev.device_asks[0].run.clone();
        let task = p.laptop.dev.device_asks[0].task_id.clone().unwrap();
        p.laptop.on_device_stream(
            &chat,
            &run,
            &[AgentEvent::Exit {
                code: Some(0),
                duration_ms: 1,
                stderr_tail: String::new(),
                termination: None,
            }],
        );
        p.laptop.db.test_sql(
            "CREATE TRIGGER reject_device_ask_write BEFORE INSERT ON kv WHEN NEW.key='device_asks' BEGIN SELECT RAISE(FAIL,'blocked'); END;",
        ).unwrap();
        assert!(p
            .laptop
            .device_receipt_committed(&chat, &run, &task, true, true)
            .is_err());
        assert!(p.laptop.dev.runs.contains_key(&(chat.clone(), run.clone())));
        assert_eq!(p.laptop.dev.device_asks[0].status, DeviceAskStatus::Running);
        let DeviceRunPhase::Terminal { retry_at, .. } = &mut p
            .laptop
            .dev
            .runs
            .get_mut(&(chat.clone(), run.clone()))
            .unwrap()
            .phase
        else {
            panic!("expected terminal")
        };
        *retry_at = std::time::Instant::now() - std::time::Duration::from_secs(1);
        p.laptop.retry_device_terminals();
        let retry = p
            .laptop
            .take_events()
            .into_iter()
            .find(|(name, _)| name == "peers://device_done")
            .unwrap()
            .1;
        assert_eq!(retry["task_id"], task);
        p.laptop.retry_device_terminals();
        assert!(
            !p.laptop
                .take_events()
                .iter()
                .any(|(name, _)| name == "peers://device_done"),
            "the receipt retry backs off instead of pumping in a tight loop"
        );
        assert!(p
            .laptop
            .device_receipt_committed(&chat, &run, &task, true, true)
            .is_err());
        p.laptop
            .db
            .test_sql("DROP TRIGGER reject_device_ask_write;")
            .unwrap();
        let DeviceRunPhase::Terminal { retry_at, .. } = &mut p
            .laptop
            .dev
            .runs
            .get_mut(&(chat.clone(), run.clone()))
            .unwrap()
            .phase
        else {
            panic!("expected terminal")
        };
        *retry_at = std::time::Instant::now() - std::time::Duration::from_secs(1);
        p.laptop.retry_device_terminals();
        assert!(p
            .laptop
            .take_events()
            .iter()
            .any(|(name, _)| name == "peers://device_done"));
        p.laptop
            .device_receipt_committed(&chat, &run, &task, true, true)
            .unwrap();
        assert!(!p.laptop.dev.runs.contains_key(&(chat, run)));
        assert_eq!(
            p.laptop.dev.device_asks[0].status,
            DeviceAskStatus::Completed
        );
    }

    #[test]
    fn a_local_unlink_event_is_not_an_authoritative_remote_terminal() {
        let mut p = paired(&MemNetwork::new(), None);
        let recipient = p.home.key();
        let chat = p.chat();
        let sent = p
            .laptop
            .device_ask(
                &recipient.to_hex(),
                "claude",
                "check the release",
                Mode::Ask,
                Some((53, "task-53".into())),
                None,
                p.now,
            )
            .unwrap();
        let run = sent["run"].as_str().unwrap().to_string();
        let task = p.laptop.dev.device_asks[0].task_id.clone().unwrap();
        p.laptop.device_chat_ended(&chat);
        let done = p
            .laptop
            .take_events()
            .into_iter()
            .find(|(name, _)| name == "peers://device_done")
            .unwrap()
            .1;
        assert_eq!(done["authoritative"], false);
        assert_eq!(done["ok"], false);
        assert_eq!(
            p.laptop.dev.device_asks[0].status,
            DeviceAskStatus::Queued,
            "an unlink event alone does not claim a remote terminal receipt"
        );
        p.laptop
            .device_receipt_unconfirmed(&chat, &run, &task)
            .unwrap();
        assert_eq!(
            p.laptop.dev.device_asks[0].status,
            DeviceAskStatus::UnknownAfterRestart
        );
        assert!(!p.laptop.dev.runs.contains_key(&(chat, run)));
    }

    #[test]
    fn a_device_code_links_two_computers_with_one_pairing_number_and_both_keep_it() {
        let p = paired(&MemNetwork::new(), None);
        let chat = p.chat();
        assert_eq!(
            chat,
            p.laptop.device_chat(&p.home.key()),
            "both derive the chat id"
        );
        let home = &p.home.devices()["devices"][0];
        assert_eq!(
            (
                home["name"].clone(),
                home["host"].clone(),
                home["mode"].clone()
            ),
            (json!("Rae's laptop"), json!(true), json!("ask")),
            "the default for a device link is Ask"
        );
        let lap = &p.laptop.devices()["devices"][0];
        assert_eq!(
            (
                lap["name"].clone(),
                lap["host"].clone(),
                lap["online"].clone()
            ),
            (json!("Home PC"), json!(false), json!(true))
        );
        assert!(p.home.hosted(&chat).is_some() && p.laptop.joined_session(&chat).is_some());
        assert!(p.home.allows(&p.laptop.key()) && p.laptop.allows(&p.home.key()));
        assert!(p
            .el
            .iter()
            .any(|(n, v)| n == "peers://device" && v["linked"] == true && v["host"] == false));
    }

    /// A prompt from the laptop runs on the home computer, in the mode home set for the laptop made only stricter by the
    /// laptop's own; the stream and the answer come back where it was asked; the laptop answers only approvals of its runs.
    #[test]
    fn a_laptop_prompt_runs_on_the_home_computer_in_the_strictest_mode_and_streams_back() {
        let mut p = paired(&MemNetwork::new(), Some(Mode::Auto));
        let chat = p.chat();
        let (sent, run) = ask(&mut p, "check the nightly build", Mode::Auto);
        assert_eq!(run.chat_id, chat);
        assert_eq!(run.run, sent["run"].as_str().unwrap());
        assert_eq!(run.prompt.from_key, p.laptop.key());
        assert_eq!(
            run.prompt.settings.mode,
            Mode::Auto,
            "home said Auto, the laptop asked Auto"
        );
        assert_eq!(
            run.project.as_deref(),
            real_path(p.dir.path()).as_deref(),
            "home's folder"
        );
        // The laptop is in Ask now: the stricter wins.
        let (_, strict) = ask(&mut p, "and the release notes", Mode::Ask);
        assert_eq!(strict.prompt.settings.mode, Mode::Ask);
        // An approval on home comes back to the laptop, which answers it; a made-up id is refused before the hub.
        let now = p.now;
        p.home.run_event(
            &chat,
            &run.run,
            AgentEvent::Approval {
                id: "ap1".into(),
                label: "Bash: cargo test".into(),
                tool: "Bash".into(),
                input: json!({ "command": "cargo test" }),
            },
            now,
        );
        let r = run.run.clone();
        p.until("the laptop sees the approval", |p| {
            p.el.iter().any(|(n, v)| {
                n == "peers://device_run"
                    && v["run"] == r.as_str()
                    && v["task_id"] == "task-7"
                    && v["events"].to_string().contains("ap1")
            })
        });
        p.laptop
            .device_approve(&chat, &run.run, "zz9", true)
            .unwrap();
        p.laptop
            .device_approve(&chat, &run.run, "ap1", true)
            .unwrap();
        p.until("home takes the laptop's answer", |p| {
            p.eh.iter().any(|(n, _)| n == "peers://device_answer")
        });
        assert_eq!(
            p.home.take_device_answers(),
            vec![("ap1".to_string(), true)]
        );
        assert!(p.eh.iter().any(
            |(n, v)| n == "peers://notice" && v["notice"].to_string().contains("did not match")
        ));
        assert!(p
            .laptop
            .device_approve(&chat, "someone-elses-run", "ap1", true)
            .is_err());
        // The answer streams back and closes the ask here.
        let now = p.now;
        p.home.run_event(
            &chat,
            &run.run,
            AgentEvent::Text {
                delta: "The nightly build is green.".into(),
                phase: None,
            },
            now,
        );
        p.home.run_event(
            &chat,
            &run.run,
            AgentEvent::Done {
                summary: String::new(),
            },
            now,
        );
        p.home.set_run_outcome(
            &chat,
            &run.run,
            PeerOutcome {
                kind: PeerOutcomeKind::Finished,
                reason: None,
            },
        );
        p.home.run_event(
            &chat,
            &run.run,
            AgentEvent::Exit {
                code: Some(0),
                duration_ms: 1,
                stderr_tail: String::new(),
                termination: None,
            },
            now,
        );
        p.until("the laptop's ask is done", |p| {
            p.el.iter()
                .any(|(n, v)| n == "peers://device_done" && v["run"] == r.as_str())
        });
        let done =
            p.el.iter()
                .find(|(n, v)| n == "peers://device_done" && v["run"] == r.as_str())
                .unwrap()
                .1
                .clone();
        assert_eq!(
            (done["ok"].clone(), done["thread_id"].clone()),
            (json!(true), json!(7))
        );
        assert!(
            done["text"]
                .as_str()
                .unwrap()
                .contains("nightly build is green"),
            "{done}"
        );
        assert_eq!(p.laptop.dev.device_asks[0].status, DeviceAskStatus::Running,
            "the terminal stream itself does not mark the People row complete before the child Store receipt commits");
        p.laptop
            .device_receipt_committed(&chat, r.as_str(), "task-7", true, true)
            .unwrap();
        assert_eq!(
            p.laptop.dev.device_asks[0].status,
            DeviceAskStatus::Completed
        );
    }

    /// Home's fake agent: `text`, then a clean finish.
    fn finish(m: &mut Machine, chat: &str, run: &str, text: &str, now: i64) {
        m.run_event(
            chat,
            run,
            AgentEvent::Text {
                delta: text.into(),
                phase: None,
            },
            now,
        );
        m.run_event(
            chat,
            run,
            AgentEvent::Done {
                summary: String::new(),
            },
            now,
        );
        m.set_run_outcome(
            chat,
            run,
            PeerOutcome {
                kind: PeerOutcomeKind::Finished,
                reason: None,
            },
        );
        m.run_event(
            chat,
            run,
            AgentEvent::Exit {
                code: Some(0),
                duration_ms: 1,
                stderr_tail: String::new(),
                termination: None,
            },
            now,
        );
    }

    /// The person at home types into the thread the laptop's ask ran in; that turn streams to the link's
    /// chat. A thread no ask ran in, or one mapped to a chat home does not host, streams nowhere.
    #[test]
    fn a_turn_typed_in_the_thread_a_laptop_ask_ran_in_streams_to_the_links_chat() {
        let mut p = paired(&MemNetwork::new(), None);
        let chat = p.chat();
        let (_, run) = ask(&mut p, "first ask", Mode::Ask);
        p.home.set_thread_for(&chat, &run.prompt.agent, 42).unwrap();
        p.home.set_thread_for("n999", "claude", 44).unwrap();
        assert_eq!(p.home.tap_chat(42), Some(chat));
        assert_eq!(p.home.tap_chat(43), None, "no ask ran in it");
        assert_eq!(p.home.tap_chat(44), None, "a chat home does not host");
    }

    /// Home's own turn in the link's chat (a line typed in the thread the laptop's ask ran in) comes back
    /// to the laptop as that line and its reply, naming the laptop's thread that asked; the laptop's own ask and home's
    /// answer to it come back as before, not as lines.
    #[test]
    fn homes_own_turn_in_the_links_chat_comes_back_to_the_laptops_asking_thread() {
        let mut p = paired(&MemNetwork::new(), None);
        let chat = p.chat();
        let (_, run) = ask(&mut p, "first ask", Mode::Ask);
        let now = p.now;
        finish(&mut p.home, &chat, &run.run, "first answer", now);
        let r = run.run.clone();
        p.until("the laptop's ask is done", |p| {
            (p.el.iter()).any(|(n, v)| n == "peers://device_done" && v["run"] == r.as_str())
        });
        let now = p.now;
        let own = (p.home)
            .own_run_started(&chat, "claude", "t2", "and the second thing", now)
            .expect("the link's chat carries home's turn");
        finish(&mut p.home, &chat, &own, "second answer", now);
        p.until("the laptop hears home's reply", |p| {
            (p.el.iter()).any(|(n, v)| n == "peers://device_line" && v["role"] == "agent")
        });
        let lines: Vec<Value> = (p.el.iter())
            .filter(|(n, _)| n == "peers://device_line")
            .map(|(_, v)| json!([v["role"], v["text"], v["thread_id"]]))
            .collect();
        assert_eq!(
            lines,
            vec![
                json!(["user", "and the second thing", 7]),
                json!(["agent", "second answer", 7])
            ]
        );
    }

    fn approval(id: &str, label: &str) -> AgentEvent {
        AgentEvent::Approval {
            id: id.into(),
            label: label.into(),
            tool: "mcp__seq__computer".into(),
            input: json!({ "action": "click", "target": { "exe": "notepad.exe" } }),
        }
    }

    fn resolved(id: &str) -> AgentEvent {
        AgentEvent::ApprovalResolved {
            id: id.into(),
            decision: sequence_core::approval::Decision::Deny,
        }
    }

    const NOTEPAD: &str = "Use notepad.exe on Home PC?";

    /// Raised on home, carried by the link, and held on the laptop.
    fn raise(p: &mut Pair, run: &str, id: &str, label: &str) {
        let (chat, now) = (p.chat(), p.now);
        p.home.run_event(&chat, run, approval(id, label), now);
        let want = format!("\"{id}\"");
        p.until("the laptop sees the question", |p| {
            p.el.iter().any(|(n, v)| {
                n == "peers://device_run"
                    && v["run"] == run
                    && v["events"].to_string().contains(&want)
            })
        });
    }

    fn opened(p: &mut Pair) -> usize {
        let e = p.laptop.take_events();
        p.el.extend(e);
        p.el.iter()
            .filter(|(n, _)| n == "peers://device_question")
            .count()
    }

    /// 636: a linked computer's question is held on the asker once, as it was worded, and leaves when resolved; a
    /// resolve of another id or a run this computer did not ask changes nothing.
    #[test]
    fn a_device_question_is_listed_once_and_leaves_when_resolved() {
        let mut p = paired(&MemNetwork::new(), Some(Mode::Auto));
        let chat = p.chat();
        let (_, run) = ask(&mut p, "click in notepad", Mode::Auto);
        assert!(p.laptop.device_questions().is_empty());
        let events = opened(&mut p);
        raise(&mut p, &run.run, "ap1", NOTEPAD);
        let qs = p.laptop.device_questions();
        // Slice 6: in the one list it is an approval whose id names it back.
        let w = qs[0].waiting();
        assert_eq!(
            (w.kind, device_ask(&w.id)),
            ("approval", Some((chat.as_str(), run.run.as_str(), "ap1")))
        );
        assert_eq!(device_ask("card:1:2"), None);
        assert_eq!(
            qs,
            vec![DeviceQuestion {
                chat_id: chat.clone(),
                run: run.run.clone(),
                id: "ap1".into(),
                label: NOTEPAD.into(),
                key: p.home.key().to_hex(),
                name: "Home PC".into(),
                thread_id: Some(7),
                since: qs[0].since,
            }]
        );
        assert_eq!(opened(&mut p), events + 1, "said when it opened");
        p.laptop
            .on_device_stream(&chat, &run.run, &[approval("ap1", NOTEPAD)]);
        assert_eq!(
            p.laptop.device_questions().len(),
            1,
            "the same question again is still one"
        );
        p.laptop
            .on_device_stream(&chat, &run.run, &[resolved("zz")]);
        assert_eq!(
            p.laptop.device_questions().len(),
            1,
            "a resolve of another id"
        );
        p.laptop
            .on_device_stream(&chat, "someone-elses-run", &[approval("ap2", NOTEPAD)]);
        assert_eq!(
            p.laptop.device_questions().len(),
            1,
            "a run this computer did not ask"
        );
        assert_eq!(opened(&mut p), events + 1, "nothing changed, nothing said");
        p.laptop
            .on_device_stream(&chat, &run.run, &[resolved("ap1")]);
        assert!(p.laptop.device_questions().is_empty());
        assert_eq!(opened(&mut p), events + 2, "said when it closed");
        // A reset replays the run: a question it no longer names leaves, one it names and resolves never opens.
        p.laptop
            .on_device_stream(&chat, &run.run, &[approval("ap3", NOTEPAD)]);
        p.laptop.on_device_stream_typed(
            &chat,
            &run.run,
            &[approval("ap4", NOTEPAD), resolved("ap4")],
            None,
            false,
            true,
        );
        assert!(p.laptop.device_questions().is_empty());
    }

    /// 636: the laptop's Allow or Deny on a question it listed decides the runner's real hub, once; an id it never
    /// listed, or a second answer, is refused before a frame leaves.
    #[tokio::test]
    async fn the_askers_allow_or_deny_decides_the_run_once() {
        use sequence_core::approval::{ApprovalHub, Decision};
        let mut p = paired(&MemNetwork::new(), Some(Mode::Auto));
        let chat = p.chat();
        let (hub, mut asks) = ApprovalHub::new(Mode::Auto);
        let mut decided = Vec::new();
        for allow in [true, false] {
            let (_, run) = ask(&mut p, "click in notepad", Mode::Auto);
            hub.set_run_device(&run.run, Mode::Auto, 60_000, Some("Home PC"));
            let input = json!({ "action": "click", "target": { "exe": "notepad.exe" } });
            let (h, r) = (hub.clone(), run.run.clone());
            let call =
                tokio::spawn(async move { h.ask_person(&r, "mcp__seq__computer", input).await });
            tokio::task::yield_now().await;
            let q = asks.recv().await.unwrap();
            raise(&mut p, &run.run, &q.id, &q.label);
            assert_eq!(p.laptop.device_questions()[0].id, q.id);
            p.laptop
                .answer_device_question(&chat, &run.run, &q.id, allow)
                .unwrap();
            assert!(
                p.laptop.device_questions().is_empty(),
                "answered, it leaves the list"
            );
            assert_eq!(
                p.laptop
                    .answer_device_question(&chat, &run.run, &q.id, true),
                Err(QUESTION_GONE.to_string()),
                "a second answer"
            );
            assert_eq!(
                p.laptop
                    .answer_device_question(&chat, &run.run, "never-shown", true),
                Err(QUESTION_GONE.to_string()),
                "an id never shown"
            );
            p.until("home takes the laptop's answer", |p| {
                p.eh.iter()
                    .any(|(n, v)| n == "peers://device_answer" && v["id"] == q.id.as_str())
            });
            p.run(20);
            let answers = p.home.take_device_answers();
            assert_eq!(
                answers,
                vec![(q.id.clone(), allow)],
                "exactly one answer reached the runner"
            );
            for (id, allow) in answers {
                hub.respond(
                    &id,
                    if allow {
                        Decision::Allow
                    } else {
                        Decision::Deny
                    },
                );
            }
            decided.push(call.await.unwrap());
        }
        assert_eq!(decided, vec![Decision::Allow, Decision::Deny]);
        assert_eq!(
            p.eh.iter()
                .filter(|(n, _)| n == "peers://device_answer")
                .count(),
            2
        );
        assert!(
            !p.eh
                .iter()
                .any(|(n, v)| n == "peers://notice"
                    && v["notice"].to_string().contains("did not match")),
            "no frame for an id never shown or answered twice"
        );
    }

    /// 636: a question that cannot be shown whole, or one past the bound, is a No to the runner at once with a notice;
    /// a valid one beside them is listed; an id outside the protocol's alphabet sends nothing.
    #[test]
    fn a_question_that_cannot_be_shown_is_denied_at_once() {
        let mut p = paired(&MemNetwork::new(), Some(Mode::Auto));
        let (_, run) = ask(&mut p, "click in notepad", Mode::Auto);
        let long = "a".repeat(201);
        let bad = [
            "Use notepad.exe\non Home PC?",
            "Use x\u{202e}gpj.exe on Home PC?",
            "Use x\u{2028}y on Home PC?",
            "Use x\u{E0041} on Home PC?",
            "Use soft\u{00AD}ware on Home PC?",
            "Use x\u{2063}y on Home PC?",
            "Use notepad.exe on Home PC?\n",
            "",
            long.as_str(),
        ];
        for (i, label) in bad.iter().enumerate() {
            raise(&mut p, &run.run, &format!("bad{i}"), label);
        }
        raise(&mut p, &run.run, "", NOTEPAD);
        let fit = &"a".repeat(200);
        for i in 1..=MAX_DEVICE_QUESTIONS + 1 {
            raise(
                &mut p,
                &run.run,
                &format!("q{i}"),
                if i == 1 { fit } else { NOTEPAD },
            );
        }
        let listed: Vec<String> = p
            .laptop
            .device_questions()
            .into_iter()
            .map(|q| q.id)
            .collect();
        let want: Vec<String> = (1..=MAX_DEVICE_QUESTIONS)
            .map(|i| format!("q{i}"))
            .collect();
        assert_eq!(
            listed, want,
            "the valid ones up to the bound, 200 characters included"
        );
        let mut denied: Vec<String> = (0..bad.len()).map(|i| format!("bad{i}")).collect();
        denied.push(format!("q{}", MAX_DEVICE_QUESTIONS + 1));
        p.until("home takes every No", |p| {
            p.eh.iter()
                .filter(|(n, _)| n == "peers://device_answer")
                .count()
                >= denied.len()
        });
        p.run(20);
        let answers = p.home.take_device_answers();
        assert_eq!(
            answers,
            denied
                .iter()
                .map(|id| (id.clone(), false))
                .collect::<Vec<_>>()
        );
        let notices =
            p.el.iter()
                .filter(|(n, v)| {
                    n == "peers://notice" && v["notice"].to_string().contains("could not be shown")
                })
                .count();
        assert_eq!(notices, denied.len());
    }

    /// 636: a question ends with its run (a terminal stream, the link's chat ending) and with its link; after that it
    /// cannot be answered and no frame leaves.
    #[test]
    fn questions_end_with_their_run_and_their_link() {
        let mut p = paired(&MemNetwork::new(), Some(Mode::Auto));
        let chat = p.chat();
        let mut runs = Vec::new();
        for id in ["ap1", "ap2", "ap3"] {
            let (_, run) = ask(&mut p, "click in notepad", Mode::Auto);
            raise(&mut p, &run.run, id, NOTEPAD);
            runs.push(run.run);
        }
        assert_eq!(p.laptop.device_questions().len(), 3);
        let exit = AgentEvent::Exit {
            code: Some(0),
            duration_ms: 1,
            stderr_tail: String::new(),
            termination: None,
        };
        p.laptop.on_device_stream(&chat, &runs[0], &[exit]);
        let left = |p: &Pair| {
            p.laptop
                .device_questions()
                .into_iter()
                .map(|q| q.id)
                .collect::<Vec<_>>()
        };
        assert_eq!(
            left(&p),
            ["ap2", "ap3"],
            "a terminal stream ends its run's question"
        );
        assert_eq!(
            p.laptop
                .answer_device_question(&chat, &runs[0], "ap1", true),
            Err(QUESTION_GONE.into())
        );
        // The run turns terminal without a stream (as an unlink makes it): its question goes with it.
        let r = p
            .laptop
            .dev
            .runs
            .get_mut(&(chat.clone(), runs[1].clone()))
            .unwrap();
        r.phase = DeviceRunPhase::Terminal {
            outcome: PeerOutcome {
                kind: PeerOutcomeKind::Unknown,
                reason: None,
            },
            text: String::new(),
            authoritative: false,
            retry_at: std::time::Instant::now(),
            retry_count: 0,
        };
        assert_eq!(
            left(&p),
            ["ap3"],
            "a run that is not streaming lists nothing"
        );
        assert_eq!(
            p.laptop
                .answer_device_question(&chat, &runs[1], "ap2", true),
            Err(QUESTION_GONE.into())
        );
        let home = p.home.key().to_hex();
        assert!(p.laptop.unlink(&home, p.now).unwrap());
        assert!(
            p.laptop.device_questions().is_empty(),
            "an unlink ends them all"
        );
        assert_eq!(
            p.laptop
                .answer_device_question(&chat, &runs[2], "ap3", true),
            Err(QUESTION_GONE.into())
        );
        p.run(30);
        assert!(
            p.home.take_device_answers().is_empty(),
            "no answer left the laptop"
        );
        assert!(!p.eh.iter().any(|(n, _)| n == "peers://device_answer"));
    }

    /// 636 (review F4): a link the peer layer ended before this computer handled it (the other computer's unlink, a
    /// circle change) lists nothing at once, and its question cannot be answered.
    #[test]
    fn a_question_leaves_when_its_link_ends_without_an_unlink_here() {
        let mut p = paired(&MemNetwork::new(), Some(Mode::Auto));
        let chat = p.chat();
        let (_, run) = ask(&mut p, "click in notepad", Mode::Auto);
        raise(&mut p, &run.run, "ap1", NOTEPAD);
        assert_eq!(p.laptop.device_questions().len(), 1);
        let home = p.home.key();
        assert!(p.laptop.social.unlink_device(&home, p.now));
        assert!(
            p.laptop
                .dev
                .runs
                .contains_key(&(chat.clone(), run.run.clone())),
            "the run is still held here"
        );
        assert!(
            p.laptop.device_questions().is_empty(),
            "a computer no longer linked asks nothing"
        );
        assert_eq!(
            p.laptop
                .answer_device_question(&chat, &run.run, "ap1", true),
            Err(QUESTION_GONE.into())
        );
        p.run(30);
        assert!(p.home.take_device_answers().is_empty(), "no answer left");
    }

    /// 636 (review F6): an answer that cannot leave (the computer is offline) says so and keeps its question, so the
    /// row stays; once the computer is back the same question is answered once.
    #[test]
    fn an_answer_that_cannot_leave_keeps_its_question() {
        use seq_peer::transport::LinkEvent;
        let mut p = paired(&MemNetwork::new(), Some(Mode::Auto));
        let chat = p.chat();
        let (_, run) = ask(&mut p, "click in notepad", Mode::Auto);
        raise(&mut p, &run.run, "ap1", NOTEPAD);
        let home = p.home.key();
        p.laptop.social.on_link(LinkEvent::PeerDown(home));
        assert_eq!(
            p.laptop
                .answer_device_question(&chat, &run.run, "ap1", true),
            Err(ANSWER_NOT_SENT.into())
        );
        assert_eq!(
            p.laptop.device_questions().len(),
            1,
            "not sent: the question stays"
        );
        assert!(
            p.laptop
                .device_approve(&chat, &run.run, "ap1", true)
                .is_err(),
            "the raw command does not say Ok for a frame that cannot leave"
        );
        p.laptop.social.on_link(LinkEvent::PeerUp(home));
        p.laptop
            .answer_device_question(&chat, &run.run, "ap1", true)
            .unwrap();
        p.until("home takes the answer", |p| {
            p.eh.iter().any(|(n, _)| n == "peers://device_answer")
        });
        p.run(20);
        assert_eq!(
            p.home.take_device_answers(),
            vec![("ap1".to_string(), true)]
        );
    }

    /// 636 (review F3): blank padding or stacked marks could push the end of a question ("on Home PC?") behind the
    /// row's ellipsis. Between words only one plain space; at most [`MAX_MARKS`] combining marks on a character.
    /// Every Unicode space is tried, and 2000 generated questions with and without one fault.
    #[test]
    fn a_question_is_spaced_by_single_plain_spaces_and_few_marks() {
        let blanks: Vec<char> = (0..=0x10FFFF_u32)
            .filter_map(char::from_u32)
            .filter(|c| (c.is_whitespace() && *c != ' ') || *c == '\u{2800}')
            .collect();
        assert!(blanks.len() >= 25, "{blanks:?}");
        for c in &blanks {
            for s in [
                format!("Use notepad.exe{c}on Home PC?"),
                format!("Use notepad.exe {c} on Home PC?"),
                format!("Use notepad.exe{} on Home PC?", c.to_string().repeat(60)),
            ] {
                assert!(!showable(&s), "U+{:04X} refused: {s:?}", *c as u32);
            }
        }
        for k in 2..=60 {
            let s = format!("Use notepad.exe{}on Home PC?", " ".repeat(k));
            assert!(!showable(&s), "{k} spaces in a row");
        }
        assert!(
            showable(" Use notepad.exe on Home PC? "),
            "the ends are trimmed"
        );
        let marks = [
            '\u{301}', '\u{36F}', '\u{489}', '\u{5B4}', '\u{64E}', '\u{E49}', '\u{F71}',
            '\u{1AB0}', '\u{1DC0}', '\u{20DD}', '\u{FE20}',
        ];
        for m in marks {
            for k in 0..=MAX_MARKS + 8 {
                let s = format!("Use note{}pad.exe on Home PC?", m.to_string().repeat(k));
                assert_eq!(showable(&s), k <= MAX_MARKS, "{k} x U+{:04X}", m as u32);
            }
        }
        // Generated: words of letters from several scripts, each letter with up to MAX_MARKS marks, joined by single
        // spaces, are shown; the same with one blank, one double space or one stack too many are not.
        let mut seed = 0x2545_f491_4f6c_dd1d_u64;
        let mut next = |n: usize| {
            seed ^= seed << 13;
            seed ^= seed >> 7;
            seed ^= seed << 17;
            (seed % n as u64) as usize
        };
        let letters = ['a', 'Z', '7', '.', 'é', 'ж', 'ש', 'ب', 'ก', 'न', '中', 'ü'];
        for _ in 0..2000 {
            let words: Vec<String> = (0..1 + next(6))
                .map(|_| {
                    (0..1 + next(6))
                        .map(|_| {
                            let mut l = letters[next(letters.len())].to_string();
                            for _ in 0..next(MAX_MARKS + 1) {
                                l.push(marks[next(marks.len())]);
                            }
                            l
                        })
                        .collect()
                })
                .collect();
            let good = words.join(" ");
            assert!(showable(&good), "{good:?}");
            let at = next(words.len());
            let bad = match next(3) {
                0 => {
                    let mut w = words.clone();
                    w[at].push(blanks[next(blanks.len())]);
                    w.push("x".into());
                    w.join(" ")
                }
                1 => format!("{}  x", words.join(" ")),
                _ => {
                    let mut w = words.clone();
                    w[at].extend(std::iter::repeat_n(marks[next(marks.len())], MAX_MARKS + 1));
                    w.join(" ")
                }
            };
            assert!(!showable(&bad), "{bad:?}");
        }
    }

    /// 636 (review N2): every combining mark counts, whatever its script. 170 of one the old hand list did not name
    /// on one letter are refused and denied at once, as is three it named and one it did not, over and over; a
    /// character carries three marks and no more, Tibetan's included.
    #[test]
    fn stacked_marks_of_any_script_are_refused() {
        let mut p = paired(&MemNetwork::new(), Some(Mode::Auto));
        let (_, run) = ask(&mut p, "click in notepad", Mode::Auto);
        let marks = [
            '\u{2DE0}',
            '\u{A670}',
            '\u{1CD0}',
            '\u{8E4}',
            '\u{730}',
            '\u{A8E0}',
            '\u{17CB}',
            '\u{1036}',
            '\u{9BC}',
            '\u{FB1E}',
            '\u{1D165}',
            '\u{1E000}',
            '\u{135D}',
            '\u{7EB}',
        ];
        let mut denied = Vec::new();
        for (i, m) in marks.iter().enumerate() {
            let label = format!("Use n{}otepad.exe on Home PC?", m.to_string().repeat(170));
            assert!(label.chars().count() <= 200);
            assert!(!showable(&label), "170 x U+{:04X}", *m as u32);
            if i < MAX_DEVICE_QUESTIONS {
                raise(&mut p, &run.run, &format!("z{i}"), &label);
                denied.push((format!("z{i}"), false));
            }
        }
        assert!(
            p.laptop.device_questions().is_empty(),
            "none is a Needs you row"
        );
        p.until("home takes every No", |p| {
            p.eh.iter()
                .filter(|(n, _)| n == "peers://device_answer")
                .count()
                >= denied.len()
        });
        p.run(20);
        assert_eq!(p.home.take_device_answers(), denied);
        let thirty = format!("Use n{}otepad.exe on Home PC?", "\u{2DE0}".repeat(30));
        assert!(!showable(&thirty), "30 x U+2DE0");
        let mixed: String = (0..40).map(|_| "\u{301}\u{301}\u{301}\u{2DE0}").collect();
        assert!(
            !showable(&format!("Use n{mixed} on Home PC?")),
            "no mark resets the count"
        );
        for m in [
            '\u{301}', '\u{2DE0}', '\u{F18}', '\u{F19}', '\u{F35}', '\u{F37}', '\u{F39}',
        ] {
            let on = |k: usize| format!("Use n{}otepad.exe on Home PC?", m.to_string().repeat(k));
            assert!(showable(&on(3)), "3 x U+{:04X}", m as u32);
            assert!(!showable(&on(4)), "4 x U+{:04X}", m as u32);
        }
    }

    /// 636 (review N2): what draws nothing anyone can read is refused, one or many: the object replacement character,
    /// private use, unassigned code points and noncharacters, and the default ignorables (the Hangul fillers too).
    #[test]
    fn a_blank_unassigned_or_private_character_is_refused() {
        for (what, c) in [
            ("object replacement", '\u{FFFC}'),
            ("private use", '\u{E000}'),
            ("plane 15 private use", '\u{F0000}'),
            ("plane 16 private use", '\u{10FFFD}'),
            ("unassigned", '\u{378}'),
            ("noncharacter", '\u{2FFFE}'),
            ("invisible plus", '\u{2064}'),
            ("Hangul filler", '\u{3164}'),
            ("halfwidth Hangul filler", '\u{FFA0}'),
            ("choseong filler", '\u{115F}'),
        ] {
            for n in [1, 150] {
                let s = format!("Use notepad.exe{} on Home PC?", c.to_string().repeat(n));
                assert!(!showable(&s), "{what} x{n}");
            }
        }
        assert!(showable("Use notepad.exe on Home PC?"));
    }

    /// 636 (review N4): a question whose id the link would refuse to answer is never a row (one nothing could
    /// answer); no frame leaves for it and the runner's hold denies it. A good id beside it is listed.
    #[test]
    fn a_question_the_link_cannot_answer_is_never_listed() {
        let mut p = paired(&MemNetwork::new(), Some(Mode::Auto));
        let chat = p.chat();
        let (_, run) = ask(&mut p, "click in notepad", Mode::Auto);
        raise(&mut p, &run.run, "ap@1", NOTEPAD);
        assert!(
            p.laptop.device_questions().is_empty(),
            "an id the link refuses is no row"
        );
        assert_eq!(
            p.laptop
                .answer_device_question(&chat, &run.run, "ap@1", true),
            Err(QUESTION_GONE.into())
        );
        raise(&mut p, &run.run, "ap1", NOTEPAD);
        assert_eq!(p.laptop.device_questions().len(), 1, "a good id is");
        p.run(30);
        assert!(p.home.take_device_answers().is_empty(), "nothing left");
    }

    /// 636 (review N3, review32 F3): an answer queued while the computer looked online, then lost with its link (the
    /// transport dropped it), is sent again once that link is back; its question is never listed again, so no second
    /// answer can contradict one that did arrive. An answer made after a down is not sent again for it.
    #[test]
    fn an_answer_lost_with_its_link_is_sent_again() {
        use seq_peer::transport::{
            LinkEvent, LinkStatus, Received, Route, Transport, TransportError,
        };
        struct Dead(seq_peer::KeyId);
        impl Transport for Dead {
            fn local(&self) -> seq_peer::KeyId {
                self.0
            }
            fn send(&mut self, _: &Route, _: Vec<u8>) -> Result<(), TransportError> {
                Err(TransportError::Offline)
            }
            fn try_recv(&mut self) -> Option<Received> {
                None
            }
            fn status(&self) -> LinkStatus {
                LinkStatus::Offline
            }
        }
        let mut p = paired(&MemNetwork::new(), Some(Mode::Auto));
        let chat = p.chat();
        let (_, run) = ask(&mut p, "click in notepad", Mode::Auto);
        raise(&mut p, &run.run, "ap1", NOTEPAD);
        let home = p.home.key();
        assert!(p.laptop.social.can_send(&home), "online at the check");
        p.laptop
            .answer_device_question(&chat, &run.run, "ap1", false)
            .unwrap();
        assert!(
            p.laptop.device_questions().is_empty(),
            "answered, it leaves"
        );
        let me = p.laptop.key();
        p.laptop.social.flush(&mut Dead(me));
        p.run(60);
        assert!(p.home.take_device_answers().is_empty(), "the No never left");
        // Expectation changed by review32 F3: the lost answer is sent again; its question no longer comes back (a
        // second answer could contradict one that did arrive). Review40 Q11: not even while the link is down, before
        // the pump that sends it again.
        let said = opened(&mut p);
        p.laptop.social.on_link(LinkEvent::PeerDown(home));
        assert!(
            p.laptop.device_questions().is_empty(),
            "the link down: not listed again"
        );
        assert_eq!(
            p.laptop
                .answer_device_question(&chat, &run.run, "ap1", true),
            Err(QUESTION_GONE.into()),
            "the link down: nothing can answer it again"
        );
        p.laptop.social.on_link(LinkEvent::PeerUp(home));
        assert!(
            p.laptop.device_questions().is_empty(),
            "back, before the pump: not listed again"
        );
        p.until("home takes the No sent again", |p| {
            p.eh.iter().any(|(n, _)| n == "peers://device_answer")
        });
        p.run(20);
        assert_eq!(
            p.home.take_device_answers(),
            vec![("ap1".to_string(), false)],
            "the same No, once"
        );
        assert!(
            p.laptop.device_questions().is_empty(),
            "its question is not listed again"
        );
        assert_eq!(opened(&mut p), said, "nor said");
        assert_eq!(
            p.laptop
                .answer_device_question(&chat, &run.run, "ap1", true),
            Err(QUESTION_GONE.into()),
            "nothing can answer it again"
        );
        raise(&mut p, &run.run, "ap2", NOTEPAD);
        p.laptop
            .answer_device_question(&chat, &run.run, "ap2", true)
            .unwrap();
        p.run(60);
        assert_eq!(
            p.home.take_device_answers(),
            vec![("ap2".to_string(), true)],
            "an answer after the down goes once"
        );
        p.eh.clear();
        p.laptop.social.on_link(LinkEvent::Down);
        p.laptop.social.on_link(LinkEvent::PeerUp(home));
        p.until("home takes both again", |p| {
            p.eh.iter()
                .filter(|(n, _)| n == "peers://device_answer")
                .count()
                == 2
        });
        let mut again = p.home.take_device_answers();
        again.sort();
        assert_eq!(
            again,
            vec![("ap1".to_string(), false), ("ap2".to_string(), true)],
            "the whole network going down counts too, and each answer stays as it was given"
        );
        assert!(p.laptop.device_questions().is_empty());
    }

    /// Review32 F3: the link flaps after an Allow that did reach the runner (it has not resolved it yet). The question
    /// never comes back, so no later answer can say otherwise; the runner only ever takes that Allow.
    #[test]
    fn a_flap_never_lists_a_delivered_answer_again() {
        use seq_peer::transport::LinkEvent;
        let mut p = paired(&MemNetwork::new(), Some(Mode::Auto));
        let chat = p.chat();
        let (_, run) = ask(&mut p, "click in notepad", Mode::Auto);
        raise(&mut p, &run.run, "ap1", NOTEPAD);
        let home = p.home.key();
        p.laptop
            .answer_device_question(&chat, &run.run, "ap1", true)
            .unwrap();
        p.until("home takes the Allow", |p| {
            p.eh.iter().any(|(n, _)| n == "peers://device_answer")
        });
        assert_eq!(
            p.home.take_device_answers(),
            vec![("ap1".to_string(), true)]
        );
        for i in 0..5 {
            p.laptop.social.on_link(LinkEvent::PeerDown(home));
            // Review40 Q11: while the link is down, before any pump, it is not listed either.
            assert!(
                p.laptop.device_questions().is_empty(),
                "flap {i}, the link down: not listed again"
            );
            p.laptop.social.on_link(LinkEvent::PeerUp(home));
            assert!(
                p.laptop.device_questions().is_empty(),
                "flap {i}, back before the pump: not listed again"
            );
            p.run(5);
            assert!(
                p.laptop.device_questions().is_empty(),
                "flap {i}: not listed again"
            );
            assert_eq!(
                p.laptop
                    .answer_device_question(&chat, &run.run, "ap1", false),
                Err(QUESTION_GONE.into()),
                "flap {i}: a Deny now answers nothing"
            );
            p.run(40);
            let got = p.home.take_device_answers();
            assert!(
                got.iter().all(|a| *a == ("ap1".to_string(), true)),
                "flap {i}: the runner only ever takes the Allow: {got:?}"
            );
        }
    }

    /// Review32 F2: a reset that names an open id with other words changes what the row says, so it is said
    /// (`peers://device_question`): Home reloads, and a sheet open on the old words closes.
    #[test]
    fn a_reset_that_rewords_an_open_question_is_said() {
        let mut p = paired(&MemNetwork::new(), Some(Mode::Auto));
        let chat = p.chat();
        let (_, run) = ask(&mut p, "click in notepad", Mode::Auto);
        raise(&mut p, &run.run, "ap1", NOTEPAD);
        let before = opened(&mut p);
        let cmd = "Use cmd.exe on Home PC?";
        p.laptop.on_device_stream_typed(
            &chat,
            &run.run,
            &[approval("ap1", cmd)],
            None,
            false,
            true,
        );
        let qs = p.laptop.device_questions();
        assert_eq!(
            qs.iter().map(|q| q.label.as_str()).collect::<Vec<_>>(),
            [cmd]
        );
        assert_eq!(opened(&mut p), before + 1, "the new words are said");
        p.laptop.on_device_stream_typed(
            &chat,
            &run.run,
            &[approval("ap1", cmd)],
            None,
            false,
            true,
        );
        assert_eq!(
            opened(&mut p),
            before + 1,
            "the same words again: nothing to say"
        );
    }

    /// 636: an answer is queued only when it can leave. While the computer is offline here, the No for a question that
    /// cannot be shown is not queued (its hold there denies it); with this computer's outbox full the person's answer
    /// says it was not sent and the question stays.
    #[test]
    fn an_answer_is_queued_only_when_it_can_leave() {
        use seq_peer::transport::LinkEvent;
        let mut p = paired(&MemNetwork::new(), Some(Mode::Auto));
        let chat = p.chat();
        let (_, run) = ask(&mut p, "click in notepad", Mode::Auto);
        let home = p.home.key();
        p.laptop.social.on_link(LinkEvent::PeerDown(home));
        raise(&mut p, &run.run, "bad", "Use x\u{202e}gpj.exe on Home PC?");
        p.run(30);
        assert!(
            p.home.take_device_answers().is_empty(),
            "the No was not queued while offline"
        );
        p.laptop.social.on_link(LinkEvent::PeerUp(home));
        raise(&mut p, &run.run, "ap1", NOTEPAD);
        for i in 0..seq_peer::social::OUT_QUEUE {
            p.laptop
                .social
                .device_answer(home, &chat, &run.run, &format!("x{i}"), false);
        }
        assert!(!p.laptop.social.can_send(&home), "the outbox is full");
        assert_eq!(
            p.laptop
                .answer_device_question(&chat, &run.run, "ap1", true),
            Err(ANSWER_NOT_SENT.into())
        );
        assert_eq!(p.laptop.device_questions().len(), 1, "the question stays");
    }

    /// 636 (review N5): a reset that names a listed id with other words is another question: the old words leave and
    /// the new ones are listed; the same words again keep the question as it was.
    #[test]
    fn a_reset_naming_an_id_with_other_words_lists_the_new_words() {
        let mut p = paired(&MemNetwork::new(), Some(Mode::Auto));
        let chat = p.chat();
        let (_, run) = ask(&mut p, "click in notepad", Mode::Auto);
        raise(&mut p, &run.run, "ap1", NOTEPAD);
        let cmd = "Use cmd.exe on Home PC?";
        p.laptop.on_device_stream_typed(
            &chat,
            &run.run,
            &[approval("ap1", cmd)],
            None,
            false,
            true,
        );
        let qs = p.laptop.device_questions();
        let labels: Vec<&str> = qs.iter().map(|q| q.label.as_str()).collect();
        assert_eq!(labels, [cmd], "the words now asked");
        p.laptop.on_device_stream_typed(
            &chat,
            &run.run,
            &[approval("ap1", cmd)],
            None,
            false,
            true,
        );
        assert_eq!(p.laptop.device_questions(), qs, "the same words: as it was");
    }

    /// A device run's screen frame: the runner offers it as a blob of the link's chat, the asker pulls it and
    /// saves it where the side thread's card reads frames; a machine that is not the asker is sent nothing (540).
    #[test]
    fn a_device_runs_screen_frame_reaches_the_asker_as_a_blob() {
        let net = MemNetwork::new();
        let mut p = paired(&net, Some(Mode::Auto));
        let home_frames = tempfile::tempdir().unwrap();
        let laptop_frames = tempfile::tempdir().unwrap();
        p.home.set_device_frames(Some(home_frames.path().into()));
        p.laptop
            .set_device_frames(Some(laptop_frames.path().into()));
        // A third computer on the same network is no member of the link's chat.
        let mut other = machine(&net, "Rae");
        other.acknowledge(T0).unwrap();
        let chat = p.chat();
        let (_sent, run) = ask(&mut p, "look at my screen", Mode::Ask);
        // A screenshot call on the fake screen, framed like the runner's emit does it (commands.rs).
        let screen = crate::computer::fake::FakeScreen::with(vec![crate::computer::fake::win(
            7,
            "notepad.exe",
            100,
            50,
            800,
            600,
        )]);
        let c = crate::computer::Computer::new(screen, Vec::new, home_frames.path().into());
        let prepared = c
            .prepare(
                &run.run,
                &json!({"action": "screenshot", "target": {"app": "notepad"}}),
            )
            .unwrap();
        let done = c.execute(&prepared).unwrap();
        let mut card = done.card.expect("a screenshot saves a frame and a card");
        let frame = card["frame"].as_u64().unwrap();
        let png = std::fs::read(
            home_frames
                .path()
                .join(&run.run)
                .join(format!("{frame}.png")),
        )
        .unwrap();
        let hash = p
            .home
            .offer_screen_frame(&chat, &run.run, &card, p.now)
            .expect("the frame is offered into the link's chat");
        assert!(
            p.home
                .offer_screen_frame(&chat, "a-run-the-card-does-not-name", &card, p.now)
                .is_none(),
            "a card naming another run's frame is refused"
        );
        card["hash"] = json!(hash);
        p.home.run_event(
            &chat,
            &run.run,
            AgentEvent::Widget {
                kind: "screen".into(),
                data: card,
            },
            p.now,
        );
        p.until(
            "the asker holds the frame's bytes under the sender's hash",
            |p| {
                p.laptop
                    .joined_session(&chat)
                    .and_then(|s| s.file(&hash))
                    .is_some()
            },
        );
        assert_eq!(
            p.laptop
                .joined_session(&chat)
                .and_then(|s| s.file(&hash))
                .unwrap(),
            png.as_slice(),
            "the same bytes the runner saved"
        );
        // The next stream event saves them where the side thread's card reads frames.
        p.home.run_event(
            &chat,
            &run.run,
            AgentEvent::Text {
                delta: "your screen".into(),
                phase: None,
            },
            p.now,
        );
        p.until("the frame lands where the card reads it", |p| {
            p.el.iter().any(|(n, _)| n == "peers://device_frame")
        });
        let saved = laptop_frames
            .path()
            .join(&run.run)
            .join(format!("{frame}.png"));
        assert_eq!(std::fs::read(&saved).unwrap(), png);
        for _ in 0..30 {
            p.now += 20;
            other.pump(p.now).unwrap();
        }
        assert!(
            other.hosted(&chat).is_none() && other.joined_session(&chat).is_none(),
            "the link's chat is not on it"
        );
        assert!(
            !other
                .take_events()
                .iter()
                .any(|(_, v)| v.to_string().contains(&chat) || v.to_string().contains(&hash)),
            "a machine that is not the asker is sent nothing of the run or its frames"
        );
    }

    #[test]
    fn host_startup_failure_sends_a_terminal_failure_to_the_device_asker() {
        let mut p = paired(&MemNetwork::new(), Some(Mode::Auto));
        let (sent, run) = ask(&mut p, "check the nightly build", Mode::Auto);
        let chat = sent["chat_id"].as_str().unwrap();
        p.home.run_event(
            chat,
            &run.run,
            AgentEvent::Text {
                delta: "partial answer must not be posted".into(),
                phase: None,
            },
            p.now,
        );
        p.home
            .run_failed(chat, &run.run, "thread creation failed", p.now);
        assert!(
            !p.home
                .hosted(chat)
                .unwrap()
                .log_after(0)
                .iter()
                .any(|entry| entry.entry.contains("partial answer must not be posted")),
            "setup failure discards partial streamed text instead of posting it as a chat answer"
        );
        p.until("the laptop receives a startup failure receipt", |p| {
            p.el.iter().any(|(name, value)| {
                name == "peers://device_done" && value["run"] == run.run && value["ok"] == false
            })
        });
        let event =
            p.el.iter()
                .find(|(name, value)| name == "peers://device_done" && value["run"] == run.run)
                .unwrap()
                .1
                .clone();
        assert_eq!(event["authoritative"], true);
        assert_eq!(
            p.laptop.dev.device_asks[0].status,
            DeviceAskStatus::Running,
            "the People status waits for the local child Store receipt"
        );
        p.laptop
            .device_receipt_committed(chat, &run.run, "task-7", false, true)
            .unwrap();
        assert_eq!(p.laptop.dev.device_asks[0].status, DeviceAskStatus::Failed);
    }

    /// Unlink on either side ends it on both; the parting key stays reachable only until its unlink has gone; an ask
    /// after that is refused, and a prompt in the link's chat from a key that is not the linked one does not run.
    #[test]
    fn an_unlink_cuts_the_link_off_on_both_and_an_unpaired_key_reaches_nothing() {
        let mut p = paired(&MemNetwork::new(), Some(Mode::Auto));
        let chat = p.chat();
        let (lk, hk) = (p.laptop.key(), p.home.key());
        // The control first: a prompt from the linked laptop with no mode asked runs, at Ask.
        let mut prompt = seq_peer::prompt::PeerPrompt {
            chat_id: chat.clone(),
            message_id: "x-1".into(),
            agent: "claude".into(),
            from: "bo".into(),
            from_name: "Bo".into(),
            from_key: lk,
            billed_to: "rae".into(),
            text: "run this".into(),
            hops: 0,
            own: false,
            chain: vec!["bo".into()],
            origin_unknown: false,
            root_run: String::new(),
            settings: seq_peer::prompt::RunSettings {
                mode: Mode::Skip,
                model: None,
                effort: None,
            },
            pilot_envelope: None,
        };
        assert!(p.home.device_place(&mut prompt).is_some());
        assert_eq!(prompt.settings.mode, Mode::Ask, "no mode asked for it: Ask");
        // Any other key in the link's chat: it does not run.
        prompt.from_key = seq_peer::id::Identity::from_seed(&[9; 32]).key();
        assert!(p.home.device_place(&mut prompt).is_none());
        // The laptop removes the link.
        assert!(p.laptop.unlink(&hk.to_hex(), p.now).unwrap());
        assert!(p.laptop.devices()["devices"].as_array().unwrap().is_empty());
        assert!(!p.laptop.has_chat(&chat));
        assert!(
            p.laptop.allows(&hk),
            "kept reachable until the unlink has gone"
        );
        p.until("home hears it", |p| {
            p.home.devices()["devices"].as_array().unwrap().is_empty()
        });
        p.run(5);
        assert!(!p.home.has_chat(&chat), "the link's chat ended on the host");
        assert!(!p.laptop.allows(&hk), "forbidden once the unlink was sent");
        assert!(!p.home.allows(&lk));
        assert_eq!(
            p.laptop
                .device_ask(
                    &hk.to_hex(),
                    "claude",
                    "still there?",
                    Mode::Auto,
                    None,
                    None,
                    p.now
                )
                .unwrap_err(),
            "unlinked"
        );
        assert!(p.laptop.device_approve(&chat, "r", "ap1", true).is_err());
        assert!(p
            .eh
            .iter()
            .any(|(n, v)| n == "peers://device" && v["linked"] == false));
    }

    /// Three computers on the in-memory network, pumped together: the home computer, a laptop and a phone.
    struct Trio {
        m: Vec<Machine>,
        now: i64,
        events: Vec<Vec<(String, Value)>>,
        /// Each computer's person says yes to every computer whose yes waits there as soon as it is asked (840).
        yes_here: bool,
    }

    impl Trio {
        fn new(net: &MemNetwork) -> Trio {
            let mut m = vec![];
            for name in ["Home PC", "Laptop", "Phone"] {
                let mut x = machine(net, "Rae");
                x.acknowledge(T0).unwrap();
                x.set_device_name(name);
                x.choose_device_folder(std::env::temp_dir(), T0).unwrap();
                m.push(x);
            }
            Trio {
                m,
                now: T0,
                events: vec![vec![]; 3],
                yes_here: true,
            }
        }
        fn run(&mut self, rounds: usize) {
            for _ in 0..rounds {
                self.now += 20;
                for (i, x) in self.m.iter_mut().enumerate() {
                    x.pump(self.now).unwrap();
                    if self.yes_here {
                        yes_to_held(x, self.now);
                    }
                    self.events[i].extend(x.take_events());
                }
            }
        }
        fn until(&mut self, what: &str, done: impl Fn(&Trio) -> bool) {
            for _ in 0..1500 {
                if done(self) {
                    return;
                }
                self.run(1);
            }
            panic!("never happened: {what}");
        }
        /// `maker` shows a device code, `joiner` uses it, `maker` says yes after both show one number.
        fn pair(&mut self, maker: usize, joiner: usize) {
            let code = self.m[maker].device_code(self.now).unwrap();
            assert!(code.link.ends_with(&code.code) && code.qr.len() == 29);
            let now = self.now;
            let (lo, hi) = self.m.split_at_mut(maker.max(joiner));
            let (mk, jn) = if maker < joiner {
                (&mut lo[maker], &mut hi[0])
            } else {
                (&mut hi[0], &mut lo[joiner])
            };
            let r = jn
                .redeem_blocking(&code.link, true, now, || mk.pump(now).unwrap())
                .unwrap();
            assert_eq!(r["reply"], "pending", "{r}");
            self.run(3);
            let wait = self.m[maker].device_list().waiting;
            assert_eq!(wait.len(), 1, "{wait:?}");
            assert_eq!(
                wait[0].pair_number,
                self.m[maker].pair_number_with(&self.m[joiner].key())
            );
            self.m[maker]
                .approve_join(&wait[0].request, true, self.now)
                .unwrap();
            self.now += REDEEM_RETRY_MS;
            self.until("the joiner is linked", |t| {
                t.m[joiner].social.is_device(&t.m[maker].key())
            });
        }
    }

    /// The person on `m` checks the number on both screens and says yes to every computer whose yes has waited there
    /// through the held window (840): a person takes a moment to compare, and the 757 orders run while yeses are held.
    fn yes_to_held(m: &mut Machine, now: i64) {
        let ready = (m.dev.held.iter()).filter(|h| now >= h.at + HELD_WINDOW);
        for k in ready.map(|h| h.key.to_hex()).collect::<Vec<_>>() {
            m.confirm_pairing(&k, true, now).unwrap();
        }
    }

    /// How long a held yes waits for this person in the shared helpers: a second, fifty rounds of `Trio::run`.
    const HELD_WINDOW: i64 = 1_000;

    /// A direct link to `k` (`Social::is_device` also counts a member of the circle).
    fn linked(m: &Machine, k: &KeyId) -> bool {
        m.social.devices().iter().any(|d| d.key == *k)
    }

    fn names(m: &Machine) -> Vec<String> {
        m.device_list()
            .devices
            .into_iter()
            .map(|d| d.name)
            .collect()
    }

    /// The maker's yes to a device code reaches the joining computer at once over the peer channel, not on
    /// the joiner's 30 s re-ask: the link lands within the joiner's own held window and a moment.
    #[test]
    fn a_device_yes_reaches_the_joiner_at_once() {
        let net = MemNetwork::new();
        let mut t = Trio::new(&net);
        let code = t.m[0].device_code(t.now).unwrap();
        let now = t.now;
        let (lo, hi) = t.m.split_at_mut(1);
        let r = hi[0]
            .redeem_blocking(&code.link, true, now, || lo[0].pump(now).unwrap())
            .unwrap();
        assert_eq!(r["reply"], "pending", "{r}");
        t.run(3);
        let wait = t.m[0].device_list().waiting;
        assert_eq!(wait.len(), 1, "{wait:?}");
        let yes_at = t.now;
        t.m[0].approve_join(&wait[0].request, true, yes_at).unwrap();
        t.until("the joiner is linked", |t| {
            t.m[1].social.is_device(&t.m[0].key())
        });
        assert!(
            t.now - yes_at < HELD_WINDOW + 2_000,
            "the joiner heard the yes {} ms after it, not at once",
            t.now - yes_at
        );
    }

    #[test]
    fn the_devices_list_shows_the_circle_with_presence_and_a_removal_reaches_every_member() {
        let net = MemNetwork::new();
        let mut t = Trio::new(&net);
        t.pair(0, 1);
        t.pair(1, 2);
        // The home computer never paired the phone: it knows it through the laptop's circle entry.
        t.until("home lists the phone, online", |t| {
            t.m[0]
                .device_list()
                .devices
                .iter()
                .any(|d| d.name == "Phone" && d.online && d.seen_at.is_some())
        });
        assert_eq!(names(&t.m[0]), ["Home PC", "Laptop", "Phone"]);
        let list = t.m[0].device_list();
        assert!(list.devices[0].this && !list.devices[1].this);
        assert_eq!(list.devices[2].path.as_deref(), Some("direct"));
        assert!(
            t.m[0].allows(&t.m[2].key()),
            "the network lets the phone in"
        );
        assert!(t.events[0].iter().any(|(n, _)| n == "devices://changed"));
        // The phone goes away: offline with the time it was last seen.
        let phone = t.m.pop().unwrap();
        let pk = phone.key();
        drop(phone);
        t.events[0].clear();
        t.until("home hears the phone went away (live, not polled)", |t| {
            t.events[0].iter().any(|(n, _)| n == "devices://changed")
        });
        let gone = t.m[0]
            .device_list()
            .devices
            .into_iter()
            .find(|d| d.name == "Phone")
            .unwrap();
        assert!(
            !gone.online && gone.path.is_none() && gone.seen_at.is_some(),
            "{gone:?}"
        );
        // Home removes it: gone here at once, and on the laptop (which linked it) when the circle arrives.
        assert!(t.m[0].unlink(&pk.to_hex(), t.now).unwrap());
        assert_eq!(names(&t.m[0]), ["Home PC", "Laptop"]);
        t.until("the laptop drops the phone", |t| {
            !t.m[1].social.is_device(&pk)
        });
        assert_eq!(names(&t.m[1]), ["Laptop", "Home PC"]);
        assert!(
            !t.m[1].allows(&pk),
            "its next connection is refused at the handshake"
        );
        assert!(t.m[0].social.is_device(&t.m[1].key()) && t.m[1].social.is_device(&t.m[0].key()));
    }

    /// A computer added on another one is said once on each computer that hears of it in the circle, as having joined:
    /// not through the account, since it may have come by a code typed there. The computer that added it by a typed
    /// code, and the one that joined, say nothing.
    #[test]
    fn a_computer_added_on_another_is_said_once_as_joined_on_every_other_one() {
        use super::super::github_link::{joined, joined_seen};
        let net = MemNetwork::new();
        let mut t = Trio::new(&net);
        t.pair(0, 1);
        t.run(20);
        assert!(
            joined(&t.m[0]).is_empty() && joined(&t.m[1]).is_empty(),
            "control: the two a typed code linked say nothing"
        );
        t.pair(1, 2);
        let phone = t.m[2].key().to_hex();
        t.until("home hears of the phone in the circle", |t| {
            names(&t.m[0]).contains(&"Phone".to_string())
        });
        t.run(20);
        let said = joined(&t.m[0]);
        assert_eq!(said.len(), 1, "home says the phone joined: {said:?}");
        assert_eq!(
            (said[0].name.as_str(), said[0].key.as_str(), said[0].account),
            ("Phone", phone.as_str(), false),
            "joined, not through the account"
        );
        assert!(joined(&t.m[1]).is_empty(), "the laptop added it: nothing");
        assert!(joined(&t.m[2]).is_empty(), "the phone joined: nothing");
        joined_seen(&mut t.m[0], &phone).unwrap();
        t.run(20);
        assert!(joined(&t.m[0]).is_empty(), "said once");
    }

    /// 757: the laptop is linked by the home computer but has not heard its circle yet (the circle frame comes on its
    /// own, after the yes). Its yes to the phone would found a second circle that never merges with the home's, so the
    /// home would never list the phone: the yes is refused with the reason, the phone keeps waiting, no circle is made.
    #[test]
    fn a_computer_still_joining_a_circle_cannot_found_another() {
        let net = MemNetwork::new();
        let mut t = Trio::new(&net);
        let home = t.m[0].key();
        assert!(t.m[1].social.link_device(DeviceLink {
            key: home,
            name: "Home PC".into(),
            since: T0,
            host: false,
            kind: DeviceKind::Computer,
            expires_at: None,
        }));
        let code = t.m[1].device_code(t.now).unwrap();
        let now = t.now;
        let (lo, hi) = t.m.split_at_mut(2);
        let r = hi[0]
            .redeem_blocking(&code.link, true, now, || lo[1].pump(now).unwrap())
            .unwrap();
        assert_eq!(r["reply"], "pending", "{r}");
        t.run(3);
        let wait = t.m[1].device_list().waiting;
        assert_eq!(wait.len(), 1, "{wait:?}");
        let err = t.m[1]
            .approve_join(&wait[0].request, true, t.now)
            .unwrap_err();
        assert_eq!(err, LINKED);
        assert!(t.m[1].social.circle().is_none(), "no second circle");
        assert_eq!(
            t.m[1].device_list().waiting.len(),
            1,
            "the phone still waits"
        );
        assert!(!t.m[1].social.is_device(&t.m[2].key()));
    }

    /// 757 review: a circle of one (the laptop paired a phone, then removed it) is no circle, as when a circle arrives
    /// (`Social::handle`): once the home links the laptop, the laptop's yes waits for the home's circle. A yes before it
    /// would grow the old circle to two, which then refuses the home's, and the home would never list the tablet.
    #[test]
    fn a_circle_of_one_still_waits_for_the_circle_of_the_computer_that_linked_it() {
        let net = MemNetwork::new();
        let mut t = Trio::new(&net);
        t.pair(1, 2);
        let (home, phone) = (t.m[0].key(), t.m[2].key().to_hex());
        assert!(t.m[1].unlink(&phone, t.now).unwrap());
        let alone = |t: &Trio| t.m[1].social.circle().map(|c| c.members().count());
        assert_eq!(alone(&t), Some(1), "the laptop's circle is itself alone");
        assert!(t.m[1].social.link_device(DeviceLink {
            key: home,
            name: "Home PC".into(),
            since: t.now,
            host: false,
            kind: DeviceKind::Computer,
            expires_at: None,
        }));
        let mut tablet = machine(&net, "Rae");
        tablet.acknowledge(T0).unwrap();
        tablet.set_device_name("Tablet");
        let code = t.m[1].device_code(t.now).unwrap();
        let now = t.now;
        let laptop = &mut t.m[1];
        let r = tablet
            .redeem_blocking(&code.link, true, now, || laptop.pump(now).unwrap())
            .unwrap();
        assert_eq!(r["reply"], "pending", "{r}");
        let wait = t.m[1].device_list().waiting;
        assert_eq!(wait.len(), 1, "{wait:?}");
        let err = t.m[1]
            .approve_join(&wait[0].request, true, t.now)
            .unwrap_err();
        assert!(
            err.starts_with("This computer is still joining Home PC's devices."),
            "{err}"
        );
        assert_eq!(alone(&t), Some(1), "the old circle did not grow");
        assert!(!t.m[1].social.is_device(&tablet.key()));
    }

    /// 757 review: the phone asks the laptop first; then the laptop uses the home's device code. Every yes from then
    /// until the home's circle reaches the laptop is refused (while it waits for the home's yes, and after its link
    /// lands, both later than the phone's request); the first yes after the circle goes through, and the home lists the
    /// phone through it.
    #[test]
    fn a_computer_joining_by_code_says_yes_once_the_circle_reaches_it() {
        let net = MemNetwork::new();
        let mut t = Trio::new(&net);
        let home = t.m[0].key();
        let code = t.m[1].device_code(t.now).unwrap();
        let now = t.now;
        let (lo, hi) = t.m.split_at_mut(2);
        let r = hi[0]
            .redeem_blocking(&code.link, true, now, || lo[1].pump(now).unwrap())
            .unwrap();
        assert_eq!(r["reply"], "pending", "{r}");
        let request = t.m[1].device_list().waiting[0].request.clone();
        let code = t.m[0].device_code(t.now).unwrap();
        let (lo, hi) = t.m.split_at_mut(1);
        let r = hi[0]
            .redeem_blocking(&code.link, true, now, || lo[0].pump(now).unwrap())
            .unwrap();
        assert_eq!(r["reply"], "pending", "{r}");
        t.run(3);
        let still = "This computer is still joining Home PC's devices.";
        let err = t.m[1].approve_join(&request, true, t.now).unwrap_err();
        assert_eq!(err, HELD);
        let wait = t.m[0].device_list().waiting;
        t.m[0].approve_join(&wait[0].request, true, t.now).unwrap();
        t.now += REDEEM_RETRY_MS;
        let mut linked_rounds = 0;
        for _ in 0..1500 {
            t.run(1);
            if t.m[1].social.circle().is_some_and(|c| c.is_member(&home)) {
                break;
            }
            let err = t.m[1].approve_join(&request, true, t.now).unwrap_err();
            assert!(err.starts_with(still), "{err}");
            linked_rounds += usize::from(t.m[1].social.devices().iter().any(|d| d.key == home));
        }
        assert!(linked_rounds > 0, "the link landed before the circle");
        assert!(
            t.m[1].social.circle().is_some_and(|c| c.is_member(&home)),
            "the home's circle reached the laptop"
        );
        t.m[1].approve_join(&request, true, t.now).unwrap();
        t.until("the home lists the phone through the circle", |t| {
            names(&t.m[0]) == ["Home PC", "Laptop", "Phone"]
        });
    }

    impl Trio {
        /// `joiner` uses a code `maker` made for `into`, and waits for the maker's yes.
        fn redeem(&mut self, maker: usize, joiner: usize, into: Value) {
            let made =
                (self.m[maker].create_invite("invitation", Some(into), false, None, self.now))
                    .unwrap();
            let link = made["link"].as_str().unwrap().to_string();
            let now = self.now;
            let (lo, hi) = self.m.split_at_mut(maker.max(joiner));
            let (mk, jn) = if maker < joiner {
                (&mut lo[maker], &mut hi[0])
            } else {
                (&mut hi[0], &mut lo[joiner])
            };
            let r = jn
                .redeem_blocking(&link, true, now, || mk.pump(now).unwrap())
                .unwrap();
            assert_eq!(r["reply"], "pending", "{r}");
        }
        /// The phone uses the laptop's device code: the laptop's request for it, waiting for the yes.
        fn phone_asks_laptop(&mut self) -> String {
            self.redeem(1, 2, json!({ "into": "device" }));
            let wait = self.m[1].device_list().waiting;
            wait.into_iter()
                .find(|w| w.name == "Phone")
                .unwrap()
                .request
        }
        /// The laptop holds a link to `home` it did not host (`host`: it did), with no circle.
        fn link_laptop_to_home(&mut self, host: bool) {
            let home = self.m[0].key();
            assert!(self.m[1].social.link_device(DeviceLink {
                key: home,
                name: "Home PC".into(),
                since: self.now,
                host,
                kind: DeviceKind::Computer,
                expires_at: None,
            }));
        }
    }

    const HELD: &str = "This computer is still joining Home PC's devices. Try again in a moment, once that computer has said yes, or say no to it there.";
    /// The way out names its direction: this computer uses Home's code, so Home's yes adds it to Home's circle. The other
    /// way round (Home uses this computer's code), this computer's yes would found a circle of its own beside Home's.
    const LINKED: &str = "This computer is still joining Home PC's devices. Try again in a moment. If it stays this way, remove Home PC here, use a new code from Home PC on this computer, then say yes.";
    const REMOVED: &str = "This computer is no longer joining Home PC's devices. Use a new code from Home PC on this computer, then say yes. If Home PC is gone, say no to this request and pair that device again.";
    const ALREADY: &str = "That computer is already one of your devices. Say no to this request.";

    /// 757 re-review: the hold from using Home's device code ends with a device code's life (ten minutes from the use),
    /// however Home went quiet: it revoked the code, its app closed, or nobody answered. Until then the yes is refused
    /// and names the way out on Home.
    #[test]
    fn the_hold_from_using_a_device_code_ends_with_the_codes_life() {
        for quiet in ["revoked", "closed", "unanswered"] {
            let net = MemNetwork::new();
            let mut t = Trio::new(&net);
            let request = t.phone_asks_laptop();
            let used = t.now;
            t.redeem(0, 1, json!({ "into": "device" }));
            match quiet {
                "revoked" => {
                    let id = t.m[0].book.codes()[0].id.clone();
                    assert!(t.m[0].revoke_invite(&id, t.now));
                }
                "closed" => t.m[0].shutdown(),
                _ => {}
            }
            t.now += REDEEM_RETRY_MS;
            t.run(5);
            t.now = used + seq_peer::codes::DEVICE_TTL_MS - 1;
            let err = t.m[1].approve_join(&request, true, t.now).unwrap_err();
            assert_eq!(err, HELD, "{quiet}");
            t.now = used + seq_peer::codes::DEVICE_TTL_MS;
            (t.m[1].approve_join(&request, true, t.now)).unwrap_or_else(|e| panic!("{quiet}: {e}"));
            assert!(t.m[1].social.is_device(&t.m[2].key()), "{quiet}");
        }
    }

    /// 757 re-review: the way out the refusal names: a no on Home to this computer ends the hold at once.
    #[test]
    fn a_no_on_home_ends_the_hold_at_once() {
        let net = MemNetwork::new();
        let mut t = Trio::new(&net);
        let request = t.phone_asks_laptop();
        let used = t.now;
        t.redeem(0, 1, json!({ "into": "device" }));
        t.run(3);
        assert_eq!(
            t.m[1].approve_join(&request, true, t.now).unwrap_err(),
            HELD
        );
        let wait = t.m[0].device_list().waiting;
        t.m[0].approve_join(&wait[0].request, false, t.now).unwrap();
        t.now += REDEEM_RETRY_MS;
        let mut yes = t.m[1].approve_join(&request, true, t.now);
        for _ in 0..1500 {
            if yes.is_ok() {
                break;
            }
            assert_eq!(yes.unwrap_err(), HELD, "until the laptop hears the no");
            t.run(1);
            yes = t.m[1].approve_join(&request, true, t.now);
        }
        yes.unwrap();
        assert!(t.now < used + seq_peer::codes::DEVICE_TTL_MS);
    }

    /// 840 with 757: Home said yes to the laptop, whose own yes to Home has not come yet. The laptop is still joining
    /// Home's devices, so its yes to the phone is refused and names what is left (a yes would found a second circle);
    /// after its yes to Home and Home's circle, the yes to the phone goes through.
    #[test]
    fn a_computer_holding_the_others_yes_is_still_joining() {
        let net = MemNetwork::new();
        let mut t = Trio::new(&net);
        t.yes_here = false;
        let request = t.phone_asks_laptop();
        t.redeem(0, 1, json!({ "into": "device" }));
        t.run(3);
        let wait = t.m[0].device_list().waiting;
        t.m[0].approve_join(&wait[0].request, true, t.now).unwrap();
        t.now += REDEEM_RETRY_MS;
        t.until("the laptop holds Home's yes", |t| {
            !t.m[1].device_list().confirm.is_empty()
        });
        let err = t.m[1].approve_join(&request, true, t.now).unwrap_err();
        assert_eq!(err, "This computer is still joining Home PC's devices. Say yes or no to Home PC here first.");
        assert!(t.m[1].social.circle().is_none(), "no second circle");
        let home = t.m[0].key();
        t.m[1].confirm_pairing(&home.to_hex(), true, t.now).unwrap();
        t.until("Home's circle reaches the laptop", |t| {
            t.m[1].social.circle().is_some_and(|c| c.is_member(&home))
        });
        t.m[1].approve_join(&request, true, t.now).unwrap();
        t.until("Home lists the phone through the circle", |t| {
            names(&t.m[0]) == ["Home PC", "Laptop", "Phone"]
        });
    }

    /// 840 review (finding 1): the lower-keyed computer holds the higher one's yes, and the higher one then uses the
    /// lower one's code. The other side already said yes, so the lower one's yes is refused whatever the keys: two yeses
    /// would found two circles. Its Link to the held yes pairs both into one circle.
    #[test]
    fn a_held_yes_refuses_a_yes_here_whatever_the_keys() {
        let net = MemNetwork::new();
        let mut t = Trio::new(&net);
        t.yes_here = false;
        let (lo, hi) = if t.m[0].key() < t.m[1].key() {
            (0, 1)
        } else {
            (1, 0)
        };
        t.redeem(hi, lo, json!({ "into": "device" }));
        t.run(3);
        let wait = t.m[hi].device_list().waiting;
        t.m[hi].approve_join(&wait[0].request, true, t.now).unwrap();
        t.now += REDEEM_RETRY_MS;
        t.until("lo holds hi's yes", |t| {
            !t.m[lo].device_list().confirm.is_empty()
        });
        t.redeem(lo, hi, json!({ "into": "device" }));
        t.run(3);
        let wait = t.m[lo].device_list().waiting;
        let by = shown(&t.m[hi].device_name());
        let err = t.m[lo]
            .approve_join(&wait[0].request, true, t.now)
            .unwrap_err();
        assert_eq!(
            err,
            format!(
                "This computer is still joining {by}'s devices. Say yes or no to {by} here first."
            )
        );
        assert!(t.m[lo].social.circle().is_none(), "no second circle");
        let hk = t.m[hi].key();
        t.m[lo].confirm_pairing(&hk.to_hex(), true, t.now).unwrap();
        t.until("one circle on both", |t| {
            let id = |i: usize| t.m[i].social.circle().map(|c| c.id().to_string());
            id(lo).is_some() && id(lo) == id(hi)
        });
    }

    /// 840 review (finding 4): a remote device code joins no circle (757), so its held yes refuses no yes here to a
    /// third computer.
    #[test]
    fn a_held_yes_on_a_remote_code_refuses_no_yes_here() {
        let net = MemNetwork::new();
        let mut t = Trio::new(&net);
        t.yes_here = false;
        let request = t.phone_asks_laptop();
        t.redeem(0, 1, json!({ "into": "device", "kind": "remote" }));
        t.run(3);
        let wait = t.m[0].device_list().waiting;
        assert_eq!(wait[0].kind, DeviceKind::Remote);
        t.m[0].approve_join(&wait[0].request, true, t.now).unwrap();
        t.now += REDEEM_RETRY_MS;
        t.until("the laptop holds Home's remote yes", |t| {
            !t.m[1].device_list().confirm.is_empty()
        });
        t.m[1].approve_join(&request, true, t.now).unwrap();
    }

    /// The app on `m` quits and starts again on the same store and key (840 review).
    fn restart(m: &mut Machine, net: &MemNetwork, now: i64) {
        use seq_peer::id::KeyVault as _;
        let vault = MemVault::default();
        vault
            .store(seq_peer::id::MACHINE_KEY_LABEL, &m.id.secret_seed())
            .unwrap();
        let db = std::mem::replace(&mut m.db, PeerDb::memory().unwrap());
        let net = net.clone();
        let f: NetFactory = Box::new(move |id, _| Ok(Box::new(net.join(id.key())) as Box<dyn Net>));
        *m = Machine::with_db(db, &vault, "Rae", f, now).unwrap();
    }

    /// Renaming is easy and lasts. A name given on Devices is kept across a restart: this
    /// computer's own (the one the others are sent) and the label given a linked computer here; a blank or
    /// multi-line name is refused and changes nothing.
    #[test]
    fn a_name_given_on_devices_outlives_a_restart() {
        let net = MemNetwork::new();
        let mut p = paired(&net, None);
        let (me, home) = (p.laptop.key().to_hex(), p.home.key().to_hex());
        p.laptop.rename_device(&me, "  Rae's MacBook ").unwrap();
        p.laptop.rename_device(&home, "Desk PC").unwrap();
        for bad in ["", "   ", "two\nlines"] {
            assert!(
                p.laptop.rename_device(&me, bad).is_err(),
                "{bad:?} is refused"
            );
        }
        assert!(
            p.laptop.rename_device(&"0".repeat(64), "Ghost").is_err(),
            "only a linked computer takes a label"
        );
        let names = |m: &Machine| {
            m.device_list()
                .devices
                .into_iter()
                .map(|d| d.name)
                .collect::<Vec<_>>()
        };
        assert_eq!(names(&p.laptop), ["Rae's MacBook", "Desk PC"]);
        restart(&mut p.laptop, &net, p.now);
        assert_eq!(
            p.laptop.device_name(),
            "Rae's MacBook",
            "this computer's name is stored"
        );
        assert_eq!(
            names(&p.laptop),
            ["Rae's MacBook", "Desk PC"],
            "and the linked computer's label"
        );
    }

    /// A linked computer's name can be changed, as its icon can.
    /// The laptop renamed on its own Devices shows the new name on Home, through Home's peer store and across Home's
    /// restart. A label Home gives the laptop is Home's own: it wins on Home and is kept apart from the name sent.
    #[test]
    fn a_rename_here_shows_on_the_linked_computer_and_a_label_stays_apart() {
        let net = MemNetwork::new();
        let mut p = paired(&net, None);
        let (me, lk) = (p.laptop.key().to_hex(), p.laptop.key());
        let on_home = |p: &Pair| {
            (p.home.device_list().devices.into_iter())
                .find(|d| d.key == me)
                .map(|d| d.name)
        };
        let before = on_home(&p);
        assert_ne!(before.as_deref(), Some("Studio Mac"), "control");
        p.laptop.rename_device(&me, "Studio Mac").unwrap();
        p.until("Home shows the new name", |p| {
            on_home(p).as_deref() == Some("Studio Mac")
        });
        restart(&mut p.home, &net, p.now);
        assert_eq!(on_home(&p).as_deref(), Some("Studio Mac"), "kept on Home");
        p.home.rename_device(&me, "Rae's laptop").unwrap();
        assert_eq!(
            on_home(&p).as_deref(),
            Some("Rae's laptop"),
            "Home's label wins on Home"
        );
        assert_eq!(
            p.home.social.told_name_of(&lk),
            Some("Studio Mac"),
            "the name the laptop sent is kept apart"
        );
        assert_eq!(
            p.laptop.device_name(),
            "Studio Mac",
            "a label never renames the laptop"
        );
    }

    /// The link chat between two computers is named on each after the other one, as its Devices page names it. The
    /// host titled it with the joiner's name, so the joiner listed a thread named after itself.
    #[test]
    fn the_link_chat_is_named_after_the_other_computer_on_each() {
        let net = MemNetwork::new();
        let p = paired(&net, None);
        let chat = p.chat();
        let other = |m: &Machine| {
            (m.device_list().devices.into_iter())
                .find(|d| !d.this)
                .map(|d| d.name)
        };
        let title = |m: &Machine| {
            m.chat_status(&chat)
                .ok()
                .and_then(|s| s["title"].as_str().map(String::from))
        };
        assert_ne!(other(&p.home), other(&p.laptop), "control: two names");
        assert_eq!(title(&p.home), other(&p.home), "the host");
        assert_eq!(title(&p.laptop), other(&p.laptop), "the joiner");
    }

    /// A rename on Devices renames the link chat everywhere this computer shows it: the sidebar, the notification a
    /// message raises, the folder prompt and a new run's thread all read one title.
    #[test]
    fn a_renamed_computer_renames_its_link_chat_everywhere() {
        use crate::peers::machine::PeerNotice;
        use sequence_core::sync::Mutex;
        use std::sync::Arc;
        let net = MemNetwork::new();
        let mut p = paired(&net, None);
        let chat = p.chat();
        let notices: Arc<Mutex<Vec<String>>> = Arc::default();
        let kept = notices.clone();
        p.home.set_notify_sink(Box::new(move |n: PeerNotice| {
            kept.lock().unwrap().push(n.title)
        }));
        let laptop = p.laptop.key().to_hex();
        assert_ne!(p.home.chat_meta_title(&chat), "Work laptop", "control");
        p.home.rename_device(&laptop, "Work laptop").unwrap();
        for title in [
            p.home.chat_meta_title(&chat),
            p.home.folder_view(&chat)["title"]
                .as_str()
                .unwrap_or_default()
                .to_string(),
            p.home.chat_status(&chat).unwrap()["title"]
                .as_str()
                .unwrap_or_default()
                .to_string(),
        ] {
            assert_eq!(title, "Work laptop");
        }
        let now = p.now;
        p.laptop
            .send(&chat, "hello from the laptop", &[], None, now)
            .unwrap();
        p.until("Home notifies the laptop's message", |_| {
            !notices.lock().unwrap().is_empty()
        });
        assert_eq!(notices.lock().unwrap().as_slice(), ["Work laptop"]);
    }

    /// 840 review (finding 5): the laptop quits while it holds Home's yes. The hold is not kept, but it ends as a no:
    /// on its next start the laptop tells Home, which drops the link it made on its yes.
    #[test]
    fn a_restart_while_a_yes_is_held_still_ends_homes_link() {
        let net = MemNetwork::new();
        let mut p = asked(&net, None);
        let lk = p.laptop.key();
        assert!(linked(&p.home, &lk), "Home linked on its yes");
        restart(&mut p.laptop, &net, p.now);
        assert!(
            p.laptop.device_list().confirm.is_empty(),
            "the hold is not kept"
        );
        p.until("Home hears the no", |p| !linked(&p.home, &lk));
        assert!(
            p.laptop.social.devices().is_empty(),
            "nothing linked on the laptop"
        );
        let home = p.home.key().to_hex();
        assert!(
            p.laptop.confirm_pairing(&home, true, p.now).is_err(),
            "no yes after the restart"
        );
    }

    /// 840 review (M3): a no, or a hold that ran out, while Home is away still reaches Home after both computers restart:
    /// the unlink is stored.
    #[test]
    fn a_no_or_a_hold_that_ran_out_reaches_home_after_a_restart() {
        for expire in [false, true] {
            let net = MemNetwork::new();
            let mut p = asked(&net, None);
            let (lk, home) = (p.laptop.key(), p.home.key().to_hex());
            p.home.shutdown();
            if expire {
                p.now += seq_peer::codes::DEVICE_TTL_MS;
                p.laptop.pump(p.now).unwrap();
                assert!(
                    p.laptop.device_list().confirm.is_empty(),
                    "the hold ran out"
                );
            } else {
                p.laptop.confirm_pairing(&home, false, p.now).unwrap();
            }
            p.run(5);
            restart(&mut p.laptop, &net, p.now);
            restart(&mut p.home, &net, p.now);
            assert!(
                linked(&p.home, &lk),
                "expire {expire}: Home still links the laptop before it hears"
            );
            p.until("Home hears the no", |p| !linked(&p.home, &lk));
        }
    }

    /// 840 review (M2, finding 6): a held yes lasts a device code's life, not a retry's: five minutes on, Link still
    /// links; Link again from a second window changes nothing and is not refused, and Decline after it says to remove.
    #[test]
    fn a_held_yes_lasts_a_device_codes_life_and_a_second_link_is_not_refused() {
        let mut p = asked(&MemNetwork::new(), None);
        p.now += 5 * 60_000;
        p.run(3);
        assert_eq!(
            p.laptop.device_list().confirm.len(),
            1,
            "held five minutes on"
        );
        let home = p.home.key().to_hex();
        p.laptop.confirm_pairing(&home, true, p.now).unwrap();
        p.laptop.confirm_pairing(&home, true, p.now).unwrap();
        let no = p.laptop.confirm_pairing(&home, false, p.now).unwrap_err();
        assert_eq!(
            no,
            "That computer is linked now. Remove it here to unlink it."
        );
        assert_eq!(p.laptop.social.devices().len(), 1, "one link");
    }

    /// 840 review (finding 6): a hold that runs out is said on the page's row (`devices://changed` names it).
    #[test]
    fn a_hold_that_runs_out_is_named() {
        let mut p = asked(&MemNetwork::new(), None);
        p.el.clear();
        p.now += seq_peer::codes::DEVICE_TTL_MS;
        p.run(1);
        let ended =
            (p.el.iter()).filter(|(n, v)| n == "devices://changed" && !v["ended"].is_null());
        assert_eq!(
            ended.map(|(_, v)| v["ended"].clone()).collect::<Vec<_>>(),
            [json!("Home PC")]
        );
    }

    /// 840 review (finding 3): Home keeps the pairing number on the laptop's row after its yes, so the laptop's person
    /// can compare all six groups, until the laptop links (it connects) or says no (the link is gone; the circle may
    /// still list it, #856).
    #[test]
    fn home_keeps_the_pairing_number_until_the_laptop_answers() {
        for yes in [true, false] {
            let mut p = asked(&MemNetwork::new(), None);
            let lk = p.laptop.key();
            let row = |p: &Pair| {
                p.home
                    .device_list()
                    .devices
                    .into_iter()
                    .find(|d| d.key == lk.to_hex())
            };
            p.run(5);
            let number = p.home.pair_number_with(&lk);
            assert_eq!(
                row(&p).and_then(|d| d.pair_number),
                Some(number),
                "kept after Home's yes"
            );
            p.laptop
                .confirm_pairing(&p.home.key().to_hex(), yes, p.now)
                .unwrap();
            match yes {
                true => p.until("the laptop links", |p| {
                    row(p).is_some_and(|d| d.online && d.pair_number.is_none())
                }),
                false => p.until("the laptop's no", |p| {
                    !linked(&p.home, &lk) && row(p).is_none_or(|d| d.pair_number.is_none())
                }),
            }
        }
    }

    /// How far behind Home's clock the laptop's runs in the round 3 clock tests: more than the 0-30 s between Home's
    /// yes and the laptop's hold.
    const BEHIND: i64 = 60_000;

    /// [`asked`] with the laptop's clock [`BEHIND`] Home's: its hold began, on its clock, before Home linked on Home's.
    /// Home's clock then moves on two minutes, so the laptop's now is past Home's link.
    fn asked_behind(net: &MemNetwork) -> Pair {
        let mut p = asked(net, None);
        p.laptop.dev.held[0].at -= BEHIND;
        p.laptop.save_devices().unwrap();
        p.now += 2 * BEHIND;
        p
    }

    /// 840 round 3 (rb_p1): a restart's unlink is stamped with the laptop's now, not when its hold began: Home drops
    /// only an unlink newer than its link, on its own clock, and the laptop's clock is behind. The page says the restart
    /// ended the hold.
    #[test]
    fn rb_p1_restart_unlink_with_a_laptop_clock_behind() {
        let net = MemNetwork::new();
        let mut p = asked_behind(&net);
        let lk = p.laptop.key();
        restart(&mut p.laptop, &net, p.now - BEHIND);
        assert_eq!(p.laptop.device_list().ended, ["Home PC"], "its row says so");
        p.until("Home hears the no", |p| !linked(&p.home, &lk));
    }

    /// The control for rb_p1: Decline on the same clock reaches Home.
    #[test]
    fn rb_p1_control_decline_with_the_same_clock_behind() {
        let net = MemNetwork::new();
        let mut p = asked_behind(&net);
        let (lk, home) = (p.laptop.key(), p.home.key().to_hex());
        p.laptop
            .confirm_pairing(&home, false, p.now - BEHIND)
            .unwrap();
        assert!(p.laptop.device_list().ended.is_empty(), "no restart");
        p.until("Home hears the no", |p| !linked(&p.home, &lk));
    }

    /// 879: the laptop's clock is two minutes behind Home's and it declines right after Home's yes, so its unlink is
    /// stamped before Home's link. Home still holds the pairing and takes the no whatever the stamp.
    #[test]
    fn a_decline_from_a_laptop_two_minutes_behind_reaches_home() {
        let mut p = asked(&MemNetwork::new(), None);
        let (lk, home) = (p.laptop.key(), p.home.key().to_hex());
        p.laptop
            .confirm_pairing(&home, false, p.now - 2 * BEHIND)
            .unwrap();
        p.until("Home hears the no", |p| !linked(&p.home, &lk));
    }

    /// 879: the held allowance is bounded. An unlink still queued on the laptop from last week reaches Home during a
    /// re-pair and does not end the fresh link.
    #[test]
    fn a_week_old_unlink_does_not_end_a_held_re_pair() {
        let mut p = asked(&MemNetwork::new(), None);
        let (lk, hk) = (p.laptop.key(), p.home.key());
        p.laptop.social.part(&hk, p.now - 7 * 24 * 3_600_000, false);
        p.run(10);
        assert!(linked(&p.home, &lk), "the old unlink ends nothing");
        p.laptop.confirm_pairing(&hk.to_hex(), true, p.now).unwrap();
        p.run(10);
        assert!(linked(&p.home, &lk), "the new link survives");
    }

    /// 840 round 3 (rb_p3): with the laptop away, Home's row keeps the number for a device code's life and no longer.
    #[test]
    fn rb_p3_homes_number_goes_after_a_device_codes_life() {
        let mut p = asked(&MemNetwork::new(), None);
        let lk = p.laptop.key();
        let number = |p: &Pair| {
            (p.home.device_list().devices.into_iter())
                .find(|d| d.key == lk.to_hex())
                .and_then(|d| d.pair_number)
        };
        p.home.pump(p.now).unwrap();
        assert_eq!(number(&p), Some(p.home.pair_number_with(&lk)), "kept");
        p.now += seq_peer::codes::DEVICE_TTL_MS;
        p.home.pump(p.now).unwrap();
        assert!(linked(&p.home, &lk), "the laptop's no has not come");
        assert_eq!(
            number(&p),
            None,
            "the number goes after a device code's life"
        );
    }

    /// 840 round 3 (rb_p5): Home pairs the phone it already reaches through the circle (757). The phone is connected all
    /// along, so being connected does not end the number on Home: the phone's Link does, when it takes its admission in
    /// the link's chat (876: also for a circle member).
    #[test]
    fn rb_p5_a_circle_member_already_connected_keeps_the_number_on_home() {
        let net = MemNetwork::new();
        let mut t = circle_asked(&net);
        let pk = t.m[2].key().to_hex();
        let row = |t: &Trio| {
            (t.m[0].device_list().devices.into_iter())
                .find(|d| d.key == pk)
                .unwrap()
        };
        t.run(10);
        let number = t.m[0].pair_number_with(&t.m[2].key());
        assert!(row(&t).online, "connected all along");
        assert_eq!(
            row(&t).pair_number,
            Some(number),
            "the six groups while the phone's person compares"
        );
        let home = t.m[0].key().to_hex();
        t.m[2].confirm_pairing(&home, true, t.now).unwrap();
        t.until("the phone's Link ends the number on Home", |t| {
            row(t).pair_number.is_none()
        });
    }

    /// 876: circle members pair again and again (757), and every joiner is admitted to the link's chat on its Link,
    /// within a few pumps. Home's welcome at its yes went to a phone that had not opened the chat's channel yet; when
    /// Home's key is the lower one, its lost handshake leads, so the phone was let in only after the sealing layer's
    /// wall-clock retry (never, in a run of pumps). Twenty runs give that order almost surely, and the count says so.
    #[test]
    fn circle_members_that_pair_are_always_admitted_to_the_links_chat() {
        let mut home_lower = 0;
        for run in 0..20 {
            let net = MemNetwork::new();
            let mut t = circle_asked(&net);
            home_lower += usize::from(t.m[0].key() < t.m[2].key());
            let chat = t.m[0].device_chat(&t.m[2].key());
            let home = t.m[0].key().to_hex();
            t.m[2].confirm_pairing(&home, true, t.now).unwrap();
            t.run(50);
            let s = t.m[2].joined_session(&chat);
            assert!(
                s.is_some_and(|s| s.roster().is_some()),
                "run {run}: the phone is in the link's chat"
            );
        }
        assert!(home_lower > 0, "Home's key was the lower one in some run");
    }

    /// Home and the phone share a circle through the laptop and are connected; Home's device code is used on the phone
    /// and Home says yes: the phone holds that yes for its own person (757, 840).
    fn circle_asked(net: &MemNetwork) -> Trio {
        let mut t = Trio::new(net);
        t.pair(0, 1);
        let home = t.m[0].key();
        t.until("the laptop is in Home's circle", |t| {
            t.m[1].social.circle().is_some_and(|c| c.is_member(&home))
        });
        t.pair(1, 2);
        let pk = t.m[2].key().to_hex();
        t.until("Home reaches the phone", |t| {
            (t.m[0].device_list().devices.iter()).any(|d| d.key == pk && d.online)
        });
        t.yes_here = false;
        t.redeem(0, 2, json!({ "into": "device" }));
        t.run(3);
        let wait = t.m[0].device_list().waiting;
        t.m[0].approve_join(&wait[0].request, true, t.now).unwrap();
        t.now += REDEEM_RETRY_MS;
        t.until("the phone holds Home's yes", |t| {
            !t.m[2].device_list().confirm.is_empty()
        });
        t
    }

    /// 840 round 3 (rb_p7): a hold that runs out unanswered reaches Home as a no, with no restart.
    #[test]
    fn rb_p7_a_hold_that_runs_out_reaches_home_without_a_restart() {
        let mut p = asked(&MemNetwork::new(), None);
        let lk = p.laptop.key();
        p.now += seq_peer::codes::DEVICE_TTL_MS;
        p.until("Home hears the no", |p| !linked(&p.home, &lk));
        assert!(p.laptop.social.devices().is_empty(), "nothing linked here");
    }

    /// 840 round 3 (MX5): a Link that fails (this computer has all the links it may) keeps the hold: after making room,
    /// Link links.
    #[test]
    fn a_link_that_fails_keeps_the_hold() {
        let mut p = asked(&MemNetwork::new(), None);
        for i in 1..=seq_peer::social::MAX_DEVICES as u8 {
            assert!(p.laptop.social.link_device(DeviceLink {
                key: KeyId([i; 32]),
                name: format!("Spare {i}"),
                since: p.now,
                host: true,
                kind: DeviceKind::Computer,
                expires_at: None,
            }));
        }
        let home = p.home.key();
        let err = p.laptop.confirm_pairing(&home.to_hex(), true, p.now);
        assert_eq!(
            err.unwrap_err(),
            "that computer cannot be linked (too many, or a bad name)"
        );
        assert_eq!(p.laptop.device_list().confirm.len(), 1, "the hold stays");
        assert!(p.laptop.social.unlink_device(&KeyId([1; 32]), p.now));
        p.laptop
            .confirm_pairing(&home.to_hex(), true, p.now)
            .unwrap();
        assert!(linked(&p.laptop, &home), "Link links");
    }

    /// 840 round 3: an answer heard on a join's retry names where its code leads, a refusal too, so Devices says on its
    /// row only a device code's refusal.
    #[test]
    fn a_refusal_heard_on_the_retry_names_where_its_code_leads() {
        let net = MemNetwork::new();
        let mut t = Trio::new(&net);
        t.redeem(0, 1, json!({ "into": "device" }));
        let made = (t.m[0].create_invite("friend", None, false, None, t.now)).unwrap();
        let (now, link) = (t.now, made["link"].as_str().unwrap().to_string());
        let (home, rest) = t.m.split_at_mut(1);
        let r = (rest[0].redeem_blocking(&link, true, now, || home[0].pump(now).unwrap())).unwrap();
        assert_eq!(r["reply"], "pending", "{r}");
        t.run(3);
        for j in t.m[0].pending_joins() {
            let request = j["request"].as_str().unwrap();
            t.m[0].approve_join(request, false, t.now).unwrap();
        }
        t.now += REDEEM_RETRY_MS;
        let heard = |t: &Trio| -> Vec<Value> {
            let all = t.events[1].iter().filter(|(n, _)| n == "peers://redeemed");
            all.map(|(_, v)| v.clone()).collect()
        };
        t.until("both answers", |t| heard(t).len() == 2);
        let mut into: Vec<(Value, Value)> = (heard(&t).into_iter())
            .map(|v| (v["reply"].clone(), v["target"]["into"].clone()))
            .collect();
        into.sort_by_key(|x| x.1.to_string());
        let refused = json!("refused");
        assert_eq!(
            into,
            [(refused.clone(), json!("device")), (refused, Value::Null)]
        );
    }

    /// A Decline heard on the retry carries the request the Link's pending reply gave, so the page waiting on it knows
    /// it as its own: a long name is cut in the preview and whole in the event, so the name cannot tell.
    #[test]
    fn a_refusal_carries_the_request_the_link_waits_on() {
        let net = MemNetwork::new();
        let mut t = Trio::new(&net);
        t.m[0].set_device_name(&"家のパソコン🖥️".repeat(6));
        let into = json!({ "into": "device" });
        let made = (t.m[0].create_invite("invitation", Some(into), false, None, t.now)).unwrap();
        let (now, link) = (t.now, made["link"].as_str().unwrap().to_string());
        let (home, rest) = t.m.split_at_mut(1);
        let r = (rest[0].redeem_blocking(&link, true, now, || home[0].pump(now).unwrap())).unwrap();
        assert_eq!(r["reply"], "pending", "{r}");
        let request = r["request"].clone();
        assert!(request.is_string(), "{r}");
        t.run(3);
        for j in t.m[0].pending_joins() {
            t.m[0]
                .approve_join(j["request"].as_str().unwrap(), false, t.now)
                .unwrap();
        }
        t.now += REDEEM_RETRY_MS;
        let heard = |t: &Trio| -> Option<Value> {
            let mut all = t.events[1].iter().filter(|(n, _)| n == "peers://redeemed");
            all.next().map(|(_, v)| v.clone())
        };
        t.until("the no", |t| heard(t).is_some());
        let v = heard(&t).unwrap();
        assert_eq!(v["reply"], "refused", "{v}");
        assert_eq!(v["request"], request, "{v}");
    }

    /// 757 re-review: a code from a computer that is not this person's (pasted into Join with a code) holds the yes no
    /// longer than another, and its maker's name (any plain line up to 80 characters) is named once, cut as a card cuts
    /// a name another machine sent.
    #[test]
    fn a_long_name_from_the_codes_maker_is_named_once_and_cut() {
        let net = MemNetwork::new();
        let mut t = Trio::new(&net);
        t.m[0].set_device_name(&"W".repeat(80));
        let request = t.phone_asks_laptop();
        t.redeem(0, 1, json!({ "into": "device" }));
        let err = t.m[1].approve_join(&request, true, t.now).unwrap_err();
        let cut = format!("{}\u{2026}", "W".repeat(32));
        assert_eq!(err, HELD.replace("Home PC", &cut));
    }

    /// 757 re-review: two computers each use the other's device code. Holding both yeses would hold them forever, and
    /// letting both through could found two circles: the one with the lower key may say yes at once, the other's yes is
    /// held. That one yes pairs both, and both list each other, the higher one through the circle the yes founded. The
    /// higher one's request card is left over: a yes on it is refused (that computer hosts the link to it), with or
    /// without a work folder here, and changes nothing, so the lower one still hosts the link's chat and a new work
    /// folder there still reaches it.
    #[test]
    fn two_computers_using_each_others_codes_pair_once() {
        let net = MemNetwork::new();
        let mut t = Trio::new(&net);
        t.redeem(1, 0, json!({ "into": "device" }));
        t.redeem(0, 1, json!({ "into": "device" }));
        t.run(3);
        let (low, high) = if t.m[0].key() < t.m[1].key() {
            (0, 1)
        } else {
            (1, 0)
        };
        let ask = |t: &Trio, i: usize| t.m[i].device_list().waiting[0].request.clone();
        let request = ask(&t, high);
        let err = t.m[high].approve_join(&request, true, t.now).unwrap_err();
        let name = ["Home PC", "Laptop"][low];
        assert_eq!(err, HELD.replace("Home PC", name));
        let first = ask(&t, low);
        t.m[low].approve_join(&first, true, t.now).unwrap();
        t.now += REDEEM_RETRY_MS;
        let lk = t.m[low].key();
        t.until(
            "both list each other, the higher through the lower's circle",
            |t| {
                names(&t.m[0]) == ["Home PC", "Laptop"]
                    && names(&t.m[1]) == ["Laptop", "Home PC"]
                    && t.m[high].social.circle().is_some_and(|c| c.is_member(&lk))
            },
        );
        let hosts = |t: &Trio| {
            [low, high].map(|i| {
                t.m[i]
                    .social
                    .devices()
                    .iter()
                    .map(|d| d.host)
                    .collect::<Vec<_>>()
            })
        };
        assert_eq!(
            hosts(&t),
            [vec![true], vec![false]],
            "the lower one hosts the link's chat"
        );
        let left = ask(&t, high);
        let err = t.m[high].approve_join(&left, true, t.now).unwrap_err();
        assert_eq!(err, ALREADY);
        let folder = t.m[high].dev.folder.take();
        let err = t.m[high].approve_join(&left, true, t.now).unwrap_err();
        assert_eq!(err, ALREADY, "with no work folder here, the same refusal");
        t.m[high].dev.folder = folder;
        t.now += REDEEM_RETRY_MS;
        t.run(50);
        assert_eq!(hosts(&t), [vec![true], vec![false]], "nothing changed");
        assert_eq!(ask(&t, high), left, "the card waits for its no");
        let chat = t.m[low].device_chat(&t.m[high].key());
        let other = tempfile::tempdir().unwrap();
        t.m[low]
            .choose_device_folder(other.path().into(), t.now)
            .unwrap();
        assert_eq!(
            t.m[low].chat_meta(&chat).unwrap().project.as_deref(),
            real_path(other.path()).as_deref(),
            "a new work folder reaches the link's chat"
        );
        t.m[high].approve_join(&left, false, t.now).unwrap();
        assert!(t.m[high].device_list().waiting.is_empty());
    }

    /// 757 re-review: the laptop holds a link from before circles (Home hosted it; Home's circle never came) and the
    /// phone asks it. The laptop removes Home and says yes to the phone without pairing Home again: refused, since the
    /// yes would found a circle that never merges with Home's. Pairing again the way the message names it (the laptop
    /// uses a new code from Home, Home says yes) brings Home's circle, also when Home already has one with a tablet:
    /// the phone's yes then grows that one circle, and every computer of it lists the phone.
    #[test]
    fn a_yes_after_removing_the_computer_being_joined_waits_for_pairing_it_again() {
        for with_tablet in [false, true] {
            let net = MemNetwork::new();
            let mut t = Trio::new(&net);
            let mut tablet = machine(&net, "Rae");
            tablet.acknowledge(T0).unwrap();
            tablet.set_device_name("Tablet");
            let (home, laptop, phone) = (t.m[0].key(), t.m[1].key(), t.m[2].key());
            assert!(t.m[0].social.link_device(DeviceLink {
                key: laptop,
                name: "Laptop".into(),
                since: t.now,
                host: true,
                kind: DeviceKind::Computer,
                expires_at: None,
            }));
            t.link_laptop_to_home(false);
            let run = |t: &mut Trio, tablet: &mut Machine, rounds: usize| {
                for _ in 0..rounds {
                    t.run(1);
                    tablet.pump(t.now).unwrap();
                    yes_to_held(tablet, t.now);
                }
            };
            if with_tablet {
                let code = t.m[0].device_code(t.now).unwrap();
                let now = t.now;
                let h = &mut t.m[0];
                let r = (tablet.redeem_blocking(&code.link, true, now, || h.pump(now).unwrap()))
                    .unwrap();
                assert_eq!(r["reply"], "pending", "{r}");
                let wait = t.m[0].device_list().waiting;
                t.m[0].approve_join(&wait[0].request, true, t.now).unwrap();
                t.now += REDEEM_RETRY_MS;
                for _ in 0..1500 {
                    if tablet.social.circle().is_some_and(|c| c.is_member(&home)) {
                        break;
                    }
                    run(&mut t, &mut tablet, 1);
                }
                let tk = tablet.key();
                assert!(t.m[0]
                    .social
                    .circle()
                    .is_some_and(|c| c.is_member(&tk) && !c.is_member(&laptop)));
            }
            let request = t.phone_asks_laptop();
            assert_eq!(
                t.m[1].approve_join(&request, true, t.now).unwrap_err(),
                LINKED
            );
            assert!(t.m[1].unlink(&home.to_hex(), t.now).unwrap());
            run(&mut t, &mut tablet, 3);
            assert_eq!(
                t.m[1].approve_join(&request, true, t.now).unwrap_err(),
                REMOVED
            );
            assert!(t.m[1].social.circle().is_none(), "no circle founded");
            t.redeem(0, 1, json!({ "into": "device" }));
            run(&mut t, &mut tablet, 3);
            let wait = t.m[0].device_list().waiting;
            let again = wait.iter().find(|w| w.name == "Laptop").unwrap();
            t.m[0].approve_join(&again.request, true, t.now).unwrap();
            t.now += REDEEM_RETRY_MS;
            let mut yes = t.m[1].approve_join(&request, true, t.now);
            for _ in 0..1500 {
                let Err(e) = &yes else { break };
                assert!(
                    e.starts_with("This computer is still joining Home PC's devices."),
                    "{e}"
                );
                run(&mut t, &mut tablet, 1);
                yes = t.m[1].approve_join(&request, true, t.now);
            }
            yes.unwrap();
            t.now += REDEEM_RETRY_MS;
            let mut every = vec![home, laptop, phone];
            if with_tablet {
                every.push(tablet.key());
            }
            let one = |m: &Machine| {
                m.social.circle().is_some_and(|c| {
                    c.members().count() == every.len() && every.iter().all(|k| c.is_member(k))
                })
            };
            for _ in 0..1500 {
                if t.m.iter().all(one) && (!with_tablet || one(&tablet)) {
                    break;
                }
                run(&mut t, &mut tablet, 1);
            }
            assert!(
                t.m.iter().all(one),
                "tablet {with_tablet}: one circle of every computer"
            );
            assert!(
                !with_tablet || names(&tablet).contains(&"Phone".to_string()),
                "the tablet lists the phone"
            );
        }
    }

    /// 757 re-review: only removing the computer this one is still joining holds a request that was already here. In a
    /// circle of two (the laptop joined Home's), removing Home and then saying yes to the phone grows the laptop's
    /// circle; removing a computer whose link this one hosted holds nothing either.
    #[test]
    fn only_removing_the_computer_being_joined_holds_the_yes() {
        let net = MemNetwork::new();
        let mut t = Trio::new(&net);
        t.pair(0, 1);
        let home = t.m[0].key();
        t.until("the laptop is in Home's circle", |t| {
            t.m[1].social.circle().is_some_and(|c| c.is_member(&home))
        });
        let request = t.phone_asks_laptop();
        assert!(t.m[1].unlink(&home.to_hex(), t.now).unwrap());
        (t.m[1].approve_join(&request, true, t.now)).expect("Home removed from a circle of two");
        let phone = t.m[2].key();
        assert!(t.m[1].social.circle().is_some_and(|c| c.is_member(&phone)));

        let net = MemNetwork::new();
        let mut t = Trio::new(&net);
        t.link_laptop_to_home(true);
        let request = t.phone_asks_laptop();
        let home = t.m[0].key().to_hex();
        assert!(t.m[1].unlink(&home, t.now).unwrap());
        (t.m[1].approve_join(&request, true, t.now)).expect("a link the laptop hosted, removed");
    }

    /// 757 re-review: the hold from removing the computer being joined lasts until it is paired again; removing another
    /// link meanwhile does not end it.
    #[test]
    fn removing_another_link_keeps_the_hold_from_removing_the_computer_being_joined() {
        let net = MemNetwork::new();
        let mut t = Trio::new(&net);
        let office = machine(&net, "Rae");
        t.link_laptop_to_home(false);
        assert!(t.m[1].social.link_device(DeviceLink {
            key: office.key(),
            name: "Office".into(),
            since: t.now,
            host: true,
            kind: DeviceKind::Computer,
            expires_at: None,
        }));
        let request = t.phone_asks_laptop();
        let home = t.m[0].key().to_hex();
        assert!(t.m[1].unlink(&home, t.now).unwrap());
        assert!(t.m[1].unlink(&office.key().to_hex(), t.now).unwrap());
        assert_eq!(
            t.m[1].approve_join(&request, true, t.now).unwrap_err(),
            REMOVED
        );
    }

    /// 757 re-review: the way out of the removal hold when Home is gone for good (the hold does not end on its own while
    /// the old request lives): a no to that request, and the phone pairing again after the removal, which is not held.
    #[test]
    fn with_home_gone_a_no_and_pairing_the_device_again_ends_the_removal_hold() {
        let net = MemNetwork::new();
        let mut t = Trio::new(&net);
        t.link_laptop_to_home(false);
        let request = t.phone_asks_laptop();
        t.m[0].shutdown();
        let home = t.m[0].key().to_hex();
        assert!(t.m[1].unlink(&home, t.now).unwrap());
        t.now += 7 * 24 * 3600 * 1000 - 60_000;
        assert_eq!(
            t.m[1].approve_join(&request, true, t.now).unwrap_err(),
            REMOVED
        );
        t.m[1].approve_join(&request, false, t.now).unwrap();
        let again = t.phone_asks_laptop();
        t.m[1].approve_join(&again, true, t.now).unwrap();
        assert!(t.m[1].social.is_device(&t.m[2].key()));
    }

    /// 757 re-review: the hold starts only when the reply to using a code carries its maker's card for that code. A
    /// reply whose card does not check out is refused as malformed, and nothing waits on it or holds the yes.
    #[test]
    fn a_reply_whose_maker_card_does_not_check_out_holds_nothing() {
        use super::super::machine::Redeemed;
        use seq_peer::codes::RedeemReply;
        let net = MemNetwork::new();
        let mut t = Trio::new(&net);
        let request = t.phone_asks_laptop();
        let into = json!({ "into": "device" });
        let made = (t.m[0].create_invite("invitation", Some(into), false, None, t.now)).unwrap();
        let link = made["link"].as_str().unwrap().to_string();
        let now = t.now;
        let (lo, hi) = t.m.split_at_mut(1);
        let (home, laptop) = (&mut lo[0], &mut hi[0]);
        // A join goes only where the code's preview showed (805): the person looks at it first.
        (laptop.redeem_blocking(&link, false, now, || home.pump(now).unwrap())).unwrap();
        let mut step = laptop.redeem_start(&link, true, now).unwrap();
        let mut tampered = false;
        for _ in 0..10_000 {
            let Redeemed::Again(mut ticket) = step else {
                break;
            };
            step = match ticket.poll() {
                Some(Ok(RedeemReply::Pending { request, mut maker })) => {
                    maker.sig = maker.sig.chars().rev().collect();
                    tampered = true;
                    let reply = RedeemReply::Pending { request, maker };
                    laptop.redeem_finish(ticket, Ok(reply), now).unwrap()
                }
                Some(reply) => laptop.redeem_finish(ticket, reply, now).unwrap(),
                None => {
                    home.pump(now).unwrap();
                    laptop.pump(now).unwrap();
                    Redeemed::Again(ticket)
                }
            };
        }
        let Redeemed::Done(shown) = step else {
            panic!("no answer")
        };
        assert!(tampered);
        assert_eq!(
            (&shown["reply"], &shown["why"]),
            (&json!("refused"), &json!("malformed")),
            "{shown}"
        );
        (t.m[1].approve_join(&request, true, t.now)).expect("nothing waits on that reply");
    }

    /// 757 re-review: every code this computer used and still waits on holds the yes, not only the first: a code nobody
    /// answered stops holding after a code's life, and Home's code used after that still holds.
    #[test]
    fn a_later_code_still_holds_after_an_earlier_one_ends() {
        let net = MemNetwork::new();
        let mut t = Trio::new(&net);
        let mut office = machine(&net, "Rae");
        office.acknowledge(T0).unwrap();
        office.set_device_name("Office");
        let into = json!({ "into": "device" });
        let made = (office.create_invite("invitation", Some(into), false, None, t.now)).unwrap();
        let link = made["link"].as_str().unwrap().to_string();
        let now = t.now;
        let r = (t.m[1].redeem_blocking(&link, true, now, || office.pump(now).unwrap())).unwrap();
        assert_eq!(r["reply"], "pending", "{r}");
        t.now += seq_peer::codes::DEVICE_TTL_MS;
        t.redeem(0, 1, json!({ "into": "device" }));
        let request = t.phone_asks_laptop();
        assert_eq!(
            t.m[1].approve_join(&request, true, t.now).unwrap_err(),
            HELD
        );
    }

    /// 757 re-review: only joining another computer holds the yes. A served remote's yes is never held (it never joins a
    /// circle); a link this computer hosts holds nothing (no other circle is on its way); using another's remote code
    /// joins nothing.
    #[test]
    fn only_joining_another_computer_holds_the_yes() {
        let net = MemNetwork::new();
        let mut t = Trio::new(&net);
        t.link_laptop_to_home(false);
        t.redeem(1, 2, json!({ "into": "device", "kind": "remote" }));
        let wait = t.m[1].device_list().waiting;
        assert_eq!(wait[0].kind, DeviceKind::Remote);
        (t.m[1].approve_join(&wait[0].request, true, t.now)).expect("a remote's yes");

        let net = MemNetwork::new();
        let mut t = Trio::new(&net);
        t.link_laptop_to_home(true);
        let request = t.phone_asks_laptop();
        (t.m[1].approve_join(&request, true, t.now)).expect("a hosted link holds nothing");

        let net = MemNetwork::new();
        let mut t = Trio::new(&net);
        t.redeem(0, 1, json!({ "into": "device", "kind": "remote" }));
        let request = t.phone_asks_laptop();
        (t.m[1].approve_join(&request, true, t.now)).expect("a remote code joins nothing");
    }

    /// 757 round 5: Home's circle lists the laptop, but the laptop never took it: it came late (the laptop is linked and
    /// has no circle yet), or the laptop still had a circle of its own (a circle of one, after removing the phone). The
    /// way out the laptop names: remove Home here (which ends only the link: Home's circle still lists the laptop), use
    /// a new code from Home on this computer. Home's yes to that request goes through, Home's circle reaches the laptop,
    /// and the laptop's yes to the tablet then grows that one circle.
    #[test]
    fn pairing_again_the_named_way_goes_through_while_homes_circle_still_lists_this_computer() {
        fn go(t: &mut Trio, tablet: &mut Machine, rounds: usize) {
            for _ in 0..rounds {
                t.run(1);
                tablet.pump(t.now).unwrap();
                yes_to_held(tablet, t.now);
            }
        }
        fn settle(t: &mut Trio, tablet: &mut Machine, turns: usize) {
            for _ in 0..turns {
                t.now += REDEEM_RETRY_MS;
                go(t, tablet, 200);
            }
        }
        for case in ["late circle", "own circle before"] {
            let net = MemNetwork::new();
            let mut t = Trio::new(&net);
            let mut tablet = machine(&net, "Rae");
            tablet.acknowledge(T0).unwrap();
            tablet.set_device_name("Tablet");
            let (home, laptop) = (t.m[0].key(), t.m[1].key());
            if case == "own circle before" {
                t.pair(1, 2);
                t.pair(0, 1);
                settle(&mut t, &mut tablet, 2);
                let phone = t.m[2].key().to_hex();
                assert!(t.m[1].unlink(&phone, t.now).unwrap());
                settle(&mut t, &mut tablet, 2);
                let count = t.m[1].social.circle().map(|c| c.members().count());
                assert_eq!(count, Some(1), "the laptop's own circle is itself alone");
            }
            let code = t.m[1].device_code(t.now).unwrap();
            let now = t.now;
            let l = &mut t.m[1];
            let r =
                (tablet.redeem_blocking(&code.link, true, now, || l.pump(now).unwrap())).unwrap();
            assert_eq!(r["reply"], "pending", "{r}");
            let request = t.m[1].device_list().waiting[0].request.clone();
            if case == "late circle" {
                t.redeem(0, 1, json!({ "into": "device" }));
                t.run(3);
                let wait = t.m[0].device_list().waiting;
                t.m[0].approve_join(&wait[0].request, true, t.now).unwrap();
                t.now += REDEEM_RETRY_MS;
                for _ in 0..1500 {
                    if linked(&t.m[1], &home) || t.m[1].social.circle().is_some() {
                        break;
                    }
                    t.run(1);
                }
                assert!(
                    t.m[1].social.circle().is_none(),
                    "the link lands before the circle"
                );
            }
            let listed = |t: &Trio| t.m[0].social.circle().is_some_and(|c| c.is_member(&laptop));
            assert!(listed(&t), "{case}: Home's circle lists the laptop");
            let err = t.m[1].approve_join(&request, true, t.now).unwrap_err();
            assert_eq!(err, LINKED, "{case}");
            assert!(t.m[1].unlink(&home.to_hex(), t.now).unwrap());
            settle(&mut t, &mut tablet, 2);
            assert!(!linked(&t.m[0], &laptop), "{case}: Home heard the removal");
            assert!(listed(&t), "{case}: the removal ended only the link");
            let err = t.m[1].approve_join(&request, true, t.now).unwrap_err();
            assert_eq!(err, REMOVED, "{case}");
            t.redeem(0, 1, json!({ "into": "device" }));
            go(&mut t, &mut tablet, 3);
            let wait = t.m[0].device_list().waiting;
            let again = wait.iter().find(|w| w.name == "Laptop").unwrap();
            (t.m[0].approve_join(&again.request, true, t.now))
                .unwrap_or_else(|e| panic!("{case}: Home's yes to the laptop: {e}"));
            t.now += REDEEM_RETRY_MS;
            let mut yes = t.m[1].approve_join(&request, true, t.now);
            for _ in 0..1500 {
                let Err(e) = &yes else { break };
                assert!(
                    e.starts_with("This computer is still joining Home PC's devices."),
                    "{case}: {e}"
                );
                go(&mut t, &mut tablet, 1);
                yes = t.m[1].approve_join(&request, true, t.now);
            }
            yes.unwrap_or_else(|e| panic!("{case}: the laptop's yes to the tablet: {e}"));
            t.now += REDEEM_RETRY_MS;
            let every = [home, laptop, tablet.key()];
            let one = |m: &Machine| {
                m.social.circle().is_some_and(|c| {
                    c.members().count() == every.len() && every.iter().all(|k| c.is_member(k))
                })
            };
            for _ in 0..1500 {
                if one(&t.m[0]) && one(&t.m[1]) && one(&tablet) {
                    break;
                }
                go(&mut t, &mut tablet, 1);
            }
            assert!(
                one(&t.m[0]) && one(&t.m[1]) && one(&tablet),
                "{case}: one circle of Home, the laptop and the tablet"
            );
            assert!(names(&t.m[0]).contains(&"Tablet".to_string()), "{case}");
        }
    }

    /// 757 round 5: two computers of one circle with no link between them (Home paired the laptop, the laptop paired the
    /// phone) pair either way, as the app asks when one has no Pilot on the other ("pair it again"): the maker's yes
    /// links them, the maker hosting the link's chat, the joiner hears the link that makes its Pilot, and the circle
    /// stays the one circle of three.
    #[test]
    fn two_computers_of_one_circle_with_no_link_between_them_pair_either_way() {
        for (maker, joiner) in [(0, 2), (2, 0)] {
            let net = MemNetwork::new();
            let mut t = Trio::new(&net);
            t.pair(0, 1);
            let home = t.m[0].key();
            t.until("the laptop is in Home's circle", |t| {
                t.m[1].social.circle().is_some_and(|c| c.is_member(&home))
            });
            t.pair(1, 2);
            let three = |t: &Trio| {
                (t.m.iter()).all(|m| m.social.circle().is_some_and(|c| c.members().count() == 3))
            };
            t.until("one circle of three everywhere", three);
            let (mk, jk) = (t.m[maker].key(), t.m[joiner].key());
            assert!(!linked(&t.m[maker], &jk) && !linked(&t.m[joiner], &mk));
            t.events[joiner].clear();
            t.redeem(maker, joiner, json!({ "into": "device" }));
            t.run(3);
            let wait = t.m[maker].device_list().waiting;
            (t.m[maker].approve_join(&wait[0].request, true, t.now))
                .unwrap_or_else(|e| panic!("{maker} pairs {joiner}: {e}"));
            t.now += REDEEM_RETRY_MS;
            t.until("the joiner is linked", |t| linked(&t.m[joiner], &mk));
            let host = |t: &Trio, i: usize, k: KeyId| {
                (t.m[i].social.devices().iter())
                    .find(|d| d.key == k)
                    .map(|d| d.host)
            };
            assert_eq!(
                (host(&t, maker, jk), host(&t, joiner, mk)),
                (Some(true), Some(false)),
                "{maker} pairs {joiner}: the maker hosts the link's chat"
            );
            assert!(
                t.events[joiner].iter().any(|(n, v)| n == "peers://device"
                    && v["linked"] == true
                    && v["host"] == false
                    && v["key"] == json!(mk)),
                "{maker} pairs {joiner}: the joiner hears the link"
            );
            assert!(
                three(&t),
                "{maker} pairs {joiner}: still one circle of three"
            );
        }
    }

    /// 757 round 5: the laptop has a circle of its own (with the phone) and joined Home, whose circle never merged with
    /// it, so Home is no member of the laptop's circle. Home then uses the laptop's device code, or its remote code. A
    /// yes would make the laptop host the link's chat Home hosts (for a remote, also turn the link into a remote that
    /// ends in 30 days): it is refused before anything changes, and a new work folder chosen on Home still reaches the
    /// link's chat.
    #[test]
    fn a_request_from_the_computer_that_hosts_this_ones_link_is_refused_whatever_the_circles() {
        for kind in ["computer", "remote"] {
            let net = MemNetwork::new();
            let mut t = Trio::new(&net);
            t.pair(1, 2);
            t.pair(0, 1);
            let (home, laptop) = (t.m[0].key(), t.m[1].key());
            t.now += REDEEM_RETRY_MS;
            t.run(200);
            assert!(
                (t.m[1].social.circle())
                    .is_some_and(|c| c.members().count() == 2 && !c.is_member(&home)),
                "{kind}: the laptop keeps its own circle"
            );
            let link = |t: &Trio, i: usize, k: KeyId| {
                (t.m[i].social.devices().iter())
                    .find(|d| d.key == k)
                    .map(|d| (d.host, d.kind))
            };
            let both = |t: &Trio| (link(t, 0, laptop), link(t, 1, home));
            let before = (
                Some((true, DeviceKind::Computer)),
                Some((false, DeviceKind::Computer)),
            );
            assert_eq!(both(&t), before, "{kind}");
            t.redeem(1, 0, json!({ "into": "device", "kind": kind }));
            t.run(3);
            let wait = t.m[1].device_list().waiting;
            let request = wait.iter().find(|w| w.name == "Home PC").unwrap();
            let request = request.request.clone();
            let yes = t.m[1].approve_join(&request, true, t.now);
            t.now += REDEEM_RETRY_MS;
            t.run(50);
            assert_eq!(
                (yes, both(&t)),
                (Err(ALREADY.to_string()), before),
                "{kind}: refused, nothing changed"
            );
            let waits =
                |t: &Trio| (t.m[1].device_list().waiting.iter()).any(|w| w.request == request);
            assert!(waits(&t), "{kind}: the card waits for its no");
            let chat = t.m[0].device_chat(&laptop);
            let other = tempfile::tempdir().unwrap();
            t.m[0]
                .choose_device_folder(other.path().into(), t.now)
                .unwrap();
            assert_eq!(
                t.m[0].chat_meta(&chat).unwrap().project.as_deref(),
                real_path(other.path()).as_deref(),
                "{kind}: a new work folder on Home reaches the link's chat"
            );
            t.m[1].approve_join(&request, false, t.now).unwrap();
            assert!(!waits(&t), "{kind}");
        }
    }

    /// 757 round 5: a name in a refusal is shown as a card shows a name another machine sent: no control characters
    /// (they do not count toward the 32), cut with an ellipsis after 32. Every caller passes a name already checked as a
    /// plain line, so this calls `shown` itself.
    #[test]
    fn a_name_in_a_refusal_drops_control_characters() {
        assert_eq!(shown(" Home\u{7}\u{1b}PC\u{0} "), "HomePC");
        let w = "W".repeat(16);
        assert_eq!(shown(&format!("{w}\u{7}{w}")), "W".repeat(32));
        assert_eq!(
            shown(&format!("{w}\u{7}{w}W")),
            format!("{}\u{2026}", "W".repeat(32))
        );
    }

    /// 538: a link whose computer has no work folder (it was removed) ends the ask at once on the asker, with the
    /// reason, instead of leaving it Queued; nothing runs in another folder.
    #[test]
    fn an_ask_to_a_computer_with_no_work_folder_fails_at_once_on_the_asker() {
        let mut p = paired(&MemNetwork::new(), Some(Mode::Auto));
        std::fs::remove_dir_all(p.dir.path()).unwrap();
        let hk = p.home.key().to_hex();
        let sent = p
            .laptop
            .device_ask(
                &hk,
                "claude",
                "run the tests",
                Mode::Auto,
                Some((7, "task-7".into())),
                None,
                p.now,
            )
            .unwrap();
        let chat = sent["chat_id"].as_str().unwrap().to_string();
        p.until("the laptop hears the ask failed", |p| {
            p.el.iter()
                .any(|(n, v)| n == "peers://device_done" && v["ok"] == false)
        });
        assert!(p.home.take_runs().is_empty(), "nothing runs on home");
        let done =
            p.el.iter()
                .find(|e| e.0 == "peers://device_done")
                .unwrap()
                .1
                .clone();
        assert_eq!(done["text"], "Home PC has no work folder yet.");
        assert_eq!(done["authoritative"], true);
        let run = done["run"].as_str().unwrap().to_string();
        p.laptop
            .device_receipt_committed(&chat, &run, "task-7", false, true)
            .unwrap();
        assert_eq!(p.laptop.dev.device_asks[0].status, DeviceAskStatus::Failed);
    }

    /// 538: the work folder is chosen on home through its command; the first ask over the new link runs there, never
    /// in a path the laptop names; a new choice reaches the link's chat; a restart restores it.
    #[test]
    fn the_first_ask_over_a_new_link_runs_in_the_work_folder_chosen_here() {
        let mut p = paired(&MemNetwork::new(), Some(Mode::Auto));
        let (_, run) = ask(&mut p, "run the tests", Mode::Auto);
        assert_eq!(
            run.project.as_deref(),
            real_path(p.dir.path()).as_deref(),
            "the laptop's /project/demo is never used"
        );
        let other = tempfile::tempdir().unwrap();
        p.home
            .choose_device_folder(other.path().into(), p.now)
            .unwrap();
        let chat = p.chat();
        let meta = p.home.chat_meta(&chat).unwrap().project.clone();
        assert_eq!(
            meta.as_deref(),
            real_path(other.path()).as_deref(),
            "every link's chat home hosts"
        );
        assert_eq!(
            p.home.device_list().devices[0].folder,
            real_path(other.path()).map(|p| p.display().to_string())
        );
        p.home.dev.folder = None;
        p.home.load_devices(p.now).unwrap();
        assert_eq!(
            p.home.work_folder().as_deref(),
            real_path(other.path()).as_deref(),
            "kept with the device state"
        );
    }

    /// The New-thread picker on a linked computer must not list this Mac's projects: a linked computer tells this one
    /// its own work folder, where every run it takes from the link's chat works, and its row here carries it; a new
    /// choice there reaches this side, and is kept here across a restart while that computer is away.
    #[test]
    fn a_linked_computer_row_carries_its_own_work_folder() {
        let net = MemNetwork::new();
        let mut p = paired(&net, None);
        let row = |m: &Machine, k: &KeyId| {
            (m.device_list().devices.into_iter())
                .find(|d| d.key == k.to_hex())
                .unwrap()
        };
        let home = p.home.work_folder().unwrap().display().to_string();
        p.until(
            "the laptop's row for home carries home's work folder",
            |p| row(&p.laptop, &p.home.key()).folder.as_deref() == Some(home.as_str()),
        );
        let other = tempfile::tempdir().unwrap();
        let now = p.now;
        p.home
            .choose_device_folder(other.path().to_path_buf(), now)
            .unwrap();
        let moved = p.home.work_folder().unwrap().display().to_string();
        assert_ne!(moved, home);
        p.until("home's new work folder reaches the laptop", |p| {
            row(&p.laptop, &p.home.key()).folder.as_deref() == Some(moved.as_str())
        });
        assert_eq!(
            row(&p.home, &p.laptop.key()).folder,
            None,
            "the laptop chose none"
        );
        restart(&mut p.laptop, &net, p.now);
        assert_eq!(
            row(&p.laptop, &p.home.key()).folder.as_deref(),
            Some(moved.as_str()),
            "kept while home has not connected again"
        );
    }

    /// Environments and the computers you can connect have different icons: a
    /// linked computer tells this one what it is when it joins and when that changes, and its row here carries it,
    /// kept across a restart; this computer's own row carries its system's. A word outside the Devices set is not sent.
    #[test]
    fn a_linked_computer_row_carries_the_form_it_reports() {
        let net = MemNetwork::new();
        let mut p = paired(&net, None);
        let row = |m: &Machine, k: &KeyId| {
            (m.device_list().devices.into_iter())
                .find(|d| d.key == k.to_hex())
                .unwrap()
        };
        assert_eq!(
            p.laptop.device_list().devices[0].form.as_deref(),
            Some(this_form()),
            "this computer's own"
        );
        p.home.social.set_form(Some("monitor"));
        p.laptop.social.set_form(Some("laptop"));
        p.until("each row carries what the other computer is", |p| {
            row(&p.laptop, &p.home.key()).form.as_deref() == Some("monitor")
                && row(&p.home, &p.laptop.key()).form.as_deref() == Some("laptop")
        });
        p.home.social.set_form(Some("toaster"));
        p.home.social.set_form(Some("server"));
        p.until("a change reaches the other computer", |p| {
            row(&p.laptop, &p.home.key()).form.as_deref() == Some("server")
        });
        restart(&mut p.laptop, &net, p.now);
        assert_eq!(
            row(&p.laptop, &p.home.key()).form.as_deref(),
            Some("server"),
            "kept while home has not connected again"
        );
    }

    /// The system's answer for each platform: a Mac by its model or battery, a Windows PC by its battery flag (128 is
    /// none: a desktop), Linux by its battery, then its display.
    #[test]
    fn this_computer_reads_its_form_from_its_system() {
        assert_eq!(mac_form("Mac17,2", true), "laptop");
        assert_eq!(mac_form("MacBookPro18,1", false), "laptop");
        assert_eq!(mac_form("Mac14,3", false), "monitor");
        assert_eq!(
            windows_form(Some(128)),
            "monitor",
            "no system battery: a desktop"
        );
        assert_eq!(windows_form(Some(1)), "laptop", "a battery, high");
        assert_eq!(windows_form(Some(8)), "laptop", "a battery, charging");
        assert_eq!(windows_form(Some(255)), "monitor", "unknown");
        assert_eq!(windows_form(None), "monitor", "not read");
        assert_eq!(linux_form(true, false), "laptop");
        assert_eq!(linux_form(false, false), "server");
        assert_eq!(linux_form(false, true), "monitor");
        assert!(seq_peer::social::DEVICE_FORMS.contains(&this_form()));
    }

    /// A device code works away from home too: with relays on, a device code is made only
    /// once this computer has reached a relay, so the code carries where to meet it; before that it is refused plainly
    /// (a code with no relay is found on the same network only).
    #[test]
    fn a_device_code_waits_for_a_relay_when_relays_are_on() {
        let net = MemNetwork::new();
        let mut home = machine(&net, "Rae");
        home.acknowledge(T0).unwrap();
        net.set_relay(Some(0));
        assert_eq!(
            home.device_code(T0).unwrap_err(),
            "Still reaching the relay. Try again in a moment."
        );
        net.set_relay(Some(3));
        let code = home.device_code(T0).unwrap();
        let parsed = seq_peer::code::Code::parse(&code.link).unwrap();
        assert_eq!(parsed.relay_hint(), 3);
        net.set_relay(None);
        assert!(
            home.device_code(T0).is_ok(),
            "relays off: the network itself"
        );
    }

    #[tokio::test(start_paused = true)]
    async fn device_link_waits_for_the_joiners_relay_before_asking_for_approval() {
        use super::super::commands::{link_device, PeersApp};
        use std::sync::Arc;
        use tokio::time::{sleep, Duration, Instant};

        for (hint, ready_ms, expected_ms) in [
            (Some(0), Some(4_000), 4_000),
            (Some(0), None, 8_000),
            (Some(3), None, 0),
            (None, None, 0),
        ] {
            let net = MemNetwork::new();
            let mut home = machine(&net, "Home");
            home.acknowledge(now_ms()).unwrap();
            net.set_relay(Some(3));
            let code = home.device_code(now_ms()).unwrap().link;
            let laptop = Arc::new(PeersApp::on(machine(&net, "Laptop")));
            net.set_relay(hint);
            let (preview, ()) = tokio::join!(biased;
                link_device(&laptop, code.clone(), false),
                async { home.pump(now_ms()).unwrap() }
            );
            let number = preview.unwrap()["offer"]["pair_number"].clone();
            assert!(number.is_string());
            assert!(!laptop.with(|m| Ok(m.consented())).unwrap());

            let start = Instant::now();
            let submit = link_device(&laptop, code, true);
            tokio::pin!(submit);
            let reply = loop {
                tokio::select! {
                    reply = &mut submit => break reply.unwrap(),
                    _ = sleep(Duration::from_millis(50)) => {}
                }
                let ms = start.elapsed().as_millis();
                assert!(ms < expected_ms + 500, "join stalled at {ms} ms");
                home.pump(now_ms()).unwrap();
                if ms < expected_ms {
                    assert!(home.pending_joins().is_empty(), "sent early at {ms} ms");
                }
                if ready_ms.is_some_and(|at| ms >= at) {
                    net.set_relay(Some(3));
                }
            };
            assert_eq!(reply["reply"], "pending");
            let requests = home.pending_joins();
            assert_eq!(requests.len(), 1);
            assert_eq!(requests[0]["pair_number"], number);
            assert_eq!(requests[0]["request"], reply["request"]);
            assert!(!laptop
                .with(|m| Ok(m.social.is_device(&home.key())))
                .unwrap());
        }
    }

    #[tokio::test(start_paused = true)]
    async fn device_link_requires_the_same_preview_after_waiting_for_the_relay() {
        use super::super::commands::{link_device, parse_code, PeersApp};

        let net = MemNetwork::new();
        let mut home = machine(&net, "Home");
        home.acknowledge(now_ms()).unwrap();
        let raw = home.device_code(now_ms()).unwrap().link;
        let code = parse_code(&raw).unwrap();
        let mut laptop = machine(&net, "Laptop");
        laptop
            .redeem_blocking(&raw, false, now_ms(), || home.pump(now_ms()).unwrap())
            .unwrap();
        let laptop = std::sync::Arc::new(PeersApp::on(laptop));
        net.set_relay(Some(0));
        let (reply, ()) = tokio::join!(biased; link_device(&laptop, raw, true), async {
            laptop.with_quiet(|m| {
                assert!(m.consented());
                m.forget_offer(&code);
                Ok(())
            }).unwrap();
            net.set_relay(Some(3));
        });
        assert_eq!(reply.unwrap_err(), "Check the pairing code first.");
        home.pump(now_ms()).unwrap();
        assert!(home.pending_joins().is_empty());
    }

    /// A computer named past the 80 bytes a card carries (27 CJK characters) still makes a device code, named with the
    /// most of that name that fits.
    #[test]
    fn a_device_code_names_a_computer_of_wide_characters() {
        let net = MemNetwork::new();
        let mut home = machine(&net, "Rae");
        home.acknowledge(T0).unwrap();
        let wide = char::from_u32(0x4e2d).unwrap();
        let into = json!({ "into": "device", "name": wide.to_string().repeat(27) });
        let made = home
            .create_invite("invitation", Some(into), false, None, T0)
            .unwrap();
        assert_eq!(made["into"]["name"], wide.to_string().repeat(26));
    }

    /// 538, rewritten (a yes once failed with "Choose a work folder first" and the other computer showed
    /// nothing): a yes with no work folder here links both computers; the folder is a later step (an
    /// ask fails with the reason until it is chosen). A file named as the folder is still refused.
    #[test]
    fn a_yes_without_a_work_folder_links_and_a_file_is_not_a_folder() {
        let net = MemNetwork::new();
        let (mut home, mut laptop) = (machine(&net, "Rae"), machine(&net, "Rae"));
        home.acknowledge(T0).unwrap();
        laptop.acknowledge(T0).unwrap();
        let code = home.device_code(T0).unwrap();
        let r = laptop
            .redeem_blocking(&code.link, true, T0, || home.pump(T0).unwrap())
            .unwrap();
        assert_eq!(r["reply"], "pending", "{r}");
        let mut now = T0;
        while home.pending_joins().is_empty() && now < T0 + 30_000 {
            now += 20;
            home.pump(now).unwrap();
            laptop.pump(now).unwrap();
        }
        let req = home.pending_joins()[0]["request"].to_string();
        let req = req.trim_matches('"');
        assert!(home.work_folder().is_none());
        home.approve_join(req, true, now).unwrap();
        while laptop.device_list().confirm.is_empty() && now < T0 + 120_000 {
            now += 20;
            home.pump(now).unwrap();
            laptop.pump(now).unwrap();
        }
        let key = laptop.device_list().confirm[0].request.clone();
        laptop.confirm_pairing(&key, true, now).unwrap();
        while (home.device_list().devices.len() < 2 || laptop.device_list().devices.len() < 2)
            && now < T0 + 240_000
        {
            now += 20;
            home.pump(now).unwrap();
            laptop.pump(now).unwrap();
        }
        assert_eq!(home.device_list().devices.len(), 2, "home lists the laptop");
        assert_eq!(
            laptop.device_list().devices.len(),
            2,
            "the laptop lists home"
        );
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("notes.txt");
        std::fs::write(&file, "x").unwrap();
        assert_eq!(
            home.choose_device_folder(file, now).unwrap_err(),
            "That is not a folder."
        );
        home.choose_device_folder(dir.path().into(), now).unwrap();
        assert!(home.work_folder().is_some());
    }

    /// 609: only an absolute path to a folder on this computer's own drives is a work folder, stored as the disk resolves
    /// it; a relative path, `..`, a drive root, the home folder or one above it, a system folder, a share or a device path
    /// are refused, and nothing is stored.
    #[test]
    fn a_work_folder_is_a_resolved_absolute_folder_and_never_a_root_home_or_system_folder() {
        let net = MemNetwork::new();
        let mut m = machine(&net, "Rae");
        m.acknowledge(T0).unwrap();
        let base = tempfile::tempdir().unwrap();
        let home = base.path().join("home");
        std::fs::create_dir_all(home.join("work")).unwrap();
        std::fs::create_dir_all(home.join("work-other")).unwrap();
        m.set_home(Some(home.clone()));
        let real = real_path(&home.join("work")).unwrap();
        let root: PathBuf = real.ancestors().last().unwrap().into();
        let system: PathBuf = if cfg!(windows) {
            std::env::var_os("SystemRoot").unwrap().into()
        } else {
            "/etc".into()
        };
        let not_home = "Your home folder cannot be the work folder. Choose a folder inside it.";
        let mut refused = vec![
            (
                PathBuf::from("work"),
                "Choose the folder's full path, not a relative one.",
            ),
            (
                home.join("work-other/../work"),
                "Choose the folder itself, with no .. in its path.",
            ),
            (
                root,
                "A whole drive cannot be the work folder. Choose a folder on it.",
            ),
            (home.clone(), not_home),
            (base.path().into(), not_home),
            (system, "A system folder cannot be the work folder."),
        ];
        if cfg!(windows) {
            let elsewhere =
                "Choose a folder on this computer's own drives, not a network or device path.";
            let fwd = real
                .display()
                .to_string()
                .replace(std::path::MAIN_SEPARATOR, "/");
            refused.push((format!("//?/{fwd}").into(), elsewhere));
            refused.push(("//localhost/c$/Windows".into(), elsewhere));
        }
        for (folder, why) in refused {
            let shown = folder.display().to_string();
            assert_eq!(
                m.choose_device_folder(folder, T0).unwrap_err(),
                why,
                "{shown}"
            );
            assert_eq!(m.dev.folder, None, "nothing stored for {shown}");
        }
        // A trailing separator, and (Windows) another letter case, store the folder as the disk resolves it.
        let typed = format!("{}/", home.join("work").display());
        let typed = if cfg!(windows) {
            typed.to_uppercase()
        } else {
            typed
        };
        m.choose_device_folder(typed.into(), T0).unwrap();
        assert_eq!(m.dev.folder.as_deref(), Some(real.as_path()));
        assert_eq!(
            m.device_list().devices[0].folder,
            Some(real.display().to_string()),
            "the row says what was stored"
        );
    }

    /// 609: a work folder replaced by a junction or symlink since it was chosen (it now resolves elsewhere) ends the ask
    /// at once on the asker, with the reason; nothing runs, in it or where it now leads.
    #[test]
    fn an_ask_after_the_work_folder_was_replaced_by_a_link_fails_at_once_on_the_asker() {
        let mut p = paired(&MemNetwork::new(), Some(Mode::Auto));
        let elsewhere = tempfile::tempdir().unwrap();
        let folder = p.dir.path().to_path_buf();
        std::fs::remove_dir_all(&folder).unwrap();
        #[cfg(windows)]
        {
            let mut c = std::process::Command::new("cmd");
            sequence_core::process::hide_console(&mut c);
            let made = c
                .args(["/C", "mklink", "/J"])
                .arg(&folder)
                .arg(elsewhere.path());
            assert!(made.output().unwrap().status.success(), "mklink /J");
        }
        #[cfg(unix)]
        std::os::unix::fs::symlink(elsewhere.path(), &folder).unwrap();
        let hk = p.home.key().to_hex();
        let task = Some((7, "task-7".into()));
        (p.laptop)
            .device_ask(
                &hk,
                "claude",
                "run the tests",
                Mode::Auto,
                task,
                None,
                p.now,
            )
            .unwrap();
        p.until("the laptop hears the ask failed", |p| {
            p.el.iter()
                .any(|(n, v)| n == "peers://device_done" && v["ok"] == false)
        });
        assert!(p.home.take_runs().is_empty(), "nothing runs on home");
        let done = &p
            .el
            .iter()
            .find(|e| e.0 == "peers://device_done")
            .unwrap()
            .1;
        assert_eq!(
            done["text"],
            "Home PC's work folder now leads somewhere else. Choose it again on Home PC."
        );
        assert_eq!(
            p.home.work_folder(),
            None,
            "a yes to a new device code waits for a new choice"
        );
        // The link itself, never what it points at.
        let _ = std::fs::remove_dir(&folder).or_else(|_| std::fs::remove_file(&folder));
    }

    /// 609 check (checker): the chat's own "Choose folder" answer (`peer_chat_set_folder` -> `set_folder`) writes the
    /// same `meta.project` a link's runs use, so it is vetted like the Devices row's choice — a drive root is refused
    /// and nothing changes; a stored value that never saw the vet still refuses at run start.
    #[test]
    fn a_folder_picked_on_the_links_chat_row_is_vetted_like_the_devices_row() {
        let mut p = paired(&MemNetwork::new(), Some(Mode::Auto));
        let chat = p.chat();
        let root: PathBuf = real_path(p.dir.path())
            .unwrap()
            .ancestors()
            .last()
            .unwrap()
            .into();
        assert_eq!(
            p.home.set_folder(&chat, root.clone(), p.now).unwrap_err(),
            "A whole drive cannot be the work folder. Choose a folder on it."
        );
        assert_eq!(
            p.home.chat_meta(&chat).unwrap().project.as_deref(),
            real_path(p.dir.path()).as_deref(),
            "the chosen work folder stays"
        );
        // A stored value the vet never saw (written before it, or by any other door) still refuses at run start.
        assert_eq!(
            p.home.work_folder_refusal(Some(root.as_path())),
            Some("A whole drive cannot be the work folder. Choose a folder on it.".into())
        );
        // A plain folder through the same row still takes, stored resolved.
        let ok = tempfile::tempdir().unwrap();
        p.home.set_folder(&chat, ok.path().into(), p.now).unwrap();
        assert_eq!(
            p.home.chat_meta(&chat).unwrap().project.as_deref(),
            real_path(ok.path()).as_deref()
        );
    }

    /// 609 check (checker): more vectors the Devices row refuses — drive-relative, a device namespace path, a verbatim
    /// UNC path, an 8.3 short name of a system folder — or stores resolved: a trailing dot or space, a junction named
    /// directly.
    #[test]
    fn checker_609_vet_extra_vectors() {
        let net = MemNetwork::new();
        let mut m = machine(&net, "Rae");
        m.acknowledge(T0).unwrap();
        let base = tempfile::tempdir().unwrap();
        let home = base.path().join("home");
        std::fs::create_dir_all(home.join("work")).unwrap();
        m.set_home(Some(home.clone()));
        let real = real_path(&home.join("work")).unwrap();
        let elsewhere =
            "Choose a folder on this computer's own drives, not a network or device path.";
        if cfg!(windows) {
            for (folder, why) in [
                // A letter, no root after it: drive-relative, not absolute.
                (
                    "C:work".to_string(),
                    "Choose the folder's full path, not a relative one.",
                ),
                (r"\\.\C:".to_string(), elsewhere),
                (r"\\?\UNC\localhost\c$\Windows".to_string(), elsewhere),
                ("//localhost/c$/Windows".to_string(), elsewhere),
                (
                    "C:/".to_string(),
                    "A whole drive cannot be the work folder. Choose a folder on it.",
                ),
            ] {
                assert_eq!(
                    m.choose_device_folder(folder.clone().into(), T0)
                        .unwrap_err(),
                    why,
                    "{folder}"
                );
                assert_eq!(m.dev.folder, None, "nothing stored for {folder}");
            }
            // An 8.3 short name of a system folder, if the drive still makes them.
            for short in [r"C:\PROGRA~1", r"C:\PROGRA~2"] {
                if std::path::Path::new(short).is_dir() {
                    let err = m.choose_device_folder(short.into(), T0).unwrap_err();
                    eprintln!("8.3 {short} -> {err}");
                    assert_eq!(m.dev.folder, None, "nothing stored for {short}");
                }
            }
            // Trailing dot and trailing space land on the same folder, stored resolved.
            for suffix in [".", " "] {
                let typed = format!("{}{}", home.join("work").display(), suffix);
                m.choose_device_folder(typed.clone().into(), T0).unwrap();
                assert_eq!(
                    m.dev.folder.as_deref(),
                    Some(real.as_path()),
                    "trailing {suffix:?}: {typed}"
                );
            }
            // A junction chosen directly stores where it leads.
            let j = base.path().join("j");
            let mut c = std::process::Command::new("cmd");
            sequence_core::process::hide_console(&mut c);
            assert!(c
                .args(["/C", "mklink", "/J"])
                .arg(&j)
                .arg(home.join("work"))
                .output()
                .unwrap()
                .status
                .success());
            m.choose_device_folder(j.clone(), T0).unwrap();
            assert_eq!(m.dev.folder.as_deref(), Some(real.as_path()), "junction");
            let _ = std::fs::remove_dir(&j);
        }
    }

    /// 978: a pair whose two computers hold one circle with both in it.
    fn circled() -> Pair {
        let mut p = paired(&MemNetwork::new(), None);
        p.until("both are in one circle", |p| {
            let (lk, hk) = (p.laptop.key(), p.home.key());
            let both = |m: &Machine| {
                (m.social.circle()).is_some_and(|c| c.is_member(&lk) && c.is_member(&hk))
            };
            both(&p.home) && both(&p.laptop)
        });
        p
    }

    /// A thread copied from the other computer read as this computer's and a send there started a fresh local turn
    /// with no folder. The copy now runs where it lives: the thread list names that computer, and a send here is refused
    /// in plain words, nothing started. Control: a thread made here runs here.
    #[test]
    fn a_thread_from_the_other_computer_names_it_and_is_never_run_here() {
        use sequence_core::sync::Mutex;
        use std::sync::Arc;
        let Pair {
            mut home,
            laptop,
            mut now,
            dir,
            ..
        } = circled();
        // Home's store holds a thread; the laptop's store takes its copy through the log, as the device sync does.
        let mut home_store = sequence_core::Store::memory_db().unwrap();
        // The copy this test reads is a thread op in the log. Linking no longer backfills threads,
        // so this store turns that scan on.
        home_store.set_auto_thread_backfill(true);
        let t = home_store
            .create_thread("Fix the build", "claude", None)
            .unwrap();
        home_store.add_message(t, "user", "text", "fix it").unwrap();
        let dev = home_store.mem_device().unwrap();
        assert!(home.sync_bind(&dev));
        let store = Arc::new(Mutex::new(sequence_core::Store::memory_db().unwrap()));
        let (copy, mine) = {
            let s = store.lock().unwrap();
            s.mem_apply(&home_store.mem_ops_since(&dev, 0).unwrap())
                .unwrap();
            let copy = s
                .threads()
                .unwrap()
                .into_iter()
                .find(|t| t.title == "Fix the build")
                .unwrap()
                .id;
            (copy, s.create_thread("Desk work", "claude", None).unwrap())
        };
        let hub = sequence_core::approval::ApprovalHub::new(Mode::Auto).0;
        let live = crate::live::Live::new_in(
            store.clone(),
            hub.clone(),
            Default::default(),
            PathBuf::new(),
            PathBuf::new(),
            Arc::new(crate::NoEvents),
            dir.path().to_path_buf(),
            dir.path().to_path_buf(),
            Box::new(Vec::new),
        );
        let peers = Arc::new(super::super::commands::PeersApp::on(laptop));
        assert!(live.peers.set(peers.clone()).is_ok());
        let api = Api {
            store: store.clone(),
            trace_db_path: None,
            hub,
            socket: PathBuf::new(),
            runs: Default::default(),
            events: Arc::new(crate::NoEvents),
            live: Default::default(),
        };
        assert!(api.live.set(live).is_ok());
        let hk = home.key();
        for _ in 0..1500 {
            let known = peers
                .with(|m| Ok(m.social.circle().and_then(|c| c.device_key(&dev))))
                .unwrap();
            if known == Some(hk) {
                break;
            }
            now += 20;
            peers.with(|m| m.pump(now)).unwrap();
            home.pump(now).unwrap();
        }
        let on = api.thread_computers().unwrap();
        assert_eq!(
            on.get(&copy).map(|c| c.name.as_str()),
            Some("Home PC"),
            "the copy names Home"
        );
        // The sync stores this binding for the workbench, which backs the desktop sidebar.
        store
            .lock()
            .unwrap()
            .key_thread_owners(|d| (d == dev).then(|| hk.to_hex()))
            .unwrap();
        let sidebar = api.v2_workbench_snapshot().unwrap();
        let row = |id: i64| {
            sidebar
                .threads
                .iter()
                .find(|t| t.id == id.to_string())
                .unwrap()
        };
        assert_eq!(row(copy).machine_name, "Home PC");
        assert_ne!(row(copy).machine_transport, "local");
        assert_eq!(row(mine).machine_transport, "local");
        let run = |id: i64| {
            crate::rt::block_on(api.run_agent(
                id,
                "go on".into(),
                "claude".into(),
                Mode::Auto,
                None,
                None,
                None,
                None,
                None,
                None,
                Arc::new(|_| true),
            ))
        };
        assert_eq!(
            run(copy).unwrap_err(),
            "This thread runs on Home PC. Continue it there.",
            "refused in plain words"
        );
        let said = store.lock().unwrap().messages(copy, 0, 50).unwrap();
        assert_eq!(said.len(), 1, "nothing started here: {said:?}");
        assert!(
            !on.contains_key(&mine),
            "a thread made here is this computer's"
        );
        assert!(
            matches!(api.run_route(mine), RunRoute::Local),
            "and runs here"
        );

        // Lose the owner after sync. The desktop can still read the copy, but cannot act on it here.
        assert!(on[&copy].online);
        home.shutdown();
        for _ in 0..1500 {
            pump_pair(&api, &mut home, &mut now);
            if !api.thread_computers().unwrap()[&copy].online {
                break;
            }
        }
        assert!(!api.thread_computers().unwrap()[&copy].online);
        let request = serde_json::from_value(json!({
            "thread_id": copy.to_string(), "model": "claude-sonnet-4-6", "effort": "high", "text": "continue"
        })).unwrap();
        assert_eq!(
            api.v2_send_prompt_with_queue(request).unwrap_err(),
            "This thread's computer is offline."
        );

        // A local stop signal on the copy's id catches even a transient local fallback.
        let (tx, mut local) = tokio::sync::oneshot::channel();
        api.runs.register("sentinel", copy, tx);
        let result = api.v2_stop_thread(copy.to_string());
        assert!(matches!(
            local.try_recv(),
            Err(tokio::sync::oneshot::error::TryRecvError::Empty)
        ));
        assert_eq!(result.unwrap_err(), "This thread's computer is offline.");
        let history = api.thread_messages(copy, None, None).unwrap();
        assert_eq!(history.len(), 1);
        assert_eq!(history[0].body, "fix it");

        let (tx, mut stopped) = tokio::sync::oneshot::channel();
        api.runs.register("mine", mine, tx);
        api.v2_stop_thread(mine.to_string()).unwrap();
        assert!(stopped.try_recv().is_ok());
    }

    #[test]
    fn stop_on_a_copy_refuses_a_continuation_on_the_previous_owner() {
        let mut trio = Trio::new(&MemNetwork::new());
        trio.pair(0, 1);
        trio.pair(1, 2);
        let owner = trio.m[0].key();
        let previous = trio.m[2].key();
        let mut source = sequence_core::Store::memory_db().unwrap();
        source.set_auto_thread_backfill(true);
        let original = source.create_thread("Review", "claude", None).unwrap();
        source
            .add_message(original, "user", "text", "review")
            .unwrap();
        let dev = source.mem_device().unwrap();
        assert!(trio.m[0].sync_bind(&dev));
        trio.until("the owner is known and both links can send", |t| {
            let social = &t.m[1].social;
            social.circle().and_then(|c| c.device_key(&dev)) == Some(owner)
                && social.can_send(&owner)
                && social.can_send(&previous)
        });
        let dir = tempfile::tempdir().unwrap();
        let (api, _) = session_app(trio.m.remove(1), dir.path(), vec![]);
        let copy = {
            let store = api.store.lock().unwrap();
            store
                .mem_apply(&source.mem_ops_since(&dev, 0).unwrap())
                .unwrap();
            store
                .thread_with_uid(&source.thread_uid(original).unwrap().unwrap())
                .unwrap()
                .unwrap()
        };
        // A correction to the thread owner can arrive before the old run's receipt.
        let bind = |key| {
            api.peers()
                .unwrap()
                .with(|m| {
                    m.dev.runs.clear();
                    m.dev.runs.insert(
                        (m.device_chat(&key), "run".into()),
                        DeviceRun {
                            key,
                            message_id: "prompt".into(),
                            thread: Some(copy),
                            task: None,
                            text: String::new(),
                            phase: DeviceRunPhase::Streaming { failure: None },
                            questions: vec![],
                        },
                    );
                    Ok(())
                })
                .unwrap();
        };
        let pending = |key| {
            api.peers()
                .unwrap()
                .with(|m| Ok(m.social.pending_for(&key)))
                .unwrap()
        };
        bind(previous);
        let before = (pending(previous), pending(owner));
        let stopped = api.v2_stop_thread(copy.to_string());
        assert_eq!((pending(previous), pending(owner)), before);
        assert_eq!(stopped.unwrap_err(), "The linked run is no longer active.");
        bind(owner);
        api.v2_stop_thread(copy.to_string()).unwrap();
        assert_eq!(
            (pending(previous), pending(owner)),
            (before.0, before.1 + 1)
        );
    }

    #[test]
    fn a_reply_waits_for_the_owner_when_another_computers_message_arrives_first() {
        let mut trio = Trio::new(&MemNetwork::new());
        for m in &mut trio.m {
            m.set_runner(true);
            m.set_device_agents(vec![("claude".into(), "Claude".into(), "claude".into())]);
        }
        trio.pair(0, 1);
        trio.pair(1, 2);
        let owner = trio.m[0].key();
        let writer = trio.m[2].key();
        let mut source = sequence_core::Store::memory_db().unwrap();
        source.set_auto_thread_backfill(true);
        let original = source.create_thread("Build", "claude", None).unwrap();
        source
            .add_message(original, "user", "text", "build")
            .unwrap();
        let uid = source.thread_uid(original).unwrap().unwrap();
        let home = source.mem_device().unwrap();
        let first = source.mem_ops_since(&home, 0).unwrap();

        // The phone replies on its copy. The laptop gets the phone's chain before Home's.
        let phone = sequence_core::Store::memory_db().unwrap();
        phone.mem_apply(&first).unwrap();
        let theirs = phone.thread_with_uid(&uid).unwrap().unwrap();
        phone
            .add_message(theirs, "user", "text", "check it")
            .unwrap();
        let other = phone.mem_device().unwrap();
        // Pairing finishes before the joiner's circle has necessarily arrived.
        trio.until("the phone has joined the circle", |t| {
            t.m[2].social.circle().is_some_and(|c| c.is_member(&writer))
        });
        assert!(trio.m[0].sync_bind(&home));
        assert!(trio.m[2].sync_bind(&other));
        trio.until("both computers can take a reply", |t| {
            let laptop = &t.m[1];
            let Some(circle) = laptop.social.circle() else {
                return false;
            };
            circle.device_key(&home) == Some(owner)
                && circle.device_key(&other) == Some(writer)
                && !laptop.offered_agents(&owner).is_empty()
                && !laptop.offered_agents(&writer).is_empty()
        });
        let circle = trio.m[1].social.circle().unwrap().clone();
        let dir = tempfile::tempdir().unwrap();
        let (api, _) = session_app(trio.m.remove(1), dir.path(), vec![]);
        let copy = {
            let s = api.store.lock().unwrap();
            s.mem_apply(&phone.mem_ops_since(&other, 0).unwrap())
                .unwrap();
            let id = s.thread_with_uid(&uid).unwrap().unwrap();
            assert_eq!(s.thread_owner(id).unwrap().unwrap().device, other);
            id
        };
        let sidebar_row = || {
            // The sync pump can bind a key even for a provisional owner.
            let keyed = api
                .store
                .lock()
                .unwrap()
                .key_thread_owners(|d| circle.device_key(d).map(|k| k.to_hex()))
                .unwrap();
            assert_eq!(keyed, 1);
            let sidebar = api.v2_workbench_snapshot().unwrap();
            let row = sidebar
                .threads
                .iter()
                .find(|t| t.id == copy.to_string())
                .unwrap();
            assert!(row.copy);
            assert!(row.folder.is_empty());
            assert_ne!(row.machine_transport, "local");
            row.clone()
        };
        let waiting = sidebar_row();
        assert_eq!(waiting.machine_name, "Another computer");
        assert_eq!(waiting.machine_key, None);
        let reply = || {
            api.v2_send_prompt(
                serde_json::from_value(json!({
                    "thread_id": copy.to_string(), "model": "claude-sonnet-4-6",
                    "effort": "high", "text": "continue"
                }))
                .unwrap(),
            )
        };
        let asks = || {
            api.peers()
                .unwrap()
                .with(|m| {
                    Ok(m.dev
                        .device_asks
                        .iter()
                        .map(|a| a.recipient_key.clone())
                        .collect::<Vec<_>>())
                })
                .unwrap()
        };
        let result = reply();
        assert!(
            asks().is_empty(),
            "sent a prompt to the message writer: {result:?}"
        );
        assert_eq!(
            result.unwrap_err(),
            "Waiting for the thread's computer to sync."
        );
        assert_eq!(
            api.v2_stop_thread(copy.to_string()).unwrap_err(),
            "Waiting for the thread's computer to sync."
        );
        assert_eq!(api.thread_messages(copy, None, None).unwrap().len(), 1);
        api.store.lock().unwrap().mem_apply(&first).unwrap();
        let confirmed = sidebar_row();
        assert_eq!(confirmed.machine_name, "Home PC");
        assert_eq!(confirmed.machine_key, Some(owner.to_hex()));
        assert_eq!(reply(), Ok(copy.to_string()));
        assert_eq!(asks(), [owner.to_hex()]);
    }

    #[test]
    fn signed_replies_use_each_owner_project_without_a_work_folder() {
        let mut pair = circled();
        let chat = pair.chat();
        let mut meta = pair.home.chat_meta(&chat).unwrap().clone();
        meta.project = None;
        pair.home.set_chat_meta(&chat, meta);
        pair.home.dev.folder = None;
        pair.home.social.set_work_folder(None);
        assert!(pair.home.work_folder().is_none());
        let key = pair.home.key().to_hex();
        let data = tempfile::tempdir().unwrap();
        let cli = sequence_core::detect::DetectedCli {
            kind: "claude".into(),
            name: "claude".into(),
            path: laptop_claude(data.path()),
        };
        let (desktop, _) = session_app(pair.home, data.path(), vec![cli]);
        let (api, heard) = session_app(pair.laptop, pair.dir.path(), vec![]);
        let base = real_path(pair.dir.path()).unwrap();
        let projects = [base.join("first"), base.join("second")];
        let mut now = pair.now.max(now_ms());
        let mut replies = vec![];
        let mut make = |folder: &Path| {
            let s = desktop.store.lock().unwrap();
            let id = s
                .create_thread_as("Build", "claude", None, "chat", folder.to_str())
                .unwrap();
            s.add_message(id, "user", "text", "first prompt").unwrap();
            s.log_linked_conversations().unwrap();
            let uid = s.thread_uid(id).unwrap().unwrap();
            replies.push((id, uid));
            id
        };
        for folder in &projects {
            std::fs::create_dir(folder).unwrap();
            make(folder);
        }
        make(&base.join("missing"));
        make(base.ancestors().last().unwrap());
        make(&base);
        let system = if cfg!(windows) {
            PathBuf::from(std::env::var_os("SystemRoot").unwrap())
        } else {
            PathBuf::from("/etc")
        };
        make(&system);
        let fork = base.join("fork");
        std::fs::create_dir_all(fork.join(".git")).unwrap();
        let change = |user: &str| {
            std::fs::write(
                fork.join(".git/config"),
                format!("[remote \"origin\"]\nurl = https://example.test/{user}/project.git\n"),
            )
            .unwrap()
        };
        change("original");
        make(&fork);
        change("different");
        let remote = make(&projects[0]);
        desktop
            .store
            .lock()
            .unwrap()
            .set_kv(&run_on_key(remote), &key)
            .unwrap();
        // A signed ask can name a synced copy the asking computer made. It cannot run here.
        {
            let s = api.store.lock().unwrap();
            let id = s
                .create_thread_as("Elsewhere", "claude", None, "chat", projects[0].to_str())
                .unwrap();
            s.add_message(id, "user", "text", "other").unwrap();
            s.log_linked_conversations().unwrap();
            let owner = desktop.store.lock().unwrap();
            owner
                .mem_apply(&s.mem_ops_since(&s.mem_device().unwrap(), 0).unwrap())
                .unwrap();
            let uid = s.thread_uid(id).unwrap().unwrap();
            let copy = owner.thread_with_uid(&uid).unwrap().unwrap();
            assert!(owner.thread_owner(copy).unwrap().is_some());
            replies.push((copy, uid));
        }
        desktop
            .peers()
            .unwrap()
            .with(|m| {
                m.set_home(Some(base));
                Ok(())
            })
            .unwrap();
        let local = replies[0].0;
        for (i, (id, uid)) in replies.into_iter().enumerate() {
            api.peers()
                .unwrap()
                .with(|m| {
                    m.device_ask_routed(
                        &key,
                        "claude",
                        "continue",
                        Mode::Ask,
                        None,
                        None,
                        None,
                        DevicePlace {
                            thread: Some(uid),
                            ..Default::default()
                        },
                        DeviceTarget::Continue(id),
                        now,
                    )
                })
                .unwrap();
            let done = || {
                heard
                    .lock()
                    .unwrap()
                    .iter()
                    .find(|(name, v)| name == "peers://device_done" && v["thread_id"] == id)
                    .map(|(_, v)| v.clone())
            };
            assert!(pump_until(&api, &desktop, &mut now, || done().is_some()));
            let result = done().unwrap();
            assert_eq!(result["ok"], i < projects.len(), "{i}: {result}");
            let log = std::fs::read_to_string(laptop_spawns(data.path())).unwrap();
            let starts: Vec<_> = log
                .lines()
                .map(|l| {
                    let event: Value = serde_json::from_str(l).unwrap();
                    real_path(Path::new(event["cwd"].as_str().unwrap())).unwrap()
                })
                .collect();
            assert_eq!(starts, &projects[..(i + 1).min(projects.len())]);
            if i < projects.len() {
                use super::super::commands::vet_placed_open;
                assert!(vet_placed_open(&desktop.store, id, &projects[i], None).is_ok());
                assert!(vet_placed_open(&desktop.store, id, &projects[1 - i], None).is_err());
                // Keep the same UID and folder. A pin or archive while waiting for a slot must still stop the run.
                let pin = |value: &str| {
                    desktop
                        .store
                        .lock()
                        .unwrap()
                        .set_kv(&run_on_key(id), value)
                        .unwrap()
                };
                let archive = |yes| {
                    desktop
                        .store
                        .lock()
                        .unwrap()
                        .set_archived(id, yes, sequence_core::store::ArchiveSource::Menu)
                        .unwrap()
                };
                pin(&key);
                let pinned = vet_placed_open(&desktop.store, id, &projects[i], None);
                pin("");
                archive(true);
                let archived = vet_placed_open(&desktop.store, id, &projects[i], None);
                archive(false);
                assert!(
                    pinned.is_err() && archived.is_err(),
                    "pin {pinned:?}, archive {archived:?}"
                );
                assert!(vet_placed_open(&desktop.store, id, &projects[i], None).is_ok());
            }
        }
        // The owner's next ordinary turn clears the remote placement. A limit resume keeps it.
        assert!(desktop.store.lock().unwrap().placed_run(local).unwrap());
        crate::rt::block_on(desktop.run_agent(
            local,
            "continue locally".into(),
            "claude".into(),
            Mode::Ask,
            None,
            None,
            Some(projects[0].display().to_string()),
            None,
            None,
            None,
            std::sync::Arc::new(|_| true),
        ))
        .unwrap();
        assert!(!desktop.store.lock().unwrap().placed_run(local).unwrap());
    }

    fn sol_cache(data: &std::path::Path) -> seq_providers::models::Cache {
        use seq_providers::models::{cache_path, Cache, CacheEntry};
        let mut cache = Cache::default();
        let mut model = sequence_core::providers::registry()
            .provider("codex")
            .unwrap()
            .models[0]
            .clone();
        model.id = "gpt-6.2-sol".into();
        model.efforts = vec!["low".into(), "high".into()];
        cache.providers.insert(
            "codex".into(),
            CacheEntry {
                models: vec![model],
                ..Default::default()
            },
        );
        cache.save(&cache_path(data)).unwrap();
        cache
    }

    #[test]
    fn only_a_personal_synced_reply_can_delegate_onward() {
        use seq_mcp::Harness;
        let pair = paired_on_the_real_clock(&MemNetwork::new(), Some(Mode::Auto));
        let (api, _) = session_app(pair.laptop, pair.dir.path(), vec![]);
        let (h, lead, _) = machine_lead(&api);
        let live = api.live.get().unwrap();
        let machines = || crate::rt::block_on(h.machines(&lead));
        assert_eq!(machines().len(), 1);
        live.hub
            .set_run_device(&lead.run_id, Mode::Auto, 1000, None);
        assert!(machines().is_empty());
        live.bind_reply(&lead.run_id, "test-reply".into());
        assert_eq!(machines().len(), 1);
        live.hub.set_run_plan(&lead.run_id);
        assert!(machines().is_empty());
    }

    #[test]
    fn linked_delegate_uses_the_targets_discovered_models_and_efforts() {
        let mut pair = paired_on_the_real_clock(&MemNetwork::new(), Some(Mode::Auto));
        pair.home
            .set_device_agents(vec![("codex".into(), "Codex".into(), "codex".into())]);
        pair.until("Codex advertised", |p| {
            p.laptop
                .offered_agents(&p.home.key())
                .iter()
                .any(|a| a.provider == "codex")
        });
        let Pair {
            home,
            laptop,
            dir,
            mut now,
            ..
        } = pair;
        let (api, heard) = session_app(laptop, dir.path(), vec![]);
        let (h, lead, _) = machine_lead(&api);
        let data = tempfile::tempdir().unwrap();
        let logs = crate::live::FakeLogs::new(data.path());
        let cli = sequence_core::detect::DetectedCli {
            kind: "codex".into(),
            name: "Codex".into(),
            // The shared-project instructions contain "publish", a fake Codex trigger.
            path: crate::live::fake_with_env(
                data.path(),
                "fake-codex",
                &[logs.env(), vec![("FAKE_CODEX_PLAIN", "1".into())]].concat(),
            ),
        };
        let (desktop, _) = session_app(home, data.path(), vec![cli]);
        sol_cache(data.path());
        for (model, effort, ok) in [
            ("gpt-6.2-sol", "high", true),
            ("gpt-6.2-sol", "medium", false),
            ("not-on-host", "high", false),
        ] {
            let task = delegate_on(&h, &lead, "Home PC", |t| {
                t.agent = "codex".into();
                t.model = Some(model.into());
                t.effort = Some(effort.into());
            })
            .unwrap();
            assert!(
                pump_until(&api, &desktop, &mut now, || heard
                    .lock()
                    .unwrap()
                    .iter()
                    .any(|(n, v)| {
                        n == "peers://device_done" && v["task_id"] == task && v["ok"] == ok
                    })),
                "{model}/{effort}: {:?}",
                heard.lock().unwrap()
            );
            assert_eq!(logs.requests("turn/start"), 1);
        }
        let launch = std::fs::read_to_string(data.path().join("spawns.jsonl")).unwrap();
        assert!(launch.contains("model=gpt-6.2-sol"), "{launch}");
        assert!(launch.contains("model_reasoning_effort=high"), "{launch}");
    }

    #[test]
    fn v2_reply_on_a_copy_uses_the_owners_cli_model_and_effort() {
        use seq_providers::models::cache_path;
        use sequence_core::context_handoff::{Seat, Side};

        let Pair {
            mut home,
            laptop,
            dir,
            mut now,
            ..
        } = circled();
        now = now.max(now_ms());
        home.set_device_agents(vec![
            ("codex".into(), "Codex".into(), "codex".into()),
            ("claude".into(), "Claude".into(), "claude".into()),
        ]);
        let folder = home.work_folder().unwrap();
        let s = sequence_core::Store::memory_db().unwrap();
        let tid = s
            .create_thread_as("Trace", "codex", None, "chat", folder.to_str())
            .unwrap();
        let msg = s.add_message(tid, "user", "text", "first prompt").unwrap();
        let side = Side {
            agent: "codex".into(),
            model: "gpt-6.2-sol".into(),
            effort: Some("high".into()),
        };
        s.handoff_begin(
            tid,
            &Seat {
                agent: "codex".into(),
                account: "home".into(),
            },
            &side,
            msg,
        )
        .unwrap();
        s.log_linked_conversations().unwrap();
        let uid = s.thread_uid(tid).unwrap().unwrap();
        let dev = s.mem_device().unwrap();
        assert!(home.sync_bind(&dev));
        let (api, heard) = session_app(laptop, dir.path(), vec![]);
        let copy = {
            let mac = api.store.lock().unwrap();
            mac.mem_apply(&s.mem_ops_since(&dev, 0).unwrap()).unwrap();
            mac.thread_with_uid(&uid).unwrap().unwrap()
        };
        let data = tempfile::tempdir().unwrap();
        let logs = crate::live::FakeLogs::new(data.path());
        let cli = sequence_core::detect::DetectedCli {
            kind: "codex".into(),
            name: "Codex".into(),
            path: crate::live::fake_with_env(data.path(), "fake-codex", &logs.env()),
        };
        let claude = sequence_core::detect::DetectedCli {
            kind: "claude".into(),
            name: "Claude".into(),
            path: crate::live::fake_with_env(data.path(), "fake-claude", &logs.env()),
        };
        let (desktop, _) = session_app(home, data.path(), vec![cli, claude]);
        *desktop.store.lock().unwrap() = s;
        let accounts = seq_accounts::Accounts::open(data.path(), data.path()).unwrap();
        let pin = crate::accounts::use_default(&accounts, "codex", "Work", "gpt-6.1-sol").unwrap();
        accounts.pin_thread(tid, &pin.id).unwrap();
        let mut cache = sol_cache(data.path());
        assert!(pump_until(&api, &desktop, &mut now, || {
            api.thread_computers()
                .unwrap()
                .get(&copy)
                .is_some_and(|c| c.online)
                && api
                    .devices_list()
                    .unwrap()
                    .devices
                    .iter()
                    .any(|d| !d.this && d.agents.iter().any(|a| a.provider == "codex"))
        }));
        let request = crate::v2_bridge::V2PromptRequest {
            thread_id: Some(copy.to_string()),
            text: "continue tracing".into(),
            provider: None,
            model: String::new(),
            effort: String::new(),
            mentions: vec![],
            project: None,
            project_remote: None,
            machine: None,
            worktree: false,
            permission_mode: None,
        };
        assert_eq!(
            api.v2_send_prompt_with_queue(request.clone()),
            Ok((copy, None))
        );
        assert!(pump_until(&api, &desktop, &mut now, || heard
            .lock()
            .unwrap()
            .iter()
            .any(|(n, _)| n == "peers://device_done")));
        assert_eq!(
            logs.requests("turn/start"),
            1,
            "{:?}",
            heard.lock().unwrap()
        );
        let launch = std::fs::read_to_string(data.path().join("spawns.jsonl")).unwrap();
        assert!(launch.contains("model=gpt-6.2-sol"), "{launch}");
        assert!(launch.contains("model_reasoning_effort=high"), "{launch}");
        assert_eq!(launch.matches("model=").count(), 1, "{launch}");
        assert_eq!(
            desktop.store.lock().unwrap().thread_side(tid).unwrap(),
            Some(side)
        );

        // The saved model disappears. A different available model must never take its place.
        cache.providers.get_mut("codex").unwrap().models[0].id = "other-model".into();
        cache.save(&cache_path(data.path())).unwrap();
        heard.lock().unwrap().clear();
        assert_eq!(
            api.v2_send_prompt_with_queue(request.clone()),
            Ok((copy, None))
        );
        assert!(pump_until(&api, &desktop, &mut now, || heard
            .lock()
            .unwrap()
            .iter()
            .any(|(n, v)| n == "peers://device_done"
                && v["ok"] == false
                && v.to_string().contains("available model"))));
        assert_eq!(logs.requests("turn/start"), 1);

        // A chosen host-only model can replace the missing one without changing account or global defaults.
        let pick = crate::v2_bridge::V2PromptRequest {
            provider: Some("codex".into()),
            model: "other-model".into(),
            effort: "low".into(),
            ..request.clone()
        };
        for (next, count) in [(pick, 2), (request.clone(), 3)] {
            heard.lock().unwrap().clear();
            assert_eq!(api.v2_send_prompt_with_queue(next), Ok((copy, None)));
            assert!(
                pump_until(&api, &desktop, &mut now, || heard
                    .lock()
                    .unwrap()
                    .iter()
                    .any(|(n, v)| n == "peers://device_done" && v["ok"] == true)),
                "{:?}",
                heard.lock().unwrap()
            );
            assert_eq!(logs.requests("turn/start"), count);
            let current = desktop
                .store
                .lock()
                .unwrap()
                .thread_side(tid)
                .unwrap()
                .unwrap();
            assert_eq!(current.model, "other-model");
            assert_eq!(current.effort.as_deref(), Some("low"));
        }
        let launches = std::fs::read_to_string(data.path().join("spawns.jsonl")).unwrap();
        let last = launches.lines().last().unwrap();
        assert!(
            last.contains("model=other-model") && last.contains("model_reasoning_effort=low"),
            "{last}"
        );

        // Use the exact Sonnet ID in the host registry, including its context suffix.
        let switch = crate::v2_bridge::V2PromptRequest {
            provider: Some("claude".into()),
            model: "claude-sonnet-4-6[1m]".into(),
            effort: "high".into(),
            ..request.clone()
        };
        for next in [switch, request] {
            heard.lock().unwrap().clear();
            assert_eq!(api.v2_send_prompt_with_queue(next), Ok((copy, None)));
            assert!(
                pump_until(&api, &desktop, &mut now, || heard
                    .lock()
                    .unwrap()
                    .iter()
                    .any(|(n, v)| n == "peers://device_done" && v["ok"] == true)),
                "{:?}",
                heard.lock().unwrap()
            );
            let host = desktop.store.lock().unwrap();
            let current = host.thread_side(tid).unwrap().unwrap();
            assert_eq!(current.agent, "claude");
            assert_eq!(current.model, "claude-sonnet-4-6[1m]");
            assert_eq!(current.effort.as_deref(), Some("high"));
            host.log_linked_conversations().unwrap();
            let viewer = api.store.lock().unwrap();
            viewer
                .mem_apply(&host.mem_ops_since(&dev, 0).unwrap())
                .unwrap();
            assert_eq!(viewer.thread(copy).unwrap().unwrap().agent, "claude");
        }
        assert_eq!(logs.requests("turn/start"), 3);
    }

    #[test]
    fn v2_reply_on_a_copy_resumes_the_original_thread_only_in_its_owners_folder() {
        continue_on_owner(ReplyCase::Original);
    }

    #[test]
    fn v2_reply_on_a_copy_refuses_a_worktree_before_spawning_in_the_checkout() {
        continue_on_owner(ReplyCase::Worktree);
    }

    #[test]
    fn v2_reply_on_a_copy_cannot_launch_after_its_thread_id_is_reused_during_a_slot_wait() {
        continue_on_owner(ReplyCase::Reused);
    }

    #[test]
    fn v2_reply_on_a_copy_timed_resume_cannot_launch_in_a_recycled_thread() {
        continue_on_owner(ReplyCase::TimedReused);
    }

    #[test]
    fn v2_reply_on_a_copy_timed_resume_cannot_follow_a_new_pin() {
        continue_on_owner(ReplyCase::TimedPinned);
    }

    #[test]
    fn v2_reply_on_a_copy_timed_resume_runs_in_the_same_thread() {
        continue_on_owner(ReplyCase::Timed);
    }

    enum ReplyCase {
        Original,
        Worktree,
        Reused,
        TimedReused,
        TimedPinned,
        Timed,
    }

    fn continue_on_owner(case: ReplyCase) {
        use super::super::commands::run_thread;

        let mut pair = circled();
        if matches!(case, ReplyCase::TimedPinned) {
            pair.laptop.set_runner(true);
            pair.laptop
                .choose_device_folder(pair.dir.path().to_path_buf(), pair.now)
                .unwrap();
            pair.laptop.set_device_agents(vec![(
                "claude".into(),
                "Claude Code".into(),
                "claude".into(),
            )]);
            pair.until("the new pin can actually run the reply", |p| {
                !p.home.offered_agents(&p.laptop.key()).is_empty()
            });
        }
        let Pair {
            mut home,
            laptop,
            mut now,
            dir,
            ..
        } = pair;
        // The V2 sender stamps the real clock, as in paired_on_the_real_clock.
        now = now.max(now_ms());
        let folder = home.work_folder().unwrap();
        let s = sequence_core::Store::memory_db().unwrap();
        let original = s
            .create_thread_as("Fix the build", "claude", None, "chat", folder.to_str())
            .unwrap();
        s.add_message(original, "user", "text", "first prompt")
            .unwrap();
        // A continuation needs the owner's thread record, as sent by the linked sync pass.
        s.log_linked_conversations().unwrap();
        let uid = s.thread_uid(original).unwrap().unwrap();
        let dev = s.mem_device().unwrap();
        assert!(home.sync_bind(&dev));
        let (api, heard) = session_app(laptop, dir.path(), vec![]);
        let copy = {
            let mac = api.store.lock().unwrap();
            mac.create_thread("Fix the build", "claude", None).unwrap();
            mac.mem_apply(&s.mem_ops_since(&dev, 0).unwrap()).unwrap();
            mac.thread_with_uid(&uid).unwrap().unwrap()
        };
        assert_ne!(copy, original);
        for _ in 0..1500 {
            pump_pair(&api, &mut home, &mut now);
            if api
                .thread_computers()
                .unwrap()
                .get(&copy)
                .is_some_and(|c| c.online)
            {
                break;
            }
        }
        let reply = || crate::v2_bridge::V2PromptRequest {
            mentions: vec![],
            provider: None,
            thread_id: Some(copy.to_string()),
            project: None,
            project_remote: None,
            machine: None,
            model: "claude-sonnet-4-6".into(),
            effort: "high".into(),
            text: "continue this".into(),
            worktree: false,
            permission_mode: None,
        };
        let before = api.store.lock().unwrap().threads().unwrap().len();
        let mut wrong_agent = reply();
        wrong_agent.model = "gpt-5.5".into();
        assert!(api.v2_send_prompt(wrong_agent).is_err());
        assert_eq!(api.v2_send_prompt(reply()), Ok(copy.to_string()));
        assert!(api.v2_send_prompt(reply()).is_err());
        assert_eq!(api.store.lock().unwrap().threads().unwrap().len(), before);
        let run = (0..500)
            .find_map(|_| pump_pair(&api, &mut home, &mut now).into_iter().next())
            .expect("the desktop received the reply");
        assert_eq!(
            run.envelope.as_ref().unwrap().origin_thread_uid.as_deref(),
            Some(uid.as_str())
        );
        // The wire carries a peer frame. Check the exact input to the agent separately below.
        assert_eq!(
            super::super::runner::inner_text(&run.prompt.text),
            "continue this"
        );
        assert_eq!(
            super::super::runner::plan(&run, None).unwrap().prompt,
            "continue this"
        );
        let timed = matches!(
            case,
            ReplyCase::Timed | ReplyCase::TimedReused | ReplyCase::TimedPinned
        );
        let desktop_data = tempfile::tempdir().unwrap();
        let cli = sequence_core::detect::DetectedCli {
            kind: "claude".into(),
            name: "claude".into(),
            path: laptop_claude_with_limit(desktop_data.path(), timed),
        };
        let (desktop, events) = session_app(home, desktop_data.path(), vec![cli]);
        let store = desktop.store.clone();
        *store.lock().unwrap() = s;
        let live = desktop.live.get().unwrap();
        let peers = live.peers.get().unwrap().clone();
        if timed || matches!(case, ReplyCase::Reused) {
            const RESET_MS: i64 = 1_893_456_000_000;
            if timed {
                super::super::commands::start_run(live, peers.clone(), run.clone());
                assert!(pump_until(&api, &desktop, &mut now, || desktop
                    .turn_next_get(original)
                    .unwrap()
                    .resume_at
                    == Some(RESET_MS)
                    && heard
                        .lock()
                        .unwrap()
                        .iter()
                        .any(|(n, _)| n == "peers://device_done")));
                if matches!(case, ReplyCase::Timed) {
                    assert_eq!(
                        crate::rt::block_on(desktop.resume_due(RESET_MS)).unwrap(),
                        1
                    );
                    assert!(pump_until(&api, &desktop, &mut now, || events
                        .lock()
                        .unwrap()
                        .iter()
                        .filter(|(n, _)| n == "thread://settlement")
                        .count()
                        == 2));
                    assert_eq!(
                        store.lock().unwrap().thread_uid(original).unwrap(),
                        Some(uid)
                    );
                    assert_eq!(
                        std::fs::read_to_string(laptop_spawns(desktop_data.path()))
                            .unwrap()
                            .lines()
                            .count(),
                        2
                    );
                    return;
                }
                if matches!(case, ReplyCase::TimedPinned) {
                    store
                        .lock()
                        .unwrap()
                        .set_kv(&run_on_key(original), &run.prompt.from_key.to_hex())
                        .unwrap();
                    assert!(matches!(desktop.run_route(original), RunRoute::Machine(_)));
                    let before = store.lock().unwrap().threads().unwrap().len();
                    assert_eq!(
                        crate::rt::block_on(desktop.resume_due(RESET_MS)).unwrap(),
                        0
                    );
                    assert_eq!(store.lock().unwrap().threads().unwrap().len(), before);
                    return;
                }
            }
            let spawns = || {
                std::fs::read_to_string(laptop_spawns(desktop_data.path()))
                    .unwrap_or_default()
                    .lines()
                    .count()
            };
            assert_eq!(spawns(), usize::from(timed));
            let slots = sequence_core::agent_slots::global();
            let held: Vec<_> = std::iter::from_fn(|| slots.try_acquire(0)).collect();
            let resume = if timed {
                let owner = desktop.clone();
                Some(std::thread::spawn(move || {
                    crate::rt::block_on(owner.resume_due(RESET_MS)).unwrap()
                }))
            } else {
                super::super::commands::start_run(live, peers.clone(), run);
                None
            };
            assert!(pump_until(&api, &desktop, &mut now, || events
                .lock()
                .unwrap()
                .iter()
                .any(|(n, _)| n == "thread://agent_slot")));
            assert!(desktop.thread_delete(original).unwrap());
            let replacement = {
                let s = store.lock().unwrap();
                let id = s
                    .create_thread_as("New", "claude", None, "chat", folder.to_str())
                    .unwrap();
                assert_eq!(id, original);
                assert!(!s.placed_run(id).unwrap());
                assert_ne!(s.sync_uid("thread", &id.to_string()).unwrap(), uid);
                id
            };
            drop(held);
            if let Some(task) = resume {
                assert_eq!(task.join().unwrap(), 0, "the stale reply resumed");
            } else {
                assert!(pump_until(&api, &desktop, &mut now, || heard
                    .lock()
                    .unwrap()
                    .iter()
                    .any(|(n, _)| n == "peers://device_done")));
            }
            assert!(
                spawns() == usize::from(timed),
                "an old reply launched in replacement thread {replacement}"
            );
            let s = store.lock().unwrap();
            assert_eq!(s.thread(replacement).unwrap().unwrap().status, "idle");
            assert!(s.text_messages(replacement, 1).unwrap().is_empty());
            assert!(heard
                .lock()
                .unwrap()
                .iter()
                .any(|(n, v)| n == "peers://device_done" && v["ok"] == false));
            return;
        }
        if matches!(case, ReplyCase::Worktree) {
            let separate = tempfile::tempdir().unwrap();
            assert_ne!(separate.path(), folder);
            assert!(store
                .lock()
                .unwrap()
                .set_thread_worktree(
                    original,
                    Some((separate.path().to_str().unwrap(), folder.to_str().unwrap()))
                )
                .unwrap());
            super::super::commands::start_run(live, peers.clone(), run);
            assert!(pump_until(&api, &desktop, &mut now, || heard
                .lock()
                .unwrap()
                .iter()
                .any(|(n, _)| n == "peers://device_done")));
            assert!(
                !laptop_spawns(desktop_data.path()).exists(),
                "the worktree continuation launched in the original checkout"
            );
            assert!(
                heard
                    .lock()
                    .unwrap()
                    .iter()
                    .any(|(n, v)| n == "peers://device_done"
                        && v["ok"] == false
                        && v.to_string().contains("worktree")),
                "no worktree refusal"
            );
            return;
        }
        let resolve = |f: &Path| run_thread(&peers, &store, &run, "claude", f);
        assert_eq!(resolve(&folder), Ok(original));
        assert!(resolve(tempfile::tempdir().unwrap().path()).is_err());
        assert!(run_thread(&peers, &store, &run, "codex", &folder).is_err());
        assert_eq!(store.lock().unwrap().threads().unwrap().len(), 1);
        // Capture the owner's actual watch input separately from the parallel link stream.
        let watched = std::sync::Arc::new(sequence_core::sync::Mutex::new(String::new()));
        let words = watched.clone();
        let _watch = live.taps.watch(
            original,
            std::sync::Arc::new(move |stamp| {
                if let AgentEvent::Text { delta, .. } = &stamp.ev {
                    words.lock().unwrap().push_str(delta);
                }
            }),
        );
        super::super::commands::start_run(live, peers.clone(), run.clone());
        // Wait for this fake CLI turn to commit, then sync the owner's actual messages twice.
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(15);
        while !events
            .lock()
            .unwrap()
            .iter()
            .any(|(name, _)| name == "thread://settlement")
        {
            assert!(
                std::time::Instant::now() < deadline,
                "no terminal run: {:?}",
                events.lock().unwrap()
            );
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        assert!(laptop_spawns(desktop_data.path()).exists());
        for _ in 0..500 {
            let more = peers
                .with(|home| Ok(pump_pair(&api, home, &mut now)))
                .unwrap();
            assert!(more.is_empty());
            if heard
                .lock()
                .unwrap()
                .iter()
                .any(|(name, _)| name == "peers://device_done")
            {
                break;
            }
        }
        assert!(heard
            .lock()
            .unwrap()
            .iter()
            .any(|(name, _)| name == "peers://device_done"));
        assert_eq!(
            api.store
                .lock()
                .unwrap()
                .messages(copy, 0, 100)
                .unwrap()
                .len(),
            1,
            "a receipt must not inject another copy of the prompt and reply"
        );
        let ops = store.lock().unwrap().mem_ops_since(&dev, 0).unwrap();
        {
            let mac = api.store.lock().unwrap();
            mac.mem_apply(&ops).unwrap();
            assert_eq!(mac.mem_apply(&ops).unwrap(), 0);
            let rows = mac.messages(copy, 0, 100).unwrap();
            let prompts: Vec<_> = rows
                .iter()
                .filter(|m| m.role == "user" && m.kind == "text")
                .map(|m| m.body.as_str())
                .collect();
            assert_eq!(prompts, ["first prompt", "continue this"]);
            assert!(
                rows.iter().any(|m| m.role == "agent" && m.kind == "text"),
                "{rows:?}"
            );
        }
        // The watch streams the owner's reply. The link's parallel delivery must not
        // append it to the same window again, even when the receipt beats sync.
        {
            let heard = heard.lock().unwrap();
            assert!(heard.iter().any(|(name, v)| name == "peers://device_run"
                && v["thread_id"] == copy
                && v["events"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .any(|e| e["type"] == "text")));
            let direct: String = heard
                .iter()
                .filter(|(name, v)| {
                    name == "thread://event"
                        && v["thread_id"] == copy
                        && v["event"]["type"] == "text"
                })
                .filter_map(|(_, v)| v["event"]["delta"].as_str())
                .collect();
            let watch = watched.lock().unwrap();
            assert!(!watch.is_empty());
            assert_eq!(
                format!("{watch}{direct}"),
                *watch,
                "only the watch supplies reply text"
            );
        }
        // Once the receipt has landed, a follow-up can start. Stop addresses that exact turn.
        let mut next = reply();
        next.text = "check once more".into();
        assert_eq!(api.v2_send_prompt(next), Ok(copy.to_string()));
        let pending = (0..500)
            .find_map(|_| {
                peers
                    .with(|home| Ok(pump_pair(&api, home, &mut now)))
                    .unwrap()
                    .into_iter()
                    .next()
            })
            .unwrap();
        assert_ne!(pending.run, run.run);
        assert_eq!(
            run_thread(&peers, &store, &pending, "claude", &folder),
            Ok(original)
        );
        let registry = std::sync::Arc::new(sequence_core::runs::RunRegistry::default());
        let (tx, mut rx) = tokio::sync::oneshot::channel();
        registry.register("follow-up", original, tx);
        peers
            .with(|m| {
                m.bind_device_stop(&pending, registry.clone(), "follow-up");
                Ok(())
            })
            .unwrap();
        api.v2_stop_thread(copy.to_string()).unwrap();
        for _ in 0..100 {
            peers
                .with(|home| Ok(pump_pair(&api, home, &mut now)))
                .unwrap();
        }
        assert!(rx.try_recv().is_ok(), "the desktop did not receive Stop");
        store.lock().unwrap().discard_thread(original).unwrap();
        assert!(
            resolve(&folder).is_err(),
            "a missing original never creates a stand-in"
        );
        assert!(store.lock().unwrap().threads().unwrap().is_empty());
    }

    /// 978: the laptop named 17 device ids while it was a member and Home holds a chain of each, so
    /// the shell has 17 marks for a removal that carries 16. Removing it used to answer "removed" with the laptop
    /// still a member of the circle; now the removal goes in with the marks that fit.
    #[test]
    fn removing_a_computer_that_named_many_device_ids_takes_it_out_of_the_circle() {
        let mut p = circled();
        let lk = p.laptop.key();
        for i in 0..17 {
            assert!(p.laptop.sync_bind(&format!("d{i}")));
        }
        let named = |p: &Pair| p.home.social.circle().unwrap().devices_of(&lk);
        p.until("home hears the 17 ids", |p| named(p).len() >= 17);
        let heads = named(&p).into_iter().map(|device| {
            let (seq, hash) = (1, "a".repeat(64));
            sequence_core::memlayers::Head { device, seq, hash }
        });
        p.home.set_sync_heads(heads.collect());
        assert!(p.home.unlink(&lk.to_hex(), p.now).unwrap());
        let c = p.home.social.circle().unwrap();
        assert!(!c.is_member(&lk) && c.was_removed(&lk), "out of the circle");
        assert!(!linked(&p.home, &lk));
    }

    /// 978: a removal the circle cannot take (it is at its 128 entries) is an error in plain words. The link is
    /// still there, here and in the store (which was written before the circle was asked), and nothing waits to go.
    #[test]
    fn a_removal_the_circle_did_not_take_fails_and_keeps_the_link() {
        let mut p = circled();
        let lk = p.laptop.key();
        let len = |p: &Pair| p.home.social.circle().unwrap().entries().len();
        for i in len(&p)..seq_peer::circle::MAX_ENTRIES {
            assert!(p.home.sync_bind(&format!("h{i}")));
        }
        assert_eq!(len(&p), seq_peer::circle::MAX_ENTRIES);
        let parting = p.home.dev.parting.clone();
        let said = p.home.unlink(&lk.to_hex(), p.now);
        assert_eq!(
            said,
            Err("This computer could not be removed from your devices. It is still linked.".into())
        );
        assert!(linked(&p.home, &lk), "the link stays");
        assert!(p.home.social.circle().unwrap().is_member(&lk));
        let stored: Vec<DeviceLink> = p.home.db.get("devices").unwrap().unwrap_or_default();
        assert!(stored.iter().any(|d| d.key == lk), "and in the store");
        assert_eq!(p.home.dev.parting, parting, "no unlink waits to go");
        let stored: Vec<(KeyId, i64, bool)> = p.home.db.get("parting").unwrap().unwrap_or_default();
        assert_eq!(stored, parting);
        assert!(p.home.has_chat(&p.chat()), "the link's chat is still here");
    }

    /// 1020: a removal the full circle cannot take can be followed by starting again without that computer. Home is
    /// then alone in a new circle, the link is gone here and in the store, the store keeps which circle was left,
    /// and whatever the removed computer still sends changes nothing. Not full: refused, a plain removal works.
    #[test]
    fn a_full_circle_starts_again_without_the_computer_it_could_not_remove() {
        let mut p = circled();
        let (lk, hk) = (p.laptop.key(), p.home.key());
        assert!(!p.home.removal_needs_restart(&lk.to_hex()));
        let said = p.home.restart_without(&lk.to_hex(), p.now);
        assert!(said.is_err() && linked(&p.home, &lk), "not full: {said:?}");
        let len = |p: &Pair| p.home.social.circle().unwrap().entries().len();
        for i in len(&p)..seq_peer::circle::MAX_ENTRIES {
            assert!(p.home.sync_bind(&format!("h{i}")));
        }
        let old = p.home.social.circle().unwrap().id().to_string();
        assert!(p.home.unlink(&lk.to_hex(), p.now).is_err());
        assert!(p.home.removal_needs_restart(&lk.to_hex()), "full is told");
        assert_eq!(p.home.restart_without(&lk.to_hex(), p.now), Ok(true));
        let alone = |p: &Pair| {
            let c = p.home.social.circle().unwrap();
            c.id() != old && c.is_member(&hk) && c.members().count() == 1
        };
        assert!(alone(&p), "a new circle of Home alone");
        assert!(!linked(&p.home, &lk) && !p.home.social.is_device(&lk));
        let stored: Vec<DeviceLink> = p.home.db.get("devices").unwrap().unwrap_or_default();
        assert!(!stored.iter().any(|d| d.key == lk), "and in the store");
        let left: Vec<String> = p.home.db.get("circle_left").unwrap().unwrap_or_default();
        assert_eq!(left, vec![old.clone()], "the circle it left is kept");
        let kept: Option<Vec<seq_peer::team::Signed>> = p.home.db.get("circle").unwrap().flatten();
        assert_eq!(kept.map(|e| e.len()), Some(1), "the new circle is stored");
        p.run(50);
        assert!(
            alone(&p) && !p.home.social.is_device(&lk),
            "the old circle does not come back"
        );
    }

    /// 1020: starting again writes the store before it changes memory, as a removal does. With
    /// the store refusing the write it returns the storage error, and the circle, the links, the unlinks waiting to
    /// go and the left list are exactly as before, here and in the store. Once the store writes, it goes in.
    #[test]
    fn a_restart_the_store_did_not_keep_changes_nothing() {
        let mut p = circled();
        let lk = p.laptop.key();
        let len = |p: &Pair| p.home.social.circle().unwrap().entries().len();
        for i in len(&p)..seq_peer::circle::MAX_ENTRIES {
            assert!(p.home.sync_bind(&format!("h{i}")));
        }
        assert!(p.home.removal_needs_restart(&lk.to_hex()), "control: full");
        let state = |m: &Machine| {
            let c = m.social.circle().unwrap();
            let circle = (c.id().to_string(), c.entries().len(), c.is_member(&lk));
            let links = m.social.devices().to_vec();
            let left = m.social.left_circles().to_vec();
            let waiting = (m.social.parting_keys(), m.dev.parting.clone());
            (circle, links, left, waiting)
        };
        let before = state(&p.home);
        assert!(before.1.iter().any(|d| d.key == lk) && before.2.is_empty());
        p.home.db.test_sql(
            "CREATE TRIGGER reject_left BEFORE INSERT ON kv WHEN NEW.key='circle_left' BEGIN SELECT RAISE(FAIL,'blocked'); END;",
        ).unwrap();
        let said = p.home.restart_without(&lk.to_hex(), p.now);
        let not_full = "Your devices are not full";
        assert!(
            said.as_ref().is_err_and(|e| !e.starts_with(not_full)),
            "the storage error: {said:?}"
        );
        assert!(state(&p.home) == before, "nothing in memory changed");
        assert!(p.home.has_chat(&p.chat()), "the link's chat is still here");
        let stored: Vec<DeviceLink> = p.home.db.get("devices").unwrap().unwrap_or_default();
        assert!(stored.iter().any(|d| d.key == lk), "and in the store");
        let left: Vec<String> = p.home.db.get("circle_left").unwrap().unwrap_or_default();
        assert!(left.is_empty(), "no circle is left in the store");
        p.home.db.test_sql("DROP TRIGGER reject_left;").unwrap();
        assert_eq!(p.home.restart_without(&lk.to_hex(), p.now), Ok(true));
        let ((old, ..), ..) = before;
        let ((new, _, member), links, left, (_, waiting)) = state(&p.home);
        assert!(new != old && !member && links.is_empty(), "started again");
        assert_eq!(left, vec![old], "the circle it left");
        assert!(waiting.contains(&(lk, p.now, false)), "its unlink waits");
        let stored: Vec<(KeyId, i64, bool)> = p.home.db.get("parting").unwrap().unwrap_or_default();
        assert_eq!(stored, waiting, "and in the store");
    }

    /// b5: two disk-backed computers of one circle list each other's blob store merged with their own, and a pull
    /// of the other's blob lands whole in this computer's store.
    // `BlobDiskStore` is unix-only (`DiskBlobError::UnsupportedPlatform` elsewhere).
    #[cfg(unix)]
    #[test]
    fn blobs_mine_lists_across_two_devices() {
        let net = MemNetwork::new();
        let (da, db) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
        let (mut a, mut b) = (
            disk_machine(&net, da.path(), "Home"),
            disk_machine(&net, db.path(), "Studio"),
        );
        let first = a.identity().clone();
        let mut c = seq_peer::circle::Circle::found(&first, "Home", 1);
        c.add(&first, b.key(), "Studio", 2).unwrap();
        for m in [&mut a, &mut b] {
            assert!(m.social.set_circle(c.entries()));
            m.go_online().unwrap();
            m.sync_links();
        }
        a.set_device_name("Home");
        b.set_device_name("Studio");
        seed_blob(&mut a, "home.txt", b"a-bytes");
        let hb = seed_blob(&mut b, "studio.txt", b"b-bytes");
        a.social.announce_blobs();
        b.social.announce_blobs();
        for _ in 0..40 {
            a.pump(T0).unwrap();
            b.pump(T0).unwrap();
        }

        let mine = a.blobs_mine();
        assert!(
            mine.iter()
                .any(|r| r.name == "home.txt" && r.device == "Home"),
            "{mine:?}"
        );
        let row = mine
            .iter()
            .find(|r| r.name == "studio.txt" && r.device == "Studio")
            .unwrap_or_else(|| panic!("the other computer's row: {mine:?}"));

        let (hash, from) = (row.hash.clone(), row.device_key.clone());
        a.blob_fetch(&hash, &from, T0).unwrap();
        for _ in 0..40 {
            a.pump(T0).unwrap();
            b.pump(T0).unwrap();
        }
        assert!(a.blob_store.as_ref().unwrap().contains(&hb).unwrap());
    }

    /// The topics and payloads a session test's event sink heard.
    type SessionEvents = std::sync::Arc<sequence_core::sync::Mutex<Vec<(String, Value)>>>;

    /// J7: the laptop's shell for a session — an Api whose Live runs the laptop's machine, its peer
    /// events drained the app's way (`pump_pair`). `clis` are the agent CLIs the laptop may start (the
    /// fakes only); an empty list makes a local spawn fail, so a session's "runs there" is the code's
    /// own, never a quiet fallback.
    fn session_app(
        laptop: Machine,
        dir: &Path,
        clis: Vec<sequence_core::detect::DetectedCli>,
    ) -> (std::sync::Arc<Api>, SessionEvents) {
        let heard: SessionEvents = Default::default();
        struct Sink(SessionEvents);
        impl crate::Events for Sink {
            fn emit(&self, topic: &str, v: Value) {
                self.0.lock().unwrap().push((topic.into(), v));
            }
        }
        let events: std::sync::Arc<dyn crate::Events> = std::sync::Arc::new(Sink(heard.clone()));
        let store = std::sync::Arc::new(sequence_core::sync::Mutex::new(
            sequence_core::Store::memory_db().unwrap(),
        ));
        let hub = sequence_core::approval::ApprovalHub::new(Mode::Auto).0;
        let live = crate::live::Live::new_in(
            store.clone(),
            hub.clone(),
            Default::default(),
            PathBuf::new(),
            PathBuf::new(),
            events.clone(),
            dir.to_path_buf(),
            dir.to_path_buf(),
            Box::new(move || clis.clone()),
        );
        assert!(live
            .peers
            .set(std::sync::Arc::new(super::super::commands::PeersApp::on(
                laptop,
            )))
            .is_ok());
        let api = std::sync::Arc::new(Api {
            store,
            trace_db_path: None,
            hub,
            socket: PathBuf::new(),
            runs: Default::default(),
            events,
            live: Default::default(),
        });
        assert!(api.live.set(live.clone()).is_ok());
        assert!(live.api.set(std::sync::Arc::downgrade(&api)).is_ok());
        (api, heard)
    }

    /// The laptop's machine and home pumped together, the app's drain run by hand: a linked computer's
    /// frames land in the session's side thread and its terminal result settles it (`on_device_event`),
    /// and the run requests home's runner would take come back for the test to act on.
    fn pump_pair(api: &Api, home: &mut Machine, now: &mut i64) -> Vec<RunRequest> {
        *now += 20;
        let live = api.live.get().unwrap().clone();
        let peers = live.peers.get().unwrap().clone();
        let mut events = vec![];
        peers
            .with(|m| {
                m.pump(*now)?;
                events = m.take_events();
                Ok(())
            })
            .unwrap();
        for (name, v) in events {
            if let Some(v) = super::super::commands::on_device_event(&live, &peers, &name, &v) {
                let _ = live.events.send(&name, v);
            }
        }
        home.pump(*now).unwrap();
        home.take_events();
        home.take_runs()
    }

    /// A lead thread and the laptop's Pilot row for the linked computer, the way a made link leaves them.
    fn session_lead(api: &Api, key: &str, name: &str) -> i64 {
        let s = api.store.lock().unwrap();
        let t: sequence_core::teammates::Teammate = serde_json::from_value(
            json!({ "id": "home", "name": name, "agent": "claude", "device": { "key": key, "name": name } }),
        )
        .unwrap();
        s.put_teammate(&t).unwrap();
        s.create_thread("Lead", "claude", None).unwrap()
    }

    fn pump_until(api: &Api, desktop: &Api, now: &mut i64, done: impl Fn() -> bool) -> bool {
        let live = desktop.live.get().unwrap();
        let peers = live.peers.get().unwrap();
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
        while std::time::Instant::now() < deadline {
            let runs = peers.with(|m| Ok(pump_pair(api, m, now))).unwrap();
            for run in runs {
                super::super::commands::start_run(live, peers.clone(), run);
            }
            if done() {
                return true;
            }
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        false
    }

    #[test]
    fn linked_codex_stop_interrupts_the_executor_after_text() {
        let net = MemNetwork::new();
        let Pair {
            mut home,
            laptop,
            mut now,
            dir,
            ..
        } = paired_on_the_real_clock(&net, Some(Mode::Auto));
        let key = home.key().to_hex();
        home.set_device_agents(vec![("codex".into(), "Codex".into(), "codex".into())]);
        let (api, heard) = session_app(laptop, dir.path(), vec![]);
        let data = tempfile::tempdir().unwrap();
        let logs = crate::live::FakeLogs::new(data.path());
        let cli = sequence_core::detect::DetectedCli {
            kind: "codex".into(),
            name: "Codex".into(),
            path: {
                // Only the message drives fixture actions. The peer preamble mentions "publish".
                let mut env = logs.env();
                env.push(("FAKE_SHOT", "1".into()));
                env.push(("FAKE_CODEX_POLICY", "obey".into()));
                crate::live::fake_with_env(data.path(), "fake-codex", &env)
            },
        };
        let (desktop, _) = session_app(home, data.path(), vec![cli]);
        let mut pump = |done: &dyn Fn() -> bool| pump_until(&api, &desktop, &mut now, done);
        assert!(pump(&|| api.devices_list().unwrap().devices.iter().any(
            |d| d.key == key && d.agents.iter().any(|a| a.provider == "codex")
        )));
        let req = crate::v2_bridge::V2PromptRequest {
            mentions: vec![],
            provider: None,
            thread_id: None,
            project: Some(dir.path().to_string_lossy().into_owned()),
            project_remote: None,
            machine: Some(key),
            // V2 resolves the provider from a listed model id.
            model: "gpt-6-sol".into(),
            effort: "high".into(),
            text: "Your task: hold this turn".into(),
            worktree: false,
            permission_mode: None,
        };
        let mut restricted = req.clone();
        restricted.permission_mode = Some("read-only".into());
        let refused = api.v2_send_prompt(restricted);
        assert!(
            matches!(&refused, Err(why) if why.contains("permission mode")),
            "linked Read only was accepted: {refused:?}"
        );
        assert!(api.list_threads().unwrap().is_empty());
        assert_eq!(logs.requests("turn/start"), 0);

        sol_cache(data.path());
        let req = crate::v2_bridge::V2PromptRequest {
            provider: Some("codex".into()),
            model: "gpt-6.2-sol".into(),
            ..req
        };
        let tid = api.v2_send_prompt(req.clone()).unwrap();
        assert!(
            pump(&|| heard
                .lock()
                .unwrap()
                .iter()
                .any(|(n, v)| n == "thread://event" && v["event"]["type"] == "text")),
            "no streamed text: {:?}",
            heard.lock().unwrap()
        );
        api.v2_stop_thread(tid.clone()).unwrap();
        assert!(
            pump(&|| heard
                .lock()
                .unwrap()
                .iter()
                .any(|(n, v)| n == "peers://device_done" && v["outcome"]["kind"] == "stopped")),
            "no stopped receipt after streamed text, {} interrupts, events: {:?}",
            logs.requests("turn/interrupt"),
            heard
                .lock()
                .unwrap()
                .iter()
                .filter(|(n, _)| n == "peers://device_done" || n == "thread://event")
                .collect::<Vec<_>>()
        );
        assert_eq!(logs.requests("turn/interrupt"), 1);
        let thread = tid;
        api.v2_set_permission_mode(thread.clone(), req.model.clone(), "read-only".into(), None)
            .unwrap();
        let follow_up = crate::v2_bridge::V2PromptRequest {
            mentions: vec![],
            provider: None,
            thread_id: Some(thread),
            machine: None,
            ..req
        };
        assert!(api
            .v2_send_prompt(follow_up)
            .unwrap_err()
            .contains("permission mode"));
        assert_eq!(logs.requests("turn/start"), 1);
    }

    #[test]
    fn checkout_binding_cannot_be_dropped_from_a_prompt() {
        let mut pair = paired(&MemNetwork::new(), Some(Mode::Auto));
        let key = pair.home.key().to_hex();
        let ask = |pair: &mut Pair, repo: String| {
            pair.laptop.device_ask_routed(
                &key,
                "claude",
                "go",
                Mode::Auto,
                None,
                None,
                None,
                DevicePlace {
                    folder: Some("/srv/comet".into()),
                    repo: Some(repo),
                    ..Default::default()
                },
                DeviceTarget::Machine(None),
                pair.now,
            )
        };
        let long = format!("git.example.org/{}comet", "subgroup/".repeat(24));
        assert!(ask(&mut pair, long).is_err());
        assert!(ask(&mut pair, "git.example.org/team/comet".into()).is_ok());
    }

    /// A thread started here on a linked computer's checkout is filed under the repository that computer reported.
    /// The folder is a path there: this computer never reads it, even when the same path holds another repository here.
    #[test]
    fn a_thread_started_on_a_linked_checkout_carries_that_computers_repository() {
        let net = MemNetwork::new();
        let Pair {
            mut home,
            laptop,
            mut now,
            dir,
            ..
        } = paired_on_the_real_clock(&net, Some(Mode::Auto));
        let key = home.key().to_hex();
        home.set_device_agents(vec![("codex".into(), "Codex".into(), "codex".into())]);
        let (api, _) = session_app(laptop, dir.path(), vec![]);
        for _ in 0..1500 {
            if api
                .devices_list()
                .unwrap()
                .devices
                .iter()
                .any(|d| d.key == key && d.online && d.agents.iter().any(|a| a.provider == "codex"))
            {
                break;
            }
            pump_pair(&api, &mut home, &mut now);
        }
        // The host's checkout path is, on this computer, a clone of an unrelated repository.
        let here = tempfile::tempdir().unwrap();
        let folder = here.path().join("comet");
        std::fs::create_dir_all(folder.join(".git")).unwrap();
        std::fs::write(
            folder.join(".git/config"),
            "[remote \"origin\"]\n\turl = git@github.com:else/other.git\n",
        )
        .unwrap();
        let folder = folder.to_string_lossy().into_owned();
        let req = |text: &str, remote: Option<&str>| crate::v2_bridge::V2PromptRequest {
            mentions: vec![],
            provider: None,
            thread_id: None,
            project: Some(folder.clone()),
            project_remote: remote.map(str::to_string),
            machine: Some(key.clone()),
            model: "gpt-6-sol".into(),
            effort: "high".into(),
            text: text.into(),
            worktree: false,
            permission_mode: None,
        };
        let refused = api.v2_send_prompt(req("not a repository", Some("comet")));
        assert!(
            refused.is_err(),
            "a malformed repository was kept: {refused:?}"
        );
        assert!(
            api.list_threads().unwrap().is_empty(),
            "a refused send made a thread"
        );

        let long = format!("git.example.org/{}comet", "subgroup/".repeat(24));
        assert!(api.v2_send_prompt(req("too long", Some(&long))).is_err());
        assert!(api.list_threads().unwrap().is_empty());
        let reported = api
            .v2_send_prompt(req("on the host's clone", Some("GitHub.com/Acme/Comet")))
            .unwrap();
        let unreported = api
            .v2_send_prompt(req("no repository reported", None))
            .unwrap();
        let snap = api.v2_workbench_snapshot().unwrap();
        let row = |id: &str| snap.threads.iter().find(|t| t.id == id).unwrap().clone();
        let (reported, unreported) = (row(&reported), row(&unreported));
        assert_eq!(
            (reported.repo.as_str(), reported.workspace.as_str()),
            ("git:github.com/acme/comet", "comet"),
            "the host's repository, not this computer's reading of the host's path"
        );
        assert_eq!(reported.machine_key.as_deref(), Some(key.as_str()));
        assert!(
            unreported.repo.starts_with("path:"),
            "a host path is never read here: {}",
            unreported.repo
        );
    }

    /// A thread started on a linked computer and the repository it reported are kept together: when the repository
    /// cannot be written, no thread is left pinned to that computer.
    #[test]
    fn a_remote_start_that_cannot_keep_its_repository_makes_no_thread() {
        let net = MemNetwork::new();
        let Pair {
            mut home,
            laptop,
            mut now,
            dir,
            ..
        } = paired_on_the_real_clock(&net, Some(Mode::Auto));
        let key = home.key().to_hex();
        home.set_device_agents(vec![("codex".into(), "Codex".into(), "codex".into())]);
        let (api, _) = session_app(laptop, dir.path(), vec![]);
        for _ in 0..1500 {
            if api
                .devices_list()
                .unwrap()
                .devices
                .iter()
                .any(|d| d.key == key && d.online && d.agents.iter().any(|a| a.provider == "codex"))
            {
                break;
            }
            pump_pair(&api, &mut home, &mut now);
        }
        // A store on disk whose repository writes fail, as a full disk or a locked file would.
        let db = dir.path().join("sequence.db");
        *api.store.lock().unwrap() = sequence_core::Store::open(&db).unwrap();
        rusqlite::Connection::open(&db)
            .unwrap()
            .execute_batch(
                "CREATE TRIGGER no_repo BEFORE INSERT ON app_kv WHEN NEW.key LIKE 'run_on_repo:%'
                 BEGIN SELECT RAISE(ABORT, 'disk is full'); END;",
            )
            .unwrap();
        let sent = api.v2_send_prompt(crate::v2_bridge::V2PromptRequest {
            mentions: vec![],
            provider: None,
            thread_id: None,
            project: Some("/srv/comet".into()),
            project_remote: Some("github.com/acme/comet".into()),
            machine: Some(key),
            model: "gpt-6-sol".into(),
            effort: "high".into(),
            text: "start there".into(),
            worktree: false,
            permission_mode: None,
        });
        assert!(sent.is_err(), "the send reported success: {sent:?}");
        assert!(
            api.list_threads().unwrap().is_empty(),
            "a thread was left without its repository"
        );
    }

    /// Every prompt to a linked computer names the repository its folder there was reported as. The linked computer runs
    /// it only while that folder is still a checkout of it: a fork in its place is refused, nothing runs, and the asker
    /// hears why.
    #[test]
    fn a_linked_computer_refuses_a_folder_that_is_no_longer_the_reported_repository() {
        check_linked_checkout(true);
    }

    #[test]
    fn a_joined_computer_runs_selected_checkout_without_a_default_work_folder() {
        check_linked_checkout(false);
    }

    fn check_linked_checkout(set_default: bool) {
        let net = MemNetwork::new();
        let Pair {
            home,
            mut laptop,
            mut now,
            dir,
            eh,
            ..
        } = paired_on_the_real_clock(&net, Some(Mode::Ask));
        let lk = laptop.key().to_hex();
        let linked = eh
            .iter()
            .rev()
            .find(|(n, v)| n == "peers://device" && v["linked"] == true)
            .map(|(_, v)| v.clone())
            .expect("a linked event");
        let api = std::sync::Arc::new(api_with_peers(home, &dir));
        let live = api.live.get().unwrap().clone();
        live.api.set(std::sync::Arc::downgrade(&api)).ok();
        let peers = live.peers.get().unwrap().clone();
        super::super::commands::on_device_event(&live, &peers, "peers://device", &linked);
        let checkout = |dir: &Path, url: &str| {
            std::fs::create_dir_all(dir.join(".git")).unwrap();
            std::fs::write(
                dir.join(".git/config"),
                format!("[remote \"origin\"]\n\turl = {url}\n"),
            )
            .unwrap();
        };
        let (same, swapped) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
        checkout(same.path(), "https://github.com/acme/comet.git");
        checkout(swapped.path(), "https://github.com/fork/comet.git");
        laptop.set_runner(true);
        if set_default {
            laptop
                .choose_device_folder(same.path().to_path_buf(), now)
                .unwrap();
        } else {
            assert!(laptop.dev.folder.is_none());
        }
        laptop.set_device_agents(vec![(
            "claude".into(),
            "Claude Code".into(),
            "claude".into(),
        )]);
        let k = laptop.key();
        for _ in 0..500 {
            now += 20;
            laptop.pump(now).unwrap();
            peers.with(|m| m.pump(now)).unwrap();
            if peers
                .with(|m| Ok(!m.offered_agents(&k).is_empty()))
                .unwrap()
            {
                break;
            }
        }
        let send = |folder: &Path, text: &str| {
            api.v2_send_prompt(crate::v2_bridge::V2PromptRequest {
                mentions: vec![],
                provider: None,
                thread_id: None,
                project: Some(folder.to_string_lossy().into_owned()),
                project_remote: Some("github.com/acme/comet".into()),
                machine: Some(lk.clone()),
                model: "claude-sonnet-4-6[1m]".into(),
                effort: "high".into(),
                text: text.into(),
                worktree: false,
                permission_mode: None,
            })
            .unwrap()
        };
        let mut pump = |runs: &mut Vec<RunRequest>, events: &mut Vec<(String, Value)>| {
            for _ in 0..500 {
                now += 20;
                peers.with(|m| m.pump(now)).unwrap();
                laptop.pump(now).unwrap();
                runs.extend(laptop.take_runs());
                events.extend(peers.with(|m| Ok(m.take_events())).unwrap());
            }
        };
        let (mut runs, mut events) = (vec![], vec![]);
        send(same.path(), "still the repository");
        pump(&mut runs, &mut events);
        assert_eq!(runs.len(), 1, "control: the reported repository runs");
        assert!(runs[0].prompt.text.contains("still the repository"));

        let (mut runs, mut events) = (vec![], vec![]);
        send(swapped.path(), "a fork took its place");
        pump(&mut runs, &mut events);
        assert!(runs.is_empty(), "a fork ran as the reported repository");
        let done = events
            .iter()
            .find(|(n, v)| n == "peers://device_done" && v["ok"] == false)
            .map(|(_, v)| v.clone())
            .unwrap_or_else(|| panic!("the asker heard nothing: {events:?}"));
        assert!(
            done["outcome"]["reason"]
                .as_str()
                .is_some_and(|r| r.contains("github.com/acme/comet")),
            "{done}"
        );
    }

    #[test]
    fn linked_stop_from_the_harness_reaches_just_the_selected_child() {
        stop_linked_branch(true);
    }

    #[test]
    fn linked_stop_from_v2_reaches_a_grandchild_under_a_local_child() {
        stop_linked_branch(false);
    }

    fn stop_linked_branch(by_lead: bool) {
        use seq_mcp::Harness;
        let net = MemNetwork::new();
        let Pair {
            mut home,
            laptop,
            mut now,
            dir,
            ..
        } = paired_on_the_real_clock(&net, Some(Mode::Auto));
        let key = home.key().to_hex();
        let (api, _) = session_app(laptop, dir.path(), vec![]);
        let root = session_lead(&api, &key, "Home");
        let live = api.live.get().unwrap();
        let parent = if by_lead {
            root
        } else {
            api.store
                .lock()
                .unwrap()
                .create_thread("local", "claude", Some(root))
                .unwrap()
        };
        let registry = std::sync::Arc::new(sequence_core::runs::RunRegistry::default());
        let mut start = |parent, label: &str| {
            let device = placement(&api.store.lock().unwrap(), &key).unwrap();
            let pick = DevicePick {
                provider: "claude".into(),
                model: None,
                effort: None,
            };
            let (child, _) = super::super::commands::ask_machine(
                live,
                parent,
                &device,
                label,
                Mode::Auto,
                pick,
                None,
            )
            .unwrap();
            let run = (0..500)
                .find_map(|_| pump_pair(&api, &mut home, &mut now).into_iter().next())
                .unwrap();
            let (tx, rx) = tokio::sync::oneshot::channel();
            registry.register(label, child, tx);
            home.bind_device_stop(&run, registry.clone(), label);
            (child, rx)
        };
        let (child, mut stopped) = start(parent, "selected");
        let sibling_parent = if by_lead {
            root
        } else {
            api.store
                .lock()
                .unwrap()
                .create_thread("other lead", "claude", None)
                .unwrap()
        };
        let (_, mut sibling) = start(sibling_parent, "unrelated");
        if by_lead {
            let caller = seq_mcp::Caller {
                run_id: "lead".into(),
                depth: 0,
            };
            live.runs
                .lock()
                .unwrap()
                .insert(caller.run_id.clone(), root);
            live.hub.set_run_mode(&caller.run_id, Mode::Auto);
            let h = crate::live::AppHarness(live.clone());
            crate::rt::block_on(h.thread_stop(&caller, child)).unwrap();
        } else {
            api.v2_stop_thread(root.to_string()).unwrap();
        }
        for _ in 0..100 {
            pump_pair(&api, &mut home, &mut now);
        }
        assert!(sibling.try_recv().is_err());
        assert!(registry.stop_run("unrelated"));
        assert!(sibling.try_recv().is_ok());
        assert!(
            stopped.try_recv().is_ok(),
            "Stop missed linked child {child} of {parent}"
        );
    }

    #[test]
    fn linked_pilots_keep_separate_conversations_on_the_same_provider() {
        let net = MemNetwork::new();
        let Pair {
            home,
            laptop,
            mut now,
            dir,
            ..
        } = paired_on_the_real_clock(&net, Some(Mode::Auto));
        let key = home.key().to_hex();
        let (api, heard) = session_app(laptop, dir.path(), vec![]);
        let lead = session_lead(&api, &key, "Home");
        let data = tempfile::tempdir().unwrap();
        let logs = crate::live::FakeLogs::new(data.path());
        let cli = sequence_core::detect::DetectedCli {
            kind: "claude".into(),
            name: "Claude".into(),
            path: {
                let mut env = logs.env();
                env.push(("FAKE_SHOT", "1".into()));
                crate::live::fake_with_env(data.path(), "fake-claude", &env)
            },
        };
        let (desktop, _) = session_app(home, data.path(), vec![cli]);
        for (id, text) in [
            ("scout", "private-scout-marker"),
            ("river", "river-only-task"),
        ] {
            let pilot = json!({"id": id, "name": id, "agent": "claude", "sandbox": "Home"});
            api.store
                .lock()
                .unwrap()
                .put_teammate(&serde_json::from_value(pilot).unwrap())
                .unwrap();
            let sent = api
                .teammate_ask(lead, id.into(), format!("Your task: {text}"), Mode::Auto)
                .unwrap();
            assert!(
                pump_until(&api, &desktop, &mut now, || heard
                    .lock()
                    .unwrap()
                    .iter()
                    .any(|(n, v)| n == "peers://device_done"
                        && v["task_id"] == sent["task_id"]
                        && v["ok"] == true)),
                "no successful {id} receipt: {:?}",
                heard
                    .lock()
                    .unwrap()
                    .iter()
                    .filter(|(n, _)| n == "peers://device_done")
                    .collect::<Vec<_>>()
            );
        }
        let prompts = logs.prompts();
        assert_eq!(prompts.len(), 2);
        assert!(prompts[0].contains("private-scout-marker"));
        assert!(prompts[1].contains("river-only-task"));
        assert!(
            !prompts[1].contains("private-scout-marker"),
            "River received Scout's history"
        );
        assert_eq!(logs.pids().len(), 2, "River reused Scout's warm session");
        assert_eq!(
            desktop.store.lock().unwrap().threads().unwrap().len(),
            2,
            "River reused Scout's stored conversation"
        );
    }

    #[test]
    fn linked_pilot_cap_blocks_an_over_limit_delegation() {
        refused_linked_spend(false);
    }

    #[test]
    fn linked_pilot_cap_blocks_a_delegation_when_spend_is_unknown() {
        refused_linked_spend(true);
    }

    fn refused_linked_spend(unreadable: bool) {
        let net = MemNetwork::new();
        let pair = paired_on_the_real_clock(&net, Some(Mode::Auto));
        let chat = pair.chat();
        let key = pair.home.key().to_hex();
        let (h, lead, parent) = delegating_lead(pair.laptop, &key, "Home", pair.dir.path());
        {
            let s = h.0.store.lock().unwrap();
            let mut pilot = s.teammate("juniper").unwrap().unwrap();
            pilot.pilot.spend_cap_month_usd = Some(1.0);
            s.put_teammate(&pilot).unwrap();
        }
        let path = pair.dir.path().join("usage.db");
        let why = if unreadable {
            std::fs::write(&path, b"not a database").unwrap();
            "Spend could not be read"
        } else {
            let usage = seq_usage::Usage::open(&path, jiff::tz::TimeZone::system()).unwrap();
            assert!(usage
                .insert_run(seq_usage::RunUsage {
                    provider: "claude".into(),
                    account_id: "acc".into(),
                    session_id: "juniper-session".into(),
                    project: "p".into(),
                    model: "claude-sonnet-4-5".into(),
                    ts: jiff::Timestamp::now().as_millisecond(),
                    input: 1_000_000,
                    output: 0,
                    cache_write: 0,
                    cache_read: 0,
                    reasoning: 0,
                    request_id: None,
                    task_class: seq_usage::RunClass::ChatTurn,
                })
                .unwrap());
            usage
                .set_session_pilot("juniper-session", "juniper")
                .unwrap();
            "Juniper reached"
        };
        let outbox = || {
            h.0.peers
                .get()
                .unwrap()
                .with(|m| Ok(m.joined_session(&chat).unwrap().saved().outbox))
                .unwrap()
        };
        let children = || {
            h.0.store
                .lock()
                .unwrap()
                .threads()
                .unwrap()
                .into_iter()
                .filter(|t| t.parent_id == Some(parent))
                .map(|t| t.id)
                .collect::<Vec<_>>()
        };
        let before = (outbox(), children());
        let result = delegate_to_juniper(&h, &lead);
        assert!(
            matches!(&result, Err(e) if e.contains(why)),
            "expected {why}, got {result:?}"
        );
        assert!(outbox() == before.0, "a refused task entered the outbox");
        assert_eq!(children(), before.1);
    }

    #[test]
    fn linked_pilot_dm_signs_the_conversation_provider_model_and_effort() {
        let net = MemNetwork::new();
        let Pair {
            mut home,
            laptop,
            mut now,
            dir,
            ..
        } = paired_on_the_real_clock(&net, Some(Mode::Auto));
        let key = home.key().to_hex();
        home.set_device_agents(vec![
            ("claude".into(), "Claude".into(), "claude".into()),
            ("codex".into(), "Codex".into(), "codex".into()),
        ]);
        let (api, _) = session_app(laptop, dir.path(), vec![]);
        session_lead(&api, &key, "Home");
        let pilot = json!({"id":"scout", "name":"Scout", "agent":"claude",
            "model":"opus", "effort":"high", "sandbox":"Home"});
        api.store
            .lock()
            .unwrap()
            .put_teammate(&serde_json::from_value(pilot).unwrap())
            .unwrap();
        let dm = api.teammate_dm("scout".into(), None).unwrap()["thread_id"]
            .as_i64()
            .unwrap();
        api.store
            .lock()
            .unwrap()
            .turn_switch_model(dm, "codex", "gpt-6-sol", Some("low"))
            .unwrap();
        for _ in 0..500 {
            pump_pair(&api, &mut home, &mut now);
            if api
                .devices_list()
                .unwrap()
                .devices
                .iter()
                .any(|d| d.key == key && d.agents.iter().any(|a| a.provider == "codex"))
            {
                break;
            }
        }
        crate::rt::block_on(api.run_agent(
            dm,
            "check it".into(),
            "claude".into(),
            Mode::Ask,
            None,
            None,
            None,
            None,
            None,
            Some("scout".into()),
            std::sync::Arc::new(|_| true),
        ))
        .unwrap();
        let run = (0..500)
            .find_map(|_| pump_pair(&api, &mut home, &mut now).into_iter().next())
            .unwrap();
        let env = run.envelope.unwrap();
        assert_eq!(env.route, seq_peer::PilotRoute::Pilot);
        assert_eq!(
            (
                env.provider.as_str(),
                env.model.as_str(),
                env.effort.as_deref()
            ),
            ("codex", "gpt-6-sol", Some("low")),
            "the signed envelope ignored the DM pick"
        );
        assert_eq!(run.provider, "codex");
    }

    /// A thread pinned to Home PC whose turn picks Codex with a model runs Codex with that model on
    /// Home PC, in Home PC's folder, not the device Pilot's Claude Code and not this computer's folder.
    #[test]
    fn a_pinned_threads_turn_runs_the_picked_agent_and_model_on_that_computer() {
        let net = MemNetwork::new();
        let Pair {
            mut home,
            laptop,
            mut now,
            dir,
            ..
        } = paired_on_the_real_clock(&net, Some(Mode::Auto));
        let hk = home.key().to_hex();
        home.set_device_agents(vec![
            ("claude".into(), "Claude Code".into(), "claude".into()),
            ("codex".into(), "Codex".into(), "codex".into()),
        ]);
        let home_folder = home.work_folder();
        let (api, _heard) = session_app(laptop, dir.path(), vec![]);
        let lead = session_lead(&api, &hk, "Home PC");
        api.store
            .lock()
            .unwrap()
            .set_kv(&run_on_key(lead), &hk)
            .unwrap();
        for _ in 0..500 {
            pump_pair(&api, &mut home, &mut now);
            let offered = (api.devices_list().unwrap().devices.iter())
                .any(|d| d.key == hk && d.agents.iter().any(|a| a.provider == "codex"));
            if offered {
                break;
            }
        }
        crate::rt::block_on(api.run_agent(
            lead,
            "which model are you".into(),
            "codex".into(),
            Mode::Auto,
            Some("gpt-5.5".into()),
            Some("high".into()),
            Some("/Users/devuser/laptop-only".into()),
            None,
            None,
            None,
            std::sync::Arc::new(|_| true),
        ))
        .unwrap();
        let mut reached = None;
        for _ in 0..500 {
            if let Some(r) = pump_pair(&api, &mut home, &mut now).into_iter().next() {
                reached = Some(r);
                break;
            }
        }
        let r = reached.expect("the turn never reached Home PC");
        assert_eq!(r.provider, "codex");
        assert_eq!(r.prompt.settings.model.as_deref(), Some("gpt-5.5"));
        assert_eq!(r.prompt.settings.effort.as_deref(), Some("high"));
        assert_eq!(r.project, home_folder, "Home PC's own folder");
    }

    /// J7: a session started for another of the person's linked computers is handed to it through the
    /// link's chat (the member-host path) and runs there — its turn reaches the other computer's runner
    /// and nothing runs here (the laptop has no claude CLI in this test, so a local start would fail).
    #[test]
    fn a_session_targeted_at_my_other_device_runs_there() {
        let net = MemNetwork::new();
        let Pair {
            mut home,
            laptop,
            mut now,
            dir,
            ..
        } = paired_on_the_real_clock(&net, Some(Mode::Ask));
        let (hk, lk) = (home.key().to_hex(), laptop.key().to_hex());
        let (api, _heard) = session_app(laptop, dir.path(), vec![]);
        let lead = session_lead(&api, &hk, "Home PC");
        let v = api
            .session_start(lead, "claude", "check the release", Some(&hk), Mode::Auto)
            .expect("the session starts on Home PC");
        let tid = v["thread_id"].as_i64().unwrap();
        assert_ne!(tid, lead, "a session is a side thread of its lead's");
        assert_eq!(v["runs_on"], json!("Home PC"));
        let mut reached = None;
        for _ in 0..500 {
            if let Some(r) = pump_pair(&api, &mut home, &mut now).into_iter().next() {
                reached = Some(r);
                break;
            }
        }
        let r = reached.expect("the session's turn never reached the linked computer");
        assert_eq!(
            r.chat_id,
            home.device_chat(&KeyId::from_hex(&lk).unwrap()),
            "the prompt went into the link's chat"
        );
        assert!(
            r.prompt.text.contains("check the release"),
            "{:?}",
            r.prompt.text
        );
        assert_eq!(r.prompt.agent, "claude");
        let row = api
            .thread_sessions(lead)
            .unwrap()
            .into_iter()
            .find(|r| r.id == tid)
            .expect("the session is a row of its lead");
        assert_eq!(row.runs_on, "Home PC");
        assert_eq!(row.status, "running");
        assert_eq!(
            session_lines(&api, lead),
            [(tid, "check the release".to_string(), "claude".to_string())],
            "the lead has the session's line"
        );
    }

    /// The session lines a lead thread holds (`kind = "spawned"`): the session's thread, its task and its agent.
    fn session_lines(api: &Api, lead: i64) -> Vec<(i64, String, String)> {
        let s = api.store.lock().unwrap();
        s.messages(lead, 0, 50)
            .unwrap()
            .into_iter()
            .filter(|m| m.kind == "spawned")
            .map(|m| {
                let v: serde_json::Value = crate::json_from_str(&m.body).unwrap();
                (
                    v["thread"].as_i64().unwrap(),
                    v["task"].as_str().unwrap().to_string(),
                    v["agent"].as_str().unwrap().to_string(),
                )
            })
            .collect()
    }

    /// J7: the session row (the J1 shape) says where it runs — a linked computer's name for a remote
    /// session, "this computer" for one started with no target.
    #[test]
    fn the_session_row_says_where_it_runs() {
        let net = MemNetwork::new();
        let Pair {
            home, laptop, dir, ..
        } = paired_on_the_real_clock(&net, None);
        let hk = home.key().to_hex();
        let claude = sequence_core::detect::DetectedCli {
            kind: "claude".into(),
            name: "claude".into(),
            path: laptop_claude(dir.path()),
        };
        let (api, _heard) = session_app(laptop, dir.path(), vec![claude]);
        let lead = session_lead(&api, &hk, "Home PC");
        let remote = api
            .session_start(lead, "claude", "ship it", Some(&hk), Mode::Auto)
            .unwrap();
        let local = api
            .session_start(lead, "claude", "fix it", None, Mode::Auto)
            .unwrap();
        let rows = api.thread_sessions(lead).unwrap();
        assert_eq!(rows.len(), 2, "{rows:?}");
        let remote_row = rows
            .iter()
            .find(|r| r.id == remote["thread_id"].as_i64().unwrap())
            .unwrap();
        let local_row = rows
            .iter()
            .find(|r| r.id == local["thread_id"].as_i64().unwrap())
            .unwrap();
        assert_eq!(remote_row.runs_on, "Home PC");
        assert_eq!(local_row.runs_on, "this computer");
    }

    /// J7: the remote run's rows reach this device over the sync already proven — its frames land in
    /// the session's side thread here, and its terminal result settles the row to done with the
    /// answer the linked computer sent back.
    #[test]
    fn rows_from_the_remote_session_reach_this_device() {
        let net = MemNetwork::new();
        let Pair {
            mut home,
            laptop,
            mut now,
            dir,
            ..
        } = paired_on_the_real_clock(&net, Some(Mode::Ask));
        let hk = home.key().to_hex();
        let (api, heard) = session_app(laptop, dir.path(), vec![]);
        let lead = session_lead(&api, &hk, "Home PC");
        let v = api
            .session_start(lead, "claude", "check the release", Some(&hk), Mode::Auto)
            .unwrap();
        let (tid, task) = (
            v["thread_id"].as_i64().unwrap(),
            v["task_id"].as_str().unwrap().to_string(),
        );
        let mut reached = None;
        for _ in 0..500 {
            if let Some(r) = pump_pair(&api, &mut home, &mut now).into_iter().next() {
                reached = Some(r);
                break;
            }
        }
        let r = reached.expect("the session's turn never reached the linked computer");
        // The runner on home works it and ends it, the way its own turn would.
        let at = now;
        home.run_event(
            &r.chat_id,
            &r.run,
            AgentEvent::Text {
                delta: "the release is green".into(),
                phase: None,
            },
            at,
        );
        home.run_event(
            &r.chat_id,
            &r.run,
            AgentEvent::Done {
                summary: String::new(),
            },
            at,
        );
        home.set_run_outcome(
            &r.chat_id,
            &r.run,
            PeerOutcome {
                kind: PeerOutcomeKind::Finished,
                reason: None,
            },
        );
        home.run_event(
            &r.chat_id,
            &r.run,
            AgentEvent::Exit {
                code: Some(0),
                duration_ms: 1,
                stderr_tail: String::new(),
                termination: None,
            },
            at,
        );
        let mut settled = false;
        for _ in 0..500 {
            pump_pair(&api, &mut home, &mut now);
            if heard
                .lock()
                .unwrap()
                .iter()
                .any(|(n, _)| n == "peers://device_done")
            {
                settled = true;
                break;
            }
        }
        assert!(settled, "the remote result never reached this device");
        let h = heard.lock().unwrap();
        // Its frames showed in the session's side thread as they arrived, and its end settled it.
        assert!(
            h.iter().any(|(n, v)| n == "peers://device_run"
                && v["thread_id"] == tid
                && v["task_id"] == task.as_str()
                && v["events"].to_string().contains("the release is green")),
            "the run's frames never reached this device: {h:?}"
        );
        assert!(h
            .iter()
            .any(|(n, v)| n == "thread://event" && v["thread_id"] == tid));
        let done = h
            .iter()
            .find(|(n, v)| n == "peers://device_done" && v["task_id"] == task.as_str())
            .expect("the terminal event")
            .1
            .clone();
        assert_eq!(done["ok"], json!(true));
        drop(h);
        let row = api
            .thread_sessions(lead)
            .unwrap()
            .into_iter()
            .find(|r| r.id == tid)
            .unwrap();
        assert_eq!(row.status, "done");
        assert!(
            row.latest.contains("the release is green"),
            "{:?}",
            row.latest
        );
    }

    /// The side thread of a run on a linked computer names the model this computer sent (Settings' "sonnet"), the
    /// model its header shows, and once the run reports another model (a computer that ran its own), that one. Control:
    /// a report of the sent model by its full id keeps the sent one.
    #[test]
    fn a_linked_runs_side_thread_names_the_model_sent_then_the_one_it_reports() {
        let net = MemNetwork::new();
        let Pair {
            mut home,
            laptop,
            mut now,
            dir,
            ..
        } = paired_on_the_real_clock(&net, Some(Mode::Ask));
        let hk = home.key().to_hex();
        let (api, _heard) = session_app(laptop, dir.path(), vec![]);
        let lead = session_lead(&api, &hk, "Home PC");
        let set = json!({ "default_model": { "provider": "claude", "model": "sonnet" } });
        api.store
            .lock()
            .unwrap()
            .app_settings_set(None, &set)
            .unwrap();
        let v = api
            .session_start(lead, "claude", "check the release", Some(&hk), Mode::Auto)
            .unwrap();
        let tid = v["thread_id"].as_i64().unwrap();
        let mut reached = None;
        for _ in 0..500 {
            if let Some(r) = pump_pair(&api, &mut home, &mut now).into_iter().next() {
                reached = Some(r);
                break;
            }
        }
        let r = reached.expect("the session's turn never reached the linked computer");
        assert_eq!(r.prompt.settings.model.as_deref(), Some("sonnet"));
        let shown = || {
            let s = api.store.lock().unwrap();
            (
                sequence_core::team::asked_of(&s, tid).0,
                sequence_core::team::model_of(&s, tid),
            )
        };
        let claude = sequence_core::providers::registry()
            .provider("claude")
            .unwrap();
        let sent = (
            Some("sonnet".to_string()),
            Some(claude.model_label("sonnet")),
        );
        assert_eq!(
            shown(),
            sent,
            "the model sent, before the run says anything"
        );
        let mut report = |model: &str, now: &mut i64| {
            let session = AgentEvent::Session {
                session_id: "s1".into(),
                model: model.into(),
            };
            home.run_event(&r.chat_id, &r.run, session, *now);
            for _ in 0..20 {
                pump_pair(&api, &mut home, now);
            }
        };
        report("claude-sonnet-5-5", &mut now);
        assert_eq!(shown(), sent, "the sent model by its full id");
        report("claude-opus-5-5", &mut now);
        assert_eq!(
            shown(),
            (
                Some("claude-opus-5-5".to_string()),
                Some(claude.model_label("claude-opus-5-5"))
            ),
            "the model the run reports"
        );
    }

    /// What a linked run reports never leaves its side thread unable to run again. A display name the provider's list
    /// does not resolve changes only the label, never the id a follow-up runs with; a report keeps the effort sent; and a
    /// pick of another provider than the thread's agent writes no marker, which names no provider (a follow-up runs the
    /// thread's agent with the marker's model).
    #[test]
    fn a_linked_runs_report_keeps_a_model_its_side_thread_can_run_again() {
        let net = MemNetwork::new();
        let Pair { laptop, dir, .. } = paired_on_the_real_clock(&net, Some(Mode::Ask));
        let (api, _heard) = session_app(laptop, dir.path(), vec![]);
        let live = api.live.get().unwrap().clone();
        let lead = api
            .store
            .lock()
            .unwrap()
            .create_thread("Lead", "claude", None)
            .unwrap();
        let mate = |agent: &str| -> sequence_core::teammates::Teammate {
            serde_json::from_value(json!({ "id": agent, "name": "Home", "agent": agent, "device": { "key": "ab".repeat(32), "name": "Home PC" } })).unwrap()
        };
        let pick = |provider: &str, model: &str, effort: Option<&str>| DevicePick {
            provider: provider.into(),
            model: Some(model.into()),
            effort: effort.map(String::from),
        };
        let report = |tid: i64, model: &str| {
            live.remote_event(
                tid,
                &json!({ "type": "session", "session_id": "s1", "model": model }),
            );
        };
        let marked = |tid: i64| {
            let s = api.store.lock().unwrap();
            (
                sequence_core::team::asked_of(&s, tid),
                sequence_core::team::model_of(&s, tid),
            )
        };
        let gemini = pick("gemini", "gemini-3-pro", None);
        let (tid, _) = live
            .open_remote(lead, &mate("gemini"), "check the release", Some(&gemini))
            .unwrap();
        report(tid, "Gemini 3 Pro Preview");
        let ((model, effort), label) = marked(tid);
        assert_eq!(model.as_deref(), Some("gemini-3-pro"), "the id sent stays");
        assert_eq!(
            label.as_deref(),
            Some("Gemini 3 Pro Preview"),
            "the label it reported"
        );
        assert!(
            sequence_core::providers::delegate_args("gemini", model.as_deref(), effort.as_deref())
                .is_ok(),
            "a follow-up still runs"
        );
        let long = "x".repeat(500);
        report(tid, &long);
        let label = marked(tid).1.unwrap_or_default();
        assert!(label.chars().count() <= 80, "{}", label.len());
        let sonnet = pick("claude", "sonnet", Some("high"));
        let (tid, _) = live
            .open_remote(lead, &mate("claude"), "check the release", Some(&sonnet))
            .unwrap();
        report(tid, "claude-opus-5-5");
        assert_eq!(
            marked(tid).0,
            (
                Some("claude-opus-5-5".to_string()),
                Some("high".to_string())
            ),
            "the effort sent stays"
        );
        let codex = pick("codex", "gpt-6-sol", None);
        let (tid, _) = live
            .open_remote(lead, &mate("claude"), "check the release", Some(&codex))
            .unwrap();
        report(tid, "gpt-6-sol");
        assert_eq!(
            marked(tid),
            ((None, None), None),
            "another provider: no marker"
        );
    }

    /// J7: a target that is not one of the person's linked devices is refused in two parts — the live
    /// link check and the computer's own Pilot row — and makes no thread here: an unknown key, a
    /// teammate's computer (its device row is here, its link is not) and a linked computer whose Pilot
    /// row is gone. Nothing silently runs on this computer instead.
    #[test]
    fn an_unlinked_or_teammates_device_cannot_be_the_target() {
        let net = MemNetwork::new();
        let Pair {
            home, laptop, dir, ..
        } = paired_on_the_real_clock(&net, None);
        let hk = home.key().to_hex();
        // A third computer on the network — a teammate's, never linked to the laptop.
        let sams = machine(&net, "Sam").key().to_hex();
        let (api, _heard) = session_app(laptop, dir.path(), vec![]);
        {
            let s = api.store.lock().unwrap();
            for t in [
                json!({ "id": "home", "name": "Home", "agent": "claude", "device": { "key": hk, "name": "Home PC" } }),
                json!({ "id": "sams", "name": "Sam's Mac", "agent": "claude", "device": { "key": sams, "name": "Sam's Mac" } }),
            ] {
                s.put_teammate(&serde_json::from_value(t).unwrap()).unwrap();
            }
        }
        let lead = api
            .store
            .lock()
            .unwrap()
            .create_thread("Lead", "claude", None)
            .unwrap();
        let before = api.store.lock().unwrap().threads().unwrap().len();
        for key in [sams.as_str(), &"f".repeat(64)] {
            assert_eq!(
                api.session_start(lead, "claude", "fix it", Some(key), Mode::Auto)
                    .unwrap_err(),
                "That computer is not one of your linked devices.",
                "{key}"
            );
        }
        // Second part: linked on the wire, its Pilot row gone.
        api.store.lock().unwrap().remove_teammate("home").unwrap();
        assert_eq!(
            api.session_start(lead, "claude", "fix it", Some(&hk), Mode::Auto)
                .unwrap_err(),
            "That computer has no Pilot here yet; pair it again."
        );
        assert_eq!(
            api.store.lock().unwrap().threads().unwrap().len(),
            before,
            "a refused target makes no thread"
        );
        // Control: put back, the laptop's own linked computer is accepted.
        session_lead(&api, &hk, "Home PC");
        api.session_start(lead, "claude", "fix it", Some(&hk), Mode::Auto)
            .expect("a linked computer takes the session");
    }

    /// J7: no target keeps today's behaviour — the session starts on this computer (a real spawn of
    /// the fake claude proves it), and its row says "this computer".
    #[test]
    fn no_target_means_this_computer() {
        // Two sentences: the side thread is titled from the first alone, so the line shows which it was read from.
        const TASK: &str = "fix the flake. Then run the tests again.";
        let dir = tempfile::tempdir().unwrap();
        let claude = sequence_core::detect::DetectedCli {
            kind: "claude".into(),
            name: "claude".into(),
            path: laptop_claude(dir.path()),
        };
        let heard: SessionEvents = Default::default();
        struct Sink(SessionEvents);
        impl crate::Events for Sink {
            fn emit(&self, topic: &str, v: Value) {
                self.0.lock().unwrap().push((topic.into(), v));
            }
        }
        let events: std::sync::Arc<dyn crate::Events> = std::sync::Arc::new(Sink(heard.clone()));
        let store = std::sync::Arc::new(sequence_core::sync::Mutex::new(
            sequence_core::Store::memory_db().unwrap(),
        ));
        let hub = sequence_core::approval::ApprovalHub::new(Mode::Auto).0;
        let live = crate::live::Live::new_in(
            store.clone(),
            hub.clone(),
            Default::default(),
            PathBuf::new(),
            PathBuf::new(),
            events.clone(),
            dir.path().to_path_buf(),
            dir.path().to_path_buf(),
            Box::new(move || vec![claude.clone()]),
        );
        let api = Api {
            store,
            trace_db_path: None,
            hub,
            socket: PathBuf::new(),
            runs: Default::default(),
            events,
            live: Default::default(),
        };
        assert!(api.live.set(live).is_ok());
        let lead = api
            .store
            .lock()
            .unwrap()
            .create_thread("Lead", "claude", None)
            .unwrap();
        let v = api
            .session_start(lead, "claude", TASK, None, Mode::Auto)
            .expect("the session starts here");
        assert_eq!(v["runs_on"], json!("this computer"));
        let tid = v["thread_id"].as_i64().unwrap();
        // The session's first turn ran on this computer: the fake claude logged its spawn before the run's exit
        // reached the thread. Waiting on that exit, not a window of time: a fake started under load took longer
        // than the five seconds the log had (a PC gate, Nov 24 2026). The bound only stops a hang.
        let exited = || {
            heard.lock().unwrap().iter().any(|(n, v)| {
                n == "thread://event" && v["thread_id"] == tid && v["event"]["type"] == "exit"
            })
        };
        let end = std::time::Instant::now() + std::time::Duration::from_secs(120);
        while !exited() && std::time::Instant::now() < end {
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        assert!(exited(), "the session's run never ended");
        assert!(
            laptop_spawns(dir.path()).exists(),
            "the session never ran on this computer"
        );
        let row = api
            .thread_sessions(lead)
            .unwrap()
            .into_iter()
            .find(|r| r.id == tid)
            .unwrap();
        assert_eq!(row.runs_on, "this computer");
        // A session the person starts has its line in the thread, as one a Pilot starts does (`note_spawned`):
        // without it nothing in the lead says the session exists. Contract change: the line carries the person's
        // words, as a Pilot's carries its task, not the side thread's title. Read from the title, it said the
        // first sentence or the name the thread got once made, whichever was stored first (red on a busy runner).
        assert_eq!(
            session_lines(&api, lead),
            [(tid, TASK.to_string(), "claude".to_string())]
        );
    }

    /// The laptop's pick (provider,
    /// model, effort) runs on home as picked, in home's own work folder, never the folder the laptop names. A pick
    /// home does not run is refused on the laptop, never swapped for another agent.
    #[test]
    fn a_laptop_ask_runs_on_home_with_the_picked_agent_and_model_in_homes_folder() {
        let mut p = paired(&MemNetwork::new(), Some(Mode::Auto));
        let hk = p.home.key().to_hex();
        p.home.set_device_agents(vec![
            ("claude".into(), "Claude Code".into(), "claude".into()),
            ("codex".into(), "Codex".into(), "codex".into()),
        ]);
        p.until("home offers codex to the laptop", |p| {
            (p.laptop.device_list().devices.iter())
                .any(|d| d.key == hk && d.agents.iter().any(|a| a.provider == "codex"))
        });
        let pick = DevicePick {
            provider: "codex".into(),
            model: Some("gpt-5.5".into()),
            effort: Some("high".into()),
        };
        p.laptop
            .device_ask_with(
                &hk,
                "claude",
                "which model are you",
                Mode::Auto,
                Some((7, "task-7".into())),
                Some("/Users/devuser/laptop-only".into()),
                Some(&pick),
                p.now,
            )
            .unwrap();
        let mut run = None;
        for _ in 0..500 {
            p.run(1);
            if let Some(r) = p.home.take_runs().into_iter().next() {
                run = Some(r);
                break;
            }
        }
        let run = run.expect("the ask never reached home's runner");
        assert_eq!(run.provider, "codex");
        assert_eq!(run.prompt.settings.model.as_deref(), Some("gpt-5.5"));
        assert_eq!(run.prompt.settings.effort.as_deref(), Some("high"));
        assert_eq!(
            run.project.as_deref(),
            real_path(p.dir.path()).as_deref(),
            "home's work folder, never the laptop's"
        );
        let gemini = DevicePick {
            provider: "gemini".into(),
            model: None,
            effort: None,
        };
        let refused = p.laptop.device_ask_with(
            &hk,
            "claude",
            "hi",
            Mode::Auto,
            None,
            None,
            Some(&gemini),
            p.now,
        );
        assert_eq!(refused.unwrap_err(), "Home PC does not run gemini.");
    }

    #[test]
    fn a_linked_computer_offers_its_agents_and_the_other_sees_them() {
        let mut p = paired(&MemNetwork::new(), None);
        let lk = p.laptop.key().to_hex();
        let hk = p.home.key().to_hex();
        p.laptop
            .set_device_agents(vec![("codex".into(), "Codex".into(), "codex".into())]);
        let rid = format!("codex@{}", p.laptop.key().short());
        p.until("the laptop's offer reached the home roster", |p| {
            p.home
                .hosted(&p.chat())
                .is_some_and(|s| s.roster().agent(&rid).is_some())
        });
        let rows = p.home.device_list().devices;
        let this = rows.iter().find(|d| d.this).unwrap();
        assert_eq!(
            this.agents,
            vec![DeviceAgent {
                id: "claude".into(),
                name: "Claude Code".into(),
                provider: "claude".into()
            }]
        );
        let lap = rows.iter().find(|d| d.key == lk).unwrap();
        assert_eq!(
            lap.agents,
            vec![DeviceAgent {
                id: rid.clone(),
                name: "Codex".into(),
                provider: "codex".into()
            }]
        );
        let rows = p.laptop.device_list().devices;
        let home = rows.iter().find(|d| d.key == hk).unwrap();
        assert_eq!(
            home.agents,
            vec![DeviceAgent {
                id: "claude".into(),
                name: "Claude Code".into(),
                provider: "claude".into()
            }]
        );
        assert_eq!(rows.iter().find(|d| d.this).unwrap().agents[0].id, "codex");
    }

    #[test]
    fn two_computers_same_named_agents_stay_apart() {
        let mut p = paired(&MemNetwork::new(), None);
        p.laptop.set_device_agents(vec![(
            "claude".into(),
            "Claude Code".into(),
            "claude".into(),
        )]);
        let rid = format!("claude@{}", p.laptop.key().short());
        p.until("the laptop's offer reached the home roster", |p| {
            p.home
                .hosted(&p.chat())
                .is_some_and(|s| s.roster().agent(&rid).is_some())
        });
        let roster = p.home.hosted(&p.chat()).unwrap().roster();
        assert!(roster.agent("claude").is_some());
        assert!(roster.agent(&rid).is_some());
        assert_ne!(roster.agent("claude").unwrap().id, rid);
    }

    #[test]
    fn a_host_ask_reopens_with_its_sender_sequence_even_after_member_frames() {
        let net = MemNetwork::new();
        let mut p = paired(&net, None);
        let key = p.laptop.key();
        p.laptop.set_runner(true);
        p.laptop
            .set_device_agents(vec![("codex".into(), "Codex".into(), "codex".into())]);
        p.laptop
            .set_folder(&p.chat(), p.dir.path().into(), p.now)
            .unwrap();
        let rid = format!("codex@{}", key.short());
        p.until("the member offered its agent", |p| {
            p.home
                .hosted(&p.chat())
                .is_some_and(|s| s.roster().agent(&rid).is_some())
        });
        let sent = p
            .home
            .device_ask(
                &key.to_hex(),
                &rid,
                "ship it",
                Mode::Auto,
                None,
                None,
                p.now,
            )
            .unwrap();
        let mut old = p.home.dev.device_asks[0].clone();
        let position = sent["seq"].as_u64().unwrap();
        assert_ne!(
            position, old.sequence,
            "the log counts the member's frames too"
        );
        assert_eq!(old.id, format!("{}-{}", p.home.key().short(), old.sequence));
        restart(&mut p.home, &net, p.now);
        let restored = &p.home.dev.device_asks[0];
        assert_eq!(restored.id, old.id);
        assert_eq!(restored.status, DeviceAskStatus::UnknownAfterRestart);
        assert!(p.home.dev.runs.is_empty(), "never replay a host ask");

        // Previous builds saved the log position. Only the signed original can repair it.
        old.sequence = position;
        p.home
            .db
            .write(|tx| tx.put("device_asks", &[&old]))
            .unwrap();
        restart(&mut p.home, &net, p.now);
        assert_eq!(p.home.dev.device_asks[0].id, old.id);
        assert_ne!(p.home.dev.device_asks[0].sequence, position);
        old.sequence += 1;
        p.home
            .db
            .write(|tx| tx.put("device_asks", &[&old]))
            .unwrap();
        assert!(p
            .home
            .load_devices(p.now)
            .unwrap_err()
            .contains("invalid record"));
    }

    #[test]
    fn a_member_restart_closes_the_host_ask_once_without_replaying_the_prompt() {
        let net = MemNetwork::new();
        let mut p = paired(&net, None);
        let key = p.laptop.key();
        p.laptop.set_runner(true);
        p.laptop
            .set_device_agents(vec![("codex".into(), "Codex".into(), "codex".into())]);
        let chat = p.chat();
        p.laptop
            .set_folder(&chat, p.dir.path().into(), p.now)
            .unwrap();
        let rid = format!("codex@{}", key.short());
        p.until("both rosters hold the offer", |p| {
            p.home
                .hosted(&chat)
                .is_some_and(|s| s.roster().agent(&rid).is_some())
                && p.laptop
                    .joined_session(&chat)
                    .and_then(|s| s.roster())
                    .is_some_and(|r| r.agent(&rid).is_some())
        });
        let sent = p
            .home
            .device_ask(
                &key.to_hex(),
                &rid,
                "ship it",
                Mode::Auto,
                Some((42, "task-42".into())),
                None,
                p.now,
            )
            .unwrap();
        let run = sent["run"].as_str().unwrap();
        p.run(50);
        assert!(p.laptop.take_runs().iter().any(|r| r.run == run));
        p.laptop.run_event(
            &chat,
            run,
            AgentEvent::Text {
                delta: "partial".into(),
                phase: None,
            },
            p.now,
        );
        p.until("stream reached host", |p| {
            p.home.dev.device_asks[0].status == DeviceAskStatus::Running
        });
        restart(&mut p.laptop, &net, p.now);
        // This pair has no Live event consumer. The host keeps Running until the
        // bound child store acknowledges the exact terminal receipt.
        let receipt = |(name, d): &(String, Value)| {
            name == "peers://device_done" && d["chat_id"] == chat && d["run"] == run
        };
        p.until("restart failure reached host", |p| p.eh.iter().any(receipt));
        let event = &p.eh.iter().find(|e| receipt(e)).unwrap().1;
        assert_eq!(event["task_id"], "task-42");
        assert_eq!(event["authoritative"], true);
        assert_eq!(event["ok"], false);
        assert_eq!(p.home.dev.device_asks[0].status, DeviceAskStatus::Running);
        p.home
            .device_receipt_committed(&chat, run, "task-42", false, true)
            .unwrap();
        assert_eq!(p.home.dev.device_asks[0].status, DeviceAskStatus::Failed);
        p.run(50);
        assert!(p.laptop.take_runs().is_empty());
        assert_eq!(
            p.eh.iter()
                .filter(|(n, d)| n == "peers://device_done" && d["run"] == run && d["ok"] == false)
                .count(),
            1
        );
    }

    #[test]
    fn an_ask_of_a_member_offered_agent_delivers_its_result() {
        let mut p = paired(&MemNetwork::new(), None);
        let lk = p.laptop.key().to_hex();
        p.laptop
            .set_device_agents(vec![("codex".into(), "Codex".into(), "codex".into())]);
        // The laptop runs agents and picks where asks of them work: the link chat's own folder.
        p.laptop.set_runner(true);
        p.laptop
            .set_folder(&p.chat(), p.dir.path().into(), p.now)
            .unwrap();
        let rid = format!("codex@{}", p.laptop.key().short());
        // A prompt sent before the laptop's own roster applies its offer is refused at delivery: wait on both ends.
        p.until("both rosters hold the offer", |p| {
            p.home
                .hosted(&p.chat())
                .is_some_and(|s| s.roster().agent(&rid).is_some())
                && p.laptop
                    .joined_session(&p.chat())
                    .and_then(|s| s.roster())
                    .is_some_and(|r| r.agent(&rid).is_some())
        });
        p.home
            .device_ask(&lk, &rid, "ship it", Mode::Auto, None, None, p.now)
            .unwrap();
        let mut run = None;
        for _ in 0..500 {
            p.run(1);
            if let Some(r) = p.laptop.take_runs().into_iter().next() {
                run = Some(r.run);
                break;
            }
        }
        if run.is_none() {
            eprintln!(
                "laptop events: {:?}",
                p.el.iter().map(|(n, _)| n).collect::<Vec<_>>()
            );
        }
        let run = run.expect("the prompt never reached the laptop's runner");
        p.laptop.run_event(
            &p.chat(),
            &run,
            AgentEvent::Text {
                delta: "answer".into(),
                phase: None,
            },
            p.now,
        );
        p.laptop.set_run_outcome(
            &p.chat(),
            &run,
            PeerOutcome {
                kind: PeerOutcomeKind::Finished,
                reason: None,
            },
        );
        p.laptop.run_done(&p.chat(), &run, p.now);
        let chat = p.chat();
        let mut done = false;
        for _ in 0..1500 {
            done = p.eh.iter().any(|(n, d)| {
                n == "peers://device_done"
                    && d["chat_id"].as_str() == Some(chat.as_str())
                    && d["run"].as_str() == Some(run.as_str())
                    && d["ok"].as_bool() == Some(true)
            });
            if done {
                break;
            }
            p.run(1);
        }
        assert!(done, "the asker's terminal receipt never landed");
    }

    #[test]
    fn an_agent_the_link_does_not_offer_is_refused_before_anything_sends() {
        let mut p = paired(&MemNetwork::new(), None);
        let lk = p.laptop.key().to_hex();
        p.until("paired", |p| p.home.hosted(&p.chat()).is_some());
        assert!(p
            .home
            .device_ask(&lk, "gemini", "hi", Mode::Auto, None, None, p.now)
            .is_err());
        assert_eq!(
            p.home
                .device_ask(
                    "aa".repeat(32).as_str(),
                    "claude",
                    "hi",
                    Mode::Auto,
                    None,
                    None,
                    p.now
                )
                .unwrap_err(),
            "unlinked"
        );
        p.run(4);
        assert!(
            p.laptop.take_runs().is_empty(),
            "nothing reached the laptop"
        );
    }

    #[test]
    fn an_offline_computers_offers_stay_as_last_known() {
        let mut p = paired(&MemNetwork::new(), None);
        let lk = p.laptop.key().to_hex();
        p.laptop
            .set_device_agents(vec![("codex".into(), "Codex".into(), "codex".into())]);
        let rid = format!("codex@{}", p.laptop.key().short());
        p.until("the laptop's offer reached the home roster", |p| {
            p.home
                .hosted(&p.chat())
                .is_some_and(|s| s.roster().agent(&rid).is_some())
        });
        p.laptop.shutdown();
        p.until("home sees the laptop offline", |p| {
            !p.home
                .device_list()
                .devices
                .iter()
                .find(|d| d.key == lk)
                .unwrap()
                .online
        });
        let rows = p.home.device_list().devices;
        let lap = rows.iter().find(|d| d.key == lk).unwrap();
        assert_eq!(lap.agents.len(), 1);
        assert_eq!(lap.agents[0].id, rid);
    }

    #[test]
    fn after_the_link_ends_its_capabilities_and_asks_are_gone() {
        let mut p = paired(&MemNetwork::new(), None);
        let lk = p.laptop.key().to_hex();
        p.laptop
            .set_device_agents(vec![("codex".into(), "Codex".into(), "codex".into())]);
        let rid = format!("codex@{}", p.laptop.key().short());
        p.until("the laptop's offer reached the home roster", |p| {
            p.home
                .hosted(&p.chat())
                .is_some_and(|s| s.roster().agent(&rid).is_some())
        });
        p.home.unlink(&lk, p.now).unwrap();
        assert!(p.home.device_list().devices.iter().all(|d| d.key != lk));
        assert_eq!(
            p.home
                .device_ask(&lk, &rid, "hi", Mode::Auto, None, None, p.now)
                .unwrap_err(),
            "unlinked"
        );
    }

    #[cfg(unix)]
    fn disk_machine(net: &MemNetwork, dir: &Path, name: &str) -> Machine {
        let net = net.clone();
        let f: NetFactory = Box::new(move |id, _| Ok(Box::new(net.join(id.key())) as Box<dyn Net>));
        Machine::open(dir, &MemVault::default(), name, f, T0).unwrap()
    }

    #[cfg(unix)]
    fn seed_blob(m: &mut Machine, name: &str, bytes: &[u8]) -> String {
        let meta = seq_peer::blob::metadata(name, "text/plain", bytes, "x", None).unwrap();
        m.blob_store
            .as_ref()
            .unwrap()
            .put_reader(meta.clone(), &mut std::io::Cursor::new(bytes))
            .unwrap();
        meta.hash
    }

    #[test]
    fn a_granted_read_round_trips_between_linked_computers() {
        let net = MemNetwork::default();
        let mut p = paired(&net, None);
        let home = p.home.key();
        let laptop = p.laptop.key();
        p.home
            .remote_access_set(&laptop, ReadScope::Brain, true, p.now);
        let (sb, br, held) = p.home.remote_access(&laptop);
        assert_eq!((sb, br, held.len()), (None, Some(true), 0));

        let want = ReadWant::Brain {
            req: "r9".into(),
            query: "deploys".into(),
            limit: 4,
        };
        assert!(p.laptop.remote_read(&home, want, p.now));
        p.until("the want is granted at home", |p| {
            p.eh.iter()
                .any(|(n, v)| n == "peer://read_want" && v["want"]["req"] == "r9")
        });
        p.home.send_read_reply(
            &p.chat(),
            &laptop,
            ReadReply {
                req: "r9".into(),
                allowed: true,
                refused: None,
                items: vec![],
                more: None,
            },
            p.now,
        );
        p.until("the reply is back", |p| {
            p.el.iter()
                .any(|(n, v)| n == "peer://read_reply" && v["reply"]["req"] == "r9")
        });
        assert!(p.laptop.read_reply("r9").is_some());
        // A reply to nothing asked is dropped, not stored.
        p.laptop.read_reply("nobody-asked-this");
        p.run(2);
        assert!(
            p.laptop.read_reply("r9").is_none(),
            "replies are taken once"
        );
    }

    #[test]
    fn a_read_with_no_grant_is_held_and_the_card_answers_it() {
        let net = MemNetwork::default();
        let mut p = paired(&net, None);
        let laptop = p.laptop.key();
        assert!(p.laptop.remote_read(
            &p.home.key(),
            ReadWant::SessionSearch {
                req: "r1".into(),
                query: "thesis".into(),
                limit: 2,
            },
            p.now,
        ));
        p.until("the want is held on home", |p| {
            p.eh.iter().any(|(n, _)| n == "devices://read_held")
        });
        assert!(p
            .home
            .remote_access(&laptop)
            .2
            .iter()
            .any(|h| h.want.req() == "r1"));

        // Allow once answers it without writing a grant, and opens exactly that read, once.
        p.home.remote_read_once("r1", p.now);
        p.run(1);
        let r1 = ReadWant::SessionSearch {
            req: "r1".into(),
            query: "thesis".into(),
            limit: 2,
        };
        assert!(p.home.read_may_answer(&laptop, &r1));
        assert!(
            !p.home.read_may_answer(&laptop, &r1),
            "Allow once is spent by its answer"
        );
        assert!(p.eh.iter().any(|(n, v)| n == "peer://read_want"
            && v["want"]["req"] == "r1"
            && v["to"] == laptop.to_hex().as_str()));
        let (sb, br, held) = p.home.remote_access(&laptop);
        assert_eq!(
            (sb, br, held.len()),
            (None, None, 0),
            "no grant was written"
        );

        // Held again, then Never: the want leaves the card as a signed deny; the next want is refused at the edge.
        assert!(p.laptop.remote_read(
            &p.home.key(),
            ReadWant::SessionSearch {
                req: "r2".into(),
                query: "thesis".into(),
                limit: 2,
            },
            p.now,
        ));
        p.until("the second want is held", |p| {
            p.eh.iter()
                .any(|(n, v)| n == "devices://read_held" && v["want"]["req"] == "r2")
        });
        p.home
            .remote_access_set(&laptop, ReadScope::SessionBody, false, p.now);
        assert_eq!(p.home.remote_access(&laptop).0, Some(false));
        assert!(p.home.remote_access(&laptop).2.is_empty());
        p.until("the held want was refused", |p| {
            p.el.iter()
                .any(|(n, v)| n == "peer://read_reply" && v["reply"]["refused"] == "no_grant")
        });
        assert!(p.laptop.remote_read(
            &p.home.key(),
            ReadWant::SessionSearch {
                req: "r3".into(),
                query: "thesis".into(),
                limit: 2,
            },
            p.now,
        ));
        p.until("the next want is refused without being held", |p| {
            p.el.iter().any(|(n, v)| {
                n == "peer://read_reply"
                    && v["reply"]["req"] == "r3"
                    && v["reply"]["refused"] == "no_grant"
            })
        });
        assert!(!p
            .eh
            .iter()
            .any(|(n, v)| n == "devices://read_held" && v["want"]["req"] == "r3"));
    }

    #[test]
    fn consent_is_checked_again_when_the_answer_is_built_and_ends_with_the_link() {
        let net = MemNetwork::default();
        let mut p = paired(&net, None);
        let laptop = p.laptop.key();
        let want = ReadWant::Brain {
            req: "r5".into(),
            query: "deploys".into(),
            limit: 4,
        };
        p.home
            .remote_access_set(&laptop, ReadScope::Brain, true, p.now);
        assert!(p.home.read_may_answer(&laptop, &want));
        // Never lands after the want was routed (and with the clock stepped back): the answer is not built.
        p.home
            .remote_access_set(&laptop, ReadScope::Brain, false, p.now - 60_000);
        assert!(
            !p.home.read_may_answer(&laptop, &want),
            "a later Never wins whatever the clock says"
        );
        p.home
            .remote_access_set(&laptop, ReadScope::Brain, true, p.now);
        assert!(p.home.read_may_answer(&laptop, &want));

        // A held read nobody answered lapses after a day; Allow once on it answers nothing.
        p.home.device_read_want(
            &p.chat(),
            ReadWant::SessionSearch {
                req: "old".into(),
                query: "q".into(),
                limit: 1,
            },
            p.now,
        );
        assert_eq!(p.home.reads_held(p.now).len(), 1);
        let later = p.now + HELD_READ_TTL_MS;
        assert!(p.home.reads_held(later).is_empty());
        p.home.remote_read_once("old", later);
        assert!(p.home.dev.read_once.is_empty(), "a lapsed ask is not a yes");

        // Unlinking drops every grant and held read: pairing the same computer again asks again.
        p.home.device_read_want(
            &p.chat(),
            ReadWant::SessionSearch {
                req: "r6".into(),
                query: "q".into(),
                limit: 1,
            },
            p.now,
        );
        p.home.unlink(&laptop.to_hex(), p.now).unwrap();
        assert!(p.home.dev.read_grants.is_empty() && p.home.dev.read_held.is_empty());
        assert!(!p.home.read_may_answer(&laptop, &want));
    }

    #[test]
    fn a_read_reply_counts_only_from_the_computer_asked() {
        let net = MemNetwork::default();
        let mut p = paired(&net, None);
        let laptop = p.laptop.key();
        let someone_else = seq_peer::id::Identity::from_seed(&[42; 32]).key();
        let want = ReadWant::Brain {
            req: "rx".into(),
            query: "q".into(),
            limit: 1,
        };
        p.laptop
            .dev
            .read_pending
            .insert("rx".into(), (someone_else, want));
        p.home.send_read_reply(
            &p.chat(),
            &laptop,
            ReadReply::refused("rx", ReadRefused::NoGrant),
            p.now,
        );
        p.run(4);
        assert!(
            p.laptop.read_reply("rx").is_none(),
            "home answered a read it was never asked"
        );
        assert!(p.laptop.dev.read_pending.contains_key("rx"));
    }

    #[test]
    fn a_read_want_from_a_computer_out_of_the_circle_dies() {
        let net = MemNetwork::default();
        let mut p = paired(&net, None);
        let laptop = p.laptop.key();
        p.home
            .remote_access_set(&laptop, ReadScope::Brain, true, p.now);
        p.home.unlink(&laptop.to_hex(), p.now).unwrap_or(false);
        p.home.device_read_want(
            &p.chat(),
            ReadWant::Brain {
                req: "r5".into(),
                query: "q".into(),
                limit: 1,
            },
            p.now,
        );
        assert!(!p.eh.iter().any(|(n, _)| n == "peer://read_want"));
        assert!(p.home.remote_access(&laptop).2.is_empty());
    }

    /// A queued ask sends nothing beside its prompt (the mode and place ride in the signed envelope; there is no side
    /// frame to send again), so it never names a pump deadline: the pump does not wake for it, sendable or not.
    /// (Contract change: the device-mode retry this replaced woke the pump every 5 s per queued ask.)
    #[test]
    fn device_next_deadline_names_nothing_for_a_queued_ask() {
        let net = MemNetwork::new();
        let mut p = asked(&net, None);
        let now = p.now;
        let held_end = p.laptop.dev.held[0].at + seq_peer::codes::DEVICE_TTL_MS;
        let chat = p.chat();
        for id in ["not a frame id", "m1"] {
            p.laptop.dev.device_asks.push(DeviceAskRecord {
                id: id.into(),
                run: "r1".into(),
                recipient_key: p.home.key().to_hex(),
                recipient_name: "Home PC".into(),
                project: None,
                chat_id: chat.clone(),
                sequence: 1,
                thread_id: None,
                task_id: None,
                created_at: now - 10_000,
                status: DeviceAskStatus::Queued,
                note: None,
                mode: Mode::Ask,
                model: None,
                effort: None,
                place: Default::default(),
            });
        }
        assert_eq!(p.laptop.device_next_deadline(now), Some(held_end));
    }

    /// The pump's device deadline covers what only a later pass ends: a held pairing confirm, an asked
    /// pairing's wait, a parted computer's grace and a terminal receipt still owed (a queued ask adds none). Before `device_next_deadline` none of these woke the pump (review MUST5).
    #[test]
    fn device_next_deadline_covers_held_asked_parted_and_terminal() {
        let net = MemNetwork::new();
        let mut p = asked(&net, None);
        let now = p.now;

        // The laptop's held pairing confirm ends at its device code's life.
        assert!(
            !p.laptop.dev.held.is_empty(),
            "asked() holds the laptop's yes"
        );
        let held_end = p.laptop.dev.held[0].at + seq_peer::codes::DEVICE_TTL_MS;
        assert_eq!(p.laptop.device_next_deadline(now), Some(held_end));

        // Home's yes still waits on the laptop's own: the asked entry's `until` is the deadline.
        assert!(
            !p.home.dev.asked.is_empty(),
            "home waits on the laptop's yes"
        );
        let asked_end = p.home.dev.asked.iter().map(|(_, u, _)| *u).min().unwrap();
        assert_eq!(p.home.device_next_deadline(now), Some(asked_end));

        // A parted computer stays reachable until its grace ends.
        p.laptop.dev.parted.push((p.home.key(), now + 7_000));
        assert_eq!(p.laptop.device_next_deadline(now), Some(now + 7_000));

        // A queued ask to a linked, online computer sends nothing beside its prompt, so it adds no deadline (contract
        // change: no device-mode retry; the mode and place ride in the prompt's signed envelope).
        let home = p.home.key().to_hex();
        p.laptop.confirm_pairing(&home, true, now).unwrap();
        assert!(p.laptop.social.device_ask_sendable(&p.home.key(), "m1"));
        let before = p.laptop.device_next_deadline(now);
        let chat = p.chat();
        p.laptop.dev.device_asks.push(DeviceAskRecord {
            id: "m1".into(),
            run: "r1".into(),
            recipient_key: p.home.key().to_hex(),
            recipient_name: "Home PC".into(),
            project: None,
            chat_id: chat.clone(),
            sequence: 1,
            thread_id: None,
            task_id: None,
            created_at: now,
            status: DeviceAskStatus::Queued,
            note: None,
            mode: Mode::Ask,
            model: None,
            effort: None,
            place: Default::default(),
        });
        assert_eq!(p.laptop.device_next_deadline(now), before);

        // A terminal receipt still owed wakes at its retry instant.
        p.laptop.dev.runs.insert(
            (chat, "r1".into()),
            DeviceRun {
                key: p.home.key(),
                message_id: "m1".into(),
                thread: None,
                task: None,
                text: String::new(),
                phase: DeviceRunPhase::Terminal {
                    outcome: PeerOutcome {
                        kind: PeerOutcomeKind::Finished,
                        reason: None,
                    },
                    text: String::new(),
                    authoritative: true,
                    retry_at: std::time::Instant::now() + std::time::Duration::from_millis(500),
                    retry_count: 0,
                },
                questions: Vec::new(),
            },
        );
        let d = p.laptop.device_next_deadline(now).unwrap();
        assert!(
            d > now && d <= now + 600,
            "the terminal retry deadline is ~now+500ms, got {d}"
        );
    }

    fn pilot_prompt_for(
        chat: &str,
        message_id: &str,
        from_key: KeyId,
        envelope: Option<seq_peer::SignedPilotEnvelope>,
    ) -> seq_peer::prompt::PeerPrompt {
        seq_peer::prompt::PeerPrompt {
            chat_id: chat.into(),
            message_id: message_id.into(),
            agent: "claude".into(),
            from: "bo".into(),
            from_name: "Bo".into(),
            from_key,
            billed_to: "rae".into(),
            text: "check the build".into(),
            hops: 0,
            own: false,
            chain: vec!["bo".into()],
            origin_unknown: false,
            root_run: String::new(),
            settings: seq_peer::prompt::RunSettings {
                mode: Mode::Auto,
                model: None,
                effort: None,
            },
            pilot_envelope: envelope,
        }
    }

    fn sample_pilot_envelope(
        chat: &str,
        message_id: &str,
        target_key: KeyId,
        pilot_id: Option<String>,
    ) -> seq_peer::PilotEnvelope {
        seq_peer::PilotEnvelope {
            chat_id: chat.into(),
            message_id: message_id.into(),
            target_key,
            route: seq_peer::PilotRoute::Pilot,
            pilot_id,
            name: "Scout".into(),
            instructions: "Check tests first.".into(),
            provider: "claude".into(),
            model: "claude-sonnet-4-6".into(),
            effort: Some("high".into()),
            mode: Mode::Ask,
            allowed_tools: None,
            skills: vec![],
            memory_slice: vec![],
            origin_thread: None,
            origin_thread_uid: None,
            origin_title: None,
            work_folder: None,
            work_repo: None,
        }
    }

    /// Fail-closed shell gate: a tampered signature or modified body on `SignedPilotEnvelope` is refused by
    /// `device_place` and dropped by `queue_runs` (one path for host and member) — never queued to run.
    #[test]
    fn signed_pilot_envelope_tampered_sig_never_runs() {
        let mut p = paired(&MemNetwork::new(), Some(Mode::Auto));
        let chat = p.chat();
        let (lk, hk) = (p.laptop.key(), p.home.key());
        let pilot_id =
            sequence_core::ids::deterministic_v7(1_700_000_000_000, "pilot", "scout").to_string();
        let env = sample_pilot_envelope(&chat, "m-tamper", hk, Some(pilot_id.clone()));
        let valid = seq_peer::SignedPilotEnvelope::seal(p.laptop.identity(), &env).unwrap();

        // Tampered signature hex byte.
        let mut bad_sig = valid.clone();
        let flipped = if bad_sig.sig.starts_with('0') {
            '1'
        } else {
            '0'
        };
        bad_sig.sig.replace_range(0..1, &flipped.to_string());
        let mut prompt = pilot_prompt_for(&chat, "m-tamper", lk, Some(bad_sig));
        assert!(
            p.home.device_place(&mut prompt).is_none(),
            "tampered signature must fail device_place"
        );
        p.home.queue_runs(vec![prompt.clone()]);
        p.home.queue_runs(vec![prompt]);
        assert!(
            p.home.take_runs().is_empty(),
            "tampered signature must never queue a run"
        );

        // Tampered body with original signature.
        let mut bad_body = valid.clone();
        bad_body.body = bad_body.body.replace("\"ask\"", "\"skip\"");
        assert_ne!(bad_body.body, valid.body, "control: body was mutated");
        let mut prompt = pilot_prompt_for(&chat, "m-tamper", lk, Some(bad_body));
        assert!(
            p.home.device_place(&mut prompt).is_none(),
            "tampered body must fail device_place"
        );
        p.home.queue_runs(vec![prompt.clone()]);
        p.home.queue_runs(vec![prompt]);
        assert!(
            p.home.take_runs().is_empty(),
            "tampered body must never queue a run"
        );

        // Control: the untampered signed envelope passes and reaches runner::plan with pilot_id.
        let prompt = pilot_prompt_for(&chat, "m-tamper", lk, Some(valid));
        p.home.queue_runs(vec![prompt]);
        let runs = p.home.take_runs();
        assert_eq!(runs.len(), 1, "control: valid signed envelope queues a run");
        let plan = super::super::runner::plan(&runs[0], None).unwrap();
        assert_eq!(plan.teammate.as_deref(), Some(pilot_id.as_str()));
        assert_eq!(plan.mode, Mode::Ask);
    }

    /// Fail-closed shell gate: a validly signed `SignedPilotEnvelope` addressed to another computer (`target_key`)
    /// is refused by `device_place` and dropped by `queue_runs` (one path for host and member) — never queued to run.
    #[test]
    fn signed_pilot_envelope_cross_target_never_runs() {
        let mut p = paired(&MemNetwork::new(), Some(Mode::Auto));
        let chat = p.chat();
        let (lk, hk) = (p.laptop.key(), p.home.key());
        let other = seq_peer::id::Identity::from_seed(&[77; 32]).key();
        assert_ne!(other, hk);
        let pilot_id =
            sequence_core::ids::deterministic_v7(1_700_000_000_000, "pilot", "cross").to_string();

        let wrong_target = sample_pilot_envelope(&chat, "m-cross", other, Some(pilot_id.clone()));
        let signed =
            seq_peer::SignedPilotEnvelope::seal(p.laptop.identity(), &wrong_target).unwrap();
        let mut prompt = pilot_prompt_for(&chat, "m-cross", lk, Some(signed));
        assert!(
            p.home.device_place(&mut prompt).is_none(),
            "envelope targeted at another machine must fail device_place"
        );
        p.home.queue_runs(vec![prompt.clone()]);
        p.home.queue_runs(vec![prompt]);
        assert!(
            p.home.take_runs().is_empty(),
            "cross-target envelope must never queue a run"
        );

        // Control: sealing the same envelope for `home` passes.
        let right_target = sample_pilot_envelope(&chat, "m-cross", hk, Some(pilot_id));
        let signed =
            seq_peer::SignedPilotEnvelope::seal(p.laptop.identity(), &right_target).unwrap();
        p.home
            .queue_runs(vec![pilot_prompt_for(&chat, "m-cross", lk, Some(signed))]);
        assert_eq!(p.home.take_runs().len(), 1, "control: right target queues");
    }

    /// Fail-closed shell gate: a `PilotRoute::Pilot` envelope whose `pilot_id` is stripped (`None`) or not a canonical
    /// UUIDv7 is refused even with a valid ed25519 signature — both on the receiver (`device_place` / `queue_runs`)
    /// and on the sender (`device_ask_routed`).
    #[test]
    fn signed_pilot_envelope_stripped_pilot_id_never_runs() {
        let mut p = paired(&MemNetwork::new(), Some(Mode::Auto));
        let chat = p.chat();
        let (lk, hk) = (p.laptop.key(), p.home.key());

        // Stripped pilot_id (`None`) on Pilot route, validly signed over the raw JSON body.
        let stripped = sample_pilot_envelope(&chat, "m-strip", hk, None);
        let body = serde_json::to_string(&stripped).unwrap();
        let signed = seq_peer::SignedPilotEnvelope::sign_body(p.laptop.identity(), body).unwrap();
        let mut prompt = pilot_prompt_for(&chat, "m-strip", lk, Some(signed));
        assert!(
            p.home.device_place(&mut prompt).is_none(),
            "Pilot route with stripped pilot_id must fail device_place"
        );
        p.home.queue_runs(vec![prompt.clone()]);
        p.home.queue_runs(vec![prompt]);
        assert!(
            p.home.take_runs().is_empty(),
            "stripped pilot_id must never queue a run"
        );

        // Non-UUIDv7 pilot_id on Pilot route, validly signed over the raw JSON body.
        let legacy = sample_pilot_envelope(&chat, "m-slug", hk, Some("scout-slug".into()));
        let body = serde_json::to_string(&legacy).unwrap();
        let signed = seq_peer::SignedPilotEnvelope::sign_body(p.laptop.identity(), body).unwrap();
        let mut prompt = pilot_prompt_for(&chat, "m-slug", lk, Some(signed));
        assert!(
            p.home.device_place(&mut prompt).is_none(),
            "Pilot route with non-UUIDv7 pilot_id must fail device_place"
        );
        p.home.queue_runs(vec![prompt.clone()]);
        p.home.queue_runs(vec![prompt]);
        assert!(
            p.home.take_runs().is_empty(),
            "non-UUIDv7 pilot_id must never queue a run"
        );

        // Sender-side refusal: `device_ask_routed` rejects a Pilot with an empty/stripped id before sending.
        let bad_pilot = DevicePilot {
            id: String::new(),
            name: "Scout".into(),
            instructions: "Check tests first.".into(),
            skills: vec![],
            allowed_tools: None,
            ..Default::default()
        };
        let err = p.laptop.device_ask_routed(
            &hk.to_hex(),
            "claude",
            "check the build",
            Mode::Ask,
            None,
            None,
            None,
            DevicePlace::default(),
            DeviceTarget::Pilot(&bad_pilot, None),
            p.now,
        );
        assert!(err.is_err(), "sender must refuse a stripped pilot_id");
        for _ in 0..30 {
            p.now += 20;
            p.laptop.pump(p.now).unwrap();
            p.home.pump(p.now).unwrap();
        }
        assert!(
            p.home.take_runs().is_empty(),
            "refused ask never reaches the runner"
        );

        // Control: a canonical UUIDv7 pilot_id on Pilot route passes end-to-end.
        let pilot_id =
            sequence_core::ids::deterministic_v7(1_700_000_000_000, "pilot", "valid").to_string();
        let good = sample_pilot_envelope(&chat, "m-good", hk, Some(pilot_id.clone()));
        let signed = seq_peer::SignedPilotEnvelope::seal(p.laptop.identity(), &good).unwrap();
        p.home
            .queue_runs(vec![pilot_prompt_for(&chat, "m-good", lk, Some(signed))]);
        let runs = p.home.take_runs();
        assert_eq!(runs.len(), 1, "control: valid UUIDv7 pilot_id queues");
        assert_eq!(
            runs[0]
                .envelope
                .as_ref()
                .and_then(|e| e.pilot_id.as_deref()),
            Some(pilot_id.as_str())
        );
    }

    /// `queue_runs` is one path for the host and a member (`RemotePilot`): which session a prompt's chat lives in
    /// decides the roster and the card it opens, never a flag the caller carries. A run saved before the chat moved
    /// (or a caller that names the wrong side) still runs, on whichever side holds the chat now.
    #[test]
    fn queue_runs_host_and_member_run_through_one_path() {
        let mut p = paired(&MemNetwork::new(), Some(Mode::Auto));
        let chat = p.chat();
        let (lk, hk) = (p.laptop.key(), p.home.key());
        assert!(p.home.hosted(&chat).is_some(), "home hosts the link's chat");
        assert!(
            p.laptop.joined_session(&chat).is_some(),
            "the laptop is a member"
        );
        let pilot_id =
            sequence_core::ids::deterministic_v7(1_700_000_000_000, "pilot", "sym").to_string();

        // Laptop -> home (member asks the host): the host takes it on its own roster.
        let env = sample_pilot_envelope(&chat, "m-sym-1", hk, Some(pilot_id.clone()));
        let signed = seq_peer::SignedPilotEnvelope::seal(p.laptop.identity(), &env).unwrap();
        p.home
            .queue_runs(vec![pilot_prompt_for(&chat, "m-sym-1", lk, Some(signed))]);
        let runs = p.home.take_runs();
        assert_eq!(runs.len(), 1, "the host runs the member's ask");
        assert!(runs[0].hosted, "a run in a chat hosted here is the host's");
        assert_eq!(runs[0].provider, "claude");

        // Home -> laptop (host asks a member): the member takes it the same way, on its copy of the roster, in the
        // work folder its own person chose there.
        let laptop_dir = tempfile::tempdir().unwrap();
        p.laptop
            .choose_device_folder(laptop_dir.path().to_path_buf(), p.now)
            .unwrap();
        let env = sample_pilot_envelope(&chat, "m-sym-2", lk, Some(pilot_id.clone()));
        let signed = seq_peer::SignedPilotEnvelope::seal(p.home.identity(), &env).unwrap();
        p.laptop
            .queue_runs(vec![pilot_prompt_for(&chat, "m-sym-2", hk, Some(signed))]);
        let runs = p.laptop.take_runs();
        assert_eq!(runs.len(), 1, "the member runs the host's ask");
        assert!(
            !runs[0].hosted,
            "a run in a chat joined here is the member's"
        );
        assert_eq!(runs[0].provider, "claude");
        assert_eq!(
            runs[0]
                .envelope
                .as_ref()
                .and_then(|e| e.pilot_id.as_deref()),
            Some(pilot_id.as_str())
        );
    }

    /// Where an ask runs (its thread, title and folder) rides only in the signed envelope with its prompt. Two asks
    /// interleaved with side frames that arrive out of order (the old `DeviceAsk` place, sent after the prompt) never
    /// move a run: A's prompt arrives before any frame for it, and a stale frame naming another thread for B arrives
    /// before B's prompt. Each runs where its own envelope says.
    #[test]
    fn interleaved_asks_run_where_their_envelopes_say_never_where_a_side_frame_says() {
        let mut p = paired(&MemNetwork::new(), Some(Mode::Auto));
        let chat = p.chat();
        let (lk, hk) = (p.laptop.key(), p.home.key());
        let side = |p: &mut Pair, id: &str, thread: &str, title: &str| {
            let raw = serde_json::to_vec(&seq_peer::social::SocialFrame::DeviceAsk {
                message_id: id.into(),
                mode: Mode::Skip,
                model: Some("stale-model".into()),
                effort: None,
                place: DevicePlace {
                    thread: Some(thread.into()),
                    title: Some(title.into()),
                    folder: None,
                    repo: None,
                },
            })
            .unwrap();
            p.home.social.handle(lk, &raw, p.now);
            p.now += 20;
            p.home.pump(p.now).unwrap();
        };
        let ask = |p: &Pair, id: &str, thread: &str, title: &str| {
            let env = seq_peer::PilotEnvelope {
                route: seq_peer::PilotRoute::Machine,
                pilot_id: None,
                origin_thread_uid: Some(thread.into()),
                origin_title: Some(title.into()),
                ..sample_pilot_envelope(&chat, id, hk, None)
            };
            let signed = seq_peer::SignedPilotEnvelope::seal(p.laptop.identity(), &env).unwrap();
            pilot_prompt_for(&chat, id, lk, Some(signed))
        };
        // B's stale frame lands first, naming another thread; A's prompt arrives before any frame for A.
        side(&mut p, "m-race-b", "ab12-stale", "Stale");
        let a = ask(&p, "m-race-a", "ab12-ta", "Alpha");
        p.home.queue_runs(vec![a]);
        // A's own frame arrives late, after its run was queued; then B's prompt.
        side(&mut p, "m-race-a", "ab12-late", "Late");
        let b = ask(&p, "m-race-b", "ab12-tb", "Beta");
        p.home.queue_runs(vec![b]);
        let runs = p.home.take_runs();
        let at = |id: &str| {
            let r = (runs.iter().find(|r| r.prompt.message_id == id)).expect(id);
            (
                r.place.thread.clone(),
                r.place.title.clone(),
                r.prompt.settings.mode,
            )
        };
        assert_eq!(
            at("m-race-a"),
            (Some("ab12-ta".into()), Some("Alpha".into()), Mode::Ask),
            "A runs in its own thread though its prompt beat any frame"
        );
        assert_eq!(
            at("m-race-b"),
            (Some("ab12-tb".into()), Some("Beta".into()), Mode::Ask),
            "B runs where its envelope says, not where a stale frame said"
        );
    }

    /// A Pilot run queued on home from the laptop: its run id and the Pilot's id.
    fn queued_pilot_run(p: &mut Pair, msg: &str) -> (String, String) {
        let chat = p.chat();
        let (lk, hk) = (p.laptop.key(), p.home.key());
        let pilot_id =
            sequence_core::ids::deterministic_v7(1_700_000_000_000, "pilot", msg).to_string();
        let env = sample_pilot_envelope(&chat, msg, hk, Some(pilot_id.clone()));
        let signed = seq_peer::SignedPilotEnvelope::seal(p.laptop.identity(), &env).unwrap();
        p.home
            .queue_runs(vec![pilot_prompt_for(&chat, msg, lk, Some(signed))]);
        let runs = p.home.take_runs();
        assert_eq!(runs.len(), 1, "the Pilot run queued");
        (runs[0].run.clone(), pilot_id)
    }

    /// What the laptop last heard of home's live Pilot runs, as `(pilot, status)`.
    fn heard(p: &Pair) -> Vec<(String, seq_peer::RunPresenceStatus)> {
        let home = p.home.presence_device_id();
        (p.laptop.live_runs_of(&home).into_iter())
            .map(|r| (r.pilot_id, r.status))
            .collect()
    }

    /// A Pilot run's presence follows the run: working, needs you while an approval waits, working again once it is
    /// answered, then idle (or failed) once when it ends, and then it leaves the heartbeat. Before, every run said
    /// working forever and the list only grew.
    #[test]
    fn presence_follows_a_pilot_run_to_its_end_and_then_leaves() {
        use seq_peer::RunPresenceStatus as S;
        let mut p = paired(&MemNetwork::new(), Some(Mode::Auto));
        let chat = p.chat();
        let (run, pilot) = queued_pilot_run(&mut p, "m-pres-1");
        p.until("working is heard", |p| {
            heard(p) == vec![(pilot.clone(), S::Working)]
        });
        let ask = AgentEvent::Approval {
            id: "ap1".into(),
            label: "run the tests".into(),
            tool: "Bash".into(),
            input: Value::Null,
        };
        p.home.run_event(&chat, &run, ask, p.now);
        p.until("needs you is heard", |p| {
            heard(p) == vec![(pilot.clone(), S::NeedsYou)]
        });
        let answered = AgentEvent::ApprovalResolved {
            id: "ap1".into(),
            decision: sequence_core::approval::Decision::Allow,
        };
        p.home.run_event(&chat, &run, answered, p.now);
        p.until("working again", |p| {
            heard(p) == vec![(pilot.clone(), S::Working)]
        });
        p.home.run_done(&chat, &run, p.now);
        p.until("idle is heard once", |p| {
            heard(p) == vec![(pilot.clone(), S::Idle)]
        });
        p.until("then it leaves", |p| heard(p).is_empty());

        let (run, pilot) = queued_pilot_run(&mut p, "m-pres-2");
        p.until("the next run works", |p| {
            heard(p) == vec![(pilot.clone(), S::Working)]
        });
        p.home.fail_run(&chat, &run, "the agent stopped", p.now);
        p.until("failed is heard", |p| {
            heard(p) == vec![(pilot.clone(), S::Failed)]
        });
        p.until("and it leaves too", |p| heard(p).is_empty());
    }

    /// More finished runs than one heartbeat may carry never stop presence: what ended is told once and dropped.
    #[test]
    fn presence_keeps_going_past_the_heartbeats_cap_of_runs() {
        let mut p = paired(&MemNetwork::new(), Some(Mode::Auto));
        let chat = p.chat();
        for i in 0..=seq_peer::pilot::MAX_PRESENCE_ACTIVE_RUNS {
            let (run, _) = queued_pilot_run(&mut p, &format!("m-cap-{i}"));
            p.home.run_done(&chat, &run, p.now);
        }
        let (_, last) = queued_pilot_run(&mut p, "m-cap-last");
        p.until("the newest run is still heard", |p| {
            heard(p) == vec![(last.clone(), seq_peer::RunPresenceStatus::Working)]
        });
    }

    /// Presence is taken only from a linked computer, about itself: the heartbeat's `device_id` must be the sealed
    /// sender's own key. A linked computer cannot speak for another, and a key that is not linked is not heard.
    #[test]
    fn presence_is_heard_only_from_a_linked_computer_about_itself() {
        let net = MemNetwork::new();
        let mut p = paired(&net, Some(Mode::Auto));
        let mut eve = machine(&net, "Eve");
        let (hk, lk) = (p.home.key(), p.laptop.key());
        let beat = |device: &str, pilot: &str| -> Vec<u8> {
            seq_peer::PresenceEvent {
                device_id: device.into(),
                capabilities: vec![],
                active_runs: vec![seq_peer::LiveRunPresence {
                    pilot_id: pilot.into(),
                    room_id: "room".into(),
                    status: seq_peer::RunPresenceStatus::Working,
                    step: None,
                }],
            }
            .encode_wire()
            .unwrap()
        };
        let eve_hex = eve.presence_device_id();
        let pump_all = |p: &mut Pair, eve: &mut Machine| {
            for _ in 0..20 {
                p.run(1);
                eve.pump(p.now).unwrap();
            }
        };
        eve.go_online().unwrap();
        // The laptop speaks for Eve, and Eve (not linked) speaks for the laptop and for herself.
        p.laptop
            .send_presence_raw(hk, beat(&eve_hex, "spoofed-by-laptop"));
        eve.send_presence_raw(hk, beat(&lk.to_hex(), "spoofed-by-eve"));
        eve.send_presence_raw(hk, beat(&eve_hex, "eve-herself"));
        pump_all(&mut p, &mut eve);
        // Control: the laptop about itself is heard.
        p.laptop.send_presence_raw(hk, beat(&lk.to_hex(), "honest"));
        p.until("the laptop's own heartbeat is heard", |p| {
            p.home
                .live_runs_of(&lk.to_hex())
                .iter()
                .any(|r| r.pilot_id == "honest")
        });
        pump_all(&mut p, &mut eve);
        let laptop_runs = p.home.live_runs_of(&lk.to_hex());
        assert!(
            laptop_runs.iter().all(|r| r.pilot_id == "honest"),
            "Eve never writes the laptop's runs: {laptop_runs:?}"
        );
        assert!(
            p.home.live_runs_of(&eve_hex).is_empty(),
            "nobody writes Eve's: not the laptop, not an unlinked Eve"
        );
        // Unlinking forgets what the computer said.
        p.home.unlink(&lk.to_hex(), p.now).unwrap();
        assert!(p.home.live_runs_of(&lk.to_hex()).is_empty());
    }

    /// A heartbeat carries the computer's total memory beside what is free, so a linked computer can show how full it
    /// is. One from a computer that never sent its total reads 0 (unknown), never a guess.
    #[test]
    fn capability_tokens_carry_total_memory() {
        let caps = seq_clis::MachineCapabilities {
            ram_total_mb: 16_384,
            ..seq_clis::MachineCapabilities::from_parts(["claude"], [""; 0], ["/w/nova"], 6_144)
        };
        let tokens = capability_tokens(&caps);
        assert!(tokens.contains(&"ram:6144".to_string()), "{tokens:?}");
        assert!(
            tokens.contains(&"ram_total:16384".to_string()),
            "{tokens:?}"
        );
        let heard = capabilities_of_tokens(&tokens).unwrap();
        assert_eq!((heard.ram_free_mb, heard.ram_total_mb), (6_144, 16_384));
        let older = capabilities_of_tokens(&["os:linux".into(), "ram:2048".into()]).unwrap();
        assert_eq!((older.ram_free_mb, older.ram_total_mb), (2_048, 0));
    }

    /// A computer's heartbeat tells its linked computers what it can run (the agent CLIs it offers), so an ask for a
    /// provider it does not run is refused before anything is sent (`route_to_target`). Taken only from that
    /// computer about itself, and forgotten when the link ends.
    #[test]
    fn a_heartbeat_carries_what_the_computer_can_run() {
        let mut p = paired(&MemNetwork::new(), Some(Mode::Auto));
        let hk = p.home.key();
        p.home.set_device_agents(vec![(
            "claude".into(),
            "Claude Code".into(),
            "claude".into(),
        )]);
        p.until("the laptop knows what home runs", |p| {
            p.laptop.dev.peer_capabilities.contains_key(&hk)
        });
        let caps = p.laptop.dev.peer_capabilities[&hk].clone();
        assert!(caps.is_advertised());
        assert_eq!(caps.installed_providers, vec!["claude".to_string()]);
        assert_eq!(caps.os, std::env::consts::OS);
        assert_eq!(
            caps.ram_total_mb,
            seq_clis::capabilities::ram_total_mb(),
            "and how much memory it has"
        );
        assert!(route_to_target(&caps, "claude").is_ok());
        assert_eq!(
            route_to_target(&caps, "codex").unwrap_err(),
            AutoRouteError::NoCapableMachine {
                provider: "codex".into()
            }
        );
        // A computer that offers nothing says so: no provider runs there.
        p.home.set_device_agents(vec![]);
        p.until("the laptop hears home runs nothing now", |p| {
            p.laptop.dev.peer_capabilities[&hk]
                .installed_providers
                .is_empty()
        });
        p.laptop.unlink(&hk.to_hex(), p.now).unwrap();
        assert!(!p.laptop.dev.peer_capabilities.contains_key(&hk));
    }

    /// Auto-route picks among this computer and the linked computers that told what they run: only one that runs the
    /// provider, the less loaded first (a Pilot run working here counts), and none at all fails closed.
    #[test]
    fn auto_route_picks_from_what_the_computers_said_they_run() {
        let mut p = paired(&MemNetwork::new(), Some(Mode::Auto));
        let lk = p.laptop.key();
        let agent = |id: &str| (id.to_string(), id.to_string(), id.to_string());
        p.home.set_device_agents(vec![agent("claude")]);
        p.laptop
            .set_device_agents(vec![agent("claude"), agent("codex")]);
        p.until("home knows what the laptop runs", |p| {
            p.home.dev.peer_capabilities.contains_key(&lk)
        });
        let req = |provider: &str| AutoRouteRequest {
            provider: provider.into(),
            repo: None,
            min_ram_mb: None,
        };
        let codex = p.home.auto_route(&req("codex")).unwrap();
        assert_eq!(
            (codex.key.as_str(), codex.is_local),
            (lk.to_hex().as_str(), false)
        );
        assert_eq!(
            p.home.auto_route(&req("gemini")).unwrap_err(),
            AutoRouteError::NoCapableMachine {
                provider: "gemini".into()
            }
        );
        // A Pilot run working here makes this computer the more loaded one: claude goes to the laptop.
        queued_pilot_run(&mut p, "m-route-1");
        let claude = p.home.auto_route(&req("claude")).unwrap();
        assert_eq!(claude.key, lk.to_hex(), "{claude:?}");
        // Once the laptop's link ends, only this computer is left.
        p.home.unlink(&lk.to_hex(), p.now).unwrap();
        let alone = p.home.auto_route(&req("claude")).unwrap();
        assert!(alone.is_local, "{alone:?}");
        assert!(p.home.auto_route(&req("codex")).is_err());
    }

    /// Where a Pilot is working right now, on every computer: this one's own runs and what linked computers said.
    #[test]
    fn a_pilots_live_runs_are_listed_across_computers() {
        let mut p = paired(&MemNetwork::new(), Some(Mode::Auto));
        let (_, pilot) = queued_pilot_run(&mut p, "m-where-1");
        let home = p.home.presence_device_id();
        p.until("the laptop hears it", |p| {
            !p.laptop.live_runs_of(&home).is_empty()
        });
        let there = p.laptop.live_runs_of_pilot(&pilot);
        assert_eq!(there.len(), 1, "{there:?}");
        assert_eq!(there[0].0, home);
        assert_eq!(there[0].1.status, seq_peer::RunPresenceStatus::Working);
        let here = p.home.live_runs_of_pilot(&pilot);
        assert_eq!(here.len(), 1, "{here:?}");
        assert_eq!(here[0].0, home, "this computer's own run, under its own id");
        assert!(p
            .laptop
            .live_runs_of_pilot("0193a8b2-0000-7000-8000-00000000ffff")
            .is_empty());
    }

    #[test]
    fn ask_envelope_populates_bounded_memory_slice_and_origin_thread_round_trip() {
        let mut p = paired(&MemNetwork::new(), Some(Mode::Auto));
        let hk = p.home.key();
        let store = sequence_core::Store::memory_db().unwrap();
        let pilot_uid =
            sequence_core::ids::deterministic_v7(1_700_000_000_000, "pilot", "scout-mem")
                .to_string();
        let mut mate = sequence_core::teammates::validate(
            &sequence_core::teammates::Draft {
                name: "Scout".into(),
                role: "architecture".into(),
                color: "#0A84FF".into(),
                agent: "claude".into(),
                ..Default::default()
            },
            None,
            &[],
        )
        .unwrap();
        mate.pilot_uid = Some(pilot_uid.clone());
        mate.pilot.instructions = Some("Audit contract drift.".into());
        store.put_teammate(&mate).unwrap();
        store
            .mate_remember(
                &mate.id,
                sequence_core::matememory::GLOBAL,
                "Prefer concise file and line citations.",
                None,
            )
            .unwrap();
        let proj_scope = sequence_core::matememory::project_scope(Some("/work/nova")).unwrap();
        store
            .mate_remember(
                &mate.id,
                &proj_scope,
                "Check CORE-API.md before changing JSON shapes.",
                None,
            )
            .unwrap();

        let dp = DevicePilot::from_teammate_and_store(&store, &mate, Some("/work/nova"), Some(42));
        assert_eq!(dp.memory_slice.len(), 2);
        assert_eq!(dp.origin_thread, Some(42));

        let sent = p
            .laptop
            .device_ask_routed(
                &hk.to_hex(),
                "claude",
                "audit the latest diff",
                Mode::Auto,
                Some((42, "task-42".into())),
                Some("/work/nova".into()),
                None,
                DevicePlace::default(),
                DeviceTarget::Pilot(&dp, None),
                p.now,
            )
            .expect("device_ask_routed succeeds with populated memory_slice and origin_thread");
        assert_eq!(sent["status"], "queued");

        for _ in 0..40 {
            p.now += 20;
            p.laptop.pump(p.now).unwrap();
            p.home.pump(p.now).unwrap();
        }
        let runs = p.home.take_runs();
        assert_eq!(runs.len(), 1);
        let env = runs[0].envelope.as_ref().expect("verified PilotEnvelope");
        assert_eq!(env.pilot_id.as_deref(), Some(pilot_uid.as_str()));
        assert_eq!(env.origin_thread, Some(42));
        assert_eq!(env.memory_slice.len(), 2);
        assert!(env
            .memory_slice
            .iter()
            .any(|m| m.body.contains("Prefer concise file and line citations.")));
        assert!(env
            .memory_slice
            .iter()
            .any(|m| m.body.contains("Check CORE-API.md")));
    }

    #[test]
    fn auto_route_selects_by_provider_repo_slots_ram_and_refuses_missing_cli() {
        let caps = |provs: &[&str], acp: &[&str], repos: &[&str], ram: u64| {
            seq_clis::MachineCapabilities::from_parts(
                provs.iter().copied(),
                acp.iter().copied(),
                repos.iter().copied(),
                ram,
            )
        };
        let mac = MachineCandidate {
            key: "local".into(),
            name: "MacBook".into(),
            is_local: true,
            online: true,
            capabilities: caps(&["claude"], &[], &["/Users/dev/other"], 8192),
            active_slots: 1,
        };
        let linux = MachineCandidate {
            key: "11".repeat(32),
            name: "linux-01".into(),
            is_local: false,
            online: true,
            capabilities: caps(&["claude", "codex"], &["gemini"], &["/work/nova"], 32768),
            active_slots: 0,
        };
        let offline_box = MachineCandidate {
            key: "22".repeat(32),
            name: "gpu-offline".into(),
            is_local: false,
            online: false,
            capabilities: caps(&["claude", "codex"], &[], &["/work/nova"], 65536),
            active_slots: 0,
        };

        // 1. Repo match + provider match picks linux-01 over local MacBook and ignores offline box.
        let choice = select_target_machine(
            &AutoRouteRequest {
                provider: "claude".into(),
                repo: Some("/work/nova".into()),
                min_ram_mb: None,
            },
            &[mac.clone(), linux.clone(), offline_box.clone()],
        )
        .unwrap();
        assert_eq!(choice.name, "linux-01");
        assert!(choice.repo_matched);

        // 2. ACP agent match works too.
        let acp_choice = select_target_machine(
            &AutoRouteRequest {
                provider: "gemini".into(),
                repo: None,
                min_ram_mb: None,
            },
            &[mac.clone(), linux.clone()],
        )
        .unwrap();
        assert_eq!(acp_choice.name, "linux-01");

        // 3. Slot load and RAM tie-breaking (fewer active_slots wins; on equal slots, higher RAM wins;
        //    on equal RAM and slots, local wins).
        let busy_high_ram = MachineCandidate {
            key: "33".repeat(32),
            name: "busy-big".into(),
            is_local: false,
            online: true,
            capabilities: caps(&["claude"], &[], &["/work/nova"], 65536),
            active_slots: 2,
        };
        let idle_low_ram = MachineCandidate {
            key: "44".repeat(32),
            name: "idle-small".into(),
            is_local: false,
            online: true,
            capabilities: caps(&["claude"], &[], &["/work/nova"], 4096),
            active_slots: 0,
        };
        let slot_win = select_target_machine(
            &AutoRouteRequest {
                provider: "claude".into(),
                repo: Some("/work/nova".into()),
                min_ram_mb: None,
            },
            &[busy_high_ram, idle_low_ram.clone()],
        )
        .unwrap();
        assert_eq!(slot_win.name, "idle-small");

        let local_tie = MachineCandidate {
            key: "local".into(),
            name: "This Mac".into(),
            is_local: true,
            online: true,
            capabilities: caps(&["claude"], &[], &["/work/nova"], 4096),
            active_slots: 0,
        };
        let tie_win = select_target_machine(
            &AutoRouteRequest {
                provider: "claude".into(),
                repo: Some("/work/nova".into()),
                min_ram_mb: None,
            },
            &[idle_low_ram, local_tie],
        )
        .unwrap();
        assert!(tie_win.is_local);

        // 4. Fail closed if no online machine has the required CLI.
        let err = select_target_machine(
            &AutoRouteRequest {
                provider: "opencode".into(),
                repo: Some("/work/nova".into()),
                min_ram_mb: None,
            },
            &[mac, linux, offline_box],
        )
        .unwrap_err();
        assert_eq!(
            err,
            AutoRouteError::NoCapableMachine {
                provider: "opencode".into()
            }
        );
    }

    #[test]
    fn sending_work_is_refused_when_capabilities_lack_the_provider_or_are_unknown() {
        let codex = seq_clis::MachineCapabilities::from_parts(
            ["codex"],
            std::iter::empty::<&str>(),
            ["/work/nova"],
            2048,
        );
        assert_eq!(
            route_to_target(&codex, "claude").unwrap_err(),
            AutoRouteError::NoCapableMachine {
                provider: "claude".into()
            }
        );
        assert_eq!(
            route_to_target(&seq_clis::MachineCapabilities::unknown(), "claude").unwrap_err(),
            AutoRouteError::UnknownCapabilities {
                provider: "claude".into()
            }
        );
        assert!(route_to_target(&codex, "codex").is_ok());
        let only_unknown = MachineCandidate {
            key: "local".into(),
            name: "This Mac".into(),
            is_local: true,
            online: true,
            capabilities: seq_clis::MachineCapabilities::unknown(),
            active_slots: 0,
        };
        assert_eq!(
            select_target_machine(
                &AutoRouteRequest {
                    provider: "claude".into(),
                    repo: None,
                    min_ram_mb: None,
                },
                &[only_unknown],
            )
            .unwrap_err(),
            AutoRouteError::NoCapableMachine {
                provider: "claude".into()
            }
        );

        let mut p = paired(&MemNetwork::new(), None);
        let lk = p.laptop.key().to_hex();
        p.until("the link's chat is up", |p| {
            p.home.hosted(&p.chat()).is_some()
        });
        p.home
            .set_peer_capabilities(
                &lk,
                seq_clis::MachineCapabilities::from_parts(
                    ["codex"],
                    std::iter::empty::<&str>(),
                    std::iter::empty::<&str>(),
                    2048,
                ),
            )
            .unwrap();
        let missing = p
            .home
            .device_ask(&lk, "claude", "hi", Mode::Auto, None, None, p.now)
            .unwrap_err();
        assert!(
            missing.contains("claude"),
            "a target without the provider must refuse: {missing}"
        );
        p.home
            .set_peer_capabilities(&lk, seq_clis::MachineCapabilities::unknown())
            .unwrap();
        let unknown = p
            .home
            .device_ask(&lk, "claude", "hi", Mode::Auto, None, None, p.now)
            .unwrap_err();
        assert!(
            unknown.contains("unknown"),
            "unknown capabilities must refuse: {unknown}"
        );
        p.run(4);
        assert!(
            p.laptop.take_runs().is_empty(),
            "a refused ask must not start a run"
        );
    }
}
