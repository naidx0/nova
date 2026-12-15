//! Invites into a chat (UI wave 3 slice 1): adding a person to a chat or group invites them. Until they accept they are
//! not a member: `Store::chat_members` does not list them, so no roster, run, attribution or shared copy of the chat
//! includes them, and nothing from the chat reaches them. The chat shows them as "Invited". They accept (and become a
//! member) or decline; the inviter resends or cancels. A pending invite is one row per chat and person
//! (`chat_invites`, in the schema); inviting again after a decline or a cancel opens a new pending invite.
//!
//! Who an invite reaches is the app's part: a friend or teammate through the peer invitation (`invite_to_chat`), anyone
//! else through a chat invitation code, which is also the sign-up route for a person without an account. This module
//! keeps the membership state only.
use crate::group::{ChatMember, MemberKind};
use crate::store::{now, Store};
use rusqlite::{params, OptionalExtension};
use serde::{Deserialize, Serialize};

/// Where an invite is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum InviteState {
    /// Sent, not answered: the person shows as "Invited" and is not a member.
    Pending,
    /// They said yes: they are a member.
    Accepted,
    /// They said no.
    Declined,
    /// The inviter took it back.
    Cancelled,
}

impl InviteState {
    fn as_str(self) -> &'static str {
        match self {
            InviteState::Pending => "pending",
            InviteState::Accepted => "accepted",
            InviteState::Declined => "declined",
            InviteState::Cancelled => "cancelled",
        }
    }
    fn parse(s: &str) -> Self {
        match s {
            "accepted" => InviteState::Accepted,
            "declined" => InviteState::Declined,
            "pending" => InviteState::Pending,
            // An unknown state (a newer or damaged store) is never pending: nothing waits on it.
            _ => InviteState::Cancelled,
        }
    }
}

/// One person invited into one chat.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ChatInvite {
    pub chat_id: String,
    /// The chat's title, for the invites page.
    pub title: String,
    /// The id the person joins under (the same id `chat_add_member` gives a person).
    pub member_id: String,
    pub name: String,
    /// Who invited them (a member id, "me" for this person).
    pub invited_by: String,
    pub state: InviteState,
    pub created_at: i64,
    /// When it was last sent: the first send, or the last resend.
    pub sent_at: i64,
    /// How many times it was sent (1, then one more per resend).
    pub sends: i64,
    pub decided_at: Option<i64>,
}

/// A refusal, with a stable `code` for the UI.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "code", content = "detail", rename_all = "snake_case")]
pub enum InviteError {
    /// Only people are invited; agents and AI teammates join a chat as they are.
    NotAPerson(String),
    NoSuchChat(String),
    /// They are a member already.
    AlreadyMember(String),
    NoSuchInvite(String),
    /// The invite was answered or cancelled.
    InviteClosed(String),
    Store(String),
}

impl std::fmt::Display for InviteError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            InviteError::NotAPerson(id) => {
                write!(f, "{id:?} is not a person: only people are invited")
            }
            InviteError::NoSuchChat(id) => write!(f, "there is no chat {id:?}"),
            InviteError::AlreadyMember(id) => write!(f, "{id:?} is in this chat already"),
            InviteError::NoSuchInvite(id) => write!(f, "{id:?} has no invite to this chat"),
            InviteError::InviteClosed(state) => write!(f, "this invite is {state}"),
            InviteError::Store(e) => write!(f, "{e}"),
        }
    }
}

impl From<rusqlite::Error> for InviteError {
    fn from(e: rusqlite::Error) -> Self {
        InviteError::Store(e.to_string())
    }
}

pub type InviteResult<T> = std::result::Result<T, InviteError>;

const COLS: &str = "SELECT i.chat_id, IFNULL(c.title,''), i.member_id, i.name, i.invited_by, i.state, i.created_at, i.sent_at, i.sends, i.decided_at
  FROM chat_invites i LEFT JOIN chats c ON c.id=i.chat_id";

fn row(r: &rusqlite::Row<'_>) -> rusqlite::Result<ChatInvite> {
    Ok(ChatInvite {
        chat_id: r.get(0)?,
        title: r.get(1)?,
        member_id: r.get(2)?,
        name: r.get(3)?,
        invited_by: r.get(4)?,
        state: InviteState::parse(&r.get::<_, String>(5)?),
        created_at: r.get(6)?,
        sent_at: r.get(7)?,
        sends: r.get(8)?,
        decided_at: r.get(9)?,
    })
}

impl Store {
    fn chat_invite(&self, chat_id: &str, member_id: &str) -> InviteResult<Option<ChatInvite>> {
        Ok(self
            .conn
            .query_row(
                &format!("{COLS} WHERE i.chat_id=?1 AND i.member_id=?2"),
                params![chat_id, member_id],
                row,
            )
            .optional()?)
    }

    fn is_chat_member(&self, chat_id: &str, member_id: &str) -> InviteResult<bool> {
        Ok(self
            .conn
            .prepare_cached("SELECT 1 FROM chat_members WHERE chat_id=?1 AND id=?2")?
            .exists(params![chat_id, member_id])?)
    }

    /// Invite a person into a chat: a pending invite, not a member. Inviting someone with a pending invite sends it again
    /// (as a resend); after a decline or a cancel it is a new invite. Refused: an agent, a chat that does not exist, a
    /// person who is a member already.
    pub fn invite_chat_person(
        &self,
        chat_id: &str,
        person: &ChatMember,
        by: &str,
    ) -> InviteResult<ChatInvite> {
        if person.kind != MemberKind::Person {
            return Err(InviteError::NotAPerson(person.id.clone()));
        }
        let chat = self
            .conn
            .prepare_cached("SELECT 1 FROM chats WHERE id=?1")?
            .exists(params![chat_id])?;
        if !chat {
            return Err(InviteError::NoSuchChat(chat_id.into()));
        }
        if self.is_chat_member(chat_id, &person.id)? {
            return Err(InviteError::AlreadyMember(person.id.clone()));
        }
        if let Some(open) = self
            .chat_invite(chat_id, &person.id)?
            .filter(|i| i.state == InviteState::Pending)
        {
            let again = self
                .resend_chat_invite(&open.chat_id, &open.member_id)?
                .unwrap_or(open);
            self.log_chat_invite(
                &again.chat_id,
                &again.member_id,
                &again.name,
                &again.invited_by,
            )?;
            return Ok(again);
        }
        let at = now();
        self.conn.execute(
            "INSERT INTO chat_invites(chat_id,member_id,name,invited_by,state,created_at,sent_at,sends,decided_at)
             VALUES(?1,?2,?3,?4,'pending',?5,?5,1,NULL)
             ON CONFLICT(chat_id,member_id) DO UPDATE SET name=excluded.name, invited_by=excluded.invited_by,
               state='pending', created_at=excluded.created_at, sent_at=excluded.sent_at, sends=1, decided_at=NULL",
            params![chat_id, person.id, person.name, by, at],
        )?;
        let invite = self
            .chat_invite(chat_id, &person.id)?
            .ok_or_else(|| InviteError::NoSuchInvite(person.id.clone()))?;
        self.log_chat_invite(
            &invite.chat_id,
            &invite.member_id,
            &invite.name,
            &invite.invited_by,
        )?;
        Ok(invite)
    }

    /// Pending invites, oldest first: of one chat, or of every chat (`None`, the invites page).
    pub fn chat_invites(&self, chat_id: Option<&str>) -> InviteResult<Vec<ChatInvite>> {
        let sql = format!(
            "{COLS} WHERE i.state='pending' AND (?1 IS NULL OR i.chat_id=?1) ORDER BY i.created_at, i.rowid"
        );
        let mut s = self.conn.prepare_cached(&sql)?;
        let out = s
            .query_map(params![chat_id], row)?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        Ok(out)
    }

    /// Send a pending invite again: one more send, now. `None` when there is no pending invite.
    pub fn resend_chat_invite(
        &self,
        chat_id: &str,
        member_id: &str,
    ) -> InviteResult<Option<ChatInvite>> {
        let n = self.conn.execute(
            "UPDATE chat_invites SET sends=sends+1, sent_at=?3 WHERE chat_id=?1 AND member_id=?2 AND state='pending'",
            params![chat_id, member_id, now()],
        )?;
        if n == 0 {
            return Ok(None);
        }
        self.chat_invite(chat_id, member_id)
    }

    /// Take a pending invite back. False when there was none pending.
    pub fn cancel_chat_invite(&self, chat_id: &str, member_id: &str) -> InviteResult<bool> {
        Ok(self.conn.execute(
            "UPDATE chat_invites SET state='cancelled', decided_at=?3 WHERE chat_id=?1 AND member_id=?2 AND state='pending'",
            params![chat_id, member_id, now()],
        )? > 0)
    }

    /// The person's answer. Yes makes them a member (the member, in the same write); no closes the invite (`None`).
    /// Refused: no invite, or one already answered or cancelled.
    pub fn answer_chat_invite(
        &self,
        chat_id: &str,
        member_id: &str,
        accept: bool,
    ) -> InviteResult<Option<ChatMember>> {
        let inv = self
            .chat_invite(chat_id, member_id)?
            .ok_or_else(|| InviteError::NoSuchInvite(member_id.into()))?;
        if inv.state != InviteState::Pending {
            return Err(InviteError::InviteClosed(inv.state.as_str().into()));
        }
        let state = if accept {
            InviteState::Accepted
        } else {
            InviteState::Declined
        };
        let answer = crate::store::Savepoint::new(&self.conn, "chat_invite_answer")?;
        let done = (|| -> InviteResult<Option<ChatMember>> {
            self.conn.execute(
                "UPDATE chat_invites SET state=?3, decided_at=?4 WHERE chat_id=?1 AND member_id=?2",
                params![chat_id, member_id, state.as_str(), now()],
            )?;
            if !accept {
                return Ok(None);
            }
            let m = ChatMember::person(&inv.member_id, &inv.name);
            self.add_chat_member(chat_id, &m)?;
            self.promote_chat_invite(chat_id, &inv.member_id)?;
            Ok(Some(m))
        })();
        let member = done?;
        answer.release()?;
        Ok(member)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn store() -> Store {
        let s = Store::memory_db().unwrap();
        s.create_chat("c1", "Launch").unwrap();
        s.add_chat_member("c1", &ChatMember::person("me", "Bo Chen"))
            .unwrap();
        s
    }
    fn ana() -> ChatMember {
        ChatMember::person("ana@acme.dev", "Ana")
    }
    fn ids(s: &Store) -> Vec<String> {
        s.chat_members("c1")
            .unwrap()
            .into_iter()
            .map(|m| m.id)
            .collect()
    }

    #[test]
    fn an_invited_person_is_pending_and_not_a_member_until_they_accept() {
        let s = store();
        let inv = s.invite_chat_person("c1", &ana(), "me").unwrap();
        assert_eq!(inv.state, InviteState::Pending);
        assert_eq!(
            (inv.title.as_str(), inv.name.as_str(), inv.sends),
            ("Launch", "Ana", 1)
        );
        assert_eq!(
            ids(&s),
            ["me"],
            "invited is not a member: no roster, run or copy of the chat includes them"
        );
        assert!(s.chat_attribution("c1").unwrap().is_empty());
        assert_eq!(s.chat_invites(Some("c1")).unwrap(), vec![inv.clone()]);
        assert_eq!(
            s.chat_invites(None).unwrap().len(),
            1,
            "the invites page lists every chat's"
        );

        let m = s.answer_chat_invite("c1", "ana@acme.dev", true).unwrap();
        assert_eq!(m, Some(ChatMember::person("ana@acme.dev", "Ana")));
        assert_eq!(ids(&s), ["me", "ana@acme.dev"], "accepted: a member");
        assert!(
            s.chat_invites(None).unwrap().is_empty(),
            "no longer pending"
        );
        assert_eq!(
            s.answer_chat_invite("c1", "ana@acme.dev", false)
                .unwrap_err(),
            InviteError::InviteClosed("accepted".into()),
            "an answered invite is closed"
        );
        assert_eq!(
            s.invite_chat_person("c1", &ana(), "me").unwrap_err(),
            InviteError::AlreadyMember("ana@acme.dev".into())
        );
    }

    #[test]
    fn decline_cancel_and_resend() {
        let s = store();
        s.invite_chat_person("c1", &ana(), "me").unwrap();
        assert_eq!(
            s.answer_chat_invite("c1", "ana@acme.dev", false).unwrap(),
            None
        );
        assert_eq!(ids(&s), ["me"], "declined: not a member");
        assert!(s.chat_invites(None).unwrap().is_empty());

        // Inviting again after a decline is a new invite; a second invite while pending is a resend.
        let again = s.invite_chat_person("c1", &ana(), "me").unwrap();
        assert_eq!((again.state, again.sends), (InviteState::Pending, 1));
        let twice = s.invite_chat_person("c1", &ana(), "me").unwrap();
        assert_eq!(
            twice.sends, 2,
            "inviting someone already invited sends it again"
        );
        let resent = s.resend_chat_invite("c1", "ana@acme.dev").unwrap().unwrap();
        assert_eq!(resent.sends, 3);
        assert!(resent.sent_at >= again.sent_at);
        assert_eq!(s.chat_invites(None).unwrap().len(), 1, "still one invite");

        assert!(s.cancel_chat_invite("c1", "ana@acme.dev").unwrap());
        assert!(
            !s.cancel_chat_invite("c1", "ana@acme.dev").unwrap(),
            "nothing pending to cancel"
        );
        assert_eq!(
            s.resend_chat_invite("c1", "ana@acme.dev").unwrap(),
            None,
            "a cancelled invite is not resent"
        );
        assert_eq!(
            s.answer_chat_invite("c1", "ana@acme.dev", true)
                .unwrap_err(),
            InviteError::InviteClosed("cancelled".into()),
            "a cancelled invite cannot be accepted"
        );
        assert_eq!(ids(&s), ["me"]);
    }

    #[test]
    fn only_people_are_invited_into_a_chat_that_exists() {
        let s = store();
        let agent = crate::group::ChatMember {
            id: "codex".into(),
            kind: MemberKind::Agent,
            name: "Codex".into(),
            agent: Some("codex".into()),
            origin: None,
            account: None,
            role: None,
            grant: None,
            pilot: None,
        };
        assert_eq!(
            s.invite_chat_person("c1", &agent, "me").unwrap_err(),
            InviteError::NotAPerson("codex".into())
        );
        assert_eq!(
            s.invite_chat_person("nope", &ana(), "me").unwrap_err(),
            InviteError::NoSuchChat("nope".into())
        );
        assert_eq!(
            s.answer_chat_invite("c1", "bo", true).unwrap_err(),
            InviteError::NoSuchInvite("bo".into())
        );
        let err = serde_json::to_value(InviteError::AlreadyMember("ana".into())).unwrap();
        assert_eq!(
            err,
            serde_json::json!({"code": "already_member", "detail": "ana"}),
            "coded for the page"
        );
    }
}
