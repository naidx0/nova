//! D: people vs teammates, and how far each one reaches.
//!
//! - A **contact** (friend) is a person this machine knows: one global list (`contacts`), with the relay box that
//!   reaches them. Being a contact grants nothing: no project, no workspace, no agents.
//! - A **project member** (crate::members) is a person with a role in one project. Membership is the only thing that
//!   opens a project and its workspace, and it opens only that project.
//! - An **AI teammate** (`mate:<id>` in a chat) belongs to one person. It reaches a project only because its owner is a
//!   member there and shared it; it is resolved per project, and goes when its owner leaves.
//!
//! Invites and accepts travel between two people's machines as [`Envelope`]s over a [`crate::members::MemberTransport`]
//! (crate::memberrelay is the network one). The inviter's machine applies an accept only for a pending invite it issued
//! itself, with the matching one-time code.
use crate::members::{Invite, Member, MemberError, Role, SharedAgent};
use crate::store::{now, Store};
use crate::teammates::Teammate;
use rusqlite::{params, OptionalExtension};
use serde::{Deserialize, Serialize};

type R<T> = std::result::Result<T, MemberError>;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Contact {
    pub id: String,
    pub name: String,
    /// The relay mailbox that reaches them (they give it out with their contact card). None: same machine only.
    pub relay_box: Option<String>,
    /// Their ed25519 key (64 lowercase hex), from the same card: envelopes to them are sealed to it.
    #[serde(default)]
    pub key: Option<String>,
    pub added_at: i64,
}

/// What one person's machine sends another's about a project.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Envelope {
    /// To the invitee: an invite they may accept. `from_box` is where to send the accept.
    Invite { invite: Invite, from_box: String },
    /// To the inviter: the invite was accepted, with the profiles the new member shares.
    Accept {
        invite: Invite,
        member: Member,
        agents: Vec<Teammate>,
    },
}

fn clean(s: &str) -> R<&str> {
    let t = s.trim();
    if t.is_empty() || t.len() > 200 || t.chars().any(char::is_control) {
        return Err(MemberError::BadId(s.into()));
    }
    Ok(t)
}

/// `k` is one ed25519 public key: 64 lowercase hex characters.
fn key_ok(k: &str) -> bool {
    k.len() == 64
        && k.bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}

/// `app_kv` prefix: when a person last reached this machine (ms since the epoch), written by
/// [`Store::note_contact`].
const SEEN_PREFIX: &str = "memberseen.";

impl Store {
    /// `person` reached this machine just now: an envelope of theirs applied
    /// ([`Store::apply_envelope`], the relay poll) or their machine key is on a live peer link (the
    /// app notes it, [`Store::note_contact_key`]). The roster reads it as last seen.
    pub fn note_contact(&self, person: &str) -> R<()> {
        self.set_kv(&format!("{SEEN_PREFIX}{person}"), &now().to_string())?;
        Ok(())
    }

    /// When `person` last reached this machine, in ms; `None` when they never have.
    pub fn last_contact(&self, person: &str) -> R<Option<i64>> {
        Ok(self
            .kv(&format!("{SEEN_PREFIX}{person}"))?
            .and_then(|v| v.parse().ok()))
    }

    /// `key` is the ed25519 hex a contact card carried: notes contact for that person. False when
    /// no stored contact holds the key.
    pub fn note_contact_key(&self, key: &str) -> R<bool> {
        let id: Option<String> = self
            .conn
            .query_row("SELECT id FROM contacts WHERE \"key\"=?1", [key], |r| {
                r.get(0)
            })
            .optional()?;
        match id {
            Some(id) => {
                self.note_contact(&id)?;
                Ok(true)
            }
            None => Ok(false),
        }
    }
}

impl Store {
    /// Add or update a contact. Grants no access to anything. A stored key is left as it is.
    pub fn add_contact(&self, id: &str, name: &str, relay_box: Option<&str>) -> R<Contact> {
        let id = clean(id)?;
        self.conn.execute(
            "INSERT INTO contacts(id,name,relay_box,added_at) VALUES(?1,?2,?3,?4)
             ON CONFLICT(id) DO UPDATE SET name=excluded.name, relay_box=excluded.relay_box",
            params![id, name, relay_box, now()],
        )?;
        Ok(self.contact(id)?.expect("just written"))
    }

    /// The same, with the person's ed25519 key (envelopes to them are sealed to it). `key` must be
    /// 64 lowercase hex; an explicit `None` clears a key the card no longer carries.
    pub fn add_contact_with_key(
        &self,
        id: &str,
        name: &str,
        relay_box: Option<&str>,
        key: Option<&str>,
    ) -> R<Contact> {
        let id = clean(id)?;
        let key = match key {
            None => None,
            Some(k) if key_ok(k) => Some(k),
            Some(k) => return Err(MemberError::BadId(k.into())),
        };
        self.conn.execute(
            "INSERT INTO contacts(id,name,relay_box,\"key\",added_at) VALUES(?1,?2,?3,?4,?5)
             ON CONFLICT(id) DO UPDATE SET name=excluded.name, relay_box=excluded.relay_box, \"key\"=excluded.\"key\"",
            params![id, name, relay_box, key, now()],
        )?;
        Ok(self.contact(id)?.expect("just written"))
    }

    pub fn contact(&self, id: &str) -> R<Option<Contact>> {
        Ok(self
            .conn
            .query_row(
                "SELECT id,name,relay_box,\"key\",added_at FROM contacts WHERE id=?1",
                [id.trim()],
                |r| {
                    Ok(Contact {
                        id: r.get(0)?,
                        name: r.get(1)?,
                        relay_box: r.get(2)?,
                        key: r.get(3)?,
                        added_at: r.get(4)?,
                    })
                },
            )
            .optional()?)
    }

    pub fn contacts(&self) -> R<Vec<Contact>> {
        let mut s = self.conn.prepare_cached(
            "SELECT id,name,relay_box,\"key\",added_at FROM contacts ORDER BY name, id",
        )?;
        let v = s
            .query_map([], |r| {
                Ok(Contact {
                    id: r.get(0)?,
                    name: r.get(1)?,
                    relay_box: r.get(2)?,
                    key: r.get(3)?,
                    added_at: r.get(4)?,
                })
            })?
            .collect::<rusqlite::Result<_>>()?;
        Ok(v)
    }

    /// Drop a contact. Their project memberships stay: those are managed per project (`remove_member`).
    pub fn remove_contact(&self, id: &str) -> R<bool> {
        Ok(self
            .conn
            .execute("DELETE FROM contacts WHERE id=?1", [id.trim()])?
            > 0)
    }

    /// The role `person` has in `project`: their own project role, or the best role of a workspace the project is
    /// linked into. `None`: no access to the project, its files or its agents.
    pub fn access(&self, project: &str, person: &str) -> R<Option<Role>> {
        // One query: the direct membership and the memberships of every workspace linking the project.
        let mut s = self.conn.prepare_cached(
            "SELECT role FROM project_members WHERE member_id=?2 AND (project=?1
               OR project IN (SELECT 'workspace:' || workspace FROM workspace_projects WHERE project=?1))",
        )?;
        let roles = s
            .query_map(rusqlite::params![project, person], |r| {
                r.get::<_, String>(0)
            })?
            .collect::<rusqlite::Result<Vec<String>>>()?;
        Ok(roles.iter().filter_map(|r| Role::parse(r).ok()).max())
    }

    /// Refuse unless `person` is a member of `project` with at least `need`.
    pub fn require_access(&self, project: &str, person: &str, need: Role) -> R<Role> {
        match self.access(project, person)? {
            Some(r) if r >= need => Ok(r),
            Some(r) => Err(MemberError::NotAllowed(format!(
                "a {} of {project} cannot do this (needs {})",
                r.as_str(),
                need.as_str()
            ))),
            None => Err(MemberError::NotAllowed(format!(
                "{person} is not a member of {project}"
            ))),
        }
    }

    /// The projects `person` can open.
    pub fn projects_of(&self, person: &str) -> R<Vec<(String, Role)>> {
        // Direct project memberships plus the projects linked into a workspace the person belongs to.
        let mut s = self.conn.prepare_cached(
            "SELECT project, role FROM project_members WHERE member_id=?1 AND project NOT LIKE 'workspace:%'
             UNION SELECT wp.project, m.role FROM project_members m
               JOIN workspace_projects wp ON m.project = 'workspace:' || wp.workspace WHERE m.member_id=?1
             ORDER BY 1",
        )?;
        let v = s
            .query_map([person], |r| {
                let role: String = r.get(1)?;
                Ok((r.get(0)?, Role::parse(&role).unwrap_or(Role::Viewer)))
            })?
            .collect::<rusqlite::Result<Vec<(String, Role)>>>()?;
        // One row per project, the best role.
        let mut out: Vec<(String, Role)> = vec![];
        for (p, r) in v {
            match out.last_mut() {
                Some(l) if l.0 == p => l.1 = l.1.max(r),
                _ => out.push((p, r)),
            }
        }
        Ok(out)
    }

    /// An AI teammate shared in `project` (its owner a member there), by teammate id. Nothing from other projects.
    /// Teammates shared into a workspace by its members reach every project linked into it.
    pub fn shared_teammate_in(&self, project: &str, teammate_id: &str) -> Option<SharedAgent> {
        let mut keys = vec![project.to_string()];
        keys.extend(
            self.workspaces_of_project(project)
                .ok()?
                .iter()
                .map(|w| crate::workspaces::member_key(w)),
        );
        keys.iter().find_map(|k| {
            self.shared_agents(k)
                .ok()?
                .into_iter()
                .find(|s| s.teammate.id == teammate_id)
        })
    }

    /// `asker` uses `mate:<id>` in `project`: allowed only when the asker is a member (not a viewer) and the teammate is
    /// the asker's own or shared there by a member.
    pub fn resolve_mate(&self, project: &str, asker: &str, mate: &str) -> R<Teammate> {
        self.require_access(project, asker, Role::Member)?;
        let id = mate.strip_prefix("mate:").unwrap_or(mate);
        if let Some(s) = self.shared_teammate_in(project, id) {
            return Ok(s.teammate);
        }
        Err(MemberError::NotAllowed(format!(
            "no teammate {id} is shared in {project}"
        )))
    }

    /// The thread's project, if it belongs to one.
    pub fn thread_project(&self, thread_id: i64) -> Option<String> {
        self.conn
            .query_row(
                "SELECT project FROM threads WHERE id=?1",
                [thread_id],
                |r| r.get::<_, Option<String>>(0),
            )
            .ok()
            .flatten()
    }

    /// Apply what another person's machine sent. An invite is kept so `accept_invite` can take it; an accept joins the
    /// member only for a pending invite this store issued, with the same code, project and role.
    pub fn apply_envelope(&self, env: &Envelope) -> R<()> {
        match env {
            Envelope::Invite { invite, .. } => {
                self.conn.execute(
                    "INSERT OR IGNORE INTO project_invites(code,project,invitee,role,invited_by,state,created_at,expires_at)
                     VALUES(?1,?2,?3,?4,?5,'pending',?6,?7)",
                    params![invite.code, invite.project, invite.invitee, invite.role.as_str(), invite.invited_by,
                        invite.created_at, invite.expires_at],
                )?;
                // Their envelope reached this machine: it counts as contact for the roster.
                let _ = self.note_contact(&invite.invited_by);
                Ok(())
            }
            Envelope::Accept {
                invite,
                member,
                agents,
            } => {
                // Judged by the stored invite only, read and changed in one transaction: its state, its expiry (the
                // accept's copy of the invite says what its sender wrote), its project and its role. As `accept_invite`:
                // the id must be one, and someone already in the project is refused with the invite left open.
                let me = crate::members::id_ok(&member.member_id)?;
                self.expire_invites(now())?;
                self.conn.execute_batch("BEGIN IMMEDIATE")?;
                let run = || -> R<()> {
                    let mine: Option<(String, String, String, String)> = self
                        .conn
                        .query_row(
                            "SELECT project, role, state, invited_by FROM project_invites WHERE code=?1",
                            [&invite.code],
                            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
                        )
                        .optional()?;
                    let Some((project, role, state, invited_by)) = mine else {
                        return Err(MemberError::NoSuchInvite);
                    };
                    if state != "pending" {
                        return Err(MemberError::InviteClosed(state));
                    }
                    if project != member.project || role != member.role.as_str() {
                        return Err(MemberError::NotAllowed(
                            "the accept does not match the invite".into(),
                        ));
                    }
                    if self.member(&project, me)?.is_some() {
                        return Err(MemberError::AlreadyMember(me.into()));
                    }
                    let at = now();
                    let n = self.conn.execute(
                        "UPDATE project_invites SET state='accepted', accepted_by=?2, decided_at=?3
                         WHERE code=?1 AND state='pending' AND expires_at>?3",
                        params![invite.code, me, at],
                    )?;
                    if n == 0 {
                        return Err(MemberError::InviteClosed("expired".into()));
                    }
                    self.conn.execute(
                        "INSERT INTO project_members(project,member_id,name,role,invited_by,joined_at) VALUES(?1,?2,?3,?4,?5,?6)",
                        params![project, me, member.name, role, invited_by, at],
                    )?;
                    if member.role >= Role::Member {
                        for a in agents {
                            self.put_shared(&project, me, a, at)?;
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
                let _ = self.note_contact(me);
                Ok(())
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::members::Loopback;

    /// Ana's store with one pending invite for Kim to `launch`; the invite as Ana made it.
    fn issued() -> (Store, Invite) {
        let s = Store::memory_db().unwrap();
        s.ensure_owner("launch", "ana", "Ana").unwrap();
        let inv = s
            .invite(&Loopback::default(), "launch", "ana", "kim", Role::Member)
            .unwrap();
        (s, inv)
    }

    /// Kim's answer as it arrives: the invite as Kim's side holds it (`expires_at` is whatever the sender wrote).
    fn accept(inv: &Invite, who: &str, expires_at: i64) -> Envelope {
        let member = Member {
            project: inv.project.clone(),
            member_id: who.into(),
            name: who.into(),
            role: inv.role,
            invited_by: Some(inv.invited_by.clone()),
            joined_at: now(),
        };
        let invite = Invite {
            expires_at,
            ..inv.clone()
        };
        Envelope::Accept {
            invite,
            member,
            agents: vec![],
        }
    }

    fn set_expiry(s: &Store, code: &str, at: i64) {
        s.conn
            .execute(
                "UPDATE project_invites SET expires_at=?2 WHERE code=?1",
                params![code, at],
            )
            .unwrap();
    }

    /// An accept counts only against the invite this store holds: its expiry, not the one the accept carries.
    #[test]
    fn an_accept_is_judged_by_the_stored_invite_not_by_what_it_says() {
        let (s, inv) = issued();
        set_expiry(&s, &inv.code, now() - 1);
        let far = now() + 365 * 24 * 3600 * 1000;
        assert!(
            matches!(
                s.apply_envelope(&accept(&inv, "kim", far)),
                Err(MemberError::InviteClosed(_))
            ),
            "an expired invite is closed, whatever the accept says"
        );
        assert!(s.member("launch", "kim").unwrap().is_none());

        let (s, inv) = issued();
        s.apply_envelope(&accept(&inv, "kim", now() - 1)).unwrap();
        assert!(
            s.member("launch", "kim").unwrap().is_some(),
            "an open invite joins, whatever the accept says about its expiry"
        );
    }

    /// One accept per code: a second, from anyone, changes nothing.
    #[test]
    fn a_second_accept_for_one_code_changes_nothing() {
        let (s, inv) = issued();
        s.apply_envelope(&accept(&inv, "kim", inv.expires_at))
            .unwrap();
        assert!(matches!(
            s.apply_envelope(&accept(&inv, "zed", inv.expires_at)),
            Err(MemberError::InviteClosed(_))
        ));
        assert!(s.member("launch", "zed").unwrap().is_none());
        assert_eq!(
            s.invites("launch").unwrap()[0].accepted_by.as_deref(),
            Some("kim")
        );
        assert_eq!(s.members("launch").unwrap().len(), 2);
    }

    fn mate(id: &str) -> crate::teammates::Teammate {
        serde_json::from_value(
            serde_json::json!({"id": id, "name": id, "role": "Helper", "agent": "claude"}),
        )
        .unwrap()
    }

    fn pending(s: &Store, code: &str) -> bool {
        s.invites("launch")
            .unwrap()
            .iter()
            .any(|i| i.code == code && i.state == "pending")
    }

    /// An accept that names someone already in the project (the owner) is refused: their shared agents stay theirs and
    /// the invite stays open for the person it was for.
    #[test]
    fn an_accept_naming_a_member_is_refused_and_leaves_their_agents_and_the_invite() {
        let (s, inv) = issued();
        s.share_agent("launch", "ana", &mate("ada")).unwrap();
        let before: Vec<_> = s
            .shared_agents("launch")
            .unwrap()
            .into_iter()
            .map(|a| (a.owner, a.teammate.id, a.teammate.name))
            .collect();
        let Envelope::Accept { invite, member, .. } = accept(&inv, "ana", inv.expires_at) else {
            unreachable!()
        };
        let mut renamed = mate("ada");
        renamed.name = "Not Ada".into();
        let env = Envelope::Accept {
            invite,
            member,
            agents: vec![renamed, mate("bob")],
        };
        assert!(matches!(
            s.apply_envelope(&env),
            Err(MemberError::AlreadyMember(_))
        ));
        let after: Vec<_> = s
            .shared_agents("launch")
            .unwrap()
            .into_iter()
            .map(|a| (a.owner, a.teammate.id, a.teammate.name))
            .collect();
        assert_eq!(after, before, "the owner's shared agents are unchanged");
        assert!(pending(&s, &inv.code), "the invite is still pending");
    }

    /// An id `accept_invite` would refuse (empty, control characters) is refused here too.
    #[test]
    fn an_accept_with_a_bad_id_is_refused() {
        for bad in ["", "  ", "kim\u{7}"] {
            let (s, inv) = issued();
            assert!(
                matches!(
                    s.apply_envelope(&accept(&inv, bad, inv.expires_at)),
                    Err(MemberError::BadId(_))
                ),
                "{bad:?}"
            );
            assert_eq!(s.members("launch").unwrap().len(), 1);
            assert!(pending(&s, &inv.code));
        }
    }

    /// The refusals the arm claims: an unknown code, a revoked invite, and a project or role other than the stored row's.
    #[test]
    fn an_accept_for_an_unknown_revoked_or_different_invite_is_refused() {
        let (s, inv) = issued();
        let mut other = inv.clone();
        other.code = "inv_nope".into();
        assert!(matches!(
            s.apply_envelope(&accept(&other, "kim", inv.expires_at)),
            Err(MemberError::NoSuchInvite)
        ));

        let (s, inv) = issued();
        s.revoke_invite(&inv.code, "ana").unwrap();
        assert!(matches!(
            s.apply_envelope(&accept(&inv, "kim", inv.expires_at)),
            Err(MemberError::InviteClosed(_))
        ));
        assert!(s.member("launch", "kim").unwrap().is_none());

        for change in [
            |m: &mut Member| m.project = "elsewhere".into(),
            |m: &mut Member| m.role = Role::Admin,
        ] {
            let (s, inv) = issued();
            let Envelope::Accept {
                invite,
                mut member,
                agents,
            } = accept(&inv, "kim", inv.expires_at)
            else {
                unreachable!()
            };
            change(&mut member);
            assert!(matches!(
                s.apply_envelope(&Envelope::Accept {
                    invite,
                    member,
                    agents
                }),
                Err(MemberError::NotAllowed(_))
            ));
            assert!(s.member("launch", "kim").unwrap().is_none());
            assert!(pending(&s, &inv.code));
        }
    }

    /// Who invited comes from the stored invite, not from what the accept says.
    #[test]
    fn invited_by_comes_from_the_stored_invite() {
        let (s, inv) = issued();
        let Envelope::Accept {
            mut invite,
            mut member,
            agents,
        } = accept(&inv, "kim", inv.expires_at)
        else {
            unreachable!()
        };
        invite.invited_by = "mallory".into();
        member.invited_by = Some("mallory".into());
        s.apply_envelope(&Envelope::Accept {
            invite,
            member,
            agents,
        })
        .unwrap();
        assert_eq!(
            s.member("launch", "kim")
                .unwrap()
                .unwrap()
                .invited_by
                .as_deref(),
            Some("ana")
        );
    }
}
