//! "Always allow means always allow, and a person can set it for all agents at once." A card's "Always allow" keeps a
//! rule for every class the person's own runs ask about, held across restarts, in one of two scopes picked on the card:
//! this Pilot, or every Pilot and agent (existing and new). What stays one call only, and says so on the card: a run
//! asked for from another computer, a credential read (AGENTS.md rule 6) and a call under a team workspace's cap,
//! which no rule of either scope answers.
use sequence_core::approval::{
    pilot_rule, ApprovalHub, Decision, Mode, ONCE_ASK, ONCE_CAPPED, ONCE_OUTSIDE, ONCE_REMOTE,
    ONCE_SECRET,
};
use sequence_core::asks::ApprovalRequest;
use sequence_core::connectors::{approval_input, Connector, APPROVAL_TOOL};
use sequence_core::store::Store;
use sequence_core::sync::Mutex;
use sequence_core::workspace_policy::WorkspacePolicy;
use serde_json::{json, Value};
use std::path::Path;
use std::sync::Arc;
use tokio::sync::mpsc::UnboundedReceiver;

const GMAIL: &str = "c-gmail";

fn gmail_row() -> Connector {
    serde_json::from_value(json!({
        "id": GMAIL, "name": "Gmail", "server": "seqc_gmail", "kind": "stdio", "command": "npx",
        "args": ["-y", "server-gmail"], "created_at": 0
    }))
    .unwrap()
}

fn send() -> Value {
    let mut v = approval_input(
        GMAIL,
        "Gmail",
        "send_email",
        &json!({"to": "a@example.com"}),
    );
    v["scope"] = json!("send");
    v
}

/// The person's own runs ask about these and an "Always allow" keeps a rule for each, for exactly that call: a
/// destructive command, an edit outside the run's folder, a path on another machine and a connector send.
fn kept_classes() -> Vec<(&'static str, Value, Value)> {
    vec![
        (
            "Bash",
            json!({"command": "rm -rf build"}),
            json!({"command": "rm -rf src"}),
        ),
        (
            "Write",
            json!({"file_path": "/elsewhere/notes.md", "content": "x"}),
            json!({"file_path": "/elsewhere/other.md", "content": "x"}),
        ),
        (
            "Bash",
            json!({"command": "cat //server/share/plan.txt"}),
            json!({"command": "cat //other/share/plan.txt"}),
        ),
        (APPROVAL_TOOL, send(), {
            let mut v = approval_input("c-slack", "Slack", "post", &json!({}));
            v["scope"] = json!("send");
            v
        }),
    ]
}

/// A hub over the store at `db`, as the app boots one: saved rules loaded, new ones saved. Run `r` is Pilot `pilot`'s,
/// in Ask, working in `/repo`.
fn boot(db: &Path, pilot: &str) -> (Arc<ApprovalHub>, UnboundedReceiver<ApprovalRequest>) {
    let store = Arc::new(Mutex::new(Store::open(db).unwrap()));
    let (hub, asks) = ApprovalHub::new(Mode::Ask);
    let rules = store.lock().unwrap().rules().unwrap();
    let s = store.clone();
    hub.load_rules(rules, move |r| s.lock().unwrap().add_rule(r).unwrap());
    run_as(&hub, "r", pilot);
    (hub, asks)
}

fn run_as(hub: &ApprovalHub, run: &str, pilot: &str) {
    hub.set_run_mode(run, Mode::Ask);
    hub.set_run_root(run, "/repo".into());
    hub.set_run_pilot_id(run, pilot, &pilot.to_uppercase());
}

/// Ask `tool` `input` in run `run`: `None` when it ran without a card, else the card's question, answered `d` after
/// picking `pilot_only` as its scope.
async fn card(
    hub: &Arc<ApprovalHub>,
    asks: &mut UnboundedReceiver<ApprovalRequest>,
    run: &'static str,
    tool: &'static str,
    input: Value,
    d: Decision,
    pilot_only: bool,
) -> Option<ApprovalRequest> {
    let h = hub.clone();
    let mut call = tokio::spawn(async move { h.request(run, tool, input).await });
    tokio::select! {
        got = &mut call => {
            assert!(got.unwrap().allowed(), "{tool}: refused without a card");
            None
        }
        q = asks.recv() => {
            let q = q.expect("a card");
            hub.set_always_scope(&q.id, pilot_only);
            assert!(hub.respond(&q.id, d), "{tool}: the card was open");
            call.await.unwrap();
            Some(q)
        }
    }
}

/// Every class the person's own runs ask about keeps its "Always allow": after a restart the same call runs with no
/// card, and a call of that class it does not name still asks.
#[tokio::test]
async fn always_allow_is_kept_for_every_class_of_the_persons_own_runs_across_a_restart() {
    let dir = tempfile::tempdir().unwrap();
    let db = dir.path().join("nova.db");
    Store::open(&db)
        .unwrap()
        .put_connector(&gmail_row())
        .unwrap();
    for (tool, input, other) in kept_classes() {
        {
            let (hub, mut asks) = boot(&db, "ada");
            let q = card(
                &hub,
                &mut asks,
                "r",
                tool,
                input.clone(),
                Decision::AllowAlways,
                false,
            )
            .await;
            let q = q.unwrap_or_else(|| panic!("control: {tool} {input} asks first"));
            let terms_seen = q.id.clone();
            assert!(
                hub.always_terms(&terms_seen).is_none(),
                "answered cards are gone"
            );
        }
        let (hub, mut asks) = boot(&db, "ada");
        assert!(
            card(
                &hub,
                &mut asks,
                "r",
                tool,
                input.clone(),
                Decision::Deny,
                false
            )
            .await
            .is_none(),
            "{tool} {input}: asked again after a restart"
        );
        assert!(
            card(
                &hub,
                &mut asks,
                "r",
                tool,
                other.clone(),
                Decision::Deny,
                false
            )
            .await
            .is_some(),
            "{tool} {other}: a call the rule does not name still asks"
        );
    }
}

/// The two scopes, across a restart: a rule kept for one Pilot answers that Pilot only, never another nor a new one; a
/// rule for every Pilot answers each, a Pilot made after it included.
#[tokio::test]
async fn a_rule_kept_for_one_pilot_answers_it_alone_and_one_for_every_pilot_answers_new_ones() {
    let dir = tempfile::tempdir().unwrap();
    let db = dir.path().join("nova.db");
    let only = json!({"command": "rm -rf build"});
    let every = json!({"command": "rm -rf dist"});
    {
        let (hub, mut asks) = boot(&db, "ada");
        let q = card(
            &hub,
            &mut asks,
            "r",
            "Bash",
            only.clone(),
            Decision::AllowAlways,
            true,
        )
        .await
        .unwrap();
        let _ = q;
        run_as(&hub, "b", "bo");
        card(
            &hub,
            &mut asks,
            "b",
            "Bash",
            every.clone(),
            Decision::AllowAlways,
            false,
        )
        .await
        .unwrap();
    }
    let rules = Store::open(&db).unwrap().rules().unwrap();
    assert!(
        rules.contains(&pilot_rule("ada", "Bash:rm -rf build")),
        "{rules:?}"
    );
    assert!(rules.contains(&"Bash:rm -rf dist".to_string()), "{rules:?}");
    let (hub, mut asks) = boot(&db, "ada");
    run_as(&hub, "b", "bo");
    run_as(&hub, "n", "new-pilot");
    let ran = |q: Option<ApprovalRequest>| q.is_none();
    assert!(
        ran(card(
            &hub,
            &mut asks,
            "r",
            "Bash",
            only.clone(),
            Decision::Deny,
            false
        )
        .await),
        "Ada's own rule answers Ada"
    );
    assert!(
        !ran(card(
            &hub,
            &mut asks,
            "b",
            "Bash",
            only.clone(),
            Decision::Deny,
            false
        )
        .await),
        "Ada's rule never answers Bo"
    );
    assert!(
        !ran(card(
            &hub,
            &mut asks,
            "n",
            "Bash",
            only.clone(),
            Decision::Deny,
            false
        )
        .await),
        "nor a Pilot made later"
    );
    for run in ["r", "b", "n"] {
        assert!(
            ran(card(
                &hub,
                &mut asks,
                run,
                "Bash",
                every.clone(),
                Decision::Deny,
                false
            )
            .await),
            "{run}: every Pilot"
        );
    }
}

/// A rule removed (Settings' Always allowed list: the store and the hub) asks again.
#[tokio::test]
async fn a_removed_rule_asks_again() {
    let dir = tempfile::tempdir().unwrap();
    let db = dir.path().join("nova.db");
    let call = json!({"command": "rm -rf build"});
    let (hub, mut asks) = boot(&db, "ada");
    card(
        &hub,
        &mut asks,
        "r",
        "Bash",
        call.clone(),
        Decision::AllowAlways,
        true,
    )
    .await
    .unwrap();
    assert!(
        card(
            &hub,
            &mut asks,
            "r",
            "Bash",
            call.clone(),
            Decision::Deny,
            false
        )
        .await
        .is_none(),
        "control: kept"
    );
    let rule = pilot_rule("ada", "Bash:rm -rf build");
    assert!(Store::open(&db).unwrap().remove_rule(&rule).unwrap());
    assert!(hub.remove_always(&rule));
    assert!(
        card(
            &hub,
            &mut asks,
            "r",
            "Bash",
            call.clone(),
            Decision::Deny,
            false
        )
        .await
        .is_some(),
        "asks again"
    );
    drop(hub);
    let (hub, mut asks) = boot(&db, "ada");
    assert!(
        card(&hub, &mut asks, "r", "Bash", call, Decision::Deny, false)
            .await
            .is_some(),
        "and after a restart"
    );
}

/// What stays one call only, and the card says why: a run asked for from another computer, and a read of a sign-in or
/// key (rule 6: Nova keeps no standing yes to one). Their "Always allow" keeps nothing and the next one asks. Control:
/// the person's own card may keep a rule, for its Pilot or every Pilot.
#[tokio::test]
async fn a_peers_run_and_a_credential_read_keep_no_rule_and_say_so_on_the_card() {
    let dir = tempfile::tempdir().unwrap();
    let db = dir.path().join("nova.db");
    let (hub, mut asks) = boot(&db, "ada");
    let push = json!({"command": "git push origin main"});
    let key = json!({"file_path": "/home/me/.ssh/id_ed25519"});
    let h = hub.clone();
    let p = push.clone();
    let mine = tokio::spawn(async move { h.request("r", "Bash", p).await });
    let q = asks.recv().await.unwrap();
    let terms = hub.always_terms(&q.id).unwrap();
    assert_eq!(
        (terms.once, terms.pilot.clone()),
        (None, Some(("ada".into(), "ADA".into()))),
        "control: own card keeps a rule"
    );
    hub.respond(&q.id, Decision::Deny);
    mine.await.unwrap();
    hub.set_run_peer("peer", Mode::Ask);
    hub.set_run_root("peer", "/repo".into());
    for (run, tool, input, why) in [
        ("peer", "Bash", push.clone(), ONCE_REMOTE),
        ("r", "Read", key.clone(), ONCE_SECRET),
    ] {
        for _ in 0..2 {
            let h = hub.clone();
            let i = input.clone();
            let call = tokio::spawn(async move { h.request(run, tool, i).await });
            let q = asks
                .recv()
                .await
                .unwrap_or_else(|| panic!("{run} {tool}: a card"));
            let terms = hub.always_terms(&q.id).unwrap();
            assert_eq!(
                terms.once,
                Some(why),
                "{run} {tool}: the card says a yes covers it only"
            );
            assert_eq!(terms.pilot, None, "{run} {tool}: no scope to pick");
            assert!(hub.respond(&q.id, Decision::AllowAlways));
            assert_eq!(
                call.await.unwrap(),
                Decision::Allow,
                "{run} {tool}: a yes for this call"
            );
        }
    }
    assert!(
        Store::open(&db).unwrap().rules().unwrap().is_empty(),
        "nothing kept"
    );
}

/// A team workspace's cap wins: under a workspace capped to Ask, no rule of either scope answers any class, and the
/// card says a yes covers that call only. Control: outside the workspace the same rules answer.
#[tokio::test]
async fn a_workspace_cap_wins_over_every_always_allow_rule_of_either_scope() {
    let classes: Vec<(&str, Value)> = vec![
        (
            "Write",
            json!({"file_path": "/repo/notes.md", "content": "x"}),
        ),
        ("Bash", json!({"command": "git push origin main"})),
        ("Bash", json!({"command": "npm install left-pad"})),
        ("Bash", json!({"command": "curl https://example.com"})),
        ("Bash", json!({"command": "rm -rf build"})),
        (
            "Write",
            json!({"file_path": "/elsewhere/notes.md", "content": "x"}),
        ),
        ("Bash", json!({"command": "cat //server/share/plan.txt"})),
        (APPROVAL_TOOL, send()),
    ];
    let rules = |scoped: bool| -> Vec<String> {
        // An edit's exact rule names its file in this OS's form, as the hub keeps it (`\repo\notes.md` on Windows);
        // written with `/` here, no rule answered it on Windows and the control asked.
        let file = |p: &str| {
            format!(
                "Write:{}",
                Path::new(p)
                    .components()
                    .collect::<std::path::PathBuf>()
                    .display()
            )
        };
        let keys = [
            "Write".to_string(),
            file("/elsewhere/notes.md"),
            // `/repo` is not on disk, so an edit there is read as one outside the folder: its exact rule.
            file("/repo/notes.md"),
            "Bash:git push origin main".into(),
            "Bash:npm install left-pad".into(),
            "Bash:curl https://example.com".into(),
            "Bash:rm -rf build".into(),
            "Bash:cat //server/share/plan.txt".into(),
            "connector:c-gmail:send".into(),
        ];
        keys.iter()
            .map(|k| {
                if scoped {
                    pilot_rule("ada", k)
                } else {
                    k.to_string()
                }
            })
            .collect()
    };
    for scoped in [false, true] {
        for capped in [true, false] {
            for (tool, input) in &classes {
                let (hub, mut asks) = ApprovalHub::new(Mode::Ask);
                hub.load_rules(rules(scoped), |_| {});
                run_as(&hub, "r", "ada");
                if capped {
                    hub.set_run_workspace_policy(
                        "r",
                        &WorkspacePolicy {
                            highest_mode: Mode::Ask,
                            ..Default::default()
                        },
                    );
                }
                let h = hub.clone();
                let i = input.clone();
                let tool = *tool;
                let mut call = tokio::spawn(async move { h.request("r", tool, i).await });
                let asked = tokio::select! {
                    d = &mut call => { assert!(d.unwrap().allowed()); None }
                    q = asks.recv() => Some(q.unwrap()),
                };
                match (capped, asked) {
                    (true, Some(q)) => {
                        assert_eq!(
                            hub.always_terms(&q.id).unwrap().once,
                            Some(ONCE_CAPPED),
                            "{tool} {input}"
                        );
                        hub.respond(&q.id, Decision::AllowAlways);
                        call.await.unwrap();
                        assert_eq!(
                            hub.always_rules().len(),
                            rules(scoped).len(),
                            "{tool}: nothing kept under the cap"
                        );
                    }
                    (true, None) => panic!(
                        "scoped {scoped}: a rule answered {tool} {input} under the workspace's Ask"
                    ),
                    (false, Some(q)) => panic!(
                        "control, scoped {scoped}: {tool} {input} asked: {}",
                        q.label
                    ),
                    (false, None) => {}
                }
            }
        }
    }
}

/// A store made before scopes (its rules bare keys) opens with every rule for every Pilot.
#[tokio::test]
async fn a_store_made_before_scopes_keeps_each_rule_for_every_pilot() {
    let dir = tempfile::tempdir().unwrap();
    let db = dir.path().join("nova.db");
    Store::open(&db)
        .unwrap()
        .add_rule("Bash:npm run deploy")
        .unwrap();
    let (hub, mut asks) = boot(&db, "ada");
    run_as(&hub, "n", "new-pilot");
    for run in ["r", "n"] {
        let q = card(
            &hub,
            &mut asks,
            run,
            "Bash",
            json!({"command": "npm run deploy"}),
            Decision::Deny,
            false,
        )
        .await;
        assert!(q.is_none(), "{run}: an old rule answers every Pilot");
    }
}

/// Ask `tool` `input` in run `run` through `request`: (the card, if one showed, and what it says a yes covers; what
/// `request` returned to the agent), the card answered `d` with every Pilot as its scope.
async fn asked(
    hub: &Arc<ApprovalHub>,
    asks: &mut UnboundedReceiver<ApprovalRequest>,
    run: &'static str,
    tool: &'static str,
    input: Value,
    d: Decision,
) -> (Option<Option<&'static str>>, Decision) {
    let h = hub.clone();
    let mut call = tokio::spawn(async move { h.request(run, tool, input).await });
    tokio::select! {
        got = &mut call => (None, got.unwrap()),
        q = asks.recv() => {
            let q = q.expect("a card");
            let once = hub.always_terms(&q.id).expect("its terms").once;
            hub.set_always_scope(&q.id, false);
            assert!(hub.respond(&q.id, d), "{tool}: the card was open");
            (Some(once), call.await.unwrap())
        }
    }
}

/// A connector send after the run read outside content (the web, another connector) asks
/// whatever send rule exists, of either scope, and its yes covers that call only and keeps no rule. Control: with
/// nothing read outside, the send rule answers.
#[tokio::test]
async fn a_send_after_outside_content_asks_whatever_send_rule_there_is_and_keeps_none() {
    let dir = tempfile::tempdir().unwrap();
    let db = dir.path().join("nova.db");
    Store::open(&db)
        .unwrap()
        .put_connector(&gmail_row())
        .unwrap();
    let (hub, mut asks) = boot(&db, "ada");
    for rule in [
        format!("connector:{GMAIL}:send"),
        pilot_rule("ada", &format!("connector:{GMAIL}:send")),
    ] {
        hub.add_always(rule.clone());
        run_as(&hub, "clean", "ada");
        assert_eq!(
            asked(
                &hub,
                &mut asks,
                "clean",
                APPROVAL_TOOL,
                send(),
                Decision::Deny
            )
            .await,
            (None, Decision::Allow),
            "control {rule}: the send rule answers a run that read nothing outside"
        );
        run_as(&hub, "read", "ada");
        hub.set_read_outside("read", vec!["web".into()]);
        assert_eq!(
            asked(
                &hub,
                &mut asks,
                "read",
                APPROVAL_TOOL,
                send(),
                Decision::AllowAlways
            )
            .await,
            (Some(Some(ONCE_OUTSIDE)), Decision::Allow),
            "{rule}: after the web the send asks, for this call only"
        );
        assert!(hub.remove_always(&rule));
    }
    run_as(&hub, "fresh", "ada");
    hub.set_read_outside("fresh", vec!["c-slack".into()]);
    assert_eq!(
        asked(
            &hub,
            &mut asks,
            "fresh",
            APPROVAL_TOOL,
            send(),
            Decision::AllowAlways
        )
        .await,
        (Some(Some(ONCE_OUTSIDE)), Decision::Allow),
        "with no rule its card is for this call only too"
    );
    assert!(
        hub.always_rules().is_empty(),
        "no rule kept: {:?}",
        hub.always_rules()
    );
}

/// An exact call's rule names everything its check read, the run's folder included for
/// a relative path; a call with no such rule is answered by no rule and its card covers that call only.
#[tokio::test]
async fn an_exact_call_is_answered_only_by_a_rule_naming_all_it_reads() {
    let dir = tempfile::tempdir().unwrap();
    let (a, b) = (dir.path().join("x/a"), dir.path().join("y/b"));
    std::fs::create_dir_all(&a).unwrap();
    std::fs::create_dir_all(&b).unwrap();
    let db = dir.path().join("nova.db");
    let (hub, mut asks) = boot(&db, "ada");
    let in_a = |run: &str| {
        run_as(&hub, run, "ada");
        hub.set_run_root(run, a.clone());
    };
    // a. An edit whose paths cannot be read: an in-folder `Write` rule never answers it, and it keeps no rule.
    hub.add_always("Write".into());
    in_a("w");
    for odd in [
        json!({"file_path": 5, "content": "x"}),
        json!({"paths": [1], "content": "x"}),
    ] {
        assert_eq!(
            asked(
                &hub,
                &mut asks,
                "w",
                "Write",
                odd.clone(),
                Decision::AllowAlways
            )
            .await,
            (Some(Some(ONCE_ASK)), Decision::Allow),
            "{odd}: asked, for this call only"
        );
    }
    assert!(hub.remove_always("Write"));
    assert!(
        hub.always_rules().is_empty(),
        "a: nothing kept: {:?}",
        hub.always_rules()
    );
    // b. A Glob whose pattern names another machine: a `Glob` rule never answers it; its own rule names the pattern.
    hub.add_always("Glob".into());
    let far = json!({"pattern": "//server/share/**/*.md"});
    assert!(
        asked(
            &hub,
            &mut asks,
            "w",
            "Glob",
            far.clone(),
            Decision::AllowAlways
        )
        .await
        .0
        .is_some(),
        "b: asked"
    );
    assert!(hub.remove_always("Glob"));
    assert_eq!(
        asked(&hub, &mut asks, "w", "Glob", far, Decision::Deny)
            .await
            .0,
        None,
        "b: its own rule answers it"
    );
    let other = json!({"pattern": "//other/share/**/*.md"});
    assert!(
        asked(&hub, &mut asks, "w", "Glob", other, Decision::Deny)
            .await
            .0
            .is_some(),
        "b: another share asks"
    );
    // c. Codex's grantRoot is part of an edit's rule: the same file with another grantRoot asks.
    let file = a.join("main.rs").to_string_lossy().into_owned();
    let grant = |g: &str| json!({"file_path": file, "content": "x", "grantRoot": g});
    assert!(
        asked(
            &hub,
            &mut asks,
            "w",
            "Write",
            grant("/tmp"),
            Decision::AllowAlways
        )
        .await
        .0
        .is_some(),
        "c: asked"
    );
    assert_eq!(
        asked(&hub, &mut asks, "w", "Write", grant("/tmp"), Decision::Deny)
            .await
            .0,
        None,
        "c: its rule answers it"
    );
    for g in ["/etc", ".git"] {
        assert!(
            asked(&hub, &mut asks, "w", "Write", grant(g), Decision::Deny)
                .await
                .0
                .is_some(),
            "c: grantRoot {g} asks"
        );
    }
    // 4. A relative path is kept with the run's folder: the same words in another project ask.
    for rel in [".git/hooks/pre-commit", "../notes.md"] {
        let edit = json!({"file_path": rel, "content": "x"});
        assert!(
            asked(
                &hub,
                &mut asks,
                "w",
                "Write",
                edit.clone(),
                Decision::AllowAlways
            )
            .await
            .0
            .is_some(),
            "{rel}: asked"
        );
        assert_eq!(
            asked(&hub, &mut asks, "w", "Write", edit.clone(), Decision::Deny)
                .await
                .0,
            None,
            "{rel}: kept in a"
        );
        run_as(&hub, "inb", "ada");
        hub.set_run_root("inb", b.clone());
        assert!(
            asked(&hub, &mut asks, "inb", "Write", edit, Decision::Deny)
                .await
                .0
                .is_some(),
            "{rel}: another project asks"
        );
    }
    assert!(
        hub.always_rules()
            .iter()
            .all(|r| !r.contains(":.git") && !r.contains(":../")),
        "no rule names a bare relative path: {:?}",
        hub.always_rules()
    );
}

/// Nova's hub is the only keeper of a saved rule. An "Always allow" the hub keeps reaches the
/// agent as a plain Allow (never the CLI's own "for the session" grant, which Remove in Settings could not take back),
/// for an exact class and for a plain one, and the next identical call is answered by the hub's rule.
#[tokio::test]
async fn an_always_allow_reaches_the_agent_as_a_plain_allow() {
    let dir = tempfile::tempdir().unwrap();
    let db = dir.path().join("nova.db");
    let (hub, mut asks) = boot(&db, "ada");
    for input in [
        json!({"command": "rm -rf build"}),
        json!({"command": "git push origin main"}),
    ] {
        assert_eq!(
            asked(
                &hub,
                &mut asks,
                "r",
                "Bash",
                input.clone(),
                Decision::AllowAlways
            )
            .await,
            (Some(None), Decision::Allow),
            "{input}: the agent hears Allow"
        );
        assert_eq!(
            asked(&hub, &mut asks, "r", "Bash", input.clone(), Decision::Deny).await,
            (None, Decision::Allow),
            "{input}: the hub answers"
        );
    }
}
