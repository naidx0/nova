//! The wire: a signed envelope around one frame.
//!
//! The signature covers the exact bytes of `body` (the JSON of [`Payload`]) behind a domain string, so nothing is
//! re-serialized before verification and no canonical JSON is needed: verify the bytes, then parse them.
//!
//! Frames are either *sequenced* (per-sender `seq` 1, 2, 3, ...: the host applies them in order, once, and answers
//! each with a [`Receipt`]) or *unsequenced* (`seq` 0: each kind is idempotent on its own, see [`Frame::sequenced`]).
use crate::blob::{BlobChunk, BlobMeta, BlobWant};
use crate::history::HistoryItem;
use crate::id::{hex, unhex, verify, Identity, KeyId};
use crate::prompt::RunSettings;
use crate::read::{ReadReply, ReadWant};
use crate::roster::{Denied, MemberOp, Roster};
use crate::stream::{StreamBatch, StreamCursor, StreamSnapshot};
use crate::workspace::WorkspaceStatus;
use sequence_core::group::{Envelope, EnvelopeBody, MemberKind};
use serde::{Deserialize, Serialize};
use serde_json::Value;

pub const WIRE_V: u32 = 1;
/// Largest envelope accepted from a transport.
pub const MAX_ENVELOPE_BYTES: usize = 1024 * 1024;
/// Largest body a member may author. A host [`Frame::Log`] wraps one such envelope, so it gets the full size.
pub const MAX_AUTHORED_BYTES: usize = 384 * 1024;
/// Longest chat text.
pub const MAX_TEXT_BYTES: usize = 64 * 1024;
/// Bounds for a [`TeamNote`]: a brain entry is a short note, not a document.
pub const TEAM_UID_MAX: usize = 96;
pub const TEAM_TOPIC_MAX: usize = 200;
pub const TEAM_TEXT_MAX: usize = 4096;
/// Bounds for a [`DocUpdate`]: one edit's Yrs update, base64, well under [`MAX_AUTHORED_BYTES`].
pub const DOC_UID_MAX: usize = 96;
pub const DOC_TITLE_MAX: usize = 200;
pub const DOC_UPDATE_MAX: usize = 96 * 1024;
/// Bounds for a [`RunReceipt`]: a run id, and a receipt's JSON (tool names, counts, the files it wrote).
pub const RUN_ID_MAX: usize = 128;
pub const RUN_RECEIPT_MAX: usize = 16 * 1024;
/// Most people a side thread names besides its author (a small group of at most eight).
pub const MAX_THREAD_PEOPLE: usize = 7;
/// Longest note on an approval's thread ("why I need this"): a few sentences, never a file.
pub const MAX_APPROVAL_NOTE_BYTES: usize = 2 * 1024;
/// Most files one places frame may name (ticket 466).
pub const MAX_PLACES_FILES: usize = 64;
/// Longest path byte length in a places frame.
pub const MAX_PLACES_PATH_BYTES: usize = 512;
const DOMAIN: &[u8] = b"seq-peer/v1/envelope\n";

/// Unicode tag characters are invisible in most fonts and can smuggle text through peer-chat review.
pub fn has_unicode_tag_chars(text: &str) -> bool {
    text.chars()
        .any(|c| ('\u{E0000}'..='\u{E007F}').contains(&c))
}

/// One emoji for a reaction: short, no letters, digits, spaces or brackets and no tag characters (the same shape
/// a `[[react:..]]` marker takes in a direct chat).
pub fn valid_emoji(e: &str) -> bool {
    !e.is_empty()
        && e.len() <= 32
        && !has_unicode_tag_chars(e)
        && !e
            .chars()
            .any(|c| c.is_alphanumeric() || c.is_whitespace() || "[]".contains(c))
}

/// A repo on a places frame: empty, or a clean relative name. An absolute root is refused: it names the sender's
/// home folder and user (`C:/Users/<name>/...`) and means nothing on another machine.
pub fn valid_places_repo(repo: &str) -> bool {
    repo.is_empty() || (clean_place(repo) && !is_absolute_place(repo))
}

/// A touched file: relative, no `..` (including a padded, encoded or lookalike form), within the cap.
pub fn valid_places_path(path: &str) -> bool {
    !path.is_empty() && clean_place(path) && !is_absolute_place(path)
}

/// The places shape itself: no message text, a clean repo, and at most [`MAX_PLACES_FILES`] clean paths.
pub(crate) fn places_shape_ok(
    repo: &str,
    files: &[PlacedFile],
    text: &str,
    mentions: &[String],
) -> bool {
    text.is_empty()
        && mentions.is_empty()
        && valid_places_repo(repo)
        && files.len() <= MAX_PLACES_FILES
        && files.iter().all(|f| valid_places_path(&f.path))
}

/// Why: a leading space, a control byte, `%2e` or a lookalike dot must not hide `..` or an absolute path.
fn clean_place(path: &str) -> bool {
    path.len() <= MAX_PLACES_PATH_BYTES
        && path == path.trim()
        && !path.chars().any(|c| c.is_control())
        && !has_unicode_tag_chars(path)
        && !is_dotdot(path)
}

fn is_dotdot(path: &str) -> bool {
    if path.contains("..")
        || path
            .chars()
            .any(|c| matches!(c, '\u{2024}' | '\u{2025}' | '\u{ff0e}'))
    {
        return true;
    }
    let lower = path.to_ascii_lowercase();
    lower.contains("%2e") || lower.contains("%252e")
}

fn is_absolute_place(path: &str) -> bool {
    let b = path.as_bytes();
    if b.first().is_some_and(|c| *c == b'/' || *c == b'\\') {
        return true;
    }
    b.len() >= 2 && b[0].is_ascii_alphabetic() && b[1] == b':'
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SignedEnvelope {
    pub v: u32,
    /// Key id of the signer.
    pub key: KeyId,
    /// 128 hex characters: ed25519 over `DOMAIN || body`.
    pub sig: String,
    /// JSON of [`Payload`], exactly the signed bytes.
    pub body: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Payload {
    /// Chat (team) id. A frame for another chat is dropped.
    pub chat: String,
    /// Per-sender sequence; 0 for unsequenced frames.
    pub seq: u64,
    /// Unix milliseconds, sender's clock (display and freshness only, never ordering).
    pub sent_at: i64,
    pub frame: Frame,
}

/// An envelope whose signature checked out.
#[derive(Debug, Clone, PartialEq)]
pub struct Opened {
    pub key: KeyId,
    pub payload: Payload,
    pub raw: SignedEnvelope,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum WireError {
    TooLarge { len: usize, max: usize },
    Malformed(String),
    Version(u32),
    BadSignature,
}

impl std::fmt::Display for WireError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            WireError::TooLarge { len, max } => write!(f, "envelope of {len} B is over {max} B"),
            WireError::Malformed(e) => write!(f, "malformed envelope: {e}"),
            WireError::Version(v) => write!(f, "wire version {v} is not supported"),
            WireError::BadSignature => f.write_str("bad signature"),
        }
    }
}

fn signing_bytes(body: &str) -> Vec<u8> {
    [DOMAIN, body.as_bytes()].concat()
}

impl SignedEnvelope {
    pub fn seal(id: &Identity, p: &Payload) -> Result<SignedEnvelope, WireError> {
        let body = crate::json_to_string(p).map_err(|e| WireError::Malformed(e.to_string()))?;
        let max = if matches!(p.frame, Frame::Log { .. } | Frame::History { .. }) {
            MAX_ENVELOPE_BYTES - 1024
        } else {
            MAX_AUTHORED_BYTES
        };
        if body.len() > max {
            return Err(WireError::TooLarge {
                len: body.len(),
                max,
            });
        }
        let sig = id.sign(&signing_bytes(&body));
        Ok(SignedEnvelope {
            v: WIRE_V,
            key: id.key(),
            sig: hex(&sig),
            body,
        })
    }

    /// Sign `body` exactly as given (tools and tests: a body with fields this version does not know). The size cap
    /// for authored bodies applies.
    pub fn sign_body(id: &Identity, body: String) -> Result<SignedEnvelope, WireError> {
        if body.len() > MAX_AUTHORED_BYTES {
            return Err(WireError::TooLarge {
                len: body.len(),
                max: MAX_AUTHORED_BYTES,
            });
        }
        let sig = id.sign(&signing_bytes(&body));
        Ok(SignedEnvelope {
            v: WIRE_V,
            key: id.key(),
            sig: hex(&sig),
            body,
        })
    }

    pub fn to_bytes(&self) -> Vec<u8> {
        crate::json_to_vec(self).unwrap_or_default()
    }

    /// Size check, parse, version check, signature check, then parse the body. Fails closed on each.
    pub fn open(bytes: &[u8]) -> Result<Opened, WireError> {
        if bytes.len() > MAX_ENVELOPE_BYTES {
            return Err(WireError::TooLarge {
                len: bytes.len(),
                max: MAX_ENVELOPE_BYTES,
            });
        }
        let raw: SignedEnvelope =
            crate::json_from_slice(bytes).map_err(|e| WireError::Malformed(e.to_string()))?;
        raw.verify()
    }

    pub fn verify(self) -> Result<Opened, WireError> {
        if self.v != WIRE_V {
            return Err(WireError::Version(self.v));
        }
        let sig: [u8; 64] = unhex(&self.sig)
            .and_then(|v| v.try_into().ok())
            .ok_or(WireError::BadSignature)?;
        if !verify(&self.key, &signing_bytes(&self.body), &sig) {
            return Err(WireError::BadSignature);
        }
        let payload: Payload =
            crate::json_from_str(&self.body).map_err(|e| WireError::Malformed(e.to_string()))?;
        Ok(Opened {
            key: self.key,
            payload,
            raw: self,
        })
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PresenceState {
    Online,
    Away,
    Offline,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AgentDirectoryState {
    Busy,
    Idle,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AgentDirectoryEntry {
    pub member: String,
    pub name: String,
    pub project: String,
    pub branch: String,
    pub state: AgentDirectoryState,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub activity: Option<String>,
}

/// The id of the run a call's prompt starts: `<envelope id>-<agent>`, sanitized. A root call signs
/// this as its `root_run`, and every machine derives the same name — kept in step with the app's
/// run naming (`seq-shell`'s peer `run_id`).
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

/// The billing record of one call, signed inside the frame that makes it (ticket 367): ids only,
/// never chat text. `owner` and `account` are claims every machine recomputes from the signed
/// roster — a forged or missing field refuses the frame (`Refusal::BadAttribution` on a chat
/// frame, `Denied::BadAttribution` on a join). An old peer writes none and the frame is handled
/// exactly as before.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CallAttribution {
    /// The member that called: the envelope's `from` (a person; an agent for a delegated call).
    pub caller: String,
    /// The agent member called.
    pub agent: String,
    /// The person billed: recomputed from the roster, never trusted off the wire.
    pub owner: String,
    /// The called agent's account-scope pin, "" when it pins none.
    pub account: String,
    /// The chat the call is in (the envelope's `chat_id`).
    pub chat: String,
    /// The run at the root of this call's delegation chain, `""` when the call is the root. A
    /// person's call may name its own run ([`run_id`]); an agent's call names the root it answers.
    pub root_run: String,
}

/// Do a prompt's signed call records match what `roster` recomputes (ticket 367)? `calls` empty is
/// an old peer's frame and always passes. Otherwise `env` must be a prompt that mentions each
/// called agent exactly once, every field must equal the recompute, and a person's `root_run` must
/// be `""` (the call is the root) or the run it starts. An agent's call is never the root: it must
/// name one (443), checked by shape only — the signature, not the value, binds it.
pub fn calls_ok(
    roster: &Roster,
    env: &Envelope,
    msg: &MessageKind,
    calls: &[CallAttribution],
) -> bool {
    if calls.is_empty() {
        return true;
    }
    if msg != &MessageKind::Prompt {
        return false;
    }
    let EnvelopeBody::Text { mentions, .. } = &env.body else {
        return false;
    };
    let person_caller = roster.person(&env.from).is_some();
    let mut seen: Vec<&str> = vec![];
    for a in calls {
        let root_ok = if a.root_run.is_empty() {
            person_caller
        } else if person_caller {
            a.root_run == run_id(&env.id, &a.agent)
        } else {
            a.root_run.len() <= 128
                && a.root_run.bytes().all(|b| {
                    b.is_ascii_alphanumeric()
                        || matches!(b, b'-' | b'_' | b'/' | b'.' | b':' | b'@')
                })
        };
        let Some(expect) = roster.call_attribution(&a.agent, &env.from, &env.chat_id) else {
            return false;
        };
        let ok = root_ok
            && a.caller == env.from
            && a.chat == env.chat_id
            && a.owner == expect.owner
            && a.account == expect.account
            && mentions.contains(&a.agent)
            && !seen.contains(&a.agent.as_str());
        if !ok {
            return false;
        }
        seen.push(&a.agent);
    }
    // A prompt naming an agent it does not attribute is a call without a billing record: refused.
    !mentions.iter().any(|m| {
        roster
            .call_attribution(m, &env.from, &env.chat_id)
            .is_some()
            && !seen.contains(&m.as_str())
    })
}

/// A note (ticket 474): a person's own non-empty text, no mentions, to an agent of this chat that bills a person.
pub fn note_ok(roster: &Roster, author: &KeyId, env: &Envelope, to: &str) -> bool {
    let EnvelopeBody::Text { text, mentions } = &env.body else {
        return false;
    };
    roster
        .person_by_key(author)
        .is_some_and(|p| p.id == env.from)
        && roster
            .agent(to)
            .is_some_and(|a| a.kind == MemberKind::Agent)
        && roster.billing(to).person().is_some()
        && mentions.is_empty()
        && !text.trim().is_empty()
        && text.len() <= MAX_TEXT_BYTES
}

/// Who is here and what they are doing. `member` is a person or one of their agents.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Presence {
    pub member: String,
    pub state: PresenceState,
    /// One line: "editing src/app.rs", "idle". Never a full path.
    #[serde(default)]
    pub doing: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub agents: Vec<AgentDirectoryEntry>,
}

/// One team-memory note couriered by the chat's host (S10): `uid` dedupes a retried send, `by` the author the
/// signature must name, `topic` a short label, `text` the note itself.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TeamNote {
    pub uid: String,
    pub by: String,
    #[serde(default)]
    pub topic: String,
    pub text: String,
}

/// One edit of a shared doc (#1677), couriered through the host log like a [`TeamNote`]: a member who was away
/// replays the log and merges every update it missed (Yrs updates merge in any order, any repeat). `update` is the
/// Yrs v1 update in base64; `by` the author the signature must name.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DocUpdate {
    pub uid: String,
    pub by: String,
    #[serde(default)]
    pub title: String,
    pub update: String,
}

/// Where `member` is in shared doc `uid` right now: the cursor `at` and `len` characters selected from it, in the
/// text as the sender has it; `at: None` when they left the doc. Ephemeral: the host forwards it to whoever is
/// online and logs nothing, so a cursor never outlives the moment.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DocCursor {
    pub member: String,
    pub uid: String,
    #[serde(default)]
    pub at: Option<u32>,
    #[serde(default)]
    pub len: u32,
}

impl DocCursor {
    pub fn valid(&self) -> bool {
        !self.uid.is_empty()
            && self.uid.len() <= DOC_UID_MAX
            && !self.uid.chars().any(char::is_control)
    }
}

impl DocUpdate {
    /// Within the bounds and signed by `by`'s person.
    pub fn valid_from(&self, person: Option<&str>) -> bool {
        person == Some(self.by.as_str())
            && !self.uid.is_empty()
            && self.uid.len() <= DOC_UID_MAX
            && self.title.len() <= DOC_TITLE_MAX
            && !self.update.is_empty()
            && self.update.len() <= DOC_UPDATE_MAX
    }
}

/// What a run did, summed by the machine that ran it and posted when the run settles, ordered through the host log
/// like a [`TeamNote`]: the person who asked keeps it under the runner's signature. `by` is the person the agent
/// bills, whom the signature must name.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RunReceipt {
    pub run: String,
    pub agent: String,
    pub by: String,
    pub outcome: crate::stream::PeerOutcomeKind,
    pub receipt: sequence_core::receipt::Receipt,
}

impl RunReceipt {
    /// Within the bounds, signed by `by`'s person, for an agent `by` pays for.
    pub fn valid_from(&self, person: Option<&str>, roster: &Roster) -> bool {
        person == Some(self.by.as_str())
            && roster.billing(&self.agent).person() == Some(self.by.as_str())
            && !self.run.is_empty()
            && self.run.len() <= RUN_ID_MAX
            && crate::json_to_vec(&self.receipt).is_ok_and(|b| b.len() <= RUN_RECEIPT_MAX)
    }

    /// Its fingerprint, the sha256 of its bytes: the same receipt gives the same one on every machine.
    pub fn digest(&self) -> String {
        sequence_core::proof::sha256_hex(&crate::json_to_vec(self).unwrap_or_default())
    }
}

/// A tool call that waits for the person whose machine runs the agent. Display only for everyone else.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ApprovalNotice {
    pub id: String,
    /// The agent member asking.
    pub agent: String,
    pub run: String,
    pub label: String,
    #[serde(default)]
    pub tool: String,
    #[serde(default)]
    pub input: Value,
    /// The person who decides: the agent's billing owner, on their own machine.
    pub decider: String,
}

/// The decision, sent by the decider's machine as a record. No machine ever resolves a local approval from it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ApprovalRecord {
    pub id: String,
    pub agent: String,
    pub decision: sequence_core::approval::Decision,
    pub decider: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum HoldWhy {
    /// An unknown key asked to join; the owner or an admin decides.
    AwaitingAdmission,
    /// The message prompts an agent on this machine; its owner starts the run.
    AwaitingOwner,
    /// The app did not take the prompt (closed, busy). Kept until the owner retries.
    SinkUnavailable,
    /// A request to be let into the chat; its owner accepts or declines.
    AwaitingAccess,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "why", rename_all = "snake_case")]
pub enum Refusal {
    NotAMember,
    /// The roster said no.
    Denied {
        denied: Denied,
    },
    /// `from` names a member this key does not speak for.
    BadSender,
    /// The sender skipped sequence numbers: resend from `expected`.
    Gap {
        expected: u64,
    },
    TooLarge,
    ChatDeleted,
    /// Ownership moved; the chat now runs on `host`'s machine.
    HostMoved {
        host: KeyId,
    },
    /// Not something a member may send (a log entry, a join in a chat body).
    Unsupported,
    /// A blob that breaks a cap (size, type, quota) or does not match its hash.
    Blob {
        detail: String,
    },
    /// This machine's person has not acknowledged the risk notice ([`crate::consent`]); local only, never sent.
    NoConsent,
    /// The frame tried to set the permission mode, model or effort: those are the host's for its agents.
    HostSettings,
    /// The task board said no.
    Board {
        denied: crate::board::BoardDenied,
    },
    /// An agent prompt that names no agent of this chat.
    NoAgent,
    /// A side thread with nobody, too many people, an agent, an unknown member or the author in it.
    BadThread,
    /// A note on an approval that is not waiting in this chat (unknown, already answered, its run over), by an agent,
    /// empty, or past the approval's note limit.
    BadApproval,
    /// A reaction on an entry that is not a kept, readable chat message (gone, a member op, a skip, a note or
    /// another reaction), or an `emoji` that is not one.
    BadReaction,
    /// A places frame from a non-person, with message text, too many files, or a bad path (ticket 466).
    BadPlaces,
    /// A call's signed attribution that does not match what the roster recomputes: a forged or
    /// missing field, a record for an agent the prompt does not call, or one on a frame that is
    /// not a prompt (ticket 367).
    BadAttribution,
    /// A note that is not a person's own text to an agent of this chat (ticket 474).
    BadNote,
    /// The agent's machine keeps no more of this sender's waiting prompts and notes: stored in the chat,
    /// not kept for that agent's person. From the host's own routing, or as a second receipt when a member's machine
    /// says so. `agent` names the agent refused (an older host sends none). A second one leaves a message delivered,
    /// held or declined as it is: its sender's machine shows the refused agent on its own.
    HeldFull {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        agent: Option<String>,
    },
    /// A frame of a key let in again, dated at or before the latest frame it sent in an earlier membership: every machine
    /// that took that one would drop this one as a replay, so the host does not store it (ticket 731).
    Backdated,
    /// A frame dated more than [`crate::host::AHEAD_MS`] past the host's clock, by `ahead_ms`: final, so a frame signed
    /// after the sender's clock is set right goes through.
    ClockAhead {
        ahead_ms: u64,
    },
    /// A [`crate::pilot::SignedPilotEnvelope`] that failed signature, context, target, route, or field verification,
    /// or rode on a chat frame that is not a prompt.
    BadPilotEnvelope,
}

/// One file a places frame names: relative path, whether it was an edit, and its decay stamp.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PlacedFile {
    pub path: String,
    pub edit: bool,
    pub at: i64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "state", rename_all = "snake_case")]
pub enum ReceiptState {
    /// In the host's log and on its way to every member.
    Stored,
    /// Stored, and the prompt reached the mentioned agent on the host.
    Delivered,
    /// Stored, but nothing runs until the owner says so.
    Held { why: HoldWhy },
    /// Stored; the owner chose not to run the prompt.
    Declined,
    /// Not stored; final.
    Refused { refusal: Refusal },
    /// Rate limited: not stored, resend the same frame after `retry_after_ms`.
    Deferred { retry_after_ms: u64 },
}

impl ReceiptState {
    /// The sender can forget the frame (no resend will change the answer).
    pub fn is_final(&self) -> bool {
        !matches!(
            self,
            ReceiptState::Deferred { .. }
                | ReceiptState::Refused {
                    refusal: Refusal::Gap { .. }
                }
        )
    }
}

/// What a chat message is for. Signed by its author, so every machine reads the same.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum MessageKind {
    /// Plain talk in the chat. It never prompts an agent, whatever it mentions. The default, so a frame without a
    /// kind (an older or unknown client) runs nothing.
    #[default]
    Channel,
    /// Asks the @-mentioned agents; needs at least one agent of the chat.
    Prompt,
    /// A side thread inside this chat with a few people (the popup from clicking a person). Only they see it; no
    /// agent does. It passes through the host, where the chat runs.
    Thread { with: Vec<String> },
    /// A note on the thread under a tool call that waits for its decider: the
    /// person who asked says why it is needed, the owner and the others answer, before the decider decides. Bound to
    /// the approval `id` of run `run` (the run as the host streams it), at most [`MAX_APPROVAL_NOTE_BYTES`], from a
    /// person only. It never reaches an agent and never answers the approval: only the decider's own click does.
    Approval { run: String, id: String },
    /// `emoji` on (`on` true) or off (`on` false) the message at host log entry `target`: a reaction (ticket 218).
    /// It carries no text and no mentions, keeps its target's readers (one inside a side thread stays in it), is
    /// logged and replayed like a message and never reaches an agent. Wire: `{"type":"reaction","target":N,
    /// "emoji":"👍","on":true}` inside `Frame::Chat`; it surfaces as [`crate::member::MemberEvent::Message`] /
    /// [`crate::host::HostEvent::Message`] with this `kind`, and in history as [`crate::history::Past::Reaction`].
    /// An old peer, which does not know `reaction`, fails the body parse and drops the frame — it is never shown
    /// as a message. Senders: [`crate::member::MemberSession::send_reaction`],
    /// [`crate::host::HostSession::local_reaction`]. Refused with [`Refusal::BadReaction`].
    Reaction {
        target: u64,
        emoji: String,
        on: bool,
    },
    /// A person's note to `to`, an agent of this chat (ticket 474): held on that agent's machine, never run by itself.
    Note { to: String },
    /// A person's live session places: the repo and up to [`MAX_PLACES_FILES`] relative files with decay stamps
    /// (ticket 466). No message text. Logged and replayed like a reaction; never reaches an agent. Wire:
    /// `{"type":"places","repo":"…","files":[…]}`. An old peer that does not know `places` fails closed.
    /// Sender: [`crate::host::HostSession::local_places`]. Refused with [`Refusal::BadPlaces`].
    Places {
        repo: String,
        files: Vec<PlacedFile>,
    },
}

impl MessageKind {
    /// `Prompt` when `mentions` name an agent of the chat, else `Channel` (what a composer without an explicit
    /// choice sends).
    pub fn for_mentions(roster: Option<&Roster>, mentions: &[String]) -> MessageKind {
        match roster {
            Some(r) if mentions.iter().any(|m| r.agent(m).is_some()) => MessageKind::Prompt,
            _ => MessageKind::Channel,
        }
    }
}

/// The host's answer to one sequenced frame. A held message gets a second receipt when the owner releases it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Receipt {
    /// The sender's `seq` this answers.
    pub of: u64,
    pub state: ReceiptState,
    #[serde(default)]
    pub host_seq: Option<u64>,
}

// Integration (wave 23): the perms lane's `MessageKind::Approval` grew `Chat` past the lint's 200-byte gap to `ApprovalRequest`.
// A frame is built once per message and moved by value on the way to the socket; boxing `env` would touch every `Frame::Chat`
// site and the signed bytes do not change either way.
#[allow(clippy::large_enum_variant)]
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Frame {
    /// Member to host, first frame on every link. `resume_after` is the newest host log entry the member has;
    /// `next_seq` the member's oldest frame still waiting for a receipt (the host's cursor only moves forward).
    Hello {
        name: String,
        resume_after: u64,
        next_seq: u64,
        /// The invite secret, only when joining.
        #[serde(default)]
        invite: Option<String>,
        /// Member id the joiner asks for (lowercase name by default).
        #[serde(default)]
        person_id: Option<String>,
    },
    /// Host to member after a Hello: the roster as it stood after log entry `roster_at` (the member's resume
    /// point), the newest log entry, and the oldest one the host still keeps (entries before `log_from` are gone; a
    /// member that missed them is told so). The member applies the membership entries after `roster_at` itself.
    /// `board` is the task board as of `log_head`, for a machine that lacks entries that made it (just let in, or
    /// back past dropped ones): live state like the roster, so it goes out whatever the history setting.
    Welcome {
        roster: Roster,
        roster_at: u64,
        log_head: u64,
        log_from: u64,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        board: Option<crate::board::Board>,
    },
    /// One chat message. `hops` counts agent hand-offs (0 for a person's own message); `msg` says whether it is
    /// plain talk, an agent prompt or a side thread.
    Chat {
        env: Envelope,
        #[serde(default)]
        hops: u8,
        #[serde(default)]
        msg: MessageKind,
        /// Never honoured: a member's frame that carries it is refused (`Refusal::HostSettings`). Agents run with
        /// the settings of the person whose machine runs them.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        run: Option<RunSettings>,
        /// For an agent's reply: every person whose prompt led to the prompt it answers (security review of ux-w17,
        /// H1). Each machine it prompts caps the run's mode with each of them; an agent's reply without it runs at
        /// `ask` on someone else's machine. Empty for a person's own message.
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        chain: Vec<String>,
        /// One entry per agent a prompt calls (ticket 367): the signed billing record, recomputed by
        /// every machine. Empty for anything but a prompt, and for a prompt from an old peer.
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        attribution: Vec<CallAttribution>,
        /// Atomic signed Pilot/Machine run envelope (device-circle chats only; refused elsewhere).
        #[serde(default, skip_serializing_if = "Option::is_none")]
        pilot_envelope: Option<crate::pilot::SignedPilotEnvelope>,
    },
    /// A membership request; the host applies it to the roster and logs it.
    MemberOp {
        op: MemberOp,
    },
    /// A note for the chat's shared brain (MEMORY-SYNC S10): couriered through the host log so every
    /// machine materializes the same entries in host order. `note.by` must be the signer's person.
    TeamNote {
        note: TeamNote,
    },
    /// A shared doc's edit (#1677), ordered through the host log like a team note.
    DocUpdate {
        doc: DocUpdate,
    },
    /// What a run did, posted by the machine that ran it and ordered through the host log like a team note.
    RunReceipt {
        receipt: RunReceipt,
    },
    /// A change to the chat's task board ([`crate::board`]): the host's order decides who holds an item.
    Board {
        op: crate::board::BoardOp,
    },
    Presence {
        presence: Presence,
    },
    /// Where a member is in a shared doc ([`DocCursor`]); forwarded, never logged.
    DocCursor {
        cursor: DocCursor,
    },
    /// A file a member adds (screenshot, log). Logged; its bytes follow as chunks.
    ArtifactMeta {
        meta: BlobMeta,
    },
    BlobChunk {
        chunk: BlobChunk,
    },
    /// "Send me these chunks": the pull that is also the flow control for blobs.
    BlobWant {
        want: BlobWant,
    },
    /// The transfer of `hash` is over without the file: the receiver cancelled it or it expired, or the sender
    /// withdrew it. The other side stops serving or assembling it and frees what it held for it.
    BlobCancel {
        hash: String,
    },
    WorkspaceStatus {
        status: WorkspaceStatus,
    },
    ApprovalRequest {
        notice: ApprovalNotice,
    },
    ApprovalResponse {
        record: ApprovalRecord,
    },
    /// A batch of one agent run's events.
    AgentBatch {
        batch: StreamBatch,
    },
    /// Stream flow control: the receiver has every batch up to `upto`; `resend` asks for the rest again.
    StreamCursor {
        cursor: StreamCursor,
    },
    /// The whole run so far, when the batches a receiver missed are no longer kept.
    StreamSnapshot {
        snap: StreamSnapshot,
    },
    Receipt {
        receipt: Receipt,
    },
    /// Host to members: an accepted frame in host order (`host_seq` 1, 2, ...; 0 for an ephemeral forward that is
    /// not kept). `entry` keeps its author's signature, so the host can order and drop but never forge.
    Log {
        host_seq: u64,
        entry: Box<SignedEnvelope>,
    },
    /// Host to one member: log entry `host_seq` is not for you (a side thread you are not in). It keeps your copy
    /// of the log contiguous without showing what was said.
    LogSkip {
        host_seq: u64,
    },
    /// Member to host: send me the history from before log entry `before` (a page at a time).
    HistoryWant {
        before: u64,
    },
    /// Host to member: past entries in host order, each with its author's signature. `allowed: false` when this
    /// person may not see the history (their access says so); `more` when older entries remain.
    History {
        /// The `before` this page answers.
        before: u64,
        items: Vec<HistoryItem>,
        more: bool,
        allowed: bool,
    },
    /// Member to host: this machine did not keep log entry `host_seq` for its person (the sender's share of its
    /// waiting prompts is full); the host tells that entry's author with a `held_full` receipt.
    HoldRefused {
        host_seq: u64,
    },
    /// Member to host: every log entry up to `upto` arrived; `resend` when later ones came first (a gap).
    LogAck {
        upto: u64,
        #[serde(default)]
        resend: bool,
    },
    /// Signed coding commands and cursor reads. Replies come only from the host.
    SessionRequest {
        request: String,
    },
    SessionReply {
        reply: String,
    },
    /// Asker to the answering computer: one bounded read of its own memory (MEMORY-SYNC S10 remote session and
    /// brain queries). Unsequenced and idempotent like `HistoryWant`; the answer is a `ReadReply` with the same
    /// `req`. The answering machine's grant records decide, never pairing alone.
    ReadWant {
        want: ReadWant,
    },
    /// The answering computer to the asker: `allowed: false` when no [`crate::read::ReadGrant`] covers the scope
    /// (the request may also be held for the person instead of answered at all).
    ReadReply {
        reply: ReadReply,
    },
}

impl Frame {
    /// Sequenced frames are applied once, in order, and receipted. The rest are idempotent by themselves:
    /// Hello moves cursors forward only, acks and cursors take the maximum, stream batches dedupe by run sequence,
    /// chunks by hash and index, presence and workspace status by `sent_at`, approval notes by id.
    pub fn sequenced(&self) -> bool {
        matches!(
            self,
            Frame::Chat { .. }
                | Frame::MemberOp { .. }
                | Frame::ArtifactMeta { .. }
                | Frame::TeamNote { .. }
                | Frame::DocUpdate { .. }
                | Frame::RunReceipt { .. }
                | Frame::Board { .. }
        )
    }

    pub fn kind(&self) -> &'static str {
        match self {
            Frame::Hello { .. } => "hello",
            Frame::Welcome { .. } => "welcome",
            Frame::Chat { .. } => "chat",
            Frame::MemberOp { .. } => "member_op",
            Frame::TeamNote { .. } => "team_note",
            Frame::DocUpdate { .. } => "doc_update",
            Frame::RunReceipt { .. } => "run_receipt",
            Frame::Board { .. } => "board",
            Frame::Presence { .. } => "presence",
            Frame::DocCursor { .. } => "doc_cursor",
            Frame::ArtifactMeta { .. } => "artifact_meta",
            Frame::BlobChunk { .. } => "blob_chunk",
            Frame::BlobWant { .. } => "blob_want",
            Frame::BlobCancel { .. } => "blob_cancel",
            Frame::WorkspaceStatus { .. } => "workspace_status",
            Frame::ApprovalRequest { .. } => "approval_request",
            Frame::ApprovalResponse { .. } => "approval_response",
            Frame::AgentBatch { .. } => "agent_batch",
            Frame::StreamCursor { .. } => "stream_cursor",
            Frame::StreamSnapshot { .. } => "stream_snapshot",
            Frame::Receipt { .. } => "receipt",
            Frame::Log { .. } => "log",
            Frame::LogSkip { .. } => "log_skip",
            Frame::HistoryWant { .. } => "history_want",
            Frame::History { .. } => "history",
            Frame::HoldRefused { .. } => "hold_refused",
            Frame::LogAck { .. } => "log_ack",
            Frame::SessionRequest { .. } => "session_request",
            Frame::SessionReply { .. } => "session_reply",
            Frame::ReadWant { .. } => "read_want",
            Frame::ReadReply { .. } => "read_reply",
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use sequence_core::group::EnvelopeBody;

    fn text_payload(seq: u64) -> Payload {
        Payload {
            chat: "c1".into(),
            seq,
            sent_at: 5,
            frame: Frame::Chat {
                env: Envelope {
                    v: 1,
                    id: "m1".into(),
                    chat_id: "c1".into(),
                    from: "ana".into(),
                    sent_at: 5,
                    reply_to: None,
                    body: EnvelopeBody::Text {
                        text: "hi @claude".into(),
                        mentions: vec!["claude".into()],
                    },
                },
                hops: 0,
                msg: MessageKind::Prompt,
                run: None,
                chain: vec![],
                attribution: vec![],
                pilot_envelope: None,
            },
        }
    }

    #[test]
    fn a_sealed_envelope_opens_to_the_same_payload_and_key() {
        let id = Identity::from_seed(&[3; 32]);
        let env = SignedEnvelope::seal(&id, &text_payload(1)).unwrap();
        let o = SignedEnvelope::open(&env.to_bytes()).unwrap();
        assert_eq!(o.key, id.key());
        assert_eq!(o.payload, text_payload(1));
        let j: Value = crate::json_from_slice(&env.to_bytes()).unwrap();
        assert_eq!(j["v"], 1);
        assert_eq!(j["sig"].as_str().unwrap().len(), 128);
        let body: Value = crate::json_from_str(j["body"].as_str().unwrap()).unwrap();
        assert_eq!(body["frame"]["kind"], "chat");
        assert_eq!(body["frame"]["env"]["body"]["kind"], "text");
    }

    #[test]
    fn any_change_to_the_body_key_or_signature_is_rejected() {
        let id = Identity::from_seed(&[3; 32]);
        let env = SignedEnvelope::seal(&id, &text_payload(1)).unwrap();
        let mut body = env.clone();
        body.body = body.body.replace("hi @claude", "rm -rf @claude");
        assert_eq!(body.verify(), Err(WireError::BadSignature));
        let mut key = env.clone();
        key.key = Identity::from_seed(&[4; 32]).key();
        assert_eq!(key.verify(), Err(WireError::BadSignature));
        let mut sig = env.clone();
        sig.sig = "00".repeat(64);
        assert_eq!(sig.verify(), Err(WireError::BadSignature));
        let mut short = env.clone();
        short.sig = "00".into();
        assert_eq!(short.verify(), Err(WireError::BadSignature));
        let mut ver = env.clone();
        ver.v = 2;
        assert_eq!(ver.verify(), Err(WireError::Version(2)));
        // Positive control: the untouched envelope still verifies.
        assert!(env.verify().is_ok());
    }

    /// A signed body or an envelope that names a key twice is refused: verifiers must not differ on which value
    /// was signed (older builds and strict parsers reject it; a last-wins reader would take the second).
    #[test]
    fn a_key_named_twice_in_a_signed_body_or_envelope_is_refused() {
        let id = Identity::from_seed(&[3; 32]);
        let body = crate::json_to_string(&text_payload(1)).unwrap();
        let twice = format!("{{\"chat\":\"other\",{}", &body[1..]);
        let env = SignedEnvelope::sign_body(&id, twice).unwrap();
        assert!(matches!(
            SignedEnvelope::open(&env.to_bytes()),
            Err(WireError::Malformed(_))
        ));
        let nested = body.replacen("\"from\":\"ana\"", "\"from\":\"ana\",\"from\":\"eve\"", 1);
        assert_ne!(nested, body);
        let env = SignedEnvelope::sign_body(&id, nested).unwrap();
        assert!(matches!(
            SignedEnvelope::open(&env.to_bytes()),
            Err(WireError::Malformed(_))
        ));
        let good = SignedEnvelope::sign_body(&id, body).unwrap();
        let outer = String::from_utf8(good.to_bytes()).unwrap();
        let outer = format!("{{\"v\":1,{}", &outer[1..]);
        assert!(matches!(
            SignedEnvelope::open(outer.as_bytes()),
            Err(WireError::Malformed(_))
        ));
        // Positive control: the same body named once opens.
        assert!(SignedEnvelope::open(&good.to_bytes()).is_ok());
    }

    #[test]
    fn a_signature_over_one_chat_does_not_carry_to_another_domain() {
        // The domain prefix is part of what is signed: a raw signature over the body alone does not verify.
        let id = Identity::from_seed(&[3; 32]);
        let body = crate::json_to_string(&text_payload(1)).unwrap();
        let raw_sig = id.sign(body.as_bytes());
        let forged = SignedEnvelope {
            v: 1,
            key: id.key(),
            sig: hex(&raw_sig),
            body,
        };
        assert_eq!(forged.verify(), Err(WireError::BadSignature));
    }

    #[test]
    fn size_caps_hold_on_seal_and_open() {
        let id = Identity::from_seed(&[3; 32]);
        let mut p = text_payload(1);
        if let Frame::Chat { env, .. } = &mut p.frame {
            env.body = EnvelopeBody::Text {
                text: "x".repeat(MAX_AUTHORED_BYTES + 1),
                mentions: vec![],
            };
        }
        assert!(matches!(
            SignedEnvelope::seal(&id, &p),
            Err(WireError::TooLarge { .. })
        ));
        let big = vec![b' '; MAX_ENVELOPE_BYTES + 1];
        assert!(matches!(
            SignedEnvelope::open(&big),
            Err(WireError::TooLarge { .. })
        ));
        assert!(matches!(
            SignedEnvelope::open(b"{not json"),
            Err(WireError::Malformed(_))
        ));
    }

    #[test]
    fn only_chat_member_ops_and_artifact_metas_are_sequenced() {
        let seq: Vec<&str> = [
            Frame::LogAck {
                upto: 1,
                resend: false,
            },
            text_payload(1).frame,
            Frame::MemberOp {
                op: MemberOp::Leave,
            },
            Frame::Presence {
                presence: Presence {
                    member: "a".into(),
                    state: PresenceState::Online,
                    doing: None,
                    agents: vec![],
                },
            },
        ]
        .iter()
        .filter(|f| f.sequenced())
        .map(|f| f.kind())
        .collect();
        assert_eq!(seq, ["chat", "member_op"]);
    }

    #[test]
    fn a_chat_frame_without_a_kind_is_plain_talk_and_kinds_have_a_stable_shape() {
        let mut j: Value = serde_json::to_value(text_payload(1)).unwrap();
        j["frame"].as_object_mut().unwrap().remove("msg");
        let p: Payload = serde_json::from_value(j).unwrap();
        assert!(matches!(
            p.frame,
            Frame::Chat {
                msg: MessageKind::Channel,
                ..
            }
        ));
        assert_eq!(
            serde_json::to_value(MessageKind::Thread {
                with: vec!["bo".into()]
            })
            .unwrap(),
            serde_json::json!({ "type": "thread", "with": ["bo"] })
        );
        assert_eq!(
            serde_json::to_value(MessageKind::Prompt).unwrap(),
            serde_json::json!({ "type": "prompt" })
        );
        let s = crate::json_to_string(&text_payload(1)).unwrap();
        assert!(
            !s.contains("\"run\""),
            "this code never puts run settings on the wire: {s}"
        );
    }

    #[test]
    fn sign_body_signs_exactly_the_given_bytes() {
        let id = Identity::from_seed(&[3; 32]);
        let body = crate::json_to_string(&text_payload(1)).unwrap();
        let e = SignedEnvelope::sign_body(&id, body.clone()).unwrap();
        assert_eq!(e.body, body);
        assert!(e.verify().is_ok());
        assert!(matches!(
            SignedEnvelope::sign_body(&id, "x".repeat(MAX_AUTHORED_BYTES + 1)),
            Err(WireError::TooLarge { .. })
        ));
    }

    #[test]
    fn deferred_and_gap_receipts_are_not_final() {
        assert!(ReceiptState::Stored.is_final());
        assert!(ReceiptState::Refused {
            refusal: Refusal::NotAMember
        }
        .is_final());
        assert!(!ReceiptState::Deferred { retry_after_ms: 5 }.is_final());
        assert!(!ReceiptState::Refused {
            refusal: Refusal::Gap { expected: 3 }
        }
        .is_final());
    }

    #[test]
    fn unicode_tag_character_detection_covers_the_full_tag_block_only() {
        assert!(has_unicode_tag_chars("hidden\u{E0001}payload"));
        assert!(has_unicode_tag_chars("cancel\u{E007F}"));
        assert!(!has_unicode_tag_chars("ordinary text 👋"));
        assert!(!has_unicode_tag_chars("variation selector \u{FE0F}"));
    }
}
