//! Friends, teammates and profiles: who a person is to the people they know, and to nobody else.
//!
//! - **Friends** are people two machines agreed on with a friend code ([`crate::codes`]): each machine keeps the
//!   other's key. A friend may invite you into a chat, and the moment you accept you are in (no second screening).
//! - **Teammates** are the people enrolled in a team with you ([`crate::team`]).
//! - A **profile** is a person's name, status (available, away, busy, offline), activity (one line: what they are
//!   working on) and profile picture. It is a small record signed by the machine key, capped in size, with the
//!   picture as a SHA-256 hash and an allow-listed type (PNG, JPEG, WebP, checked against the bytes themselves).
//!   Status and activity also change on their own, as small signed presence frames.
//!
//! The rule this module exists for: a profile and its updates go **only to friends and teammates**. This machine
//! sends nothing to anyone else (a stranger who connects gets no frame at all), takes nothing from anyone else, and
//! forgets a friend's profile when the friendship ends. Every frame travels sealed for its one recipient
//! ([`crate::seal`]), so a relay sees neither the name nor the picture. In a chat, people who are not friends or
//! teammates see only the chat's display name: a member's chat presence carries no activity unless everyone there may
//! see it (`MemberSession::set_share_activity`).
use crate::blob::BlobPersistence;
use crate::circle::{Circle, CircleError, Mark};
use crate::devblob::{DevBlob, DevBlobs, DevOut, DeviceBlob};
use crate::id::{sha256_hex, Identity, KeyId};
use crate::team::{Signed, Team, MAX_MOVED};
use crate::transport::{LinkEvent, PeerAddr, Received, Route, Transport, TransportError};
use crate::ws_invite::{WsAnswer, WsClosed, WsInvite, WS_SKEW_MS};
use base64::Engine as _;
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet, VecDeque};
use std::sync::Arc;

pub const MAX_NAME_CHARS: usize = 80;
pub const MAX_ACTIVITY_CHARS: usize = 160;
/// The largest profile picture (a small square image).
pub const MAX_PFP_BYTES: usize = 64 * 1024;
pub const PFP_TYPES: [&str; 3] = ["image/png", "image/jpeg", "image/webp"];
pub const MAX_FRIENDS: usize = 512;
/// The largest social frame accepted (a picture, base64 encoded, and its fields).
pub const MAX_SOCIAL_FRAME: usize = 96 * 1024;
/// Frames kept from awaited makers before they count here (`Social::set_awaited`).
const MAX_EARLY: usize = 16;
/// Frames waiting to go out before new ones are dropped (the next update supersedes them).
pub const OUT_QUEUE: usize = 1024;
/// Chat invitations kept until the person answers.
pub const MAX_INVITATIONS: usize = 64;
const PROFILE_DOMAIN: &[u8] = b"seq-peer/v1/profile\n";
const PRESENCE_DOMAIN: &[u8] = b"seq-peer/v1/presence\n";
const INVITATION_DOMAIN: &[u8] = b"seq-peer/v1/chat-invitation\n";
const UNLINK_DOMAIN: &[u8] = b"seq-peer/v1/device-unlink\n";
/// Linked computers of one person (17d).
pub const MAX_DEVICES: usize = 8;
/// Unlink frames waiting for a computer to come online.
const MAX_PARTING: usize = 64;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Status {
    #[default]
    Available,
    Away,
    Busy,
    Offline,
}

/// A profile picture as the record names it: its type, its SHA-256 and its size. The bytes travel separately.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Pfp {
    pub content_type: String,
    pub hash: String,
    pub size: u32,
}

#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct Profile {
    pub name: String,
    #[serde(default)]
    pub status: Status,
    /// What they are working on, one line.
    #[serde(default)]
    pub activity: Option<String>,
    #[serde(default)]
    pub pfp: Option<Pfp>,
    pub updated_at: i64,
    /// This machine's own mailbox ([`crate::mailbox`]): where a frame for it waits, sealed, while it is off.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mailbox: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ProfileError {
    Name,
    Activity,
    /// Not PNG, JPEG or WebP, or the bytes are not what the type says.
    PictureType,
    PictureTooLarge,
    /// The picture's bytes do not match the hash in the record.
    PictureHash,
    BadSignature,
    /// A mailbox address that is not `https://` (or this computer's).
    Mailbox,
}

/// A character a plain line never holds: control, bidirectional, zero-width, invisible (soft hyphen, word joiner and
/// invisible operators, Hangul fillers, tags) or a line or paragraph separator, as the display cleaner removes (932).
fn hidden(c: char) -> bool {
    c.is_control()
        || matches!(c, '\u{ad}' | '\u{61c}' | '\u{115f}'..='\u{1160}' | '\u{200b}'..='\u{200f}'
            | '\u{2028}'..='\u{202e}' | '\u{2060}'..='\u{206f}' | '\u{3164}' | '\u{feff}' | '\u{ffa0}'
            | '\u{e0000}'..='\u{e007f}')
}

pub(crate) fn plain_line(s: &str, max: usize) -> bool {
    let t = s.trim();
    !t.is_empty() && t.chars().count() <= max && !t.chars().any(hidden)
}

/// `raw` made a [`plain_line`]: the characters it refuses removed, trimmed, cut to at most `max` bytes on a character
/// boundary, `fallback` (the short key) when nothing is left.
pub(crate) fn clean_line(raw: &str, fallback: &str, max: usize) -> String {
    let mut out = String::new();
    for c in raw
        .chars()
        .filter(|&c| !hidden(c))
        .skip_while(|c| c.is_whitespace())
    {
        if out.len() + c.len_utf8() > max {
            break;
        }
        out.push(c);
    }
    match out.trim_end() {
        "" => fallback.to_string(),
        t => t.to_string(),
    }
}

/// The picture's bytes are of an allowed type, really (by their first bytes), and small enough.
pub fn check_picture(content_type: &str, bytes: &[u8]) -> Result<(), ProfileError> {
    if bytes.len() > MAX_PFP_BYTES {
        return Err(ProfileError::PictureTooLarge);
    }
    let sniffed = match bytes {
        [0x89, b'P', b'N', b'G', 0x0d, 0x0a, 0x1a, 0x0a, ..] => "image/png",
        [0xff, 0xd8, 0xff, ..] => "image/jpeg",
        [b'R', b'I', b'F', b'F', _, _, _, _, b'W', b'E', b'B', b'P', ..] => "image/webp",
        _ => return Err(ProfileError::PictureType),
    };
    if !PFP_TYPES.contains(&content_type) || sniffed != content_type {
        return Err(ProfileError::PictureType);
    }
    Ok(())
}

pub fn picture_hash(bytes: &[u8]) -> String {
    sha256_hex(&[b"seq-peer/v1/pfp\n", bytes])
}

impl Profile {
    pub fn new(name: &str, now: i64) -> Profile {
        Profile {
            name: name.trim().into(),
            updated_at: now,
            ..Profile::default()
        }
    }

    pub fn validate(&self) -> Result<(), ProfileError> {
        if !plain_line(&self.name, MAX_NAME_CHARS) {
            return Err(ProfileError::Name);
        }
        if self
            .mailbox
            .as_deref()
            .is_some_and(|u| !crate::mailbox::valid_url(u))
        {
            return Err(ProfileError::Mailbox);
        }
        if let Some(a) = &self.activity {
            if !plain_line(a, MAX_ACTIVITY_CHARS) {
                return Err(ProfileError::Activity);
            }
        }
        if let Some(p) = &self.pfp {
            if !PFP_TYPES.contains(&p.content_type.as_str()) {
                return Err(ProfileError::PictureType);
            }
            if p.size as usize > MAX_PFP_BYTES {
                return Err(ProfileError::PictureTooLarge);
            }
            let hex_ok = p.hash.len() == 64
                && p.hash
                    .bytes()
                    .all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'));
            if !hex_ok {
                return Err(ProfileError::PictureHash);
            }
        }
        Ok(())
    }

    pub fn sign(&self, id: &Identity) -> Signed {
        Signed::make(
            id,
            PROFILE_DOMAIN,
            crate::json_to_string(self).unwrap_or_default(),
        )
    }

    /// A signed profile from `from`: its signature, its size, its fields.
    pub fn open(s: &Signed, from: &KeyId) -> Result<Profile, ProfileError> {
        if s.key != *from || s.body.len() > 4096 || !s.check(PROFILE_DOMAIN) {
            return Err(ProfileError::BadSignature);
        }
        let p: Profile = crate::json_from_str(&s.body).map_err(|_| ProfileError::BadSignature)?;
        p.validate()?;
        Ok(p)
    }
}

/// A status and activity change on its own.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PresenceUpdate {
    pub status: Status,
    #[serde(default)]
    pub activity: Option<String>,
    pub at: i64,
}

impl PresenceUpdate {
    fn open(s: &Signed, from: &KeyId) -> Option<PresenceUpdate> {
        if s.key != *from || s.body.len() > 1024 || !s.check(PRESENCE_DOMAIN) {
            return None;
        }
        let p: PresenceUpdate = crate::json_from_str(&s.body).ok()?;
        p.activity
            .as_deref()
            .is_none_or(|a| plain_line(a, MAX_ACTIVITY_CHARS))
            .then_some(p)
    }
}

/// A friend or teammate's invitation into a chat: the moment the person accepts (connects to `host`), they are in.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ChatInvitation {
    pub chat_id: String,
    pub title: String,
    /// The machine the chat runs on.
    pub host: KeyId,
    #[serde(default)]
    pub host_addr: Option<PeerAddr>,
    /// Who invites (their member id in the chat) and their name.
    pub by: String,
    pub by_name: String,
    /// The invited machine.
    pub to: KeyId,
    pub expires_at: i64,
    /// The key that signed and sent it, and when it arrived by this computer's clock (ms). Both are written here on
    /// receipt and never taken from the sender's words; an invitation saved before they were kept has neither.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sender: Option<KeyId>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub at: Option<i64>,
}

impl ChatInvitation {
    pub fn sign(&self, id: &Identity) -> Signed {
        Signed::make(
            id,
            INVITATION_DOMAIN,
            crate::json_to_string(self).unwrap_or_default(),
        )
    }

    fn open(s: &Signed, from: &KeyId, now: i64) -> Option<ChatInvitation> {
        if s.key != *from || s.body.len() > 4096 || !s.check(INVITATION_DOMAIN) {
            return None;
        }
        let mut i: ChatInvitation = crate::json_from_str(&s.body).ok()?;
        (i.sender, i.at) = (Some(*from), Some(now));
        let ok = !i.chat_id.is_empty()
            && i.chat_id.len() <= 64
            && plain_line(&i.title, 200)
            && plain_line(&i.by_name, MAX_NAME_CHARS)
            && i.host_addr.as_ref().is_none_or(PeerAddr::valid);
        ok.then_some(i)
    }
}

/// What travels between friends and teammates (sealed by the transport underneath).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum SocialFrame {
    Profile {
        profile: Signed,
    },
    Presence {
        presence: Signed,
    },
    /// The picture's bytes, base64.
    Picture {
        hash: String,
        content_type: String,
        data: String,
    },
    PictureWant {
        hash: String,
    },
    Invitation {
        invitation: Signed,
    },
    /// Where this machine can be reached now (it moved to another relay or network).
    Address {
        addr: PeerAddr,
    },
    /// A team's chain, from the team owner's machine (the team host) to its people. Every receiver checks the whole
    /// chain itself (`TeamLog::from_entries`): the sender can deliver it, never forge it.
    Team {
        entries: Vec<Signed>,
    },
    /// The team chats a machine hosts, for teammates who may see the team's chat list (titles only).
    TeamChats {
        team_id: String,
        chats: Vec<TeamChatCard>,
    },
    /// A change to the team signed by a teammate's machine (an admin promoting or removing someone), to the team
    /// owner's machine, which checks it against the chain and appends it (`TeamLog::append`).
    TeamRequest {
        request: Signed,
    },
    /// A teammate's answer to a chain: how many of team `team_id`'s entries it holds now, so the team's host knows who
    /// has caught up with a move of the host (`len` counts entries; a teammate holds only an honest chain's start).
    TeamHeld {
        team_id: String,
        len: u64,
        /// From one of the person's own computers only: the teammate whose answer it passes on.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        of: Option<KeyId>,
    },
    /// A teammate's computer asks the team owner's machine to move that person's place to another of their computers
    /// (a signed `TeamOp::MoveHost`), as its own kind: an older build does not know it and drops it (`Social::handle`
    /// refuses a kind it cannot decode), where it would apply a [`SocialFrame::TeamRequest`] and never send the chain
    /// back to the computer the place left. The team host answers with the chain.
    PlaceMove {
        request: Signed,
    },
    /// The other computer removed the device link (17d), signed by its machine key, for this one key only.
    Unlink {
        unlink: Signed,
    },
    /// The person's device circle (`crate::circle`), from one of its members; the receiver checks every entry.
    Circle {
        entries: Vec<Signed>,
    },
    /// From a linked computer only (17d, slice 3): the permission mode the person is in on that computer for the prompt
    /// `message_id` it is about to send into the link's chat. An older computer's side frame: the app sends none and
    /// reads nothing from it (it could arrive before or after its prompt); the mode, model and place ride in the
    /// prompt's signed [`crate::pilot::PilotEnvelope`]. Still checked and parsed so an older frame reads.
    DeviceAsk {
        message_id: String,
        mode: sequence_core::approval::Mode,
        /// The model and effort the person picked on that computer for this prompt: one person's own
        /// computers run what was picked. Absent from an older computer: the runner's own settings.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        model: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        effort: Option<String>,
        /// Where the prompt runs there: the thread it was asked from and the folder it was started in. Absent from an
        /// older computer: the link's own thread and work folder.
        #[serde(default, skip_serializing_if = "DevicePlace::is_none")]
        place: DevicePlace,
    },
    /// A request to interrupt one prompt on the linked executor. No terminal outcome is implied.
    DeviceStop {
        chat_id: String,
        run: String,
        message_id: String,
    },
    /// From a linked computer only: its person's answer to approval `id` of run `run` in the link's chat, a run that
    /// computer started. The runner checks all of that before its own hub takes it.
    DeviceAnswer {
        chat_id: String,
        run: String,
        id: String,
        allow: bool,
    },
    /// Between linked computers only (b5): the sender's whole blob catalog, and byte-range pulls against it.
    /// `BlobWant` is answered by `BlobData` slices (the last flagged) or `BlobRefused` when the hash is not held.
    Blobs {
        entries: Vec<DevBlob>,
    },
    BlobWant {
        hash: String,
        offset: u64,
    },
    BlobData {
        hash: String,
        offset: u64,
        data: String,
        last: bool,
    },
    BlobRefused {
        hash: String,
    },
    /// Between linked computers only: the sender's work folder, where every run it takes from the link's
    /// chat works, for the other computer's New-thread picker. `None`: it has none yet. With it, what the sender is
    /// ([`DEVICE_FORMS`]), so the other computer wears its icon, and the name its person gave it, so a rename shows
    /// there too; each absent from an older computer.
    DeviceFolder {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        folder: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        form: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        name: Option<String>,
    },
    /// Between friends only ([`crate::ws_invite`]): a workspace host invites this machine.
    WsInvite {
        invite: Signed,
    },
    /// Between friends only: the invited machine's answer.
    WsAnswer {
        answer: Signed,
    },
    /// Between friends only: the workspace host closes an invite.
    WsClosed {
        closed: Signed,
    },
}

/// Where a linked computer's prompt runs on the computer it asks: each of the person's threads in a thread of its own
/// there (`thread`, the asking thread's portable id, and its `title`), in the folder there it was started in (`folder`,
/// a path on the runner: New on another computer). Each absent from an older computer, or when not chosen; the runner
/// still decides whether it runs in that folder.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct DevicePlace {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub thread: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub folder: Option<String>,
    /// The repository `folder` was reported as on the computer that runs it (`host/owner/repo`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub repo: Option<String>,
}

impl DevicePlace {
    /// A repository-bound prompt must reach the runner with both fields intact.
    pub fn check_checkout(folder: Option<&str>, repo: &str) -> Result<(), &'static str> {
        if !folder.is_some_and(|f| plain_line(f, MAX_FOLDER_CHARS) && !f.contains(char::is_control))
            || repo.len() > crate::pilot::MAX_TITLE_CHARS
            || !plain_line(repo, MAX_TITLE_CHARS)
            || repo.contains(char::is_control)
        {
            return Err("The checkout path or repository name is too long or contains unsupported characters. Choose another checkout.");
        }
        Ok(())
    }

    pub fn is_none(&self) -> bool {
        *self == DevicePlace::default()
    }

    /// What of it may be taken from the wire: an id, one plain line, a path of one line; the rest is left out.
    pub fn checked(self) -> DevicePlace {
        let folder = self.folder.filter(|f| plain_line(f, MAX_FOLDER_CHARS));
        DevicePlace {
            thread: self.thread.filter(|t| device_id_ok(t)),
            title: self.title.filter(|t| plain_line(t, MAX_TITLE_CHARS)),
            // A repository names what a folder is: none without one.
            repo: (self.repo.filter(|r| plain_line(r, MAX_TITLE_CHARS)))
                .filter(|_| folder.is_some()),
            folder,
        }
    }
}

/// The longest thread title a linked computer's prompt names.
const MAX_TITLE_CHARS: usize = 200;

/// What a computer may report it is, from the icons.json Devices set: `monitor` is a desktop.
pub const DEVICE_FORMS: [&str; 5] = ["laptop", "monitor", "server", "phone", "tablet"];

/// A computer's name as one computer tells another: one plain line of at most [`MAX_NAME_CHARS`].
fn name_ok(name: &str) -> bool {
    !name.trim().is_empty() && plain_line(name, MAX_NAME_CHARS)
}

/// The longest work folder path a linked computer may report.
const MAX_FOLDER_CHARS: usize = 1024;

/// The longest id a device frame names (a chat, a run, an approval or a message).
const MAX_DEVICE_ID: usize = 160;

/// A model or effort name a linked computer may pick: a short id (`gpt-5.5`, `claude-opus-5-5[1m]`, `high`).
fn pick_ok(s: &str) -> bool {
    !s.is_empty()
        && s.len() <= 80
        && (s.chars()).all(|c| {
            c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.' | ':' | '/' | '[' | ']')
        })
}

pub fn device_id_ok(s: &str) -> bool {
    !s.is_empty()
        && s.len() <= MAX_DEVICE_ID
        && s.chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.' | ':'))
}

/// What a linked device is to this computer (544, docs/design/device-to-device.md "A remote is not a member").
/// `computer` (a whole machine, the default so a link stored before kinds reads as today) joins the device circle;
/// `remote` (a client whose code is served, like the phone page) never does: it may send a prompt and an answer to
/// the link's chat and is sent only that chat's frames for the runs it started, and its link lives 30 days.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DeviceKind {
    #[default]
    Computer,
    Remote,
}

/// A remote link's life from the yes: pair again after it.
pub const REMOTE_TTL_MS: i64 = 30 * 24 * 3600 * 1000;

/// Another computer of the same person (17d): stronger than a friend, it may start runs on this computer's plan in the
/// link's chat. Both machines keep one; removing it on either removes it on both.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DeviceLink {
    pub key: KeyId,
    pub name: String,
    pub since: i64,
    /// This computer is the always-on one that hosts the link's chat.
    #[serde(default)]
    pub host: bool,
    #[serde(default)]
    pub kind: DeviceKind,
    /// For a remote: when its grant ends (30 days from the yes). `None` reads as never.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub expires_at: Option<i64>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
struct Unlink {
    to: KeyId,
    at: i64,
    /// The sender's no to a pairing it never linked back (840), so it never took the circle (856).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    no: bool,
}

/// The frame that removes the device link with `to`, signed by `id` (what [`Social::unlink_device`] sends).
pub fn unlink_frame(id: &Identity, to: &KeyId, at: i64) -> Vec<u8> {
    signed_unlink(id, to, at, false)
}

fn signed_unlink(id: &Identity, to: &KeyId, at: i64, no: bool) -> Vec<u8> {
    let body = crate::json_to_string(&Unlink { to: *to, at, no }).unwrap_or_default();
    crate::json_to_vec(&SocialFrame::Unlink {
        unlink: Signed::make(id, UNLINK_DOMAIN, body),
    })
    .unwrap_or_default()
}

/// One team chat as its host lists it to teammates who may see the team's chats: its id and title, nothing inside.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TeamChatCard {
    pub chat_id: String,
    pub title: String,
}

/// Most team chats one host lists.
pub const MAX_TEAM_CHATS: usize = 256;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Friend {
    pub key: KeyId,
    pub person_id: String,
    pub name: String,
    pub since: i64,
    #[serde(default)]
    pub addr: Option<PeerAddr>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Teammate {
    pub key: KeyId,
    pub person_id: String,
    pub name: String,
    pub team_id: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SocialEvent {
    Profile {
        key: KeyId,
    },
    Presence {
        key: KeyId,
        update: PresenceUpdate,
    },
    Picture {
        key: KeyId,
    },
    Invitation {
        invitation: ChatInvitation,
    },
    Address {
        key: KeyId,
        addr: PeerAddr,
    },
    /// A team's chain arrived (from a teammate, or from the host of a team this machine just joined). The app checks
    /// it whole and keeps it only if it is that team's, run by `from`, and extends the chain it has.
    Team {
        from: KeyId,
        entries: Vec<Signed>,
    },
    /// A teammate lists the team chats it hosts.
    TeamChats {
        from: KeyId,
        team_id: String,
        chats: Vec<TeamChatCard>,
    },
    /// A teammate's signed change to the team, for the team owner's machine to check and append.
    TeamRequest {
        from: KeyId,
        request: Signed,
    },
    /// Teammate `key` holds `len` entries of team `team_id`'s chain: said by `key` itself, or passed on by `from`, one
    /// of the person's own computers.
    TeamHeld {
        from: KeyId,
        key: KeyId,
        team_id: String,
        len: u64,
    },
    /// A teammate's computer asks to move its own place in a team ([`SocialFrame::PlaceMove`]).
    PlaceMove {
        from: KeyId,
        request: Signed,
    },
    /// The other computer removed the device link: it is gone here too.
    Unlinked {
        key: KeyId,
    },
    /// The device circle changed: keep its entries.
    Circle,
    /// Another member added `key` to the circle this computer was already in (heard in the circle, not linked here):
    /// the person is told once on each of their computers.
    Joined {
        key: KeyId,
    },
    /// `key` removed this computer from the circle, under the name this one knew it by: the link has ended there.
    /// `took` is what that removal took out of this computer's membership ([`Circle::taken_by`]). When another
    /// computer's removal took it out but none can be named (two removals at once, one of them of its signer), `key` is
    /// this computer's own, `name` is empty and `took` names nothing.
    EndedThere {
        key: KeyId,
        name: String,
        took: Vec<String>,
    },
    /// A linked computer says which mode it asks for the prompt `message_id` (see [`SocialFrame::DeviceAsk`]).
    DeviceAsk {
        key: KeyId,
        message_id: String,
        mode: sequence_core::approval::Mode,
        model: Option<String>,
        effort: Option<String>,
        place: DevicePlace,
    },
    DeviceStop {
        key: KeyId,
        chat_id: String,
        run: String,
        message_id: String,
    },
    /// A linked computer answers an approval (see [`SocialFrame::DeviceAnswer`]); not checked against runs here.
    DeviceAnswer {
        key: KeyId,
        chat_id: String,
        run: String,
        id: String,
        allow: bool,
    },
    /// A linked computer's blob catalog changed (b5): `blobs_mine` has fresh rows.
    DeviceBlobs {
        key: KeyId,
    },
    /// A pull from a linked computer completed: `hash` is now in this computer's store.
    DeviceBlobReady {
        hash: String,
        from: KeyId,
    },
    /// A pull from a linked computer failed; `why` says what happened and what to do, in two parts.
    DeviceBlobFailed {
        hash: String,
        why: String,
    },
    /// A linked computer told a new work folder, form or name: [`Social::told_folders`],
    /// [`Social::told_forms`] or [`Social::told_names`] changed.
    DeviceFolder {
        key: KeyId,
    },
    /// A friend's workspace invite for this machine, checked ([`WsInvite::open`]) and no older than the friendship.
    WsInvite {
        from: KeyId,
        invite: WsInvite,
    },
    WsAnswer {
        from: KeyId,
        answer: WsAnswer,
    },
    WsClosed {
        from: KeyId,
        closed: WsClosed,
    },
    /// A frame that was not taken: from someone who is not a friend or teammate, forged, or malformed.
    Dropped {
        from: KeyId,
        why: &'static str,
    },
}

#[derive(Debug, Clone, Default)]
struct Seen {
    profile: Option<Profile>,
    presence: Option<PresenceUpdate>,
    picture: Option<Vec<u8>>,
}

pub struct Social {
    id: Identity,
    profile: Profile,
    signed: Signed,
    presence: PresenceUpdate,
    picture: Option<Vec<u8>>,
    addr: Option<PeerAddr>,
    friends: Vec<Friend>,
    teams: HashMap<String, Vec<Teammate>>,
    /// Per team this computer hosts, the computers people's places moved from that it still reaches
    /// ([`Social::set_moved_from`]).
    moved_from: HashMap<String, Vec<Teammate>>,
    seen: HashMap<KeyId, Seen>,
    online: HashSet<KeyId>,
    out: VecDeque<(KeyId, Vec<u8>)>,
    invitations: Vec<ChatInvitation>,
    events: Vec<SocialEvent>,
    /// Teams this machine was just let into, by team id: the team host whose chain it takes before it knows the team.
    expected: HashMap<String, KeyId>,
    /// Makers of codes this machine waits on (`set_awaited`): what one sends before it counts here waits in `early`.
    awaited: HashSet<KeyId>,
    /// Frames from an awaited maker that came before it was a friend or a linked computer here, oldest first, at most
    /// [`MAX_EARLY`]: its yes connects it a moment before this machine hears the yes.
    early: VecDeque<(KeyId, Vec<u8>)>,
    devices: Vec<DeviceLink>,
    /// Unlink frames for computers that were linked, sent when they are online (they may no longer see anything else).
    parting: VecDeque<(KeyId, Vec<u8>)>,
    circle: Option<Circle>,
    /// 1020: the ids of the circles this computer left by starting again; none of them is ever taken back.
    left: Vec<String>,
    /// Times each linked computer's link went down: an answer queued before a down may never have left (636).
    downs: HashMap<KeyId, u32>,
    /// Computers whose pairing this one still holds after its yes (879): their unlink may be stamped up to a device
    /// code's life before the link, since their clock may be behind this one's.
    held: HashSet<KeyId>,
    /// b5: the machine-wide blob exchange with linked computers (catalogs and pulls).
    devblob: DevBlobs,
    /// This computer's work folder, told to its linked computers.
    folder: Option<String>,
    /// The work folder each linked computer last told this one.
    folders: HashMap<KeyId, String>,
    /// What this computer is ([`DEVICE_FORMS`]), told to its linked computers with its work folder.
    form: Option<String>,
    /// What each linked computer last told this one it is.
    forms: HashMap<KeyId, String>,
    /// This computer's name, told to its linked computers with its work folder.
    name: Option<String>,
    /// The name each linked computer last told this one.
    names: HashMap<KeyId, String>,
}

impl Social {
    /// This person's social side, with their profile (and its picture's bytes, if it has one).
    pub fn new(
        id: Identity,
        profile: Profile,
        picture: Option<&[u8]>,
    ) -> Result<Social, ProfileError> {
        let profile = with_picture(profile, picture)?;
        let signed = profile.sign(&id);
        let presence = PresenceUpdate {
            status: profile.status,
            activity: profile.activity.clone(),
            at: profile.updated_at,
        };
        Ok(Social {
            id,
            signed,
            presence,
            picture: picture.map(<[u8]>::to_vec),
            profile,
            addr: None,
            friends: vec![],
            teams: HashMap::new(),
            moved_from: HashMap::new(),
            seen: HashMap::new(),
            online: HashSet::new(),
            out: VecDeque::new(),
            invitations: vec![],
            events: vec![],
            expected: HashMap::new(),
            awaited: HashSet::new(),
            early: VecDeque::new(),
            devices: vec![],
            parting: VecDeque::new(),
            circle: None,
            left: vec![],
            downs: HashMap::new(),
            held: HashSet::new(),
            devblob: DevBlobs::default(),
            folder: None,
            folders: HashMap::new(),
            form: None,
            forms: HashMap::new(),
            name: None,
            names: HashMap::new(),
        })
    }

    /// A team code of `host` was accepted: take that team's chain from `host` (only the chain, and only from it),
    /// though it is not a teammate here yet.
    pub fn expect_team(&mut self, team_id: &str, host: KeyId) {
        if host != self.key() && self.expected.len() < 16 {
            self.expected.insert(team_id.into(), host);
        }
    }

    /// The chain arrived (or the wait is over).
    pub fn forget_expected(&mut self, team_id: &str) {
        self.expected.remove(team_id);
    }

    /// The makers of the codes this machine now waits on. A frame one sent early is taken now if it has become a friend
    /// or a linked computer here, kept while it is still awaited, and dropped otherwise.
    pub fn set_awaited(&mut self, keys: impl IntoIterator<Item = KeyId>, now: i64) {
        self.awaited = keys.into_iter().filter(|k| *k != self.key()).collect();
        for (from, bytes) in std::mem::take(&mut self.early) {
            if self.may_see(&from) {
                self.handle(from, &bytes, now);
            } else if self.awaited.contains(&from) {
                self.early.push_back((from, bytes));
            }
        }
    }

    /// Send a team's chain to a teammate (nothing goes to anyone else).
    pub fn send_team(&mut self, to: KeyId, entries: &[Signed]) {
        let frame = SocialFrame::Team {
            entries: entries.to_vec(),
        };
        self.queue(to, &frame);
    }

    /// A signed change to the team, to the team owner's machine.
    pub fn send_team_request(&mut self, to: KeyId, request: &Signed) {
        let frame = SocialFrame::TeamRequest {
            request: request.clone(),
        };
        self.queue(to, &frame);
    }

    /// Tell a teammate how many entries of team `team_id`'s chain this machine holds, or (`of`) pass on to another of
    /// the person's computers what teammate `of` said it holds.
    pub fn send_team_held(&mut self, to: KeyId, team_id: &str, len: u64, of: Option<KeyId>) {
        let frame = SocialFrame::TeamHeld {
            team_id: team_id.into(),
            len,
            of,
        };
        self.queue(to, &frame);
    }

    /// A request to move this computer's place in a team, to the team owner's machine ([`SocialFrame::PlaceMove`]).
    pub fn send_place_move(&mut self, to: KeyId, request: &Signed) {
        let frame = SocialFrame::PlaceMove {
            request: request.clone(),
        };
        self.queue(to, &frame);
    }

    /// List the team chats this machine hosts to a teammate who may see them.
    pub fn send_team_chats(&mut self, to: KeyId, team_id: &str, chats: &[TeamChatCard]) {
        let frame = SocialFrame::TeamChats {
            team_id: team_id.into(),
            chats: chats.iter().take(MAX_TEAM_CHATS).cloned().collect(),
        };
        self.queue(to, &frame);
    }

    /// How many frames wait here to go to `key`.
    pub fn pending_for(&self, key: &KeyId) -> usize {
        self.out.iter().filter(|(to, _)| to == key).count()
    }

    pub fn is_online(&self, key: &KeyId) -> bool {
        self.online.contains(key)
    }

    /// The machine-wide store this computer serves and publishes into (b5). Without one it shares nothing and
    /// pulls nothing; it still sees the others' catalogs.
    pub fn set_blob_store(&mut self, store: Arc<dyn BlobPersistence>) {
        self.devblob.set_store(store);
    }

    /// The store's contents changed: every linked computer online gets the catalog again.
    pub fn announce_blobs(&mut self) {
        for k in self.device_keys() {
            if self.online.contains(&k) {
                self.send_blobs(k);
            }
        }
    }

    fn send_blobs(&mut self, to: KeyId) {
        if self.devblob.has_store() {
            let entries = self.devblob.catalog();
            self.queue(to, &SocialFrame::Blobs { entries });
        }
    }

    /// This computer's work folder: every linked computer online is told when it changes.
    pub fn set_work_folder(&mut self, folder: Option<String>) {
        if self.folder == folder {
            return;
        }
        self.folder = folder;
        for k in self.device_keys() {
            if self.online.contains(&k) {
                self.send_folder(k);
            }
        }
    }

    /// What this computer is ([`DEVICE_FORMS`]): every linked computer online is told when it changes.
    pub fn set_form(&mut self, form: Option<&str>) {
        let form = form.filter(|f| DEVICE_FORMS.contains(f)).map(String::from);
        if self.form == form {
            return;
        }
        self.form = form;
        for k in self.device_keys() {
            if self.online.contains(&k) {
                self.send_folder(k);
            }
        }
    }

    /// This computer's name: every linked computer online is told when it changes, and each one linked later.
    pub fn set_device_name(&mut self, name: Option<&str>) {
        let name = name.map(str::trim).filter(|n| name_ok(n)).map(String::from);
        if self.name == name {
            return;
        }
        self.name = name;
        for k in self.device_keys() {
            if self.online.contains(&k) {
                self.send_folder(k);
            }
        }
    }

    /// The name the linked computer `key` last told this one.
    pub fn told_name_of(&self, key: &KeyId) -> Option<&str> {
        self.names.get(key).map(String::as_str)
    }

    /// Every name a linked computer told this one, to keep across a restart.
    pub fn told_names(&self) -> Vec<(KeyId, String)> {
        let mut v: Vec<(KeyId, String)> =
            (self.names.iter()).map(|(k, n)| (*k, n.clone())).collect();
        v.sort();
        v
    }

    /// The kept [`Social::told_names`], for the computers still linked.
    pub fn restore_names(&mut self, told: Vec<(KeyId, String)>) {
        for (k, n) in told {
            if self.is_device(&k) && !self.is_remote(&k) && name_ok(&n) {
                self.names.insert(k, n);
            }
        }
    }

    /// What the linked computer `key` last told this one it is.
    pub fn form_of(&self, key: &KeyId) -> Option<&str> {
        self.forms.get(key).map(String::as_str)
    }

    /// Every form a linked computer told this one, to keep across a restart.
    pub fn told_forms(&self) -> Vec<(KeyId, String)> {
        let mut v: Vec<(KeyId, String)> =
            (self.forms.iter()).map(|(k, f)| (*k, f.clone())).collect();
        v.sort();
        v
    }

    /// The kept [`Social::told_forms`], for the computers still linked.
    pub fn restore_forms(&mut self, told: Vec<(KeyId, String)>) {
        for (k, f) in told {
            if self.is_device(&k) && !self.is_remote(&k) && DEVICE_FORMS.contains(&f.as_str()) {
                self.forms.insert(k, f);
            }
        }
    }

    fn send_folder(&mut self, to: KeyId) {
        if !self.is_remote(&to) {
            let (folder, form, name) = (self.folder.clone(), self.form.clone(), self.name.clone());
            self.queue(to, &SocialFrame::DeviceFolder { folder, form, name });
        }
    }

    /// The work folder the linked computer `key` last told this one.
    pub fn work_folder_of(&self, key: &KeyId) -> Option<&str> {
        self.folders.get(key).map(String::as_str)
    }

    /// Every work folder a linked computer told this one, to keep across a restart.
    pub fn told_folders(&self) -> Vec<(KeyId, String)> {
        let mut v: Vec<(KeyId, String)> = (self.folders.iter())
            .map(|(k, f)| (*k, f.clone()))
            .collect();
        v.sort();
        v
    }

    /// The kept [`Social::told_folders`], for the computers still linked.
    pub fn restore_folders(&mut self, told: Vec<(KeyId, String)>) {
        for (k, f) in told {
            if self.is_device(&k) && !self.is_remote(&k) && plain_line(&f, MAX_FOLDER_CHARS) {
                self.folders.insert(k, f);
            }
        }
    }

    /// `Api::blobs_mine`'s rows: this computer's store merged with what every linked computer lists (b5).
    pub fn blobs_mine(&self, own_device: &str) -> Vec<DeviceBlob> {
        let mut rows = self.devblob.mine(&self.key(), own_device);
        for (key, entries) in self.devblob.catalogs() {
            let device = self.device_name(key);
            rows.extend(entries.iter().map(|e| DeviceBlob {
                hash: e.hash.clone(),
                name: e.name.clone(),
                size: e.size,
                device: device.clone(),
                device_key: key.to_hex(),
                made_at: e.made_at,
            }));
        }
        rows.sort_by(|a, b| b.made_at.cmp(&a.made_at).then(a.hash.cmp(&b.hash)));
        rows
    }

    /// `Api::blob_fetch`: pull `hash` from the linked computer `from`, resuming the partial held. Only a linked
    /// computer of this person's own circle may be asked; the pull is verified whole before it is published.
    pub fn fetch_blob(&mut self, from: &KeyId, hash: &str, now: i64) -> Result<(), String> {
        let name = self.device_name(from);
        if !self.is_device(from) || self.is_remote(from) {
            return Err(format!(
                "{name} is not one of your linked computers. Link it under Devices, then fetch again."
            ));
        }
        for out in self.devblob.fetch(*from, hash, &name, now)? {
            self.dev_out(out);
        }
        Ok(())
    }

    /// A device's display name: its link name, else its circle name, else the short key.
    pub fn device_name(&self, key: &KeyId) -> String {
        (self.names.get(key).cloned())
            .or_else(|| {
                self.devices
                    .iter()
                    .find(|d| &d.key == key)
                    .map(|d| d.name.clone())
            })
            .or_else(|| {
                self.circle
                    .as_ref()
                    .and_then(|c| c.members().find(|m| &m.key == key).map(|m| m.name.clone()))
            })
            .filter(|n| !n.trim().is_empty())
            .unwrap_or_else(|| key.short())
    }

    fn dev_out(&mut self, out: DevOut) {
        match out {
            DevOut::To(k, f) => self.queue(k, &f),
            DevOut::Event(e) => self.events.push(e),
        }
    }

    fn went_down(&mut self, k: KeyId) {
        if self.is_device(&k) {
            let n = self.downs.entry(k).or_default();
            *n = n.wrapping_add(1);
        }
    }

    /// How many times a linked computer's link has gone down here (0 for any other key).
    pub fn downs(&self, key: &KeyId) -> u32 {
        self.downs.get(key).copied().unwrap_or(0)
    }

    pub fn key(&self) -> KeyId {
        self.id.key()
    }

    pub fn profile(&self) -> &Profile {
        &self.profile
    }

    pub fn friends(&self) -> &[Friend] {
        &self.friends
    }

    pub fn teammates(&self) -> Vec<&Teammate> {
        let mut v: Vec<&Teammate> = (self.teams.values().flatten())
            .chain(self.moved_from.values().flatten())
            .collect();
        v.sort_by(|a, b| a.name.cmp(&b.name));
        v.dedup_by(|a, b| a.key == b.key);
        v
    }

    pub fn is_friend(&self, key: &KeyId) -> bool {
        self.friends.iter().any(|f| &f.key == key)
    }

    /// Who workspace invites go to and come from: a friend, never one of this person's own computers or a remote.
    pub fn ws_peer(&self, key: &KeyId) -> bool {
        self.is_friend(key) && !self.is_device(key) && !self.is_remote(key)
    }

    /// Queue one of the workspace invite frames for a friend; any other frame or recipient is refused.
    pub fn ws_send(&mut self, to: KeyId, frame: &SocialFrame) -> Result<(), &'static str> {
        let ws = matches!(
            frame,
            SocialFrame::WsInvite { .. }
                | SocialFrame::WsAnswer { .. }
                | SocialFrame::WsClosed { .. }
        );
        if !ws {
            return Err("not a workspace invite frame");
        }
        if !self.ws_peer(&to) {
            return Err("workspace invites go to friends only");
        }
        self.queue(to, frame);
        Ok(())
    }

    pub fn devices(&self) -> &[DeviceLink] {
        &self.devices
    }

    pub fn is_device(&self, key: &KeyId) -> bool {
        *key != self.key()
            && (self.devices.iter().any(|d| &d.key == key)
                || self.circle.as_ref().is_some_and(|c| c.is_member(key)))
    }

    /// This person's device circle, once this computer admitted another or was admitted into one.
    pub fn circle(&self) -> Option<&Circle> {
        self.circle.as_ref()
    }

    /// Every other computer of this person: the direct links and the circle's members.
    pub fn device_keys(&self) -> Vec<KeyId> {
        let mut v: Vec<KeyId> = self.devices.iter().map(|d| d.key).collect();
        v.extend(self.circle.iter().flat_map(|c| c.members().map(|m| m.key)));
        v.retain(|k| *k != self.key());
        v.sort();
        v.dedup();
        v
    }

    /// The circle as the store kept it (ignored unless this computer is in it).
    pub fn set_circle(&mut self, entries: &[Signed]) -> bool {
        let me = self.key();
        match Circle::from_entries(entries) {
            Ok(c) if c.is_member(&me) => {
                self.circle = Some(c);
                true
            }
            _ => false,
        }
    }

    /// `key` is a remote: a linked device that is never a circle member ([`DeviceKind::Remote`]).
    pub fn is_remote(&self, key: &KeyId) -> bool {
        self.devices
            .iter()
            .any(|d| &d.key == key && d.kind == DeviceKind::Remote)
    }

    /// A remote whose grant ended (`expires_at` passed).
    fn remote_expired(&self, key: &KeyId, now: i64) -> bool {
        self.devices.iter().any(|d| {
            &d.key == key && d.kind == DeviceKind::Remote && d.expires_at.is_some_and(|t| now >= t)
        })
    }

    /// Close a remote link: it ends here at once; the other side hears it when it is next online.
    fn close_remote(&mut self, key: &KeyId, now: i64) {
        self.devices.retain(|d| &d.key != key);
        if self.parting.len() < MAX_PARTING {
            self.parting
                .push_back((*key, unlink_frame(&self.id, key, now)));
        }
        self.forget(key);
        self.events.push(SocialEvent::Unlinked { key: *key });
    }

    /// Remote links whose 30 days are up end now.
    fn expire_remotes(&mut self, now: i64) {
        let expired: Vec<KeyId> = self
            .devices
            .iter()
            .filter(|d| d.kind == DeviceKind::Remote && d.expires_at.is_some_and(|t| now >= t))
            .map(|d| d.key)
            .collect();
        for k in expired {
            self.close_remote(&k, now);
        }
    }

    /// The person said yes to another computer's device code here: link it and add it to the circle (founded here,
    /// named `me`, when there is none). Every member online hears the circle. A remote is linked with its expiry
    /// (30 days from the yes) and never a circle entry.
    pub fn admit_device(&mut self, d: DeviceLink, me: &str, now: i64) -> bool {
        if d.kind == DeviceKind::Remote {
            if self.circle.as_ref().is_some_and(|c| c.is_member(&d.key)) {
                return false;
            }
            let mut d = d;
            if d.expires_at.is_none() {
                d.expires_at = Some(now + REMOTE_TTL_MS);
            }
            return self.link_device(d);
        }
        let (key, name) = (d.key, d.name.clone());
        let before = self.device_keys();
        if !self.link_device(d) {
            return false;
        }
        let id = self.id.clone();
        let c = self
            .circle
            .get_or_insert_with(|| Circle::found(&id, me, now));
        if c.add(&id, key, &name, now).is_err() {
            return false;
        }
        self.circle_changed(before);
        true
    }

    /// Name this computer's device id in the memory log in the circle, once (MEMORY-SYNC S7: its heads count only as
    /// this key's). True when the circle changed; every member online hears it.
    pub fn bind_device(&mut self, device: &str, now: i64) -> bool {
        let before = self.device_keys();
        let id = self.id.clone();
        if !self
            .circle
            .as_mut()
            .is_some_and(|c| c.bind(&id, device, now) == Ok(true))
        {
            return false;
        }
        self.circle_changed(before);
        true
    }

    /// Send the circle to `to`, or to every other computer online.
    fn share_circle(&mut self, to: Option<KeyId>) {
        let Some(c) = &self.circle else { return };
        let frame = SocialFrame::Circle {
            entries: c.entries().to_vec(),
        };
        let to = match to {
            Some(k) => vec![k],
            None => self
                .device_keys()
                .into_iter()
                .filter(|k| self.online.contains(k))
                .collect(),
        };
        for k in to {
            self.queue(k, &frame);
        }
    }

    /// After the circle changed: links to removed computers end (every link, when this one was removed), computers
    /// that left are forgotten and reported, new ones get the profile, and every member online gets the circle.
    fn circle_changed(&mut self, before: Vec<KeyId>) {
        let me = self.key();
        match self.circle.take() {
            Some(c) if !c.is_member(&me) => {
                if let Some(by) = c.remover_of(&me) {
                    let name = (self.names.get(&by).cloned())
                        .or_else(|| {
                            (self.devices.iter())
                                .find(|d| d.key == by)
                                .map(|d| d.name.clone())
                        })
                        .or_else(|| c.members().find(|m| m.key == by).map(|m| m.name.clone()))
                        .unwrap_or_else(|| by.short());
                    let took = c.taken_by(&by, &me);
                    self.events.push(SocialEvent::EndedThere {
                        key: by,
                        name,
                        took,
                    });
                } else if c.removed_by_another(&me) {
                    self.events.push(SocialEvent::EndedThere {
                        key: me,
                        name: String::new(),
                        took: vec![],
                    });
                }
                // Only the links with the person's computers end, as when the account's list says so
                // ([`Social::drop_circle`]): a server linked over SSH is no part of the circle.
                self.devices.retain(|d| d.kind != DeviceKind::Computer)
            }
            Some(c) => {
                self.devices.retain(|d| {
                    !c.was_removed(&d.key) && !(d.kind == DeviceKind::Remote && c.is_member(&d.key))
                });
                self.circle = Some(c);
            }
            None => {}
        }
        let now = self.device_keys();
        for k in before.iter().filter(|k| !now.contains(k)) {
            if !self.may_see(k) {
                self.forget(k);
            }
            self.events.push(SocialEvent::Unlinked { key: *k });
        }
        let new: Vec<KeyId> = now
            .into_iter()
            .filter(|k| !before.contains(k) && self.online.contains(k))
            .collect();
        for k in new {
            self.send_profile_to(k);
            self.send_blobs(k);
            self.send_folder(k);
        }
        self.share_circle(None);
        self.events.push(SocialEvent::Circle);
    }

    /// Link another computer of this person (after its device code was approved on the always-on one). Profile and
    /// presence flow as for a friend. False for this machine's own key, a bad name, or too many links.
    pub fn link_device(&mut self, d: DeviceLink) -> bool {
        let name_ok = !d.name.trim().is_empty() && plain_line(&d.name, MAX_NAME_CHARS);
        if d.key == self.key() || !name_ok {
            return false;
        }
        self.parting.retain(|(k, _)| *k != d.key);
        if let Some(old) = self.devices.iter_mut().find(|x| x.key == d.key) {
            *old = d;
            return true;
        }
        if self.devices.len() >= MAX_DEVICES {
            return false;
        }
        let k = d.key;
        self.devices.push(d);
        if self.online.contains(&k) {
            self.send_profile_to(k);
            self.send_blobs(k);
            self.send_folder(k);
        }
        true
    }

    /// Remove a device link here at once, and tell the other computer with a signed `Unlink` (now if it is online,
    /// else when it next is). Returns whether there was one.
    pub fn unlink_device(&mut self, key: &KeyId, now: i64) -> bool {
        self.unlink_device_seen(key, vec![], now)
    }

    /// [`Social::unlink_device`], naming in the circle how far this computer holds the removed one's chains of notes
    /// (`seen`): what it wrote up to there still syncs, nothing after. False, with the link kept, when the circle did
    /// not take the removal of one of its members (the circle is full, say): nothing is reported as removed.
    pub fn unlink_device_seen(&mut self, key: &KeyId, seen: Vec<Mark>, now: i64) -> bool {
        let keys = self.device_keys();
        let id = self.id.clone();
        // The circle first: only a removal it took ends the link of a member.
        let circled = match (self.circle.as_mut()).map(|c| c.remove(&id, key, seen, now)) {
            Some(Err(_)) => return false,
            took => took == Some(Ok(true)),
        };
        let before = self.devices.len();
        self.devices.retain(|d| &d.key != key);
        let linked = before != self.devices.len();
        if !linked && !circled {
            return false;
        }
        if linked && self.parting.len() < MAX_PARTING {
            self.parting
                .push_back((*key, unlink_frame(&self.id, key, now)));
        }
        if circled {
            // Removed everywhere: every member hears it, and the removed computer too when it is next online.
            let frame = self.circle.as_ref().map(|c| SocialFrame::Circle {
                entries: c.entries().to_vec(),
            });
            if let Some(b) = frame.and_then(|f| crate::json_to_vec(&f).ok()) {
                if self.parting.len() < MAX_PARTING {
                    self.parting.push_back((*key, b));
                }
            }
            self.circle_changed(keys);
            self.events
                .retain(|e| !matches!(e, SocialEvent::Unlinked { key: k } if k == key));
        }
        if !self.may_see(key) {
            self.forget(key);
        }
        true
    }

    /// This computer left its circle without a removal it could sign (the account revoked it, so the circle already
    /// carries its remove): every computer link ends and nothing is sent — a removed member's frames count for
    /// nothing anyway. The ended links come back so the store can drop the chats with them.
    pub fn leave_circle(&mut self) -> Vec<KeyId> {
        if let Some(c) = self.circle.as_ref() {
            if !(self.left.iter()).any(|l| l == c.id()) && self.left.len() < 16 {
                self.left.push(c.id().to_string());
            }
        }
        self.drop_circle()
    }

    /// This computer learned somewhere other than its circle that another computer removed it (the person's account
    /// list): the circle and every computer link end, as if the circle had said so, and nothing is sent. The circle is
    /// not left for good, as [`Social::leave_circle`] leaves it: the person's yes on another computer brings this one
    /// back into it. The ended links come back so the store can drop the chats with them.
    pub fn drop_circle(&mut self) -> Vec<KeyId> {
        let ended: Vec<KeyId> = (self.devices.iter())
            .filter(|d| d.kind == DeviceKind::Computer)
            .map(|d| d.key)
            .collect();
        self.circle = None;
        self.devices.retain(|d| d.kind != DeviceKind::Computer);
        for k in &ended {
            if !self.may_see(k) {
                self.forget(k);
            }
        }
        ended
    }

    /// 1020: the removal of `key` cannot go in because the circle is at its cap (`CircleError::Full`). Only then may
    /// this computer start again without it.
    pub fn removal_needs_restart(&self, key: &KeyId) -> bool {
        let me = self.key();
        *key != me
            && (self.circle.as_ref()).is_some_and(|c| {
                let full = c.entries().len() >= crate::circle::MAX_ENTRIES;
                full && c.is_member(&me) && c.is_member(key)
            })
    }

    /// 1020: what [`Social::restart_circle_without`] would do, with nothing changed, so the store is written first:
    /// the new circle, the id of the one left, and the direct links that end. None unless
    /// [`Social::removal_needs_restart`].
    pub fn restart_plan(&self, key: &KeyId, now: i64) -> Option<(Circle, String, Vec<KeyId>)> {
        let me = self.key();
        let old = (self.circle.as_ref()).filter(|_| self.removal_needs_restart(key))?;
        let name = &old.members().find(|m| m.key == me)?.name;
        // Every direct computer link ends, not only `key`'s: a circle of one adopts a fresh circle from any linked
        // computer that names it a member, and merges what one sends. A remote stays: it may
        // only prompt and answer, never send a circle.
        let ended = (self.devices.iter())
            .filter(|d| d.kind == DeviceKind::Computer || &d.key == key)
            .map(|d| d.key)
            .collect();
        let new = Circle::found(&self.id, name, now);
        Some((new, old.id().to_string(), ended))
    }

    /// 1020: start again without `key`, whose removal the full circle cannot take: a new circle of this computer
    /// alone, every direct computer link ended (each hears it), and the old circle never taken back. Every other
    /// computer of the person pairs again to join. False, with nothing changed, unless
    /// [`Social::removal_needs_restart`].
    pub fn restart_circle_without(&mut self, key: &KeyId, now: i64) -> bool {
        let Some((new, gone, ended)) = self.restart_plan(key, now) else {
            return false;
        };
        let before = self.device_keys();
        self.left.push(gone);
        self.circle = Some(new);
        self.devices.retain(|d| !ended.contains(&d.key));
        for k in ended {
            if self.parting.len() < MAX_PARTING {
                self.parting.push_back((k, unlink_frame(&self.id, &k, now)));
            }
        }
        self.circle_changed(before);
        self.events
            .retain(|e| !matches!(e, SocialEvent::Unlinked { key: k } if k == key));
        true
    }

    /// 1020: the circles this computer left by starting again, for the store.
    pub fn left_circles(&self) -> &[String] {
        &self.left
    }

    /// 1020: the left circles as the store kept them.
    pub fn set_left_circles(&mut self, ids: Vec<String>) {
        self.left = ids;
    }

    /// Computers an unlink frame still waits for: they stay reachable until it has gone (17d).
    pub fn parting_keys(&self) -> Vec<KeyId> {
        let mut v: Vec<KeyId> = self.parting.iter().map(|(k, _)| *k).collect();
        v.dedup();
        v
    }

    /// The computers whose pairing this one still holds (879); an unlink from one of them may be stamped up to a device code's life early.
    pub fn set_held(&mut self, keys: impl IntoIterator<Item = KeyId>) {
        self.held = keys.into_iter().collect();
    }

    /// Queue an unlink for `key` without a link: one the last run of the app had not sent yet, or this computer's no
    /// to `key`, which linked it on its yes while this one never linked back (840). Only a no (`no`) is signed as one,
    /// so `key` takes this computer out of the circle it added it to (856); a removal ends only the link (757).
    pub fn part(&mut self, key: &KeyId, at: i64, no: bool) {
        if *key != self.key()
            && !self.is_device(key)
            && !self.parting.iter().any(|(k, _)| k == key)
            && self.parting.len() < MAX_PARTING
        {
            self.parting
                .push_back((*key, signed_unlink(&self.id, key, at, no)));
            // A removal from the circle waits with its circle frame too, as `unlink_device_seen` queued it (927).
            let removed = self.circle.as_ref().filter(|c| !no && c.was_removed(key));
            let frame = removed.map(|c| SocialFrame::Circle {
                entries: c.entries().to_vec(),
            });
            if let Some(b) = frame.and_then(|f| crate::json_to_vec(&f).ok()) {
                if self.parting.len() < MAX_PARTING {
                    self.parting.push_back((*key, b));
                }
            }
        }
    }

    /// Tell the linked computer `to` the mode this person is in for the prompt `message_id` (false: not linked). The app
    /// sends none: the mode, model and place ride in the prompt's signed `PilotEnvelope`, where nothing can race them.
    /// Kept for the link's frame rules, which take it from a linked computer or remote and nobody else.
    pub fn device_ask(
        &mut self,
        to: KeyId,
        message_id: &str,
        mode: sequence_core::approval::Mode,
    ) -> bool {
        if !self.device_ask_sendable(&to, message_id) {
            return false;
        }
        let f = SocialFrame::DeviceAsk {
            message_id: message_id.into(),
            mode,
            model: None,
            effort: None,
            place: DevicePlace::default(),
        };
        self.queue(to, &f);
        true
    }

    /// Whether [`Social::device_ask`] takes an ask for `to` with `message_id`: a linked computer that is not a
    /// remote, and an id the frame allows.
    pub fn device_ask_sendable(&self, to: &KeyId, message_id: &str) -> bool {
        self.is_device(to) && !self.is_remote(to) && device_id_ok(message_id)
    }

    /// Whether a frame for `to` leaves now: it is online and the outbox has room (else `queue` drops it unsent).
    pub fn can_send(&self, to: &KeyId) -> bool {
        self.online.contains(to) && self.out.len() < OUT_QUEUE
    }

    pub fn device_stop(&mut self, to: KeyId, chat: &str, run: &str, message: &str) -> bool {
        if !self.is_device(&to)
            || self.is_remote(&to)
            || ![chat, run, message].iter().all(|v| device_id_ok(v))
            || !self.can_send(&to)
        {
            return false;
        }
        self.queue(
            to,
            &SocialFrame::DeviceStop {
                chat_id: chat.into(),
                run: run.into(),
                message_id: message.into(),
            },
        );
        true
    }

    /// Answer an approval of a run this computer started on the linked computer `to` (false: not linked, a bad id, or
    /// it cannot leave now: offline or the outbox full).
    pub fn device_answer(
        &mut self,
        to: KeyId,
        chat_id: &str,
        run: &str,
        id: &str,
        allow: bool,
    ) -> bool {
        if !self.is_device(&to)
            || self.is_remote(&to)
            || ![chat_id, run, id].iter().all(|x| device_id_ok(x))
            || !self.can_send(&to)
        {
            return false;
        }
        let f = SocialFrame::DeviceAnswer {
            chat_id: chat_id.into(),
            run: run.into(),
            id: id.into(),
            allow,
        };
        self.queue(to, &f);
        true
    }

    pub fn is_teammate(&self, key: &KeyId) -> bool {
        (self.teams.values().flatten())
            .chain(self.moved_from.values().flatten())
            .any(|t| &t.key == key)
    }

    /// May `key` see this person's profile? Friends, teammates and linked computers only; a remote is sent nothing
    /// but the link's chat frames (no profile, pictures, presence, teams or circle entries).
    pub fn may_see(&self, key: &KeyId) -> bool {
        *key != self.key()
            && !self.is_remote(key)
            && (self.is_friend(key) || self.is_teammate(key) || self.is_device(key))
    }

    /// Everyone in `people` (a chat's people keys) may see this person's activity.
    pub fn all_may_see<'a>(&self, people: impl IntoIterator<Item = &'a KeyId>) -> bool {
        people
            .into_iter()
            .all(|k| *k == self.key() || self.may_see(k))
    }

    /// A friend now (a friend code was accepted on one side or the other). Sends them the profile if online.
    pub fn add_friend(&mut self, f: Friend) -> bool {
        if f.key == self.key() || self.friends.len() >= MAX_FRIENDS {
            return false;
        }
        if let Some(old) = self.friends.iter_mut().find(|x| x.key == f.key) {
            *old = f;
            return true;
        }
        let k = f.key;
        self.friends.push(f);
        if self.online.contains(&k) {
            self.send_profile_to(k);
        }
        true
    }

    /// Not a friend any more: nothing more goes to them, and their profile is forgotten here.
    pub fn remove_friend(&mut self, key: &KeyId) -> bool {
        let before = self.friends.len();
        self.friends.retain(|f| &f.key != key);
        if !self.may_see(key) {
            self.forget(key);
        }
        before != self.friends.len()
    }

    /// This computer is out of `team` without having been removed, and the team's owner is another of this person's
    /// computers: the owner's place moved from here (`TeamOp::MoveHost`). It hands the move over to the team's people,
    /// who take a chain only from a key they know.
    pub fn hands_over(&self, team: &Team) -> bool {
        let me = self.key();
        !team.deleted
            && team.person_by_key(&me).is_none()
            && !team.removed.contains(&me)
            && team.owner().is_some_and(|o| self.is_device(&o.key))
    }

    /// The people of a team this person is in (from the team's chain), replacing what was known for that team; while
    /// this computer [hands over](Social::hands_over) a move, the team's people but the person's own new computer.
    pub fn set_team(&mut self, team: &Team) {
        let me = self.key();
        let moved = self.hands_over(team);
        if team.deleted || (team.person_by_key(&me).is_none() && !moved) {
            self.leave_team(&team.id);
            return;
        }
        let before: Vec<KeyId> = self.teammates().iter().map(|t| t.key).collect();
        let people: Vec<Teammate> = team
            .people
            .iter()
            .filter(|p| p.key != me && !(moved && self.is_device(&p.key)))
            .map(|p| Teammate {
                key: p.key,
                person_id: p.id.clone(),
                name: p.name.clone(),
                team_id: team.id.clone(),
            })
            .collect();
        self.teams.insert(team.id.clone(), people);
        for k in before {
            if !self.may_see(&k) {
                self.forget(&k);
            }
        }
        let new: Vec<KeyId> = self
            .teammates()
            .iter()
            .map(|t| t.key)
            .filter(|k| self.online.contains(k))
            .collect();
        for k in new {
            self.send_profile_to(k);
        }
    }

    /// The computers people's places in team `team_id` moved from that this computer, the team's host, still reaches:
    /// one asked for its move and waits for the chain that made it. The app gives those of the hand-over only
    /// (`TeamOp::MoveHost`); this person's own computers and keys of no team here are left out.
    pub fn set_moved_from(&mut self, team_id: &str, people: Vec<Teammate>) {
        let me = self.key();
        let people: Vec<Teammate> = (people.into_iter())
            .filter(|t| t.key != me && !self.is_device(&t.key) && t.team_id == team_id)
            .take(MAX_MOVED)
            .collect();
        if self.moved_from.get(team_id).is_some_and(|l| *l == people) {
            return;
        }
        let before = self.moved_from.remove(team_id).unwrap_or_default();
        if !people.is_empty() && self.teams.contains_key(team_id) {
            self.moved_from.insert(team_id.into(), people);
        }
        for t in before {
            if !self.may_see(&t.key) {
                self.forget(&t.key);
            }
        }
    }

    pub fn leave_team(&mut self, team_id: &str) {
        let gone: Vec<KeyId> = (self.teams.remove(team_id).unwrap_or_default().into_iter())
            .chain(self.moved_from.remove(team_id).unwrap_or_default())
            .map(|t| t.key)
            .collect();
        for k in gone {
            if !self.may_see(&k) {
                self.forget(&k);
            }
        }
    }

    fn forget(&mut self, key: &KeyId) {
        self.seen.remove(key);
        self.out.retain(|(to, _)| to != key);
        self.devblob.forget(key);
        self.folders.remove(key);
        self.forms.remove(key);
        self.names.remove(key);
    }

    /// The profile of a friend or teammate, as they last sent it.
    pub fn profile_of(&self, key: &KeyId) -> Option<&Profile> {
        self.seen.get(key)?.profile.as_ref()
    }

    pub fn presence_of(&self, key: &KeyId) -> Option<&PresenceUpdate> {
        self.seen.get(key)?.presence.as_ref()
    }

    pub fn picture_of(&self, key: &KeyId) -> Option<&[u8]> {
        self.seen.get(key)?.picture.as_deref()
    }

    pub fn invitations(&self) -> &[ChatInvitation] {
        &self.invitations
    }

    /// The person answered an invitation (accepted or not): it leaves the list.
    pub fn take_invitation(&mut self, chat_id: &str) -> Option<ChatInvitation> {
        let i = self.invitations.iter().position(|i| i.chat_id == chat_id)?;
        Some(self.invitations.remove(i))
    }

    pub fn take_events(&mut self) -> Vec<SocialEvent> {
        std::mem::take(&mut self.events)
    }

    /// A new profile (name, status, activity, picture). Goes to every friend and teammate online now.
    pub fn set_profile(
        &mut self,
        profile: Profile,
        picture: Option<&[u8]>,
    ) -> Result<(), ProfileError> {
        let profile = with_picture(profile, picture)?;
        self.signed = profile.sign(&self.id);
        self.presence = PresenceUpdate {
            status: profile.status,
            activity: profile.activity.clone(),
            at: profile.updated_at,
        };
        self.picture = picture.map(<[u8]>::to_vec);
        self.profile = profile;
        let to: Vec<KeyId> = self.audience_online();
        for k in to {
            self.send_profile_to(k);
        }
        Ok(())
    }

    /// Status and activity only: a small signed frame to every friend and teammate online now.
    pub fn set_presence(
        &mut self,
        status: Status,
        activity: Option<&str>,
        now: i64,
    ) -> Result<(), ProfileError> {
        let activity = activity.map(|a| a.trim().to_string());
        if let Some(a) = &activity {
            if !plain_line(a, MAX_ACTIVITY_CHARS) {
                return Err(ProfileError::Activity);
            }
        }
        self.presence = PresenceUpdate {
            status,
            activity: activity.clone(),
            at: now.max(self.presence.at + 1),
        };
        self.profile.status = status;
        self.profile.activity = activity;
        self.profile.updated_at = self.presence.at;
        self.signed = self.profile.sign(&self.id);
        let frame = SocialFrame::Presence {
            presence: Signed::make(
                &self.id,
                PRESENCE_DOMAIN,
                crate::json_to_string(&self.presence).unwrap_or_default(),
            ),
        };
        for k in self.audience_online() {
            self.queue(k, &frame);
        }
        Ok(())
    }

    /// Where this machine can be reached; friends online now hear it (sealed).
    pub fn set_addr(&mut self, addr: PeerAddr) {
        if self.addr.as_ref() == Some(&addr) {
            return;
        }
        self.addr = Some(addr.clone());
        let frame = SocialFrame::Address { addr };
        for k in self.audience_online() {
            self.queue(k, &frame);
        }
    }

    /// Invite a friend or teammate into a chat (the host was told with `MemberOp::AddKnown`). Refused for anyone
    /// else: a stranger comes in only with an invitation code.
    pub fn invite(&mut self, inv: &ChatInvitation) -> Result<(), &'static str> {
        if !self.may_see(&inv.to) {
            return Err("only a friend or teammate can be invited directly");
        }
        let frame = SocialFrame::Invitation {
            invitation: inv.sign(&self.id),
        };
        self.queue(inv.to, &frame);
        Ok(())
    }

    fn audience_online(&self) -> Vec<KeyId> {
        let mut v: Vec<KeyId> = self
            .online
            .iter()
            .copied()
            .filter(|k| self.may_see(k))
            .collect();
        v.sort();
        v
    }

    fn queue(&mut self, to: KeyId, frame: &SocialFrame) {
        // Defense in depth: nothing is ever queued for someone who may not see it.
        if !self.may_see(&to) || self.out.len() >= OUT_QUEUE {
            return;
        }
        if let Ok(b) = crate::json_to_vec(frame) {
            self.out.push_back((to, b));
        }
    }

    fn send_profile_to(&mut self, to: KeyId) {
        let p = SocialFrame::Profile {
            profile: self.signed.clone(),
        };
        self.queue(to, &p);
        if let Some(a) = self.addr.clone() {
            self.queue(to, &SocialFrame::Address { addr: a });
        }
    }

    pub fn on_link(&mut self, ev: LinkEvent) {
        match ev {
            LinkEvent::PeerUp(k) => {
                self.online.insert(k);
                if self.may_see(&k) {
                    self.send_profile_to(k);
                }
                if self.is_device(&k) {
                    self.share_circle(Some(k));
                    self.send_blobs(k);
                    self.send_folder(k);
                }
            }
            LinkEvent::PeerDown(k) => {
                self.online.remove(&k);
                self.went_down(k);
            }
            // Dial failed but frames are retained: still not online for sends that need a live path.
            LinkEvent::PeerDegraded(k) => {
                self.online.remove(&k);
            }
            LinkEvent::Down => {
                for k in std::mem::take(&mut self.online) {
                    self.went_down(k);
                }
            }
            LinkEvent::Up => {}
        }
    }

    /// One frame from `from` (the key the transport proved).
    pub fn handle(&mut self, from: KeyId, bytes: &[u8], now: i64) {
        let drop = |why| SocialEvent::Dropped { from, why };
        if self.remote_expired(&from, now) {
            self.events.push(drop("pair again"));
            self.close_remote(&from, now);
            return;
        }
        let remote = self.is_remote(&from);
        let expected = self.expected.values().any(|k| *k == from);
        if !remote && !self.may_see(&from) && !expected {
            if self.awaited.contains(&from) && bytes.len() <= MAX_SOCIAL_FRAME {
                if self.early.len() >= MAX_EARLY {
                    self.early.pop_front();
                }
                self.early.push_back((from, bytes.to_vec()));
                return;
            }
            self.events.push(drop("not a friend or teammate"));
            return;
        }
        if bytes.len() > MAX_SOCIAL_FRAME {
            self.events.push(drop("too large"));
            return;
        }
        let Ok(frame) = crate::json_from_slice::<SocialFrame>(bytes) else {
            self.events.push(drop("malformed"));
            return;
        };
        if remote
            && !matches!(
                frame,
                SocialFrame::DeviceAsk { .. }
                    | SocialFrame::DeviceAnswer { .. }
                    | SocialFrame::Unlink { .. }
            )
        {
            self.events
                .push(drop("a remote may only prompt and answer"));
            return;
        }
        if !remote && !self.may_see(&from) && !matches!(frame, SocialFrame::Team { .. }) {
            // A team host this machine waits for sends its chain, and nothing else is taken from it yet.
            self.events.push(drop("not a friend or teammate"));
            return;
        }
        match frame {
            SocialFrame::Team { entries } => {
                if entries.is_empty() {
                    self.events.push(drop("malformed"));
                    return;
                }
                self.events.push(SocialEvent::Team { from, entries });
            }
            SocialFrame::TeamRequest { request } => {
                // Only a teammate, and only for itself: the request's signer is the machine that sent it.
                if !self.is_teammate(&from) || request.key != from {
                    self.events.push(drop("bad team request"));
                    return;
                }
                self.events.push(SocialEvent::TeamRequest { from, request });
            }
            SocialFrame::TeamHeld { team_id, len, of } => {
                // The person's own computers say what they hold too (the new host of a move is in its team) and pass
                // on what a teammate said; a teammate speaks only for itself.
                let sayer = match of {
                    Some(_) => self.is_device(&from),
                    None => self.is_teammate(&from) || self.is_device(&from),
                };
                if !sayer || team_id.is_empty() || team_id.len() > 64 {
                    self.events.push(drop("bad team answer"));
                    return;
                }
                let key = of.unwrap_or(from);
                self.events.push(SocialEvent::TeamHeld {
                    from,
                    key,
                    team_id,
                    len,
                });
            }
            SocialFrame::PlaceMove { request } => {
                // Only a teammate, and only for itself, as a team request.
                if !self.is_teammate(&from) || request.key != from {
                    self.events.push(drop("bad place move"));
                    return;
                }
                self.events.push(SocialEvent::PlaceMove { from, request });
            }
            SocialFrame::TeamChats { team_id, chats } => {
                let ok = !team_id.is_empty()
                    && team_id.len() <= 64
                    && chats.len() <= MAX_TEAM_CHATS
                    && chats.iter().all(|c| {
                        !c.chat_id.is_empty()
                            && c.chat_id.len() <= 64
                            && c.chat_id.chars().all(|x| {
                                x.is_ascii_alphanumeric()
                                    || matches!(x, '-' | '_' | '.' | ':' | '@')
                            })
                            && plain_line(&c.title, 200)
                    });
                if !ok || !self.is_teammate(&from) {
                    self.events.push(drop("bad team chat list"));
                    return;
                }
                self.events.push(SocialEvent::TeamChats {
                    from,
                    team_id,
                    chats,
                });
            }
            SocialFrame::Profile { profile } => match Profile::open(&profile, &from) {
                Ok(p) => {
                    // A computer's first profile here means it just linked this one: it may have missed the circle.
                    if self.is_device(&from) && self.profile_of(&from).is_none() {
                        self.share_circle(Some(from));
                    }
                    // A stamp far ahead would freeze this record past a reinstall (873): drop it, as peer chats do.
                    if crate::host::ahead(p.updated_at, now) {
                        self.events.push(drop("profile dated ahead"));
                        return;
                    }
                    let seen = self.seen.entry(from).or_default();
                    if seen
                        .profile
                        .as_ref()
                        .is_some_and(|o| o.updated_at >= p.updated_at)
                    {
                        return;
                    }
                    let want = p.pfp.as_ref().and_then(|pic| {
                        let have = seen.profile.as_ref().and_then(|o| o.pfp.as_ref());
                        let same =
                            have.is_some_and(|h| h.hash == pic.hash) && seen.picture.is_some();
                        (!same).then(|| pic.hash.clone())
                    });
                    if want.is_some() || p.pfp.is_none() {
                        seen.picture = None;
                    }
                    seen.presence = Some(PresenceUpdate {
                        status: p.status,
                        activity: p.activity.clone(),
                        at: p.updated_at,
                    });
                    seen.profile = Some(p);
                    self.events.push(SocialEvent::Profile { key: from });
                    if let Some(hash) = want {
                        self.queue(from, &SocialFrame::PictureWant { hash });
                    }
                }
                Err(_) => self.events.push(drop("profile does not verify")),
            },
            SocialFrame::Presence { presence } => match PresenceUpdate::open(&presence, &from) {
                Some(u) => {
                    if crate::host::ahead(u.at, now) {
                        self.events.push(drop("presence dated ahead"));
                        return;
                    }
                    let seen = self.seen.entry(from).or_default();
                    if seen.presence.as_ref().is_some_and(|o| o.at >= u.at) {
                        return;
                    }
                    if let Some(p) = seen.profile.as_mut() {
                        p.status = u.status;
                        p.activity = u.activity.clone();
                    }
                    seen.presence = Some(u.clone());
                    self.events.push(SocialEvent::Presence {
                        key: from,
                        update: u,
                    });
                }
                None => self.events.push(drop("presence does not verify")),
            },
            SocialFrame::PictureWant { hash } => {
                let mine = self.profile.pfp.as_ref().is_some_and(|p| p.hash == hash);
                if let (true, Some(bytes)) = (mine, self.picture.clone()) {
                    let ct = self.profile.pfp.as_ref().map(|p| p.content_type.clone());
                    let frame = SocialFrame::Picture {
                        hash,
                        content_type: ct.unwrap_or_default(),
                        data: base64::engine::general_purpose::STANDARD.encode(bytes),
                    };
                    self.queue(from, &frame);
                }
            }
            SocialFrame::Picture {
                hash,
                content_type,
                data,
            } => {
                let expected = self
                    .seen
                    .get(&from)
                    .and_then(|s| s.profile.as_ref())
                    .and_then(|p| p.pfp.clone());
                let Some(pfp) =
                    expected.filter(|p| p.hash == hash && p.content_type == content_type)
                else {
                    self.events.push(drop("a picture nobody asked for"));
                    return;
                };
                let Ok(bytes) = base64::engine::general_purpose::STANDARD.decode(data) else {
                    self.events.push(drop("malformed"));
                    return;
                };
                if check_picture(&pfp.content_type, &bytes).is_err()
                    || picture_hash(&bytes) != pfp.hash
                {
                    self.events.push(drop("picture does not match its record"));
                    return;
                }
                self.seen.entry(from).or_default().picture = Some(bytes);
                self.events.push(SocialEvent::Picture { key: from });
            }
            SocialFrame::Invitation { invitation } => {
                match ChatInvitation::open(&invitation, &from, now) {
                    Some(i) if i.to == self.key() && i.expires_at > now => {
                        self.invitations.retain(|x| x.chat_id != i.chat_id);
                        if self.invitations.len() < MAX_INVITATIONS {
                            self.invitations.push(i.clone());
                            self.events.push(SocialEvent::Invitation { invitation: i });
                        }
                    }
                    _ => self.events.push(drop("invitation does not verify")),
                }
            }
            SocialFrame::WsInvite { .. }
            | SocialFrame::WsAnswer { .. }
            | SocialFrame::WsClosed { .. }
                if !self.ws_peer(&from) =>
            {
                self.events
                    .push(drop("workspace invites come from friends only"));
            }
            SocialFrame::WsInvite { invite } => {
                let since = self.friends.iter().find(|f| f.key == from).map(|f| f.since);
                match (since, WsInvite::open(&invite, &from, &self.key(), now)) {
                    // An invite made before this friendship is a replay from an earlier one.
                    (Some(since), Some(invite))
                        if invite.created_at.saturating_add(WS_SKEW_MS) >= since =>
                    {
                        self.events.push(SocialEvent::WsInvite { from, invite })
                    }
                    _ => self.events.push(drop("workspace invite does not verify")),
                }
            }
            SocialFrame::WsAnswer { answer } => match WsAnswer::open(&answer, &from) {
                Some(answer) => self.events.push(SocialEvent::WsAnswer { from, answer }),
                None => self.events.push(drop("workspace answer does not verify")),
            },
            SocialFrame::WsClosed { closed } => match WsClosed::open(&closed, &from) {
                Some(closed) => self.events.push(SocialEvent::WsClosed { from, closed }),
                None => self.events.push(drop("workspace close does not verify")),
            },
            SocialFrame::Unlink { unlink } => {
                let verified = (unlink.key == from && unlink.check(UNLINK_DOMAIN))
                    .then(|| crate::json_from_str::<Unlink>(&unlink.body).ok())
                    .flatten()
                    .filter(|u| {
                        // For this machine, and newer than the link: an old unlink replayed after a new link does nothing.
                        // A held pairing allows a device code's life of clock behind (879), no more: a week-old queued
                        // unlink does not end a fresh re-pair.
                        let slack = if self.held.contains(&from) {
                            crate::codes::DEVICE_TTL_MS
                        } else {
                            0
                        };
                        u.to == self.key()
                            && (self.devices.iter())
                                .any(|d| d.key == from && u.at >= d.since.saturating_sub(slack))
                    });
                let Some(u) = verified else {
                    self.events.push(drop("unlink does not verify"));
                    return;
                };
                // A computer the circle took in with this very link said no to it (it never linked back, so it never took
                // the circle and cannot sign its own removal): this computer removes it (856). Only the sender's own key;
                // a member from before this link, or one that linked back and then removed this computer, stays (a
                // removal ends only the link, 757).
                let since = (self.devices.iter())
                    .find(|d| d.key == from)
                    .map(|d| d.since);
                let unadopted = u.no
                    && (self.circle.as_ref())
                        .and_then(|c| c.members().find(|m| m.key == from))
                        .zip(since)
                        .is_some_and(|(m, s)| m.since >= s);
                let before = self.device_keys();
                self.devices.retain(|d| d.key != from);
                let id = self.id.clone();
                let took = (self.circle.as_mut().filter(|_| unadopted))
                    .map(|c| c.remove(&id, &from, vec![], now));
                match took {
                    Some(Ok(true)) => {
                        self.circle_changed(before);
                        return;
                    }
                    // The other computer ended the link, so it is over either way; a removal the circle did not
                    // take is said, and the computer stays a member as after a plain unlink.
                    Some(Err(_)) => (self.events).push(drop("the circle did not take the removal")),
                    _ => {}
                }
                if !self.may_see(&from) {
                    self.forget(&from);
                }
                self.events.push(SocialEvent::Unlinked { key: from });
            }
            SocialFrame::Circle { entries } => {
                if !self.is_device(&from) {
                    self.events.push(drop("not a linked computer"));
                    return;
                }
                let before = self.device_keys();
                // The members of the circle this computer is in with others: a merge that adds one is a computer that
                // joined (adopting a circle is this computer joining, and says nothing).
                let had: Option<Vec<KeyId>> = (self.circle.as_ref())
                    .filter(|c| c.members().count() > 1)
                    .map(|c| c.members().map(|m| m.key).collect());
                let (me, left) = (self.key(), &self.left);
                let adopt = |e: &[Signed]| match Circle::from_entries(e) {
                    // 1020: a circle this computer left by starting again is another circle for good.
                    Ok(c) if left.iter().any(|l| l == c.id()) => Err(CircleError::OtherCircle),
                    Ok(c) if c.is_member(&me) => Ok(c),
                    _ => Err(CircleError::NotAMember),
                };
                // A computer joins the circle of the one that admitted it, unless it has others in a circle already.
                let changed = match self.circle.as_mut() {
                    Some(c) => match c.merge(&entries) {
                        Err(CircleError::OtherCircle) if c.members().count() <= 1 => {
                            adopt(&entries).map(|n| *c = n).map(|()| true)
                        }
                        r => r,
                    },
                    None => adopt(&entries)
                        .map(|c| self.circle = Some(c))
                        .map(|()| true),
                };
                match changed {
                    Ok(true) => {
                        let joined: Vec<KeyId> = (had.zip(self.circle.as_ref()).into_iter())
                            .flat_map(|(had, c)| {
                                c.members()
                                    .map(|m| m.key)
                                    .filter(|k| !had.contains(k))
                                    .collect::<Vec<_>>()
                            })
                            .filter(|k| *k != me && !self.devices.iter().any(|d| d.key == *k))
                            .collect();
                        self.circle_changed(before);
                        // A merge that also took this computer out says nobody joined: it is no longer in that circle.
                        if self.circle.as_ref().is_some_and(|c| c.is_member(&me)) {
                            for key in joined {
                                self.events.push(SocialEvent::Joined { key });
                            }
                        }
                    }
                    // A restarted member can send an older circle without a new PeerUp here.
                    // Return the binding it missed. Equal circles need no answer.
                    Ok(false) => {
                        if self.circle.as_ref().is_some_and(|c| {
                            c.is_member(&from) && entries.len() < c.entries().len()
                        }) {
                            self.share_circle(Some(from));
                        }
                    }
                    Err(_) => self.events.push(drop("circle does not verify")),
                }
            }
            SocialFrame::DeviceAsk {
                message_id,
                mode,
                model,
                effort,
                place,
            } => {
                if !(remote || self.is_device(&from)) || !device_id_ok(&message_id) {
                    self.events.push(drop("not a linked computer"));
                    return;
                }
                // Where it runs is honoured only from the person's own circle, the computers the env channel answers:
                // a remote's ask runs in the link's own thread and work folder.
                let own = self.circle.as_ref().is_some_and(|c| c.is_member(&from));
                self.events.push(SocialEvent::DeviceAsk {
                    key: from,
                    message_id,
                    mode,
                    model: model.filter(|m| pick_ok(m)),
                    effort: effort.filter(|e| pick_ok(e)),
                    place: if own {
                        place.checked()
                    } else {
                        DevicePlace::default()
                    },
                });
            }
            SocialFrame::DeviceStop {
                chat_id,
                run,
                message_id,
            } => {
                if !self.is_device(&from)
                    || ![&chat_id, &run, &message_id]
                        .iter()
                        .all(|v| device_id_ok(v))
                {
                    self.events.push(drop("not a linked computer"));
                    return;
                }
                self.events.push(SocialEvent::DeviceStop {
                    key: from,
                    chat_id,
                    run,
                    message_id,
                });
            }
            SocialFrame::DeviceAnswer {
                chat_id,
                run,
                id,
                allow,
            } => {
                let ok = [&chat_id, &run, &id].iter().all(|x| device_id_ok(x));
                if !(remote || self.is_device(&from)) || !ok {
                    self.events.push(drop("not a linked computer"));
                    return;
                }
                self.events.push(SocialEvent::DeviceAnswer {
                    key: from,
                    chat_id,
                    run,
                    id,
                    allow,
                });
            }
            SocialFrame::Address { addr } => {
                if !addr.valid() {
                    self.events.push(drop("bad address"));
                    return;
                }
                if let Some(f) = self.friends.iter_mut().find(|f| f.key == from) {
                    f.addr = Some(addr.clone());
                }
                self.events.push(SocialEvent::Address { key: from, addr });
            }
            SocialFrame::Blobs { entries } => {
                if !self.is_device(&from) {
                    self.events.push(drop("not a linked computer"));
                    return;
                }
                if self.devblob.on_catalog(from, entries) {
                    self.events.push(SocialEvent::DeviceBlobs { key: from });
                }
            }
            SocialFrame::BlobWant { hash, offset } => {
                if !self.is_device(&from) {
                    self.events.push(drop("not a linked computer"));
                    return;
                }
                for f in self.devblob.serve(&hash, offset) {
                    self.queue(from, &f);
                }
            }
            SocialFrame::BlobData {
                hash,
                offset,
                data,
                last,
            } => {
                if !self.is_device(&from) {
                    self.events.push(drop("not a linked computer"));
                    return;
                }
                let name = self.device_name(&from);
                for out in self
                    .devblob
                    .on_data(from, &hash, offset, &data, last, &name, now)
                {
                    self.dev_out(out);
                }
            }
            SocialFrame::BlobRefused { hash } => {
                if !self.is_device(&from) {
                    self.events.push(drop("not a linked computer"));
                    return;
                }
                let name = self.device_name(&from);
                for out in self.devblob.on_refused(from, &hash, &name) {
                    self.dev_out(out);
                }
            }
            SocialFrame::DeviceFolder { folder, form, name } => {
                if remote || !self.is_device(&from) {
                    self.events.push(drop("not a linked computer"));
                    return;
                }
                let told = form.filter(|f| DEVICE_FORMS.contains(&f.as_str()));
                let reformed = match told {
                    Some(f) => self.forms.insert(from, f.clone()) != Some(f),
                    None => false,
                };
                let renamed = match name.as_deref().map(str::trim) {
                    Some(n) if name_ok(n) => {
                        self.names.insert(from, n.to_string()).as_deref() != Some(n)
                    }
                    _ => false,
                };
                let changed = reformed
                    | renamed
                    | match folder {
                        None => self.folders.remove(&from).is_some(),
                        Some(f) if plain_line(&f, MAX_FOLDER_CHARS) => {
                            let f = f.trim().to_string();
                            self.folders.insert(from, f.clone()) != Some(f)
                        }
                        Some(_) => {
                            self.events.push(drop("bad folder"));
                            false
                        }
                    };
                if changed {
                    self.events.push(SocialEvent::DeviceFolder { key: from });
                }
            }
        }
    }

    /// Send what waits; stops at a full transport (the rest waits), drops what cannot go (an offline peer gets the
    /// profile again when it comes back).
    pub fn flush(&mut self, t: &mut dyn Transport) {
        // Unlinks first, to computers online now; the rest wait for them.
        let mut wait = VecDeque::new();
        while let Some((to, bytes)) = self.parting.pop_front() {
            if !self.online.contains(&to) {
                wait.push_back((to, bytes));
                continue;
            }
            if let Err(TransportError::Full) = t.send(&Route::Peer(to), bytes.clone()) {
                wait.push_back((to, bytes));
            }
        }
        self.parting = wait;
        while let Some((to, bytes)) = self.out.front().cloned() {
            if !self.may_see(&to) {
                self.out.pop_front();
                continue;
            }
            match t.send(&Route::Peer(to), bytes) {
                Err(TransportError::Full) => return,
                _ => {
                    self.out.pop_front();
                }
            }
        }
    }

    /// A failed full-queue send must be retried, but an unlink queued for an offline peer waits for its link event.
    pub fn next_deadline(&self, now: i64) -> Option<i64> {
        let parting_ready = self
            .parting
            .iter()
            .any(|(key, _)| self.online.contains(key));
        let outgoing_ready = self
            .out
            .iter()
            .any(|(key, _)| self.online.contains(key) && self.may_see(key));
        let expiry = self
            .devices
            .iter()
            .filter(|d| d.kind == DeviceKind::Remote)
            .filter_map(|d| d.expires_at)
            .filter(|t| *t > now)
            .min();
        [
            expiry,
            (parting_ready || outgoing_ready).then(|| now.saturating_add(20)),
        ]
        .into_iter()
        .flatten()
        .min()
    }

    /// Receive everything waiting, then send what that produced.
    pub fn pump(&mut self, t: &mut dyn Transport, now: i64) -> usize {
        let mut n = 0;
        while let Some(r) = t.try_recv() {
            match r {
                Received::Frame { from, bytes } => {
                    self.handle(from, &bytes, now);
                    n += 1;
                }
                Received::Link(ev) => self.on_link(ev),
            }
        }
        self.expire_remotes(now);
        for out in self.devblob.retry(now) {
            self.dev_out(out);
        }
        self.flush(t);
        n
    }
}

fn with_picture(mut profile: Profile, picture: Option<&[u8]>) -> Result<Profile, ProfileError> {
    profile.name = profile.name.trim().into();
    profile.activity = profile.activity.map(|a| a.trim().to_string());
    match (picture, &profile.pfp) {
        (Some(bytes), Some(p)) => {
            check_picture(&p.content_type, bytes)?;
            if picture_hash(bytes) != p.hash || p.size as usize != bytes.len() {
                return Err(ProfileError::PictureHash);
            }
        }
        (None, None) => {}
        _ => return Err(ProfileError::PictureHash),
    }
    profile.validate()?;
    Ok(profile)
}

/// The record for a picture's bytes (`content_type` must match them).
pub fn pfp_for(content_type: &str, bytes: &[u8]) -> Result<Pfp, ProfileError> {
    check_picture(content_type, bytes)?;
    Ok(Pfp {
        content_type: content_type.into(),
        hash: picture_hash(bytes),
        size: bytes.len() as u32,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const PNG: [u8; 12] = [0x89, b'P', b'N', b'G', 0x0d, 0x0a, 0x1a, 0x0a, 0, 0, 0, 13];

    /// 932: a plain line refuses every class the display cleaner removes, as it refuses a bidi override, and
    /// `clean_line` removes them (the short key when nothing is left); an accented letter and an emoji stay.
    #[test]
    fn a_plain_line_refuses_what_the_display_cleaner_removes() {
        let classes = [
            '\u{202e}',
            '\u{061c}',
            '\u{2028}',
            '\u{2029}',
            '\u{2060}',
            '\u{2064}',
            '\u{206a}',
            '\u{206f}',
            '\u{3164}',
            '\u{115f}',
            '\u{ffa0}',
            '\u{e0000}',
            '\u{e0041}',
            '\u{e007f}',
            '\u{00ad}',
        ];
        for c in classes {
            let inside = format!("Ana{c}Lee");
            assert!(!plain_line(&c.to_string(), MAX_NAME_CHARS), "{c:?} alone");
            assert!(!plain_line(&inside, MAX_NAME_CHARS), "{c:?} inside");
            let p = Profile::new(&inside, 1);
            assert_eq!(p.validate(), Err(ProfileError::Name), "{c:?}");
            assert_eq!(clean_line(&inside, "ab12cd34", 80), "AnaLee", "{c:?}");
            assert_eq!(
                clean_line(&format!("{c}{c}"), "ab12cd34", 80),
                "ab12cd34",
                "{c:?}"
            );
        }
        assert!(plain_line("Jos\u{e9} \u{1f600}", MAX_NAME_CHARS));
        assert_eq!(Profile::new("Jos\u{e9} \u{1f600}", 1).validate(), Ok(()));
        assert_eq!(
            clean_line(" Jos\u{e9} \u{1f600} ", "ab12cd34", 80),
            "Jos\u{e9} \u{1f600}"
        );
    }

    /// 856: Home admitted the laptop at `T`; `relink` links it again later (a member from before that link).
    fn home_with_laptop(relink: bool) -> (Social, Identity) {
        const T: i64 = 1_000;
        let (h, l) = (Identity::from_seed(&[1; 32]), Identity::from_seed(&[2; 32]));
        let mut home = Social::new(h, Profile::new("Home", T), None).unwrap();
        let link = |since| DeviceLink {
            key: l.key(),
            name: "Laptop".into(),
            since,
            host: true,
            kind: DeviceKind::Computer,
            expires_at: None,
        };
        assert!(home.admit_device(link(T), "Home", T));
        if relink {
            assert!(home.link_device(link(T + 10)));
        }
        home.take_events();
        (home, l)
    }

    /// 856: only a signed `no` from a computer the circle took in with this very link takes it out of the circle; a
    /// plain unlink, a `no` set without its signature, or a `no` from a member from before the link ends at most the
    /// link (757), and never touches another member.
    #[test]
    fn only_a_signed_no_from_a_computer_of_this_link_leaves_the_circle() {
        let at = 1_100;
        // Whether the link ended, and whether the circle took the key out (`is_device` also counts circle members).
        let gone = |s: &Social, k: &KeyId| {
            let linked = s.devices().iter().any(|d| d.key == *k);
            (!linked, s.circle().unwrap().was_removed(k))
        };
        // The control: a signed no.
        let (mut home, l) = home_with_laptop(false);
        let hk = home.key();
        home.handle(l.key(), &signed_unlink(&l, &hk, at, true), at);
        assert_eq!(
            gone(&home, &l.key()),
            (true, true),
            "a no leaves the circle"
        );
        assert!(home.circle().unwrap().is_member(&hk), "only the sender");
        // No `no` (a removal, or an older computer): the link ends, the circle keeps it.
        let (mut home, l) = home_with_laptop(false);
        home.handle(l.key(), &unlink_frame(&l, &hk, at), at);
        assert_eq!(
            gone(&home, &l.key()),
            (true, false),
            "a removal ends only the link"
        );
        // `no` flipped on in a signed removal: the signature fails, nothing changes.
        let (mut home, l) = home_with_laptop(false);
        let plain = String::from_utf8(unlink_frame(&l, &hk, at)).unwrap();
        let flipped = plain.replace(
            &format!(r#"\"at\":{at}}}"#),
            &format!(r#"\"at\":{at},\"no\":true}}"#),
        );
        assert_ne!(flipped, plain, "the body was changed");
        home.handle(l.key(), flipped.as_bytes(), at);
        assert_eq!(
            gone(&home, &l.key()),
            (false, false),
            "a forged no does nothing"
        );
        let dropped = home
            .take_events()
            .into_iter()
            .any(|e| matches!(e, SocialEvent::Dropped { .. }));
        assert!(dropped, "a forged no is dropped");
        // A member from before this link says no to the new one: the link ends, the circle keeps it.
        let (mut home, l) = home_with_laptop(true);
        home.handle(l.key(), &signed_unlink(&l, &hk, at, true), at);
        assert_eq!(
            gone(&home, &l.key()),
            (true, false),
            "a member from before stays"
        );
    }

    #[test]
    fn pictures_are_checked_by_their_bytes_and_their_size() {
        assert!(check_picture("image/png", &PNG).is_ok());
        assert_eq!(
            check_picture("image/jpeg", &PNG),
            Err(ProfileError::PictureType),
            "a type that does not match the bytes"
        );
        assert_eq!(
            check_picture("image/svg+xml", b"<svg onload=x>"),
            Err(ProfileError::PictureType)
        );
        assert_eq!(
            check_picture("image/png", b"GIF89a......"),
            Err(ProfileError::PictureType)
        );
        let mut big = PNG.to_vec();
        big.resize(MAX_PFP_BYTES + 1, 0);
        assert_eq!(
            check_picture("image/png", &big),
            Err(ProfileError::PictureTooLarge)
        );
        assert!(check_picture("image/jpeg", &[0xff, 0xd8, 0xff, 0xe0]).is_ok());
        assert!(check_picture("image/webp", b"RIFF\x10\0\0\0WEBPVP8 ").is_ok());
    }

    #[test]
    fn a_profile_carries_its_mailbox_address_signed() {
        let id = Identity::from_seed(&[1; 32]);
        let mut p = Profile::new("Alex", 1);
        assert!(
            !p.sign(&id).body.contains("mailbox"),
            "without one it signs as an older app does"
        );
        p.mailbox = Some("https://sequence-mailbox.alex.workers.dev".into());
        let s = p.sign(&id);
        assert_eq!(Profile::open(&s, &id.key()).unwrap().mailbox, p.mailbox);
        let mut t = s.clone();
        t.body = t.body.replace("alex.workers", "eve.workers");
        assert_eq!(
            Profile::open(&t, &id.key()),
            Err(ProfileError::BadSignature)
        );
        p.mailbox = Some("http://box.example.com".into());
        assert_eq!(p.validate(), Err(ProfileError::Mailbox));
    }

    #[test]
    fn profiles_are_signed_capped_and_plain() {
        let id = Identity::from_seed(&[1; 32]);
        let mut p = Profile::new("Alex", 1);
        p.activity = Some("refactoring the parser".into());
        p.pfp = Some(pfp_for("image/png", &PNG).unwrap());
        let s = p.sign(&id);
        assert_eq!(Profile::open(&s, &id.key()), Ok(p.clone()));
        let other = Identity::from_seed(&[2; 32]).key();
        assert_eq!(
            Profile::open(&s, &other),
            Err(ProfileError::BadSignature),
            "a profile is only its signer's"
        );
        let mut t = s.clone();
        t.body = t.body.replace("Alex", "Eve!");
        assert_eq!(
            Profile::open(&t, &id.key()),
            Err(ProfileError::BadSignature)
        );
        for bad in ["", "x\u{202e}gnp.exe", &"a".repeat(MAX_NAME_CHARS + 1)] {
            let q = Profile {
                name: bad.into(),
                ..p.clone()
            };
            assert_eq!(q.validate(), Err(ProfileError::Name), "{bad:?}");
        }
        let q = Profile {
            activity: Some("line one\nline two".into()),
            ..p.clone()
        };
        assert_eq!(q.validate(), Err(ProfileError::Activity));
        assert!(Social::new(id.clone(), p.clone(), Some(&PNG)).is_ok());
        assert_eq!(
            Social::new(id.clone(), p.clone(), None).err(),
            Some(ProfileError::PictureHash),
            "a picture named in the record must come with its bytes"
        );
        let mut other_png = PNG.to_vec();
        other_png.push(1);
        assert_eq!(
            Social::new(id, p, Some(&other_png)).err(),
            Some(ProfileError::PictureHash)
        );
    }

    #[test]
    fn a_far_future_stamp_is_dropped_so_a_reinstall_is_still_heard() {
        let alex = Identity::from_seed(&[1; 32]);
        let mut bo =
            Social::new(Identity::from_seed(&[2; 32]), Profile::new("Bo", 1), None).unwrap();
        bo.friends.push(Friend {
            key: alex.key(),
            person_id: "alex".into(),
            name: "Alex".into(),
            since: 1,
            addr: None,
        });
        let now = 1_000_000_000;
        let presence = |at: i64| {
            let u = PresenceUpdate {
                status: Status::Away,
                activity: Some(format!("at {at}")),
                at,
            };
            let body = crate::json_to_string(&u).unwrap();
            crate::json_to_vec(&SocialFrame::Presence {
                presence: Signed::make(&alex, PRESENCE_DOMAIN, body),
            })
            .unwrap()
        };
        let profile = |name: &str, at: i64| {
            let profile = Profile::new(name, at).sign(&alex);
            crate::json_to_vec(&SocialFrame::Profile { profile }).unwrap()
        };
        let year = 365 * 24 * 60 * 60 * 1000;
        bo.handle(alex.key(), &profile("Far", now + year), now);
        bo.handle(alex.key(), &presence(now + year), now);
        // Reinstalled with a correct clock: both are taken.
        bo.handle(alex.key(), &profile("Alex", now + 1), now + 1);
        assert_eq!(
            bo.profile_of(&alex.key()).map(|p| p.name.as_str()),
            Some("Alex")
        );
        bo.handle(alex.key(), &presence(now + 2), now + 2);
        assert_eq!(bo.presence_of(&alex.key()).map(|u| u.at), Some(now + 2));
        // Within the bound is still taken.
        let soon = now + crate::host::AHEAD_MS;
        bo.handle(alex.key(), &profile("Soon", soon), now + 3);
        bo.handle(alex.key(), &presence(soon), now + 3);
        assert_eq!(
            bo.profile_of(&alex.key()).map(|p| p.name.as_str()),
            Some("Soon")
        );
        assert_eq!(bo.presence_of(&alex.key()).map(|u| u.at), Some(soon));
    }

    #[test]
    fn queued_unlink_retries_only_while_its_peer_is_online() {
        let id = Identity::from_seed(&[1; 32]);
        let peer = Identity::from_seed(&[2; 32]).key();
        let mut social = Social::new(id, Profile::new("Alex", 1), None).unwrap();
        social.parting.push_back((peer, vec![1]));
        assert_eq!(social.next_deadline(100), None);
        social.online.insert(peer);
        assert_eq!(social.next_deadline(100), Some(120));
        social.parting.clear();
        social.friends.push(Friend {
            key: peer,
            person_id: "bo".into(),
            name: "Bo".into(),
            since: 1,
            addr: None,
        });
        social.out.push_back((peer, vec![2]));
        assert_eq!(social.next_deadline(100), Some(120));
        social.online.remove(&peer);
        assert_eq!(social.next_deadline(100), None);
    }

    #[test]
    fn a_team_chain_is_taken_only_from_the_host_it_is_expected_from_and_nothing_else_from_it() {
        let bo = Identity::from_seed(&[2; 32]);
        let alex = Identity::from_seed(&[1; 32]);
        let eve = Identity::from_seed(&[9; 32]);
        let mut s = Social::new(bo, Profile::new("Bo", 1), None).unwrap();
        let chain = crate::json_to_vec(&SocialFrame::Team {
            entries: vec![Signed::make(&alex, b"x", "{}".into())],
        })
        .unwrap();
        // Not expected yet: dropped like any stranger's frame.
        s.handle(alex.key(), &chain, 2);
        assert!(matches!(s.take_events()[..], [SocialEvent::Dropped { .. }]));
        s.expect_team("acme", alex.key());
        s.handle(alex.key(), &chain, 3);
        assert!(
            matches!(&s.take_events()[..], [SocialEvent::Team { from, .. }] if *from == alex.key())
        );
        // From the expected host, nothing but the chain; from anyone else, not even the chain.
        let profile = crate::json_to_vec(&SocialFrame::Profile {
            profile: Profile::new("Alex", 4).sign(&alex),
        })
        .unwrap();
        s.handle(alex.key(), &profile, 4);
        s.handle(eve.key(), &chain, 4);
        let evs = s.take_events();
        assert_eq!(evs.len(), 2);
        assert!(
            evs.iter().all(|e| matches!(e, SocialEvent::Dropped { .. })),
            "{evs:?}"
        );
        assert!(s.profile_of(&alex.key()).is_none());
        s.forget_expected("acme");
        s.handle(alex.key(), &chain, 5);
        assert!(matches!(s.take_events()[..], [SocialEvent::Dropped { .. }]));
    }

    /// A teammate answers a chain with how much of it it holds; the team's host hears that only from a teammate, and
    /// only for a team named plainly. What one teammate holds is passed on only by one of the person's own computers.
    #[test]
    fn a_teammate_says_how_much_of_the_chain_it_holds_and_only_a_teammate_is_heard() {
        let alex = Identity::from_seed(&[1; 32]);
        let bo = Identity::from_seed(&[2; 32]);
        let eve = Identity::from_seed(&[9; 32]);
        let ack = |id: &Identity| crate::Consent::acknowledge(id, 1);
        let mut log =
            crate::team::TeamLog::create(&alex, &ack(&alex), "acme", "Acme", "alex", "Alex", 1)
                .unwrap();
        let inv = crate::team::TeamLog::request(
            &alex,
            "acme",
            crate::team::TeamOp::Invite {
                code_hash: crate::roster::invite_hash("c1"),
                expires_at: 100,
                role: crate::team::TeamRole::Member,
            },
            2,
        );
        log.append(&alex, &inv, 2).unwrap();
        let enroll = crate::team::TeamLog::request(
            &bo,
            "acme",
            crate::team::TeamOp::Enroll {
                id: "bo".into(),
                name: "Bo".into(),
                code: "c1".into(),
            },
            3,
        );
        log.append(&alex, &enroll, 3).unwrap();
        let mut s_bo =
            Social::new(Identity::from_seed(&[2; 32]), Profile::new("Bo", 1), None).unwrap();
        s_bo.set_team(log.team());
        s_bo.send_team_held(alex.key(), "acme", 3, None);
        let sent = s_bo
            .out
            .pop_back()
            .map(|(_, b)| b)
            .expect("an answer goes out");
        let frame: SocialFrame = crate::json_from_slice(&sent).unwrap();
        assert!(
            matches!(&frame, SocialFrame::TeamHeld { team_id, len, of: None } if team_id == "acme" && *len == 3),
            "{frame:?}"
        );

        let mut s_alex = Social::new(alex, Profile::new("Alex", 1), None).unwrap();
        s_alex.set_team(log.team());
        s_alex.handle(bo.key(), &sent, 4);
        assert!(
            matches!(&s_alex.take_events()[..], [SocialEvent::TeamHeld { from, key, team_id, len }]
                if *from == bo.key() && *key == bo.key() && team_id == "acme" && *len == 3)
        );
        s_alex.handle(eve.key(), &sent, 5);
        assert!(matches!(
            s_alex.take_events()[..],
            [SocialEvent::Dropped { .. }]
        ));
        let unnamed = crate::json_to_vec(&SocialFrame::TeamHeld {
            team_id: String::new(),
            len: 1,
            of: None,
        })
        .unwrap();
        s_alex.handle(bo.key(), &unnamed, 6);
        assert!(matches!(
            s_alex.take_events()[..],
            [SocialEvent::Dropped { .. }]
        ));

        // Alex's other computer passes on what Bo holds; Bo cannot speak for anyone else.
        let relayed = crate::json_to_vec(&SocialFrame::TeamHeld {
            team_id: "acme".into(),
            len: 3,
            of: Some(bo.key()),
        })
        .unwrap();
        s_alex.handle(bo.key(), &relayed, 7);
        assert!(matches!(
            s_alex.take_events()[..],
            [SocialEvent::Dropped { .. }]
        ));
        let home = Identity::from_seed(&[4; 32]);
        assert!(s_alex.link_device(computer(home.key(), "Home", 1)));
        s_alex.handle(home.key(), &relayed, 8);
        assert!(
            matches!(&s_alex.take_events()[..], [SocialEvent::TeamHeld { from, key, len: 3, .. }]
                if *from == home.key() && *key == bo.key())
        );
        s_alex.handle(home.key(), &sent, 9);
        assert!(
            matches!(&s_alex.take_events()[..], [SocialEvent::TeamHeld { from, key, .. }]
                if *from == home.key() && *key == home.key()),
            "the person's own computer says what it holds"
        );
    }

    /// The team moved from the laptop to the studio, and the studio appends an entry of its own to that chain: the
    /// chain verifies whole, names the studio as owner, and carries the laptop's entries, as a fork by a former host
    /// would (one the team has since moved on from). A teammate or a pending enrollee that does not know the studio
    /// drops it, or it would refuse the honest chain after; the same bytes from the host the teammate holds go through.
    #[test]
    fn a_former_owner_computers_forked_chain_is_refused_by_a_teammate_that_does_not_know_it() {
        let laptop = Identity::from_seed(&[1; 32]);
        let studio = Identity::from_seed(&[5; 32]);
        let bo = Identity::from_seed(&[2; 32]);
        let carol = Identity::from_seed(&[3; 32]);
        let ack = |id: &Identity| crate::Consent::acknowledge(id, 1);
        let mut log =
            crate::team::TeamLog::create(&laptop, &ack(&laptop), "acme", "Acme", "alex", "Alex", 1)
                .unwrap();
        let inv = crate::team::TeamLog::request(
            &laptop,
            "acme",
            crate::team::TeamOp::Invite {
                code_hash: crate::roster::invite_hash("c1"),
                expires_at: 100,
                role: crate::team::TeamRole::Member,
            },
            2,
        );
        log.append(&laptop, &inv, 2).unwrap();
        let enroll = crate::team::TeamLog::request(
            &bo,
            "acme",
            crate::team::TeamOp::Enroll {
                id: "bo".into(),
                name: "Bo".into(),
                code: "c1".into(),
            },
            3,
        );
        log.append(&laptop, &enroll, 3).unwrap();
        let before = log.team().clone();
        let mv = crate::team::TeamLog::request(
            &laptop,
            "acme",
            crate::team::TeamOp::MoveHost { key: studio.key() },
            4,
        );
        log.append(&laptop, &mv, 4).unwrap();
        let fork = crate::team::TeamLog::request(
            &studio,
            "acme",
            crate::team::TeamOp::Rename {
                name: "Forked".into(),
            },
            5,
        );
        log.append(&studio, &fork, 5).unwrap();
        assert_eq!(log.team().owner().map(|o| o.key), Some(studio.key()));
        let forked = crate::json_to_vec(&SocialFrame::Team {
            entries: log.entries().to_vec(),
        })
        .unwrap();
        let dropped = |s: &mut Social| matches!(s.take_events()[..], [SocialEvent::Dropped { .. }]);

        // Bo holds the team from the laptop and has never known the studio.
        let mut s_bo = Social::new(bo, Profile::new("Bo", 1), None).unwrap();
        s_bo.set_team(&before);
        s_bo.handle(studio.key(), &forked, 6);
        assert!(
            dropped(&mut s_bo),
            "a teammate drops a chain from a key it does not know"
        );

        // Carol's team code came from the laptop: the studio is no host she waits on.
        let mut s_carol = Social::new(carol, Profile::new("Carol", 1), None).unwrap();
        s_carol.expect_team("acme", laptop.key());
        s_carol.handle(studio.key(), &forked, 6);
        assert!(
            dropped(&mut s_carol),
            "an enrollee drops a chain from a key it does not know"
        );

        // Control: the same bytes from the host Bo holds reach him.
        s_bo.handle(laptop.key(), &forked, 6);
        assert!(
            matches!(&s_bo.take_events()[..], [SocialEvent::Team { from, .. }] if *from == laptop.key()),
            "the host a teammate holds still hands a chain on"
        );
    }

    /// A code's maker connects on its yes a moment before this machine hears the yes: what it sends meanwhile is kept
    /// while it is awaited and taken once it is a friend; a maker no longer awaited and not a friend has it dropped,
    /// and a stranger's frame is dropped as always.
    #[test]
    fn an_awaited_makers_early_frames_are_taken_once_it_is_a_friend() {
        let bo = Identity::from_seed(&[2; 32]);
        let alex = Identity::from_seed(&[1; 32]);
        let eve = Identity::from_seed(&[9; 32]);
        let profile = |id: &Identity, name: &str| {
            crate::json_to_vec(&SocialFrame::Profile {
                profile: Profile::new(name, 4).sign(id),
            })
            .unwrap()
        };
        let mut s = Social::new(bo, Profile::new("Bo", 1), None).unwrap();
        s.set_awaited([alex.key()], 5);
        s.handle(alex.key(), &profile(&alex, "Alex"), 5);
        s.handle(eve.key(), &profile(&eve, "Eve"), 5);
        assert!(
            matches!(&s.take_events()[..], [SocialEvent::Dropped { from, .. }] if *from == eve.key()),
            "only the stranger's frame is dropped"
        );
        assert!(
            s.profile_of(&alex.key()).is_none(),
            "not taken before Alex counts"
        );
        s.set_awaited([alex.key()], 6);
        assert!(s.take_events().is_empty(), "still kept while awaited");
        s.add_friend(Friend {
            key: alex.key(),
            person_id: "alex".into(),
            name: "Alex".into(),
            since: 6,
            addr: None,
        });
        s.set_awaited([], 7);
        assert_eq!(
            s.profile_of(&alex.key()).map(|p| p.name.as_str()),
            Some("Alex")
        );

        // Control: a maker that never becomes a friend has what it sent dropped once the wait ends.
        let mut s =
            Social::new(Identity::from_seed(&[3; 32]), Profile::new("Cy", 1), None).unwrap();
        s.set_awaited([alex.key()], 5);
        s.handle(alex.key(), &profile(&alex, "Alex"), 5);
        s.set_awaited([], 6);
        s.add_friend(Friend {
            key: alex.key(),
            person_id: "alex".into(),
            name: "Alex".into(),
            since: 6,
            addr: None,
        });
        s.set_awaited([], 7);
        assert!(
            s.profile_of(&alex.key()).is_none(),
            "dropped when the wait ended"
        );
    }

    /// The team owner's place moved from this computer to another of the person's (`TeamOp::MoveHost`): this computer
    /// keeps the team's people as teammates and sends them the chain, so they learn the new host's key from one they
    /// know. Once it is out of a team any other way, it reaches none of them.
    #[test]
    fn the_computer_a_team_owners_place_moved_from_still_hands_the_chain_to_the_teammates() {
        use crate::team::{TeamLog, TeamOp, TeamRole};
        let laptop = Identity::from_seed(&[1; 32]);
        let (bo, home) = (Identity::from_seed(&[2; 32]), Identity::from_seed(&[4; 32]));
        let consent = crate::consent::Consent::acknowledge(&laptop, 1);
        let mut log =
            TeamLog::create(&laptop, &consent, "acme", "Acme", "alex", "Alex", 1).unwrap();
        let invite = TeamOp::Invite {
            code_hash: crate::roster::invite_hash("c"),
            expires_at: 100,
            role: TeamRole::Member,
        };
        log.append(&laptop, &TeamLog::request(&laptop, "acme", invite, 2), 2)
            .unwrap();
        let bc = crate::consent::Consent::acknowledge(&bo, 1);
        let enroll = TeamLog::enroll_request(&bo, &bc, "acme", "bo", "Bo", "c", 3).unwrap();
        log.append(&laptop, &enroll, 3).unwrap();
        let moved = TeamOp::MoveHost { key: home.key() };
        log.append(&laptop, &TeamLog::request(&laptop, "acme", moved, 4), 4)
            .unwrap();
        let sends = |s: &mut Social| {
            let before = s.out.len();
            s.send_team(bo.key(), log.entries());
            s.out.len() > before
        };
        let mut s = Social::new(laptop.clone(), Profile::new("Alex", 1), None).unwrap();
        assert!(s.link_device(computer(home.key(), "Home", 1)));
        s.set_team(log.team());
        assert!(s.hands_over(log.team()));
        assert!(s.is_teammate(&bo.key()));
        assert!(!s.is_teammate(&home.key()), "the person's own computer");
        assert!(sends(&mut s), "the chain goes to Bo");
        // Control: the same chain on a computer that is not linked to the new host is out of the team.
        let mut out = Social::new(laptop, Profile::new("Alex", 1), None).unwrap();
        out.set_team(log.team());
        assert!(!out.hands_over(log.team()));
        assert!(!out.is_teammate(&bo.key()));
        assert!(!sends(&mut out));
    }

    /// Alex's laptop asked Bo, the team host, to move Alex's place in Bo's team to home (`TeamOp::MoveHost`). The chain
    /// alone makes the laptop nobody's teammate: Bo counts it one only while the app says so (for the hand-over), so the
    /// laptop's retried request reaches him and his chain reaches the laptop, and not once the app stops or the team
    /// is gone.
    #[test]
    fn the_team_host_reaches_the_computer_a_place_left_only_while_the_app_says_so() {
        use crate::team::{TeamLog, TeamOp, TeamRole};
        let bo = Identity::from_seed(&[2; 32]);
        let (laptop, home) = (Identity::from_seed(&[1; 32]), Identity::from_seed(&[4; 32]));
        let ack = |id: &Identity| crate::consent::Consent::acknowledge(id, 1);
        let mut log = TeamLog::create(&bo, &ack(&bo), "acme", "Acme", "bo", "Bo", 1).unwrap();
        let invite = TeamOp::Invite {
            code_hash: crate::roster::invite_hash("c1"),
            expires_at: 100,
            role: TeamRole::Member,
        };
        log.append(&bo, &TeamLog::request(&bo, "acme", invite, 2), 2)
            .unwrap();
        let enroll =
            TeamLog::enroll_request(&laptop, &ack(&laptop), "acme", "alex", "Alex", "c1", 3);
        log.append(&bo, &enroll.unwrap(), 3).unwrap();
        let moved = TeamOp::MoveHost { key: home.key() };
        log.append(&bo, &TeamLog::request(&laptop, "acme", moved, 7), 7)
            .unwrap();
        let left = |team_id: &str| Teammate {
            key: laptop.key(),
            person_id: "alex".into(),
            name: "Alex".into(),
            team_id: team_id.into(),
        };
        let mut s_bo = Social::new(bo.clone(), Profile::new("Bo", 1), None).unwrap();
        s_bo.set_team(log.team());
        assert!(s_bo.is_teammate(&home.key()));
        assert!(!s_bo.is_teammate(&laptop.key()), "not from the chain alone");
        s_bo.set_moved_from("other", vec![left("other")]);
        assert!(!s_bo.is_teammate(&laptop.key()), "no team of Bo's");
        s_bo.set_moved_from("acme", vec![left("acme")]);
        assert!(
            s_bo.is_teammate(&laptop.key()),
            "the computer Alex's place left"
        );
        s_bo.set_moved_from("acme", vec![]);
        assert!(!s_bo.is_teammate(&laptop.key()), "the hand-over is over");
        s_bo.set_moved_from("acme", vec![left("acme")]);
        s_bo.leave_team("acme");
        assert!(!s_bo.is_teammate(&laptop.key()), "the team is gone");
    }

    /// A frame of a kind this build does not know (a newer build's) is dropped as malformed, nothing of it is taken,
    /// and the next frame from the same computer still goes through: an older build ignores a newer build's frames.
    #[test]
    fn a_frame_of_a_kind_this_build_does_not_know_is_dropped_and_the_next_still_goes() {
        let (bo, alex) = (Identity::from_seed(&[2; 32]), Identity::from_seed(&[1; 32]));
        let mut s = Social::new(bo, Profile::new("Bo", 1), None).unwrap();
        s.add_friend(Friend {
            key: alex.key(),
            person_id: "alex".into(),
            name: "Alex".into(),
            since: 1,
            addr: None,
        });
        s.take_events();
        let unknown =
            serde_json::json!({ "kind": "from_a_newer_build", "request": { "key": "00" } });
        s.handle(alex.key(), &serde_json::to_vec(&unknown).unwrap(), 5);
        assert!(matches!(
            &s.take_events()[..],
            [SocialEvent::Dropped {
                why: "malformed",
                ..
            }]
        ));
        let profile = SocialFrame::Profile {
            profile: Profile::new("Alex", 4).sign(&alex),
        };
        s.handle(alex.key(), &crate::json_to_vec(&profile).unwrap(), 6);
        assert_eq!(
            s.profile_of(&alex.key()).map(|p| p.name.as_str()),
            Some("Alex")
        );
    }

    /// A request to move a teammate's place travels as its own frame kind, so an older team host drops it instead of
    /// applying a move it would never answer. Taken only from a teammate, and only for itself.
    #[test]
    fn a_place_move_is_its_own_frame_and_comes_only_from_the_teammate_it_moves() {
        use crate::team::{TeamLog, TeamOp, TeamRole};
        let bo = Identity::from_seed(&[2; 32]);
        let (laptop, home) = (Identity::from_seed(&[1; 32]), Identity::from_seed(&[4; 32]));
        let ack = |id: &Identity| crate::consent::Consent::acknowledge(id, 1);
        let mut log = TeamLog::create(&bo, &ack(&bo), "acme", "Acme", "bo", "Bo", 1).unwrap();
        let invite = TeamOp::Invite {
            code_hash: crate::roster::invite_hash("c1"),
            expires_at: 100,
            role: TeamRole::Member,
        };
        log.append(&bo, &TeamLog::request(&bo, "acme", invite, 2), 2)
            .unwrap();
        let enroll =
            TeamLog::enroll_request(&laptop, &ack(&laptop), "acme", "alex", "Alex", "c1", 3);
        log.append(&bo, &enroll.unwrap(), 3).unwrap();
        let req = TeamLog::request(&laptop, "acme", TeamOp::MoveHost { key: home.key() }, 4);
        let mut s_laptop = Social::new(laptop.clone(), Profile::new("Alex", 1), None).unwrap();
        s_laptop.set_team(log.team());
        s_laptop.send_place_move(bo.key(), &req);
        let (_, bytes) = s_laptop.out.back().cloned().unwrap();
        let sent: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
        assert_eq!(sent["kind"], "place_move");
        let mut s_bo = Social::new(bo.clone(), Profile::new("Bo", 1), None).unwrap();
        s_bo.set_team(log.team());
        s_bo.handle(laptop.key(), &bytes, 5);
        assert!(matches!(
            &s_bo.take_events()[..],
            [SocialEvent::PlaceMove { from, request }] if *from == laptop.key() && *request == req
        ));
        // Signed by someone else than the computer that sends it: dropped.
        let other = TeamLog::request(&home, "acme", TeamOp::MoveHost { key: home.key() }, 4);
        let forged = crate::json_to_vec(&SocialFrame::PlaceMove { request: other }).unwrap();
        s_bo.handle(laptop.key(), &forged, 6);
        assert!(matches!(
            &s_bo.take_events()[..],
            [SocialEvent::Dropped { .. }]
        ));
    }

    #[test]
    fn a_team_chat_list_comes_only_from_a_teammate_and_must_be_plain() {
        use crate::team::TeamLog;
        let alex = Identity::from_seed(&[1; 32]);
        let bo = Identity::from_seed(&[2; 32]);
        let consent = crate::consent::Consent::acknowledge(&alex, 1);
        let mut log = TeamLog::create(&alex, &consent, "acme", "Acme", "alex", "Alex", 1).unwrap();
        let invite = TeamLog::request(
            &alex,
            "acme",
            crate::team::TeamOp::Invite {
                code_hash: crate::roster::invite_hash("c"),
                expires_at: 100,
                role: crate::team::TeamRole::TechnicalStaff,
            },
            2,
        );
        log.append(&alex, &invite, 2).unwrap();
        let bc = crate::consent::Consent::acknowledge(&bo, 1);
        let enroll = TeamLog::enroll_request(&bo, &bc, "acme", "bo", "Bo", "c", 3).unwrap();
        log.append(&alex, &enroll, 3).unwrap();
        let mut s = Social::new(bo.clone(), Profile::new("Bo", 1), None).unwrap();
        let list = |title: &str| {
            crate::json_to_vec(&SocialFrame::TeamChats {
                team_id: "acme".into(),
                chats: vec![TeamChatCard {
                    chat_id: "c1".into(),
                    title: title.into(),
                }],
            })
            .unwrap()
        };
        // Before Bo knows the team, Alex is nobody to him.
        s.handle(alex.key(), &list("Release"), 4);
        assert!(matches!(s.take_events()[..], [SocialEvent::Dropped { .. }]));
        s.set_team(log.team());
        s.handle(alex.key(), &list("Release"), 5);
        assert!(
            matches!(&s.take_events()[..], [SocialEvent::TeamChats { chats, .. }] if chats[0].title == "Release")
        );
        s.handle(alex.key(), &list("bad\u{202e}title"), 6);
        assert!(matches!(s.take_events()[..], [SocialEvent::Dropped { .. }]));
    }

    /// 978: the laptop names `ids` in Home's circle; a mark for each, as the shell builds them from the chains it holds.
    fn named(home: &mut Social, l: &Identity, ids: impl Iterator<Item = String>) -> Vec<Mark> {
        for (i, d) in ids.enumerate() {
            let c = home.circle.as_mut().unwrap();
            assert_eq!(c.bind(l, &d, 1_010 + i as i64), Ok(true));
        }
        let ids = home.circle().unwrap().devices_of(&l.key());
        ids.into_iter()
            .map(|d| Mark {
                device: d,
                seq: 1,
                hash: "a".repeat(64),
            })
            .collect()
    }

    // rev983 F1 (BLOCK), the reviewer's test with its assertion kept. The computer being removed named 17 device ids
    // while it was a member (each a valid entry). The shell builds one mark per device id it holds a chain of, a
    // Remove with more than 16 marks does not open, and `unlink_device_seen` said `true` with the laptop still a
    // member. Now the removal goes in with the 16 marks that fit: the laptop is out and the link is gone.
    #[test]
    fn rev983_a_removal_the_circle_refused_is_not_reported_as_removed() {
        let (mut home, l) = home_with_laptop(false);
        let lk = l.key();
        for i in 0..17i64 {
            let c = home.circle.as_mut().unwrap();
            assert_eq!(c.bind(&l, &format!("d{i}"), 1_010 + i), Ok(true));
        }
        let ids = home.circle().unwrap().devices_of(&lk);
        assert_eq!(ids.len(), 17);
        let seen: Vec<Mark> = ids
            .into_iter()
            .map(|d| Mark {
                device: d,
                seq: 1,
                hash: "a".repeat(64),
            })
            .collect();
        let said = home.unlink_device_seen(&lk, seen, 1_100);
        let still = home.circle().unwrap().is_member(&lk);
        let linked = home.devices().iter().any(|d| d.key == lk);
        assert!(
            !(said && still),
            "unlink_device_seen returned {said}, the link is {} and the laptop is still a circle member",
            if linked { "kept" } else { "gone" }
        );
        assert!(said && !still && !linked, "{said} {still} {linked}");
        let c = home.circle().unwrap();
        assert!(c.was_removed(&lk));
        let marked = (0..17).filter(|i| c.mark(&format!("d{i}")).is_some());
        assert_eq!(marked.count(), 16, "the marks that fit hold its chains");
    }

    // rev983 F1 control: the same removal with marks that fit takes the laptop out.
    #[test]
    fn rev983_control_a_removal_with_marks_that_fit_takes_it_out() {
        let (mut home, l) = home_with_laptop(false);
        let lk = l.key();
        let seen = named(&mut home, &l, ["d0".to_string()].into_iter());
        assert_eq!(seen.len(), 1);
        assert!(home.unlink_device_seen(&lk, seen, 1_100));
        let c = home.circle().unwrap();
        assert!(!c.is_member(&lk) && c.was_removed(&lk));
        assert!(c.mark("d0").is_some());
    }

    // 978: twelve device ids of 64 characters make marks longer than an entry holds. The removal goes in with the
    // lowest ids that fit.
    #[test]
    fn t978_twelve_long_device_ids_still_remove_the_computer() {
        let (mut home, l) = home_with_laptop(false);
        let lk = l.key();
        let seen = named(&mut home, &l, (0..12).map(|i| format!("{i:064}")));
        assert_eq!(seen.len(), 12);
        assert!(home.unlink_device_seen(&lk, seen, 1_100));
        let c = home.circle().unwrap();
        assert!(!c.is_member(&lk) && c.was_removed(&lk));
        assert!(!home.devices().iter().any(|d| d.key == lk));
        let marked: Vec<bool> = (0..12)
            .map(|i| c.mark(&format!("{i:064}")).is_some())
            .collect();
        let kept = marked.iter().filter(|m| **m).count();
        assert!((1..12).contains(&kept), "{kept}");
        assert!(
            marked[..kept].iter().all(|m| *m),
            "the lowest ids: {marked:?}"
        );
    }

    /// 978: Home's circle filled to its cap by the laptop naming device ids (ticket 971 owns the cap).
    fn full_home() -> (Social, Identity) {
        let (mut home, l) = home_with_laptop(false);
        let room = crate::circle::MAX_ENTRIES - home.circle().unwrap().entries().len();
        let ids = named(&mut home, &l, (0..room).map(|i| format!("d{i}")));
        assert_eq!(ids.len(), room);
        home.take_events();
        (home, l)
    }

    // 978: a removal that truly cannot go in (the circle is at its 128 entries) is a failure, and the link is kept:
    // the person is not told the computer was removed, and nothing is queued for it.
    #[test]
    fn t978_a_removal_a_full_circle_cannot_take_fails_and_keeps_the_link() {
        let (mut home, l) = full_home();
        let lk = l.key();
        assert!(!home.unlink_device_seen(&lk, vec![], 1_100));
        assert!(home.circle().unwrap().is_member(&lk));
        assert!(home.devices().iter().any(|d| d.key == lk), "the link stays");
        assert!(home.parting_keys().is_empty() && home.take_events().is_empty());
        assert!(!home.unlink_device(&lk, 1_101), "and again");
        assert!(home.is_device(&lk));
    }

    // 978: the other way in (856, a signed no from the computer this link took in). The other computer ended the
    // link, so it ends here too; a removal the full circle did not take is said, not passed over in silence.
    #[test]
    fn t978_a_no_whose_removal_a_full_circle_cannot_take_is_said() {
        let (mut home, l) = full_home();
        let (lk, hk) = (l.key(), home.key());
        home.handle(lk, &signed_unlink(&l, &hk, 1_100, true), 1_100);
        let events = home.take_events();
        let said = |e: &SocialEvent| matches!(e, SocialEvent::Dropped { why, .. } if *why == "the circle did not take the removal");
        assert!(events.iter().any(said), "{events:?}");
        assert!(events
            .iter()
            .any(|e| matches!(e, SocialEvent::Unlinked { key } if *key == lk)));
        assert!(!home.devices().iter().any(|d| d.key == lk));
        assert!(home.circle().unwrap().is_member(&lk));
    }
    /// 839, 964: an invitation is kept with the key that signed and sent it and this computer's clock at receipt,
    /// whatever the sender wrote in those places; the frame a sender makes carries neither, and an invitation saved
    /// before they were kept loads with neither.
    #[test]
    fn an_invitation_keeps_the_key_that_sent_it_and_when_it_came() {
        let (alex, bo, eve) = (
            Identity::from_seed(&[1; 32]),
            Identity::from_seed(&[2; 32]),
            Identity::from_seed(&[9; 32]),
        );
        let mut s = Social::new(bo.clone(), Profile::new("Bo", 1), None).unwrap();
        s.friends.push(Friend {
            key: alex.key(),
            person_id: "alex".into(),
            name: "Alex".into(),
            since: 1,
            addr: None,
        });
        let old = serde_json::json!({ "chat_id": "c1", "title": "Design review", "host": alex.key(), "by": "alex",
            "by_name": "Alex", "to": bo.key(), "expires_at": 9_000 });
        let saved: ChatInvitation = serde_json::from_value(old.clone()).unwrap();
        assert_eq!(
            (saved.sender, saved.at),
            (None, None),
            "the old shape loads"
        );
        let sent = serde_json::to_value(&saved).unwrap();
        assert!(
            sent.get("sender").is_none() && sent.get("at").is_none(),
            "nothing new travels: {sent}"
        );
        // The sender claims to be Eve, a minute ago: neither claim is kept.
        let lying = ChatInvitation {
            sender: Some(eve.key()),
            at: Some(1),
            ..saved
        };
        let frame = SocialFrame::Invitation {
            invitation: lying.sign(&alex),
        };
        s.handle(alex.key(), &crate::json_to_vec(&frame).unwrap(), 5_000);
        let got = &s.invitations()[0];
        assert_eq!((got.sender, got.at), (Some(alex.key()), Some(5_000)));
    }

    /// A computer that hears it was removed ends its links with the
    /// person's computers only, by the circle as by the account's list: a server it linked over SSH stays linked.
    #[test]
    fn a_computer_that_hears_it_was_removed_keeps_its_server_link() {
        let (h, l, srv) = (
            Identity::from_seed(&[1; 32]),
            Identity::from_seed(&[3; 32]),
            Identity::from_seed(&[9; 32]),
        );
        let mut c = Circle::found(&h, "Home", 1);
        c.add(&h, l.key(), "Laptop", 3).unwrap();
        let before = c.entries().to_vec();
        let mut gone = c.clone();
        assert_eq!(gone.remove(&h, &l.key(), vec![], 5), Ok(true));
        let server = DeviceLink {
            kind: DeviceKind::Remote,
            ..computer(srv.key(), "Server", 4)
        };
        for by_circle in [true, false] {
            let mut s = Social::new(l.clone(), Profile::new("Laptop", 1), None).unwrap();
            assert!(s.set_circle(&before));
            assert!(s.link_device(computer(h.key(), "Home", 4)));
            assert!(s.link_device(server.clone()));
            if by_circle {
                s.handle(h.key(), &circle_frame(gone.entries()), 10);
            } else {
                s.drop_circle();
            }
            assert_eq!(
                s.device_keys(),
                vec![srv.key()],
                "by the circle: {by_circle}"
            );
        }
    }

    /// A computer that hears it was removed says so whether or not a remover can be named. Desk removes the laptop
    /// while Home removes Desk, neither seeing the other: the laptop is out with no remover to name, and says the link
    /// ended with its own key and no name. The control: Home's own removal of it names Home.
    #[test]
    fn a_computer_two_removals_at_once_took_out_says_its_link_ended_with_no_name() {
        let (h, d, l) = (
            Identity::from_seed(&[1; 32]),
            Identity::from_seed(&[2; 32]),
            Identity::from_seed(&[3; 32]),
        );
        let mut c = Circle::found(&h, "Home", 1);
        c.add(&h, d.key(), "Desk PC", 2).unwrap();
        c.add(&h, l.key(), "Laptop", 3).unwrap();
        let before = c.entries().to_vec();
        let laptop = |c: &Circle| {
            let mut s = Social::new(l.clone(), Profile::new("Laptop", 1), None).unwrap();
            assert!(s.set_circle(&before));
            assert!(s.link_device(computer(h.key(), "Home", 4)));
            s.handle(h.key(), &circle_frame(c.entries()), 10);
            let ended: Vec<(KeyId, String)> = (s.take_events().into_iter())
                .filter_map(|e| match e {
                    SocialEvent::EndedThere { key, name, .. } => Some((key, name)),
                    _ => None,
                })
                .collect();
            (s.circle().is_none(), ended)
        };
        let mut both = c.clone();
        let mut at_desk = c.clone();
        assert_eq!(at_desk.remove(&d, &l.key(), vec![], 5), Ok(true));
        assert_eq!(both.remove(&h, &d.key(), vec![], 5), Ok(true));
        assert!(both.merge(at_desk.entries()).unwrap());
        assert_eq!(both.remover_of(&l.key()), None, "no remover is named");
        assert_eq!(laptop(&both), (true, vec![(l.key(), String::new())]));
        let mut by_home = c.clone();
        assert_eq!(by_home.remove(&h, &l.key(), vec![], 5), Ok(true));
        assert_eq!(laptop(&by_home), (true, vec![(h.key(), "Home".into())]));
    }

    /// A circle that adds Desk and removes the laptop, heard by the laptop in one frame, says nobody joined there: the
    /// laptop is out of that circle. The control: the same add alone says Desk joined.
    #[test]
    fn a_merge_that_takes_this_computer_out_says_nobody_joined() {
        let (h, d, l) = (
            Identity::from_seed(&[1; 32]),
            Identity::from_seed(&[2; 32]),
            Identity::from_seed(&[3; 32]),
        );
        let mut c = Circle::found(&h, "Home", 1);
        c.add(&h, l.key(), "Laptop", 2).unwrap();
        let before = c.entries().to_vec();
        let joined = |c: &Circle| {
            let mut s = Social::new(l.clone(), Profile::new("Laptop", 1), None).unwrap();
            assert!(s.set_circle(&before));
            assert!(s.link_device(computer(h.key(), "Home", 3)));
            s.handle(h.key(), &circle_frame(c.entries()), 10);
            (s.take_events().into_iter())
                .filter_map(|e| match e {
                    SocialEvent::Joined { key } => Some(key),
                    _ => None,
                })
                .collect::<Vec<_>>()
        };
        c.add(&h, d.key(), "Desk PC", 4).unwrap();
        assert_eq!(joined(&c), vec![d.key()], "the control: Desk joined");
        assert_eq!(c.remove(&h, &l.key(), vec![], 5), Ok(true));
        assert_eq!(joined(&c), vec![], "the laptop is out of that circle");
    }

    /// 1020: a circle frame with these entries.
    fn circle_frame(entries: &[Signed]) -> Vec<u8> {
        let entries = entries.to_vec();
        crate::json_to_vec(&SocialFrame::Circle { entries }).unwrap()
    }

    #[test]
    fn a_restarted_computer_gets_the_device_binding_it_missed() {
        let (mut home, id) = home_with_laptop(false);
        let mut laptop = Social::new(id, Profile::new("Laptop", 1_000), None).unwrap();
        assert!(laptop.set_circle(home.circle().unwrap().entries()));
        laptop.on_link(LinkEvent::PeerUp(home.key()));
        home.on_link(LinkEvent::PeerUp(laptop.key()));
        while let Some((_, bytes)) = home.out.pop_front() {
            laptop.handle(home.key(), &bytes, 1_000);
        }
        assert!(laptop.bind_device("laptop", 1_001));
        // Home died before the binding arrived. Only Home sees a new link.
        laptop.out.clear();
        home.on_link(LinkEvent::PeerDown(laptop.key()));
        home.on_link(LinkEvent::PeerUp(laptop.key()));
        while let Some((_, bytes)) = home.out.pop_front() {
            laptop.handle(home.key(), &bytes, 1_002);
        }
        while let Some((to, bytes)) = laptop.out.pop_front() {
            assert_eq!(to, home.key());
            home.handle(laptop.key(), &bytes, 1_003);
        }
        assert_eq!(
            home.circle().unwrap().device_key("laptop"),
            Some(laptop.key())
        );
        // The echo of an up-to-date circle must leave both sides idle.
        while let Some((_, bytes)) = home.out.pop_front() {
            laptop.handle(home.key(), &bytes, 1_004);
        }
        assert!(laptop.out.is_empty());
    }

    fn computer(key: KeyId, name: &str, since: i64) -> DeviceLink {
        DeviceLink {
            key,
            name: name.into(),
            since,
            host: false,
            kind: DeviceKind::Computer,
            expires_at: None,
        }
    }

    /// 1020: Home, the computer T that filled Home's circle to its cap, and a second honest computer M: linked with
    /// Home both ways and holding the same full circle.
    fn full_trio() -> (Social, Identity, Social) {
        let (mut home, t) = home_with_laptop(false);
        let mut m = Social::new(
            Identity::from_seed(&[3; 32]),
            Profile::new("Mini", 1_000),
            None,
        )
        .unwrap();
        assert!(home.admit_device(computer(m.key(), "Mini", 1_001), "Home", 1_001));
        assert!(m.link_device(computer(home.key(), "Home", 1_001)));
        let room = crate::circle::MAX_ENTRIES - home.circle().unwrap().entries().len();
        named(&mut home, &t, (0..room).map(|i| format!("d{i}")));
        m.handle(
            home.key(),
            &circle_frame(home.circle().unwrap().entries()),
            1_500,
        );
        let full = |s: &Social| s.circle().map(|c| c.entries().len());
        assert_eq!(full(&home), Some(crate::circle::MAX_ENTRIES));
        assert_eq!(full(&m), full(&home), "M holds the full circle too");
        home.take_events();
        m.take_events();
        (home, t, m)
    }

    // 1020 (1): T filled the circle, so Home's removal of T is `Full`. Home starts again: its circle is a new one of
    // Home alone, every direct computer link is gone (T's and M's) and each hears it, T's and M's circle frames are
    // dropped as not from a linked computer, and the old circle offered by M once it is linked again is refused.
    #[test]
    fn t1020_a_full_circle_starts_again_without_the_computer_that_filled_it() {
        let (mut home, t, m) = full_trio();
        let (tk, hk, mk) = (t.key(), home.key(), m.key());
        let old = home.circle().unwrap().clone();
        let id = home.id.clone();
        let refused = old.clone().remove(&id, &tk, vec![], 1_600);
        assert_eq!(refused, Err(CircleError::Full));
        assert!(!home.unlink_device(&tk, 1_600) && home.removal_needs_restart(&tk));
        assert!(home.restart_circle_without(&tk, 1_700), "the restart");
        let events = home.take_events();
        assert!(events.iter().any(|e| matches!(e, SocialEvent::Circle)));
        let members = |s: &Social| -> Vec<KeyId> {
            let c = s.circle().unwrap();
            c.members().map(|m| m.key).collect()
        };
        assert_ne!(home.circle().unwrap().id(), old.id());
        assert_eq!(members(&home), vec![hk], "only Home");
        assert!(
            !home.is_device(&tk) && !home.is_device(&mk),
            "every link ends"
        );
        assert_eq!(
            home.parting_keys(),
            vec![tk, mk],
            "each hears that it ended"
        );
        assert_eq!(home.left_circles(), [old.id().to_string()]);
        let dropped = |s: &mut Social, why: &str| {
            let e = s.take_events();
            e.iter()
                .any(|e| matches!(e, SocialEvent::Dropped { why: w, .. } if *w == why))
        };
        home.handle(tk, &circle_frame(old.entries()), 1_800);
        // T is no longer a linked computer, so it is nobody here: its frames stop at the first gate.
        assert!(dropped(&mut home, "not a friend or teammate"), "T's frames");
        home.handle(mk, &circle_frame(old.entries()), 1_801);
        assert!(dropped(&mut home, "not a friend or teammate"), "M's frames");
        // M linked again (its code, a yes here) and still in the old circle: the circle Home left is refused.
        assert!(home.link_device(computer(mk, "Mini", 1_802)));
        home.handle(mk, &circle_frame(old.entries()), 1_803);
        assert!(dropped(&mut home, "circle does not verify"), "the old one");
        assert_eq!(members(&home), vec![hk], "the old circle is not taken back");
        assert!(!home.is_device(&tk));
    }

    // 1020 (2): M still holds the old circle. Sending it does not make M a member of Home's new circle, and Home's
    // new circle does not move M while it is in the old one. M pairs again (it starts again without T too, which
    // ends its link to Home; then Home says yes to its device code and M links Home back): now both hold the new
    // circle with both in it and T in neither.
    #[test]
    fn t1020_another_computer_joins_the_new_circle_only_by_pairing_again() {
        let (mut home, t, mut m) = full_trio();
        let (tk, hk, mk) = (t.key(), home.key(), m.key());
        let old = m.circle().unwrap().clone();
        assert!(home.restart_circle_without(&tk, 1_700));
        let new = home.circle().unwrap().id().to_string();
        home.handle(mk, &circle_frame(old.entries()), 1_800);
        let c = home.circle().unwrap();
        assert!(c.id() == new && !c.is_member(&mk), "the old log lets M in");
        assert!(!c.is_member(&tk) && !home.is_device(&tk), "T is back");
        m.handle(hk, &circle_frame(c.entries()), 1_801);
        assert_eq!(m.circle().unwrap().id(), old.id(), "M has not left yet");
        assert!(m.restart_circle_without(&tk, 1_900), "M leaves the old one");
        assert!(!m.is_device(&hk), "M's restart ends its link to Home too");
        assert!(home.admit_device(computer(mk, "Mini", 2_000), "Home", 2_000));
        assert!(m.link_device(computer(hk, "Home", 2_000)));
        m.handle(hk, &circle_frame(home.circle().unwrap().entries()), 2_001);
        home.handle(mk, &circle_frame(old.entries()), 2_100);
        for s in [&home, &m] {
            let c = s.circle().unwrap();
            assert!(c.id() == new && c.members().count() == 2, "one new circle");
            assert!(c.is_member(&hk) && c.is_member(&mk) && !s.is_device(&tk));
        }
    }

    // 1020 (3): after the restart T sends the old log, and a fork of it with new entries it signed (itself named
    // again, a helper key added); M's link carries both as well; M pairs again. In every order of the four (24), T
    // and its helper are never members of Home's circle nor linked, and M is in once it has paired again.
    #[test]
    fn t1020_the_removed_computer_never_appears_in_the_new_circle_in_any_order() {
        let orders: Vec<[usize; 4]> = (0..256usize)
            .map(|n| [n % 4, n / 4 % 4, n / 16 % 4, n / 64])
            .filter(|o| (0..4).all(|i| o.contains(&i)))
            .collect();
        assert_eq!(orders.len(), 24);
        for order in orders {
            let (mut home, t, mut m) = full_trio();
            let (tk, hk, mk) = (t.key(), home.key(), m.key());
            let xk = Identity::from_seed(&[4; 32]).key();
            let old = home.circle().unwrap().clone();
            let mut fork = Circle::from_entries(&old.entries()[..100]).unwrap();
            assert!(fork.add(&t, xk, "Helper", 1_650).is_ok());
            assert_eq!(fork.bind(&t, "again", 1_651), Ok(true));
            assert!(fork.is_member(&xk) && fork.is_member(&tk), "control");
            let (old, fork) = (circle_frame(old.entries()), circle_frame(fork.entries()));
            assert!(home.restart_circle_without(&tk, 1_700));
            let new = home.circle().unwrap().id().to_string();
            for (i, step) in order.into_iter().enumerate() {
                let now = 1_800 + i as i64;
                match step {
                    0 => home.handle(tk, &old, now),
                    1 => home.handle(tk, &fork, now),
                    2 => {
                        home.handle(mk, &old, now);
                        home.handle(mk, &fork, now);
                    }
                    _ => {
                        assert!(m.restart_circle_without(&tk, now));
                        assert!(home.admit_device(computer(mk, "Mini", now), "Home", now));
                        assert!(m.link_device(computer(hk, "Home", now)));
                        m.handle(hk, &circle_frame(home.circle().unwrap().entries()), now);
                    }
                }
                let c = home.circle().unwrap();
                assert!(c.id() == new, "{order:?} step {i}: the old circle is back");
                assert!(
                    !c.is_member(&tk)
                        && !c.is_member(&xk)
                        && !home.is_device(&tk)
                        && !home.is_device(&xk),
                    "{order:?} step {i}: T or its helper is in"
                );
            }
            let c = m.circle().unwrap();
            assert!(c.id() == new && !c.is_member(&tk), "{order:?}: M");
            assert!(home.circle().unwrap().is_member(&mk), "{order:?}: M is in");
        }
    }

    // 1020 (4): the restart is refused unless the circle is full and the key is another member of it, so it is not
    // a casual "remove everyone": nothing changes, nothing is said, and a plain removal still goes in.
    #[test]
    fn t1020_a_circle_that_is_not_full_does_not_start_again() {
        let (mut home, l) = home_with_laptop(false);
        let lk = l.key();
        let id = home.circle().unwrap().id().to_string();
        assert!(!home.removal_needs_restart(&lk));
        assert!(!home.restart_circle_without(&lk, 1_100), "not full");
        assert!(home.circle().unwrap().id() == id && home.is_device(&lk));
        assert!(home.left_circles().is_empty() && home.parting_keys().is_empty());
        assert!(home.take_events().is_empty());
        assert!(home.unlink_device(&lk, 1_101), "a plain removal");
        let (mut home, _) = full_home();
        let (hk, stranger) = (home.key(), KeyId([9; 32]));
        let id = home.circle().unwrap().id().to_string();
        assert!(!home.restart_circle_without(&hk, 1_100), "not itself");
        assert!(
            !home.restart_circle_without(&stranger, 1_100),
            "not a key outside"
        );
        assert!(home.circle().unwrap().id() == id && home.left_circles().is_empty());
    }

    // 1020: restart and removal probes (fixed made-up seeds only). Each asserts the safe property;
    // rev1023_b and rev1023_c failed while a restart kept every direct link but the removed computer's.

    fn rev_dropped(s: &mut Social, why: &str) -> bool {
        let e = s.take_events();
        e.iter()
            .any(|e| matches!(e, SocialEvent::Dropped { why: w, .. } if *w == why))
    }

    /// rev1023_a: T is ALSO a friend, so after the restart its frames pass the first gate. It sends a fresh circle it
    /// founds with Home added, the old log, and the old log without its founding entry. Nothing moves Home.
    #[test]
    fn rev1023_a_t_as_a_friend_cannot_hand_home_any_circle() {
        let (mut home, t, _m) = full_trio();
        let (tk, hk) = (t.key(), home.key());
        home.friends.push(Friend {
            key: tk,
            person_id: "t".into(),
            name: "T".into(),
            since: 1,
            addr: None,
        });
        let old = home.circle().unwrap().clone();
        assert!(home.restart_circle_without(&tk, 1_700));
        let id = home.circle().unwrap().id().to_string();
        home.take_events();
        assert!(
            home.may_see(&tk) && !home.is_device(&tk),
            "a friend, not a computer"
        );
        let mut fresh = Circle::found(&t, "T", 1_750);
        assert_eq!(fresh.add(&t, hk, "Home", 1_751), Ok(true));
        assert!(
            fresh.is_member(&hk),
            "control: Home is a member of T's own circle"
        );
        assert!(
            Circle::from_entries(&old.entries()[1..]).is_err(),
            "control: entry 0 is the founding entry"
        );
        let frames = [
            circle_frame(fresh.entries()),
            circle_frame(old.entries()),
            circle_frame(&old.entries()[1..]),
        ];
        for (i, f) in frames.iter().enumerate() {
            home.handle(tk, f, 1_800 + i as i64);
            assert!(rev_dropped(&mut home, "not a linked computer"), "frame {i}");
            let c = home.circle().unwrap();
            assert!(
                c.id() == id && c.entries().len() == 1,
                "frame {i} moved Home"
            );
            assert!(
                c.members().count() == 1 && !home.is_device(&tk),
                "frame {i}"
            );
        }
    }

    /// rev1023_b: after the restart a computer that was directly linked (here M's key stands for a second computer
    /// the attacker controls; honest M never sends this) sends the old log WITHOUT its founding entry.
    /// `Circle::merge` takes entries whose parents are not there, so while that link was kept Home's new circle of one
    /// was at its cap: Home could admit nobody, and no restart was offered because nobody else was a member.
    #[test]
    fn rev1023_b_a_still_linked_computer_cannot_fill_the_new_circle() {
        let (mut home, t, m) = full_trio();
        let (tk, mk) = (t.key(), m.key());
        let old = home.circle().unwrap().clone();
        assert!(home.restart_circle_without(&tk, 1_700));
        home.handle(mk, &circle_frame(&old.entries()[1..]), 1_800);
        let len = home.circle().unwrap().entries().len();
        let members = home.circle().unwrap().members().count();
        let nk = Identity::from_seed(&[5; 32]).key();
        let admitted = home.admit_device(computer(nk, "New", 1_900), "Home", 1_900);
        let in_circle = home.circle().unwrap().is_member(&nk);
        let offered = home.removal_needs_restart(&mk) || home.removal_needs_restart(&nk);
        assert!(
            len == 1 && admitted && in_circle,
            "entries={len} members={members} admit_device={admitted} new_in_circle={in_circle} \
             linked_anyway={} restart_offered={offered}",
            home.devices().iter().any(|d| d.key == nk)
        );
    }

    /// rev1023_c: after the restart a computer that was directly linked and is under the attacker's control (M's key
    /// stands for it) founds a FRESH circle, adds Home and T in it and sends it. Home is a circle of one, the fresh
    /// circle is not one it left, Home is a member of it: while that link was kept Home adopted it with no yes from
    /// the person, and T was one of Home's computers again.
    #[test]
    fn rev1023_c_a_still_linked_computer_cannot_bring_t_back_with_a_fresh_circle() {
        let (mut home, t, m) = full_trio();
        let (tk, hk, mk) = (t.key(), home.key(), m.key());
        let m2 = Identity::from_seed(&[3; 32]);
        assert_eq!(m2.key(), mk, "control: the same key as Mini");
        assert!(home.restart_circle_without(&tk, 1_700));
        let new = home.circle().unwrap().id().to_string();
        let mut fresh = Circle::found(&m2, "Mini", 1_750);
        assert_eq!(fresh.add(&m2, hk, "Home", 1_751), Ok(true));
        assert_eq!(fresh.add(&m2, tk, "Laptop", 1_752), Ok(true));
        home.handle(mk, &circle_frame(fresh.entries()), 1_800);
        let c = home.circle().unwrap();
        assert!(
            c.id() == new && !c.is_member(&tk) && !home.is_device(&tk),
            "adopted_fresh={} t_member={} t_is_device={} t_may_see={}",
            c.id() == fresh.id(),
            c.is_member(&tk),
            home.is_device(&tk),
            home.may_see(&tk)
        );
    }

    /// rev1023_d: M's way back in the directions the builder did not test. (1) M starts again and M says yes to
    /// Home's code (M admits, Home links back and adopts M's new circle). (2) M has NOT started again and M says yes:
    /// Home refuses M's old circle. (3) Home says yes to M before M started again: M stays in the old one, and joins
    /// Home's once it starts again and links Home back. T is never one of Home's computers, and never in the circle M
    /// ends in.
    #[test]
    fn rev1023_d_pairing_again_in_either_direction_never_carries_t() {
        // (1)
        let (mut home, t, mut m) = full_trio();
        let (tk, hk, mk) = (t.key(), home.key(), m.key());
        let old = circle_frame(home.circle().unwrap().entries());
        assert!(home.restart_circle_without(&tk, 1_700));
        assert!(m.restart_circle_without(&tk, 1_701));
        assert!(m.admit_device(computer(hk, "Home", 2_000), "Mini", 2_000));
        assert!(home.link_device(computer(mk, "Mini", 2_000)));
        home.handle(mk, &circle_frame(m.circle().unwrap().entries()), 2_001);
        home.handle(mk, &old, 2_002);
        home.handle(tk, &old, 2_003);
        let id = m.circle().unwrap().id().to_string();
        for s in [&home, &m] {
            let c = s.circle().unwrap();
            assert!(c.id() == id && c.members().count() == 2, "(1) one circle");
            assert!(
                c.is_member(&hk) && c.is_member(&mk) && !s.is_device(&tk),
                "(1)"
            );
        }
        // (2)
        let (mut home, t, mut m) = full_trio();
        let (tk, hk, mk) = (t.key(), home.key(), m.key());
        assert!(home.restart_circle_without(&tk, 1_700));
        let new = home.circle().unwrap().id().to_string();
        let said = m.admit_device(computer(hk, "Home", 2_000), "Mini", 2_000);
        assert!(home.link_device(computer(mk, "Mini", 2_000)));
        home.handle(mk, &circle_frame(m.circle().unwrap().entries()), 2_001);
        let c = home.circle().unwrap();
        assert!(c.id() == new && c.members().count() == 1, "(2) said={said}");
        assert!(!home.is_device(&tk), "(2) T");
        // (3)
        let (mut home, t, mut m) = full_trio();
        let (tk, hk, mk) = (t.key(), home.key(), m.key());
        let old = home.circle().unwrap().clone();
        assert!(home.restart_circle_without(&tk, 1_700));
        let new = home.circle().unwrap().id().to_string();
        assert!(home.admit_device(computer(mk, "Mini", 2_000), "Home", 2_000));
        let hc = circle_frame(home.circle().unwrap().entries());
        m.handle(hk, &hc, 2_001);
        assert_eq!(m.circle().unwrap().id(), old.id(), "(3) M has not left yet");
        home.handle(mk, &circle_frame(old.entries()), 2_002);
        home.handle(mk, &circle_frame(&old.entries()[1..]), 2_003);
        let c = home.circle().unwrap();
        assert!(c.id() == new && c.members().count() == 2, "(3) Home");
        assert!(!c.is_member(&tk) && !home.is_device(&tk), "(3) T at Home");
        assert!(m.restart_circle_without(&tk, 2_100));
        // M's own restart ended its link to Home, so M links Home back (the pairing is two-way) to take its circle.
        m.handle(hk, &hc, 2_101);
        assert_ne!(m.circle().unwrap().id(), new, "(3) not without the link");
        assert!(m.link_device(computer(hk, "Home", 2_101)));
        m.handle(hk, &hc, 2_102);
        let c = m.circle().unwrap();
        assert!(c.id() == new && c.members().count() == 2, "(3) M joined");
        assert!(!c.is_member(&tk) && !m.is_device(&tk), "(3) T at M");
    }
}
