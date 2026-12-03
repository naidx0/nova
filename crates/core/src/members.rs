//! D2: teammates as real shared users. A teammate is a person who uses Sequence. Added to a project workspace (by an
//! invite they accept), they become a member with a role, and the AI teammate profiles they choose to share (their own
//! agents and workflow: name, role, agent, model, routine) are listed with the project, so a project chat can add them.
//!
//! The flow, all local for now:
//! 1. an owner or admin `invite`s someone to a project with a role; the invite has a one-time code and expires;
//! 2. the transport delivers the invite (today [`Loopback`]: nothing leaves this machine);
//! 3. the invitee `accept`s the code with their member id, name and the profiles they share;
//! 4. `members` and `shared_agents` list the project; `remove` takes a member (and their shared agents) out.
//!
//! The first member of a project is its owner ([`Store::ensure_owner`]). A project always keeps one owner.
//!
//! TODO(D2-net): deliver invites and accepts between two people's machines over `seq-peer` (the friend codes and
//! invitations of docs/PEER-CHATS-PLAN.md 0b) or `seq-relay`, behind [`MemberTransport`]; keep the shared profiles in
//! sync when their owner edits one; carry the member's identity (their peer key) instead of a free-form id.
use crate::store::{now, Store};
use crate::teammates::Teammate;
use rusqlite::{params, OptionalExtension};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::HashMap;
use std::sync::Mutex;

/// What a member may do in a project.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Role {
    /// Reads the project's chats and agents; cannot run agents or invite.
    Viewer,
    /// Chats, runs agents, shares their own AI teammates.
    Member,
    /// A member who also invites and removes members.
    Admin,
    /// Everything, including removing admins. A project always has at least one.
    Owner,
}

impl Role {
    pub fn parse(s: &str) -> Result<Role, MemberError> {
        match s.trim().to_ascii_lowercase().as_str() {
            "viewer" => Ok(Role::Viewer),
            "member" => Ok(Role::Member),
            "admin" => Ok(Role::Admin),
            "owner" => Ok(Role::Owner),
            _ => Err(MemberError::BadRole(s.into())),
        }
    }
    pub fn as_str(self) -> &'static str {
        match self {
            Role::Viewer => "viewer",
            Role::Member => "member",
            Role::Admin => "admin",
            Role::Owner => "owner",
        }
    }
    /// The word a member list shows (T53): a viewer is a Guest.
    pub fn label(self) -> &'static str {
        match self {
            Role::Viewer => "Guest",
            Role::Member => "Member",
            Role::Admin => "Admin",
            Role::Owner => "Owner",
        }
    }
    fn manages(self) -> bool {
        self >= Role::Admin
    }
    /// Whether the role may start a run at all: a viewer never does (the run path checks it before a
    /// turn starts, beside the workspace policy's [`crate::workspace_policy::WorkspacePolicy::agent_denial`]).
    pub fn may_run(self) -> bool {
        self >= Role::Member
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Member {
    pub project: String,
    pub member_id: String,
    pub name: String,
    pub role: Role,
    pub invited_by: Option<String>,
    pub joined_at: i64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Invite {
    pub code: String,
    pub project: String,
    /// Who it is for, as the inviter wrote it (an email, a handle). Not checked on accept: the code is the secret.
    pub invitee: String,
    pub role: Role,
    pub invited_by: String,
    /// pending | accepted | revoked | expired
    pub state: String,
    pub created_at: i64,
    pub expires_at: i64,
    pub accepted_by: Option<String>,
}

/// An AI teammate a member shares with a project: its owner and a snapshot of the profile.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SharedAgent {
    pub project: String,
    pub owner: String,
    pub owner_name: String,
    pub teammate: Teammate,
    pub shared_at: i64,
}

/// A refusal, with a stable `code` for the UI and the CLI.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(tag = "code", content = "detail", rename_all = "snake_case")]
pub enum MemberError {
    BadRole(String),
    BadId(String),
    /// The actor is not a member, or their role cannot do this.
    NotAllowed(String),
    NoSuchInvite,
    /// The invite was accepted, revoked or has expired.
    InviteClosed(String),
    AlreadyMember(String),
    NoSuchMember(String),
    LastOwner,
    /// The invite did not leave this computer, and why.
    NotSent(NotSent),
    Transport(String),
    Store(String),
}

impl std::fmt::Display for MemberError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            MemberError::BadRole(r) => {
                write!(f, "{r:?} is not a role: use viewer, member, admin or owner")
            }
            MemberError::BadId(s) => write!(f, "{s:?} is not a usable id"),
            MemberError::NotAllowed(s) => write!(f, "not allowed: {s}"),
            MemberError::NoSuchInvite => write!(f, "no invite has that code"),
            MemberError::InviteClosed(s) => write!(f, "the invite is {s}"),
            MemberError::AlreadyMember(m) => write!(f, "{m} is already a member"),
            MemberError::NoSuchMember(m) => write!(f, "{m} is not a member"),
            MemberError::LastOwner => write!(f, "a project keeps at least one owner"),
            MemberError::NotSent(n) => write!(f, "not sent: {n}"),
            MemberError::Transport(s) => write!(f, "could not deliver: {s}"),
            MemberError::Store(s) => write!(f, "store: {s}"),
        }
    }
}
impl std::error::Error for MemberError {}
impl From<rusqlite::Error> for MemberError {
    fn from(e: rusqlite::Error) -> Self {
        MemberError::Store(e.to_string())
    }
}

type R<T> = std::result::Result<T, MemberError>;

/// Why an invite did not reach the other person, decided where it is known: by the app (no relay) or the transport.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "reason", content = "detail", rename_all = "snake_case")]
pub enum NotSent {
    /// No relay is set: nothing carries an invite off this computer.
    NoRelay,
    /// The invitee is no contact this computer can send to: no contact by that name, or no box or key on their card.
    NotAContact,
    /// The relay could not be reached (the error, for whoever looks closer).
    Unreachable(String),
    /// The relay answered and did not take it (its status).
    Refused(u16),
}

impl std::fmt::Display for NotSent {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            NotSent::NoRelay => write!(f, "no relay is set"),
            NotSent::NotAContact => write!(f, "not a contact with a relay box and key"),
            NotSent::Unreachable(e) => write!(f, "the relay could not be reached: {e}"),
            NotSent::Refused(c) => write!(f, "the relay refused it ({c})"),
        }
    }
}

/// How long an invite stays open.
pub const INVITE_TTL_MS: i64 = 7 * 24 * 3600 * 1000;

/// Carries invites and shared profiles between people: [`Loopback`] on one machine, `memberrelay::RelayTransport` between two.
pub trait MemberTransport {
    /// Hand the invite to the invitee. TODO(D2-net): over seq-peer / seq-relay to the invitee's machine.
    fn send_invite(&self, invite: &Invite) -> std::result::Result<(), NotSent>;
    /// Tell the inviter's machine the invite was accepted, with the profiles shared. TODO(D2-net).
    fn send_accept(
        &self,
        invite: &Invite,
        member: &Member,
        agents: &[Teammate],
    ) -> std::result::Result<(), String>;
}

/// Both people on this machine (one store): delivery is a no-op that keeps what it was given, so a test or the CLI can
/// look at it.
#[derive(Default)]
pub struct Loopback {
    pub invites: Mutex<Vec<Invite>>,
    pub accepts: Mutex<HashMap<String, Vec<String>>>,
}

impl MemberTransport for Loopback {
    fn send_invite(&self, invite: &Invite) -> std::result::Result<(), NotSent> {
        self.invites.lock().unwrap().push(invite.clone());
        Ok(())
    }
    fn send_accept(
        &self,
        invite: &Invite,
        member: &Member,
        agents: &[Teammate],
    ) -> std::result::Result<(), String> {
        self.accepts.lock().unwrap().insert(
            format!("{}:{}", invite.project, member.member_id),
            agents.iter().map(|a| a.id.clone()).collect(),
        );
        Ok(())
    }
}

pub(crate) fn id_ok(s: &str) -> R<&str> {
    let t = s.trim();
    if t.is_empty() || t.len() > 200 || t.chars().any(char::is_control) {
        return Err(MemberError::BadId(s.into()));
    }
    Ok(t)
}

fn new_code(project: &str, invitee: &str) -> String {
    use std::sync::atomic::{AtomicU64, Ordering};
    static N: AtomicU64 = AtomicU64::new(0);
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    let mut h = Sha256::new();
    h.update(format!(
        "{project}\0{invitee}\0{nanos}\0{}\0{}",
        N.fetch_add(1, Ordering::Relaxed),
        std::process::id()
    ));
    let hex: String = h.finalize().iter().map(|b| format!("{b:02x}")).collect();
    format!("inv_{}", &hex[..20])
}

fn member_row(r: &rusqlite::Row) -> rusqlite::Result<Member> {
    let role: String = r.get(3)?;
    Ok(Member {
        project: r.get(0)?,
        member_id: r.get(1)?,
        name: r.get(2)?,
        // A role this build does not know reads as the least one.
        role: Role::parse(&role).unwrap_or(Role::Viewer),
        invited_by: r.get(4)?,
        joined_at: r.get(5)?,
    })
}

fn invite_row(r: &rusqlite::Row) -> rusqlite::Result<Invite> {
    let role: String = r.get(3)?;
    Ok(Invite {
        code: r.get(0)?,
        project: r.get(1)?,
        invitee: r.get(2)?,
        role: Role::parse(&role).unwrap_or(Role::Viewer),
        invited_by: r.get(4)?,
        state: r.get(5)?,
        created_at: r.get(6)?,
        expires_at: r.get(7)?,
        accepted_by: r.get(8)?,
    })
}

const INVITE_COLS: &str =
    "code,project,invitee,role,invited_by,state,created_at,expires_at,accepted_by";

impl Store {
    /// The project's members, owners first, then by when they joined.
    pub fn members(&self, project: &str) -> R<Vec<Member>> {
        let mut s = self.conn.prepare_cached(
            "SELECT project,member_id,name,role,invited_by,joined_at FROM project_members WHERE project=?1
             ORDER BY CASE role WHEN 'owner' THEN 0 WHEN 'admin' THEN 1 WHEN 'member' THEN 2 ELSE 3 END, joined_at, member_id",
        )?;
        let v = s
            .query_map([project], member_row)?
            .collect::<rusqlite::Result<_>>()?;
        Ok(v)
    }

    pub fn member(&self, project: &str, member_id: &str) -> R<Option<Member>> {
        Ok(self
            .conn
            .query_row(
                "SELECT project,member_id,name,role,invited_by,joined_at FROM project_members WHERE project=?1 AND member_id=?2",
                params![project, member_id],
                member_row,
            )
            .optional()?)
    }

    /// The role a person has where a chat lives (T53): their stored role in `project`; the person on this computer owns
    /// a project nobody joined; anyone else is a Member.
    pub fn role_in(&self, project: Option<&str>, member_id: &str) -> Role {
        let stored = project.and_then(|p| self.member(p, member_id).ok().flatten());
        match stored {
            Some(m) => m.role,
            None if member_id == "me" => Role::Owner,
            None => Role::Member,
        }
    }

    /// Make `me` the owner of a project that has no members yet (the person who set it up). A project with members is
    /// left as it is; returns the member `me` is (or `None` when the project has members and `me` is not one).
    pub fn ensure_owner(&self, project: &str, me: &str, name: &str) -> R<Option<Member>> {
        let project = id_ok(project)?;
        let me = id_ok(me)?;
        let empty: bool = self.conn.query_row(
            "SELECT NOT EXISTS(SELECT 1 FROM project_members WHERE project=?1)",
            [project],
            |r| r.get(0),
        )?;
        if empty {
            self.conn.execute(
                "INSERT INTO project_members(project,member_id,name,role,invited_by,joined_at) VALUES(?1,?2,?3,'owner',NULL,?4)",
                params![project, me, name, now()],
            )?;
        }
        self.member(project, me)
    }

    /// An owner or admin invites someone with a role. Only an owner may invite an owner.
    pub fn invite(
        &self,
        t: &dyn MemberTransport,
        project: &str,
        by: &str,
        invitee: &str,
        role: Role,
    ) -> R<Invite> {
        let project = id_ok(project)?;
        let invitee = id_ok(invitee)?;
        let actor = self
            .member(project, by)?
            .ok_or_else(|| MemberError::NotAllowed(format!("{by} is not a member of {project}")))?;
        if !actor.role.manages() || (role == Role::Owner && actor.role != Role::Owner) {
            return Err(MemberError::NotAllowed(format!(
                "a {} cannot invite a {}",
                actor.role.as_str(),
                role.as_str()
            )));
        }
        let at = now();
        let inv = Invite {
            code: new_code(project, invitee),
            project: project.into(),
            invitee: invitee.into(),
            role,
            invited_by: by.into(),
            state: "pending".into(),
            created_at: at,
            expires_at: at + INVITE_TTL_MS,
            accepted_by: None,
        };
        self.conn.execute(
            "INSERT INTO project_invites(code,project,invitee,role,invited_by,state,created_at,expires_at) VALUES(?1,?2,?3,?4,?5,'pending',?6,?7)",
            params![inv.code, inv.project, inv.invitee, role.as_str(), inv.invited_by, inv.created_at, inv.expires_at],
        )?;
        if let Err(e) = t.send_invite(&inv) {
            // Not delivered: the code is no use to anyone, so it does not stay open.
            self.conn.execute(
                "UPDATE project_invites SET state='revoked', decided_at=?2 WHERE code=?1",
                params![inv.code, now()],
            )?;
            return Err(MemberError::NotSent(e));
        }
        Ok(inv)
    }

    pub fn invites(&self, project: &str) -> R<Vec<Invite>> {
        self.expire_invites(now())?;
        let mut s = self.conn.prepare_cached(&format!(
            "SELECT {INVITE_COLS} FROM project_invites WHERE project=?1 ORDER BY created_at, code"
        ))?;
        let v = s
            .query_map([project], invite_row)?
            .collect::<rusqlite::Result<_>>()?;
        Ok(v)
    }

    /// Mark every pending invite past its time as expired; the number marked.
    pub fn expire_invites(&self, now_ms: i64) -> R<usize> {
        Ok(self.conn.execute(
            "UPDATE project_invites SET state='expired', decided_at=?1 WHERE state='pending' AND expires_at<=?1",
            [now_ms],
        )?)
    }

    /// An owner or admin takes back a pending invite.
    pub fn revoke_invite(&self, code: &str, by: &str) -> R<Invite> {
        let inv = self.invite_by_code(code)?;
        let actor = self.member(&inv.project, by)?;
        if !actor.is_some_and(|a| a.role.manages()) {
            return Err(MemberError::NotAllowed(format!(
                "{by} cannot revoke invites in {}",
                inv.project
            )));
        }
        if inv.state != "pending" {
            return Err(MemberError::InviteClosed(inv.state));
        }
        self.conn.execute(
            "UPDATE project_invites SET state='revoked', decided_at=?2 WHERE code=?1",
            params![code, now()],
        )?;
        self.invite_by_code(code)
    }

    fn invite_by_code(&self, code: &str) -> R<Invite> {
        self.expire_invites(now())?;
        self.conn
            .query_row(
                &format!("SELECT {INVITE_COLS} FROM project_invites WHERE code=?1"),
                [code.trim()],
                invite_row,
            )
            .optional()?
            .ok_or(MemberError::NoSuchInvite)
    }

    /// Accept an invite: `me` joins the project with the invite's role and shares `agents` (their own AI teammates)
    /// with it. One use per code. A viewer's agents are not shared (a viewer runs nothing).
    pub fn accept_invite(
        &self,
        t: &dyn MemberTransport,
        code: &str,
        me: &str,
        name: &str,
        agents: &[Teammate],
    ) -> R<(Member, Vec<SharedAgent>)> {
        let me = id_ok(me)?;
        let inv = self.invite_by_code(code)?;
        if inv.state != "pending" {
            return Err(MemberError::InviteClosed(inv.state));
        }
        if self.member(&inv.project, me)?.is_some() {
            return Err(MemberError::AlreadyMember(me.into()));
        }
        let at = now();
        self.conn.execute_batch("BEGIN IMMEDIATE")?;
        let run = || -> R<()> {
            // The state check again inside the lock: two accepts of one code, one wins.
            let n = self.conn.execute(
                "UPDATE project_invites SET state='accepted', accepted_by=?2, decided_at=?3 WHERE code=?1 AND state='pending'",
                params![inv.code, me, at],
            )?;
            if n == 0 {
                return Err(MemberError::InviteClosed("accepted".into()));
            }
            self.conn.execute(
                "INSERT INTO project_members(project,member_id,name,role,invited_by,joined_at) VALUES(?1,?2,?3,?4,?5,?6)",
                params![inv.project, me, name, inv.role.as_str(), inv.invited_by, at],
            )?;
            if inv.role >= Role::Member {
                for a in agents {
                    self.put_shared(&inv.project, me, a, at)?;
                }
            }
            Ok(())
        };
        match run() {
            Ok(()) => self.conn.execute_batch("COMMIT")?,
            Err(e) => {
                let _ = self.conn.execute_batch("ROLLBACK");
                return Err(e);
            }
        }
        let member = self.member(&inv.project, me)?.expect("just inserted");
        let shared: Vec<SharedAgent> = self
            .shared_agents(&inv.project)?
            .into_iter()
            .filter(|s| s.owner == me)
            .collect();
        let profiles: Vec<Teammate> = shared.iter().map(|s| s.teammate.clone()).collect();
        // Joined either way: a failed notice is reported, never undone (the inviter's machine catches up on next sync).
        t.send_accept(&inv, &member, &profiles)
            .map_err(MemberError::Transport)?;
        Ok((member, shared))
    }

    pub(crate) fn put_shared(&self, project: &str, owner: &str, a: &Teammate, at: i64) -> R<()> {
        let json = crate::json_to_string(a).map_err(|e| MemberError::Store(e.to_string()))?;
        self.conn.execute(
            "INSERT INTO shared_agents(project,owner,teammate_id,profile,shared_at) VALUES(?1,?2,?3,?4,?5)
             ON CONFLICT(project,owner,teammate_id) DO UPDATE SET profile=excluded.profile, shared_at=excluded.shared_at",
            params![project, owner, a.id, json, at],
        )?;
        Ok(())
    }

    /// A member (not a viewer) shares one more of their AI teammates, or updates the profile shared before.
    pub fn share_agent(&self, project: &str, me: &str, a: &Teammate) -> R<SharedAgent> {
        let m = self
            .member(project, me)?
            .ok_or_else(|| MemberError::NoSuchMember(me.into()))?;
        if m.role < Role::Member {
            return Err(MemberError::NotAllowed("a viewer shares no agents".into()));
        }
        self.put_shared(project, me, a, now())?;
        Ok(self
            .shared_agents(project)?
            .into_iter()
            .find(|s| s.owner == me && s.teammate.id == a.id)
            .expect("just written"))
    }

    /// The AI teammates the project's members share, by owner then teammate id. A row this build cannot read is skipped.
    pub fn shared_agents(&self, project: &str) -> R<Vec<SharedAgent>> {
        let mut s = self.conn.prepare_cached(
            "SELECT s.project,s.owner,COALESCE(m.name,s.owner),s.profile,s.shared_at FROM shared_agents s
             JOIN project_members m ON m.project=s.project AND m.member_id=s.owner
             WHERE s.project=?1 ORDER BY s.owner, s.teammate_id",
        )?;
        let rows = s.query_map([project], |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, String>(2)?,
                r.get::<_, String>(3)?,
                r.get::<_, i64>(4)?,
            ))
        })?;
        Ok(rows
            .filter_map(|r| r.ok())
            .filter_map(|(project, owner, owner_name, p, shared_at)| {
                Some(SharedAgent {
                    project,
                    owner,
                    owner_name,
                    teammate: crate::json_from_str(&p).ok()?,
                    shared_at,
                })
            })
            .collect())
    }

    /// A shared AI teammate by its id in any project (the first one shared), for a chat that adds it.
    pub fn shared_teammate(&self, teammate_id: &str) -> Option<Teammate> {
        self.conn
            .query_row(
                "SELECT profile FROM shared_agents WHERE teammate_id=?1 ORDER BY shared_at LIMIT 1",
                [teammate_id],
                |r| r.get::<_, String>(0),
            )
            .optional()
            .ok()
            .flatten()
            .and_then(|p| crate::json_from_str(&p).ok())
    }

    /// Take a member out (an owner or admin; anyone may remove themselves). Their shared agents go with them. Only an
    /// owner removes an owner, and the last owner stays.
    pub fn remove_member(&self, project: &str, by: &str, member_id: &str) -> R<Member> {
        let target = self
            .member(project, member_id)?
            .ok_or_else(|| MemberError::NoSuchMember(member_id.into()))?;
        if by != member_id {
            let actor = self.member(project, by)?.ok_or_else(|| {
                MemberError::NotAllowed(format!("{by} is not a member of {project}"))
            })?;
            if !actor.role.manages() || (target.role == Role::Owner && actor.role != Role::Owner) {
                return Err(MemberError::NotAllowed(format!(
                    "a {} cannot remove a {}",
                    actor.role.as_str(),
                    target.role.as_str()
                )));
            }
        }
        if target.role == Role::Owner {
            let owners: i64 = self.conn.query_row(
                "SELECT COUNT(*) FROM project_members WHERE project=?1 AND role='owner'",
                [project],
                |r| r.get(0),
            )?;
            if owners <= 1 {
                return Err(MemberError::LastOwner);
            }
        }
        self.conn.execute(
            "DELETE FROM shared_agents WHERE project=?1 AND owner=?2",
            params![project, member_id],
        )?;
        self.conn.execute(
            "DELETE FROM project_members WHERE project=?1 AND member_id=?2",
            params![project, member_id],
        )?;
        Ok(target)
    }
}

/// The most people one invite link admits.
pub const LINK_MAX_USES: i64 = 100;
/// Where an invite link points: the site opens the app on the code (or shows it to paste).
pub const JOIN_URL: &str = "https://trysequence.app/join#";

/// A link that admits up to `max_uses` people as `role` (wave 16): share it, and anyone who opens it joins until
/// the uses are gone, it is revoked, or it expires. The code is the secret; typing it works the same as opening the link.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct InviteLink {
    pub code: String,
    pub project: String,
    pub role: Role,
    pub invited_by: String,
    pub max_uses: i64,
    pub uses: i64,
    /// open | closed (all uses taken) | revoked | expired
    pub state: String,
    pub created_at: i64,
    pub expires_at: i64,
}

impl InviteLink {
    pub fn url(&self) -> String {
        format!("{JOIN_URL}{}", self.code)
    }
}

const LINK_COLS: &str = "code,project,role,invited_by,max_uses,uses,state,created_at,expires_at";
fn link_row(r: &rusqlite::Row) -> rusqlite::Result<InviteLink> {
    let role: String = r.get(2)?;
    Ok(InviteLink {
        code: r.get(0)?,
        project: r.get(1)?,
        role: Role::parse(&role).unwrap_or(Role::Member),
        invited_by: r.get(3)?,
        max_uses: r.get(4)?,
        uses: r.get(5)?,
        state: r.get(6)?,
        created_at: r.get(7)?,
        expires_at: r.get(8)?,
    })
}

impl Store {
    /// A manager makes a link for `project`. Never an owner's role; `max_uses` is 1 to [`LINK_MAX_USES`].
    pub fn invite_link(&self, project: &str, by: &str, role: Role, max_uses: i64) -> R<InviteLink> {
        let project = id_ok(project)?;
        if role == Role::Owner || !(1..=LINK_MAX_USES).contains(&max_uses) {
            return Err(MemberError::NotAllowed(format!(
                "a link admits 1 to {LINK_MAX_USES} people and never an owner"
            )));
        }
        let actor = self
            .member(project, by)?
            .ok_or_else(|| MemberError::NotAllowed(format!("{by} is not a member of {project}")))?;
        if !actor.role.manages() {
            return Err(MemberError::NotAllowed(format!(
                "a {} cannot invite",
                actor.role.as_str()
            )));
        }
        let at = now();
        let l = InviteLink {
            code: new_code(project, "link"),
            project: project.into(),
            role,
            invited_by: by.into(),
            max_uses,
            uses: 0,
            state: "open".into(),
            created_at: at,
            expires_at: at + INVITE_TTL_MS,
        };
        self.conn.execute(
            "INSERT INTO invite_links(code,project,role,invited_by,max_uses,uses,state,created_at,expires_at) VALUES(?1,?2,?3,?4,?5,0,'open',?6,?7)",
            params![l.code, l.project, role.as_str(), l.invited_by, max_uses, l.created_at, l.expires_at],
        )?;
        Ok(l)
    }

    /// `me` joins through a link code: one use is taken, and the link closes with its last one.
    pub fn accept_link(&self, code: &str, me: &str, name: &str) -> R<Member> {
        let me = id_ok(me)?;
        let l = self
            .conn
            .query_row(
                &format!("SELECT {LINK_COLS} FROM invite_links WHERE code=?1"),
                [code.trim()],
                link_row,
            )
            .optional()?
            .ok_or(MemberError::NoSuchInvite)?;
        let at = now();
        if l.state != "open" || l.uses >= l.max_uses || l.expires_at <= at {
            return Err(MemberError::InviteClosed(if l.expires_at <= at {
                "expired".into()
            } else {
                l.state
            }));
        }
        if self.member(&l.project, me)?.is_some() {
            return Err(MemberError::AlreadyMember(me.into()));
        }
        self.conn.execute_batch("BEGIN IMMEDIATE")?;
        let run = || -> R<()> {
            let n = self.conn.execute(
                "UPDATE invite_links SET uses=uses+1, state=CASE WHEN uses+1>=max_uses THEN 'closed' ELSE 'open' END WHERE code=?1 AND state='open' AND uses<max_uses",
                [&l.code],
            )?;
            if n == 0 {
                return Err(MemberError::InviteClosed("closed".into()));
            }
            self.conn.execute(
                "INSERT INTO project_members(project,member_id,name,role,invited_by,joined_at) VALUES(?1,?2,?3,?4,?5,?6)",
                params![l.project, me, name, l.role.as_str(), l.invited_by, at],
            )?;
            Ok(())
        };
        match run() {
            Ok(()) => self.conn.execute_batch("COMMIT")?,
            Err(e) => {
                let _ = self.conn.execute_batch("ROLLBACK");
                return Err(e);
            }
        }
        self.member(&l.project, me)?
            .ok_or_else(|| MemberError::NoSuchMember(me.into()))
    }

    pub fn invite_links(&self, project: &str) -> R<Vec<InviteLink>> {
        let mut s = self.conn.prepare_cached(&format!(
            "SELECT {LINK_COLS} FROM invite_links WHERE project=?1 ORDER BY created_at, code"
        ))?;
        let v = s
            .query_map([project], link_row)?
            .collect::<rusqlite::Result<_>>()?;
        Ok(v)
    }

    /// A manager closes a link for good. `false` when it was not an open link of that project.
    pub fn revoke_link(&self, project: &str, by: &str, code: &str) -> R<bool> {
        let actor = self
            .member(project, by)?
            .ok_or_else(|| MemberError::NotAllowed(format!("{by} is not a member of {project}")))?;
        if !actor.role.manages() {
            return Err(MemberError::NotAllowed(format!(
                "a {} cannot revoke",
                actor.role.as_str()
            )));
        }
        Ok(self.conn.execute(
            "UPDATE invite_links SET state='revoked' WHERE code=?1 AND project=?2 AND state='open'",
            params![code, project],
        )? > 0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// T53: a member row shows the person's role; with none stored, the person here owns it and others are Members.
    #[test]
    fn a_person_reads_their_role_owner_member_or_guest() {
        let dir = std::env::temp_dir().join(format!("members-role-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let s = Store::open(dir.join("sequence.db")).unwrap();
        s.ensure_owner("site", "ana", "Ana").unwrap();
        s.conn
            .execute(
                "INSERT INTO project_members(project,member_id,name,role,invited_by,joined_at) VALUES('site','kim','Kim','viewer','ana',1)",
                [],
            )
            .unwrap();
        assert_eq!(s.role_in(Some("site"), "ana").label(), "Owner");
        assert_eq!(s.role_in(Some("site"), "kim").label(), "Guest");
        assert_eq!(s.role_in(Some("site"), "priya").label(), "Member");
        assert_eq!(s.role_in(None, "me").label(), "Owner");
    }
}
