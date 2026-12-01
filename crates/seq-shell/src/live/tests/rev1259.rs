// Review of PR 1259 (adopted): revoking a scope on 614b while a run is going. Included as a child of `mod tests` in
// crates/seq-shell/src/live.rs. Temp dirs and an in-memory store only.
use super::*;
use sequence_core::approval::Decision;
use sequence_core::connectors as cx;

/// Plan, "How a grant is revoked": "One click on a scope pill turns it off; the next call in that scope is refused (no
/// restart: the wrapper reads the grant on each call)", and `connector_set_scope`'s own doc: "the wrapper reads it on
/// the next call". The stdio wrapper (Gmail) read its grant once at launch, and the app's `approve` op it asks before
/// each call never looked at the stored grant. So Send turned off mid-run still let the run's `send_email` through
/// (here in Skip, where the hub does not ask). #1205: the wrapper now asks the app for the grant on each call (seqd's
/// `a_scope_turned_off_mid_run_stops_the_next_read`); this keeps the app's own check behind it.
#[tokio::test]
async fn rev_a_send_pill_turned_off_mid_run_refuses_the_running_wrappers_next_send() {
    let dir = scratch("rev1259-revoke");
    let app = live_app(&dir, vec![]);
    let live = &app.live;
    let thread = thread_of(live, "claude");
    let mut c: cx::Connector = serde_json::from_value(
        json!({"id": "c-gmail", "name": "Gmail", "server": "seqc_gmail",
        "kind": "stdio", "command": "npx", "args": ["-y", "@gongrzhe/server-gmail-autoauth-mcp"],
        "providers": {"claude": true}, "created_at": 0}),
    )
    .unwrap();
    c.grants = [cx::Scope::Read, cx::Scope::Send].into();
    live.store.lock().unwrap().put_connector(&c).unwrap();
    let run = "run-rev1259";
    assert!(live.activate_run(run, thread));
    live.hub.set_run_mode(run, Mode::Skip);
    // The run's Gmail wrapper as launched, while Send was on.
    let (launches, _) = live.connector_launches("claude", thread, run, 0, None);
    let args = launches
        .iter()
        .find(|l| l.name == "seqc_gmail")
        .unwrap()
        .args
        .clone();
    // #1205: no grant on the command line; the wrapper asks the app for the stored row's.
    assert!(
        !args.iter().any(|a| a == "--grants" || a == "--read"),
        "{args:?}"
    );
    // The person turns Send off on 614b while the run is going.
    cx::set_scope(
        &live.store.lock().unwrap(),
        "c-gmail",
        cx::Scope::Send,
        false,
    )
    .unwrap();
    // A wrapper still holding the grant from before (Read and Send) passes send_email and asks the app.
    let running = c.clone();
    assert!(cx::refusal(&running, &json!(1), "send_email").is_none());
    let h = AppHarness(live.clone());
    let caller = Caller {
        run_id: run.into(),
        depth: 0,
    };
    let input = cx::approval_input(
        "c-gmail",
        "Gmail",
        "send_email",
        &json!({"to": "x@example.test", "body": "hi"}),
    );
    let d = h.approve(&caller, cx::APPROVAL_TOOL, &input).await;
    let _ = std::fs::remove_dir_all(&dir);
    assert_ne!(
        d,
        Decision::Allow,
        "Send is off in the store, yet the running Gmail wrapper's send_email was allowed"
    );
}
