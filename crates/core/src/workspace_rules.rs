//! A workspace's own access (Settings, Workspaces): a mode that only narrows the one its runs start in, and the Rules
//! card's answer per kind of act (each of [`crate::pilots::GUARDRAIL_WORDS`]), Ask or Allow. Both live in the
//! workspace's settings document (`permission`, `rules`); a new workspace stores nothing and follows Main.
//!
//! [`Store::workspace_access`] is the one place they are read for a turn, and [`applies`] the one place they meet a
//! mode; the approval hub enforces them ([`crate::approval::ApprovalHub::set_run_workspace_access`]): the narrower
//! mode binds every later switch and child, an Ask rule asks in every mode, Full access included, and an Allow rule
//! only lets the person's own run do what it would do without the workspace's narrower mode.
use crate::approval::Mode;
use crate::pilots::GUARDRAIL_WORDS;
use crate::profiles::effective_mode;
use crate::store::Store;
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

/// The mode a run that starts in `mode` is judged in under `access`: never wider than either.
pub fn applies(mode: Mode, access: &WorkspaceAccess) -> Mode {
    effective_mode(mode, access.cap)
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

impl Store {
    /// What workspace `ws` adds to its runs, read from its own settings document. A document that cannot be read
    /// fails closed: the run is held to Ask and every kind of act asks.
    pub fn workspace_access(&self, ws: &str) -> WorkspaceAccess {
        let Ok(doc) = self.settings_doc(&format!("settings.workspace.{}", ws.trim())) else {
            return WorkspaceAccess {
                cap: Some(Mode::Ask),
                ask: GUARDRAIL_WORDS.map(String::from).to_vec(),
                allow: vec![],
            };
        };
        let cap = doc
            .get("permission")
            .and_then(Value::as_str)
            .and_then(mode_of);
        let rules = doc
            .get("rules")
            .filter(|r| valid(r))
            .and_then(Value::as_object);
        let pick = |want: &str| -> Vec<String> {
            GUARDRAIL_WORDS
                .iter()
                .filter(|w| rules.and_then(|r| r.get(**w)).and_then(Value::as_str) == Some(want))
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

    /// What Ship reads for a workspace's thread is never wider than Main: a hand-written wider value reads as Main's,
    /// and with no mode saved for Main the workspace's says nothing, so the caller reads Main's own file.
    #[test]
    fn the_explicit_permission_of_a_workspace_is_never_wider_than_mains() {
        let s = Store::memory_db().unwrap();
        let ws = s.create_workspace("Studio", "me").unwrap().id;
        s.app_settings_set(Some(&ws), &json!({ "permission": "full_autonomy" }))
            .unwrap();
        assert_eq!(
            s.app_settings_explicit_permission(Some(&ws)),
            None,
            "Main saved none"
        );
        s.app_settings_set(None, &json!({ "permission": "act_then_tell" }))
            .unwrap();
        assert_eq!(
            s.app_settings_explicit_permission(Some(&ws)),
            Some(Mode::Auto)
        );
        s.app_settings_set(None, &json!({ "permission": "full_autonomy" }))
            .unwrap();
        s.app_settings_set(Some(&ws), &json!({ "permission": "act_then_tell" }))
            .unwrap();
        assert_eq!(
            s.app_settings_explicit_permission(Some(&ws)),
            Some(Mode::Auto),
            "control: it narrows"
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

    mod hub {
        use super::*;
        use crate::approval::{ApprovalHub, ApprovalRequest, Decision};
        use crate::workspace_policy::WorkspacePolicy;
        use std::sync::Arc;
        use tokio::sync::mpsc::UnboundedReceiver;

        /// A delete of remote data: Full access runs it, Auto asks before it.
        fn delete() -> Value {
            json!({ "command": "gh repo delete acme/site --yes" })
        }

        /// Whether the call ran without anyone's yes: every card that comes is answered Deny, so it ends either way.
        async fn ran(
            hub: &Arc<ApprovalHub>,
            rx: &mut UnboundedReceiver<ApprovalRequest>,
            run: &str,
        ) -> bool {
            let (h, r) = (hub.clone(), run.to_string());
            let mut t = tokio::spawn(async move { h.request(&r, "Bash", delete()).await });
            let answered = async {
                loop {
                    tokio::select! {
                        d = &mut t => return d.unwrap().allowed(),
                        Some(q) = rx.recv() => { hub.respond(&q.id, Decision::Deny); }
                    }
                }
            };
            tokio::time::timeout(std::time::Duration::from_secs(10), answered)
                .await
                .expect("the call ends")
        }

        fn rule(word: &str, answer: &str) -> WorkspaceAccess {
            let mut a = WorkspaceAccess {
                cap: Some(Mode::Auto),
                ..Default::default()
            };
            match answer {
                ASK => a.ask.push(word.into()),
                _ => a.allow.push(word.into()),
            }
            a
        }

        /// A "Deletes: Ask" rule asks before a delete in Full access, in that workspace only.
        #[tokio::test]
        async fn an_ask_rule_asks_before_a_delete_in_full_access_in_that_workspace_only() {
            let (hub, mut rx) = ApprovalHub::new(Mode::Skip);
            let asks = WorkspaceAccess {
                ask: vec!["delete".into()],
                ..Default::default()
            };
            hub.set_run_mode("studio", Mode::Skip);
            hub.set_run_workspace_access("studio", &asks);
            assert!(!ran(&hub, &mut rx, "studio").await, "the rule asks");
            hub.set_run_mode("home", Mode::Skip);
            hub.set_run_workspace_access("home", &WorkspaceAccess::default());
            assert!(
                ran(&hub, &mut rx, "home").await,
                "control: a workspace with no rule runs it"
            );
        }

        /// A workspace on Auto runs as Auto, and so does what its run starts; another run keeps Full access.
        #[tokio::test]
        async fn a_workspace_on_auto_holds_its_run_and_the_runs_children() {
            let (hub, mut rx) = ApprovalHub::new(Mode::Skip);
            let auto = WorkspaceAccess {
                cap: Some(Mode::Auto),
                ..Default::default()
            };
            hub.set_run_mode("lead", Mode::Skip);
            hub.set_run_workspace_access("lead", &auto);
            hub.set_run_mode("lead", Mode::Skip);
            hub.inherit_run("lead", "child");
            for run in ["lead", "child"] {
                assert_eq!(hub.run_mode(run), Mode::Auto, "{run}");
                assert!(!ran(&hub, &mut rx, run).await, "{run} asks before a delete");
            }
            hub.set_run_mode("other", Mode::Skip);
            assert_eq!(hub.run_mode("other"), Mode::Skip, "control");
        }

        /// An Allow rule lets the person's own run in an Auto workspace delete as Full access would, and nothing more:
        /// a friend's or guest's run, another computer's, a run nobody is at, a Pilot's own limits and a workspace
        /// ceiling each still hold it.
        #[tokio::test]
        async fn an_allow_rule_passes_no_pin_no_pilot_limit_and_no_ceiling() {
            let (hub, mut rx) = ApprovalHub::new(Mode::Skip);
            let allow = rule("delete", ALLOW);
            hub.set_run_mode("own", Mode::Skip);
            hub.set_run_workspace_access("own", &allow);
            assert!(
                ran(&hub, &mut rx, "own").await,
                "control: the person's own run"
            );

            hub.set_run_peer("friend", Mode::Skip);
            hub.set_run_workspace_access("friend", &allow);
            assert!(
                !ran(&hub, &mut rx, "friend").await,
                "a friend's or guest's run"
            );

            hub.set_run_device("desk", Mode::Skip, 50, Some("Desk PC"));
            hub.set_run_workspace_access("desk", &allow);
            assert!(!ran(&hub, &mut rx, "desk").await, "another computer's run");

            // Its starter pins it (`turn::automation_turn`: a plain agent's is Ask), never Main's mode.
            hub.set_run_held_with_mode("nobody", 50, Mode::Ask);
            hub.set_run_workspace_access("nobody", &allow);
            assert!(!ran(&hub, &mut rx, "nobody").await, "a run nobody is at");

            hub.set_run_mode("capped", Mode::Skip);
            hub.set_run_workspace_policy(
                "capped",
                &WorkspacePolicy {
                    highest_mode: Mode::Auto,
                    ..Default::default()
                },
            );
            hub.set_run_workspace_access("capped", &allow);
            assert!(!ran(&hub, &mut rx, "capped").await, "a workspace ceiling");

            hub.set_run_mode("pilot", Mode::Auto);
            hub.set_run_workspace_access("pilot", &allow);
            assert!(
                !ran(&hub, &mut rx, "pilot").await,
                "a Pilot's own narrower mode"
            );

            hub.set_run_mode("words", Mode::Skip);
            hub.set_run_pilot("words", false, &["delete".into()]);
            hub.set_run_workspace_access("words", &allow);
            assert!(
                !ran(&hub, &mut rx, "words").await,
                "a Pilot's own ask before"
            );
        }

        /// Who starts a run, as the hub seats it.
        #[derive(Debug, Clone, Copy)]
        enum Who {
            Own,
            /// The person's own run as a turn starts it: with the guardrails pinned, none of them on.
            Guarded,
            Friend,
            Device,
            Nobody,
            Ceiling,
        }

        fn seat(hub: &ApprovalHub, run: &str, who: Who, mode: Mode) {
            match who {
                Who::Own => hub.set_run_mode(run, mode),
                Who::Guarded => {
                    hub.set_run_mode(run, mode);
                    hub.set_run_pilot(run, false, &[]);
                }
                Who::Friend => hub.set_run_peer(run, mode),
                Who::Device => hub.set_run_device(run, mode, 20, None),
                Who::Nobody => hub.set_run_held_with_mode(run, 20, mode),
                Who::Ceiling => {
                    hub.set_run_mode(run, mode);
                    hub.set_run_workspace_policy(
                        run,
                        &WorkspacePolicy {
                            highest_mode: Mode::Auto,
                            ..Default::default()
                        },
                    );
                }
            }
        }

        /// Over every choice (Main's mode, the workspace's stored mode, the delete rule, who runs): the answer is never
        /// wider than the same run with no workspace at all, so never wider than Main, the ceiling or the pins; and an
        /// Ask rule always asks.
        #[tokio::test]
        async fn a_workspace_never_widens_and_an_ask_rule_always_asks() {
            let (hub, mut rx) = ApprovalHub::new(Mode::Skip);
            let mut n = 0;
            for main in [Mode::Skip, Mode::Auto, Mode::Ask] {
                for stored in [
                    None,
                    Some("act_then_tell"),
                    Some("full_autonomy"),
                    Some("ask_first"),
                ] {
                    for answer in [None, Some(ASK), Some(ALLOW)] {
                        for who in [
                            Who::Own,
                            Who::Guarded,
                            Who::Friend,
                            Who::Device,
                            Who::Nobody,
                            Who::Ceiling,
                        ] {
                            n += 1;
                            let (bare, run) = (format!("bare{n}"), format!("ws{n}"));
                            seat(&hub, &bare, who, main);
                            let base = ran(&hub, &mut rx, &bare).await;
                            let access = WorkspaceAccess {
                                cap: stored.and_then(mode_of),
                                ask: answer
                                    .filter(|a| *a == ASK)
                                    .map(|_| "delete".into())
                                    .into_iter()
                                    .collect(),
                                allow: answer
                                    .filter(|a| *a == ALLOW)
                                    .map(|_| "delete".into())
                                    .into_iter()
                                    .collect(),
                            };
                            seat(&hub, &run, who, main);
                            hub.set_run_workspace_access(&run, &access);
                            let got = ran(&hub, &mut rx, &run).await;
                            let case = format!("{main:?} {stored:?} {answer:?} {who:?}");
                            assert!(!got || base, "wider than with no workspace: {case}");
                            assert!(
                                hub.run_mode(&run).rank() <= main.rank(),
                                "a wider mode: {case}"
                            );
                            if answer == Some(ASK) {
                                assert!(!got, "an Ask rule ran: {case}");
                            }
                        }
                    }
                }
            }
        }
    }
}
