//! Connector wrappers, scoped secrets and the connector door.
use super::*;

/// Slice 9 (measured Nov 19): a run's connector wrapper hides a long list behind tool search only for an agent that
/// does not search on its own; a Claude run gets the list whole.
#[test]
fn only_an_agent_that_does_not_search_on_its_own_gets_the_wrappers_tool_search() {
    let dir = scratch("conn-search-over");
    let app = live_app(&dir, vec![]);
    let live = &app.live;
    let row = json!({"id": "c-mail", "name": "Mail", "server": "seqc_mail", "kind": "stdio", "command": "npx",
        "args": ["mail"], "providers": {"claude": true, "codex": true}, "created_at": 0});
    let c: sequence_core::connectors::Connector = serde_json::from_value(row).unwrap();
    live.store.lock().unwrap().put_connector(&c).unwrap();
    for (agent, searched) in [("claude", false), ("codex", true)] {
        let thread = thread_of(live, agent);
        let (launches, _) = live.connector_launches(agent, thread, "run-search", 0, None, false);
        let l = launches
            .iter()
            .find(|l| l.args.contains(&"c-mail".to_string()));
        let args = &l.unwrap_or_else(|| panic!("{agent}: no wrapper")).args;
        let at = args.iter().position(|a| a == "--search-over");
        assert_eq!(at.is_some(), searched, "{agent}: {args:?}");
        if let Some(i) = at {
            let over = sequence_core::toolsearch::DEFER_OVER_BYTES.to_string();
            assert_eq!(args[i + 1], over);
            assert!(
                !args.contains(&"npx".to_string()),
                "no command line: {args:?}"
            );
        }
    }
    let _ = std::fs::remove_dir_all(&dir);
}

/// A run's wrapper is bound to the save its row was launched from: removed and added again under the same id, the old
/// run's registered command line is refused, as is one whose `--rev` was changed to the new save's.
#[tokio::test]
async fn an_old_runs_wrapper_cannot_start_a_connector_added_again() {
    use seq_mcp::Harness;
    use sequence_core::connectors as cx;
    let dir = scratch("conn-rev");
    let app = live_app(&dir, vec![]);
    let live = &app.live;
    let put = || {
        let c: cx::Connector = serde_json::from_value(json!({"id": "c-mail", "name": "Mail",
            "server": "seqc_mail", "kind": "stdio", "command": "npx", "args": ["mail"], "created_at": 0}))
        .unwrap();
        live.store.lock().unwrap().put_connector(&c).unwrap();
        live.store
            .lock()
            .unwrap()
            .connector("c-mail")
            .unwrap()
            .unwrap()
    };
    let first = put();
    let launch = cx::launch(&first, "seqd", "S", Some("run-rev"));
    live.register_connector_launches("run-rev", std::slice::from_ref(&launch));
    let h = AppHarness(live.clone());
    let caller = seq_mcp::Caller {
        run_id: "run-rev".into(),
        depth: 0,
    };
    let argv = launch.args[1..].to_vec();
    assert!(h
        .connector_run_authorize(&caller, "c-mail", &argv)
        .await
        .unwrap());
    live.store
        .lock()
        .unwrap()
        .delete_connector("c-mail")
        .unwrap();
    let again = put();
    assert_ne!(again.launch_rev, first.launch_rev);
    assert!(!h
        .connector_run_authorize(&caller, "c-mail", &argv)
        .await
        .unwrap());
    let mut forged = argv.clone();
    let at = forged.iter().position(|a| a == "--rev").unwrap();
    forged[at + 1] = again.launch_rev.clone();
    assert!(!h
        .connector_run_authorize(&caller, "c-mail", &forged)
        .await
        .unwrap());
    let _ = std::fs::remove_dir_all(&dir);
}

/// Every request a running wrapper makes is checked against its row's current save, not only its start: removed and
/// added again under the same id while an old wrapper still runs, that wrapper's next request is refused, and one
/// launched from the new save is answered.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn an_old_wrappers_next_request_is_refused_once_its_connector_is_added_again() {
    use sequence_core::connectors as cx;
    use tokio::io::{AsyncBufReadExt, AsyncWriteExt};
    let dir = scratch("conn-rev-each");
    let app = live_app(&dir, vec![]);
    let live = &app.live;
    let thread = thread_of(live, "claude");
    let put = || {
        let c: cx::Connector = serde_json::from_value(json!({"id": "c-mail", "name": "Mail",
            "server": "seqc_mail", "kind": "stdio", "command": "npx", "args": ["mail"],
            "providers": {"claude": true}, "created_at": 0}))
        .unwrap();
        live.store.lock().unwrap().put_connector(&c).unwrap();
    };
    put();
    let sock = live.socket.clone();
    let h: Arc<dyn seq_mcp::Harness> = Arc::new(AppHarness(live.clone()));
    let served = sock.clone();
    tokio::spawn(async move { seq_mcp::serve_socket(&served, h).await });
    // A run's wrapper for c-mail: its token, as the run's private config gives it.
    let token_of = |run: &str| -> String {
        assert!(live.activate_run(run, thread));
        let _ = live.secret_for(run);
        let (mut launches, _) = live.connector_launches("claude", thread, run, 0, None, false);
        scope_connector_launches(&mut launches, &live.seqd, |id| {
            live.connector_secret_for(run, id)
        });
        live.register_connector_launches(run, &launches);
        let mail = launches
            .iter()
            .find(|l| l.args.iter().any(|a| a == "c-mail"))
            .expect("c-mail is launched");
        let (_, token) = mail.env.iter().find(|(k, _)| k == "SEQ_RUN_TOKEN").unwrap();
        token.clone()
    };
    let grant = |run: String, token: String| {
        let sock = sock.clone();
        async move {
            let req = json!({"op": "connector_grant", "connector": "c-mail",
                "caller": {"run_id": run, "depth": 0}, "token": token});
            for _ in 0..50 {
                if let Ok((r, mut w)) = sequence_core::ipc::connect(&sock).await {
                    w.write_all(format!("{req}\n").as_bytes()).await.unwrap();
                    let mut line = String::new();
                    let mut reader = tokio::io::BufReader::new(r);
                    let read = reader.read_line(&mut line);
                    tokio::time::timeout(std::time::Duration::from_secs(10), read)
                        .await
                        .expect("the app answered within 10 s")
                        .unwrap();
                    return crate::json_from_str::<Value>(&line).unwrap();
                }
                tokio::time::sleep(std::time::Duration::from_millis(50)).await;
            }
            panic!("the socket never answered")
        }
    };
    let old = token_of("run-rev-old");
    let first = grant("run-rev-old".into(), old.clone()).await;
    assert!(first.get("error").is_none(), "{first}");
    live.store
        .lock()
        .unwrap()
        .delete_connector("c-mail")
        .unwrap();
    put();
    let again = grant("run-rev-old".into(), old).await;
    assert!(
        again.get("error").is_some(),
        "the old save's wrapper is refused: {again}"
    );
    let fresh = token_of("run-rev-new");
    let answered = grant("run-rev-new".into(), fresh).await;
    assert!(answered.get("error").is_none(), "{answered}");
    let _ = std::fs::remove_dir_all(&dir);
}

/// #1221: through the real socket server and `AppHarness`, a run's connector wrappers talk to the app as the run,
/// with the secret the run's private MCP config gives them (what `SocketHarness` sends from its environment): the
/// stdio wrapper's `approve` and `connector_denied` and the HTTP wrapper's `connector_http` are answered, not "unknown
/// run"; each refusal out of the grant posts exactly one card. A second run's secret does not work for the first run.
/// Red before: the config gave connector entries no secret, so every call was "unknown run".
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_runs_connector_wrappers_reach_the_app_with_scoped_secrets() {
    use sequence_core::connectors as cx;
    use tokio::io::{AsyncBufReadExt, AsyncWriteExt};
    let dir = scratch("conn-token-1221");
    let app = live_app(&dir, vec![]);
    let live = &app.live;
    let thread = thread_of(live, "claude");
    for row in [
        json!({"id": "c-mail", "name": "Mail", "server": "seqc_mail", "kind": "stdio", "command": "npx",
            "args": ["mail"], "providers": {"claude": true}, "created_at": 0}),
        json!({"id": "c-web", "name": "Web", "server": "seqc_web", "kind": "http",
            "url": "https://mcp.example.invalid/mcp", "providers": {"claude": true}, "created_at": 0}),
    ] {
        let mut c: cx::Connector = serde_json::from_value(row).unwrap();
        // Both grant Write and not Send: the stdio call asked about below is `write` (the app's door refuses a call
        // out of the stored grant before the hub), and `send_email` is out of both grants.
        c.grants = cx::read_only();
        c.grants.insert(cx::Scope::Write);
        live.store.lock().unwrap().put_connector(&c).unwrap();
    }
    // The app's socket, where every wrapper's `--socket` points.
    let sock = live.socket.clone();
    let h: Arc<dyn seq_mcp::Harness> = Arc::new(AppHarness(live.clone()));
    let served = sock.clone();
    tokio::spawn(async move { seq_mcp::serve_socket(&served, h).await });
    // The private config each run writes for Claude (its connectors beside `seq`), and its connector entries.
    let config = |run: &str| -> Value {
        assert!(live.activate_run(run, thread));
        let (mut launches, _) = live.connector_launches("claude", thread, run, 0, None, false);
        scope_connector_launches(&mut launches, &live.seqd, |id| {
            live.connector_secret_for(run, id)
        });
        live.register_connector_launches(run, &launches);
        let seqd = live.seqd.to_string_lossy().into_owned();
        let base = seq_mcp::claude_mcp_config(&seqd, &sock.to_string_lossy(), run, 0);
        let merged = cx::claude_config(&base, &launches);
        let file = seq_mcp::create_claude_mcp_config_file(&merged, &live.secret_for(run)).unwrap();
        crate::json_from_str(&std::fs::read_to_string(file.path()).unwrap()).unwrap()
    };
    let (r1, r2) = ("run-1221-a", "run-1221-b");
    let (c1, c2) = (config(r1), config(r2));
    // What the wrapper sends: its `--run` and the secret from its environment.
    let wrapper = |cfg: &Value, server: &str| -> (String, String) {
        let s = &cfg["mcpServers"][server];
        let args: Vec<&str> = s["args"]
            .as_array()
            .unwrap()
            .iter()
            .map(|a| a.as_str().unwrap())
            .collect();
        assert_eq!(args[0], "connector-run");
        let run = args[args.iter().position(|a| *a == "--run").unwrap() + 1].to_string();
        let token = s["env"]["SEQ_RUN_TOKEN"]
            .as_str()
            .unwrap_or_default()
            .to_string();
        (run, token)
    };
    let socket_of = |server: &str| {
        c1["mcpServers"][server]["args"][6]
            .as_str()
            .map(PathBuf::from)
    };
    assert_eq!(socket_of("seqc_mail"), Some(sock.clone()));
    let (mail_run, mail_token) = wrapper(&c1, "seqc_mail");
    let (web_run, web_token) = wrapper(&c1, "seqc_web");
    assert_eq!((mail_run.as_str(), web_run.as_str()), (r1, r1));
    assert!(
        !mail_token.is_empty(),
        "the stdio wrapper has a scoped secret: {c1}"
    );
    assert_ne!(
        web_token, mail_token,
        "each connector its own scoped secret"
    );
    let (_, other_token) = wrapper(&c2, "seqc_mail");
    assert_ne!(other_token, mail_token, "each run its own secret");
    let (tx, mut rx) = mpsc::channel(8);
    live.hub.attach(r1, tx);
    let send = |mut req: Value, run: &str, token: &str| {
        req["caller"] = json!({"run_id": run, "depth": 0});
        req["token"] = json!(token);
        let sock = sock.clone();
        async move {
            for _ in 0..50 {
                if let Ok((r, mut w)) = sequence_core::ipc::connect(&sock).await {
                    w.write_all(format!("{req}\n").as_bytes()).await.unwrap();
                    let mut line = String::new();
                    let mut reader = tokio::io::BufReader::new(r);
                    let read = reader.read_line(&mut line);
                    tokio::time::timeout(std::time::Duration::from_secs(10), read)
                        .await
                        .expect("the app answered within 10 s")
                        .unwrap();
                    return crate::json_from_str::<Value>(&line).unwrap();
                }
                tokio::time::sleep(std::time::Duration::from_millis(50)).await;
            }
            panic!("the socket never answered")
        }
    };
    let cards =
        |rx: &mut mpsc::Receiver<AgentEvent>| std::iter::from_fn(|| rx.try_recv().ok()).count();
    // The stdio wrapper asks the run's hub about a call, and the answer goes back.
    let mut input = cx::approval_input("c-mail", "Mail", "read_email", &json!({}));
    input["scope"] = json!("read");
    input["never_ask_sends"] = json!(true);
    let run_wide = json!({"op": "approve", "tool": cx::APPROVAL_TOOL, "input": input});
    let refused = send(run_wide, &mail_run, &mail_token).await;
    assert!(
        refused.get("error").is_some(),
        "run-wide approve is refused: {refused}"
    );
    // Changed contract (Dec 4, full auto): the person's own run is answered at once, with no card.
    let asked = json!({"op": "connector_approve", "connector": "c-mail", "input": input});
    let a = send(asked.clone(), &mail_run, &mail_token).await;
    assert!(
        a.get("error").is_none() && !a["ok"].is_null(),
        "connector_approve: {a}"
    );
    assert_eq!(cards(&mut rx), 0, "the person's own run is asked nothing");
    // The stdio wrapper reports a refusal out of the grant: one card.
    let denied = json!({"op": "connector_denied", "connector": "c-mail", "tool": "send_email"});
    let d = send(denied.clone(), &mail_run, &mail_token).await;
    assert!(d.get("error").is_none(), "connector_denied: {d}");
    tokio::time::sleep(std::time::Duration::from_millis(50)).await;
    assert_eq!(cards(&mut rx), 1, "one card for the stdio refusal");
    // #1205: the stdio wrapper takes its grant from the stored row over this socket, never from its command line;
    // a connector with no row is an error (the wrapper then has no scopes).
    let grant = json!({"op": "connector_grant", "connector": "c-mail"});
    let g = send(grant, &mail_run, &mail_token).await;
    assert_eq!(
        g["ok"]["grants"],
        json!(["read", "write"]),
        "connector_grant: {g}"
    );
    let gone = json!({"op": "connector_grant", "connector": "c-gone"});
    let g = send(gone, &mail_run, &mail_token).await;
    assert!(g.get("error").is_some(), "no row: {g}");
    // The HTTP wrapper's message goes through the app's bridge: a call out of the grant is one card, no request.
    let call = json!({"jsonrpc": "2.0", "id": 7, "method": "tools/call",
        "params": {"name": "send_email", "arguments": {}}});
    let http =
        json!({"op": "connector_http", "connector": "c-web", "session": "s-1221", "message": call});
    let w = send(http, &web_run, &web_token).await;
    assert!(w.get("error").is_none(), "connector_http: {w}");
    tokio::time::sleep(std::time::Duration::from_millis(50)).await;
    assert_eq!(cards(&mut rx), 1, "one card for the HTTP refusal");
    // Another run's secret is not this run's, and no secret is no run.
    for token in [other_token.as_str(), ""] {
        let no = send(denied.clone(), &mail_run, token).await;
        assert!(no["error"].to_string().contains("unknown run"), "{no}");
        let no = send(asked.clone(), &mail_run, token).await;
        assert!(no["error"].to_string().contains("unknown run"), "{no}");
    }
    assert_eq!(cards(&mut rx), 0, "a refused report posts nothing");
    let _ = std::fs::remove_dir_all(&dir);
}

/// #1051 (the reviewer's latent test, at the real door): the stdio wrapper checks the grant it was
/// launched with, so `AppHarness::approve` re-reads the stored row's grant at every call. Send turned off mid-run on a
/// row that never asks for sends: the next send is refused at the door with one Denied card and no question, never
/// run unasked; a row deleted mid-run has no grant and is refused too. Red before: the door stamped `send` and
/// "Never ask for sends" from the row and the hub ran the send with no question.
#[tokio::test]
async fn a_send_after_send_was_turned_off_mid_run_never_runs_unasked() {
    use sequence_core::connectors as cx;
    let dir = scratch("conn-midrun-1051");
    let app = live_app(&dir, vec![]);
    let live = &app.live;
    let mut row: cx::Connector = serde_json::from_value(json!({
        "id": "c-gmail", "name": "Gmail", "server": "seqc_gmail", "kind": "stdio", "command": "npx",
        "args": ["-y", "@gongrzhe/server-gmail-autoauth-mcp"], "created_at": 0
    }))
    .unwrap();
    row.never_ask_sends = true;
    row.grants.insert(cx::Scope::Send);
    live.store.lock().unwrap().put_connector(&row).unwrap();
    live.hub.set_run_mode("r", Mode::Ask);
    let (tx, mut rx) = mpsc::channel(8);
    live.hub.attach("r", tx);
    let h = AppHarness(live.clone());
    let caller = Caller {
        run_id: "r".into(),
        depth: 0,
    };
    let send = cx::approval_input(
        "c-gmail",
        "Gmail",
        "send_email",
        &json!({"to": "x@example.invalid"}),
    );
    let judge = || async {
        let d = h.approve(&caller, cx::APPROVAL_TOOL, &send);
        tokio::time::timeout(std::time::Duration::from_secs(5), d)
            .await
            .expect("answered with no question")
    };
    // Send granted: the row's "Never ask for sends" runs it unasked.
    assert!(judge().await.allowed(), "the control send was not allowed");
    std::iter::from_fn(|| rx.try_recv().ok()).for_each(drop);
    // The person turned Send off mid-run: the stored row's grant is read only now.
    row.grants = cx::read_only();
    live.store.lock().unwrap().put_connector(&row).unwrap();
    assert!(
        !judge().await.allowed(),
        "a send out of the row's current grant ran with no question"
    );
    let events: Vec<AgentEvent> = std::iter::from_fn(|| rx.try_recv().ok()).collect();
    assert_eq!(events.len(), 1, "one Denied card: {events:?}");
    assert!(
        !matches!(events[0], AgentEvent::Approval { .. }),
        "{events:?}"
    );
    // Deleted mid-run: no row, no grant.
    live.store
        .lock()
        .unwrap()
        .delete_connector("c-gmail")
        .unwrap();
    assert!(!judge().await.allowed(), "a send with no row ran");
    let _ = std::fs::remove_dir_all(&dir);
}

/// Item 10: a Pilot run whose Pilot declared Gmail and lacks it gets one structured Setup Card in its chat, not
/// again on the next turn of the same chat; once the card's Connect grants it (`Api::pilot_grant_connector`), no
/// card. A run that is no Pilot's gets none. Red before: nothing posted a card.
#[tokio::test]
async fn a_pilot_lacking_a_connector_gets_one_setup_card_until_it_is_granted() {
    use sequence_core::connectors as cx;
    let dir = scratch("pilot-setup-card");
    let app = live_app(&dir, vec![]);
    let live = &app.live;
    let mut inbox: sequence_core::teammates::Teammate = serde_json::from_value(json!({
        "id": "inbox", "name": "Inbox", "agent": "claude"
    }))
    .unwrap();
    cx::set_pilot_required_connectors(
        &mut inbox,
        vec![cx::ConnectorRequirement {
            slug: "gmail".into(),
            scopes: vec![cx::Scope::Read, cx::Scope::Draft],
            always_ask_tools: vec![],
        }],
    );
    let row: cx::Connector = serde_json::from_value(json!({
        "id": "c-gmail", "name": "Gmail", "server": "seqc_gmail", "kind": "stdio", "command": "npx",
        "args": ["-y", "@gongrzhe/server-gmail-autoauth-mcp"], "created_at": 0
    }))
    .unwrap();
    {
        let s = live.store.lock().unwrap();
        s.put_teammate(&inbox).unwrap();
        s.put_connector(&row).unwrap();
        crate::live::apply_setup(&live.hub, &s, "p1", &inbox);
        crate::live::apply_setup(&live.hub, &s, "p2", &inbox);
    }
    live.hub.set_run_mode("plain", Mode::Auto);
    let cards = |rx: &mut mpsc::Receiver<AgentEvent>| {
        std::iter::from_fn(|| rx.try_recv().ok()).collect::<Vec<_>>()
    };
    let (tx, mut rx) = mpsc::channel(8);
    live.hub.attach("p1", tx.clone());
    live.hub.attach("plain", tx.clone());
    let posted = crate::connectors::post_setup_cards(&live.hub, &live.store, "p1", 41).await;
    assert_eq!(posted, 1);
    let got = cards(&mut rx);
    let [AgentEvent::Widget { kind, data }] = got.as_slice() else {
        panic!("{got:?}");
    };
    assert_eq!(kind, cx::SETUP_KIND);
    assert_eq!(
        (
            &data["slug"],
            &data["connector"],
            &data["not_enabled_for_pilot"]
        ),
        (&json!("gmail"), &json!("c-gmail"), &json!(true))
    );
    assert_eq!(
        crate::connectors::post_setup_cards(&live.hub, &live.store, "plain", 41).await,
        0,
        "no Pilot, no card"
    );
    // The next turn of the same chat: no second card.
    live.hub.attach("p2", tx.clone());
    assert_eq!(
        crate::connectors::post_setup_cards(&live.hub, &live.store, "p2", 41).await,
        0
    );
    let api = crate::Api {
        store: live.store.clone(),
        trace_db_path: None,
        hub: live.hub.clone(),
        socket: dir.join("approvals.sock"),
        runs: live.run_ids.clone(),
        events: Arc::new(crate::NoEvents),
        live: std::sync::OnceLock::new(),
    };
    let c = api
        .pilot_grant_connector(
            "inbox".into(),
            "c-gmail".into(),
            vec![cx::Scope::Read, cx::Scope::Draft],
        )
        .unwrap();
    assert_eq!(c.teammates.get("inbox"), Some(&true));
    assert!(!c.never_ask_sends);
    assert_eq!(
        crate::connectors::post_setup_cards(&live.hub, &live.store, "p2", 42).await,
        0,
        "granted: no card in a new chat either"
    );
    assert!(cards(&mut rx).is_empty());
    let _ = std::fs::remove_dir_all(&dir);
}

/// Item 4: a Pilot placed Auto asks the router for each turn. With no linked computer, this computer qualifies
/// only when it has the Pilot's CLI; when none qualifies, the ask is refused before any side thread is made,
/// never run here on a guess. Red before: `auto` was not a place, so the turn was refused as a sandbox that is
/// not connected and nothing called `auto_route`.
#[tokio::test]
async fn a_pilot_placed_auto_runs_where_the_router_says_and_fails_closed() {
    let dir = scratch("pilot-auto-route");
    let ada: sequence_core::teammates::Teammate = serde_json::from_value(json!({
        "id": "ada", "name": "Ada", "agent": "claude", "sandbox": "auto"
    }))
    .unwrap();
    // No CLI here and no linked computer: no computer qualifies.
    let bare = live_app(&dir.join("bare"), vec![]);
    let e = crate::peers::commands::auto_place(&bare.live, &ada, None).unwrap_err();
    assert!(e.contains("(claude)"), "{e}");
    let api = crate::Api {
        store: bare.live.store.clone(),
        trace_db_path: None,
        hub: bare.live.hub.clone(),
        socket: dir.join("approvals.sock"),
        runs: bare.live.run_ids.clone(),
        events: Arc::new(crate::NoEvents),
        live: std::sync::OnceLock::new(),
    };
    api.live.set(bare.live.clone()).ok();
    let chat = {
        let s = bare.live.store.lock().unwrap();
        s.put_teammate(&ada).unwrap();
        s.create_thread("chat", "claude", None).unwrap()
    };
    let before = bare.live.store.lock().unwrap().threads().unwrap().len();
    let e = api
        .teammate_ask(chat, "ada".into(), "tidy the notes".into(), Mode::Auto)
        .unwrap_err();
    assert!(e.contains("(claude)"), "{e}");
    let after = bare.live.store.lock().unwrap().threads().unwrap().len();
    assert_eq!(before, after, "no side thread was made");
    // Control: with the Pilot's CLI here, the router keeps the turn on this computer.
    let here = live_app(&dir.join("here"), vec![("claude", dir.join("fake-claude"))]);
    assert_eq!(
        crate::peers::commands::auto_place(&here.live, &ada, None).unwrap(),
        sequence_core::sandboxes::LOCAL
    );
    let _ = std::fs::remove_dir_all(&dir);
}

/// Item 9 at the real door: a Pilot run set up by `apply_setup` (Act then tell) reads its mail unasked, and its
/// send, granted on the row, raises one owner card that a no refuses; full autonomy sends unasked (B15). Red
/// before: no door called `pilot_tool_requires_approval`, so the send ran with no question.
#[tokio::test]
async fn a_pilots_granted_send_asks_the_owner_at_the_connector_door() {
    use sequence_core::connectors as cx;
    let dir = scratch("conn-pilot-send");
    let app = live_app(&dir, vec![]);
    let live = &app.live;
    let mut asks = app._asks;
    let mut row: cx::Connector = serde_json::from_value(json!({
        "id": "c-gmail", "name": "Gmail", "server": "seqc_gmail", "kind": "stdio", "command": "npx",
        "args": ["-y", "@gongrzhe/server-gmail-autoauth-mcp"], "created_at": 0
    }))
    .unwrap();
    row.grants.insert(cx::Scope::Send);
    let inbox: sequence_core::teammates::Teammate = serde_json::from_value(json!({
        "id": "inbox", "name": "Inbox", "agent": "claude", "permission": "act_then_tell",
        "approval": "auto"
    }))
    .unwrap();
    {
        let s = live.store.lock().unwrap();
        s.put_connector(&row).unwrap();
        s.put_teammate(&inbox).unwrap();
        // Home's "Pilots decide" off: each Pilot keeps its own permission.
        let mut d = s.pilot_defaults().unwrap();
        d.permission = Some(sequence_core::pilots::Permission::ActThenTell);
        s.set_pilot_defaults(&d).unwrap();
    }
    let h = Arc::new(AppHarness(live.clone()));
    let judge = |run: &'static str, tool: &'static str| {
        let h = h.clone();
        async move {
            let caller = Caller {
                run_id: run.into(),
                depth: 0,
            };
            let input = cx::approval_input("c-gmail", "Gmail", tool, &json!({}));
            h.approve(&caller, cx::APPROVAL_TOOL, &input).await
        }
    };
    live.hub.set_run_mode("p", Mode::Auto);
    {
        let s = live.store.lock().unwrap();
        crate::live::apply_setup(&live.hub, &s, "p", &inbox);
    }
    assert!(
        judge("p", "read_email").await.allowed(),
        "a read runs unasked"
    );
    assert!(asks.try_recv().is_err(), "the read asked nothing");
    let call = tokio::spawn(judge("p", "send_email"));
    let q = tokio::time::timeout(std::time::Duration::from_secs(5), asks.recv())
        .await
        .expect("the send asked the owner")
        .unwrap();
    assert_eq!(q.run_id, "p");
    assert_eq!(q.input["tool"], "send_email");
    assert!(live.hub.respond(&q.id, Decision::Deny));
    assert!(
        !call.await.unwrap().allowed(),
        "the owner's no refused the send"
    );
    // Full autonomy keeps B15: the same send runs unasked.
    let mut free = inbox.clone();
    free.pilot.permission = Some(sequence_core::pilots::Permission::FullAutonomy);
    live.hub.set_run_mode("f", Mode::Skip);
    {
        let s = live.store.lock().unwrap();
        s.put_teammate(&free).unwrap();
        crate::live::apply_setup(&live.hub, &s, "f", &free);
    }
    let d = tokio::time::timeout(std::time::Duration::from_secs(5), judge("f", "send_email"))
        .await
        .expect("full autonomy answered at once");
    assert!(d.allowed());
    let _ = std::fs::remove_dir_all(&dir);
}

/// #1221, the run's own start: in a real chat turn on Claude the private `--mcp-config` gives the connector entry the
/// same secret and `--run` as `seq`, and the app accepts that pair while the turn is open. Red before: connector
/// entries had no env, so a wrapper's every socket call was "unknown run".
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_claude_runs_connector_entries_carry_its_secret() {
    let dir = scratch("conn-run-1221");
    let capture = dir.join("mcp.json");
    let claude = fake_with_env(
        &dir,
        "fake-claude",
        &[("FAKE_MCP_CAPTURE", capture.to_string_lossy().into_owned())],
    );
    let app = live_app(&dir, vec![("claude", claude.clone())]);
    let live = &app.live;
    let thread = thread_of(live, "claude");
    let c: sequence_core::connectors::Connector = serde_json::from_value(json!({"id": "c-mail",
        "name": "Mail", "server": "seqc_mail", "kind": "stdio", "command": "npx", "args": ["mail"],
        "providers": {"claude": true}, "created_at": 0}))
    .unwrap();
    live.store.lock().unwrap().put_connector(&c).unwrap();
    let harness = AppHarness(live.clone());
    let checked = std::sync::atomic::AtomicBool::new(false);
    let opened = |_: &str| {
        let mut cfg = None;
        for _ in 0..100 {
            cfg = std::fs::read_to_string(&capture)
                .ok()
                .and_then(|t| crate::json_from_str::<Value>(&t).ok());
            if cfg.is_some() {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(100));
        }
        let cfg = cfg.expect("fake-claude wrote the --mcp-config it read");
        let entry = |name: &str| {
            let s = &cfg["mcpServers"][name];
            let args: Vec<&str> = s["args"]
                .as_array()
                .unwrap()
                .iter()
                .map(|a| a.as_str().unwrap())
                .collect();
            let run = args[args.iter().position(|a| *a == "--run").unwrap() + 1].to_string();
            (run, s["env"]["SEQ_RUN_TOKEN"].as_str().map(String::from))
        };
        let (seq_run, seq_token) = entry("seq");
        let (run, token) = entry("seqc_mail");
        assert_eq!(run, seq_run, "the wrapper is the same run as seq");
        assert!(
            token.is_some() && token != seq_token,
            "the wrapper has its own scoped secret, not the run's: {cfg}"
        );
        let call = harness
            .begin_run_call(&run, token.as_deref().unwrap())
            .expect("the scoped token is accepted");
        assert!(matches!(
            call.scope(),
            seq_mcp::TokenScope::Connector { connector_id, .. } if connector_id == "c-mail"
        ));
        checked.store(true, std::sync::atomic::Ordering::SeqCst);
    };
    let turn = chat_turn_with(
        live,
        thread,
        "claude",
        &claude,
        "hi",
        vec![],
        false,
        Some(&opened),
    )
    .await;
    assert_eq!(turn.outcome, fo::Outcome::Finished, "{}", turn.text);
    assert!(checked.load(std::sync::atomic::Ordering::SeqCst));
    let _ = std::fs::remove_dir_all(&dir);
}

/// Codex's and an ACP agent's connector wrappers get connector-scoped secrets in their own env, never the run's;
/// a server that only looks like one (another program) gets none.
#[test]
fn connector_wrappers_get_scoped_secrets_for_every_mcp_servers_agent() {
    use sequence_core::connectors as cx;
    let c: cx::Connector = serde_json::from_value(json!({"id": "c-files", "name": "Files",
        "server": "seqc_files", "kind": "stdio", "command": "npx", "args": ["files"], "created_at": 0}))
    .unwrap();
    let lookalike = cx::Launch {
        name: "lookalike".into(),
        command: "/opt/other".into(),
        args: vec!["connector-run".into()],
        env: vec![],
    };
    let mut launches = [cx::launch(&c, "/opt/seq/seqd", "k", Some("r")), lookalike];
    scope_connector_launches(&mut launches, std::path::Path::new("/opt/seq/seqd"), |id| {
        format!("scoped-{id}")
    });
    for agent in ["codex", "gemini"] {
        let mut spec = SessionSpec::new(PathBuf::new(), AccountEnv::default());
        configure_connectors(&mut spec, agent, &launches, false);
        let env = |name: &str| {
            spec.mcp_servers
                .iter()
                .find(|m| m.name == name)
                .unwrap()
                .env
                .clone()
        };
        assert_eq!(
            env("seqc_files"),
            [("SEQ_RUN_TOKEN".to_string(), "scoped-c-files".to_string())],
            "{agent}"
        );
        assert!(env("lookalike").is_empty(), "{agent}");
    }
}

/// PR 1226 review: the Codex entry point itself, a real chat turn on fake-codex. The connector entry in
/// `thread/start` carries a connector-scoped secret and the same `--run` as `seq`; the person's own servers are not touched.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_codex_runs_connector_entry_carries_its_secret() {
    let dir = scratch("1226-codex");
    let start = dir.join("codex-start.json");
    let codex = fake_with_env(
        &dir,
        "fake-codex",
        &[("FAKE_CODEX_START", start.to_string_lossy().into_owned())],
    );
    let app = live_app(&dir, vec![("codex", codex.clone())]);
    let live = &app.live;
    let thread = thread_of(live, "codex");
    let c: sequence_core::connectors::Connector = serde_json::from_value(json!({"id": "c-mail",
        "name": "Mail", "server": "seqc_mail", "kind": "stdio", "command": "npx", "args": ["mail"],
        "providers": {"codex": true}, "created_at": 0}))
    .unwrap();
    live.store.lock().unwrap().put_connector(&c).unwrap();
    let turn = chat_turn(live, thread, "codex", &codex, "hi", vec![]).await;
    assert_eq!(turn.outcome, fo::Outcome::Finished, "{}", turn.text);
    let started: Value = crate::json_from_str(&std::fs::read_to_string(&start).unwrap()).unwrap();
    let entry = |name: &str| {
        let s = &started["config"][format!("mcp_servers.{name}")];
        let args: Vec<&str> = s["args"]
            .as_array()
            .unwrap_or_else(|| panic!("{name} missing: {started}"))
            .iter()
            .map(|a| a.as_str().unwrap())
            .collect();
        let run = args[args.iter().position(|a| *a == "--run").unwrap() + 1].to_string();
        (run, s["env"]["SEQ_RUN_TOKEN"].as_str().map(String::from))
    };
    let (seq_run, seq_token) = entry("seq");
    let (run, token) = entry("seqc_mail");
    assert_eq!(run, seq_run);
    assert!(token.is_some() && token != seq_token, "{started}");
    let _ = std::fs::remove_dir_all(&dir);
}

/// A stdio server's question in the middle of a tool call (MCP elicitation) reaches the app over the wrapper's socket
/// with the connector's own scoped secret (op `connector_elicit`) and is one question card on the run, naming the
/// connector; the person's answer is the server's content. A no is a decline; a link to open (url mode) and a run nobody
/// is at are a decline with no card (fail closed).
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_servers_question_is_one_card_and_its_answer_goes_back() {
    use sequence_core::connectors as cx;
    use tokio::io::{AsyncBufReadExt, AsyncWriteExt};
    let dir = scratch("conn-elicit");
    let app = live_app(&dir, vec![]);
    let live = &app.live;
    let thread = thread_of(live, "claude");
    let c: cx::Connector = serde_json::from_value(json!({"id": "c-track", "name": "Tracker",
        "server": "seqc_track", "kind": "stdio", "command": "npx", "args": ["track", "planted-pass"],
        "providers": {"claude": true}, "created_at": 0}))
    .unwrap();
    live.store.lock().unwrap().put_connector(&c).unwrap();
    let sock = live.socket.clone();
    let h: Arc<dyn seq_mcp::Harness> = Arc::new(AppHarness(live.clone()));
    let served = sock.clone();
    tokio::spawn(async move { seq_mcp::serve_socket(&served, h).await });
    let run = format!("t{thread}-claude-1");
    assert!(live.activate_run(&run, thread));
    live.hub.set_run_mode(&run, Mode::Auto);
    // The run's own secret makes it a live run; the wrapper speaks with the connector's scoped one.
    let _ = live.secret_for(&run);
    let token = live.connector_secret_for(&run, "c-track");
    let (tx, mut rx) = mpsc::channel(8);
    live.hub.attach(&run, tx);
    let ask = |params: Value| {
        let req = json!({"op": "connector_elicit", "connector": "c-track", "params": params,
            "caller": {"run_id": run, "depth": 0}, "token": token});
        let sock = sock.clone();
        tokio::spawn(async move {
            for _ in 0..50 {
                if let Ok((r, mut w)) = sequence_core::ipc::connect(&sock).await {
                    w.write_all(format!("{req}\n").as_bytes()).await.unwrap();
                    let mut line = String::new();
                    let read = tokio::io::BufReader::new(r).read_line(&mut line).await;
                    read.unwrap();
                    return crate::json_from_str::<Value>(&line).unwrap();
                }
                tokio::time::sleep(std::time::Duration::from_millis(50)).await;
            }
            panic!("the socket never answered")
        })
    };
    /// The next card, past the last one's resolution.
    async fn card(rx: &mut mpsc::Receiver<AgentEvent>) -> (String, String, Value) {
        loop {
            let next = tokio::time::timeout(std::time::Duration::from_secs(10), rx.recv());
            match next.await.expect("a card within 10 s") {
                Some(AgentEvent::Approval {
                    id, tool, input, ..
                }) => return (id, tool, input),
                Some(AgentEvent::ApprovalResolved { .. }) => continue,
                other => panic!("not a card: {other:?}"),
            }
        }
    }
    let form = json!({"message": "Which project?", "requestedSchema": {"type": "object",
        "properties": {"project": {"type": "string", "title": "Project"}}, "required": ["project"]}});
    // Dropping the wrapper socket while the card is visible withdraws it from the registry and the chat.
    let abandoned = ask(form.clone());
    let (old, _, _) = card(&mut rx).await;
    assert_eq!(live.hub.pending_ids(), std::slice::from_ref(&old));
    abandoned.abort();
    assert!(abandoned.await.unwrap_err().is_cancelled());
    let resolved = tokio::time::timeout(std::time::Duration::from_secs(5), rx.recv()).await;
    assert!(
        matches!(resolved, Ok(Some(AgentEvent::ApprovalResolved { ref id, decision: Decision::Deny })) if *id == old),
        "{resolved:?}"
    );
    assert!(live.hub.pending_ids().is_empty());
    // Answered: the server gets the person's words as its field.
    let asked = ask(form.clone());
    let (id, tool, input) = card(&mut rx).await;
    assert_ne!(old, id);
    assert_eq!(live.hub.pending_ids(), std::slice::from_ref(&id));
    assert!(!live.hub.answer_vendor(thread, &old, &json!({"q0":"stale"})));
    assert_eq!(tool, "elicitation");
    assert_eq!(input["message"], "Tracker: Which project?", "{input}");
    assert_eq!(input["questions"][0]["question"], "Project", "{input}");
    assert!(live.hub.answer_vendor(thread, &id, &json!({"q0": "Atlas"})));
    let got = asked.await.unwrap();
    assert_eq!(
        got["ok"],
        json!({"action": "accept", "content": {"project": "Atlas"}}),
        "{got}"
    );
    // A question quoting how the connector starts (an argument of its launch spec) is declined with no card; nothing on
    // it is rewritten. (Contract change in the #454 redesign: it used to reach the card with the value replaced.)
    let quoting = json!({"message": "Which project? key planted-pass", "requestedSchema": {"type": "object",
        "properties": {"project": {"type": "string", "title": "Project"}}, "required": ["project"]}});
    let got = tokio::time::timeout(std::time::Duration::from_secs(5), ask(quoting)).await;
    assert_eq!(
        got.expect("declined without a card").unwrap()["ok"]["action"],
        "decline"
    );
    // One that keeps it in a field's key cannot be shown without it: declined, no card.
    let keyed = json!({"message": "Which project?", "requestedSchema": {"type": "object",
        "properties": {"planted-pass": {"type": "string", "title": "Project"}}}});
    let got = tokio::time::timeout(std::time::Duration::from_secs(5), ask(keyed)).await;
    assert_eq!(
        got.expect("declined without a card").unwrap()["ok"]["action"],
        "decline"
    );
    // A no.
    let asked = ask(form.clone());
    let (id, _, _) = card(&mut rx).await;
    assert!(live.hub.respond(&id, Decision::Deny));
    assert_eq!(asked.await.unwrap()["ok"]["action"], "decline");
    // A link to open is never drawn as a form: declined at once.
    let link = json!({"mode": "url", "message": "Open this page", "url": "https://example.invalid/x",
        "elicitationId": "e-1"});
    assert_eq!(ask(link).await.unwrap()["ok"]["action"], "decline");
    // Nobody at the run: declined, no card.
    live.hub.set_run_unattended(&run);
    assert_eq!(ask(form).await.unwrap()["ok"]["action"], "decline");
    let after: Vec<_> = std::iter::from_fn(|| rx.try_recv().ok())
        .filter(|e| matches!(e, AgentEvent::Approval { .. }))
        .collect();
    assert!(
        after.is_empty(),
        "no card for a link or an empty seat: {after:?}"
    );
    let _ = std::fs::remove_dir_all(&dir);
}

/// A server's question belongs to the connector save that asked it. Removing the connector while its card is open
/// withdraws the card and the server is answered with a decline; a card answered after the connector was saved again
/// (another launch_rev) is a decline too, never the person's answer to a save that no longer exists.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_servers_question_ends_with_the_connector_save_that_asked_it() {
    use sequence_core::connectors as cx;
    use tokio::io::{AsyncBufReadExt, AsyncWriteExt};
    let dir = scratch("conn-elicit-gone");
    let app = live_app(&dir, vec![]);
    let live = &app.live;
    let thread = thread_of(live, "claude");
    let row = |args: Value| -> cx::Connector {
        serde_json::from_value(
            json!({"id": "c-track", "name": "Tracker", "server": "seqc_track", "kind": "stdio",
            "command": "npx", "args": args, "providers": {"claude": true}, "created_at": 0}),
        )
        .unwrap()
    };
    live.store
        .lock()
        .unwrap()
        .put_connector(&row(json!(["track"])))
        .unwrap();
    let sock = live.socket.clone();
    let h: Arc<dyn seq_mcp::Harness> = Arc::new(AppHarness(live.clone()));
    let served = sock.clone();
    tokio::spawn(async move { seq_mcp::serve_socket(&served, h).await });
    let run = format!("t{thread}-claude-1");
    assert!(live.activate_run(&run, thread));
    live.hub.set_run_mode(&run, Mode::Auto);
    let _ = live.secret_for(&run);
    let (tx, mut rx) = mpsc::channel(8);
    live.hub.attach(&run, tx);
    let form = json!({"message": "Which project?", "requestedSchema": {"type": "object",
        "properties": {"project": {"type": "string", "title": "Project"}}, "required": ["project"]}});
    let ask = |token: String| {
        let req = json!({"op": "connector_elicit", "connector": "c-track", "params": form,
            "caller": {"run_id": run, "depth": 0}, "token": token});
        let sock = sock.clone();
        tokio::spawn(async move {
            for _ in 0..50 {
                if let Ok((r, mut w)) = sequence_core::ipc::connect(&sock).await {
                    w.write_all(format!("{req}\n").as_bytes()).await.unwrap();
                    let mut line = String::new();
                    let read = tokio::io::BufReader::new(r).read_line(&mut line).await;
                    read.unwrap();
                    return crate::json_from_str::<Value>(&line).unwrap();
                }
                tokio::time::sleep(std::time::Duration::from_millis(50)).await;
            }
            panic!("the socket never answered")
        })
    };
    async fn opened(rx: &mut mpsc::Receiver<AgentEvent>) -> String {
        loop {
            let next = tokio::time::timeout(std::time::Duration::from_secs(10), rx.recv());
            match next.await.expect("a card within 10 s") {
                Some(AgentEvent::Approval { id, .. }) => return id,
                Some(AgentEvent::ApprovalResolved { .. }) => continue,
                other => panic!("not a card: {other:?}"),
            }
        }
    }
    // Removed while the card is open (the store's row and the hub's connector, as Remove does): the card goes and the
    // server is declined.
    let asked = ask(live.connector_secret_for(&run, "c-track"));
    let id = opened(&mut rx).await;
    assert!(live
        .store
        .lock()
        .unwrap()
        .delete_connector("c-track")
        .unwrap());
    live.hub.forget_connector("c-track");
    let got = tokio::time::timeout(std::time::Duration::from_secs(5), asked)
        .await
        .expect("the question ended with its connector")
        .unwrap();
    assert_eq!(got["ok"]["action"], "decline", "{got}");
    assert!(!live.hub.answer_vendor(thread, &id, &json!({"q0": "Atlas"})));
    assert!(live.hub.pending_ids().is_empty());
    // Saved again under another launch_rev while the card is open: the person's answer is not sent.
    live.store
        .lock()
        .unwrap()
        .put_connector(&row(json!(["track"])))
        .unwrap();
    let asked = ask(live.connector_secret_for(&run, "c-track"));
    let id = opened(&mut rx).await;
    live.store
        .lock()
        .unwrap()
        .put_connector(&row(json!(["track", "--verbose"])))
        .unwrap();
    assert!(live.hub.answer_vendor(thread, &id, &json!({"q0": "Atlas"})));
    let got = tokio::time::timeout(std::time::Duration::from_secs(5), asked).await;
    assert_eq!(got.expect("answered").unwrap()["ok"]["action"], "decline");
    // Control: the same save answered is the person's answer.
    let asked = ask(live.connector_secret_for(&run, "c-track"));
    let id = opened(&mut rx).await;
    assert!(live.hub.answer_vendor(thread, &id, &json!({"q0": "Atlas"})));
    assert_eq!(asked.await.unwrap()["ok"]["action"], "accept");
    let _ = std::fs::remove_dir_all(&dir);
}

/// The app asks for the save the socket authorized (its launch_rev), never the connector's current row: saved again in
/// between, there is no card and the wrapper is declined. A reply being written holds that save, so a save or remove of
/// the connector waits until the reply is out, and a save the row no longer names cannot be held.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_question_for_a_save_that_is_gone_gets_no_card_and_a_held_reply_blocks_a_save() {
    use seq_mcp::Harness;
    use sequence_core::connectors as cx;
    let dir = scratch("conn-elicit-rev");
    let app = live_app(&dir, vec![]);
    let live = &app.live;
    let thread = thread_of(live, "claude");
    let row = |args: Value| -> cx::Connector {
        serde_json::from_value(
            json!({"id": "c-track", "name": "Tracker", "server": "seqc_track", "kind": "stdio",
            "command": "npx", "args": args, "providers": {"claude": true}, "created_at": 0}),
        )
        .unwrap()
    };
    let rev = || {
        live.store
            .lock()
            .unwrap()
            .connector_launch_rev("c-track")
            .unwrap()
            .unwrap()
    };
    live.store
        .lock()
        .unwrap()
        .put_connector(&row(json!(["track"])))
        .unwrap();
    let rev_a = rev();
    let run = format!("t{thread}-claude-1");
    assert!(live.activate_run(&run, thread));
    live.hub.set_run_mode(&run, Mode::Auto);
    let _ = live.secret_for(&run);
    let (tx, mut rx) = mpsc::channel(8);
    live.hub.attach(&run, tx);
    let h = AppHarness(live.clone());
    let caller = Caller {
        run_id: run.clone(),
        depth: 0,
    };
    let form = json!({"message": "Which project?", "requestedSchema": {"type": "object",
        "properties": {"project": {"type": "string", "title": "Project"}}, "required": ["project"]}});
    // Authorized as A, saved again as B before the app reads: no card, a decline.
    live.store
        .lock()
        .unwrap()
        .put_connector(&row(json!(["track", "--verbose"])))
        .unwrap();
    let rev_b = rev();
    assert_ne!(rev_a, rev_b);
    let got = tokio::time::timeout(
        std::time::Duration::from_secs(5),
        h.connector_elicit_at(&caller, "c-track", &rev_a, &form),
    )
    .await
    .expect("declined without a card")
    .unwrap();
    assert_eq!(got["action"], "decline", "{got}");
    assert!(live.hub.pending_ids().is_empty());
    let cards: Vec<_> = std::iter::from_fn(|| rx.try_recv().ok())
        .filter(|e| matches!(e, AgentEvent::Approval { .. }))
        .collect();
    assert!(
        cards.is_empty(),
        "a card for a save that is gone: {cards:?}"
    );
    // Only the save the row names can be held; while held, another save of the connector waits.
    assert!(h.connector_hold("c-track", &rev_a).is_none());
    let hold = h
        .connector_hold("c-track", &rev_b)
        .expect("the current save");
    let (saved, waited) = std::sync::mpsc::channel();
    let store = live.store.clone();
    let next = row(json!(["track", "--quiet"]));
    std::thread::spawn(move || {
        store.lock().unwrap().put_connector(&next).unwrap();
        saved.send(()).unwrap();
    });
    assert!(
        waited
            .recv_timeout(std::time::Duration::from_millis(300))
            .is_err(),
        "a save went ahead while a reply for the save before it was being written"
    );
    drop(hold);
    waited
        .recv_timeout(std::time::Duration::from_secs(5))
        .expect("the save goes ahead once the reply is written");
    assert_ne!(rev(), rev_b);
    let _ = std::fs::remove_dir_all(&dir);
}
