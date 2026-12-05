//! A workspace's own access (Settings, Workspaces): a mode that only narrows the one its runs start in, and the Rules
//! card's answer per kind of act (each of [`crate::pilots::GUARDRAIL_WORDS`]), Ask or Allow. Both live in the
//! workspace's settings document (`permission`, `rules`); a new workspace stores nothing and follows Main.
//!
//! [`Store::workspace_access`] is the one place they are read for a turn, and [`applies`] the one place they meet a
//! mode; the approval hub enforces them ([`crate::approval::ApprovalHub::set_run_workspace_access`]): the narrower
//! mode binds every later switch and child, an Ask rule asks in every mode, Full access included, and an Allow rule
//! only lets the person's own run do what it would do without the workspace's narrower mode.
use crate::approval::{ApprovalHub, Mode};
use crate::pilots::GUARDRAIL_WORDS;
use crate::profiles::effective_mode;
use crate::store::Store;
use crate::workspace_policy::WorkspacePolicy;
use serde_json::Value;

/// The Rules card's answer for one kind of act, as the settings document keeps it.
pub const ASK: &str = "ask";
pub const ALLOW: &str = "allow";

/// What a workspace adds to the runs in it.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct WorkspaceAccess {
    /// The workspace's own mode: a run never goes above it. `None`: it follows the mode the run starts in.
    pub cap: Option<Mode>,
    /// The kinds of act it asks before in every mode.
    pub ask: Vec<String>,
    /// The kinds of act it lets run as they would without `cap`.
    pub allow: Vec<String>,
}

impl WorkspaceAccess {
    /// What a workspace that cannot be read adds: the run is held to Ask and every kind of act asks.
    pub fn closed() -> Self {
        WorkspaceAccess {
            cap: Some(Mode::Ask),
            ask: GUARDRAIL_WORDS.map(String::from).to_vec(),
            allow: vec![],
        }
    }

    /// What a run held by both `self` and `other` is held to: the narrower mode, every kind either asks before, and an
    /// Allow only for a kind neither holds back (each allows it, or leaves the mode as it is).
    pub fn and(&self, other: &WorkspaceAccess) -> WorkspaceAccess {
        let free = |a: &WorkspaceAccess, w: &String| {
            a.allow.contains(w) || a.cap.is_none_or(|c| c == Mode::Skip)
        };
        let mut ask = self.ask.clone();
        ask.extend(other.ask.iter().filter(|w| !self.ask.contains(w)).cloned());
        let mut allow: Vec<String> = vec![];
        for w in self.allow.iter().chain(&other.allow) {
            if free(self, w) && free(other, w) && !ask.contains(w) && !allow.contains(w) {
                allow.push(w.clone());
            }
        }
        WorkspaceAccess {
            cap: match (self.cap, other.cap) {
                (Some(a), b) => Some(effective_mode(a, b)),
                (None, b) => b,
            },
            ask,
            allow,
        }
    }
}

/// The mode a run that starts in `mode` is judged in under `access`: never wider than either.
pub fn applies(mode: Mode, access: &WorkspaceAccess) -> Mode {
    effective_mode(mode, access.cap)
}

/// Whether an Allow for `word` lets anything run that would ask: runs here start on Full access (`start`, Main's mode
/// under the admins' ceiling), the workspace's own mode is Auto, and `word` names acts of its own
/// ([`crate::approval::allow_covers`]). The hub answers an Allow only where this holds, and the Rules card offers one
/// only there.
pub fn allow_counts(start: Mode, access: &WorkspaceAccess, word: &str) -> bool {
    start == Mode::Skip && access.cap == Some(Mode::Auto) && crate::approval::allow_covers(word)
}

/// A stored `permission` word as a mode; a word this build does not know is no override.
pub fn mode_of(word: &str) -> Option<Mode> {
    match word {
        "full_autonomy" => Some(Mode::Skip),
        "act_then_tell" => Some(Mode::Auto),
        "ask_first" | "read_only" => Some(Mode::Ask),
        _ => None,
    }
}

/// Whether `v` is a `rules` value: an object of guardrail word to `ask` or `allow`.
pub fn valid(v: &Value) -> bool {
    v.as_object().is_some_and(|m| {
        m.iter().all(|(w, r)| {
            GUARDRAIL_WORDS.contains(&w.as_str()) && matches!(r.as_str(), Some(ASK | ALLOW))
        })
    })
}

/// What a start says when a thread's workspace or its admins' policy cannot be read: nothing starts there.
pub const UNREADABLE: &str = "This chat's workspace could not be read, so nothing started. Someone who manages the workspace can set its limits again in Settings, Workspaces.";

/// Thread `thread_id`'s workspace and its admins' policy, the one read every run start makes: `Ok(None)` for a thread
/// in no workspace, `Err` when either cannot be read.
fn read(store: &Store, thread_id: i64) -> Result<Option<(String, Option<WorkspacePolicy>)>, ()> {
    let Some(ws) = store.thread_workspace(thread_id).map_err(drop)? else {
        return Ok(None);
    };
    let policy = store.workspace_policy(&ws).map_err(drop)?;
    Ok(Some((ws, policy)))
}

/// The admins' policy over thread `thread_id`'s runs, `None` when it is in no workspace or they set none. A workspace or
/// a policy that cannot be read is the narrowest policy ([`WorkspacePolicy::closed`]).
pub fn thread_policy(store: &Store, thread_id: i64) -> Option<WorkspacePolicy> {
    match read(store, thread_id) {
        Ok(found) => found.and_then(|(_, p)| p),
        Err(()) => Some(WorkspacePolicy::closed()),
    }
}

/// Why `agent` may not start a run of thread `thread_id`, asked before anything is stored or spawned: the workspace's
/// admins bar it ([`WorkspacePolicy::agent_denial`]), or the workspace or its policy cannot be read ([`UNREADABLE`]).
pub fn agent_barred(store: &Store, thread_id: i64, agent: &str) -> Option<String> {
    match read(store, thread_id) {
        Ok(found) => found.and_then(|(_, p)| p)?.agent_denial(agent),
        Err(()) => Some(UNREADABLE.into()),
    }
}

/// Pin thread `thread_id`'s workspace to run `run_id`, after the run's mode is set: its admins' policy (the ceiling
/// and the connector gates, [`ApprovalHub::set_run_workspace_policy`]) and its own access
/// ([`ApprovalHub::set_run_workspace_access`]). The one place a run start does either (`seq-guards` checks), so no start
/// keeps one and drops the other. Returns the policy. A thread in no workspace pins nothing; a workspace or a policy
/// that cannot be read holds the run closed ([`WorkspacePolicy::closed`], [`WorkspaceAccess::closed`]).
pub fn pin_workspace(
    hub: &ApprovalHub,
    store: &Store,
    thread_id: i64,
    run_id: &str,
) -> Option<WorkspacePolicy> {
    let (policy, access) = match read(store, thread_id) {
        Ok(None) => return None,
        Ok(Some((ws, policy))) => (policy, store.workspace_access(&ws)),
        Err(()) => (Some(WorkspacePolicy::closed()), WorkspaceAccess::closed()),
    };
    if let Some(p) = &policy {
        hub.set_run_workspace_policy(run_id, p);
    }
    hub.set_run_workspace_access(run_id, &access);
    policy
}

impl Store {
    /// What workspace `ws` adds to its runs, read from its own settings document. Fails closed: a document that cannot
    /// be read, a permission word this build does not know or a rules value that is not an object holds the run to Ask
    /// with every kind of act asking. An unknown kind inside rules is ignored; a known kind with an unknown answer asks.
    pub fn workspace_access(&self, ws: &str) -> WorkspaceAccess {
        let closed = WorkspaceAccess::closed();
        let doc = match self.kv(&format!("settings.workspace.{}", ws.trim())) {
            Ok(None) => return WorkspaceAccess::default(),
            Ok(Some(raw)) => match serde_json::from_str::<Value>(&raw) {
                Ok(Value::Object(doc)) => doc,
                _ => return closed,
            },
            Err(_) => return closed,
        };
        let cap = match doc.get("permission") {
            None | Some(Value::Null) => None,
            Some(w) => match w.as_str().and_then(mode_of) {
                Some(m) => Some(m),
                None => return closed,
            },
        };
        let rules = match doc.get("rules") {
            None | Some(Value::Null) => Default::default(),
            Some(Value::Object(r)) => r.clone(),
            Some(_) => return closed,
        };
        // A known kind answered with a word this build does not know (a newer build's) asks.
        let answer = |w: &str| match rules.get(w) {
            None | Some(Value::Null) => None,
            Some(a) if a.as_str() == Some(ALLOW) => Some(ALLOW),
            Some(_) => Some(ASK),
        };
        let pick = |want: &str| -> Vec<String> {
            GUARDRAIL_WORDS
                .iter()
                .filter(|w| answer(w) == Some(want))
                .map(|w| w.to_string())
                .collect()
        };
        WorkspaceAccess {
            cap,
            ask: pick(ASK),
            allow: pick(ALLOW),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    /// A new workspace follows Main; Auto set on one holds there only, and survives a reopen of the store.
    #[test]
    fn a_new_workspace_follows_main_and_auto_holds_in_that_workspace_only_after_a_reopen() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("seq.db");
        let (studio, home) = {
            let s = Store::open(&path).unwrap();
            let studio = s.create_workspace("Studio", "me").unwrap().id;
            let home = s.create_workspace("Home", "me").unwrap().id;
            assert_eq!(
                s.workspace_access(&studio),
                WorkspaceAccess::default(),
                "a new workspace stores nothing"
            );
            s.app_settings_set(Some(&studio), &json!({ "permission": "act_then_tell" }))
                .unwrap();
            (studio, home)
        };
        let s = Store::open(&path).unwrap();
        assert_eq!(
            applies(Mode::Skip, &s.workspace_access(&studio)),
            Mode::Auto
        );
        assert_eq!(
            applies(Mode::Skip, &s.workspace_access(&home)),
            Mode::Skip,
            "control: another workspace"
        );
    }

    /// A stored mode wider than the one a run starts in reads as that one: a workspace only narrows.
    #[test]
    fn a_wider_stored_mode_reads_as_mains() {
        let s = Store::memory_db().unwrap();
        let ws = s.create_workspace("Studio", "me").unwrap().id;
        for (main, word) in [
            (Mode::Auto, "full_autonomy"),
            (Mode::Ask, "act_then_tell"),
            (Mode::Ask, "full_autonomy"),
        ] {
            s.app_settings_set(Some(&ws), &json!({ "permission": word }))
                .unwrap();
            assert_eq!(
                applies(main, &s.workspace_access(&ws)),
                main,
                "{main:?} under {word}"
            );
        }
    }

    /// Main's saved mode is read in one place, with nothing to say about a workspace: a workspace's stored mode never
    /// changes it, and with no mode saved for Main it says nothing. A workspace narrows through `applies` and
    /// `pin_workspace` (Ship: `live::rev1247::a_workspace_on_auto_ships_as_auto_with_no_mode_saved_for_main`).
    /// Changed contract: it took a workspace and narrowed by it, which no product caller ever passed.
    #[test]
    fn mains_saved_mode_is_mains_own_and_a_workspace_narrows_through_applies() {
        let s = Store::memory_db().unwrap();
        let ws = s.create_workspace("Studio", "me").unwrap().id;
        s.app_settings_set(Some(&ws), &json!({ "permission": "act_then_tell" }))
            .unwrap();
        assert_eq!(
            s.app_settings_explicit_permission(),
            None,
            "Main saved none"
        );
        s.app_settings_set(None, &json!({ "permission": "full_autonomy" }))
            .unwrap();
        assert_eq!(s.app_settings_explicit_permission(), Some(Mode::Skip));
        assert_eq!(
            applies(Mode::Skip, &s.workspace_access(&ws)),
            Mode::Auto,
            "the workspace narrows it"
        );
    }

    /// A policy the admins set that cannot be read holds the run as a workspace that cannot be read does: Ask, every
    /// kind asking.
    #[test]
    fn a_policy_that_cannot_be_read_holds_the_run_to_ask() {
        let s = Store::memory_db().unwrap();
        let ws = s.create_workspace("Studio", "me").unwrap().id;
        let t = s.create_thread("Tidy up", "claude", None).unwrap();
        s.set_thread_workspace(t, &ws).unwrap();
        s.conn
            .execute(
                "INSERT INTO workspace_policies(workspace, policy, updated_at) VALUES(?1, '{not json', 0)",
                [&ws],
            )
            .unwrap();
        assert!(s.workspace_policy(&ws).is_err(), "the read fails");
        let (hub, _rx) = ApprovalHub::new(Mode::Skip);
        hub.set_run_mode("r", Mode::Skip);
        pin_workspace(&hub, &s, t, "r");
        assert_eq!(hub.run_mode("r"), Mode::Ask);
        let (hub, _rx) = ApprovalHub::new(Mode::Skip);
        let home = s.create_thread("Home", "claude", None).unwrap();
        hub.set_run_mode("h", Mode::Skip);
        pin_workspace(&hub, &s, home, "h");
        assert_eq!(
            hub.run_mode("h"),
            Mode::Skip,
            "control: a thread in no workspace"
        );
    }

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
        for bad in ["{not json", r#"{"highest_mode":"turbo"}"#] {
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
            thread_policy(&s, t).map(|p| p.highest_mode),
            Some(Mode::Auto)
        );
        assert_eq!(crate::refusal::check(UNREADABLE), Ok(()));
    }

    /// A thread whose workspace is NULL is in no workspace, not one that cannot be read: it starts any agent and pins
    /// nothing. Control: a thread row that cannot be found reads the same.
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
            let (hub, _rx) = ApprovalHub::new(Mode::Skip);
            hub.set_run_mode("r", Mode::Skip);
            assert_eq!(pin_workspace(&hub, &s, thread, "r"), None);
            assert_eq!(hub.run_mode("r"), Mode::Skip, "{thread}");
        }
    }

    /// Two workspaces hold a run together: the narrower mode, every Ask of either, and an Allow only where neither holds
    /// that kind back; their admins' lists keep only what both allow. Either order gives the same.
    #[test]
    fn two_workspaces_hold_a_run_by_the_narrower_of_each() {
        let words = |w: &[&str]| w.iter().map(|w| w.to_string()).collect::<Vec<_>>();
        let sorted = |mut a: WorkspaceAccess| {
            a.ask.sort();
            a.allow.sort();
            a
        };
        let auto = |ask: &[&str], allow: &[&str]| WorkspaceAccess {
            cap: Some(Mode::Auto),
            ask: words(ask),
            allow: words(allow),
        };
        let studio = auto(&["delete"], &["install", "publish"]);
        let closed = WorkspaceAccess::closed();
        for (a, b, want) in [
            (&WorkspaceAccess::default(), &studio, studio.clone()),
            (
                &auto(&[], &["install"]),
                &studio,
                auto(&["delete"], &["install"]),
            ),
            (
                &auto(&["install"], &[]),
                &studio,
                auto(&["delete", "install"], &[]),
            ),
            (&closed, &studio, closed.clone()),
        ] {
            assert_eq!(sorted(a.and(b)), sorted(want.clone()), "{a:?} and {b:?}");
            assert_eq!(sorted(b.and(a)), sorted(want), "{b:?} and {a:?}");
        }
        let list = |n: &[&str]| Some(words(n));
        let one = WorkspacePolicy {
            allowed_agents: list(&["claude", "codex"]),
            ..Default::default()
        };
        let two = WorkspacePolicy {
            highest_mode: Mode::Auto,
            allowed_agents: list(&["Codex"]),
            ..Default::default()
        };
        let both = WorkspacePolicy {
            highest_mode: Mode::Auto,
            allowed_agents: list(&["codex"]),
        };
        assert_eq!(one.and(&two), both);
        assert_eq!(two.and(&one).highest_mode, Mode::Auto);
        // Contract change: the connector list is gone, so a list on one side only is checked on the agents.
        assert_eq!(
            WorkspacePolicy::default().and(&one).allowed_agents,
            list(&["claude", "codex"])
        );
    }

    /// A known kind with an answer this build does not know (a newer build's word) asks: it never falls back to the mode.
    #[test]
    fn a_known_kind_with_an_unknown_answer_asks() {
        let s = Store::memory_db().unwrap();
        let ws = s.create_workspace("Studio", "me").unwrap().id;
        s.set_kv(
            &format!("settings.workspace.{ws}"),
            r#"{"rules":{"install":"never","delete":"allow"}}"#,
        )
        .unwrap();
        let a = s.workspace_access(&ws);
        assert_eq!(
            (a.cap, a.ask, a.allow),
            (
                None,
                vec!["install".to_string()],
                vec!["delete".to_string()]
            )
        );
    }

    /// The card keeps only what the person changed, and only guardrail words answered ask or allow.
    #[test]
    fn rules_keep_only_the_words_set_and_refuse_anything_else() {
        let s = Store::memory_db().unwrap();
        let ws = s.create_workspace("Studio", "me").unwrap().id;
        s.app_settings_set(
            Some(&ws),
            &json!({ "rules": { "delete": "ask", "install": "allow" } }),
        )
        .unwrap();
        let a = s.workspace_access(&ws);
        assert_eq!(
            (a.ask, a.allow),
            (vec!["delete".to_string()], vec!["install".to_string()])
        );
        for bad in [
            json!({ "rules": { "fly": "ask" } }),
            json!({ "rules": { "delete": "sometimes" } }),
        ] {
            assert!(s.app_settings_set(Some(&ws), &bad).is_err(), "{bad}");
        }
        s.app_settings_set(
            Some(&ws),
            &json!({ "rules": { "delete": null, "install": null } }),
        )
        .unwrap();
        assert_eq!(
            s.workspace_access(&ws),
            WorkspaceAccess::default(),
            "unset again"
        );
    }

    /// A document that cannot be read, a permission word this build does not know, or a rules value that is not an
    /// object holds the run to Ask with every kind asking; an unknown entry inside rules is ignored and widens nothing.
    #[test]
    fn a_document_that_cannot_be_read_holds_the_run_to_ask_and_every_kind_asks() {
        let s = Store::memory_db().unwrap();
        let ws = s.create_workspace("Studio", "me").unwrap().id;
        let key = format!("settings.workspace.{ws}");
        for raw in [
            "{not json",
            r#"{"permission":"sometimes"}"#,
            r#"{"rules":"delete"}"#,
        ] {
            s.set_kv(&key, raw).unwrap();
            let a = s.workspace_access(&ws);
            assert_eq!(a.cap, Some(Mode::Ask), "{raw}");
            assert!(a.ask.contains(&"delete".to_string()), "{raw}");
            assert!(a.allow.is_empty(), "{raw}");
        }
        s.set_kv(
            &key,
            // A known kind with an unknown answer asks now (`a_known_kind_with_an_unknown_answer_asks`), so this row
            // keeps the unknown kind only.
            r#"{"rules":{"delete":"ask","install":"allow","fly":"allow"}}"#,
        )
        .unwrap();
        let a = s.workspace_access(&ws);
        assert_eq!(
            (a.cap, a.ask, a.allow),
            (
                None,
                vec!["delete".to_string()],
                vec!["install".to_string()]
            ),
            "control: the known entries stand"
        );
    }

    /// Deleting a workspace removes its document in the same step, so a workspace made again under its name starts
    /// from Main.
    #[test]
    fn a_workspace_made_again_under_a_deleted_ones_name_starts_from_main() {
        let s = Store::memory_db().unwrap();
        let ws = s.create_workspace("Studio", "me").unwrap().id;
        s.app_settings_set(
            Some(&ws),
            &json!({ "permission": "act_then_tell", "rules": { "delete": "allow" } }),
        )
        .unwrap();
        s.delete_workspace(&ws, "me").unwrap();
        let again = s.create_workspace("Studio", "me").unwrap().id;
        assert_eq!(again, ws, "the name comes back");
        assert_eq!(s.workspace_access(&again), WorkspaceAccess::default());
    }

    /// Rules belong to a workspace: Main refuses them in a plain sentence, the check an agent's change goes through
    /// included; a workspace takes them.
    #[test]
    fn main_refuses_rules_and_a_workspace_takes_them() {
        let s = Store::memory_db().unwrap();
        let ws = s.create_workspace("Studio", "me").unwrap().id;
        let patch = json!({ "rules": { "delete": "ask" } });
        let e = s.app_settings_set(None, &patch).unwrap_err();
        assert_eq!(e.message, crate::settings::MAIN_HAS_NO_RULES);
        assert!(
            s.app_settings_check(None, &patch).is_err(),
            "an agent's change"
        );
        s.app_settings_set(Some(&ws), &patch).unwrap();
        assert_eq!(s.workspace_access(&ws).ask, vec!["delete".to_string()]);
    }

    /// What an Ask rule's card says under its call.
    #[test]
    fn an_ask_rules_card_says_a_yes_covers_this_call_only() {
        assert_eq!(
            crate::approval::ONCE_RULE,
            "This workspace asks before this every time: a yes covers this call only."
        );
    }

    mod hub {
        use super::*;

        /// Whether a run holds an Ask rule a provider's own sandbox could skip (`ApprovalHub::run_holds_ask_rules`): its
        /// workspace's Ask rule in every mode, and `ask_before` words outside full autonomy. Control: a run with neither
        /// holds none, and words on Full access hold none, as they ask nothing there.
        #[test]
        fn a_run_holds_an_ask_rule_from_its_workspace_in_every_mode_and_from_words_outside_full_access(
        ) {
            let (hub, _rx) = ApprovalHub::new(Mode::Skip);
            let rule = WorkspaceAccess {
                ask: vec!["delete".into()],
                ..Default::default()
            };
            for mode in [Mode::Skip, Mode::Auto, Mode::Ask] {
                let (ruled, none, words) = (
                    format!("rule-{mode:?}"),
                    format!("none-{mode:?}"),
                    format!("words-{mode:?}"),
                );
                for run in [&ruled, &none, &words] {
                    hub.set_run_mode(run, mode);
                }
                hub.set_run_workspace_access(&ruled, &rule);
                hub.set_run_pilot(&words, false, &["delete".to_string()]);
                assert!(hub.run_holds_ask_rules(&ruled), "{ruled}");
                assert!(!hub.run_holds_ask_rules(&none), "control: {none}");
                assert_eq!(
                    hub.run_holds_ask_rules(&words),
                    mode != Mode::Skip,
                    "{words}"
                );
            }
        }

        /// A helper holds an Ask rule exactly where its lead does: it inherits the lead's seat, mode, Pilot words, being on
        /// its own and workspace rules ([`ApprovalHub::inherit_run`]), so a Codex helper starts on the same policy as a
        /// Codex lead would. Over Full access and Auto, attended and held, on its own or not, with and without words and a
        /// rule. Control: the answers are not all the same (a Full access lead with words only holds none; on Auto it
        /// holds them).
        #[test]
        fn a_helper_holds_an_ask_rule_exactly_where_its_lead_does() {
            let (hub, _rx) = ApprovalHub::new(Mode::Skip);
            let rule = WorkspaceAccess {
                ask: vec!["delete".into()],
                ..Default::default()
            };
            let mut seen = std::collections::HashSet::new();
            let mut n = 0;
            for mode in [Mode::Skip, Mode::Auto] {
                for held in [false, true] {
                    for own in [false, true] {
                        for words in [false, true] {
                            for ruled in [false, true] {
                                n += 1;
                                let (lead, child) = (format!("lead-{n}"), format!("child-{n}"));
                                if held {
                                    hub.set_run_held_with_mode(&lead, 60_000, mode);
                                } else {
                                    hub.set_run_mode(&lead, mode);
                                }
                                if own {
                                    hub.set_run_on_its_own(&lead);
                                }
                                if words {
                                    hub.set_run_pilot(&lead, false, &["delete".to_string()]);
                                }
                                if ruled {
                                    hub.set_run_workspace_access(&lead, &rule);
                                }
                                hub.inherit_run(&lead, &child);
                                let want = hub.run_holds_ask_rules(&lead);
                                assert_eq!(
                                    hub.run_holds_ask_rules(&child),
                                    want,
                                    "{mode:?} held {held} own {own} words {words} rule {ruled}"
                                );
                                seen.insert(want);
                            }
                        }
                    }
                }
            }
            assert_eq!(seen.len(), 2, "control: both answers occur");
            let words = |mode: Mode| {
                let r = format!("words-{mode:?}");
                hub.set_run_mode(&r, mode);
                hub.set_run_pilot(&r, false, &["delete".to_string()]);
                hub.run_holds_ask_rules(&r)
            };
            assert!(
                !words(Mode::Skip) && words(Mode::Auto),
                "words hold outside full autonomy"
            );
        }

        /// Only the kinds with an act of their own can be allowed: installing, publishing and deleting. Sending email and
        /// spending cover none, and no word outside the guardrails covers anything.
        #[test]
        fn only_installing_publishing_and_deleting_have_acts_an_allow_covers() {
            use crate::approval::allow_covers;
            let covered: Vec<_> = crate::pilots::GUARDRAIL_WORDS
                .into_iter()
                .filter(|w| allow_covers(w))
                .collect();
            assert_eq!(covered, ["delete", "publish", "install"]);
            assert!(!allow_covers("email") && !allow_covers("spend"));
            assert!(
                !allow_covers("push") && !allow_covers(""),
                "control: no other word"
            );
        }
    }
}
