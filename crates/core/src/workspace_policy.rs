//! A workspace's admin policy (the product contract's Permissions row, lane p7): one record the
//! workspace's admins set. The record holds the allow list for agents; `None` means any agent, and
//! no record at all restricts nothing. Permissions are each agent's own, never Nova's (full auto):
//! a record stored with the old `highest_mode` cap or the old `allowed_plugins` or
//! `allowed_connectors` lists still reads, and they are dropped.
//!
//! The approval hub pins the record to the run ([`crate::approval::ApprovalHub::set_run_workspace_policy`]),
//! and a child run keeps it. An agent outside `allowed_agents` is refused before a turn starts by the
//! run path's check ([`WorkspacePolicy::agent_denial`]), and a viewer never starts a run
//! ([`crate::members::Role::may_run`]).
use crate::members::{MemberError, Role};
use crate::store::{now, Store};
use crate::workspaces::member_key;
use rusqlite::OptionalExtension;
use serde::{Deserialize, Serialize};

type R<T> = std::result::Result<T, MemberError>;

/// The policy one workspace's admins set (the `workspace_policies` table: one JSON row per workspace).
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct WorkspacePolicy {
    /// The agents that may start a turn here, by name; `None`: any agent.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub allowed_agents: Option<Vec<String>>,
}

/// `name` is on `list`, letter case and padding ignored.
fn listed(list: &[String], name: &str) -> bool {
    let name = name.trim();
    list.iter().any(|n| n.trim().eq_ignore_ascii_case(name))
}

impl WorkspacePolicy {
    /// The narrowest policy, which a policy that cannot be read holds its runs to: no agent listed, so nothing runs
    /// that an admin could have barred.
    pub fn closed() -> Self {
        WorkspacePolicy {
            allowed_agents: Some(vec![]),
        }
    }

    /// What a run held by both `self` and `other` is held to: only the agents both allow (no list on one side: the
    /// other's).
    pub fn and(&self, other: &WorkspacePolicy) -> WorkspacePolicy {
        let both = |a: &Option<Vec<String>>, b: &Option<Vec<String>>| match (a, b) {
            (Some(a), Some(b)) => Some(a.iter().filter(|n| listed(b, n)).cloned().collect()),
            (a, b) => a.clone().or_else(|| b.clone()),
        };
        WorkspacePolicy {
            allowed_agents: both(&self.allowed_agents, &other.allowed_agents),
        }
    }

    /// Why the agent `agent` may not start a turn in this workspace, else `None` when it may (the
    /// check the live path calls before a turn starts).
    pub fn agent_denial(&self, agent: &str) -> Option<String> {
        let list = self.allowed_agents.as_ref()?;
        if listed(list, agent) {
            return None;
        }
        Some(crate::refusal::Refusal::agent(agent).message())
    }
}

impl Store {
    /// The workspace's policy; `None` when its admins never set one. Ungated: the run path reads it
    /// for itself; a person reads through [`workspace_policy_for`](Self::workspace_policy_for).
    pub fn workspace_policy(&self, ws: &str) -> R<Option<WorkspacePolicy>> {
        let row: Option<String> = self
            .conn
            .query_row(
                "SELECT policy FROM workspace_policies WHERE workspace=?1",
                [ws.trim()],
                |r| r.get(0),
            )
            .optional()?;
        row.map(|p| crate::json_from_str(&p).map_err(|e| MemberError::Store(e.to_string())))
            .transpose()
    }

    /// The same for a person: any member of the workspace may read it (a viewer too); a stranger is refused.
    pub fn workspace_policy_for(&self, ws: &str, person: &str) -> R<Option<WorkspacePolicy>> {
        self.require_access(&member_key(ws), person, Role::Viewer)?;
        self.workspace_policy(ws)
    }

    /// Set the workspace's policy: an admin or owner only. The stored record comes back.
    pub fn set_workspace_policy(
        &self,
        ws: &str,
        by: &str,
        policy: &WorkspacePolicy,
    ) -> R<WorkspacePolicy> {
        self.require_access(&member_key(ws), by, Role::Admin)?;
        let json = crate::json_to_string(policy).map_err(|e| MemberError::Store(e.to_string()))?;
        self.conn.execute(
            "INSERT INTO workspace_policies(workspace,policy,updated_at) VALUES(?1,?2,?3)
             ON CONFLICT(workspace) DO UPDATE SET policy=excluded.policy, updated_at=excluded.updated_at",
            rusqlite::params![ws.trim(), json, now()],
        )?;
        Ok(self.workspace_policy(ws)?.expect("just written"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::approval::{ApprovalHub, Decision, Mode};
    use crate::connectors::approval_input;
    use serde_json::{json, Value};

    /// A workspace owned by Ana with Ben (member), Cy (viewer) and Dan (admin).
    fn workspace() -> (Store, String) {
        let s = Store::memory_db().unwrap();
        let ws = s.create_workspace("Team", "ana").unwrap().id;
        for (who, name, role) in [
            ("ben", "Ben", Role::Member),
            ("cy", "Cy", Role::Viewer),
            ("dan", "Dan", Role::Admin),
        ] {
            let net = crate::members::Loopback::default();
            let inv = s.workspace_invite(&net, &ws, "ana", who, role).unwrap();
            s.accept_invite(&net, &inv.code, who, name, &[]).unwrap();
        }
        (s, ws)
    }

    fn conn(id: &str) -> Value {
        // A read-scope call, as `stamp_scope` writes it: an unstamped one reads as a send and asks.
        let mut v = approval_input(id, "A connector", "a_tool", &json!({}));
        v["scope"] = "read".into();
        v
    }

    #[test]
    fn viewer_member_admin_access_to_the_policy() {
        let (s, ws) = workspace();
        let p = WorkspacePolicy {
            allowed_agents: Some(vec!["claude".into()]),
        };
        s.set_workspace_policy(&ws, "ana", &p).unwrap();
        for who in ["ana", "ben", "cy", "dan"] {
            assert_eq!(
                s.workspace_policy_for(&ws, who).unwrap(),
                Some(p.clone()),
                "{who} reads it"
            );
        }
        assert!(
            s.workspace_policy_for(&ws, "ghost").is_err(),
            "a stranger reads nothing"
        );
        for who in ["ben", "cy"] {
            assert!(
                s.set_workspace_policy(&ws, who, &p).is_err(),
                "{who} cannot write it"
            );
        }
        assert!(
            s.set_workspace_policy(&ws, "dan", &p).is_ok(),
            "an admin can"
        );
        // A viewer never starts a run; every other role may.
        assert!(!Role::Viewer.may_run());
        for r in [Role::Member, Role::Admin, Role::Owner] {
            assert!(r.may_run(), "{r:?}");
        }
    }

    #[test]
    fn an_agent_outside_the_allow_list_is_rejected_by_the_check() {
        let p = WorkspacePolicy {
            allowed_agents: Some(vec!["claude".into()]),
        };
        let no = p.agent_denial("codex").expect("codex is refused");
        assert!(
            no.contains("codex") && no.contains("policy"),
            "{no} names the policy and the agent"
        );
        assert!(p.agent_denial("claude").is_none());
        assert!(p.agent_denial("CLAUDE").is_none(), "names match by letter");
        assert!(WorkspacePolicy::default().agent_denial("codex").is_none());
    }

    #[tokio::test]
    async fn no_policy_changes_nothing() {
        let (hub, _asks) = ApprovalHub::new(Mode::Skip);
        hub.set_run_mode("r", Mode::Skip);
        assert_eq!(
            hub.request("r", "Bash", json!({ "command": "make deploy" }))
                .await,
            Decision::Allow
        );
        let (d, why) = hub
            .request_why_text("r", crate::connectors::APPROVAL_TOOL, conn("c-any"))
            .await;
        assert_eq!((d, why), (Decision::Allow, None));
        // Computer use under the person's own Skip stays as it was: allowed, no card.
        assert_eq!(
            hub.request(
                "r",
                "computer",
                json!({ "action": "click", "target": { "exe": "a.exe" } })
            )
            .await,
            Decision::Allow
        );
        let (s, ws) = workspace();
        assert_eq!(s.workspace_policy(&ws).unwrap(), None);
        assert_eq!(s.workspace_policy_for(&ws, "cy").unwrap(), None);
        assert!(WorkspacePolicy::default().agent_denial("x").is_none());
    }

    /// A record an admin stored with the old mode cap and plugin and connector lists still reads: the agents stay, the
    /// cap and the tool lists are gone, and writing it back keeps no trace of them. Contract change (full auto 2e): the
    /// `highest_mode` cap is dropped with the tool lists, since a run of the person's own never asks.
    #[test]
    fn a_stored_record_with_the_old_tool_lists_still_reads() {
        let (s, ws) = workspace();
        s.conn
            .execute(
                "INSERT INTO workspace_policies(workspace,policy,updated_at) VALUES(?1,?2,0)",
                rusqlite::params![
                    ws,
                    r#"{"highest_mode":"ask","allowed_agents":["claude"],"allowed_plugins":["p-slack"],"allowed_connectors":["c-github"]}"#
                ],
            )
            .unwrap();
        let p = s
            .workspace_policy(&ws)
            .unwrap()
            .expect("the old record reads");
        assert_eq!(
            p,
            WorkspacePolicy {
                allowed_agents: Some(vec!["claude".into()]),
            }
        );
        let back = crate::json_to_string(&s.set_workspace_policy(&ws, "ana", &p).unwrap()).unwrap();
        assert!(
            !back.contains("allowed_connectors")
                && !back.contains("allowed_plugins")
                && !back.contains("highest_mode"),
            "{back}"
        );
    }
}
