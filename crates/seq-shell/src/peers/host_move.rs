//! Moving the host: when the person picks another of their computers as the host (`device_host`), the group chats
//! with other people that this computer hosts move there, so shared work keeps running on the computer that stays on.
//! A link's chat between the person's own computers (`dev-…`) never moves. A team or shared-workspace chat moves when
//! this computer runs its team: the team's chain (and any open workspace invites and open team join codes) goes with
//! the chat, and once the move is told the person's place in the team (and with it the team host) follows. One whose
//! team or shared workspace another person runs moves once that person's machine, the team host, has moved the person's
//! place there at this computer's request ([`PlaceAsk`]). A team or shared workspace this computer runs with no chat
//! here goes to the host on its own ([`TEAM`]).
//!
//! One chat moves in four steps, each safe to run again after a crash:
//! 1. ask: the save and the files the owner shared fit what a move ships, and the new host says it can take the chat
//!    ([`PREPARE`]); a refusal changes nothing here.
//! 2. retire: this computer logs `MemberOp::MoveHost` (the owner's machine key becomes the new host's), held from the
//!    members (`HostSession::move_host`), and stores the chat retired; for a team chat it first checks the team can
//!    follow. A store that fails takes the move back, so it did not happen. From here on it sequences nothing more:
//!    there is never a second active host.
//! 3. ship: the retired chat's save and log, the move last (and a team chat's chain), go to the new host in parts
//!    ([`TAKE`], each well under the `env` channel's 512 KiB frame). The new host takes it up
//!    (`HostSession::take_over`) and stores it before it answers; a chat it already took answers yes again, with the
//!    files the owner shared that it lacks: each goes the same way ([`FILE`]), since the old computer may be off for
//!    good once the chat runs on the new one.
//! 4. done: the move is told (members follow the new host); for a team chat this computer, the team host until then,
//!    then appends `TeamOp::MoveHost` to the team's chain, so a move taken back never moved the team. The move is
//!    remembered here (`host_moves_done`), not shipped again. The retired chat still answers its members with its log
//!    and `host_moved`, so one that was away learns where the chat went.
//!
//! A move stopped before step 2 starts again from step 1; one stopped after it goes on from step 3 (a retired chat whose
//! new host is one of this person's computers and whose move is not done), a team chat's after asking again whether the
//! new host takes its team. A move not told whose new host is no longer
//! one of this person's computers is taken back: no member followed it, so the chat runs here again, and a copy that
//! computer took reaches nobody. A chat with an agent turn running here moves once the turn ends, so the turn answers
//! in the chat it runs in.
use super::commands::{now_ms, Peers};
use super::machine::{ChatMeta, Machine};
use super::ws_invites::MovedWsInvite;
use crate::R;
use base64::Engine as _;
use seq_peer::code::{Code, CodeKind};
use seq_peer::codes::{CodeState, Target, MAX_OPEN_CODES};
use seq_peer::env::Refusal;
use seq_peer::host::{HostSaved, SavedEntry};
use seq_peer::id::KeyId;
use seq_peer::team::{Signed, TeamLog, TeamOp, TeamRole};
use seq_peer::transport::PeerAddr;
use seq_peer::ws_invite::WORKSPACE_TEAM_PREFIX;
use seq_peer::{HostSession, HostState};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::{BTreeSet, HashMap};
use std::sync::atomic::{AtomicBool, Ordering::SeqCst};
use std::sync::Arc;

/// The new host says whether it can take chat `chat` (`{ chat }`).
pub const PREPARE: &str = "host_move_prepare";
/// One part of a retired chat's save (`{ chat, part, parts, data }`); the last one makes the new host take it up.
pub const TAKE: &str = "host_move_take";
/// One part of a file the owner shared in a moved chat that the new host lacks (`{ chat, hash, part, parts, data }`,
/// its bytes in base64); the last one makes the new host keep it.
pub const FILE: &str = "host_move_file";
/// Drop a provably stale copy of `chat` taken by a move that the old host later took back (`{ chat, seq? }`).
pub const DROP: &str = "host_move_drop";
/// A team this computer runs, with no team chat here, goes to the new host on its own: `{ team }` asks whether it can
/// take it; `{ team, part, parts, data }` carries the team's chain in parts, and the last one makes it take it up.
pub const TEAM: &str = "host_move_team";
/// The refusal of a take when the copy the new host keeps does not continue into the incoming chat: the move is taken
/// back, and asked again only once the chat has gone on or another host is picked.
pub const DIVERGED: &str = "diverged";
/// Most bytes of files one move ships: what a host keeps of one chat's files in memory, so they fit there.
const MAX_FILES: u64 = if cfg!(test) {
    64 * 1024
} else {
    seq_peer::host::BLOB_CACHE
};
/// Bytes of the save per part: escaped again inside the channel's frame, it stays far under its 512 KiB.
const PART: usize = if cfg!(test) { 4 * 1024 } else { 128 * 1024 };
/// Most parts one save may have (a chat's save is a few MiB at most).
const MAX_PARTS: usize = if cfg!(test) { 32 } else { 1024 };
/// Most chats and teams whose parts this computer buffers at once ([`taking_chat`]).
const MAX_TAKING_CHATS: usize = 4;
/// How often the pump looks for a move due, and how long a move that failed waits to be tried again.
const EVERY_MS: i64 = 10_000;
/// Where the moves this computer finished are kept: chat and the log entry of its move.
const DONE: &str = "host_moves_done";
/// Held moves this computer took back (`undo_move`): chat, target host, and the move's log entry number.
const UNDONE: &str = "host_moves_undone";
/// Moves a new host refused as [`DIVERGED`] and this computer took back: chat, target host, and the chat's head then.
const REFUSED: &str = "host_moves_refused";

/// Where the team moves this computer finished are kept: team and the hash of its chain's head once the new host has it
/// (or, for a team moved with its chat, once the move was told: the hand-over brings it there).
const TEAM_DONE: &str = "host_team_moves_done";

/// Where this computer keeps its requests to move the person's place in teams other people run, by team.
pub(crate) const ASKS: &str = "team_place_asks";
/// Longest wait between two requests to a team host that does not take one.
const ASK_MAX_MS: i64 = 5 * 60_000;

/// A request to the host of a team another person runs to move this person's place to their computer `to`
/// (`TeamOp::MoveHost`), kept until the team names `to`; sent again, less often each time, while it does not.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct PlaceAsk {
    pub(crate) to: KeyId,
    pub(crate) tries: u32,
    pub(crate) next_at: i64,
}

/// An open `Target::Team` invitation code (and join link) carried to the new host (kept in memory only, never on disk).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct MovedCode {
    code: String,
    role: TeamRole,
    auto_accept: bool,
    created_at: i64,
    expires_at: i64,
}

/// What the new host takes up: the retired chat's save, its kept log and what the app keeps about it (never the
/// project folder, which is a path on this computer), and for a team or shared-workspace chat its team chain, open
/// workspace invites and open team join codes.
#[derive(Serialize, Deserialize)]
struct Bundle {
    saved: HostSaved,
    log: Vec<SavedEntry>,
    meta: ChatMeta,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    team: Option<Vec<Signed>>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    ws_invites: Vec<MovedWsInvite>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    codes: Vec<MovedCode>,
}

/// Payload for [`TEAM`] when carrying a shared workspace (or a team with open join codes) to a build that advertises
/// `workspace: true`.
#[derive(Serialize, Deserialize)]
struct TeamBundle {
    entries: Vec<Signed>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    ws_invites: Vec<MovedWsInvite>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    codes: Vec<MovedCode>,
}

/// Either a legacy team chain (`Vec<Signed>`) from an older build or a [`TeamBundle`].
#[derive(Deserialize)]
#[serde(untagged)]
enum TeamPayload {
    Legacy(Vec<Signed>),
    Bundle(TeamBundle),
}

/// Parts of saves on their way here, by chat (and of files, by chat and hash).
#[derive(Default)]
pub(crate) struct Taking(HashMap<String, Vec<Option<String>>>);

/// The move a key's parts count toward: a chat, a file of it (`chat/hash`) counting as its chat, or a team on its own
/// (`/team/id`: a chat id has no slash, so the two never meet).
fn taking_chat(key: &str) -> &str {
    if key.starts_with('/') {
        return key;
    }
    key.split_once('/').map_or(key, |(chat, _)| chat)
}

impl Taking {
    /// Keep part `part` of `parts` (in `args`) under `key`: the whole text once every part is here.
    fn put(&mut self, key: &str, args: &Value) -> Result<Option<String>, Refusal> {
        let (part, parts) = (args["part"].as_u64(), args["parts"].as_u64());
        let (Some(part), Some(parts), Some(data)) = (part, parts, args["data"].as_str()) else {
            return Err(Refusal::new("invalid", "not a part of a chat"));
        };
        let (part, parts) = (part as usize, parts as usize);
        if parts == 0 || parts > MAX_PARTS || part >= parts {
            return Err(Refusal::new("invalid", "not a part of a chat"));
        }
        let chat = taking_chat(key);
        let moving: BTreeSet<&str> = self.0.keys().map(|key| taking_chat(key)).collect();
        if !moving.contains(chat) && moving.len() >= MAX_TAKING_CHATS {
            return Err(refused("too many chats are moving here"));
        }
        let got = self.0.entry(key.to_string()).or_default();
        if got.len() != parts {
            *got = vec![None; parts];
        }
        got[part] = Some(data.to_string());
        if got.iter().any(Option::is_none) {
            return Ok(None);
        }
        Ok(self
            .0
            .remove(key)
            .map(|got| got.into_iter().flatten().collect()))
    }
}

/// A team's chain (and any open workspace invites and team join codes) in parts, or refused when it is more than a
/// move ships.
fn team_payload_parts(
    log: &TeamLog,
    ws_invites: &[MovedWsInvite],
    codes: &[MovedCode],
    use_bundle: bool,
) -> R<Vec<String>> {
    let text = if use_bundle && (!ws_invites.is_empty() || !codes.is_empty()) {
        crate::json_to_string(&TeamBundle {
            entries: log.entries().to_vec(),
            ws_invites: ws_invites.to_vec(),
            codes: codes.to_vec(),
        })
        .map_err(|e| e.to_string())?
    } else {
        crate::json_to_string(log.entries()).map_err(|e| e.to_string())?
    };
    let parts = split(&text);
    if parts.len() > MAX_PARTS {
        return Err("that team is too large to move".into());
    }
    Ok(parts)
}

fn is_workspace_id(tid: &str) -> bool {
    tid.starts_with(WORKSPACE_TEAM_PREFIX)
}

/// `text` in pieces of at most [`PART`] bytes, cut on character boundaries.
fn split(text: &str) -> Vec<String> {
    let mut parts = vec![];
    let mut rest = text;
    while !rest.is_empty() {
        let mut cut = rest.len().min(PART);
        while !rest.is_char_boundary(cut) {
            cut -= 1;
        }
        parts.push(rest[..cut].to_string());
        rest = &rest[cut..];
    }
    parts
}

fn refused(why: impl Into<String>) -> Refusal {
    Refusal::new("refused", why)
}

impl Machine {
    /// The chats this computer hosts that go to another computer of this person's: an active one when the host is
    /// another computer (a team chat as [`Machine::team_move`] says), and one retired to a computer of this person's
    /// whose move is not done. A move not told to a computer that is no longer the person's comes back here (this
    /// computer's key). A link's chat stays.
    pub(crate) fn host_moves(&self) -> Vec<(String, KeyId)> {
        let me = self.key();
        let to = self.device_host().filter(|k| *k != me);
        let mine = self.social.device_keys();
        let due: Vec<(String, KeyId, u64)> = (self.hosted_ids().into_iter())
            .filter(|c| !c.starts_with("dev-"))
            .filter_map(|c| {
                let s = self.hosted(&c)?;
                let k = match s.state() {
                    // Its answer goes into the chat here: the chat moves once the turn ends.
                    HostState::Active if self.turn_runs(&c) => return None,
                    HostState::Active if s.roster().team.is_some() => {
                        self.team_move(s, to, &mine)?
                    }
                    HostState::Active => to?,
                    HostState::Retired { host } if mine.contains(host) => *host,
                    HostState::Retired { .. } if s.move_held() => me,
                    _ => return None,
                };
                Some((c, k, s.head()))
            })
            .collect();
        if due.is_empty() {
            return vec![];
        }
        let (done, refused) = (self.moves_done(), self.moves_refused());
        (due.into_iter())
            .filter(|(c, _, head)| !done.contains(&(c.clone(), *head)))
            .filter(|(c, k, head)| !refused.contains(&(c.clone(), *k, *head)))
            .map(|(c, k, _)| (c, k))
            .collect()
    }

    /// Where an active team or shared-workspace chat goes: to the computer the team now names its owner with, when that
    /// is another of this person's (the place moved with another of the team's chats, or the team host moved it, so
    /// this one follows it whatever the host is now); to the host when this computer runs the team and is still that
    /// place (the place follows the chat), or when another person runs the team and has not been asked yet to move the
    /// place there (only that machine appends to the team: [`Machine::ask_place`]). Never while the chat's own team
    /// does not name its owner here: a chat moved here holds the team it came with, naming the computer it left, until
    /// that computer hands the team's move over.
    fn team_move(&self, s: &HostSession, to: Option<KeyId>, mine: &[KeyId]) -> Option<KeyId> {
        let team = self.teams.get(s.roster().team.as_deref()?)?.team();
        if team.deleted {
            return None;
        }
        let owner = s.roster().owner()?;
        let place = team.person(&owner.id)?.key;
        if place != self.key() {
            let current = s.team_role(&owner.key).is_some();
            return (current && mine.contains(&place)).then_some(place);
        }
        if team.owner().map(|o| o.key) == Some(place) {
            return to;
        }
        to.filter(|k| self.place_asks.get(&team.id).is_none_or(|a| a.to != *k))
    }

    /// Team `tid` of active chat `chat` when another person runs it and it names this computer for the chat's owner:
    /// only that person's machine moves the owner's place.
    fn place_held_here(&self, chat: &str) -> Option<String> {
        let s = self
            .hosted(chat)
            .filter(|s| *s.state() == HostState::Active)?;
        let tid = s.roster().team.clone()?;
        let team = self.teams.get(&tid)?.team();
        let me = self.key();
        let here = team
            .person(&s.roster().owner()?.id)
            .is_some_and(|p| p.key == me);
        let other = team.owner().is_some_and(|o| o.key != me);
        (here && other && !team.deleted).then_some(tid)
    }

    /// Chat `chat`'s team is run by another person and names this computer for the chat's owner: the team host moves
    /// the owner's place to `to` before the chat can go there. The request is kept ([`Machine::place_asks_tick`] sends
    /// it); `false` for any other chat.
    pub(crate) fn ask_place(&mut self, chat: &str, to: KeyId) -> R<bool> {
        let Some(tid) = self.place_held_here(chat) else {
            return Ok(false);
        };
        if self.place_asks.get(&tid).is_some_and(|a| a.to == to) {
            return Ok(true);
        }
        let mut asks = self.place_asks.clone();
        let ask = PlaceAsk {
            to,
            tries: 0,
            next_at: 0,
        };
        asks.insert(tid, ask);
        self.db.write(|t| t.put(ASKS, &asks))?;
        self.place_asks = asks;
        Ok(true)
    }

    /// The host of team `tid` while its request to move the place to `to` stands: `to` is still the host and one of
    /// this person's computers, and an active chat of the team here still waits on it.
    fn place_ask_host(&self, tid: &str, to: KeyId) -> Option<KeyId> {
        let mine = self.device_host() == Some(to) && self.social.device_keys().contains(&to);
        let waits =
            (self.hosted_ids().iter()).any(|c| self.place_held_here(c).as_deref() == Some(tid));
        let host = self.teams.get(tid)?.team().owner()?.key;
        (mine && waits).then_some(host)
    }

    /// When a request is due next to a team host that is online (a host coming online wakes the pump anyway).
    pub(crate) fn place_asks_deadline(&self) -> Option<i64> {
        (self.place_asks.iter())
            .filter(|(tid, a)| {
                self.place_ask_host(tid, a.to)
                    .is_some_and(|h| self.social.is_online(&h))
            })
            .map(|(_, a)| a.next_at)
            .min()
    }

    /// Send each request that is due to its team host, signed now (a host takes a request only while it is recent),
    /// and forget the ones that no longer stand: the team names `to` now (the chat moves), or the host or the chat
    /// changed. Each wait is twice the one before, up to [`ASK_MAX_MS`].
    pub(crate) fn place_asks_tick(&mut self, now: i64) {
        if self.place_asks.is_empty() {
            return;
        }
        let mut asks = self.place_asks.clone();
        let mut sends = vec![];
        asks.retain(|tid, a| {
            let Some(host) = self.place_ask_host(tid, a.to) else {
                return false;
            };
            if now >= a.next_at && self.social.is_online(&host) {
                let op = TeamOp::MoveHost { key: a.to };
                sends.push((host, TeamLog::request(&self.id, tid, op, now)));
                a.next_at = now + (EVERY_MS << a.tries.min(5)).min(ASK_MAX_MS);
                a.tries += 1;
            }
            true
        });
        if asks == self.place_asks {
            return;
        }
        if let Err(e) = self.db.write(|t| t.put(ASKS, &asks)) {
            self.note_error(e);
            return;
        }
        self.place_asks = asks;
        for (host, req) in sends {
            self.social.send_place_move(host, &req);
        }
    }

    /// What active chat `chat` waits on to move to the host: `{ on }`, the name of the person whose machine runs its
    /// team and has not moved this person's place yet; null when it waits on nothing.
    pub(crate) fn move_waiting(&self, chat: &str) -> Value {
        let ask = self.place_held_here(chat).and_then(|tid| {
            let a = self.place_asks.get(&tid)?;
            let host = self.teams.get(&tid)?.team().owner()?;
            (self.device_host() == Some(a.to)).then(|| json!({ "on": host.name }))
        });
        ask.unwrap_or(Value::Null)
    }

    fn moves_done(&self) -> BTreeSet<(String, u64)> {
        self.db.get(DONE).ok().flatten().unwrap_or_default()
    }

    fn moves_undone(&self) -> BTreeSet<(String, KeyId, u64)> {
        self.db.get(UNDONE).ok().flatten().unwrap_or_default()
    }

    fn moves_refused(&self) -> BTreeSet<(String, KeyId, u64)> {
        self.db.get(REFUSED).ok().flatten().unwrap_or_default()
    }

    /// The new host `to` refused the held move of chat `chat` as [`DIVERGED`]: it never took it, so the move is taken
    /// back without the record [`Machine::host_move_back`] keeps (nothing of it there to drop), and it is not asked
    /// again until the chat goes on here or another host is picked.
    pub(crate) fn host_move_refused(&mut self, chat: &str, to: KeyId) -> R<()> {
        let held_to = self.hosted(chat).is_some_and(|s| {
            s.move_held() && matches!(s.state(), HostState::Retired { host } if *host == to)
        });
        if !held_to || !self.with_host(chat, |s, _| s.undo_move())? {
            return Ok(());
        }
        self.persist()?;
        let head = self.hosted(chat).map(HostSession::head).unwrap_or(0);
        let mut refused = self.moves_refused();
        refused.retain(|(c, _, _)| c != chat);
        refused.insert((chat.to_string(), to, head));
        self.db.write(|t| t.put(REFUSED, &refused))
    }

    /// Clear any recorded taken-back moves of `chat` to `to`.
    pub(crate) fn clear_move_undone(&mut self, chat: &str, to: KeyId) -> R<()> {
        let mut undone = self.moves_undone();
        let before = undone.len();
        undone.retain(|(c, k, _)| !(c == chat && *k == to));
        if undone.len() != before {
            self.db.write(|t| t.put(UNDONE, &undone))?;
        }
        Ok(())
    }

    /// Whether this computer may ask `to` to drop a stale copy of `chat`: `Some(Some(seq))` when this computer recorded
    /// taking back a move of `chat` to `to` at entry `seq`, `Some(None)` when its kept log holds no move of `chat` from
    /// `to` to this computer (covers moves taken back by a previous build), and `None` otherwise so a stale copy never
    /// drops the real chat.
    pub(crate) fn may_drop_stale(&self, chat: &str, to: KeyId) -> Option<Option<u64>> {
        if let Some(seq) = (self.moves_undone().into_iter())
            .filter(|(c, k, _)| c == chat && *k == to)
            .map(|(_, _, seq)| seq)
            .max()
        {
            return Some(Some(seq));
        }
        let own_takeover = self
            .hosted(chat)
            .is_some_and(|s| s.stale_takeover_from(&to) || s.ever_took_over_from(&to));
        (!own_takeover).then_some(None)
    }

    fn team_moves_done(&self) -> BTreeSet<(String, String)> {
        self.db.get(TEAM_DONE).ok().flatten().unwrap_or_default()
    }

    /// The teams that go to another computer of this person's on their own, each with that computer: one this computer
    /// runs goes to the host when no chat of it runs here or holds a move (that chat's move carries the team); one whose
    /// move this computer made goes on to the computer it names until that computer has its chain. Nothing while a
    /// chain change waits to be stored.
    pub(crate) fn team_host_moves(&self) -> Vec<(String, KeyId)> {
        if self.teams_dirty {
            return vec![];
        }
        let me = self.key();
        let mine = self.social.device_keys();
        let to = self.device_host().filter(|k| *k != me && mine.contains(k));
        let chats = |tid: &str| {
            (self.hosted_ids().iter()).any(|c| {
                self.hosted(c).is_some_and(|s| {
                    s.roster().team.as_deref() == Some(tid)
                        && (*s.state() == HostState::Active || s.move_held())
                })
            })
        };
        let mut done = None;
        let mut out = vec![];
        for (tid, log) in &self.teams {
            let t = log.team();
            let Some(owner) = t.owner().map(|o| o.key) else {
                continue;
            };
            if t.deleted {
                continue;
            }
            if owner == me {
                if let Some(to) = to.filter(|_| !chats(tid)) {
                    out.push((tid.clone(), to));
                }
                continue;
            }
            let made = mine.contains(&owner) && log.entries().last().is_some_and(|e| e.key == me);
            let done = done.get_or_insert_with(|| self.team_moves_done());
            if made && !done.contains(&(tid.clone(), log.head().to_string())) {
                out.push((tid.clone(), owner));
            }
        }
        out
    }

    /// Open `Target::Team` codes held here for team `tid` (both live open codes and any snapshotted while
    /// `host_move_team` finishes shipping).
    fn open_team_codes_for(&self, tid: &str) -> Vec<MovedCode> {
        let mut out: Vec<MovedCode> = self
            .book
            .codes()
            .iter()
            .filter(|c| c.state == CodeState::Open)
            .filter_map(|c| {
                let Some(Target::Team { team_id, role, .. }) = &c.target else {
                    return None;
                };
                if team_id != tid || *role == TeamRole::Owner {
                    return None;
                }
                let code = self.open_code_of(&c.id)?;
                Some(MovedCode {
                    code: code.display(),
                    role: *role,
                    auto_accept: c.auto_accept,
                    created_at: c.created_at,
                    expires_at: c.expires_at,
                })
            })
            .collect();
        if let Some(handing) = self.handing_over_codes.get(tid) {
            for c in handing {
                if !out.iter().any(|x| x.code == c.code) {
                    out.push(c.clone());
                }
            }
        }
        out.truncate(MAX_OPEN_CODES);
        out
    }

    /// Team `tid` moved away from this computer: close and revoke its open codes (snapshotting them into
    /// `handing_over_codes` when `snapshot` is true so `host_move_team` can ship them), and decline any pending
    /// requests so waiting joiners get a clean `Declined` instead of hanging on a host that can no longer enroll them.
    fn retire_moved_team_codes(&mut self, tid: &str, snapshot: bool, now: i64) {
        if snapshot {
            let codes = self.open_team_codes_for(tid);
            if !codes.is_empty() {
                self.handing_over_codes.insert(tid.into(), codes);
            }
        }
        let open_ids: Vec<String> = self
            .book
            .codes()
            .iter()
            .filter(|c| {
                c.state == CodeState::Open
                    && matches!(&c.target, Some(Target::Team { team_id, .. }) if team_id == tid)
            })
            .map(|c| c.id.clone())
            .collect();
        for id in open_ids {
            self.book.revoke(&id);
            self.close_code(&id);
        }
        let pending_reqs: Vec<String> = self
            .book
            .pending()
            .iter()
            .filter(|r| matches!(&r.target, Some(Target::Team { team_id, .. }) if team_id == tid))
            .map(|r| r.id.clone())
            .collect();
        for req in pending_reqs {
            let _ = self.book.decline(&req, now);
        }
        self.sync_codes(now);
    }

    /// Chat `chat` moved away from this computer: close its open chat codes and decline pending requests on this host.
    fn retire_moved_chat_codes(&mut self, chat: &str, now: i64) {
        let open_ids: Vec<String> = self
            .book
            .codes()
            .iter()
            .filter(|c| {
                c.state == CodeState::Open
                    && matches!(&c.target, Some(Target::Chat { chat_id, .. }) if chat_id == chat)
            })
            .map(|c| c.id.clone())
            .collect();
        for id in open_ids {
            self.book.revoke(&id);
            self.close_code(&id);
        }
        let pending_reqs: Vec<String> = self
            .book
            .pending()
            .iter()
            .filter(|r| matches!(&r.target, Some(Target::Chat { chat_id, .. }) if chat_id == chat))
            .map(|r| r.id.clone())
            .collect();
        for req in pending_reqs {
            let _ = self.book.decline(&req, now);
        }
        self.sync_codes(now);
    }

    /// Stage open workspace invites and team join codes carried with a move onto this computer, replacing any earlier
    /// staged state for `tid` (so a taken-back move's revoked codes or withdrawn invites cannot activate later);
    /// activated immediately when this computer already owns `tid`, otherwise once the moved chain naming this computer
    /// arrives.
    fn stage_moved_team_state(
        &mut self,
        tid: &str,
        ws_invites: Vec<MovedWsInvite>,
        codes: Vec<MovedCode>,
        now: i64,
    ) {
        if is_workspace_id(tid) {
            self.ws_stage_moved(tid, ws_invites, now);
        }
        let mut next = vec![];
        for c in codes.into_iter().take(MAX_OPEN_CODES) {
            if c.role != TeamRole::Owner
                && c.expires_at > now
                && next.len() < MAX_OPEN_CODES
                && !next.iter().any(|x: &MovedCode| x.code == c.code)
            {
                next.push(c);
            }
        }
        if next.is_empty() {
            self.staged_codes.remove(tid);
        } else {
            self.staged_codes.insert(tid.into(), next);
        }
        if self
            .teams
            .get(tid)
            .and_then(|l| l.team().owner())
            .is_some_and(|o| o.key == self.key())
        {
            self.activate_moved_team_state(tid, now);
        }
    }

    /// Activate staged workspace invites and open team join codes for `tid` now that this computer owns `tid`.
    pub(crate) fn activate_moved_team_state(&mut self, tid: &str, now: i64) {
        let Some(team) = self.teams.get(tid).map(|l| l.team().clone()) else {
            return;
        };
        if team.owner().map(|o| o.key) != Some(self.key()) {
            return;
        }
        if is_workspace_id(tid) {
            self.ws_activate_staged(tid, now);
        }
        let Some(codes) = self.staged_codes.remove(tid) else {
            return;
        };
        let mut opened = false;
        for c in codes.into_iter().take(MAX_OPEN_CODES) {
            if c.role == TeamRole::Owner {
                continue;
            }
            let Ok(parsed) = Code::parse(&c.code) else {
                continue;
            };
            if parsed.kind() != CodeKind::Invitation {
                continue;
            }
            // A single-use code already redeemed on the old host during ship must never reopen here.
            if team.has_invite_hash(&seq_peer::roster::invite_hash(&parsed.team_secret())) {
                continue;
            }
            let target = Target::Team {
                team_id: tid.into(),
                name: team.name.clone(),
                role: c.role,
            };
            if let Ok(Some(open)) = self.book.import_team_code(
                parsed.clone(),
                target,
                c.auto_accept,
                c.created_at,
                c.expires_at,
                now,
            ) {
                self.open_code(open.id, parsed);
                opened = true;
            }
        }
        if opened {
            self.sync_codes(now);
        }
    }

    /// Team `tid`, which this computer runs, goes to the host `to`: the team op naming it is appended and stored, open
    /// workspace invites and team join codes are retired here (and snapshotted for shipping), and this computer hands
    /// the move over to the team's people from now on.
    pub(crate) fn team_host_move(&mut self, tid: &str, to: KeyId, now: i64) -> R<()> {
        let runs = self
            .teams
            .get(tid)
            .and_then(|l| l.team().owner())
            .map(|o| o.key);
        if runs != Some(self.key()) || !self.team_host_moves().contains(&(tid.to_string(), to)) {
            return Err("the host changed while it was asked".into());
        }
        let req = TeamLog::request(&self.id, tid, TeamOp::MoveHost { key: to }, now);
        // The chain with its team op (and any invites/codes) must ship: past the append only `to` changes the team.
        let mut moved = self
            .teams
            .get(tid)
            .cloned()
            .ok_or("that team is not here")?;
        moved
            .append(&self.id, &req, now)
            .map_err(|e| format!("{e:?}"))?;
        let ws_invites = if is_workspace_id(tid) {
            self.ws_open_invites_for(tid, now)
        } else {
            vec![]
        };
        let codes = self.open_team_codes_for(tid);
        team_payload_parts(&moved, &ws_invites, &codes, true)?;
        self.append_team_request(tid, &req, now)?;
        if is_workspace_id(tid) {
            self.ws_withdraw_moved(tid, true, now);
        }
        self.retire_moved_team_codes(tid, true, now);
        self.emit("peers://team", json!({ "team_id": tid }));
        Ok(())
    }

    /// Team `tid`'s chain in parts, for the computer it moved to.
    pub(crate) fn team_parts(&self, tid: &str) -> R<Vec<String>> {
        self.team_parts_with(tid, true, now_ms())
    }

    fn team_parts_with(&self, tid: &str, use_bundle: bool, now: i64) -> R<Vec<String>> {
        let log = self.teams.get(tid).ok_or("that team is not here")?;
        let ws_invites = if use_bundle && is_workspace_id(tid) {
            self.ws_open_invites_for(tid, now)
        } else {
            vec![]
        };
        let codes = if use_bundle {
            self.open_team_codes_for(tid)
        } else {
            vec![]
        };
        team_payload_parts(log, &ws_invites, &codes, use_bundle)
    }

    /// The computer team `tid` moved to has its chain as it stands here: nothing more goes.
    pub(crate) fn team_handed(&mut self, tid: &str) -> R<()> {
        let head = self.teams.get(tid).ok_or("that team is not here")?.head();
        let mut done = self.team_moves_done();
        done.insert((tid.to_string(), head.to_string()));
        self.db.write(|t| t.put(TEAM_DONE, &done))?;
        self.ws_clear_handing_over(tid);
        self.handing_over_codes.remove(tid);
        Ok(())
    }

    /// Step 2: log the move of chat `chat` to computer `to` and store it retired. Nothing to do when it is retired
    /// there already; refused while a turn runs in it.
    pub(crate) fn host_move_retire(&mut self, chat: &str, to: KeyId, now: i64) -> R<()> {
        let s = self.hosted(chat).ok_or("that chat is not hosted here")?;
        match s.state() {
            HostState::Retired { host } if *host == to => return Ok(()),
            HostState::Active => {}
            _ => return Err("that chat does not run here any more".into()),
        }
        if self.turn_runs(chat) {
            return Err("a turn runs in that chat".into());
        }
        // Checked now, appended once the move is told ([`Machine::host_move_done`]).
        self.team_place(chat, to, now)?;
        // Where the new host said it can be reached: members that never met it dial it there once they follow.
        let addr = self.dev.addrs.get(&to).cloned();
        self.with_host(chat, |s, _| s.move_host(to, addr, now))?
            .map_err(super::ops::refusal_text)?;
        if let Err(e) = self.host_move_parts(chat) {
            // Not shipped, so not done: the move goes back before the point of no return.
            let _ = self.with_host(chat, |s, _| s.undo_move());
            return Err(e);
        }
        if let Err(e) = self.persist() {
            // Not stored, so not done: the chat runs here as before, and no member heard of the move (held).
            let _ = self.with_host(chat, |s, _| s.undo_move());
            return Err(e);
        }
        Ok(())
    }

    /// Team chat `chat`'s team with its owner moved to `to` (a team chat's owner key is the one the team names): the
    /// chain held here with the team op this computer, the team host, appends. `None` for a chat without a team, or when
    /// the team names `to` already.
    fn team_place(&self, chat: &str, to: KeyId, now: i64) -> R<Option<(String, TeamLog)>> {
        let s = self.hosted(chat).ok_or("that chat is not hosted here")?;
        let Some(tid) = s.roster().team.clone() else {
            return Ok(None);
        };
        let person = s.roster().owner().map(|o| o.id.clone()).unwrap_or_default();
        let log = self.teams.get(&tid).ok_or("that chat's team is not here")?;
        match log.team().person(&person).map(|p| p.key) {
            Some(k) if k == to => Ok(None),
            Some(k) if k == self.key() => {
                let req = TeamLog::request(&self.id, &tid, TeamOp::MoveHost { key: to }, now);
                let mut moved = log.clone();
                (moved.append(&self.id, &req, now)).map_err(|e| format!("{e:?}"))?;
                Ok(Some((tid, moved)))
            }
            _ => Err("the team does not name this computer for that chat's owner".into()),
        }
    }

    /// Step 3: the retired chat's save in parts.
    pub(crate) fn host_move_parts(&self, chat: &str) -> R<Vec<String>> {
        self.host_move_parts_with(chat, true)
    }

    /// Step 3: the retired chat's save in parts, omitting `ws_invites` and `codes` when the target did not advertise
    /// `workspace: true` (so join code secrets are never sent to an older build that ignores them).
    fn host_move_parts_with(&self, chat: &str, include_workspace: bool) -> R<Vec<String>> {
        let s = self.hosted(chat).ok_or("that chat is not hosted here")?;
        let meta = ChatMeta {
            project: None,
            ..self.chat_meta(chat).cloned().unwrap_or_default()
        };
        let tid = s.roster().team.as_deref();
        let team = tid
            .and_then(|t| self.teams.get(t))
            .map(|l| l.entries().to_vec());
        let owns_team = include_workspace
            && tid
                .and_then(|t| self.teams.get(t))
                .and_then(|l| l.team().owner())
                .is_some_and(|o| o.key == self.key());
        let ws_invites = match tid {
            Some(t) if owns_team && is_workspace_id(t) => self.ws_open_invites_for(t, now_ms()),
            _ => vec![],
        };
        let codes = match tid {
            Some(t) if owns_team => self.open_team_codes_for(t),
            _ => vec![],
        };
        let (saved, log) = s.move_save();
        let bundle = Bundle {
            saved,
            log,
            meta,
            team,
            ws_invites,
            codes,
        };
        let text = crate::json_to_string(&bundle).map_err(|e| e.to_string())?;
        let parts = split(&text);
        if parts.len() > MAX_PARTS {
            return Err("that chat is too large to move".into());
        }
        Ok(parts)
    }

    /// Step 1's other check: the files the owner shared in chat `chat` that this computer keeps fit what a move ships.
    pub(crate) fn host_move_files_fit(&self, chat: &str) -> R<()> {
        let s = self.hosted(chat).ok_or("that chat is not hosted here")?;
        let bytes: u64 = s.own_files().iter().map(|m| m.size).sum();
        if bytes > MAX_FILES {
            return Err("that chat's files are too large to move".into());
        }
        Ok(())
    }

    /// Step 3's files: file `hash` of chat `chat` in base64 parts, or none when this computer does not keep it.
    pub(crate) fn host_move_file_parts(&self, chat: &str, hash: &str) -> R<Option<Vec<String>>> {
        let s = self.hosted(chat).ok_or("that chat is not hosted here")?;
        let Some(bytes) = s.file_bytes(hash) else {
            return Ok(None);
        };
        let parts = split(&base64::engine::general_purpose::STANDARD.encode(bytes));
        if parts.len() > MAX_PARTS {
            return Err("that file is too large to move".into());
        }
        Ok(Some(parts))
    }

    /// Step 4. Not to a computer that is no longer the person's: that move is taken back instead. A team chat's team
    /// op goes with the release, in the same write, so a told move always moved its team and one taken back never did;
    /// a move its team can no longer follow is taken back.
    pub(crate) fn host_move_done(&mut self, chat: &str, to: KeyId, now: i64) -> R<()> {
        if !self.social.device_keys().contains(&to) {
            return Err("that computer is no longer one of yours".into());
        }
        let mut moved_team: Option<String> = None;
        if self.hosted(chat).is_some_and(HostSession::move_held) {
            let team = match self.team_place(chat, to, now) {
                Ok(team) => team,
                Err(e) => {
                    self.host_move_back(chat)?;
                    return Err(e);
                }
            };
            self.with_host(chat, |s, _| s.release_move())?;
            if let Some((tid, log)) = team {
                self.teams.insert(tid.clone(), log);
                self.teams_dirty = true;
                moved_team = Some(tid);
            }
        } else if self.teams_dirty {
            moved_team = self.hosted(chat).and_then(|s| s.roster().team.clone());
        }
        // Nothing to store when the release is stored already.
        self.persist()?;
        if let Some(tid) = moved_team {
            if is_workspace_id(&tid) {
                self.ws_withdraw_moved(&tid, false, now);
            }
            self.retire_moved_team_codes(&tid, false, now);
            if let Some(t) = self.teams.get(&tid).map(|l| l.team().clone()) {
                self.social.set_team(&t);
                self.team_changed(&tid);
                self.sync_links();
                self.emit("peers://team", json!({ "team_id": tid }));
            }
        }
        self.retire_moved_chat_codes(chat, now);
        let head = self.hosted(chat).map(HostSession::head).unwrap_or(0);
        let mut done = self.moves_done();
        done.insert((chat.to_string(), head));
        // A team moved with its chat reaches the new host by the hand-over: not sent on its own as well.
        let team = (self.hosted(chat).and_then(|s| s.roster().team.clone()))
            .and_then(|tid| Some((tid.clone(), self.teams.get(&tid)?.head().to_string())));
        let mut teams_done = self.team_moves_done();
        let moved = team.is_some_and(|t| teams_done.insert(t));
        self.db.write(|t| {
            t.put(DONE, &done)?;
            if moved {
                t.put(TEAM_DONE, &teams_done)?;
            }
            Ok(())
        })?;
        self.clear_move_undone(chat, to)
    }

    /// The move of chat `chat`, not told yet, is taken back: the chat runs here again, and the target and entry of the
    /// taken-back move are remembered so a copy that computer took can be dropped if it is linked again.
    pub(crate) fn host_move_back(&mut self, chat: &str) -> R<()> {
        let taken_back = self.hosted(chat).and_then(|s| match s.state() {
            HostState::Retired { host } if s.move_held() => Some((*host, s.head() + 1)),
            _ => None,
        });
        if self.with_host(chat, |s, _| s.undo_move())? {
            self.persist()?;
            if let Some((to, seq)) = taken_back {
                let mut undone = self.moves_undone();
                undone.insert((chat.to_string(), to, seq));
                self.db.write(|t| t.put(UNDONE, &undone))?;
            }
        }
        Ok(())
    }

    /// The new host's side of a move: [`PREPARE`], [`TAKE`], [`FILE`], and [`DROP`].
    pub(crate) fn host_move_answer(
        &mut self,
        from: KeyId,
        method: &str,
        args: &Value,
        now: i64,
    ) -> Result<Value, Refusal> {
        let id = if method == TEAM { "team" } else { "chat" };
        let chat = args[id].as_str().unwrap_or_default().to_string();
        if !super::views::valid_id(&chat) {
            return Err(Refusal::new("invalid", format!("not a {id} id")));
        }
        if method == DROP {
            return self.host_move_drop(from, &chat, args);
        }
        if self.consent.is_none() {
            // The person picked this computer as the host, and said yes to the notice on the computer that asks (it
            // hosts the chat): that yes counts here too, signed as this computer's own, so the move never waits on a
            // notice nothing on this computer shows.
            if ![PREPARE, TEAM].contains(&method) || !self.is_host() {
                return Err(refused(
                    "This computer has not acknowledged the risk notice for shared chats.",
                ));
            }
            self.acknowledge(now).map_err(refused)?;
        }
        if method == TEAM {
            return self.host_move_team(&chat, args, now);
        }
        if self.joined_session(&chat).is_some() {
            return Err(refused("This computer is a member of that chat."));
        }
        if method == FILE {
            return self.host_move_file(&chat, args);
        }
        if method == PREPARE && args["retired"] == true {
            // A move going on asks only whether this build takes a team/workspace chat's chain, whether it took the
            // chat or not.
            return Ok(json!({ "ok": true, "team": true, "workspace": true }));
        }
        if self.taken(&chat) {
            // Only the computer that runs the chat asks to prepare: two running means one is a copy of a move taken
            // back, which no member follows; the old host drops a provably stale copy with [`DROP`] before preparing.
            if method == PREPARE {
                return Err(Refusal::new(
                    "already_hosted",
                    "This computer runs that chat already.",
                ));
            }
            return Ok(self.took(&chat));
        }
        if method == PREPARE {
            // `team`: this build takes a team chat's chain with it (an older one leaves it out and gets no team chat).
            // `workspace`: this build also takes a shared workspace's invites and open join codes.
            // `addr`: where this computer can be reached, for the chat's members to follow it here.
            return Ok(json!({
                "ok": true,
                "team": true,
                "workspace": true,
                "addr": self.net.addr(),
            }));
        }
        let Some(text) = self.taking.put(&chat, args)? else {
            return Ok(json!({ "ok": true, "done": false }));
        };
        self.take_up(from, &chat, &text, now)
    }

    /// A chat taken here: done, with the files the owner shared in it that this computer still lacks.
    fn took(&self, chat: &str) -> Value {
        let want = (self.hosted(chat))
            .map(HostSession::files_missing)
            .unwrap_or_default();
        json!({ "ok": true, "done": true, "want": want })
    }

    /// One part of file `hash` of a chat taken here; at the last one this computer keeps it. A file it does not lack
    /// answers done at once.
    fn host_move_file(&mut self, chat: &str, args: &Value) -> Result<Value, Refusal> {
        if !self.taken(chat) {
            return Err(refused("That chat has not moved here."));
        }
        let hash = args["hash"].as_str().unwrap_or_default();
        let lacks =
            (self.hosted(chat)).is_some_and(|s| s.files_missing().iter().any(|h| h == hash));
        if !lacks {
            return Ok(json!({ "ok": true, "done": true }));
        }
        let Some(data) = self.taking.put(&format!("{chat}/{hash}"), args)? else {
            return Ok(json!({ "ok": true, "done": false }));
        };
        let bytes = (base64::engine::general_purpose::STANDARD.decode(data))
            .map_err(|_| Refusal::new("invalid", "not a file"))?;
        (self.with_host(chat, |s, _| s.take_file(&bytes)))
            .map_err(refused)?
            .map_err(|e| refused(e.detail()))?;
        Ok(json!({ "ok": true, "done": true }))
    }

    /// Drop a copy of `chat` only when it is provably stale: `from` is one of this person's computers, this computer
    /// took `chat` by move from `from`, this computer took no move to `from` back, no member ever followed it, it has
    /// sequenced nothing past that move (at `seq` when given), and no turn runs in it.
    fn host_move_drop(&mut self, from: KeyId, chat: &str, args: &Value) -> Result<Value, Refusal> {
        if !self.answering_keys().contains(&from) {
            return Err(Refusal::new("forbidden", seq_peer::env::NOT_YOURS));
        }
        if self.joined_session(chat).is_some() {
            return Err(refused("This computer is a member of that chat."));
        }
        let seq = if args["seq"].is_null() {
            None
        } else {
            Some(
                args["seq"]
                    .as_u64()
                    .ok_or_else(|| Refusal::new("invalid", "not a log entry"))?,
            )
        };
        if self.hosted(chat).is_none() {
            return Ok(json!({ "ok": true, "dropped": false }));
        }
        if self.turn_runs(chat) {
            return Err(refused("a turn runs in that chat"));
        }
        let move_taken_back =
            (self.moves_undone().into_iter()).any(|(c, k, _)| c == chat && k == from);
        let stale = !move_taken_back
            && self
                .hosted(chat)
                .is_some_and(|s| s.stale_takeover_from(&from) && seq.is_none_or(|n| s.head() == n));
        if !stale {
            return Err(Refusal::new(
                "already_hosted",
                "This computer runs that chat already.",
            ));
        }
        self.forget_chat(chat).map_err(refused)?;
        Ok(json!({ "ok": true, "dropped": true }))
    }

    /// The new host's side of a team's or shared workspace's move on its own ([`TEAM`]): yes to the question, then the
    /// chain (and any open workspace invites and join codes) part by part. At the last part it is kept when it checks
    /// out whole, names this computer the team's host and is the chain held here or ahead of it.
    fn host_move_team(&mut self, tid: &str, args: &Value, now: i64) -> Result<Value, Refusal> {
        if args.get("data").is_none() {
            return Ok(json!({ "ok": true, "workspace": true }));
        }
        let Some(text) = self.taking.put(&format!("/team/{tid}"), args)? else {
            return Ok(json!({ "ok": true, "done": false }));
        };
        let (entries, ws_invites, codes) = match crate::json_from_str::<TeamPayload>(&text)
            .map_err(|_| Refusal::new("invalid", "not a team's chain"))?
        {
            TeamPayload::Legacy(entries) => (entries, vec![], vec![]),
            TeamPayload::Bundle(b) => (b.entries, b.ws_invites, b.codes),
        };
        let log =
            TeamLog::from_entries(&entries).map_err(|e| refused(format!("its team: {e:?}")))?;
        let owner = (log.team().owner())
            .filter(|o| o.key == self.key())
            .map(|o| o.id.clone())
            .ok_or_else(|| refused("That team does not name this computer its host."))?;
        self.take_team(tid, &owner, &entries).map_err(refused)?;
        self.stage_moved_team_state(tid, ws_invites, codes, now);
        self.team_changed(tid);
        Ok(json!({ "ok": true, "done": true }))
    }

    /// This computer hosts chat `chat` with the owner's key its own: a move here already happened.
    fn taken(&self, chat: &str) -> bool {
        self.hosted(chat).is_some_and(|s| {
            *s.state() == HostState::Active && s.roster().owner().map(|o| o.key) == Some(self.key())
        })
    }

    /// Take up the chat `from` moves here, answering as [`TAKE`] does: refused as [`DIVERGED`] when the copy kept here
    /// does not continue into it, and done with nothing more to take when this copy took that very move already (its
    /// answer was lost) and has moved on since: the old host tells its move, and members follow on from here.
    fn take_up(&mut self, from: KeyId, chat: &str, text: &str, now: i64) -> Result<Value, Refusal> {
        let b: Bundle = crate::json_from_str(text).map_err(|e| refused(e.to_string()))?;
        if b.saved.roster.chat_id != chat {
            return Err(refused("that is another chat"));
        }
        let consent = self
            .consent
            .clone()
            .ok_or_else(|| refused("no risk notice here"))?;
        let owner = b.saved.roster.owner().map(|o| o.id.clone());
        if b.saved.roster.team.is_some() && b.team.is_none() {
            return Err(refused("a team chat comes with its team's chain"));
        }
        if let Some(current) = self.hosted(chat) {
            if current.took_move(&from, &b.log) {
                return Ok(json!({ "ok": true, "done": true, "want": [] }));
            }
            if !current.takeover_continues(&from, &b.saved.roster, &b.log) {
                return Err(Refusal::new(
                    DIVERGED,
                    "the incoming chat does not continue the copy here",
                ));
            }
        }
        let team = (b.saved.roster.team.clone()).zip(b.team);
        let s = HostSession::take_over(self.id.clone(), &consent, b.saved, b.log, now)
            .map_err(|e| refused(e.to_string()))?;
        // The team before the chat: a chat taken here is never without its team's chain.
        if let Some((tid, entries)) = &team {
            let was_owner = self
                .teams
                .get(tid)
                .and_then(|l| l.team().owner())
                .is_some_and(|o| o.key == self.key());
            (self.take_team(tid, &owner.unwrap_or_default(), entries)).map_err(refused)?;
            let is_owner = self
                .teams
                .get(tid)
                .and_then(|l| l.team().owner())
                .is_some_and(|o| o.key == self.key());
            if !was_owner && is_owner {
                // Another chat of this team already committed the move: activate anything staged by that earlier chat
                // before applying this bundle.
                self.activate_moved_team_state(tid, now);
            }
            if !is_owner || !b.ws_invites.is_empty() || !b.codes.is_empty() {
                self.stage_moved_team_state(tid, b.ws_invites, b.codes, now);
            }
        }
        // A chat this computer hosted before and moved away from comes back as the new save says.
        if self.hosted(chat).is_some() {
            self.forget_chat(chat).map_err(refused)?;
        }
        self.insert_hosted(s, b.meta).map_err(refused)?;
        if let Some((tid, _)) = team {
            self.team_changed(&tid);
            self.persist().map_err(refused)?;
        }
        Ok(self.took(chat))
    }

    /// A team chat's chain from the computer it moves from: kept when it checks out whole, is team `tid`'s, names the
    /// chat's owner `person` at this computer or another of this person's (the old one names itself until the move is
    /// told), and is the chain held here or ahead of it (this computer may have taken the team with another of its chats
    /// already, and gone on since).
    fn take_team(&mut self, tid: &str, person: &str, entries: &[Signed]) -> R<()> {
        let log = TeamLog::from_entries(entries).map_err(|e| format!("its team: {e:?}"))?;
        let t = log.team();
        let at = t.person(person).map(|p| p.key);
        let ours = at.is_some_and(|k| k == self.key() || self.social.device_keys().contains(&k));
        if t.id != tid || !ours {
            return Err("its team does not name this person's computers".into());
        }
        if let Some(held) = self.teams.get(tid) {
            let n = held.entries().len().min(entries.len());
            if held.entries()[..n] != entries[..n] {
                return Err("its team's chain is not the one here".into());
            }
            if held.entries().len() >= entries.len() {
                return Ok(());
            }
        }
        let was_owner = self
            .teams
            .get(tid)
            .and_then(|l| l.team().owner())
            .is_some_and(|o| o.key == self.key());
        let is_owner = t.owner().is_some_and(|o| o.key == self.key());
        if !was_owner
            && is_owner
            && is_workspace_id(tid)
            && !self.ws_moved_in.iter().any(|(x, _)| x == tid)
        {
            self.ws_moved_in.push((tid.into(), t.name.clone()));
        }
        self.social.set_team(t);
        self.teams.insert(tid.into(), log);
        self.save_teams()?;
        self.sync_links();
        self.emit("peers://team", json!({ "team_id": tid }));
        Ok(())
    }
}

/// The pump's part: at most once every [`EVERY_MS`], while a move is due and none runs, run the moves on a thread of
/// their own (each step asks another computer and waits).
#[derive(Default)]
pub(crate) struct Mover {
    busy: Arc<AtomicBool>,
    last: i64,
}

impl Mover {
    pub(crate) fn tick(&mut self, peers: &Peers, now: i64) {
        if self.busy.load(SeqCst) || now - self.last < EVERY_MS {
            return;
        }
        self.last = now;
        let Some(env) = peers.env().cloned() else {
            return;
        };
        if !peers.with_quiet(|m| Ok(m.moves_due())).unwrap_or(false) {
            return;
        }
        self.busy.store(true, SeqCst);
        let (busy, peers) = (self.busy.clone(), peers.clone());
        let spawned = std::thread::Builder::new()
            .name("peer-host-move".into())
            .spawn(move || {
                move_hosts(&peers, &mut |to, method, args| {
                    env.call(to, method, args, seq_peer::env::TIMEOUT)
                });
                busy.store(false, SeqCst);
                peers.wake().notify();
            });
        if spawned.is_err() {
            self.busy.store(false, SeqCst);
        }
    }

    /// Next retry time when a chat still waits to move (`None` while idle or already moving).
    pub(crate) fn next_deadline(&self, peers: &Peers, now: i64) -> Option<i64> {
        if self.busy.load(SeqCst) || peers.env().is_none() {
            return None;
        }
        if !peers.with_quiet(|m| Ok(m.moves_due())).unwrap_or(false) {
            return None;
        }
        Some(
            self.last
                .saturating_add(EVERY_MS)
                .max(now.saturating_add(20)),
        )
    }
}

impl Machine {
    /// A chat or a team goes to another computer.
    fn moves_due(&self) -> bool {
        !self.host_moves().is_empty() || !self.team_host_moves().is_empty()
    }
}

/// Ask another computer: its key, the method, the arguments.
pub(crate) type Ask<'a> = dyn FnMut(KeyId, &str, Value) -> Result<Value, Refusal> + 'a;

/// Move every chat due ([`Machine::host_moves`]), then every team due on its own ([`Machine::team_host_moves`]),
/// asking the new host through `ask`. The machine is locked only for each step here, never while another computer is
/// asked. A chat or team that cannot move now is left as it is for the next try, and the reason is noted.
pub(crate) fn move_hosts(peers: &Peers, ask: &mut Ask<'_>) {
    let due = peers.with_quiet(|m| Ok(m.host_moves())).unwrap_or_default();
    for (chat, to) in due {
        if let Err(why) = move_one(peers, &chat, to, ask) {
            let _ = peers.with_quiet(|m| {
                m.note_error(format!("chat {chat} did not move to the host yet: {why}"));
                Ok(())
            });
        }
    }
    let teams = (peers.with_quiet(|m| Ok(m.team_host_moves()))).unwrap_or_default();
    for (tid, to) in teams {
        if let Err(why) = move_team(peers, &tid, to, ask) {
            let _ = peers.with_quiet(|m| {
                m.note_error(format!("team {tid} did not move to the host yet: {why}"));
                Ok(())
            });
        }
    }
}

/// Team `tid` goes to computer `to` on its own: when this computer runs it, the new host is asked first and the team op
/// naming it appended (the point of no return: from here only `to` changes the team); then the chain (and any open
/// workspace invites and join codes) goes there until it says it has it.
fn move_team(peers: &Peers, tid: &str, to: KeyId, ask: &mut Ask<'_>) -> R<()> {
    let workspace = is_workspace_id(tid);
    let runs = peers.with_quiet(|m| {
        let owner = m.teams.get(tid).and_then(|l| l.team().owner());
        Ok(owner.is_some_and(|o| o.key == m.key()))
    })?;
    if runs {
        // Everything that can refuse the move is asked before the team op: a team named on a computer that never gets
        // its chain runs nowhere.
        peers.with_quiet(|m| m.team_parts(tid))?;
    }
    // Asked on every try (including retries) so a plain team's handed-over codes still ship to a build that takes
    // bundles and a shared workspace never ships to a host that downgraded.
    let ok = ask(to, TEAM, json!({ "team": tid })).map_err(|r| r.message)?;
    let supports_bundle = ok["workspace"] == true;
    if workspace && !supports_bundle {
        return Err("that computer cannot take a shared workspace yet".into());
    }
    if runs {
        peers.with(|m| m.team_host_move(tid, to, now_ms()))?;
    }
    let parts = peers.with_quiet(|m| m.team_parts_with(tid, supports_bundle, now_ms()))?;
    let n = parts.len();
    for (i, data) in parts.into_iter().enumerate() {
        let args = json!({ "team": tid, "part": i, "parts": n, "data": data });
        if ask(to, TEAM, args).map_err(|r| r.message)?["done"] == true {
            return peers.with(|m| m.team_handed(tid));
        }
    }
    Err("the new host did not take every part of the team".into())
}

fn move_one(peers: &Peers, chat: &str, to: KeyId, ask: &mut Ask<'_>) -> R<()> {
    if peers.with_quiet(|m| Ok(m.key() == to))? {
        return peers.with(|m| m.host_move_back(chat));
    }
    let (active, team, workspace) = peers.with_quiet(|m| {
        let s = m.hosted(chat);
        let tid = s.and_then(|s| s.roster().team.as_deref());
        Ok((
            s.is_some_and(|s| *s.state() == HostState::Active),
            tid.is_some(),
            tid.is_some_and(is_workspace_id),
        ))
    })?;
    if active {
        // Everything that can refuse the move is asked before the retire, the point of no return: a chat retired here
        // and never taken up there would run nowhere.
        peers.with_quiet(|m| m.host_move_parts(chat))?;
        peers.with_quiet(|m| m.host_move_files_fit(chat))?;
    }
    let mut supports_workspace = false;
    if active || team {
        // A team or workspace chat's move going on asks again: the new host may run an older build by now.
        let mut args = json!({ "chat": chat });
        if !active {
            args["retired"] = json!(true);
        }
        let ok = match ask(to, PREPARE, args.clone()) {
            Ok(v) => v,
            Err(r) if active && r.code == "already_hosted" => {
                let Some(seq) = peers.with_quiet(|m| Ok(m.may_drop_stale(chat, to)))? else {
                    return Err(r.message);
                };
                let mut drop_args = json!({ "chat": chat });
                if let Some(n) = seq {
                    drop_args["seq"] = json!(n);
                }
                ask(to, DROP, drop_args).map_err(|e| e.message)?;
                peers.with_quiet(|m| m.clear_move_undone(chat, to))?;
                ask(to, PREPARE, args).map_err(|e| e.message)?
            }
            Err(r) => return Err(r.message),
        };
        if team && ok["team"] != true {
            return Err("that computer cannot take a team chat yet".into());
        }
        supports_workspace = ok["workspace"] == true;
        if workspace && !supports_workspace {
            return Err("that computer cannot take a shared workspace yet".into());
        }
        if let Some(a) = serde_json::from_value::<PeerAddr>(ok["addr"].clone())
            .ok()
            .filter(PeerAddr::valid)
        {
            peers.with_quiet(|m| {
                m.learn_addr(to, a);
                Ok(())
            })?;
        }
    }
    if active {
        let due = |m: &Machine| m.host_moves().contains(&(chat.to_string(), to));
        let asked = peers.with(|m| {
            if !due(m) {
                return Err("the host changed while it was asked".into());
            }
            if m.ask_place(chat, to)? {
                return Ok(true);
            }
            m.host_move_retire(chat, to, now_ms()).map(|()| false)
        })?;
        if asked {
            // The team host, another person's machine, moves this person's place first: the chat moves once the team
            // names `to`.
            return Ok(());
        }
    }
    let parts = peers.with_quiet(|m| m.host_move_parts_with(chat, supports_workspace))?;
    let n = parts.len();
    for (i, data) in parts.into_iter().enumerate() {
        let args = json!({ "chat": chat, "part": i, "parts": n, "data": data });
        let took = match ask(to, TAKE, args) {
            Ok(took) => took,
            Err(r) if r.code == DIVERGED => {
                peers.with(|m| m.host_move_refused(chat, to))?;
                return Err(r.message);
            }
            Err(r) => return Err(r.message),
        };
        if took["done"] == true {
            // Taken up and stored there (a chat taken before says so at its first part); then the files it lacks,
            // before the move is told, so members that follow find them there.
            ship_files(peers, chat, to, &took["want"], ask)?;
            return peers.with(|m| m.host_move_done(chat, to, now_ms()));
        }
    }
    Err("the new host did not take every part".into())
}

/// Ship each file the new host lacks (`want`, from its answer) that this computer keeps, part by part. One kept
/// nowhere is gone already: it is left out.
fn ship_files(peers: &Peers, chat: &str, to: KeyId, want: &Value, ask: &mut Ask<'_>) -> R<()> {
    for hash in (want.as_array().into_iter().flatten()).filter_map(Value::as_str) {
        let Some(parts) = peers.with_quiet(|m| m.host_move_file_parts(chat, hash))? else {
            continue;
        };
        let n = parts.len();
        let mut done = false;
        for (i, data) in parts.into_iter().enumerate() {
            let args = json!({ "chat": chat, "hash": hash, "part": i, "parts": n, "data": data });
            if ask(to, FILE, args).map_err(|r| r.message)?["done"] == true {
                done = true;
                break;
            }
        }
        if !done {
            return Err("the new host did not take every part of a file".into());
        }
    }
    Ok(())
}

/// The answering side's entry for the `env` channel: `None` for a method that is not a move's.
pub(crate) fn answer(
    peers: &Peers,
    from: KeyId,
    method: &str,
    args: &Value,
) -> Option<Result<Value, Refusal>> {
    if ![PREPARE, TAKE, FILE, DROP, TEAM].contains(&method) {
        return None;
    }
    let r = peers.with(|m| Ok(m.host_move_answer(from, method, args, now_ms())));
    Some(r.unwrap_or_else(|e| Err(Refusal::new("unavailable", e))))
}

#[cfg(test)]
mod tests;
