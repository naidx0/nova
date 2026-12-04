//! A workspace's admin policy (the product contract's Permissions row, lane p7): one record the
//! workspace's admins set, which every run in that workspace is capped by. The record holds the
//! highest permission mode a run may reach and the allow lists for agents, plugins and connectors;
//! `None` in a list means no restriction of that kind, and no record at all restricts nothing.
//!
//! Enforcement lives in the approval hub ([`crate::approval::ApprovalHub::set_run_workspace_policy`]):
//! the record is pinned to the run and caps it at `highest_mode` like a setup's ceiling, a connector
//! or plugin call outside its list is refused with a reason naming the policy, and computer use under
//! a policy still asks in every mode. An agent outside `allowed_agents` is refused before a turn
//! starts by the run path's check ([`WorkspacePolicy::agent_denial`]), and a viewer never starts a
//! run ([`crate::members::Role::may_run`]).
use crate::approval::Mode;
use crate::members::{MemberError, Role};
use crate::store::{now, Store};
use crate::workspaces::member_key;
use rusqlite::OptionalExtension;
use serde::{Deserialize, Serialize};
use serde_json::Value;

type R<T> = std::result::Result<T, MemberError>;

/// The policy one workspace's admins set (the `workspace_policies` table: one JSON row per workspace).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct WorkspacePolicy {
    /// The highest mode a run in the workspace may reach: a person's Skip under an Ask ceiling still asks.
    pub highest_mode: Mode,
    /// The agents that may start a turn here, by name; `None`: any agent.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub allowed_agents: Option<Vec<String>>,
    /// The plugins whose tools may run, by plugin id; `None`: any plugin.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub allowed_plugins: Option<Vec<String>>,
    /// The connectors whose tools may run, by connector id; `None`: any connector.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub allowed_connectors: Option<Vec<String>>,
}

impl Default for WorkspacePolicy {
    /// No restriction: a record that caps nothing reads the same as no record.
    fn default() -> Self {
        WorkspacePolicy {
            highest_mode: Mode::Skip,
            allowed_agents: None,
            allowed_plugins: None,
            allowed_connectors: None,
        }
    }
}

/// `name` is on `list`, letter case and padding ignored.
fn listed(list: &[String], name: &str) -> bool {
    let name = name.trim();
    list.iter().any(|n| n.trim().eq_ignore_ascii_case(name))
}

impl WorkspacePolicy {
    /// The narrowest policy, which a policy that cannot be read holds its runs to: Ask at most, and no agent, plugin or
    /// connector listed, so nothing runs that an admin could have barred.
    pub fn closed() -> Self {
        WorkspacePolicy {
            highest_mode: Mode::Ask,
            allowed_agents: Some(vec![]),
            allowed_plugins: Some(vec![]),
            allowed_connectors: Some(vec![]),
        }
    }

    /// What a run held by both `self` and `other` is held to: the lower highest mode, and on each list only the names
    /// both allow (no list on one side: the other's).
    pub fn and(&self, other: &WorkspacePolicy) -> WorkspacePolicy {
        let both = |a: &Option<Vec<String>>, b: &Option<Vec<String>>| match (a, b) {
            (Some(a), Some(b)) => Some(a.iter().filter(|n| listed(b, n)).cloned().collect()),
            (a, b) => a.clone().or_else(|| b.clone()),
        };
        WorkspacePolicy {
            highest_mode: crate::profiles::effective_mode(
                self.highest_mode,
                Some(other.highest_mode),
            ),
            allowed_agents: both(&self.allowed_agents, &other.allowed_agents),
            allowed_plugins: both(&self.allowed_plugins, &other.allowed_plugins),
            allowed_connectors: both(&self.allowed_connectors, &other.allowed_connectors),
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

    /// Why a connector call is refused: the connector outside `allowed_connectors`, or the plugin it
    /// came from (the `plugin` field [`crate::connectors::stamp_scope`] stamps from the stored row)
    /// outside `allowed_plugins`. Both apply to a plugin's connector: an id either list misses refuses.
    pub fn connector_denial(&self, connector: &str, plugin: Option<&str>) -> Option<String> {
        if let Some(list) = &self.allowed_connectors {
            if !listed(list, connector) {
                return Some(crate::refusal::Refusal::connector(connector).message());
            }
        }
        if let (Some(list), Some(plugin)) = (&self.allowed_plugins, plugin) {
            if !listed(list, plugin) {
                return Some(crate::refusal::Refusal::plugin(plugin).message());
            }
        }
        None
    }

    /// The refusal of a tool call judged for a run under this policy: a connector's call only (the
    /// approval tool the wrapper and the bridge ask with, [`crate::connectors::APPROVAL_TOOL`]).
    pub fn tool_denial(&self, tool: &str, input: &Value) -> Option<String> {
        if tool != crate::connectors::APPROVAL_TOOL {
            return None;
        }
        let connector = input
            .get("connector")
            .and_then(Value::as_str)
            .unwrap_or_default();
        let plugin = input.get("plugin").and_then(Value::as_str);
        self.connector_denial(connector, plugin)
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
    use crate::approval::{ApprovalHub, Decision};
    use crate::connectors::{approval_input, stamp_scope, Connector};
    use serde_json::json;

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

    fn policy(mode: Mode) -> WorkspacePolicy {
        WorkspacePolicy {
            highest_mode: mode,
            ..Default::default()
        }
    }

    fn conn(id: &str) -> Value {
        // A read-scope call, as `stamp_scope` writes it: an unstamped one reads as a send and asks.
        let mut v = approval_input(id, "A connector", "a_tool", &json!({}));
        v["scope"] = "read".into();
        v
    }

    /// The stamped approval input of a connector that came from plugin `plugin`.
    fn plugin_conn(id: &str, plugin: &str) -> Value {
        let c: Connector = serde_json::from_value(json!({
            "id": id, "name": "A connector", "server": "seqc_a", "kind": "stdio",
            "command": "a", "created_at": 0, "plugin": {"id": plugin}
        }))
        .unwrap();
        stamp_scope(&conn(id), Some(&c))
    }

    #[test]
    fn viewer_member_admin_access_to_the_policy() {
        let (s, ws) = workspace();
        let p = policy(Mode::Ask);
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

    #[tokio::test]
    async fn a_member_set_to_skip_under_an_ask_ceiling_still_gets_asked() {
        let (hub, mut asks) = ApprovalHub::new(Mode::Skip);
        hub.set_run_mode("r", Mode::Skip);
        hub.set_run_workspace_policy("r", &policy(Mode::Ask));
        assert_eq!(hub.run_mode("r"), Mode::Ask, "the ceiling caps the mode");
        let h = hub.clone();
        let asked = tokio::spawn(async move {
            h.request("r", "Bash", json!({ "command": "make deploy" }))
                .await
        });
        let q = tokio::time::timeout(std::time::Duration::from_secs(5), asks.recv())
            .await
            .expect("a Skip run under an Ask ceiling still asks")
            .unwrap();
        assert!(hub.respond(&q.id, Decision::Deny));
        assert_eq!(asked.await.unwrap(), Decision::Deny);
    }

    #[tokio::test]
    async fn a_connector_outside_the_allow_list_is_refused_with_the_policy_named() {
        let (hub, _asks) = ApprovalHub::new(Mode::Skip);
        hub.set_run_mode("r", Mode::Skip);
        let mut p = policy(Mode::Skip);
        p.allowed_connectors = Some(vec!["c-github".into()]);
        p.allowed_plugins = Some(vec!["ok-plugin".into()]);
        hub.set_run_workspace_policy("r", &p);
        for (input, what) in [
            (conn("c-slack"), "connector c-slack"),
            (
                plugin_conn("c-github", "slack-plugin"),
                "plugin slack-plugin",
            ),
        ] {
            let (d, why) = hub
                .request_why_text("r", crate::connectors::APPROVAL_TOOL, input)
                .await;
            assert_eq!(d, Decision::Deny, "{what}");
            let why = why.expect("a refusal says why");
            assert!(
                why.contains("workspace policy") && why.contains(what.split(' ').next().unwrap()),
                "{why} names the policy and {what}"
            );
        }
        // The listed connector and the listed plugin run.
        let p2 = WorkspacePolicy {
            allowed_connectors: Some(vec!["c-github".into()]),
            allowed_plugins: Some(vec!["ok-plugin".into()]),
            ..policy(Mode::Skip)
        };
        hub.set_run_workspace_policy("r", &p2);
        let (d, _) = hub
            .request_why_text("r", crate::connectors::APPROVAL_TOOL, conn("c-github"))
            .await;
        assert_eq!(d, Decision::Allow);
    }

    /// A side thread judged like its lead (`inherit_run`) keeps the lead's workspace policy: a
    /// connector the workspace does not list is refused for the child as it is for the lead, and
    /// the listed one runs. A lead with no policy hands none down.
    #[tokio::test]
    async fn a_child_run_keeps_its_leads_workspace_policy() {
        let (hub, _asks) = ApprovalHub::new(Mode::Skip);
        hub.set_run_mode("lead", Mode::Skip);
        let mut p = policy(Mode::Skip);
        p.allowed_connectors = Some(vec!["c-github".into()]);
        hub.set_run_workspace_policy("lead", &p);
        hub.inherit_run("lead", "child");
        let (d, why) = hub
            .request_why_text("child", crate::connectors::APPROVAL_TOOL, conn("c-slack"))
            .await;
        assert_eq!(d, Decision::Deny, "the child is under the same list");
        assert!(
            why.as_deref()
                .is_some_and(|w| w.contains("workspace policy")),
            "{why:?} names the policy"
        );
        let (d, _) = hub
            .request_why_text("child", crate::connectors::APPROVAL_TOOL, conn("c-github"))
            .await;
        assert_eq!(d, Decision::Allow, "the listed connector runs");
        hub.set_run_mode("free", Mode::Skip);
        hub.inherit_run("free", "free-child");
        let (d, why) = hub
            .request_why_text(
                "free-child",
                crate::connectors::APPROVAL_TOOL,
                conn("c-slack"),
            )
            .await;
        assert_eq!((d, why), (Decision::Allow, None), "no policy, no list");
    }

    #[test]
    fn an_agent_outside_the_allow_list_is_rejected_by_the_check() {
        let p = WorkspacePolicy {
            allowed_agents: Some(vec!["claude".into()]),
            ..Default::default()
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
        assert!(WorkspacePolicy::default()
            .tool_denial(crate::connectors::APPROVAL_TOOL, &conn("c-x"))
            .is_none());
    }

    #[tokio::test]
    async fn computer_use_still_asks_under_skip() {
        let (hub, mut asks) = ApprovalHub::new(Mode::Skip);
        hub.set_run_mode("r", Mode::Skip);
        hub.set_run_workspace_policy("r", &policy(Mode::Skip));
        let h = hub.clone();
        let asked = tokio::spawn(async move {
            h.request(
                "r",
                "computer",
                json!({ "action": "click", "target": { "exe": "a.exe" } }),
            )
            .await
        });
        let q = tokio::time::timeout(std::time::Duration::from_secs(5), asks.recv())
            .await
            .expect("a run under a workspace policy asks before computer use")
            .unwrap();
        assert!(hub.respond(&q.id, Decision::Deny));
        assert_eq!(asked.await.unwrap(), Decision::Deny);
    }
}
