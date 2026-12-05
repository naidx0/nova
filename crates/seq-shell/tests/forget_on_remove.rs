//! #1051 PART B: removing a connector forgets its "Always allow" rules in the live hub, so a connector added again
//! under the same id asks its first call without a restart. One test per entry point: `Api::connector_remove` (a
//! connector id) and `Api::tools_remove` (a catalogue entry id).
//!
//! The call is a write: a send asks whatever rule is saved (`send_asks`), so only a write shows a rule that outlived
//! its row. Fixtures only: an in-memory store, and a throwaway debug profile for the secrets a remove deletes; no
//! keychain item is read or written and no server starts.
//!
//! The tool both tests connect is Linear. They used Gmail and Drive until Connect stopped installing a server for a
//! service that comes through the person's agent; what they check, the rule forgotten on remove, is the same.
use seq_shell::Api;
use sequence_core::approval::{ApprovalHub, Decision, Mode};
use sequence_core::asks::ApprovalRequest;
use sequence_core::connectors::{approval_input, stamp_scope, APPROVAL_TOOL};
use sequence_core::sync::Mutex;
use std::sync::Arc;
use std::time::Duration;
use tokio::sync::mpsc::UnboundedReceiver;

/// The tests share the process's environment: one at a time, each with its own profile.
static ENV: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

fn api() -> (Api, UnboundedReceiver<ApprovalRequest>) {
    let (hub, asks) = ApprovalHub::new(Mode::Ask);
    hub.set_run_mode("r", Mode::Ask);
    let api = Api {
        store: Arc::new(Mutex::new(sequence_core::Store::memory_db().unwrap())),
        trace_db_path: None,
        hub,
        socket: std::path::PathBuf::new(),
        runs: Arc::default(),
        events: Arc::new(seq_shell::NoEvents),
        live: Default::default(),
    };
    (api, asks)
}

/// Every rule a person could have saved for connector `id`, before and after scopes.
fn always_allow(api: &Api, id: &str) {
    for r in ["", ":read", ":draft", ":write", ":send"] {
        api.hub.add_always(format!("connector:{id}{r}"));
    }
}

/// Whether the first call to `tool` on connector `id` asks (true) or runs unasked on a saved rule (false). The stored
/// row stamps the call's scope, as the app's door does.
async fn asks(
    api: &Api,
    asks: &mut UnboundedReceiver<ApprovalRequest>,
    id: &str,
    tool: &str,
) -> bool {
    let row = api.store.lock().unwrap().connector(id).unwrap();
    let row = row.expect("the connector is there");
    let input = approval_input(id, &row.name, tool, &serde_json::json!({}));
    let input = stamp_scope(&input, Some(&row));
    let hub = api.hub.clone();
    let mut call = tokio::spawn(async move { hub.request("r", APPROVAL_TOOL, input).await });
    let out = tokio::time::timeout(Duration::from_secs(10), async {
        tokio::select! {
            d = &mut call => {
                assert!(d.unwrap().allowed(), "refused without asking");
                false
            }
            q = asks.recv() => {
                assert!(api.hub.respond(&q.unwrap().id, Decision::Deny));
                call.await.unwrap();
                true
            }
        }
    })
    .await;
    out.expect("the call neither ran nor asked in 10 s")
}

#[tokio::test]
async fn a_connector_removed_and_added_again_asks_its_first_write() {
    let _one = ENV.lock().await;
    let profile = tempfile::tempdir().unwrap();
    std::env::set_var(seq_vault::DEBUG_PROFILE_VAR, profile.path());
    let (api, mut q) = api();
    let id = api.tools_connect("linear".into(), None).unwrap().id;
    always_allow(&api, &id);
    assert!(
        !asks(&api, &mut q, &id, "create_issue").await,
        "control: the saved write rule answers"
    );
    assert!(api.connector_remove(id.clone()).unwrap());
    let again = api.tools_connect("linear".into(), None).unwrap().id;
    assert_eq!(again, id, "added again under the same id");
    assert!(
        asks(&api, &mut q, &id, "create_issue").await,
        "the removed connector's rule answered the new one's first write"
    );
}

#[tokio::test]
async fn a_tool_removed_and_added_again_asks_its_first_write() {
    let _one = ENV.lock().await;
    let profile = tempfile::tempdir().unwrap();
    std::env::set_var(seq_vault::DEBUG_PROFILE_VAR, profile.path());
    let (api, mut q) = api();
    let id = api.tools_connect("linear".into(), None).unwrap().id;
    always_allow(&api, &id);
    assert!(
        !asks(&api, &mut q, &id, "create_issue").await,
        "control: the saved write rule answers"
    );
    assert!(api.tools_remove("linear".into()).unwrap());
    let again = api.tools_connect("linear".into(), None).unwrap().id;
    assert_eq!(again, id, "added again under the same id");
    assert!(
        asks(&api, &mut q, &id, "create_issue").await,
        "the removed tool's rule answered the new one's first write"
    );
}

/// Removing a Pilot removes its own "Always allow" rules (`@<id>/...`) from the hub and the
/// store, so a new Pilot of the same name (which gets the same id) inherits none. A rule for every Pilot stays.
#[tokio::test]
async fn removing_a_pilot_removes_its_own_always_allow_rules() {
    use sequence_core::approval::pilot_rule;
    use sequence_core::teammates::Draft;
    let (api, _asks) = api();
    let draft = || Draft {
        name: "Ada".into(),
        agent: "claude".into(),
        ..Default::default()
    };
    let ada = api.teammate_save(draft(), None, None).unwrap();
    let own = pilot_rule(&ada.id, "Bash:rm -rf build");
    for r in [own.clone(), "Bash:rm -rf dist".to_string()] {
        api.hub.add_always(r.clone());
        api.store.lock().unwrap().add_rule(&r).unwrap();
    }
    assert!(api.teammate_remove(ada.id.clone()).unwrap());
    let again = api.teammate_save(draft(), None, None).unwrap();
    assert_eq!(
        again.id, ada.id,
        "control: the new Ada has the old one's id"
    );
    let kept = api.store.lock().unwrap().rules().unwrap();
    assert_eq!(
        kept,
        vec!["Bash:rm -rf dist".to_string()],
        "the store keeps only the rule for every Pilot"
    );
    assert_eq!(
        api.hub.always_rules(),
        vec!["Bash:rm -rf dist".to_string()],
        "and so does the hub"
    );
}
