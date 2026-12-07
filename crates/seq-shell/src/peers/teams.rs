//! Teams on this machine: the chain (only the team owner's machine appends to it; every machine checks it whole),
//! enrollment by a team code, the chain sent to the team's people, and each host's list of its team chats for those
//! who may see the team's chats (owner, admins, technical staff). Carrying the chain is plan slice 12 in part: here
//! the team owner's machine sends it to everyone in it; requests from other machines to change it come later.
use super::machine::{ChatMeta, Machine, R};
use super::views;
use seq_peer::codes::Admission;
use seq_peer::id::KeyId;
use seq_peer::roster::{invite_hash, MemberOp};
use seq_peer::social::{TeamChatCard, Teammate};
use seq_peer::team::{team_permitted, Team, TeamAction, TeamLog, TeamOp, TeamRole};
use seq_peer::workspace::FetchConfig;
use seq_peer::ws_invite::is_workspace_team;
use seq_peer::{HostState, MemberSession, Policy};
use serde_json::{json, Value};

/// How often a team's chain and chat lists are sent again to the people online (frames between friends are not
/// acknowledged, so a lost one is simply sent again).
pub const TEAM_RESEND_MS: i64 = 60_000;

/// How long the computer a team's owner moved from hands the move over to the team's people ([`Machine::sends_chain`]);
/// meanwhile the new host sends the chain to the person's other computers too, so that one follows the team.
pub const HAND_OVER_MS: i64 = seq_peer::team::HAND_OVER_MS;

/// The team host moved to another of the owner's computers less than [`HAND_OVER_MS`] ago.
fn handing_over(team: &Team, now: i64) -> bool {
    team.host_moved_at
        .is_some_and(|at| now < at.saturating_add(HAND_OVER_MS))
}

/// Where this machine keeps how many entries of each team's chain each teammate said it holds.
const HELD: &str = "team_held";

/// The entries a teammate must hold to take the team from its host: through the last one another key appended (the
/// move that made this computer the host), since a teammate takes a chain only from a key it already knows.
fn caught_up_len(log: &TeamLog) -> u64 {
    let host = log.team().owner().map(|o| o.key);
    (log.entries().iter())
        .rposition(|e| Some(e.key) != host)
        .map_or(0, |i| i as u64 + 1)
}

/// Whether `key` holds `log`'s team as far as its last host move, by what each teammate said it holds (`held`). The
/// new host counts too: the computer the owner moved from hands it the chain like anyone else.
fn caught_up(held: &[(KeyId, String, u64)], log: &TeamLog, key: &KeyId) -> bool {
    let need = caught_up_len(log);
    need == 0 || (held.iter()).any(|(k, t, n)| k == key && *t == log.team().id && *n >= need)
}

/// The computers people's places moved from (`TeamOp::MoveHost`) less than [`HAND_OVER_MS`] ago, while those people are
/// still in the team and the key was never removed from it: its host reaches them and sends them the chain, so a
/// computer that asked for its move hears it was made.
fn moved_from(team: &Team, now: i64) -> impl Iterator<Item = KeyId> + '_ {
    (team.moved.iter())
        .filter(move |(k, id, at)| {
            now < at.saturating_add(HAND_OVER_MS)
                && team.person_by_key(k).is_none()
                && !team.removed.contains(k)
                && team.person(id).is_some()
        })
        .map(|(k, ..)| *k)
}

fn team_send_due(last: Option<i64>, now: i64) -> bool {
    last.is_none_or(|at| now.saturating_sub(at) >= TEAM_RESEND_MS)
}

fn team_send_deadline(last: Option<i64>, now: i64) -> i64 {
    last.map_or(now, |at| at.saturating_add(TEAM_RESEND_MS))
}

impl Machine {
    pub(crate) fn team_next_deadline(&self, now: i64) -> Option<i64> {
        let me = self.key();
        let mut next = None;
        for log in self.teams.values() {
            let team = log.team();
            let mine = self.sends_chain(team);
            let has_chats = self.hosted_ids().iter().any(|chat| {
                self.hosted(chat).is_some_and(|s| {
                    s.roster().team.as_deref() == Some(team.id.as_str())
                        && *s.state() == HostState::Active
                })
            });
            for person in &team.people {
                if person.key == me || !self.social.is_online(&person.key) || !(mine || has_chats) {
                    continue;
                }
                let at = team_send_deadline(
                    self.team_sent.get(&(person.key, team.id.clone())).copied(),
                    now,
                );
                next = Some(next.map_or(at, |old: i64| old.min(at)));
            }
            if team.owner().map(|o| o.key) == Some(me) {
                let devices = match handing_over(team, now) {
                    true => self.social.device_keys(),
                    false => vec![],
                };
                for k in devices.into_iter().chain(moved_from(team, now)) {
                    if self.social.is_online(&k) {
                        let sent = self.team_sent.get(&(k, team.id.clone())).copied();
                        let at = team_send_deadline(sent, now);
                        next = Some(next.map_or(at, |old: i64| old.min(at)));
                    }
                }
            }
        }
        match (next, self.place_asks_deadline()) {
            (Some(a), Some(b)) => Some(a.min(b)),
            (a, b) => a.or(b),
        }
    }

    /// This computer sends `team`'s chain to its people: it is the team host, or it was until the owner's place moved
    /// to another of their computers ([`seq_peer::social::Social::hands_over`]).
    fn sends_chain(&self, team: &Team) -> bool {
        team.owner().map(|o| o.key) == Some(self.key()) || self.social.hands_over(team)
    }

    /// Start a team on this machine (its owner and its team host).
    pub fn team_create(&mut self, team_id: &str, name: &str, now: i64) -> R<Value> {
        let consent = self.consent.clone().ok_or("consent_needed")?;
        if self.teams.contains_key(team_id) {
            return Err("a team with that id is already here".into());
        }
        let log = TeamLog::create(
            &self.id,
            &consent,
            team_id,
            name,
            &self.me.person_id,
            &self.me.name,
            now,
        )
        .map_err(|e| format!("{e:?}"))?;
        self.social.set_team(log.team());
        self.teams.insert(team_id.into(), log);
        self.save_teams()?;
        self.sync_links();
        Ok(self.team_current().unwrap_or(Value::Null))
    }

    /// Store the chains in one write with every chat change waiting: a team op made with a chat's move is never stored
    /// without it.
    pub(crate) fn save_teams(&mut self) -> R<()> {
        self.teams_dirty = true;
        self.persist()
    }

    /// The teams the Team page shows: every team but a shared workspace's.
    fn page_teams(&self) -> impl Iterator<Item = &TeamLog> {
        self.teams.values().filter(|l| !is_workspace_team(l.team()))
    }

    /// The team this person is in (the first, by id) and their role there.
    pub fn team_current(&self) -> Option<Value> {
        let me = self.key();
        self.page_teams().find_map(|l| {
            let t = l.team();
            let role = t.role_of(&me)?;
            Some(json!({ "id": t.id, "name": t.name, "me": role }))
        })
    }

    /// [`Machine::team_current`] with its people, for the team screen: each one's key (how the UI names them in a
    /// change), name and role; on the owner's computer also whether each has caught up with the team's last host move,
    /// and when that move's hand-over ends at the latest.
    pub fn team_view(&self) -> Option<Value> {
        let me = self.key();
        let held = self.team_held();
        self.page_teams().find_map(|l| {
            let t = l.team();
            let role = t.role_of(&me)?;
            let owner = t.owner().map(|o| o.key) == Some(me);
            let people: Vec<Value> = t
                .people
                .iter()
                .map(|p| {
                    let mut v = json!({ "key": p.key.to_hex(), "name": p.name, "role": p.role });
                    if owner {
                        v["caught_up"] = json!(p.key == me || caught_up(&held, l, &p.key));
                    }
                    v
                })
                .collect();
            let ends = t.host_moved_at.map(|at| at.saturating_add(HAND_OVER_MS));
            Some(
                json!({ "id": t.id, "name": t.name, "me": role, "people": people,
                "hand_over_ends_at": ends }),
            )
        })
    }

    /// How many entries of each team's chain each teammate said it holds ([`HELD`]).
    fn team_held(&self) -> Vec<(KeyId, String, u64)> {
        self.db.get(HELD).ok().flatten().unwrap_or_default()
    }

    /// Teammate `from` holds `len` entries of team `team_id`'s chain (it said so, or the new host of a move passed it
    /// on): kept when it is more than before, for the teams and people this machine still holds.
    pub(crate) fn on_team_held(&mut self, from: KeyId, team_id: String, len: u64) {
        let Some(log) = self.teams.get(&team_id) else {
            return;
        };
        if log.team().person_by_key(&from).is_none() {
            return;
        }
        let len = len.min(log.entries().len() as u64);
        let mut held = self.team_held();
        match held
            .iter_mut()
            .find(|(k, t, _)| *k == from && *t == team_id)
        {
            Some((_, _, n)) if *n >= len => return,
            Some((_, _, n)) => *n = len,
            None => held.push((from, team_id, len)),
        }
        let teams = &self.teams;
        held.retain(|(k, t, _)| {
            (teams.get(t)).is_some_and(|l| l.team().person_by_key(k).is_some())
        });
        if let Err(e) = self.db.write(|t| t.put(HELD, &held)) {
            self.note_error(e);
        }
    }

    /// The team's chats this person may see: every one for owners, admins and technical staff (from each host's
    /// list), the ones they are in for members.
    pub fn team_chats(&self) -> Vec<Value> {
        let me = self.key();
        let mut out = vec![];
        for log in self.teams.values() {
            let t = log.team();
            let Some(role) = t.role_of(&me) else {
                continue;
            };
            let all = team_permitted(role, TeamAction::SeeAllChats).is_ok();
            for c in self.hosted_ids() {
                let Some(s) = self.hosted(&c) else {
                    continue;
                };
                if s.roster().team.as_deref() == Some(t.id.as_str()) {
                    out.push(
                        json!({ "chat_id": c, "title": s.roster().title, "owner": self.me.name,
                        "member": true, "requested": false }),
                    );
                }
            }
            for (host, (tid, chats)) in &self.team_dir {
                if tid != &t.id {
                    continue;
                }
                let owner = t
                    .person_by_key(host)
                    .map(|p| p.name.clone())
                    .unwrap_or_else(|| host.short());
                for c in chats {
                    let member = self
                        .joined_session(&c.chat_id)
                        .and_then(|s| s.roster())
                        .is_some_and(|r| r.person_by_key(&me).is_some());
                    if !all && !member {
                        continue;
                    }
                    out.push(json!({ "chat_id": c.chat_id, "title": c.title, "owner": owner,
                        "member": member, "requested": self.access_asked.contains_key(&c.chat_id) }));
                }
            }
        }
        out
    }

    /// A team code was approved (or auto-accepted) here: the invite for its secret and the joiner's own signed
    /// enrollment go into the chain, in that order (until then the chain has no invite, so nobody enrolls
    /// themselves), together or not at all. Someone in the team already (a teammate who missed a move's hand-over) is
    /// added nothing and sent the chain.
    pub(crate) fn enroll(&mut self, a: Admission, now: i64) -> R<()> {
        let Some(seq_peer::codes::Target::Team { team_id, role, .. }) = a.target.clone() else {
            return Err("not a team code".into());
        };
        let secret = a
            .team_secret
            .clone()
            .ok_or("the team code's secret is gone")?;
        let enroll = a.enroll.clone().ok_or("no enrollment in the card")?;
        let id = self.id.clone();
        let mut log = self
            .teams
            .get(&team_id)
            .cloned()
            .ok_or("no such team here")?;
        if log.team().person_by_key(&a.key).is_some() {
            self.team_changed(&team_id);
            return Ok(());
        }
        let invite = TeamLog::request(
            &id,
            &team_id,
            TeamOp::Invite {
                code_hash: invite_hash(&secret),
                expires_at: now + 3_600_000,
                role,
            },
            now,
        );
        log.append(&id, &invite, now)
            .map_err(|e| format!("{e:?}"))?;
        log.append(&id, &enroll, now)
            .map_err(|e| format!("{e:?}"))?;
        // Stored before this run acts on it: a save that fails puts the chain in memory back as it was.
        let team = log.team().clone();
        let was = self.teams.insert(team_id.clone(), log);
        if let Err(e) = self.save_teams() {
            if let Some(w) = was {
                self.teams.insert(team_id, w);
            }
            return Err(e);
        }
        self.social.set_team(&team);
        self.team_changed(&team_id);
        self.sync_links();
        Ok(())
    }

    /// The joiner side: a team code of `host` was accepted; its chain comes from `host` next.
    pub(crate) fn expect_team(&mut self, team_id: &str, host: KeyId) {
        self.social.expect_team(team_id, host);
        self.expected_teams.insert(team_id.into(), host);
        self.sync_links();
    }

    /// A chain arrived: kept only if it checks out whole, is run by its sender (or by whoever runs the chain held here
    /// or the host a team code came from, handing over its move to a new host), has this machine in it, and extends the
    /// chain this machine has (a shorter, forked or rewritten chain is refused). A first chain comes from the host a
    /// team code came from, and the code's host signed part of it; the social layer hands on a chain from the host it
    /// moved the team to only when that is a key this machine already knows.
    pub(crate) fn on_team_chain(
        &mut self,
        from: KeyId,
        entries: Vec<seq_peer::team::Signed>,
        now: i64,
    ) {
        let Ok(log) = TeamLog::from_entries(&entries) else {
            return;
        };
        let tid = log.team().id.clone();
        self.take_team_chain(from, log, entries, now);
        // The answer says how much of the chain this machine holds now: its host learns who caught up with a move.
        let me = self.key();
        let held = (self.teams.get(&tid))
            .filter(|l| l.team().person_by_key(&me).is_some())
            .map(|l| l.entries().len() as u64);
        if let Some(len) = held {
            self.social.send_team_held(from, &tid, len, None);
        }
    }

    fn take_team_chain(
        &mut self,
        from: KeyId,
        log: TeamLog,
        entries: Vec<seq_peer::team::Signed>,
        now: i64,
    ) {
        let t = log.team();
        let held = (self.teams.get(&t.id)).and_then(|l| l.team().owner().map(|o| o.key));
        let waited = self.expected_teams.get(&t.id).copied();
        let ran = |k: KeyId| entries.iter().any(|e| e.key == k);
        let hands_over = waited == Some(from) && ran(from);
        if t.owner().map(|o| o.key) != Some(from) && held != Some(from) && !hands_over {
            return;
        }
        // The computer the owner's place moved from follows the team while it hands the move over; the computer the team
        // host moved a person's place from, to another of their computers, takes the chain that moved it, so its chat
        // follows the place there.
        let me = self.key();
        let follows = self.social.hands_over(t) && self.teams.contains_key(&t.id);
        let moved = self.teams.contains_key(&t.id)
            && (t.moved.iter()).any(|(k, id, _)| {
                *k == me && t.person(id).is_some_and(|p| self.social.is_device(&p.key))
            });
        if t.person_by_key(&me).is_none() && !follows && !moved {
            return self.on_ws_left(from, log);
        }
        let tid = t.id.clone();
        let expected = waited.is_some_and(ran);
        match self.teams.get(&tid) {
            Some(old) => {
                let extends = old.entries().len() <= entries.len()
                    && old.entries() == &entries[..old.entries().len()];
                if !extends || old.entries().len() == entries.len() {
                    return;
                }
            }
            None if !expected => return,
            None => {}
        }
        self.social.set_team(log.team());
        self.social.forget_expected(&tid);
        self.expected_teams.remove(&tid);
        // A host the team no longer has (its place moved) lists its chats no more.
        let people = log.team().people.clone();
        self.team_dir
            .retain(|h, (t, _)| *t != tid || people.iter().any(|p| p.key == *h));
        let was_owner = self
            .teams
            .get(&tid)
            .and_then(|l| l.team().owner())
            .is_some_and(|o| o.key == me);
        self.teams.insert(tid.clone(), log);
        let _ = self.save_teams();
        if let Some(team) = self
            .teams
            .get(&tid)
            .map(TeamLog::team)
            .filter(|t| t.owner().is_some_and(|o| o.key == me))
            .cloned()
        {
            if !was_owner
                && is_workspace_team(&team)
                && !self.ws_moved_in.iter().any(|(t, _)| t == &tid)
            {
                self.ws_moved_in.push((tid.clone(), team.name.clone()));
            }
            self.activate_moved_team_state(&tid, now);
        }
        for c in self.hosted_ids() {
            let team = self.teams.get(&tid).map(|l| l.team().clone());
            if let Some(team) = team {
                let _ = self.with_host(&c, |s, _| s.set_team(team));
            }
        }
        self.feed_team(&tid);
        self.sync_links();
        self.emit("peers://team", json!({ "team_id": tid }));
    }

    /// Every session this machine runs gets the chain: a bot granted to the team resolves calls
    /// here whichever session its chat runs under (368).
    fn feed_team(&mut self, tid: &str) {
        for c in self.joined_ids() {
            let team = self.teams.get(tid).map(|l| l.team().clone());
            if let Some(team) = team {
                let _ = self.with_member(&c, |s| s.add_team(team));
            }
        }
        for c in self.hosted_ids() {
            let team = self.teams.get(tid).map(|l| l.team().clone());
            if let Some(team) = team {
                let _ = self.with_host(&c, |s, _| s.add_team(team));
            }
        }
    }

    pub(crate) fn on_team_chats(&mut self, from: KeyId, team_id: String, chats: Vec<TeamChatCard>) {
        let known = self
            .teams
            .get(&team_id)
            .is_some_and(|l| l.team().person_by_key(&from).is_some());
        if known {
            self.team_dir.insert(from, (team_id, chats));
        }
    }

    /// The chain changed here: send it to its people again at once.
    pub(crate) fn team_changed(&mut self, team_id: &str) {
        self.team_sent.retain(|(_, t), _| t != team_id);
        for c in self.hosted_ids() {
            let team = self.teams.get(team_id).map(|l| l.team().clone());
            if let Some(team) = team {
                let _ = self.with_host(&c, |s, _| s.set_team(team));
            }
        }
        self.feed_team(team_id);
    }

    /// The hand-overs this computer is done with: a team the owner's place moved from here goes once every teammate
    /// said it holds the moved chain, or [`HAND_OVER_MS`] after the move at the latest, unless a chat of it still runs
    /// here or holds an unfinished move.
    fn end_hand_overs(&mut self, now: i64) {
        let me = self.key();
        let runs = |m: &Machine, tid: &str| {
            m.hosted_ids().iter().any(|c| {
                m.hosted(c).is_some_and(|s| {
                    s.roster().team.as_deref() == Some(tid)
                        && (*s.state() == HostState::Active || s.move_held())
                })
            })
        };
        let moved: Vec<&TeamLog> = (self.teams.values())
            .filter(|l| l.team().host_moved_at.is_some() && l.team().person_by_key(&me).is_none())
            .collect();
        let held = match moved.is_empty() {
            true => vec![],
            false => self.team_held(),
        };
        let over: Vec<String> = moved
            .into_iter()
            .filter(|l| {
                let all = (l.team().people.iter()).all(|p| caught_up(&held, l, &p.key));
                !handing_over(l.team(), now) || all
            })
            .map(TeamLog::team)
            .filter(|t| !runs(self, &t.id) && !self.ws.has_parting(&t.id))
            .map(|t| t.id.clone())
            .collect();
        if over.is_empty() {
            return;
        }
        for tid in &over {
            self.teams.remove(tid);
            self.social.leave_team(tid);
            self.emit("peers://team", json!({ "team_id": tid }));
        }
        if let Err(e) = self.save_teams() {
            self.note_error(e);
        }
        self.sync_links();
    }

    /// The computers this machine, as a team's host, still reaches though people's places moved from them: those of the
    /// hand-over ([`moved_from`]), none for a team it does not host.
    fn sync_moved_from(&mut self, now: i64) {
        let me = self.key();
        let sets: Vec<(String, Vec<Teammate>)> = (self.teams.values().map(TeamLog::team))
            .map(|t| {
                let host = t.owner().is_some_and(|o| o.key == me);
                let left = (moved_from(t, now).filter(|_| host))
                    .filter_map(|k| {
                        let (_, id, _) = t.moved.iter().rev().find(|(m, ..)| *m == k)?;
                        let p = t.person(id)?;
                        Some(Teammate {
                            key: k,
                            person_id: p.id.clone(),
                            name: p.name.clone(),
                            team_id: t.id.clone(),
                        })
                    })
                    .collect();
                (t.id.clone(), left)
            })
            .collect();
        for (tid, left) in sets {
            self.social.set_moved_from(&tid, left);
        }
    }

    /// Send the chains this machine runs and its team chat lists to the teammates online (now and then again).
    pub(crate) fn team_tick(&mut self, now: i64) {
        if self.teams_dirty {
            return;
        }
        let me = self.key();
        self.end_hand_overs(now);
        self.sync_moved_from(now);
        self.place_asks_tick(now);
        let mut sends: Vec<(KeyId, String, Vec<seq_peer::team::Signed>)> = vec![];
        // The computer the owner moved from hears no teammate that took the moved chain: the new host tells it.
        let mut relays: Vec<(KeyId, String)> = vec![];
        let mut lists: Vec<(KeyId, String, Vec<TeamChatCard>)> = vec![];
        for log in self.teams.values() {
            let t = log.team();
            let mine = self.sends_chain(t);
            let cards: Vec<TeamChatCard> = self
                .hosted_ids()
                .into_iter()
                .filter_map(|c| {
                    let s = self.hosted(&c)?;
                    let listed = s.roster().team.as_deref() == Some(t.id.as_str())
                        && *s.state() == HostState::Active;
                    listed.then(|| TeamChatCard {
                        chat_id: c.clone(),
                        title: s.roster().title.clone(),
                    })
                })
                .collect();
            for p in &t.people {
                if p.key == me || !self.social.is_online(&p.key) {
                    continue;
                }
                let k = (p.key, t.id.clone());
                let due = team_send_due(self.team_sent.get(&k).copied(), now);
                if !due {
                    continue;
                }
                if mine {
                    sends.push((p.key, t.id.clone(), log.entries().to_vec()));
                }
                if !cards.is_empty() && team_permitted(p.role, TeamAction::SeeAllChats).is_ok() {
                    lists.push((p.key, t.id.clone(), cards.clone()));
                }
                if mine || !cards.is_empty() {
                    self.team_sent.insert(k, now);
                }
            }
            if t.owner().map(|o| o.key) == Some(me) {
                let devices = match handing_over(t, now) {
                    true => self.social.device_keys(),
                    false => vec![],
                };
                for k in devices.into_iter().chain(moved_from(t, now)) {
                    let at = (k, t.id.clone());
                    if self.social.is_online(&k)
                        && team_send_due(self.team_sent.get(&at).copied(), now)
                    {
                        sends.push((k, t.id.clone(), log.entries().to_vec()));
                        relays.push((k, t.id.clone()));
                        self.team_sent.insert(at, now);
                    }
                }
            }
        }
        for (k, _, entries) in sends {
            self.social.send_team(k, &entries);
        }
        let held = match relays.is_empty() {
            true => vec![],
            false => self.team_held(),
        };
        for (k, tid) in relays {
            for (of, _, len) in held.iter().filter(|(_, t, _)| *t == tid) {
                self.social.send_team_held(k, &tid, *len, Some(*of));
            }
        }
        for (k, tid, cards) in lists {
            self.social.send_team_chats(k, &tid, &cards);
        }
    }

    /// A change to the team (`peer_team_op`); the UI names a teammate by their key. Checked here first against this
    /// person's role, then signed: the team owner's machine appends it at once, any other machine (an admin's) sends
    /// it to the owner's machine, which checks it again and sends the new chain to everyone.
    pub fn team_op(&mut self, op: &Value, now: i64) -> R<Value> {
        let me = self.key();
        let (tid, team) = self
            .page_teams()
            .find(|l| l.team().person_by_key(&me).is_some())
            .map(|l| (l.team().id.clone(), l.team().clone()))
            .ok_or("not in a team")?;
        let person = |k: &str| -> R<String> {
            let key = KeyId::from_hex(k).ok_or("not a machine key")?;
            team.person_by_key(&key)
                .map(|p| p.id.clone())
                .ok_or_else(|| "not in the team".to_string())
        };
        let top = match op["op"].as_str() {
            Some("set_role") => TeamOp::SetRole {
                member_id: person(op["member_id"].as_str().unwrap_or_default())?,
                role: serde_json::from_value::<TeamRole>(op["role"].clone())
                    .map_err(|_| "not a team role")?,
            },
            Some("remove") => TeamOp::Remove {
                member_id: person(op["member_id"].as_str().unwrap_or_default())?,
            },
            Some("rename") => TeamOp::Rename {
                name: op["name"].as_str().unwrap_or_default().into(),
            },
            _ => return Err("not a team change".into()),
        };
        team.clone()
            .apply(&me, &top, now)
            .map_err(|d| format!("{d:?}"))?;
        let req = TeamLog::request(&self.id, &tid, top, now);
        let owner = team.owner().map(|o| o.key).ok_or("the team has no owner")?;
        if owner != me {
            self.social.send_team_request(owner, &req);
            self.sync_links();
            return Ok(json!({ "sent": true }));
        }
        self.append_team_request(&tid, &req, now)
    }

    /// On the team owner's machine: check `req` against the chain, append it, and send the chain to everyone (and,
    /// for a shared workspace, to whoever it took out).
    pub(crate) fn append_team_request(
        &mut self,
        tid: &str,
        req: &seq_peer::team::Signed,
        now: i64,
    ) -> R<Value> {
        let id = self.id.clone();
        let mut log = self.teams.get(tid).cloned().ok_or("no such team here")?;
        let before = log.team().removed.clone();
        let (_, changes) = log.append(&id, req, now).map_err(|e| format!("{e:?}"))?;
        let team = log.team().clone();
        // Stored before anything acts on it: a save that fails leaves the chain in memory as it was, nothing parting
        // and nothing shared.
        let was = self.teams.insert(tid.into(), log);
        if let Err(e) = self.save_teams() {
            if let Some(w) = was {
                self.teams.insert(tid.into(), w);
            }
            return Err(e);
        }
        let gone = team.removed.iter().filter(|k| !before.contains(k));
        self.ws_parted(&team, gone.copied().collect(), now);
        self.social.set_team(&team);
        self.team_changed(tid);
        self.sync_links();
        Ok(json!(changes))
    }

    /// A teammate's machine sent a change to a team this machine owns: appended when the chain allows it (the
    /// sender's role, the request's age, not already applied), dropped otherwise.
    pub(crate) fn on_team_request(&mut self, from: KeyId, req: seq_peer::team::Signed, now: i64) {
        let me = self.key();
        let tids: Vec<String> = self
            .teams
            .iter()
            .filter(|(_, l)| {
                l.team().owner().map(|o| o.key) == Some(me)
                    && l.team().person_by_key(&from).is_some()
            })
            .map(|(k, _)| k.clone())
            .collect();
        for tid in tids {
            if self.append_team_request(&tid, &req, now).is_ok() {
                self.emit("peers://team", json!({ "team_id": tid }));
                return;
            }
        }
    }

    /// A teammate's computer asks this machine, its team's host, to move that person's place to another of their
    /// computers (`SocialFrame::PlaceMove`): appended when the chain allows it, as any team change, and answered with
    /// the chain at once. A move made already (its answer may have been lost) is answered only while that computer is
    /// one the hand-over still reaches ([`moved_from`]) and a resend to it is due; the hand-over sends it again later.
    pub(crate) fn on_place_move(&mut self, from: KeyId, req: seq_peer::team::Signed, now: i64) {
        let Some(r) = seq_peer::team::TeamRequest::open(&req) else {
            return;
        };
        let TeamOp::MoveHost { key } = r.op else {
            return;
        };
        let me = self.key();
        let Some(t) = (self.teams.get(&r.team).map(TeamLog::team))
            .filter(|t| t.owner().is_some_and(|o| o.key == me))
        else {
            return;
        };
        let made = (t.moved.iter())
            .any(|(k, id, _)| *k == from && t.person(id).is_some_and(|p| p.key == key));
        if made {
            let reached = moved_from(t, now).any(|k| k == from);
            let due = team_send_due(self.team_sent.get(&(from, r.team.clone())).copied(), now);
            if !reached || !due {
                return;
            }
        } else {
            if t.person_by_key(&from).is_none()
                || self.append_team_request(&r.team, &req, now).is_err()
            {
                return;
            }
            self.emit("peers://team", json!({ "team_id": r.team }));
        }
        // The computer the place left is still reached for the hand-over, so the answer goes.
        self.sync_moved_from(now);
        if let Some(entries) = self.teams.get(&r.team).map(|l| l.entries().to_vec()) {
            self.social.send_team(from, &entries);
            self.team_sent.insert((from, r.team), now);
        }
    }

    /// A team owner, admin or technical staff asks into a team chat they are not in; its owner answers.
    pub fn request_access(&mut self, chat_id: &str, now: i64) -> R<Value> {
        if self.hosted(chat_id).is_some()
            || self
                .joined_session(chat_id)
                .is_some_and(|s| s.roster().is_some())
        {
            return Err("already in that chat".into());
        }
        let (host, title, tid) = self
            .team_dir
            .iter()
            .find_map(|(h, (t, chats))| {
                chats
                    .iter()
                    .find(|c| c.chat_id == chat_id)
                    .map(|c| (*h, c.title.clone(), t.clone()))
            })
            .ok_or("not a team chat this machine knows")?;
        let me = self.key();
        let (person, role) = self
            .teams
            .get(&tid)
            .and_then(|l| l.team().person_by_key(&me))
            .map(|p| (p.id.clone(), p.role))
            .ok_or("not in that team")?;
        if team_permitted(role, TeamAction::AddToOthersChat).is_err() {
            return Err("only team owners, admins and technical staff ask for access".into());
        }
        if self.joined_session(chat_id).is_none() {
            if !views::valid_id(chat_id) {
                return Err("not a chat id".into());
            }
            let s = MemberSession::new(
                self.id.clone(),
                &person,
                &self.me.name,
                chat_id,
                host,
                None,
                Policy::default(),
            );
            self.insert_joined(
                s,
                ChatMeta {
                    title,
                    project: None,
                    fetch: FetchConfig::default(),
                },
            )?;
        }
        let seq = self
            .with_member(chat_id, |s| s.send_op(MemberOp::RequestAccess, now))?
            .map_err(|r| format!("{r:?}"))?;
        self.access_asked.insert(chat_id.into(), seq);
        Ok(json!({ "seq": seq }))
    }
}

/// Team setup for the app (T1): start a team, see its people, invite with a role, change a role, remove someone.
/// Changes go through the team owner's machine ([`Machine::team_op`]); the chain checks every one.
impl crate::Api {
    /// The team and its people, or none when peer chats are not running or this person is in no team.
    pub fn team_view(&self) -> R<Option<Value>> {
        match self.peers() {
            Ok(p) if p.running() => p.with(|m| Ok(m.team_view())),
            _ => Ok(None),
        }
    }

    /// Start a team with this machine as its owner and host.
    pub fn team_start(&self, name: String) -> R<Value> {
        let name = name.trim();
        if name.is_empty() {
            return Err("a team needs a name".into());
        }
        let mut b = [0u8; 8];
        getrandom::fill(&mut b).expect("the OS random source");
        let id = format!("team-{}", seq_peer::id::hex(&b));
        let now = super::commands::now_ms();
        self.peers()?.with(|m| m.team_create(&id, name, now))
    }

    /// A team code that enrolls one person with `role` (one yes from the owner when they redeem it).
    pub fn team_invite(&self, role: String) -> R<Value> {
        let role: TeamRole = serde_json::from_value(json!(role)).map_err(|_| "not a team role")?;
        let now = super::commands::now_ms();
        self.peers()?.with(|m| {
            let tid = m.team_view().ok_or("not in a team")?["id"].clone();
            let into = json!({ "into": "team", "team_id": tid, "role": role });
            m.create_invite("invitation", Some(into), false, None, now)
        })
    }

    /// Promote or demote a teammate, named by their machine key.
    pub fn team_set_role(&self, member_key: String, role: String) -> R<Value> {
        let op = json!({ "op": "set_role", "member_id": member_key, "role": role });
        let now = super::commands::now_ms();
        self.peers()?.with(|m| m.team_op(&op, now))
    }

    /// Take a teammate out of the team, named by their machine key.
    pub fn team_remove(&self, member_key: String) -> R<Value> {
        let op = json!({ "op": "remove", "member_id": member_key });
        let now = super::commands::now_ms();
        self.peers()?.with(|m| m.team_op(&op, now))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_dropped_team_frame_is_retried_on_the_fake_clock_deadline() {
        let mut last_sent = None;
        let mut sends = 0;
        for now in [0, TEAM_RESEND_MS - 1, TEAM_RESEND_MS] {
            if team_send_due(last_sent, now) {
                sends += 1; // The first unacknowledged send is treated as dropped.
                last_sent = Some(now);
            }
        }
        assert_eq!(sends, 2);
        assert_eq!(
            team_send_deadline(last_sent, TEAM_RESEND_MS),
            2 * TEAM_RESEND_MS
        );
        assert!(!team_send_due(last_sent, 2 * TEAM_RESEND_MS - 1));
        assert!(team_send_due(last_sent, 2 * TEAM_RESEND_MS));
    }

    /// The team host reaches a computer a person's place moved from only during the hand-over, and never once that key
    /// was removed from the team (here after it enrolled again as someone else).
    #[test]
    fn a_computer_a_place_left_counts_only_for_the_hand_over_and_never_once_removed() {
        use seq_peer::team::Signed;
        use seq_peer::Identity;
        let bo = Identity::from_seed(&[2; 32]);
        let (laptop, home) = (Identity::from_seed(&[1; 32]), Identity::from_seed(&[4; 32]));
        let ack = |id: &Identity| seq_peer::Consent::acknowledge(id, 1);
        let mut log = TeamLog::create(&bo, &ack(&bo), "acme", "Acme", "bo", "Bo", 1).unwrap();
        let enroll = |log: &mut TeamLog, who: &Identity, id: &str, code: &str, at: i64| {
            let invite = TeamOp::Invite {
                code_hash: invite_hash(code),
                expires_at: at + 100,
                role: TeamRole::Member,
            };
            log.append(&bo, &TeamLog::request(&bo, "acme", invite, at), at)
                .unwrap();
            let e: Signed =
                TeamLog::enroll_request(who, &ack(who), "acme", id, id, code, at).unwrap();
            log.append(&bo, &e, at).unwrap();
        };
        enroll(&mut log, &laptop, "alex", "c1", 2);
        let mv = TeamOp::MoveHost { key: home.key() };
        log.append(&bo, &TeamLog::request(&laptop, "acme", mv, 10), 10)
            .unwrap();
        let left = |log: &TeamLog, now| moved_from(log.team(), now).collect::<Vec<_>>();
        assert_eq!(left(&log, 11), vec![laptop.key()]);
        assert!(
            left(&log, 10 + HAND_OVER_MS).is_empty(),
            "the hand-over is over"
        );
        enroll(&mut log, &laptop, "zed", "c2", 12);
        let rm = TeamOp::Remove {
            member_id: "zed".into(),
        };
        log.append(&bo, &TeamLog::request(&bo, "acme", rm, 13), 13)
            .unwrap();
        assert!(log.team().removed.contains(&laptop.key()));
        assert!(left(&log, 14).is_empty(), "a removed key never counts");
    }

    #[test]
    fn team_setup_fails_closed_while_peer_chats_are_not_started() {
        let (hub, _asks) =
            sequence_core::approval::ApprovalHub::new(sequence_core::approval::Mode::Auto);
        let api = crate::Api {
            store: std::sync::Arc::new(sequence_core::sync::Mutex::new(
                sequence_core::store::Store::memory_db().unwrap(),
            )),
            trace_db_path: None,
            hub,
            socket: std::path::PathBuf::new(),
            runs: std::sync::Arc::default(),
            events: std::sync::Arc::new(crate::NoEvents),
            live: Default::default(),
        };
        assert_eq!(api.team_view().unwrap(), None);
        assert!(api.team_start("  ".into()).is_err());
        assert!(api.team_start("Acme".into()).is_err());
        assert!(api.team_invite("owner_of_everything".into()).is_err());
        assert!(api.team_set_role("00".into(), "admin".into()).is_err());
        assert!(api.team_remove("00".into()).is_err());
    }
}
