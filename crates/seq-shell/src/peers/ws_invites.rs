//! Workspace invites on this machine ([`seq_peer::ws_invite`]): the ones this machine sent as a workspace's host and
//! the ones it was sent, kept in the peer store. An invite is sent again, when its friend comes online and every
//! [`TEAM_RESEND_MS`], until that friend's machine answers `seen`, which it sends only once the invite is stored there.
//! A decline is sent the same way until the host's close comes back, and a withdrawal until the invitee's machine
//! answers `closed`. An id closed here shows nothing if it comes again.
//!
//! A yes is two steps. The invitee's machine sends `accept` with its own signed enrollment and shows "joining"; the
//! host checks it against its open invite, puts the invite and the enrollment into the workspace team's chain, and
//! sends the chain. The invitee has joined only once that chain, with it inside, is here. A withdrawal that crosses
//! the yes wins, and the invitee's machine is told.
use super::machine::{Machine, R};
use super::teams::TEAM_RESEND_MS;
use seq_peer::id::{Identity, KeyId};
use seq_peer::roster::invite_hash;
use seq_peer::social::SocialFrame;
use seq_peer::team::{Signed, TeamLog, TeamOp, TeamRole};
use seq_peer::ws_invite::{
    is_workspace_team, new_invite_id, WsAnswer, WsAnswerKind, WsClosed, WsInvite, WsWhy,
    WS_INVITE_TTL_MS,
};
use sequence_core::workspaces::Workspace;
use sequence_core::Store;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::HashSet;

/// Most invites kept on each side, and most closed ids remembered.
const MAX_SENT: usize = 256;
const MAX_RECEIVED: usize = seq_peer::social::MAX_INVITATIONS;
const MAX_CLOSED: usize = 1024;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum Sent {
    Sending,
    Delivered,
    Declined,
    Withdrawing,
    Withdrawn,
    Expired,
    Joined,
}

impl Sent {
    fn open(self) -> bool {
        matches!(self, Sent::Sending | Sent::Delivered)
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub(crate) struct Out {
    invite: WsInvite,
    signed: Signed,
    state: Sent,
    /// The close this host owes for it, once declined, withdrawn or answered after it expired.
    #[serde(default)]
    close: Option<Signed>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub(crate) struct In {
    from: KeyId,
    invite: WsInvite,
    /// The signed decline sent until the host's close comes; `None` while it waits for an answer.
    #[serde(default)]
    decline: Option<Signed>,
    /// The signed yes sent until the host's chain with this machine in it, or its close, comes.
    #[serde(default)]
    accept: Option<Signed>,
    /// The host withdrew it while this machine's yes was in flight: said, then it goes with its expiry.
    #[serde(default)]
    ended: Option<WsWhy>,
}

/// An id that shows nothing if it comes again from the friend it names, until the invite it named would have expired.
/// One saved before the friend was kept (`from` none) holds for anyone.
#[derive(Debug, Clone, Serialize, Deserialize)]
struct Closed {
    id: String,
    #[serde(default)]
    from: Option<KeyId>,
    until: i64,
}

/// An open workspace invite moving from the old host to the new host (`peers/host_move.rs`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct MovedWsInvite {
    pub(crate) to: KeyId,
    pub(crate) role: TeamRole,
    pub(crate) expires_at: i64,
}

/// An open workspace invite staged on the new host (waiting until it owns the chain) or snapshotted on the old host
/// (while `host_move_team` ships its parts).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
struct PendingMoveInvite {
    team: String,
    to: KeyId,
    role: TeamRole,
    expires_at: i64,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub(crate) struct WsBook {
    out: Vec<Out>,
    inc: Vec<In>,
    #[serde(default)]
    closed: Vec<Closed>,
    /// The host side: people a shared workspace took out, sent its chain until `until` so their computer drops it.
    #[serde(default)]
    parting: Vec<Parting>,
    /// The member side: shared workspaces this machine asked to leave, until the host's chain without it comes.
    #[serde(default)]
    leaving: Vec<String>,
    /// The new host side: open invites carried with a moved workspace, activated once the moved chain names this
    /// computer as owner (so a move taken back never sends an invite).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    staged: Vec<PendingMoveInvite>,
    /// The old host side: open invites snapshotted at `team_host_move` until `host_move_team` finishes shipping.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    handing_over: Vec<PendingMoveInvite>,
    /// Invites refused because a known id came with another body, since this machine opened.
    #[serde(skip)]
    pub(crate) refused: u32,
    /// The saved book did not read (another version wrote it, or the read failed): nothing is taken, sent or saved
    /// over it until it does.
    #[serde(skip)]
    unread: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct Parting {
    team: String,
    key: KeyId,
    until: i64,
}

const UNREAD: &str = "the saved workspace invites do not read, so nothing is saved over them";

impl WsBook {
    /// Whether this host still owes a removal chain to anyone removed from workspace `team`.
    pub(crate) fn has_parting(&self, team: &str) -> bool {
        self.parting.iter().any(|p| p.team == team)
    }

    /// The host side: `key` was taken out of `team`; its chain goes to that key until `until`. One entry per pair:
    /// taken out again, it parts until the later time.
    fn part(&mut self, team: &str, key: KeyId, until: i64) {
        match self
            .parting
            .iter_mut()
            .find(|p| p.team == team && p.key == key)
        {
            Some(p) => p.until = p.until.max(until),
            None => self.parting.push(Parting {
                team: team.into(),
                key,
                until,
            }),
        }
    }

    fn is_closed(&self, id: &str, from: KeyId) -> bool {
        (self.closed.iter()).any(|c| c.id == id && c.from.is_none_or(|f| f == from))
    }

    /// Closes `id` for invites from `from`. Each friend keeps at most [`MAX_CLOSED`]: one friend's closes push out
    /// only that friend's oldest.
    fn close_id(&mut self, id: &str, from: KeyId, until: i64) {
        if self.is_closed(id, from) {
            return;
        }
        let theirs = |c: &Closed| c.from == Some(from);
        if self.closed.iter().filter(|c| theirs(c)).count() >= MAX_CLOSED {
            if let Some(n) = self.closed.iter().position(theirs) {
                self.closed.remove(n);
            }
        }
        let (id, from) = (id.into(), Some(from));
        self.closed.push(Closed { id, from, until });
    }

    fn close_inc(&mut self, gone: impl Fn(&In) -> bool) -> bool {
        let (gone, kept): (Vec<In>, Vec<In>) =
            std::mem::take(&mut self.inc).into_iter().partition(gone);
        self.inc = kept;
        for i in &gone {
            self.close_id(&i.invite.id, i.from, i.invite.expires_at);
        }
        !gone.is_empty()
    }

    /// The invitee side: a checked invite from a friend. True when it is kept here (new or again), so `seen` is owed.
    pub(crate) fn take_invite(&mut self, from: KeyId, invite: WsInvite) -> bool {
        if self.is_closed(&invite.id, from) {
            return false;
        }
        if let Some(i) = self.inc.iter().find(|i| i.invite.id == invite.id) {
            // An id is bound to its body; only the expiry, capped on receipt, may differ.
            let same = WsInvite {
                expires_at: i.invite.expires_at,
                ..invite
            };
            let kept = i.from == from && i.invite == same;
            self.refused += u32::from(!kept);
            return kept;
        }
        self.close_inc(|i| i.from == from && i.invite.team == invite.team);
        if self.inc.len() >= MAX_RECEIVED {
            return false;
        }
        let (decline, accept, ended) = (None, None, None);
        self.inc.push(In {
            from,
            invite,
            decline,
            accept,
            ended,
        });
        true
    }

    /// The host side: `from`'s answer to one of this host's invites; an answer from any other machine changes
    /// nothing. Whether the state changed, and the close a decline is answered with: a withdrawal wins over it.
    pub(crate) fn on_answer(
        &mut self,
        id: &Identity,
        from: KeyId,
        a: &WsAnswer,
        now: i64,
    ) -> (bool, Option<Signed>) {
        let mine = |o: &&mut Out| o.invite.id == a.id && o.invite.to == from;
        let Some(o) = self.out.iter_mut().find(mine) else {
            return (false, None);
        };
        let before = o.state;
        match (a.kind, o.state) {
            (WsAnswerKind::Seen, Sent::Sending) => o.state = Sent::Delivered,
            (WsAnswerKind::Decline, s) if s.open() => {
                o.state = Sent::Declined;
                o.close = Some(close(id, &a.id, WsWhy::Declined, now));
            }
            (WsAnswerKind::Decline | WsAnswerKind::Accept, Sent::Expired) if o.close.is_none() => {
                o.close = Some(close(id, &a.id, WsWhy::Expired, now));
            }
            (WsAnswerKind::Closed, Sent::Withdrawing) => o.state = Sent::Withdrawn,
            _ => {}
        }
        let answered = matches!(a.kind, WsAnswerKind::Decline | WsAnswerKind::Accept);
        let reply = answered.then(|| o.close.clone());
        (before != o.state, reply.flatten())
    }

    /// The host side: the open invite `from`'s yes is for, with the enrollment it carries.
    pub(crate) fn admit_for(&self, from: KeyId, a: &WsAnswer) -> Option<(WsInvite, Signed)> {
        let o = self
            .out
            .iter()
            .find(|o| o.invite.id == a.id && o.invite.to == from)?;
        let enroll = a
            .enroll
            .clone()
            .filter(|_| a.kind == WsAnswerKind::Accept)?;
        o.state.open().then(|| (o.invite.clone(), enroll))
    }

    /// The invitee side: the teams this machine said yes to, and the host each chain is taken from.
    pub(crate) fn joining(&self) -> Vec<(String, KeyId)> {
        let yes = self.inc.iter().filter(|i| i.accept.is_some());
        yes.map(|i| (i.invite.team.clone(), i.from)).collect()
    }

    pub(crate) fn mark_joined(&mut self, invite_id: &str) {
        if let Some(o) = self.out.iter_mut().find(|o| o.invite.id == invite_id) {
            o.state = Sent::Joined;
        }
    }

    /// The invitee side: the yeses whose chain is here now, with this machine in it, are done. True if any was.
    pub(crate) fn joined(&mut self, is_in: impl Fn(&str) -> bool) -> bool {
        self.close_inc(|i| i.accept.is_some() && is_in(&i.invite.team))
    }

    /// The invitee side: the host closed an invite, and its id stays closed here. True when a kept invite changed.
    pub(crate) fn on_closed(&mut self, from: KeyId, c: &WsClosed, now: i64) -> bool {
        let mine = |i: &In| i.invite.id == c.id && i.from == from;
        let Some(i) = self.inc.iter_mut().find(|i| mine(i)) else {
            self.close_id(&c.id, from, now.saturating_add(WS_INVITE_TTL_MS));
            return false;
        };
        if i.ended.is_some() {
            return false;
        }
        // A yes in flight is answered: this person is told it was withdrawn. An invite nobody answered just goes.
        if i.accept.is_some() && c.why != WsWhy::Declined {
            (i.accept, i.ended) = (None, Some(c.why));
            let until = i.invite.expires_at;
            self.close_id(&c.id, from, until);
            return true;
        }
        self.close_inc(mine)
    }

    /// Not friends any more: nothing is pending with them either way, and their invites stay closed here.
    pub(crate) fn forget(&mut self, key: &KeyId) -> bool {
        let n = self.out.len();
        self.out.retain(|o| o.invite.to != *key);
        self.close_inc(|i| i.from == *key) || n != self.out.len()
    }

    /// Lapsed invites end on each side by its own clock, with no frame. True when something changed.
    pub(crate) fn expire(&mut self, now: i64) -> bool {
        let mut changed = false;
        for o in &mut self.out {
            let next = match o.state {
                Sent::Withdrawing => Sent::Withdrawn,
                s if s.open() => Sent::Expired,
                s => s,
            };
            if o.invite.expires_at <= now && next != o.state {
                o.state = next;
                changed = true;
            }
        }
        let n = self.out.len();
        // A finished invite stays listed for a while, then goes.
        self.out
            .retain(|o| o.invite.expires_at.saturating_add(WS_INVITE_TTL_MS) > now);
        let gone = self.close_inc(|i| i.invite.expires_at <= now);
        self.closed.retain(|c| c.until > now);
        let staged_n = self.staged.len();
        self.staged.retain(|s| s.expires_at > now);
        let hand_n = self.handing_over.len();
        self.handing_over.retain(|s| s.expires_at > now);
        changed
            || gone
            || n != self.out.len()
            || staged_n != self.staged.len()
            || hand_n != self.handing_over.len()
    }

    /// What is owed to each friend until it is answered: (to, invite id, frame).
    pub(crate) fn owed(&self) -> Vec<(KeyId, String, SocialFrame)> {
        let mut v = vec![];
        for o in &self.out {
            let frame = match (o.state, &o.close) {
                (Sent::Sending, _) => SocialFrame::WsInvite {
                    invite: o.signed.clone(),
                },
                (Sent::Withdrawing, Some(c)) => SocialFrame::WsClosed { closed: c.clone() },
                _ => continue,
            };
            v.push((o.invite.to, o.invite.id.clone(), frame));
        }
        for i in &self.inc {
            if let Some(d) = i.decline.as_ref().or(i.accept.as_ref()) {
                let frame = SocialFrame::WsAnswer { answer: d.clone() };
                v.push((i.from, i.invite.id.clone(), frame));
            }
        }
        v
    }
}

fn close(id: &Identity, invite: &str, why: WsWhy, now: i64) -> Signed {
    let at = now;
    WsClosed {
        id: invite.into(),
        why,
        at,
    }
    .sign(id)
}

fn answer(id: &Identity, invite: &str, kind: WsAnswerKind, now: i64) -> Signed {
    let at = now;
    WsAnswer {
        id: invite.into(),
        kind,
        at,
        enroll: None,
    }
    .sign(id)
}

impl Machine {
    pub(crate) fn load_ws(&mut self) {
        match self.db.get::<WsBook>("ws_invites") {
            Ok(b) => self.ws = b.unwrap_or_default(),
            Err(e) => {
                self.ws = WsBook {
                    unread: true,
                    ..WsBook::default()
                };
                self.note_error(format!("{UNREAD}: {e}"));
            }
        }
        for (team, host) in self.ws.joining() {
            self.await_workspace(&team, host);
        }
    }

    /// Take `team`'s chain from `host` once it comes, though this machine is not in the team yet.
    fn await_workspace(&mut self, team: &str, host: KeyId) {
        self.social.expect_team(team, host);
        self.expected_teams.insert(team.into(), host);
    }

    fn save_ws(&mut self) -> R<()> {
        if self.ws.unread {
            return Err(UNREAD.into());
        }
        let b = self.ws.clone();
        self.save("ws_invites", &b)
    }

    fn ws_changed(&mut self) {
        if let Err(e) = self.save_ws() {
            self.note_error(e);
        }
        self.emit("peers://ws_invite", json!({}));
    }

    /// Share a workspace: a new workspace team with this machine as its owner and host.
    /// Its members are machine keys, so each one's id in the team is its key. Only the host shares one: a workspace
    /// stays on its computer, so the host cannot share it for another (`share_line`).
    pub fn ws_share(&mut self, name: &str, now: i64) -> R<String> {
        if let Some(host) = self.other_host() {
            return Err(super::devices::share_line(&host));
        }
        let consent = self.consent.clone().ok_or("consent_needed")?;
        let id = seq_peer::ws_invite::new_workspace_team_id()?;
        let (me, my_name) = (self.key().to_hex(), self.me.name.clone());
        let log = TeamLog::create(&self.id, &consent, &id, name, &me, &my_name, now);
        let log = log.map_err(|e| format!("{e:?}"))?;
        self.social.set_team(log.team());
        self.teams.insert(id.clone(), log);
        self.save_teams()?;
        self.sync_links();
        Ok(id)
    }

    /// Invite a friend's machine into a workspace team this machine hosts. Stored before it is sent; "delivered" only
    /// once that machine says it stored it.
    pub fn ws_invite(&mut self, team_id: &str, friend: &str, role: TeamRole, now: i64) -> R<Value> {
        let to = KeyId::from_hex(friend).ok_or("not a machine key")?;
        if self.ws.unread {
            return Err(UNREAD.into());
        }
        let team = self.teams.get(team_id).map(|l| l.team().clone());
        let team = team.ok_or("no such workspace here")?;
        if !is_workspace_team(&team) || team.owner().map(|o| o.key) != Some(self.key()) {
            return Err("only the computer that shared the workspace invites to it".into());
        }
        if !self.social.ws_peer(&to) {
            return Err("only a friend can be invited".into());
        }
        if !matches!(role, TeamRole::Member | TeamRole::Admin) {
            return Err("a workspace invite is for a member or an admin".into());
        }
        if team.person_by_key(&to).is_some() {
            return Err("already in the workspace".into());
        }
        let open = |o: &&Out| o.state.open();
        if self.ws.out.iter().filter(open).count() >= MAX_SENT {
            return Err("too many open invites".into());
        }
        let same = |o: &&Out| o.invite.team == team_id && o.invite.to == to && open(o);
        if let Some(o) = self.ws.out.iter().find(same) {
            return Ok(json!({ "id": o.invite.id }));
        }
        let invite = WsInvite {
            id: new_invite_id()?,
            team: team_id.into(),
            name: team.name.clone(),
            role,
            to,
            created_at: now,
            expires_at: now + WS_INVITE_TTL_MS,
        };
        let (signed, id) = (invite.sign(&self.id), invite.id.clone());
        let (state, close) = (Sent::Sending, None);
        self.ws.out.push(Out {
            invite,
            signed,
            state,
            close,
        });
        self.save_ws()?;
        self.emit("peers://ws_invite", json!({}));
        self.ws_tick(now);
        Ok(json!({ "id": id }))
    }

    /// Take back an invite not yet answered: its friend's machine is told until it says it cleared it.
    pub fn ws_withdraw(&mut self, invite_id: &str, now: i64) -> R<bool> {
        let id = self.id.clone();
        let o = self.ws.out.iter_mut().find(|o| o.invite.id == invite_id);
        let o = o.ok_or("no such invite")?;
        if !o.state.open() {
            return Ok(false);
        }
        o.state = Sent::Withdrawing;
        o.close = Some(close(&id, invite_id, WsWhy::Withdrawn, now));
        self.ws_sent.remove(invite_id);
        self.ws_changed();
        self.ws_tick(now);
        Ok(true)
    }

    /// Say no to an invite this machine was sent: it leaves the list at once, and the host is told until it answers.
    /// One the host already withdrew is only dismissed here: the host is owed nothing.
    pub fn ws_decline(&mut self, invite_id: &str, now: i64) -> R<bool> {
        let id = self.id.clone();
        let i = self.ws.inc.iter_mut().find(|i| i.invite.id == invite_id);
        let i = i.ok_or("no such invite")?;
        if i.decline.is_some() {
            return Ok(false);
        }
        if i.ended.is_some() {
            self.ws.close_inc(|i| i.invite.id == invite_id);
            self.ws_changed();
            return Ok(true);
        }
        i.decline = Some(answer(&id, invite_id, WsAnswerKind::Decline, now));
        self.ws_changed();
        self.ws_tick(now);
        Ok(true)
    }

    /// Say yes to an invite this machine was sent: "joining" until the host's chain with this machine in it comes.
    pub fn ws_join(&mut self, invite_id: &str, now: i64) -> R<bool> {
        let consent = self.consent.clone().ok_or("consent_needed")?;
        let (id, me, my_name) = (self.id.clone(), self.key().to_hex(), self.me.name.clone());
        let i = self.ws.inc.iter_mut().find(|i| i.invite.id == invite_id);
        let i = i.ok_or("no such invite")?;
        if i.decline.is_some()
            || i.accept.is_some()
            || i.ended.is_some()
            || i.invite.expires_at <= now
        {
            return Ok(false);
        }
        let (team, host) = (i.invite.team.clone(), i.from);
        let enroll = TeamLog::enroll_request(&id, &consent, &team, &me, &my_name, invite_id, now);
        let enroll = Some(enroll.map_err(|e| format!("{e:?}"))?);
        let (kind, at) = (WsAnswerKind::Accept, now);
        i.accept = Some(
            WsAnswer {
                id: invite_id.into(),
                kind,
                at,
                enroll,
            }
            .sign(&id),
        );
        self.await_workspace(&team, host);
        self.ws_changed();
        self.sync_links();
        self.ws_tick(now);
        Ok(true)
    }

    /// The shared workspaces this machine is in, from their chains: which computer hosts each, and its people.
    pub fn ws_workspaces(&self) -> Vec<Value> {
        let me = self.key();
        let leaving = |t: &str| self.ws.leaving.iter().any(|l| l == t);
        let ws = self
            .teams
            .values()
            .map(|l| l.team())
            .filter(|t| is_workspace_team(t));
        ws.filter(|t| t.person_by_key(&me).is_some())
            .map(|t| {
                let host = t.owner().map(|o| o.key.to_hex());
                let people: Vec<Value> = (t.people.iter())
                    .map(|p| json!({ "key": p.key.to_hex(), "name": p.name, "role": p.role }))
                    .collect();
                json!({ "team": t.id, "name": t.name, "host": host, "people": people, "leaving": leaving(&t.id) })
            })
            .collect()
    }

    /// The invites, as each side sees them: the ones sent from here with their state, and the ones waiting for this
    /// person's answer. Names come from the friend record, never from a frame.
    pub fn ws_invites(&self, now: i64) -> Value {
        let friends = self.social.friends();
        let name = |k: &KeyId| friends.iter().find(|f| f.key == *k).map(|f| f.name.clone());
        let state = |o: &Out| match o.state {
            s if s.open() && o.invite.expires_at <= now => "expired",
            Sent::Sending if !self.social.is_online(&o.invite.to) => "waiting",
            Sent::Sending => "sending",
            Sent::Delivered => "delivered",
            Sent::Declined => "declined",
            Sent::Withdrawing => "withdrawing",
            Sent::Withdrawn => "withdrawn",
            Sent::Expired => "expired",
            Sent::Joined => "joined",
        };
        let sent: Vec<Value> = self.ws.out.iter()
            .map(|o| {
                let i = &o.invite;
                json!({ "id": i.id, "team": i.team, "name": i.name, "to": i.to.to_hex(), "friend": name(&i.to),
                    "role": i.role, "state": state(o), "expires_at": i.expires_at })
            })
            .collect();
        let received: Vec<Value> = self
            .ws
            .inc
            .iter()
            .filter(|i| i.decline.is_none() && i.invite.expires_at > now)
            .filter_map(|x| {
                let i = &x.invite;
                let state = match (&x.ended, &x.accept) {
                    (Some(_), _) => "withdrawn",
                    (None, Some(_)) => "joining",
                    (None, None) => "pending",
                };
                Some(
                    json!({ "id": i.id, "team": i.team, "name": i.name, "from": x.from.to_hex(),
                    "friend": name(&x.from)?, "role": i.role, "state": state, "expires_at": i.expires_at }),
                )
            })
            .collect();
        json!({ "sent": sent, "received": received })
    }

    pub(crate) fn on_ws_invite(&mut self, from: KeyId, invite: WsInvite, now: i64) {
        let id = invite.id.clone();
        if self.ws.unread || !self.ws.take_invite(from, invite) {
            return;
        }
        // The receipt goes only once the invite is on disk here.
        if let Err(e) = self.save_ws() {
            return self.note_error(e);
        }
        let answer = answer(&self.id, &id, WsAnswerKind::Seen, now);
        let _ = self.social.ws_send(from, &SocialFrame::WsAnswer { answer });
        self.emit("peers://ws_invite", json!({}));
    }

    pub(crate) fn on_ws_answer(&mut self, from: KeyId, a: WsAnswer, now: i64) {
        if self.ws.unread {
            return;
        }
        if let Some((invite, enroll)) = self.ws.admit_for(from, &a) {
            match self.ws_admit(&invite, &enroll, now) {
                Ok(()) => {
                    self.ws.mark_joined(&invite.id);
                    return self.ws_changed();
                }
                Err(e) => self.note_error(format!("a yes to a workspace invite: {e}")),
            }
        }
        let id = self.id.clone();
        let (changed, reply) = self.ws.on_answer(&id, from, &a, now);
        if changed {
            self.ws_changed();
        }
        if let Some(closed) = reply {
            let _ = self.social.ws_send(from, &SocialFrame::WsClosed { closed });
        }
    }

    pub(crate) fn on_ws_closed(&mut self, from: KeyId, c: WsClosed, now: i64) {
        if self.ws.unread {
            return;
        }
        self.ws.on_closed(from, &c, now);
        // Stored before the answer, as an invite is.
        if let Err(e) = self.save_ws() {
            return self.note_error(e);
        }
        let answer = answer(&self.id, &c.id, WsAnswerKind::Closed, now);
        let _ = self.social.ws_send(from, &SocialFrame::WsAnswer { answer });
        self.emit("peers://ws_invite", json!({}));
    }

    /// The host side of a yes: this invite, then the invitee's own enrollment, into the chain together or not at all;
    /// then the chain goes to everyone in it, the invitee too.
    fn ws_admit(&mut self, invite: &WsInvite, enroll: &Signed, now: i64) -> R<()> {
        let id = self.id.clone();
        let mut log = self
            .teams
            .get(&invite.team)
            .cloned()
            .ok_or("no such workspace here")?;
        let op = TeamOp::Invite {
            code_hash: invite_hash(&invite.id),
            expires_at: invite.expires_at,
            role: invite.role,
        };
        let req = TeamLog::request(&id, &invite.team, op, now);
        log.append(&id, &req, now).map_err(|e| format!("{e:?}"))?;
        log.append(&id, enroll, now).map_err(|e| format!("{e:?}"))?;
        // Stored before this run acts on it: a save that fails puts the chain in memory back as it was.
        let was = self.teams.insert(invite.team.clone(), log.clone());
        if let Err(e) = self.save_teams() {
            if let Some(w) = was {
                self.teams.insert(invite.team.clone(), w);
            }
            return Err(e);
        }
        self.social.set_team(log.team());
        self.team_changed(&invite.team);
        self.sync_links();
        self.emit("peers://team", json!({ "team_id": invite.team }));
        Ok(())
    }

    /// Leave a shared workspace this machine is in and does not host: "leaving" until the host's chain without it
    /// comes, the request sent again until then.
    pub fn ws_leave(&mut self, team_id: &str, now: i64) -> R<bool> {
        if self.ws.unread {
            return Err(UNREAD.into());
        }
        let me = self.key();
        let team = self.teams.get(team_id).map(|l| l.team().clone());
        let team = team
            .filter(is_workspace_team)
            .ok_or("no such workspace here")?;
        if team.person_by_key(&me).is_none() || team.owner().map(|o| o.key) == Some(me) {
            return Err("only a member who does not host it leaves a workspace".into());
        }
        if self.ws.leaving.iter().any(|t| t == team_id) {
            return Ok(false);
        }
        self.ws.leaving.push(team_id.into());
        self.ws_changed();
        self.ws_tick(now);
        Ok(true)
    }

    /// Take a member out of a shared workspace this machine hosts; their computer is sent the chain that says so.
    pub fn ws_remove(&mut self, team_id: &str, member: &str, now: i64) -> R<Value> {
        if self.ws.unread {
            return Err(UNREAD.into());
        }
        let team = self.teams.get(team_id).map(|l| l.team().clone());
        let team = team
            .filter(is_workspace_team)
            .ok_or("no such workspace here")?;
        let key = KeyId::from_hex(member).ok_or("not a machine key")?;
        let p = team.person_by_key(&key).ok_or("not in the workspace")?;
        let op = TeamOp::Remove {
            member_id: p.id.clone(),
        };
        let req = TeamLog::request(&self.id, team_id, op, now);
        self.append_team_request(team_id, &req, now)
    }

    /// Make a member of a shared workspace this machine hosts an admin, or a member again; their computer reads it
    /// from the chain it is sent. The chain refuses a change to the owner.
    pub fn ws_set_role(
        &mut self,
        team_id: &str,
        member: &str,
        role: TeamRole,
        now: i64,
    ) -> R<Value> {
        if self.ws.unread {
            return Err(UNREAD.into());
        }
        let team = self.teams.get(team_id).map(|l| l.team().clone());
        let team = team
            .filter(is_workspace_team)
            .ok_or("no such workspace here")?;
        if team.owner().map(|o| o.key) != Some(self.key()) {
            return Err("only the computer that shared the workspace changes a role".into());
        }
        if !matches!(role, TeamRole::Member | TeamRole::Admin) {
            return Err("a workspace role is member or admin".into());
        }
        let key = KeyId::from_hex(member).ok_or("not a machine key")?;
        let p = team.person_by_key(&key).ok_or("not in the workspace")?;
        let op = TeamOp::SetRole {
            member_id: p.id.clone(),
            role,
        };
        let req = TeamLog::request(&self.id, team_id, op, now);
        self.append_team_request(team_id, &req, now)
    }

    /// The host side: `gone` were just taken out of `team` (or left it); each is sent its chain for a while.
    pub(crate) fn ws_parted(&mut self, team: &seq_peer::team::Team, gone: Vec<KeyId>, now: i64) {
        if !is_workspace_team(team) || gone.is_empty() {
            return;
        }
        for key in gone {
            self.ws
                .part(&team.id, key, now.saturating_add(WS_INVITE_TTL_MS));
        }
        self.ws_changed();
    }

    /// The member side: the host's chain for a shared workspace without this machine in it. Dropped here when it
    /// extends the chain this machine holds and says this machine is out; a leave asked for is done.
    pub(crate) fn on_ws_left(&mut self, from: KeyId, log: TeamLog) {
        let (t, me) = (log.team(), self.key());
        if !is_workspace_team(t) || !t.removed.contains(&me) {
            return;
        }
        let tid = t.id.clone();
        let extends = |old: &TeamLog| {
            let n = old.entries().len();
            n < log.entries().len() && old.entries() == &log.entries()[..n]
        };
        let held = self.teams.get(&tid);
        if held.is_some_and(|old| old.team().owner().map(|o| o.key) == Some(from) && extends(old)) {
            self.teams.remove(&tid);
            self.social.leave_team(&tid);
            if let Err(e) = self.save_teams() {
                self.note_error(e);
            }
            self.sync_links();
            self.emit("peers://team", json!({ "team_id": tid }));
        }
        if !self.teams.contains_key(&tid) && self.ws.leaving.contains(&tid) {
            self.ws.leaving.retain(|t| *t != tid);
            self.ws_changed();
        }
    }

    /// What goes to the host of a workspace this machine leaves, and to whoever this host took out of one: when due.
    fn ws_tick_teams(&mut self, now: i64) {
        let me = self.key();
        let gone = |t: &String, teams: &std::collections::BTreeMap<String, TeamLog>| {
            !teams
                .get(t)
                .is_some_and(|l| l.team().person_by_key(&me).is_some())
        };
        let n = (self.ws.leaving.len(), self.ws.parting.len());
        let teams = &self.teams;
        self.ws.leaving.retain(|t| !gone(t, teams));
        let back = |p: &Parting| {
            teams
                .get(&p.team)
                .is_some_and(|l| l.team().person_by_key(&p.key).is_some())
        };
        self.ws.parting.retain(|p| p.until > now && !back(p));
        if n != (self.ws.leaving.len(), self.ws.parting.len()) {
            self.ws_changed();
        }
        for tid in self.ws.leaving.clone() {
            let owner = self
                .teams
                .get(&tid)
                .and_then(|l| l.team().owner().map(|o| o.key));
            let Some(owner) = owner.filter(|o| self.social.is_online(o)) else {
                continue;
            };
            if self.ws_due(format!("leave:{tid}"), now) {
                let req = TeamLog::request(&self.id, &tid, TeamOp::Leave, now);
                self.social.send_team_request(owner, &req);
            }
        }
        for p in self.ws.parting.clone() {
            let entries = self.teams.get(&p.team).map(|l| l.entries().to_vec());
            let Some(entries) = entries.filter(|_| self.social.is_online(&p.key)) else {
                continue;
            };
            if self.ws_due(format!("part:{}:{}", p.team, p.key.to_hex()), now) {
                self.social.send_team(p.key, &entries);
            }
        }
    }

    /// Whether what `key` names is due to go now (never sent, or sent [`TEAM_RESEND_MS`] ago); marks it sent if so.
    fn ws_due(&mut self, key: String, now: i64) -> bool {
        let last = self.ws_sent.get(&key);
        let due = last.is_none_or(|at| now.saturating_sub(*at) >= TEAM_RESEND_MS);
        if due {
            self.ws_sent.insert(key, now);
        }
        due
    }

    /// Unfriended: no invite is pending with them either way.
    pub(crate) fn ws_forget(&mut self, key: &KeyId) {
        if self.ws.forget(key) {
            self.ws_changed();
        }
    }

    /// Open, unexpired workspace invites held here for `team_id` (both live `out` and any snapshotted in
    /// `handing_over` while `host_move_team` finishes shipping).
    pub(crate) fn ws_open_invites_for(&self, team_id: &str, now: i64) -> Vec<MovedWsInvite> {
        let mut out: Vec<MovedWsInvite> = self
            .ws
            .out
            .iter()
            .filter(|o| o.invite.team == team_id && o.state.open() && o.invite.expires_at > now)
            .map(|o| MovedWsInvite {
                to: o.invite.to,
                role: o.invite.role,
                expires_at: o.invite.expires_at,
            })
            .collect();
        for h in self
            .ws
            .handing_over
            .iter()
            .filter(|h| h.team == team_id && h.expires_at > now)
        {
            if !out.iter().any(|x| x.to == h.to) {
                out.push(MovedWsInvite {
                    to: h.to,
                    role: h.role,
                    expires_at: h.expires_at,
                });
            }
        }
        out.truncate(MAX_SENT);
        out
    }

    /// Workspace `team_id` moved to another of this person's computers: withdraw every open invite signed by this
    /// computer (`WsWhy::Withdrawn`) so invitees are never left waiting on a host that can no longer admit them.
    /// With `snapshot`, keeps a copy in `handing_over` until `host_move_team` confirms receipt.
    pub(crate) fn ws_withdraw_moved(&mut self, team_id: &str, snapshot: bool, now: i64) {
        if self.ws.unread {
            return;
        }
        let id = self.id.clone();
        let mut changed = false;
        let mut cleared = vec![];
        for o in &mut self.ws.out {
            if o.invite.team == team_id && o.state.open() {
                if snapshot
                    && o.invite.expires_at > now
                    && !self
                        .ws
                        .handing_over
                        .iter()
                        .any(|h| h.team == team_id && h.to == o.invite.to)
                {
                    self.ws.handing_over.push(PendingMoveInvite {
                        team: team_id.into(),
                        to: o.invite.to,
                        role: o.invite.role,
                        expires_at: o.invite.expires_at,
                    });
                }
                o.state = Sent::Withdrawing;
                o.close = Some(close(&id, &o.invite.id, WsWhy::Withdrawn, now));
                cleared.push(o.invite.id.clone());
                changed = true;
            }
        }
        for inv_id in cleared {
            self.ws_sent.remove(&inv_id);
        }
        if changed {
            self.ws_changed();
            self.ws_tick(now);
        }
    }

    /// The new host confirmed receipt of `team_id`'s move: drop its snapshotted invites.
    pub(crate) fn ws_clear_handing_over(&mut self, team_id: &str) {
        if self.ws.unread {
            return;
        }
        let n = self.ws.handing_over.len();
        self.ws.handing_over.retain(|h| h.team != team_id);
        if self.ws.handing_over.len() != n {
            if let Err(e) = self.save_ws() {
                self.note_error(e);
            }
        }
    }

    /// Stage open workspace invites carried with a move onto this computer, replacing any earlier staged invites for
    /// `team_id` (so a taken-back move's withdrawn invites cannot activate later); activated once this computer owns
    /// `team_id` (`ws_activate_staged`).
    pub(crate) fn ws_stage_moved(&mut self, team_id: &str, invites: Vec<MovedWsInvite>, now: i64) {
        if self.ws.unread {
            return;
        }
        let before = self.ws.staged.clone();
        self.ws.staged.retain(|s| s.team != team_id);
        for m in invites.into_iter().take(MAX_SENT) {
            let expires_at = m.expires_at.min(now.saturating_add(WS_INVITE_TTL_MS));
            if expires_at <= now || !matches!(m.role, TeamRole::Member | TeamRole::Admin) {
                continue;
            }
            if !self
                .ws
                .staged
                .iter()
                .any(|s| s.team == team_id && s.to == m.to)
                && self.ws.staged.len() < MAX_SENT
            {
                self.ws.staged.push(PendingMoveInvite {
                    team: team_id.into(),
                    to: m.to,
                    role: m.role,
                    expires_at,
                });
            }
        }
        if self.ws.staged != before {
            if let Err(e) = self.save_ws() {
                self.note_error(e);
            }
        }
    }

    /// Activate any staged workspace invites for `team_id` now that this computer owns it: re-issues a fresh invite
    /// signed by this computer for each invitee who is a friend here (`ws_peer`), and drops the staged entries.
    pub(crate) fn ws_activate_staged(&mut self, team_id: &str, now: i64) {
        if self.ws.unread {
            return;
        }
        let Some(team) = self.teams.get(team_id).map(|l| l.team().clone()) else {
            return;
        };
        if !is_workspace_team(&team) || team.owner().map(|o| o.key) != Some(self.key()) {
            return;
        }
        let (mine, rest): (Vec<_>, Vec<_>) = std::mem::take(&mut self.ws.staged)
            .into_iter()
            .partition(|s| s.team == team_id);
        self.ws.staged = rest;
        if mine.is_empty() {
            return;
        }
        let mut any_sent = false;
        for m in mine {
            let expires_at = m.expires_at.min(now.saturating_add(WS_INVITE_TTL_MS));
            if expires_at <= now
                || !self.social.ws_peer(&m.to)
                || !matches!(m.role, TeamRole::Member | TeamRole::Admin)
                || team.person_by_key(&m.to).is_some()
            {
                continue;
            }
            let open_count = self.ws.out.iter().filter(|o| o.state.open()).count();
            if open_count >= MAX_SENT {
                break;
            }
            let already = self
                .ws
                .out
                .iter()
                .any(|o| o.invite.team == team_id && o.invite.to == m.to && o.state.open());
            if already {
                continue;
            }
            let Ok(inv_id) = new_invite_id() else {
                continue;
            };
            let invite = WsInvite {
                id: inv_id,
                team: team_id.into(),
                name: team.name.clone(),
                role: m.role,
                to: m.to,
                created_at: now,
                expires_at,
            };
            let signed = invite.sign(&self.id);
            self.ws.out.push(Out {
                invite,
                signed,
                state: Sent::Sending,
                close: None,
            });
            any_sent = true;
        }
        self.ws_changed();
        if any_sent {
            self.ws_tick(now);
        }
    }

    /// Send what is owed to friends online: at once to a friend that just came online, else every
    /// [`TEAM_RESEND_MS`]. Nothing is sent, and nothing waits, for a friend that is offline.
    pub(crate) fn ws_tick(&mut self, now: i64) {
        let me = self.key();
        // Self-heal after a crash between persisting a workspace move and withdrawing its old invites: any open
        // outgoing invite for a workspace this computer no longer owns becomes Withdrawing.
        let mut withdrew = false;
        if !self.ws.unread {
            let id = self.id.clone();
            let mut cleared = vec![];
            for o in &mut self.ws.out {
                if o.state.open() {
                    let owns = self
                        .teams
                        .get(&o.invite.team)
                        .and_then(|l| l.team().owner())
                        .is_some_and(|ow| ow.key == me);
                    if !owns {
                        o.state = Sent::Withdrawing;
                        o.close = Some(close(&id, &o.invite.id, WsWhy::Withdrawn, now));
                        cleared.push(o.invite.id.clone());
                        withdrew = true;
                    }
                }
            }
            for inv_id in cleared {
                self.ws_sent.remove(&inv_id);
            }
        }
        let teams = &self.teams;
        let is_in = |t: &str| {
            teams
                .get(t)
                .is_some_and(|l| l.team().person_by_key(&me).is_some())
        };
        let joined = self.ws.joined(is_in);
        if withdrew || self.ws.expire(now) || joined {
            self.ws_changed();
        }
        self.ws_tick_teams(now);
        let owed = self.ws.owed();
        let (leaving, parting) = (&self.ws.leaving, &self.ws.parting);
        let live = |k: &String| {
            owed.iter().any(|(_, i, _)| i == k)
                || leaving.iter().any(|t| *k == format!("leave:{t}"))
                || (parting.iter()).any(|p| *k == format!("part:{}:{}", p.team, p.key.to_hex()))
        };
        self.ws_sent.retain(|k, _| live(k));
        let online: HashSet<KeyId> = owed
            .iter()
            .map(|(k, _, _)| *k)
            .filter(|k| self.social.is_online(k))
            .collect();
        for (to, id, frame) in owed {
            let back = !self.ws_online.contains(&to);
            let last = self.ws_sent.get(&id);
            let due = last.is_none_or(|at| now.saturating_sub(*at) >= TEAM_RESEND_MS);
            if online.contains(&to) && (back || due) && self.social.ws_send(to, &frame).is_ok() {
                self.ws_sent.insert(id, now);
            }
        }
        self.ws_online = online;
    }

    pub(crate) fn ws_next_deadline(&self, now: i64) -> Option<i64> {
        let owed = self.ws.owed();
        let online = owed.iter().filter(|(k, _, _)| self.social.is_online(k));
        let at = |id: &String| {
            self.ws_sent
                .get(id)
                .map_or(now, |at| at.saturating_add(TEAM_RESEND_MS))
        };
        let owner = |t: &String| {
            self.teams
                .get(t)
                .and_then(|l| l.team().owner().map(|o| o.key))
        };
        let leaves = (self.ws.leaving.iter())
            .filter(|t| owner(t).is_some_and(|o| self.social.is_online(&o)))
            .map(|t| at(&format!("leave:{t}")));
        let parts = (self.ws.parting.iter())
            .filter(|p| self.social.is_online(&p.key))
            .map(|p| at(&format!("part:{}:{}", p.team, p.key.to_hex())).min(p.until));
        online
            .map(|(_, id, _)| at(id))
            .chain(leaves)
            .chain(parts)
            .min()
    }
}

/// Said before a workspace is shared and before one is joined: what a shared workspace lets its people do.
pub const WS_SHARED_NOTICE: &str = "People in a shared workspace can add each other to chats.";

/// The sentence for one invite's state, the one place every screen takes it from. `friend` is the name on the friend
/// record; `workspace` and `role` only shape an invite waiting for an answer. Nothing says sent, delivered or joined
/// before the other computer said so.
pub fn ws_sentence(state: &str, friend: &str, workspace: &str, role: &str) -> String {
    let a = if role == "admin" {
        "an admin"
    } else {
        "a member"
    };
    match state {
        "sending" => format!("Sending to {friend}."),
        "waiting" => format!("{friend}'s computer is off. It goes when it is on."),
        "delivered" => format!("Delivered to {friend}. Waiting for an answer."),
        "declined" => format!("{friend} declined."),
        "withdrawing" => format!("Withdrawn. {friend}'s computer clears it when it is on."),
        "withdrawn" => "Withdrawn.".into(),
        "expired" => format!("{friend} did not answer in time."),
        "joined" => format!("{friend} joined."),
        "pending" => format!("{friend} invites you to {workspace} as {a}."),
        "joining" => format!("Waiting for {friend}'s computer to confirm."),
        "withdrawn_here" => format!("{friend} withdrew this invitation."),
        "hosted" => format!("Hosted on {friend}'s computer."),
        "leaving" => format!("Leaving. {friend}'s computer confirms it when it is on."),
        _ => String::new(),
    }
}

/// The shared workspaces this machine is in, read from the team chains it holds ([`Machine::ws_held`]): the only
/// input the store's joined rows follow, so nothing else can hand it entries that drop a row. `moved_in` names only
/// workspaces whose host move just landed here, so a hosted workspace deleted in Settings is never recreated.
pub(super) struct WsHeld {
    me: String,
    rows: Vec<Value>,
    moved_in: Vec<(String, String)>,
}

impl Machine {
    pub(super) fn ws_held(&mut self) -> WsHeld {
        WsHeld {
            me: self.key().to_hex(),
            rows: self.ws_workspaces(),
            moved_in: std::mem::take(&mut self.ws_moved_in),
        }
    }
}

impl WsHeld {
    /// Make the store's joined rows follow these chains, and create hosted rows for moves that just landed here.
    pub(super) fn reconcile(&self, s: &Store) -> R<()> {
        ws_reconcile(s, self)
    }
}

/// The shared workspaces this machine joined (the held ones it does not host) made local rows of the store, renamed
/// when the host renames them, and the rows of ones it is no longer in dropped. Hosted rows are created only for
/// shared workspaces whose move just landed here (`held.moved_in`), never recreating a workspace the host deleted.
fn ws_reconcile(s: &Store, held: &WsHeld) -> R<()> {
    for (team, name) in &held.moved_in {
        s.hosted_workspace(team, name).map_err(|e| e.to_string())?;
    }
    let me = held.me.as_str();
    let joined: Vec<(&str, &str)> = (held.rows.iter())
        .filter(|w| w["host"].as_str() != Some(me))
        .filter_map(|w| Some((w["team"].as_str()?, w["name"].as_str()?)))
        .collect();
    for (team, name) in &joined {
        s.joined_workspace(team, name).map_err(|e| e.to_string())?;
    }
    let stored = s.workspaces(None).map_err(|e| e.to_string())?;
    for w in stored.iter().filter(|w| w.joined) {
        let team = w.team.as_deref().unwrap_or_default();
        if !joined.iter().any(|(t, _)| *t == team) {
            s.drop_joined_workspace(team).map_err(|e| e.to_string())?;
        }
    }
    Ok(())
}

/// Shared workspaces for the app: share one, invite a friend, answer an invite, leave, change a role, take someone out.
impl crate::Api {
    fn ws_store<T>(&self, f: impl FnOnce(&Store) -> R<T>) -> R<T> {
        let s = self.store.lock().map_err(|_| "the store is unavailable")?;
        f(&s)
    }

    /// The workspace's team, for the computer that shares it (`hosted`) or one that joined it.
    fn ws_team(&self, workspace: &str, hosted: bool) -> R<String> {
        let w = self.ws_store(|s| s.workspace(workspace).map_err(|e| e.to_string()))?;
        let w = w.ok_or("no such workspace")?;
        match (w.team, w.joined == hosted) {
            (Some(t), false) => Ok(t),
            (Some(_), true) if hosted => Err("another computer hosts this workspace".into()),
            _ => Err("this workspace is not shared that way".into()),
        }
    }

    /// Share a workspace with friends; this computer hosts it.
    pub fn ws_share(&self, workspace: String) -> R<Workspace> {
        let w = self.ws_store(|s| s.workspace(&workspace).map_err(|e| e.to_string()))?;
        let w = w.ok_or("no such workspace")?;
        if w.personal || w.team.is_some() {
            return Err("this workspace cannot be shared".into());
        }
        let now = super::commands::now_ms();
        let team = self.peers()?.with(|m| m.ws_share(&w.name, now))?;
        self.ws_store(|s| {
            s.share_workspace(&workspace, &team)
                .map_err(|e| e.to_string())
        })
    }

    /// Invite a friend (by machine key) into a workspace this computer shares, as `member` (the default) or `admin`.
    pub fn ws_invite(&self, workspace: String, friend: String, role: Option<String>) -> R<Value> {
        let role: TeamRole = serde_json::from_value(json!(role.unwrap_or_else(|| "member".into())))
            .map_err(|_| "not a role")?;
        let team = self.ws_team(&workspace, true)?;
        let now = super::commands::now_ms();
        self.peers()?
            .with(|m| m.ws_invite(&team, &friend, role, now))
    }

    /// The invites this computer sent and the ones waiting for this person's answer; none while peers are off.
    pub fn ws_invites(&self) -> R<Value> {
        let now = super::commands::now_ms();
        match self.peers() {
            Ok(p) if p.running() => p.with(|m| Ok(m.ws_invites(now))),
            _ => Ok(json!({ "sent": [], "received": [] })),
        }
    }

    pub fn ws_withdraw(&self, invite: String) -> R<bool> {
        let now = super::commands::now_ms();
        self.peers()?.with(|m| m.ws_withdraw(&invite, now))
    }

    pub fn ws_decline(&self, invite: String) -> R<bool> {
        let now = super::commands::now_ms();
        self.peers()?.with(|m| m.ws_decline(&invite, now))
    }

    pub fn ws_join(&self, invite: String) -> R<bool> {
        let now = super::commands::now_ms();
        self.peers()?.with(|m| m.ws_join(&invite, now))
    }

    pub fn ws_leave(&self, workspace: String) -> R<bool> {
        let team = self.ws_team(&workspace, false)?;
        let now = super::commands::now_ms();
        self.peers()?.with(|m| m.ws_leave(&team, now))
    }

    pub fn ws_remove(&self, workspace: String, member: String) -> R<Value> {
        let team = self.ws_team(&workspace, true)?;
        let now = super::commands::now_ms();
        self.peers()?.with(|m| m.ws_remove(&team, &member, now))
    }

    /// Make a member (by machine key) of a workspace this computer shares an `admin` or a `member`.
    pub fn ws_set_role(&self, workspace: String, member: String, role: String) -> R<Value> {
        let role: TeamRole = serde_json::from_value(json!(role)).map_err(|_| "not a role")?;
        let team = self.ws_team(&workspace, true)?;
        let now = super::commands::now_ms();
        self.peers()?
            .with(|m| m.ws_set_role(&team, &member, role, now))
    }

    /// The people of a shared workspace, from its chain, and which computer hosts it.
    pub fn ws_people(&self, workspace: String) -> R<Value> {
        let w = self.ws_store(|s| s.workspace(&workspace).map_err(|e| e.to_string()))?;
        let team = w
            .and_then(|w| w.team)
            .ok_or("this workspace is not shared")?;
        let all = self.peers()?.with(|m| Ok(m.ws_workspaces()))?;
        let it = all.into_iter().find(|w| w["team"] == team.as_str());
        Ok(it.unwrap_or(Value::Null))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const ID: &str = "0123456789abcdef0123456789abcdef";

    fn who(seed: u8) -> Identity {
        Identity::from_seed(&[seed; 32])
    }

    /// A key taken out of a workspace twice is parting once, until the later time.
    #[test]
    fn a_key_taken_out_twice_is_parting_once_until_the_later_time() {
        let (bo, team) = (who(2), "ws-fedcba9876543210fedcba9876543210");
        let mut b = WsBook::default();
        b.part(team, bo.key(), 10);
        b.part(team, bo.key(), 20);
        b.part(team, who(3).key(), 15);
        let got: Vec<(KeyId, i64)> = b.parting.iter().map(|p| (p.key, p.until)).collect();
        assert_eq!(got, [(bo.key(), 20), (who(3).key(), 15)]);
    }

    /// The host puts a yes into the chain only when its enrollment is an enrollment by the invited machine, into this
    /// invite's team, with this invite's id as its code: any other leaves the stored chain and the one in memory as
    /// they were. The control: the invited machine's own enrollment for this invite goes in.
    #[test]
    fn only_the_invites_own_enrollment_changes_the_hosts_chain() {
        use crate::peers::github_link::fake::{person, T0};
        let mut ana = person(&crate::peers::net::MemNetwork::new(), "Ana");
        let bo = who(2);
        let team = ana.ws_share("Studio", T0).unwrap();
        let inv = WsInvite {
            team: team.clone(),
            created_at: T0,
            expires_at: T0 + WS_INVITE_TTL_MS,
            ..invite(ID, &bo)
        };
        let consent = seq_peer::consent::Consent::acknowledge(&bo, T0);
        let me = bo.key().to_hex();
        let enroll = |team: &str, code: &str| {
            TeamLog::enroll_request(&bo, &consent, team, &me, "Bo", code, T0).unwrap()
        };
        let stored = |m: &Machine| m.db.get::<Value>("teams").unwrap();
        let (before, held) = (stored(&ana), ana.teams[&team].entries().len());
        let other = "fedcba98765432100123456789abcdef";
        let wrong = [
            (
                "not an enrollment",
                TeamLog::request(&bo, &team, TeamOp::Leave, T0),
            ),
            ("another team", enroll(&format!("ws-{other}"), ID)),
            ("another invite", enroll(&team, other)),
        ];
        for (why, e) in wrong {
            assert!(ana.ws_admit(&inv, &e, T0).is_err(), "{why}");
            assert_eq!(stored(&ana), before, "{why}: the stored chain is as it was");
            assert_eq!(
                ana.teams[&team].entries().len(),
                held,
                "{why}: and the one in memory"
            );
        }
        ana.ws_admit(&inv, &enroll(&team, ID), T0).unwrap();
        assert_ne!(stored(&ana), before, "the invite's own enrollment goes in");
    }

    fn invite(id: &str, to: &Identity) -> WsInvite {
        WsInvite {
            id: id.into(),
            team: "ws-fedcba9876543210fedcba9876543210".into(),
            name: "Studio".into(),
            role: TeamRole::Member,
            to: to.key(),
            created_at: 10,
            expires_at: 10 + WS_INVITE_TTL_MS,
        }
    }

    /// An invite id is bound to its body: the same id from the same friend with another body is dropped and counted.
    /// The controls: the same invite again is taken (and so answered again), and so is its expiry capped on receipt.
    #[test]
    fn a_known_invite_id_with_another_body_is_dropped_and_counted() {
        let (ana, bo) = (who(1), who(2));
        let mut b = WsBook::default();
        assert!(b.take_invite(ana.key(), invite(ID, &bo)));
        assert!(
            b.take_invite(ana.key(), invite(ID, &bo)),
            "the same invite again"
        );
        let mut capped = invite(ID, &bo);
        capped.expires_at -= 1_000;
        assert!(
            b.take_invite(ana.key(), capped),
            "the same invite, its expiry capped"
        );
        let mut other = invite(ID, &bo);
        other.name = "Other".into();
        assert!(!b.take_invite(ana.key(), other));
        assert_eq!((b.inc.len(), b.inc[0].invite.name.as_str()), (1, "Studio"));
        assert_eq!(b.refused, 1, "counted");
    }

    fn closed(id: &str) -> WsClosed {
        WsClosed {
            id: id.into(),
            why: WsWhy::Withdrawn,
            at: 5,
        }
    }

    /// A close that comes before its invite counts only for an invite from the same friend: a third friend's close
    /// does not hide Ana's invite. The control: Ana's own close before her invite hides it.
    #[test]
    fn a_close_before_its_invite_counts_only_from_the_invites_sender() {
        let (ana, bo, cy) = (who(1), who(2), who(3));
        let mut b = WsBook::default();
        b.on_closed(cy.key(), &closed(ID), 5);
        assert!(
            b.take_invite(ana.key(), invite(ID, &bo)),
            "a third friend's close hides nothing"
        );
        let mut b = WsBook::default();
        b.on_closed(ana.key(), &closed(ID), 5);
        assert!(
            !b.take_invite(ana.key(), invite(ID, &bo)),
            "the host's own close does"
        );
    }

    /// One friend's made-up closes cannot push another friend's closed ids out. The control: past the bound, that
    /// friend's own oldest id does go.
    #[test]
    fn one_friends_closes_cannot_evict_another_friends_closed_ids() {
        let (ana, bo, cy) = (who(1), who(2), who(3));
        let mut b = WsBook::default();
        b.on_closed(ana.key(), &closed(ID), 5);
        for n in 0..=MAX_CLOSED {
            b.on_closed(cy.key(), &closed(&format!("{n:032x}")), 5);
        }
        assert!(
            !b.take_invite(ana.key(), invite(ID, &bo)),
            "Ana's closed id is still closed"
        );
        let oldest = format!("{:032x}", 0);
        assert!(
            b.take_invite(cy.key(), invite(&oldest, &bo)),
            "Cy's own oldest went"
        );
    }

    /// Ana's book with one invite to Bo, sent and not yet answered.
    fn ana_invited_bo(ana: &Identity, bo: &Identity) -> WsBook {
        let (invite, state, close) = (invite(ID, bo), Sent::Sending, None);
        let signed = invite.sign(ana);
        let out = vec![Out {
            invite,
            signed,
            state,
            close,
        }];
        WsBook {
            out,
            ..WsBook::default()
        }
    }

    fn says(kind: WsAnswerKind) -> WsAnswer {
        WsAnswer {
            id: ID.into(),
            kind,
            at: 20,
            enroll: None,
        }
    }

    /// A third friend who learned the invite's id cannot answer it: not "seen", not a decline.
    #[test]
    fn an_answer_from_any_machine_but_the_invited_one_changes_nothing() {
        let (ana, bo, cy) = (who(1), who(2), who(3));
        let mut b = ana_invited_bo(&ana, &bo);
        for kind in [
            WsAnswerKind::Seen,
            WsAnswerKind::Decline,
            WsAnswerKind::Closed,
        ] {
            assert_eq!(
                b.on_answer(&ana, cy.key(), &says(kind), 20),
                (false, None),
                "{kind:?}"
            );
        }
        assert_eq!(b.out[0].state, Sent::Sending);
        let seen = b.on_answer(&ana, bo.key(), &says(WsAnswerKind::Seen), 20);
        assert_eq!(seen, (true, None), "control: Bo");
        assert_eq!(b.out[0].state, Sent::Delivered);
    }

    /// A withdrawal wins: a decline that crosses it is answered with the withdrawal, which clears the invite there.
    #[test]
    fn a_decline_after_a_withdrawal_is_answered_with_the_withdrawal() {
        let (ana, bo) = (who(1), who(2));
        let mut b = ana_invited_bo(&ana, &bo);
        b.out[0].state = Sent::Withdrawing;
        b.out[0].close = Some(close(&ana, ID, WsWhy::Withdrawn, 15));
        let (_, reply) = b.on_answer(&ana, bo.key(), &says(WsAnswerKind::Decline), 20);
        let why = reply
            .and_then(|r| WsClosed::open(&r, &ana.key()))
            .map(|c| c.why);
        assert_eq!(why, Some(WsWhy::Withdrawn));
        assert_eq!(
            b.out[0].state,
            Sent::Withdrawing,
            "owed until Bo's computer cleared it"
        );
    }

    /// An invite id that was closed here (withdrawn, or its friend removed) shows nothing if it comes again, until it
    /// would have expired; a new invite is taken.
    #[test]
    fn a_closed_invite_id_shows_nothing_when_it_comes_again() {
        let (ana, bo) = (who(1), who(2));
        let mut b = WsBook::default();
        assert!(b.take_invite(ana.key(), invite(ID, &bo)));
        assert!(
            b.take_invite(ana.key(), invite(ID, &bo)),
            "a resend is seen again"
        );
        let withdrawn = WsClosed {
            id: ID.into(),
            why: WsWhy::Withdrawn,
            at: 30,
        };
        assert!(b.on_closed(ana.key(), &withdrawn, 30));
        assert!(
            !b.take_invite(ana.key(), invite(ID, &bo)),
            "replayed after it was withdrawn"
        );
        let other = "11111111111111111111111111111111";
        assert!(
            b.take_invite(ana.key(), invite(other, &bo)),
            "control: a new invite"
        );
        assert!(b.forget(&ana.key()));
        assert!(
            !b.take_invite(ana.key(), invite(other, &bo)),
            "replayed after unfriending"
        );
        b.expire(10 + WS_INVITE_TTL_MS);
        assert!(
            b.closed.is_empty(),
            "kept only while the invite could still be open"
        );
    }

    /// A yes counts only from the machine the invite was for, and only while the invite is open.
    #[test]
    fn a_yes_is_admitted_only_from_the_invited_machine_while_the_invite_is_open() {
        let (ana, bo, cy) = (who(1), who(2), who(3));
        let mut b = ana_invited_bo(&ana, &bo);
        let yes = |by: &Identity| WsAnswer {
            enroll: Some(TeamLog::request(by, "ws-x", TeamOp::Leave, 20)),
            ..says(WsAnswerKind::Accept)
        };
        assert!(b.admit_for(cy.key(), &yes(&cy)).is_none(), "Cy");
        assert!(
            b.admit_for(bo.key(), &says(WsAnswerKind::Accept)).is_none(),
            "a yes with no enrollment"
        );
        assert!(b.admit_for(bo.key(), &yes(&bo)).is_some(), "control: Bo");
        b.out[0].state = Sent::Withdrawing;
        assert!(b.admit_for(bo.key(), &yes(&bo)).is_none(), "withdrawn");
    }

    fn held<const N: usize>(me: &KeyId, rows: [Value; N]) -> WsHeld {
        WsHeld {
            me: me.to_hex(),
            rows: rows.into(),
            moved_in: vec![],
        }
    }

    /// The store follows the workspaces this machine joined: a row each, under its own id, dropped when it is out;
    /// a workspace this machine shares is never touched, and a second pass changes nothing.
    #[test]
    fn the_store_follows_the_shared_workspaces_this_machine_joined() {
        let (me, ana) = (who(2).key(), who(1).key().to_hex());
        let s = Store::memory_db().unwrap();
        let main = s.create_workspace("Main", "me").unwrap().id;
        s.share_workspace(&main, "ws-cccccccccccccccccccccccccccccccc")
            .unwrap();
        let theirs =
            json!({ "team": "ws-fedcba9876543210fedcba9876543210", "name": "Main", "host": ana });
        let mine = json!({ "team": "ws-cccccccccccccccccccccccccccccccc", "name": "Main", "host": me.to_hex() });
        ws_reconcile(&s, &held(&me, [theirs.clone(), mine.clone()])).unwrap();
        ws_reconcile(&s, &held(&me, [theirs, mine.clone()])).unwrap();
        let joined: Vec<_> = s
            .workspaces(None)
            .unwrap()
            .into_iter()
            .filter(|w| w.joined)
            .collect();
        assert_eq!(joined.len(), 1);
        assert_ne!(joined[0].id, main);
        let renamed =
            json!({ "team": "ws-fedcba9876543210fedcba9876543210", "name": "Design", "host": ana });
        ws_reconcile(&s, &held(&me, [renamed, mine.clone()])).unwrap();
        assert_eq!(
            s.workspace(&joined[0].id).unwrap().map(|w| w.name),
            Some("Design".into()),
            "the host renamed it, so the joined row follows"
        );
        assert_eq!(
            s.workspace(&main).unwrap().unwrap().name,
            "Main",
            "this person's own keeps its name"
        );
        ws_reconcile(&s, &held(&me, [mine.clone()])).unwrap();
        assert!(
            s.workspaces(None).unwrap().iter().all(|w| !w.joined),
            "out, so dropped"
        );
        assert!(
            s.workspace(&main)
                .unwrap()
                .is_some_and(|w| w.team.is_some()),
            "the shared one stays"
        );
        // A shared workspace moved onto this computer (hosted here, landed via move) gets its own hosted row.
        let moved = json!({
            "team": "ws-bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb",
            "name": "Moved Studio",
            "host": me.to_hex(),
        });
        let arrived = WsHeld {
            moved_in: vec![(
                "ws-bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb".into(),
                "Moved Studio".into(),
            )],
            ..held(&me, [mine, moved])
        };
        ws_reconcile(&s, &arrived).unwrap();
        let hosted_moved = s
            .workspaces(None)
            .unwrap()
            .into_iter()
            .find(|w| w.team.as_deref() == Some("ws-bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb"))
            .expect("hosted row created for moved workspace");
        assert!(!hosted_moved.joined);
        assert_eq!(hosted_moved.name, "Moved Studio");
    }

    /// Deleting a shared workspace this computer hosts stays deleted across subsequent team reconciles: `ws_reconcile`
    /// only creates a hosted row when a workspace move just landed here.
    #[test]
    fn a_deleted_hosted_workspace_stays_deleted_on_reconcile() {
        let me = who(2).key();
        let s = Store::memory_db().unwrap();
        s.create_workspace("Other", "me").unwrap();
        let main = s.create_workspace("Studio", "me").unwrap().id;
        s.share_workspace(&main, "ws-cccccccccccccccccccccccccccccccc")
            .unwrap();
        s.delete_workspace(&main, "me").unwrap();
        let mine = json!({
            "team": "ws-cccccccccccccccccccccccccccccccc",
            "name": "Studio",
            "host": me.to_hex(),
        });
        ws_reconcile(&s, &held(&me, [mine])).unwrap();
        let back: Vec<_> = s
            .workspaces(None)
            .unwrap()
            .into_iter()
            .filter(|w| w.team.as_deref() == Some("ws-cccccccccccccccccccccccccccccccc"))
            .map(|w| w.name)
            .collect();
        assert!(back.is_empty(), "deleted workspace came back: {back:?}");
    }

    /// Every state has its own sentence, each names the friend where it is about them, and none says it was sent,
    /// delivered or joined before the other computer said so.
    #[test]
    fn each_invite_state_has_one_sentence_and_none_claims_more_than_is_known() {
        let early = ["sending", "waiting", "pending", "joining", "leaving"];
        let later = [
            "delivered",
            "declined",
            "withdrawing",
            "withdrawn",
            "expired",
            "joined",
            "withdrawn_here",
            "hosted",
        ];
        let all: Vec<String> = early
            .iter()
            .chain(&later)
            .map(|s| ws_sentence(s, "Bo", "Studio", "member"))
            .collect();
        let distinct: std::collections::HashSet<&String> = all.iter().collect();
        assert_eq!(distinct.len(), all.len(), "{all:?}");
        for (s, line) in early.iter().zip(&all) {
            let l = line.to_lowercase();
            assert!(
                !["sent", "delivered", "joined"]
                    .iter()
                    .any(|w| l.contains(w)),
                "{s}: {line}"
            );
        }
        assert!(all
            .iter()
            .all(|l| !l.is_empty() && !l.contains('\u{b7}') && !l.contains(" - ")));
        assert_eq!(
            ws_sentence("pending", "Ana", "Studio", "admin"),
            "Ana invites you to Studio as an admin."
        );
        assert_eq!(
            ws_sentence("nonsense", "Bo", "Studio", "member"),
            "",
            "an unknown state says nothing"
        );
    }
}
