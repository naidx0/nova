//! Moving the host: when the person picks another of their computers as the host (`device_host`), the group chats
//! with other people that this computer hosts move there, so shared work keeps running on the computer that stays on.
//! A link's chat between the person's own computers (`dev-…`) never moves. A team chat moves when this computer runs
//! its team: the person's place in the team (and with it the team host) goes first, and the team's chain goes with the
//! chat. One whose team another person runs, or a shared workspace's, stays.
//!
//! One chat moves in four steps, each safe to run again after a crash:
//! 1. ask: the new host says it can take the chat ([`PREPARE`]); a refusal changes nothing here.
//! 2. retire: this computer logs `MemberOp::MoveHost` (the owner's machine key becomes the new host's) and stores the
//!    chat retired; for a team chat it first appends `TeamOp::MoveHost` to the team's chain. From here on it sequences
//!    nothing more: there is never a second active host. It still answers the chat's members with its log and
//!    `host_moved`, so a member that was away learns where the chat went.
//! 3. ship: the retired chat's save and log (and a team chat's chain) go to the new host in parts ([`TAKE`], each well
//!    under the `env` channel's 512 KiB frame). The new host takes it up (`HostSession::take_over`) and stores it
//!    before it answers; a chat it already took answers yes again.
//! 4. done: the move is remembered here (`host_moves_done`) and not shipped again.
//!
//! A move stopped before step 2 starts again from step 1; one stopped after it goes on from step 3 (a retired chat whose
//! new host is one of this person's computers and whose move is not done).
use super::commands::{now_ms, Peers};
use super::machine::{ChatMeta, Machine};
use crate::R;
use seq_peer::env::Refusal;
use seq_peer::host::{HostSaved, SavedEntry};
use seq_peer::id::KeyId;
use seq_peer::roster::MemberOp;
use seq_peer::team::{Signed, TeamLog, TeamOp};
use seq_peer::ws_invite::is_workspace_team;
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
/// Bytes of the save per part: escaped again inside the channel's frame, it stays far under its 512 KiB.
const PART: usize = if cfg!(test) { 4 * 1024 } else { 128 * 1024 };
/// Most parts one save may have (a chat's save is a few MiB at most).
const MAX_PARTS: usize = if cfg!(test) { 32 } else { 1024 };
/// How often the pump looks for a move due, and how long a move that failed waits to be tried again.
const EVERY_MS: i64 = 10_000;
/// Where the moves this computer finished are kept: chat and the log entry of its move.
const DONE: &str = "host_moves_done";

/// What the new host takes up: the retired chat's save, its kept log and what the app keeps about it (never the
/// project folder, which is a path on this computer), and for a team chat the team's chain.
#[derive(Serialize, Deserialize)]
struct Bundle {
    saved: HostSaved,
    log: Vec<SavedEntry>,
    meta: ChatMeta,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    team: Option<Vec<Signed>>,
}

/// Parts of saves on their way here, by chat.
#[derive(Default)]
pub(crate) struct Taking(HashMap<String, Vec<Option<String>>>);

fn refused(why: impl Into<String>) -> Refusal {
    Refusal::new("refused", why)
}

impl Machine {
    /// The chats this computer hosts that go to another computer of this person's: an active one when the host is
    /// another computer (a team chat as [`Machine::team_move`] says), and one retired to a computer of this person's
    /// whose move is not done. A link's chat stays.
    pub(crate) fn host_moves(&self) -> Vec<(String, KeyId)> {
        let to = self.device_host().filter(|k| *k != self.key());
        let mine = self.social.device_keys();
        let due: Vec<(String, KeyId, u64)> = (self.hosted_ids().into_iter())
            .filter(|c| !c.starts_with("dev-"))
            .filter_map(|c| {
                let s = self.hosted(&c)?;
                let k = match s.state() {
                    HostState::Active if s.roster().team.is_some() => {
                        self.team_move(s, to, &mine)?
                    }
                    HostState::Active => to?,
                    HostState::Retired { host } if mine.contains(host) => *host,
                    _ => return None,
                };
                Some((c, k, s.head()))
            })
            .collect();
        if due.is_empty() {
            return vec![];
        }
        let done = self.moves_done();
        (due.into_iter())
            .filter(|(c, _, head)| !done.contains(&(c.clone(), *head)))
            .map(|(c, k, _)| (c, k))
            .collect()
    }

    /// Where an active team chat goes: to the computer the team now names its owner with, when that is another of this
    /// person's (the place moved first, the chat follows it whatever the host is now); to the host when this computer
    /// runs the team and is still that place (the place moves with the chat). Nowhere when another person runs the team
    /// (only that machine appends to it) or it is a shared workspace (whose host keeps more than the chain).
    fn team_move(&self, s: &HostSession, to: Option<KeyId>, mine: &[KeyId]) -> Option<KeyId> {
        let team = self.teams.get(s.roster().team.as_deref()?)?.team();
        if team.deleted || is_workspace_team(team) {
            return None;
        }
        let place = team.person(&s.roster().owner()?.id)?.key;
        if place != self.key() {
            return mine.contains(&place).then_some(place);
        }
        to.filter(|_| team.owner().map(|o| o.key) == Some(place))
    }

    fn moves_done(&self) -> BTreeSet<(String, u64)> {
        self.db.get(DONE).ok().flatten().unwrap_or_default()
    }

    /// Step 2: log the move of chat `chat` to computer `to` and store it retired. Nothing to do when it is retired
    /// there already.
    pub(crate) fn host_move_retire(&mut self, chat: &str, to: KeyId, now: i64) -> R<()> {
        let s = self.hosted(chat).ok_or("that chat is not hosted here")?;
        match s.state() {
            HostState::Retired { host } if *host == to => return Ok(()),
            HostState::Active => {}
            _ => return Err("that chat does not run here any more".into()),
        }
        let (team, owner) = (
            s.roster().team.clone(),
            s.roster().owner().map(|o| o.id.clone()),
        );
        if let Some(tid) = team {
            // The chat's move is checked before the team's, so the team never names a host the chat does not go to.
            (s.roster().clone())
                .apply(&self.key(), &MemberOp::MoveHost { key: to }, now)
                .map_err(super::ops::refusal_text)?;
            self.team_place_move(&tid, &owner.unwrap_or_default(), to, now)?;
        }
        self.with_host(chat, |s, _| s.local_op(MemberOp::MoveHost { key: to }, now))?
            .map_err(super::ops::refusal_text)?;
        self.persist()
    }

    /// A team chat's owner `person` moves to `to` in team `tid` before the chat does (a team chat's owner key is the
    /// one the team names): appended here, the team host. Nothing to do when the team names `to` already.
    fn team_place_move(&mut self, tid: &str, person: &str, to: KeyId, now: i64) -> R<()> {
        let log = self.teams.get(tid).ok_or("that chat's team is not here")?;
        match log.team().person(person).map(|p| p.key) {
            Some(k) if k == to => Ok(()),
            Some(k) if k == self.key() => {
                let req = TeamLog::request(&self.id, tid, TeamOp::MoveHost { key: to }, now);
                self.append_team_request(tid, &req, now)?;
                self.emit("peers://team", json!({ "team_id": tid }));
                Ok(())
            }
            _ => Err("the team does not name this computer for that chat's owner".into()),
        }
    }

    /// Step 3: the retired chat's save in parts.
    pub(crate) fn host_move_parts(&self, chat: &str) -> R<Vec<String>> {
        let s = self.hosted(chat).ok_or("that chat is not hosted here")?;
        let meta = ChatMeta {
            project: None,
            ..self.chat_meta(chat).cloned().unwrap_or_default()
        };
        let team = (s.roster().team.as_ref())
            .and_then(|t| self.teams.get(t))
            .map(|l| l.entries().to_vec());
        let bundle = Bundle {
            saved: s.saved(),
            log: s.log_after(0),
            meta,
            team,
        };
        let text = crate::json_to_string(&bundle).map_err(|e| e.to_string())?;
        let mut parts = vec![];
        let mut rest = text.as_str();
        while !rest.is_empty() {
            let mut cut = rest.len().min(PART);
            while !rest.is_char_boundary(cut) {
                cut -= 1;
            }
            parts.push(rest[..cut].to_string());
            rest = &rest[cut..];
        }
        if parts.len() > MAX_PARTS {
            return Err("that chat is too large to move".into());
        }
        Ok(parts)
    }

    /// Step 4.
    pub(crate) fn host_move_done(&mut self, chat: &str) -> R<()> {
        let head = self.hosted(chat).map(HostSession::head).unwrap_or(0);
        let mut done = self.moves_done();
        done.insert((chat.to_string(), head));
        self.db.write(|t| t.put(DONE, &done))
    }

    /// The new host's side of a move: [`PREPARE`] and [`TAKE`].
    pub(crate) fn host_move_answer(
        &mut self,
        method: &str,
        args: &Value,
        now: i64,
    ) -> Result<Value, Refusal> {
        let chat = args["chat"].as_str().unwrap_or_default().to_string();
        if !super::views::valid_id(&chat) {
            return Err(Refusal::new("invalid", "not a chat id"));
        }
        if self.consent.is_none() {
            return Err(refused(
                "This computer has not acknowledged the risk notice for shared chats.",
            ));
        }
        if self.joined_session(&chat).is_some() {
            return Err(refused("This computer is a member of that chat."));
        }
        if self.taken(&chat) {
            return Ok(json!({ "ok": true, "done": true }));
        }
        if method == PREPARE {
            // `team`: this build takes a team chat's chain with it (an older one leaves it out and gets no team chat).
            return Ok(json!({ "ok": true, "team": true }));
        }
        let (part, parts) = (args["part"].as_u64(), args["parts"].as_u64());
        let (Some(part), Some(parts), Some(data)) = (part, parts, args["data"].as_str()) else {
            return Err(Refusal::new("invalid", "not a part of a chat"));
        };
        let (part, parts) = (part as usize, parts as usize);
        if parts == 0 || parts > MAX_PARTS || part >= parts {
            return Err(Refusal::new("invalid", "not a part of a chat"));
        }
        let got = self.taking.0.entry(chat.clone()).or_default();
        if got.len() != parts {
            *got = vec![None; parts];
        }
        got[part] = Some(data.to_string());
        if got.iter().any(Option::is_none) {
            return Ok(json!({ "ok": true, "done": false }));
        }
        let text: String = (self.taking.0.remove(&chat).unwrap_or_default())
            .into_iter()
            .flatten()
            .collect();
        self.take_up(&chat, &text, now)
            .map_err(refused)
            .map(|()| json!({ "ok": true, "done": true }))
    }

    /// This computer hosts chat `chat` with the owner's key its own: a move here already happened.
    fn taken(&self, chat: &str) -> bool {
        self.hosted(chat).is_some_and(|s| {
            *s.state() == HostState::Active && s.roster().owner().map(|o| o.key) == Some(self.key())
        })
    }

    fn take_up(&mut self, chat: &str, text: &str, now: i64) -> R<()> {
        let b: Bundle = crate::json_from_str(text).map_err(|e| e.to_string())?;
        if b.saved.roster.chat_id != chat {
            return Err("that is another chat".into());
        }
        let consent = self.consent.clone().ok_or("no risk notice here")?;
        let owner = b.saved.roster.owner().map(|o| o.id.clone());
        if b.saved.roster.team.is_some() && b.team.is_none() {
            return Err("a team chat comes with its team's chain".into());
        }
        let team = (b.saved.roster.team.clone()).zip(b.team);
        let s = HostSession::take_over(self.id.clone(), &consent, b.saved, b.log, now)
            .map_err(|e| e.to_string())?;
        // The team before the chat: a chat taken here is never without the chain that names this computer.
        if let Some((tid, entries)) = &team {
            self.take_team(tid, &owner.unwrap_or_default(), entries)?;
        }
        // A chat this computer hosted before and moved away from comes back as the new save says.
        if self.hosted(chat).is_some() {
            self.forget_chat(chat)?;
        }
        self.insert_hosted(s, b.meta)?;
        if let Some((tid, _)) = team {
            self.team_changed(&tid);
            self.persist()?;
        }
        Ok(())
    }

    /// A team chat's chain from the computer it moves from: kept when it checks out whole, is team `tid`'s, names this
    /// computer for the chat's owner `person`, and is the chain held here or ahead of it (this computer may have taken
    /// the team with another of its chats already, and gone on since).
    fn take_team(&mut self, tid: &str, person: &str, entries: &[Signed]) -> R<()> {
        let log = TeamLog::from_entries(entries).map_err(|e| format!("its team: {e:?}"))?;
        let t = log.team();
        if t.id != tid || t.person(person).map(|p| p.key) != Some(self.key()) {
            return Err("its team does not name this computer".into());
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
        if peers
            .with_quiet(|m| Ok(m.host_moves().is_empty()))
            .unwrap_or(true)
        {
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
            });
        if spawned.is_err() {
            self.busy.store(false, SeqCst);
        }
    }
}

/// Ask another computer: its key, the method, the arguments.
pub(crate) type Ask<'a> = dyn FnMut(KeyId, &str, Value) -> Result<Value, Refusal> + 'a;

/// Move every chat due ([`Machine::host_moves`]), asking the new host through `ask`. The machine is locked only for
/// each step here, never while another computer is asked. A chat that cannot move now is left as it is for the next
/// try, and the reason is noted.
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
}

fn move_one(peers: &Peers, chat: &str, to: KeyId, ask: &mut Ask<'_>) -> R<()> {
    let (active, team) = peers.with_quiet(|m| {
        let s = m.hosted(chat);
        Ok((
            s.is_some_and(|s| *s.state() == HostState::Active),
            s.is_some_and(|s| s.roster().team.is_some()),
        ))
    })?;
    if active {
        // Everything that can refuse the move is asked before the retire, the point of no return: a chat retired here
        // and never taken up there would run nowhere.
        peers.with_quiet(|m| m.host_move_parts(chat))?;
        let ok = ask(to, PREPARE, json!({ "chat": chat })).map_err(|r| r.message)?;
        if team && ok["team"] != true {
            return Err("that computer cannot take a team chat yet".into());
        }
        let due = |m: &Machine| m.host_moves().contains(&(chat.to_string(), to));
        peers.with(|m| match due(m) {
            true => m.host_move_retire(chat, to, now_ms()),
            false => Err("the host changed while it was asked".into()),
        })?;
    }
    let parts = peers.with_quiet(|m| m.host_move_parts(chat))?;
    let n = parts.len();
    for (i, data) in parts.into_iter().enumerate() {
        let args = json!({ "chat": chat, "part": i, "parts": n, "data": data });
        if ask(to, TAKE, args).map_err(|r| r.message)?["done"] == true {
            // Taken up and stored there (a chat taken before says so at its first part).
            return peers.with(|m| m.host_move_done(chat));
        }
    }
    Err("the new host did not take every part".into())
}

/// The answering side's entry for the `env` channel: `None` for a method that is not a move's.
pub(crate) fn answer(peers: &Peers, method: &str, args: &Value) -> Option<Result<Value, Refusal>> {
    if method != PREPARE && method != TAKE {
        return None;
    }
    let r = peers.with(|m| Ok(m.host_move_answer(method, args, now_ms())));
    Some(r.unwrap_or_else(|e| Err(Refusal::new("unavailable", e))))
}

#[cfg(test)]
mod tests;
