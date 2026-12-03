//! The read model behind a team's admin page (plugins plan P4): who is in a workspace, their roles, and the AI teammates
//! each of them shares across the projects linked into it. Pure over [`Store`]: every fact is a row the machine already
//! holds (`workspace_members`, `shared_agents`), so the page opens with no network. Spend per member is not here: usage is
//! recorded per machine and a member's numbers would have to come from their own machine (a later slice).
use crate::members::{MemberError, Role};
use crate::store::{now, Store};
use crate::workspaces::{member_key, Workspace};
use serde::Serialize;
use std::collections::BTreeMap;

type R<T> = std::result::Result<T, MemberError>;

/// One AI teammate a member shares into the workspace, and the linked projects it is shared in.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct SharedAgentRow {
    pub id: String,
    pub name: String,
    /// The agent it runs on (claude, codex, ...).
    pub agent: String,
    pub projects: Vec<String>,
}

/// A member counts as online while the last contact is inside this many seconds: an envelope of
/// theirs applied at relay poll, or their machine key on a live peer link (`Store::note_contact`).
pub const ONLINE_SECS: u64 = 300;

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct MemberRow {
    pub member_id: String,
    pub name: String,
    pub role: Role,
    pub joined_at: i64,
    /// Their machine reached this one inside [`ONLINE_SECS`].
    pub online: bool,
    /// Seconds since this machine last heard from them; `None` when it never has.
    pub last_seen_secs: Option<u64>,
    pub agents: Vec<SharedAgentRow>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct WorkspaceOverview {
    pub workspace: Workspace,
    /// What the asking person is in this workspace.
    pub my_role: Role,
    /// Whether they may invite and remove members (Admin and above).
    pub can_admin: bool,
    /// Highest role first, then by name.
    pub members: Vec<MemberRow>,
    pub project_count: usize,
    pub repo_count: usize,
    pub agent_count: usize,
}

impl Store {
    /// The workspace's roster with each member's shared AI teammates. Any member (a viewer too) may read it; a person
    /// outside the workspace is refused. An agent shared by someone who is a member of a linked project but not of the
    /// workspace is not listed: the roster is the workspace's own.
    pub fn workspace_overview(&self, ws: &str, person: &str) -> R<WorkspaceOverview> {
        let my_role = self.require_access(&member_key(ws), person, Role::Viewer)?;
        let workspace = self
            .workspace(ws)?
            .ok_or_else(|| MemberError::NotAllowed(format!("no workspace {ws}")))?;
        let mut shared: BTreeMap<String, BTreeMap<String, SharedAgentRow>> = BTreeMap::new();
        for project in &workspace.projects {
            for s in self.shared_agents(project)? {
                let row = shared
                    .entry(s.owner.clone())
                    .or_default()
                    .entry(s.teammate.id.clone())
                    .or_insert_with(|| SharedAgentRow {
                        id: s.teammate.id.clone(),
                        name: s.teammate.name.clone(),
                        agent: s.teammate.agent.clone(),
                        projects: vec![],
                    });
                row.projects.push(project.clone());
            }
        }
        let mut members: Vec<MemberRow> = self
            .workspace_members(ws)?
            .into_iter()
            .map(|m| {
                let last_seen_secs = self
                    .last_contact(&m.member_id)?
                    .map(|at| now().saturating_sub(at) as u64 / 1000);
                Ok(MemberRow {
                    online: last_seen_secs.is_some_and(|s| s <= ONLINE_SECS),
                    last_seen_secs,
                    agents: shared
                        .remove(&m.member_id)
                        .map(|a| a.into_values().collect())
                        .unwrap_or_default(),
                    member_id: m.member_id,
                    name: m.name,
                    role: m.role,
                    joined_at: m.joined_at,
                })
            })
            .collect::<R<Vec<_>>>()?;
        crate::sort::by(&mut members, &|a, b| {
            b.role.cmp(&a.role).then_with(|| a.name.cmp(&b.name))
        });
        let agent_count = members.iter().map(|m| m.agents.len()).sum();
        Ok(WorkspaceOverview {
            my_role,
            can_admin: my_role >= Role::Admin,
            project_count: workspace.projects.len(),
            repo_count: workspace.repos.len(),
            members,
            workspace,
            agent_count,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::teammates::Teammate;
    use crate::workspaces::LinkKind;
    use serde_json::json;

    fn mate(id: &str, name: &str, agent: &str) -> Teammate {
        serde_json::from_value(json!({"id": id, "name": name, "agent": agent})).unwrap()
    }

    /// A workspace with Ana (owner) and Ben (member) and Cy (viewer), one linked project, Ben's and Ana's agents shared.
    fn team() -> (Store, String) {
        let s = Store::memory_db().unwrap();
        let net = crate::members::Loopback::default();
        let ws = s.create_workspace("Team", "ana").unwrap().id;
        for (who, name, role) in [("ben", "Ben", Role::Member), ("cy", "Cy", Role::Viewer)] {
            let inv = s.workspace_invite(&net, &ws, "ana", who, role).unwrap();
            s.accept_invite(&net, &inv.code, who, name, &[]).unwrap();
        }
        s.workspace_link(&ws, "ana", LinkKind::Project, "/p")
            .unwrap();
        s.workspace_link(&ws, "ana", LinkKind::Project, "/q")
            .unwrap();
        for project in ["/p", "/q"] {
            s.ensure_owner(project, "ana", "Ana").unwrap();
        }
        let inv = s.invite(&net, "/p", "ana", "ben", Role::Member).unwrap();
        s.accept_invite(&net, &inv.code, "ben", "Ben", &[]).unwrap();
        s.share_agent("/p", "ana", &mate("rex", "Rex", "claude"))
            .unwrap();
        s.share_agent("/q", "ana", &mate("rex", "Rex", "claude"))
            .unwrap();
        s.share_agent("/p", "ben", &mate("zed", "Zed", "codex"))
            .unwrap();
        (s, ws)
    }

    #[test]
    fn the_roster_lists_roles_high_first_with_each_members_shared_agents() {
        let (s, ws) = team();
        let o = s.workspace_overview(&ws, "cy").unwrap();
        let who: Vec<_> = o
            .members
            .iter()
            .map(|m| (m.name.as_str(), m.role))
            .collect();
        assert_eq!(
            who,
            [
                ("ana", Role::Owner),
                ("Ben", Role::Member),
                ("Cy", Role::Viewer)
            ]
        );
        let ana = &o.members[0];
        assert_eq!(
            ana.agents.len(),
            1,
            "one teammate shared into two projects is one row"
        );
        assert_eq!(ana.agents[0].projects, ["/p", "/q"]);
        assert_eq!(o.members[1].agents[0].agent, "codex");
        assert!(o.members[2].agents.is_empty());
        assert_eq!((o.project_count, o.repo_count, o.agent_count), (2, 0, 2));
    }

    #[test]
    fn can_admin_follows_the_asking_persons_role() {
        let (s, ws) = team();
        assert!(s.workspace_overview(&ws, "ana").unwrap().can_admin);
        for who in ["ben", "cy"] {
            let o = s.workspace_overview(&ws, who).unwrap();
            assert!(!o.can_admin, "{who}");
        }
        assert_eq!(
            s.workspace_overview(&ws, "cy").unwrap().my_role,
            Role::Viewer
        );
    }

    #[test]
    fn a_person_outside_the_workspace_and_a_missing_workspace_are_refused() {
        let (s, ws) = team();
        assert!(s.workspace_overview(&ws, "stranger").is_err());
        assert!(s.workspace_overview("nope", "ana").is_err());
    }

    #[test]
    fn online_flips_after_recent_contact_and_last_seen_is_none_before_any() {
        let (s, ws) = team();
        let o = s.workspace_overview(&ws, "ana").unwrap();
        assert!(
            o.members
                .iter()
                .all(|m| !m.online && m.last_seen_secs.is_none()),
            "before any contact every row is offline with no last seen"
        );
        // What `relay_poll` runs when an envelope arrives: an applied invite from Ben's machine is contact.
        s.apply_envelope(&crate::people::Envelope::Invite {
            invite: crate::members::Invite {
                code: "inv_ben".into(),
                project: "/p".into(),
                invitee: "ana".into(),
                role: Role::Member,
                invited_by: "ben".into(),
                state: "pending".into(),
                created_at: 1,
                expires_at: i64::MAX,
                accepted_by: None,
            },
            from_box: "box_ben".into(),
        })
        .unwrap();
        let o = s.workspace_overview(&ws, "ana").unwrap();
        let ben = o.members.iter().find(|m| m.member_id == "ben").unwrap();
        assert!(ben.online, "{ben:?}");
        assert!(matches!(ben.last_seen_secs, Some(s) if s <= 5), "{ben:?}");
        for m in o.members.iter().filter(|m| m.member_id != "ben") {
            assert!(!m.online && m.last_seen_secs.is_none(), "{m:?}");
        }
    }

    #[test]
    fn an_agent_shared_by_someone_outside_the_workspace_is_not_listed() {
        let (s, ws) = team();
        let net = crate::members::Loopback::default();
        let inv = s.invite(&net, "/q", "ana", "dan", Role::Member).unwrap();
        s.accept_invite(&net, &inv.code, "dan", "Dan", &[]).unwrap();
        s.share_agent("/q", "dan", &mate("juno", "Juno", "gemini"))
            .unwrap();
        let o = s.workspace_overview(&ws, "ana").unwrap();
        assert_eq!(o.agent_count, 2);
        assert!(o.members.iter().all(|m| m.member_id != "dan"));
    }
}
