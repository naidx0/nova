//! Reviewer's tests for PR 1263 (#1051), written from the done-when before reading the builder's tests:
//! after `connector_remove` or `tools_remove`, the same id added again asks on its first write AND first read, and the
//! scoped rules `connector:{id}:{scope}` (and the old `connector:{id}`) are gone from the live hub. Another connector's
//! rules stay. Fixtures only: an in-memory store, a throwaway debug profile for the credential store.
use seq_shell::Api;
use sequence_core::approval::{ApprovalHub, Decision, Mode};
use sequence_core::asks::ApprovalRequest;
use sequence_core::connectors::{approval_input, stamp_scope, Connector, APPROVAL_TOOL};
use sequence_core::sync::Mutex;
use serde_json::{json, Value};
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;
use tokio::sync::mpsc::UnboundedReceiver;

/// A throwaway debug profile for the secrets a remove deletes, one test at a time (the environment is the process's;
/// builder: a guarded temp dir, removed when the test ends).
async fn profile() -> (tokio::sync::MutexGuard<'static, ()>, tempfile::TempDir) {
    static ENV: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());
    let g = ENV.lock().await;
    let p = tempfile::tempdir().unwrap();
    std::env::set_var(seq_vault::DEBUG_PROFILE_VAR, p.path());
    (g, p)
}

fn api() -> (Api, UnboundedReceiver<ApprovalRequest>) {
    let (hub, asks) = ApprovalHub::new(Mode::Ask);
    let api = Api {
        store: Arc::new(Mutex::new(sequence_core::Store::memory_db().unwrap())),
        trace_db_path: None,
        hub,
        socket: PathBuf::new(),
        runs: Arc::default(),
        events: Arc::new(seq_shell::NoEvents),
        live: Default::default(),
    };
    (api, asks)
}

fn row(id: &str) -> Connector {
    serde_json::from_value(json!({
        "id": id, "name": "Gmail", "server": "seqc_gmail", "kind": "stdio", "command": "npx",
        "args": ["-y", "@gongrzhe/server-gmail-autoauth-mcp"], "created_at": 0
    }))
    .unwrap()
}

#[derive(Debug, PartialEq)]
enum Out {
    Ran,
    Asked,
    Refused,
}

async fn call(
    api: &Api,
    asks: &mut UnboundedReceiver<ApprovalRequest>,
    run: &str,
    id: &str,
    tool: &str,
    answer: Decision,
) -> Out {
    let c = api.store.lock().unwrap().connector(id).unwrap();
    let input = stamp_scope(&approval_input(id, "Gmail", tool, &json!({})), c.as_ref());
    let (h, r) = (api.hub.clone(), run.to_string());
    let mut j = tokio::spawn(async move { h.request(&r, APPROVAL_TOOL, input).await });
    tokio::time::timeout(Duration::from_secs(10), async {
        tokio::select! {
            d = &mut j => if d.unwrap().allowed() { Out::Ran } else { Out::Refused },
            q = asks.recv() => {
                let q = q.unwrap();
                assert!(api.hub.respond(&q.id, answer));
                j.await.unwrap();
                Out::Asked
            }
        }
    })
    .await
    .expect("the call neither ran nor asked in 10 s")
}

fn rules_of(api: &Api, id: &str) -> Vec<String> {
    api.hub
        .always_rules()
        .into_iter()
        .filter(|r| sequence_core::approval::is_connector_rule(r, id))
        .collect()
}

fn seed(api: &Api, id: &str) {
    for s in ["", ":read", ":draft", ":write", ":send"] {
        api.hub.add_always(format!("connector:{id}{s}"));
    }
}

/// connector_remove: every rule of the removed id leaves the live hub, another connector's stay; the row added again
/// under the same id asks its first read and its first write (in a run that had them answered by rules before).
#[tokio::test]
async fn connector_remove_forgets_the_hubs_rules_and_a_readded_id_asks_read_and_write() {
    let _profile = profile().await;
    let (api, mut asks) = api();
    for id in ["c-rev1263a", "c-rev1263a-2"] {
        api.store.lock().unwrap().put_connector(&row(id)).unwrap();
        seed(&api, id);
    }
    api.hub.set_run_mode("r", Mode::Ask);
    // Control: the rules answer before the remove.
    for tool in ["read_email", "modify_email"] {
        let o = call(&api, &mut asks, "r", "c-rev1263a", tool, Decision::Deny).await;
        assert_eq!(o, Out::Ran, "control {tool}");
    }
    assert!(api.connector_remove("c-rev1263a".into()).unwrap());
    assert_eq!(rules_of(&api, "c-rev1263a"), Vec::<String>::new());
    assert_eq!(
        rules_of(&api, "c-rev1263a-2").len(),
        5,
        "another connector's rules stay"
    );
    api.store
        .lock()
        .unwrap()
        .put_connector(&row("c-rev1263a"))
        .unwrap();
    for tool in ["modify_email", "read_email"] {
        let o = call(&api, &mut asks, "r", "c-rev1263a", tool, Decision::Deny).await;
        assert_eq!(o, Out::Asked, "re-added: first {tool}");
    }
    // A removal of an id that is not there forgets nothing.
    assert!(!api.connector_remove("c-nothing".into()).unwrap());
    assert_eq!(rules_of(&api, "c-rev1263a-2").len(), 5);
}

/// tools_remove (catalogue id) forgets the real connector id's rules; tools_connect again gives the same id, which asks.
/// The tool is Linear: Connect installs no server for Gmail any more (it comes through the person's agent). Linear has
/// no scope table, so its read is the tool its listing hinted read-only (`read_hints`) and its write any other.
#[tokio::test]
async fn tools_remove_forgets_the_real_ids_rules_and_the_reconnected_id_asks() {
    let _profile = profile().await;
    let (api, mut asks) = api();
    let c = api.tools_connect("linear".into(), None).unwrap();
    seed(&api, &c.id);
    let mut other = row("c-rev1263b-other");
    other.name = "Other mail".into();
    api.store.lock().unwrap().put_connector(&other).unwrap();
    seed(&api, "c-rev1263b-other");
    api.hub.set_run_mode("r", Mode::Ask);
    assert!(api.tools_remove("linear".into()).unwrap());
    assert_eq!(rules_of(&api, &c.id), Vec::<String>::new());
    assert_eq!(rules_of(&api, "c-rev1263b-other").len(), 5);
    let mut again = api.tools_connect("linear".into(), None).unwrap();
    assert_eq!(again.id, c.id, "the catalogue gives the same id again");
    again.read_hints.insert("list_issues".into());
    api.store.lock().unwrap().put_connector(&again).unwrap();
    for tool in ["create_issue", "list_issues"] {
        let o = call(&api, &mut asks, "r", &again.id, tool, Decision::Deny).await;
        assert_eq!(o, Out::Asked, "reconnected: first {tool}");
    }
    assert!(!api.tools_remove("linear-nope".into()).unwrap_or(false));
}

/// Extra (reviewer): a card still open when the connector is removed, answered "Always allow" after, must not bring
/// the removed id's rule back for the next connector under that id. The remove withdraws the card (answered no), so the
/// late answer finds nothing to answer (builder: the contract the fix chose).
#[tokio::test]
async fn an_always_answered_after_the_remove_does_not_survive_it() {
    let _profile = profile().await;
    let (api, mut asks) = api();
    api.store
        .lock()
        .unwrap()
        .put_connector(&row("c-rev1263d"))
        .unwrap();
    api.hub.set_run_mode("r", Mode::Ask);
    let c = api.store.lock().unwrap().connector("c-rev1263d").unwrap();
    let input = stamp_scope(
        &approval_input("c-rev1263d", "Gmail", "modify_email", &json!({})),
        c.as_ref(),
    );
    let h = api.hub.clone();
    let j = tokio::spawn(async move { h.request("r", APPROVAL_TOOL, input).await });
    let q = tokio::time::timeout(Duration::from_secs(10), asks.recv())
        .await
        .unwrap()
        .unwrap();
    // Control: another connector's card, open at the same time, stays open.
    api.store
        .lock()
        .unwrap()
        .put_connector(&row("c-rev1263e"))
        .unwrap();
    let other = approval_input("c-rev1263e", "Gmail", "modify_email", &json!({}));
    let h = api.hub.clone();
    let k = tokio::spawn(async move { h.request("r", APPROVAL_TOOL, other).await });
    let q2 = tokio::time::timeout(Duration::from_secs(10), asks.recv())
        .await
        .unwrap()
        .unwrap();
    assert!(api.connector_remove("c-rev1263d".into()).unwrap());
    assert!(
        !api.hub.respond(&q.id, Decision::AllowAlways),
        "the removed connector's card was still open"
    );
    assert_eq!(j.await.unwrap(), Decision::Deny, "the withdrawn call ran");
    assert!(
        api.hub.respond(&q2.id, Decision::Allow),
        "another connector's card was withdrawn"
    );
    assert_eq!(k.await.unwrap(), Decision::Allow);
    assert_eq!(
        rules_of(&api, "c-rev1263d"),
        Vec::<String>::new(),
        "an Always on a removed connector's card outlived the remove"
    );
    let _: Value = Value::Null;
}

/// Saves each new rule into the Api's store, as the app does (`native/data` boot), after `before` ran.
fn save_rules(api: &Arc<Api>, before: impl Fn(&Api) + Send + Sync + 'static) {
    let w = Arc::downgrade(api);
    api.hub.load_rules(Vec::new(), move |r| {
        if let Some(api) = w.upgrade() {
            before(&api);
            let _ = api.store.lock().unwrap().add_rule(r);
        }
    });
}

fn saved_of(api: &Api, id: &str) -> Vec<String> {
    let rules = api.store.lock().unwrap().rules().unwrap();
    rules
        .into_iter()
        .filter(|r| sequence_core::approval::is_connector_rule(r, id))
        .collect()
}

/// Builder (#1051, noticed in review): "Always allow" answered just before the remove, with the asking task's rule write
/// landing after `forget_connector`, keeps no rule, live or saved. The interleaving is fixed, not timed: on this
/// one-thread runtime the woken task cannot run between the answer and the remove (no await between them). The call
/// answered before the remove still runs; the id added again asks its first write.
#[tokio::test]
async fn an_always_answered_just_before_the_remove_is_not_written_after_it() {
    let _profile = profile().await;
    let (api, mut asks) = api();
    let api = Arc::new(api);
    save_rules(&api, |_| {});
    let id = "c-rev1263f";
    api.store.lock().unwrap().put_connector(&row(id)).unwrap();
    api.hub.set_run_mode("r", Mode::Ask);
    let c = api.store.lock().unwrap().connector(id).unwrap();
    let input = stamp_scope(
        &approval_input(id, "Gmail", "modify_email", &json!({})),
        c.as_ref(),
    );
    let h = api.hub.clone();
    let j = tokio::spawn(async move { h.request("r", APPROVAL_TOOL, input).await });
    let q = tokio::time::timeout(Duration::from_secs(10), asks.recv())
        .await
        .unwrap()
        .unwrap();
    assert!(api.hub.respond(&q.id, Decision::AllowAlways));
    assert!(api.connector_remove(id.into()).unwrap());
    assert!(
        j.await.unwrap().allowed(),
        "the call answered before the remove"
    );
    assert_eq!(rules_of(&api, id), Vec::<String>::new(), "the live rule");
    assert_eq!(saved_of(&api, id), Vec::<String>::new(), "the saved rule");
    api.store.lock().unwrap().put_connector(&row(id)).unwrap();
    let o = call(&api, &mut asks, "r", id, "modify_email", Decision::Deny).await;
    assert_eq!(o, Out::Asked, "added again: first write");
}

/// Builder (#1051): the remove landing between the hub's rule write and its save (the save hook runs it first) leaves
/// no saved rule either: the store saves no rule of a connector it no longer holds. Control: another connector's rule,
/// answered the same way with no remove, is saved.
#[tokio::test]
async fn a_remove_between_the_rule_write_and_its_save_leaves_no_saved_rule() {
    let _profile = profile().await;
    let (api, mut asks) = api();
    let api = Arc::new(api);
    let id = "c-rev1263h";
    save_rules(&api, move |a| {
        let _ = a.connector_remove(id.into());
    });
    for c in [id, "c-rev1263h-2"] {
        api.store.lock().unwrap().put_connector(&row(c)).unwrap();
    }
    api.hub.set_run_mode("r", Mode::Ask);
    let o = call(
        &api,
        &mut asks,
        "r",
        id,
        "modify_email",
        Decision::AllowAlways,
    )
    .await;
    assert_eq!(o, Out::Asked);
    assert!(api.store.lock().unwrap().connector(id).unwrap().is_none());
    assert_eq!(rules_of(&api, id), Vec::<String>::new(), "the live rule");
    assert_eq!(saved_of(&api, id), Vec::<String>::new(), "the saved rule");
    let o = call(
        &api,
        &mut asks,
        "r",
        "c-rev1263h-2",
        "modify_email",
        Decision::AllowAlways,
    )
    .await;
    assert_eq!(o, Out::Asked);
    assert_eq!(saved_of(&api, "c-rev1263h-2").len(), 1, "control: saved");
}

/// Builder (#1051, noticed in review): the remove also clears what a live run remembers it allowed. In a friend's run in
/// Skip (a scope already allowed in the run goes through), the same id added again in the same run asks its first call.
#[tokio::test]
async fn a_connector_added_again_in_the_same_run_asks_its_first_call() {
    let _profile = profile().await;
    let (api, mut asks) = api();
    let id = "c-rev1263g";
    api.store.lock().unwrap().put_connector(&row(id)).unwrap();
    api.hub.set_run_peer("r", Mode::Skip);
    let o = call(&api, &mut asks, "r", id, "modify_email", Decision::Allow).await;
    assert_eq!(o, Out::Asked, "the run's first write");
    let o = call(&api, &mut asks, "r", id, "modify_email", Decision::Deny).await;
    assert_eq!(o, Out::Ran, "control: the run remembers the allowed scope");
    assert!(api.connector_remove(id.into()).unwrap());
    api.store.lock().unwrap().put_connector(&row(id)).unwrap();
    let o = call(&api, &mut asks, "r", id, "modify_email", Decision::Deny).await;
    assert_eq!(o, Out::Asked, "added again in the same run: first write");
}
