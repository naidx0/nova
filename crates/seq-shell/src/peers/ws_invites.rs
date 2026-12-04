//! Workspace invites on this machine ([`seq_peer::ws_invite`]): the ones this machine sent as a workspace's host and
//! the ones it was sent, kept in the peer store. An invite is sent again, when its friend comes online and every
//! [`TEAM_RESEND_MS`], until that friend's machine answers `seen`, which it sends only once the invite is stored there.
//! A decline is sent the same way until the host's close comes back, and a withdrawal until the invitee's machine
//! answers `closed`. An id closed here shows nothing if it comes again.
use super::machine::{Machine, R};
use super::teams::TEAM_RESEND_MS;
use seq_peer::id::{Identity, KeyId};
use seq_peer::social::SocialFrame;
use seq_peer::team::{Signed, TeamRole};
use seq_peer::ws_invite::{
    is_workspace_team, new_invite_id, WsAnswer, WsAnswerKind, WsClosed, WsInvite, WsWhy,
    WS_INVITE_TTL_MS,
};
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
}

/// An id that shows nothing if it comes again, until the invite it named would have expired.
#[derive(Debug, Clone, Serialize, Deserialize)]
struct Closed {
    id: String,
    until: i64,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub(crate) struct WsBook {
    out: Vec<Out>,
    inc: Vec<In>,
    #[serde(default)]
    closed: Vec<Closed>,
    /// Invites refused because a known id came with another body, since this machine opened.
    #[serde(skip)]
    pub(crate) refused: u32,
    /// The saved book did not read (another version wrote it, or the read failed): nothing is taken, sent or saved
    /// over it until it does.
    #[serde(skip)]
    unread: bool,
}

const UNREAD: &str = "the saved workspace invites do not read, so nothing is saved over them";

impl WsBook {
    fn is_closed(&self, id: &str) -> bool {
        self.closed.iter().any(|c| c.id == id)
    }

    fn close_id(&mut self, id: &str, until: i64) {
        if self.is_closed(id) {
            return;
        }
        if self.closed.len() >= MAX_CLOSED {
            self.closed.remove(0);
        }
        let id = id.into();
        self.closed.push(Closed { id, until });
    }

    fn close_inc(&mut self, gone: impl Fn(&In) -> bool) -> bool {
        let (gone, kept): (Vec<In>, Vec<In>) =
            std::mem::take(&mut self.inc).into_iter().partition(gone);
        self.inc = kept;
        for i in &gone {
            self.close_id(&i.invite.id, i.invite.expires_at);
        }
        !gone.is_empty()
    }

    /// The invitee side: a checked invite from a friend. True when it is kept here (new or again), so `seen` is owed.
    pub(crate) fn take_invite(&mut self, from: KeyId, invite: WsInvite) -> bool {
        if self.is_closed(&invite.id) {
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
        let decline = None;
        self.inc.push(In {
            from,
            invite,
            decline,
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
            (WsAnswerKind::Decline, Sent::Expired) if o.close.is_none() => {
                o.close = Some(close(id, &a.id, WsWhy::Expired, now));
            }
            (WsAnswerKind::Closed, Sent::Withdrawing) => o.state = Sent::Withdrawn,
            _ => {}
        }
        let reply = (a.kind == WsAnswerKind::Decline).then(|| o.close.clone());
        (before != o.state, reply.flatten())
    }

    /// The invitee side: the host closed an invite, and its id stays closed here. True when a kept invite went.
    pub(crate) fn on_closed(&mut self, from: KeyId, c: &WsClosed, now: i64) -> bool {
        if self.close_inc(|i| i.invite.id == c.id && i.from == from) {
            return true;
        }
        self.close_id(&c.id, now.saturating_add(WS_INVITE_TTL_MS));
        false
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
        changed || gone || n != self.out.len()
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
            if let Some(d) = &i.decline {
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
    pub fn ws_share(&mut self, name: &str, now: i64) -> R<String> {
        let id = seq_peer::ws_invite::new_workspace_team_id()?;
        self.team_create(&id, name, now)?;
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
    pub fn ws_decline(&mut self, invite_id: &str, now: i64) -> R<bool> {
        let id = self.id.clone();
        let i = self.ws.inc.iter_mut().find(|i| i.invite.id == invite_id);
        let i = i.ok_or("no such invite")?;
        if i.decline.is_some() {
            return Ok(false);
        }
        i.decline = Some(answer(&id, invite_id, WsAnswerKind::Decline, now));
        self.ws_changed();
        self.ws_tick(now);
        Ok(true)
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
                Some(
                    json!({ "id": i.id, "team": i.team, "name": i.name, "from": x.from.to_hex(),
                    "friend": name(&x.from)?, "role": i.role, "expires_at": i.expires_at }),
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

    /// Unfriended: no invite is pending with them either way.
    pub(crate) fn ws_forget(&mut self, key: &KeyId) {
        if self.ws.forget(key) {
            self.ws_changed();
        }
    }

    /// Send what is owed to friends online: at once to a friend that just came online, else every
    /// [`TEAM_RESEND_MS`]. Nothing is sent, and nothing waits, for a friend that is offline.
    pub(crate) fn ws_tick(&mut self, now: i64) {
        if self.ws.expire(now) {
            self.ws_changed();
        }
        let owed = self.ws.owed();
        self.ws_sent
            .retain(|id, _| owed.iter().any(|(_, i, _)| i == id));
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
        online.map(|(_, id, _)| at(id)).min()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const ID: &str = "0123456789abcdef0123456789abcdef";

    fn who(seed: u8) -> Identity {
        Identity::from_seed(&[seed; 32])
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
}
