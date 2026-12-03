//! Tauri commands for workspaces: a workspace holds many projects and git repos (many-to-many) and may reference
//! other workspaces. A workspace invite covers its linked projects and repos; a project invite covers that project.
use crate::{Api, R};
use sequence_core::members::{Invite, Member, MemberTransport, Role};
use sequence_core::workspace_policy::WorkspacePolicy;
use sequence_core::workspaces::{LinkKind, Workspace};
use sequence_core::Store;

fn coded(x: impl serde::Serialize + std::fmt::Display) -> String {
    crate::json_to_string(&x).unwrap_or_else(|_| x.to_string())
}

pub fn list_in(s: &Store, person: Option<&str>) -> R<Vec<Workspace>> {
    s.workspaces(person).map_err(coded)
}
pub fn teammates_in(s: &Store, workspace: &str, person: &str) -> R<Vec<Member>> {
    s.workspace_teammates(workspace, person).map_err(coded)
}
pub fn link_in(s: &Store, ws: &str, by: &str, kind: LinkKind, target: &str) -> R<Workspace> {
    s.workspace_link(ws, by, kind, target).map_err(coded)
}
pub fn unlink_in(s: &Store, ws: &str, by: &str, kind: &str, target: &str) -> R<bool> {
    let kind = LinkKind::parse(kind).map_err(coded)?;
    s.workspace_unlink(ws, by, kind, target).map_err(coded)
}
pub fn invite_in(
    s: &Store,
    t: &dyn MemberTransport,
    ws: &str,
    by: &str,
    invitee: &str,
    role: Option<&str>,
) -> R<Invite> {
    let role = Role::parse(role.unwrap_or("member")).map_err(coded)?;
    s.workspace_invite(t, ws, by, invitee, role).map_err(coded)
}

fn with<T>(app: &Api, f: impl FnOnce(&Store) -> R<T>) -> R<T> {
    f(&app.store.lock().unwrap())
}

impl Api {
    pub fn workspaces_list(&self, person: Option<String>) -> R<Vec<Workspace>> {
        with(self, |s| list_in(s, person.as_deref()))
    }
    pub fn workspace_teammates(&self, workspace: String, person: String) -> R<Vec<Member>> {
        with(self, |s| teammates_in(s, &workspace, &person))
    }
    pub fn workspaces_create(&self, name: String, by: String) -> R<Workspace> {
        with(self, |s| s.create_workspace(&name, &by).map_err(coded))
    }
    pub fn workspaces_rename(&self, workspace: String, by: String, name: String) -> R<Workspace> {
        with(self, |s| {
            s.rename_workspace(&workspace, &by, &name).map_err(coded)
        })
    }
    pub fn workspace_link_project(
        &self,
        workspace: String,
        by: String,
        project: String,
    ) -> R<Workspace> {
        with(self, |s| {
            link_in(s, &workspace, &by, LinkKind::Project, &project)
        })
    }
    pub fn workspace_link_repo(&self, workspace: String, by: String, repo: String) -> R<Workspace> {
        with(self, |s| link_in(s, &workspace, &by, LinkKind::Repo, &repo))
    }
    /// `kind` is "project", "repo" or "workspace".
    pub fn workspace_unlink(
        &self,
        workspace: String,
        by: String,
        kind: String,
        target: String,
    ) -> R<bool> {
        with(self, |s| unlink_in(s, &workspace, &by, &kind, &target))
    }
}

fn link_json(l: &sequence_core::members::InviteLink) -> serde_json::Value {
    let mut v = serde_json::to_value(l).unwrap_or_default();
    v["url"] = l.url().into();
    v
}
impl Api {
    pub fn workspace_links(&self, workspace: String) -> R<Vec<serde_json::Value>> {
        with(self, |s| {
            s.workspace_links(&workspace)
                .map(|v| v.iter().map(link_json).collect())
                .map_err(coded)
        })
    }
    /// Join a workspace with a link's code, opened or typed.
    pub fn workspace_join(
        &self,
        code: String,
        me: String,
        name: String,
    ) -> R<sequence_core::members::Member> {
        with(self, |s| s.workspace_join(&code, &me, &name).map_err(coded))
    }
    /// The workspace's Metrics rows for the last `window_secs` (docs/PRODUCT.md "Metrics"): spend,
    /// runs and their outcomes, held approvals and refusals, per member and per Pilot, for everyone
    /// `person` may see (the same rule as `Store::workspace_overview`). Pure read.
    pub fn workspace_metrics(
        &self,
        workspace: String,
        person: String,
        window_secs: i64,
    ) -> R<sequence_core::workspace_metrics::WorkspaceMetrics> {
        let ui = self.ui_store();
        let s = ui.lock().unwrap();
        s.workspace_metrics(&workspace, &person, window_secs)
            .map_err(coded)
    }
    /// The workspace's contract metrics for the last `window_secs` (docs/BENCH.md "Product metrics
    /// for teams"): cost per run, completion and time to first event over settled runs, for a
    /// member `person` (the same visibility rule as `Store::workspace_overview`). Pure read.
    pub fn workspace_contract_metrics(
        &self,
        workspace: String,
        person: String,
        window_secs: i64,
    ) -> R<sequence_core::workspace_metrics::ContractMetrics> {
        let ui = self.ui_store();
        let s = ui.lock().unwrap();
        s.workspace_contract_metrics(&workspace, &person, window_secs)
            .map_err(coded)
    }
}

impl Api {
    /// The workspace's admin policy: any member reads it (a viewer too); a stranger is refused.
    /// `None`: none was ever set, so nothing is restricted.
    pub fn workspace_policy_get(
        &self,
        workspace: String,
        person: String,
    ) -> R<Option<WorkspacePolicy>> {
        with(self, |s| {
            s.workspace_policy_for(&workspace, &person).map_err(coded)
        })
    }
    /// Set the workspace's admin policy: an admin or owner only; the stored record comes back.
    pub fn workspace_policy_set(
        &self,
        workspace: String,
        by: String,
        policy: WorkspacePolicy,
    ) -> R<WorkspacePolicy> {
        with(self, |s| {
            s.set_workspace_policy(&workspace, &by, &policy)
                .map_err(coded)
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use sequence_core::members::Loopback;

    /// The `pub fn`s in `src` that hand the one-machine loopback (`team::NET`) to the core, by name.
    fn loopback_users(src: &str) -> Vec<String> {
        let mut at = String::new();
        let mut out = vec![];
        for line in src.lines() {
            if let Some(rest) = line.trim_start().strip_prefix("pub fn ") {
                at = rest
                    .split(['(', '<'])
                    .next()
                    .unwrap_or_default()
                    .to_string();
            }
            if line.contains("&*") && line.contains("NET") && !line.trim_start().starts_with("//") {
                out.push(at.clone());
            }
        }
        out
    }

    /// An invite that stays on this computer reaches nobody, so no shell method may send one through the loopback; only
    /// an accept with no relay set takes it (`members_accept`). `workspace_invite` did, and nothing in the app called it.
    #[test]
    fn only_an_accept_takes_the_loopback() {
        assert_eq!(
            loopback_users("pub fn a(&self) {\n    f(&*NET, x)\n}\npub fn b() {}\n"),
            ["a"],
            "control: a planted user is found"
        );
        assert!(
            loopback_users("pub fn a(&self) {\n    // &*NET\n    f(t)\n}\n").is_empty(),
            "control: a comment is not a use"
        );
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
        let mut users = vec![];
        let mut stack = vec![dir];
        while let Some(d) = stack.pop() {
            for e in std::fs::read_dir(&d).unwrap().flatten() {
                let p = e.path();
                if p.is_dir() {
                    stack.push(p);
                } else if p.extension().is_some_and(|x| x == "rs") {
                    let src = std::fs::read_to_string(&p).unwrap();
                    // Product code only: a file's tests may build their own loopback.
                    let product = src
                        .split("#[cfg(test)]\nmod tests")
                        .next()
                        .unwrap_or_default();
                    users.extend(loopback_users(product));
                }
            }
        }
        users.sort();
        assert_eq!(users, ["members_accept"]);
    }

    #[test]
    fn workspace_commands_scope_access() {
        let d = std::env::temp_dir().join(format!("nova-wscmd-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        let s = Store::open(d.join("sequence.db")).unwrap();
        let net = Loopback::default();
        let ws = s.create_workspace("Acme", "rae").unwrap().id;
        link_in(&s, &ws, "rae", LinkKind::Project, "site").unwrap();
        link_in(&s, &ws, "rae", LinkKind::Repo, "/src/site").unwrap();
        let inv = invite_in(&s, &net, &ws, "rae", "kim", None).unwrap();
        s.accept_invite(&net, &inv.code, "kim", "Kim", &[]).unwrap();
        assert_eq!(list_in(&s, Some("kim")).unwrap().len(), 1);
        assert!(s.access("site", "kim").unwrap().is_some());
        assert!(unlink_in(&s, &ws, "rae", "project", "site").unwrap());
        assert!(s.access("site", "kim").unwrap().is_none());
        assert!(unlink_in(&s, &ws, "rae", "bogus", "x").is_err());
        assert!(invite_in(&s, &net, &ws, "kim", "lee", Some("member")).is_err());
    }
    #[test]
    fn workspace_teammates_scope_and_membership() {
        let d = std::env::temp_dir().join(format!("nova-wsroster-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        let s = Store::open(d.join("sequence.db")).unwrap();
        let net = Loopback::default();
        let first = s.create_workspace("First", "rae").unwrap().id;
        let other = s.create_workspace("Other", "rae").unwrap().id;
        let inv = invite_in(&s, &net, &first, "rae", "kim", None).unwrap();
        s.accept_invite(&net, &inv.code, "kim", "Kim", &[]).unwrap();
        s.ensure_owner("site", "rae", "Rae").unwrap();
        let inv = s.invite(&net, "site", "rae", "lee", Role::Member).unwrap();
        s.accept_invite(&net, &inv.code, "lee", "Lee", &[]).unwrap();
        link_in(&s, &first, "rae", LinkKind::Project, "site").unwrap();
        link_in(&s, &first, "rae", LinkKind::Workspace, &other).unwrap();
        assert_eq!(
            teammates_in(&s, &first, "rae")
                .unwrap()
                .iter()
                .map(|m| m.member_id.as_str())
                .collect::<Vec<_>>(),
            ["kim"]
        );
        assert!(teammates_in(&s, &other, "rae").unwrap().is_empty());
        let inv = invite_in(&s, &net, &other, "rae", "sam", None).unwrap();
        s.accept_invite(&net, &inv.code, "sam", "Sam", &[]).unwrap();
        assert_eq!(
            teammates_in(&s, &first, "kim")
                .unwrap()
                .iter()
                .map(|m| m.member_id.as_str())
                .collect::<Vec<_>>(),
            ["rae"]
        );
        assert!(teammates_in(&s, &first, "lee").is_err());
        assert_eq!(teammates_in(&s, &first, "rae").unwrap().len(), 1);
    }

    #[test]
    fn workspace_teammates_command_scopes_membership() {
        let d = std::env::temp_dir().join(format!("nova-wscommand-roster-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        let s = Store::open(d.join("sequence.db")).unwrap();
        let net = Loopback::default();
        let first = s.create_workspace("First", "rae").unwrap().id;
        let second = s.create_workspace("Second", "rae").unwrap().id;
        let inv = invite_in(&s, &net, &first, "rae", "kim", None).unwrap();
        s.accept_invite(&net, &inv.code, "kim", "Kim", &[]).unwrap();
        s.ensure_owner("site", "rae", "Rae").unwrap();
        let inv = s.invite(&net, "site", "rae", "lee", Role::Member).unwrap();
        s.accept_invite(&net, &inv.code, "lee", "Lee", &[]).unwrap();
        link_in(&s, &first, "rae", LinkKind::Project, "site").unwrap();
        assert_eq!(teammates_in(&s, &first, "rae").unwrap()[0].member_id, "kim");
        assert!(teammates_in(&s, &second, "rae").unwrap().is_empty());
        assert_eq!(teammates_in(&s, &first, "kim").unwrap()[0].member_id, "rae");
        assert_eq!(teammates_in(&s, &first, "rae").unwrap().len(), 1);
        assert!(teammates_in(&s, &first, "stranger").is_err());
        assert!(s.access("site", "lee").unwrap().is_some());
        assert!(teammates_in(&s, &first, "lee").is_err());
    }
}
