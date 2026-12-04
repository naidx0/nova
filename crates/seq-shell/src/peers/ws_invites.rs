//! Workspace invites on this machine ([`seq_peer::ws_invite`]): the ones this machine sent as a workspace's host and
//! the ones it was sent, kept in the peer store. An invite is sent again, when its friend comes online and every
//! [`TEAM_RESEND_MS`], until that friend's machine answers `seen`, which it sends only once the invite is stored there.
use super::machine::{Machine, R};
use super::teams::TEAM_RESEND_MS;
use seq_peer::id::{Identity, KeyId};
use seq_peer::social::SocialFrame;
use seq_peer::team::{Signed, TeamRole};
use seq_peer::ws_invite::{
    is_workspace_team, new_invite_id, WsAnswer, WsAnswerKind, WsInvite, WS_INVITE_TTL_MS,
};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::HashSet;

/// Most invites kept on each side.
const MAX_SENT: usize = 256;
const MAX_RECEIVED: usize = seq_peer::social::MAX_INVITATIONS;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum Sent {
    Sending,
    Delivered,
    Expired,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub(crate) struct Out {
    invite: WsInvite,
    signed: Signed,
    state: Sent,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub(crate) struct In {
    from: KeyId,
    invite: WsInvite,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub(crate) struct WsBook {
    out: Vec<Out>,
    inc: Vec<In>,
}

impl WsBook {
    /// The invitee side: a checked invite from a friend. True when it is kept here (new or again), so `seen` is owed.
    pub(crate) fn take_invite(&mut self, from: KeyId, invite: WsInvite) -> bool {
        if let Some(i) = self.inc.iter().find(|i| i.invite.id == invite.id) {
            return i.from == from;
        }
        self.inc
            .retain(|i| !(i.from == from && i.invite.team == invite.team));
        if self.inc.len() >= MAX_RECEIVED {
            return false;
        }
        self.inc.push(In { from, invite });
        true
    }

    /// The host side: `from`'s answer to one of this host's invites; an answer from any other machine changes
    /// nothing. True when the state changed.
    pub(crate) fn on_answer(&mut self, from: KeyId, a: &WsAnswer) -> bool {
        let mine = |o: &&mut Out| o.invite.id == a.id && o.invite.to == from;
        match self.out.iter_mut().find(mine) {
            Some(o) if a.kind == WsAnswerKind::Seen && o.state == Sent::Sending => {
                o.state = Sent::Delivered;
                true
            }
            _ => false,
        }
    }

    /// Lapsed invites end on each side by its own clock, with no frame. True when something changed.
    pub(crate) fn expire(&mut self, now: i64) -> bool {
        let mut changed = false;
        for o in &mut self.out {
            if o.invite.expires_at <= now && o.state != Sent::Expired {
                o.state = Sent::Expired;
                changed = true;
            }
        }
        let n = (self.out.len(), self.inc.len());
        // A finished invite stays listed for a while, then goes.
        self.out
            .retain(|o| o.invite.expires_at.saturating_add(WS_INVITE_TTL_MS) > now);
        self.inc.retain(|i| i.invite.expires_at > now);
        changed || n != (self.out.len(), self.inc.len())
    }

    /// What is owed to each friend until it is answered: (to, invite id, frame).
    pub(crate) fn owed(&self) -> Vec<(KeyId, String, SocialFrame)> {
        let sending = self.out.iter().filter(|o| o.state == Sent::Sending);
        sending
            .map(|o| {
                let invite = o.signed.clone();
                (
                    o.invite.to,
                    o.invite.id.clone(),
                    SocialFrame::WsInvite { invite },
                )
            })
            .collect()
    }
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
            Err(e) => self.note_error(format!("the saved workspace invites do not read: {e}")),
        }
    }

    fn save_ws(&mut self) -> R<()> {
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
        let open = |o: &&Out| o.state != Sent::Expired;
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
        let state = Sent::Sending;
        self.ws.out.push(Out {
            invite,
            signed,
            state,
        });
        self.save_ws()?;
        self.emit("peers://ws_invite", json!({}));
        self.ws_tick(now);
        Ok(json!({ "id": id }))
    }

    /// The invites, as each side sees them: the ones sent from here with their state, and the ones waiting for this
    /// person's answer. Names come from the friend record, never from a frame.
    pub fn ws_invites(&self, now: i64) -> Value {
        let friends = self.social.friends();
        let name = |k: &KeyId| friends.iter().find(|f| f.key == *k).map(|f| f.name.clone());
        let state = |o: &Out| match o.state {
            _ if o.invite.expires_at <= now => "expired",
            Sent::Sending if !self.social.is_online(&o.invite.to) => "waiting",
            Sent::Sending => "sending",
            Sent::Delivered => "delivered",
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
            .filter(|i| i.invite.expires_at > now)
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
        if !self.ws.take_invite(from, invite) {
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

    pub(crate) fn on_ws_answer(&mut self, from: KeyId, a: WsAnswer) {
        if self.ws.on_answer(from, &a) {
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

    /// A third friend who learned the invite's id cannot answer it.
    #[test]
    fn an_answer_from_any_machine_but_the_invited_one_changes_nothing() {
        let (ana, bo, cy) = (who(1), who(2), who(3));
        let (invite, state) = (invite(ID, &bo), Sent::Sending);
        let signed = invite.sign(&ana);
        let out = vec![Out {
            invite,
            signed,
            state,
        }];
        let mut b = WsBook {
            out,
            ..WsBook::default()
        };
        let seen = WsAnswer {
            id: ID.into(),
            kind: WsAnswerKind::Seen,
            at: 20,
        };
        assert!(!b.on_answer(cy.key(), &seen), "Cy");
        assert_eq!(b.out[0].state, Sent::Sending);
        assert!(b.on_answer(bo.key(), &seen), "control: Bo");
        assert_eq!(b.out[0].state, Sent::Delivered);
    }
}
