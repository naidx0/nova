//! A thread's workspace as a run start reads it: the admins' allow list for agents ([`WorkspacePolicy`]), asked before
//! a turn starts ([`agent_barred`]). Full auto: a workspace sets no mode and no Ask or Allow rules of its own, and its
//! policy is not pinned to the run, since the approval hub reads none of it. A workspace's settings document an older
//! build wrote with `permission` or `rules` still reads, and they change nothing.
use crate::store::Store;
use crate::workspace_policy::WorkspacePolicy;

/// What a start says when a thread's workspace or its admins' policy cannot be read: nothing starts there.
pub const UNREADABLE: &str = "This chat's workspace could not be read, so nothing started. Someone who manages the workspace can set its limits again in Settings, Workspaces.";

/// Thread `thread_id`'s admins' policy, the one read every run start makes: `Ok(None)` for a thread in no workspace or
/// one whose admins set none, `Err` when the workspace or its policy cannot be read.
fn read(store: &Store, thread_id: i64) -> Result<Option<WorkspacePolicy>, ()> {
    let Some(ws) = store.thread_workspace(thread_id).map_err(drop)? else {
        return Ok(None);
    };
    store.workspace_policy(&ws).map_err(drop)
}

/// The admins' policy over thread `thread_id`'s runs, `None` when it is in no workspace or they set none. A workspace or
/// a policy that cannot be read is the narrowest policy ([`WorkspacePolicy::closed`]).
pub fn thread_policy(store: &Store, thread_id: i64) -> Option<WorkspacePolicy> {
    match read(store, thread_id) {
        Ok(found) => found,
        Err(()) => Some(WorkspacePolicy::closed()),
    }
}

/// Why `agent` may not start a run of thread `thread_id`, asked before anything is stored or spawned: the workspace's
/// admins bar it ([`WorkspacePolicy::agent_denial`]), or the workspace or its policy cannot be read ([`UNREADABLE`]).
pub fn agent_barred(store: &Store, thread_id: i64, agent: &str) -> Option<String> {
    match read(store, thread_id) {
        Ok(found) => found?.agent_denial(agent),
        Err(()) => Some(UNREADABLE.into()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    /// A start in a workspace whose policy cannot be read is refused for any agent, with one sentence that says who can
    /// mend it: a row that does not parse and a mode word this build does not know alike. A row with a field this
    /// build does not know keeps the rest: its listed agent starts and another is barred. Control: a thread in no
    /// workspace starts any agent.
    #[test]
    fn a_start_is_refused_while_the_policy_cannot_be_read() {
        let s = Store::memory_db().unwrap();
        let ws = s.create_workspace("Studio", "me").unwrap().id;
        let t = s.create_thread("Tidy up", "claude", None).unwrap();
        s.set_thread_workspace(t, &ws).unwrap();
        let home = s.create_thread("Home", "claude", None).unwrap();
        let row = |policy: &str| {
            s.conn
                .execute(
                    "INSERT OR REPLACE INTO workspace_policies(workspace, policy, updated_at) VALUES(?1, ?2, 0)",
                    [&ws, policy],
                )
                .unwrap();
        };
        // Contract change (full auto 2e): the old `highest_mode` cap is no longer read, so a mode word this build does
        // not know is no longer a bad row; an allow list that is not a list still is.
        for bad in ["{not json", r#"{"allowed_agents":"turbo"}"#] {
            row(bad);
            for agent in ["claude", "codex"] {
                assert_eq!(
                    agent_barred(&s, t, agent).as_deref(),
                    Some(UNREADABLE),
                    "{bad}"
                );
                assert_eq!(agent_barred(&s, home, agent), None, "control: {agent}");
            }
            assert_eq!(
                thread_policy(&s, t),
                Some(WorkspacePolicy::closed()),
                "{bad}"
            );
        }
        row(r#"{"highest_mode":"auto","allowed_agents":["claude"],"from_a_newer_build":1}"#);
        assert_eq!(agent_barred(&s, t, "claude"), None, "the valid half stays");
        assert!(agent_barred(&s, t, "codex").is_some_and(|w| w != UNREADABLE));
        assert_eq!(
            thread_policy(&s, t).and_then(|p| p.allowed_agents),
            Some(vec!["claude".to_string()])
        );
        assert_eq!(crate::refusal::check(UNREADABLE), Ok(()));
    }

    /// A thread whose workspace is NULL is in no workspace, not one that cannot be read: it starts any agent and is held
    /// by no policy. Control: a thread row that cannot be found reads the same.
    #[test]
    fn a_thread_with_no_workspace_is_in_none_not_unreadable() {
        let s = Store::memory_db().unwrap();
        let t = s.create_thread("Tidy up", "claude", None).unwrap();
        s.conn
            .execute("UPDATE threads SET workspace=NULL WHERE id=?1", [t])
            .unwrap();
        for thread in [t, 9999] {
            assert!(s.thread_workspace(thread).unwrap().is_none(), "{thread}");
            assert_eq!(agent_barred(&s, thread, "claude"), None);
            assert_eq!(thread_policy(&s, thread), None, "{thread}");
        }
    }

    /// Contract change (full auto): a workspace's own `permission` and `rules` are gone, so a document an older build
    /// wrote with them still reads and they change nothing: the workspace shows Main's values and no `rules` key, and
    /// a run of its thread starts as one in no workspace does. A new write of either is refused in one sentence.
    #[test]
    fn a_workspaces_old_permission_and_rules_still_read_and_change_nothing() {
        let s = Store::memory_db().unwrap();
        let ws = s.create_workspace("Studio", "me").unwrap().id;
        let t = s.create_thread("Tidy up", "claude", None).unwrap();
        s.set_thread_workspace(t, &ws).unwrap();
        let before = s.app_settings(Some(&ws)).unwrap().values;
        s.set_kv(
            &format!("settings.workspace.{ws}"),
            r#"{"permission":"ask_first","rules":{"delete":"ask","install":"allow"},"theme":"dark"}"#,
        )
        .unwrap();
        let after = s.app_settings(Some(&ws)).unwrap();
        assert_eq!(after.values["permission"], before["permission"], "Main's");
        assert!(after.values.get("rules").is_none(), "{}", after.values);
        assert_eq!(
            after.values["theme"], "dark",
            "control: the rest of the document reads"
        );
        assert_eq!(agent_barred(&s, t, "codex"), None);
        assert_eq!(thread_policy(&s, t), None);
        for patch in [
            json!({ "permission": "act_then_tell" }),
            json!({ "rules": { "delete": "ask" } }),
        ] {
            assert!(s.app_settings_set(Some(&ws), &patch).is_err(), "{patch}");
            assert!(s.app_settings_check(Some(&ws), &patch).is_err(), "{patch}");
        }
        assert!(
            s.app_settings_set(None, &json!({ "rules": { "delete": "ask" } }))
                .is_err(),
            "Main takes no rules either"
        );
        // Clearing the old value is still taken, so Reset to Main never fails on it.
        s.app_settings_set(Some(&ws), &json!({ "permission": null }))
            .unwrap();
    }

    /// Deleting a workspace removes its document in the same step, so a workspace made again under its name starts
    /// from Main.
    #[test]
    fn a_workspace_made_again_under_a_deleted_ones_name_starts_from_main() {
        let s = Store::memory_db().unwrap();
        let ws = s.create_workspace("Studio", "me").unwrap().id;
        s.app_settings_set(Some(&ws), &json!({ "theme": "dark" }))
            .unwrap();
        s.delete_workspace(&ws, "me").unwrap();
        let again = s.create_workspace("Studio", "me").unwrap().id;
        assert_eq!(again, ws, "the name comes back");
        assert_eq!(
            s.app_settings(Some(&again)).unwrap().values["theme"],
            "system"
        );
    }
}
