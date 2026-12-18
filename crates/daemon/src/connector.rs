//! `seqd connector-run`: how every agent runs one of the person's connectors (Settings > Connectors,
//! `sequence_core::connectors`). Usage:
//!   seqd connector-run --id <id> --name <name> --socket <path> --rev <save> --run <run id> [--env K1,K2]
//!                      [--header H1,H2] [--search-over <bytes>] [--url <https url> | -- <command> [args...]]
//! How the server starts (its command line, or its whole address) is read from the credential store by id
//! (`cx::LAUNCH_KEY`, one item per connector): the app's command line for an agent never carries it, so no part of it
//! is in an agent's config or the process list. A store that does not give it, or gives one another save wrote than
//! `--rev` (which the app also checks against the row when it authorizes the run), starts nothing. A `--url` or a
//! command after `--` runs as given instead: only a caller that registered that exact command line for the run gets
//! that far (the tests), never the app.
//! `--search-over`: a whole tools/list over that many bytes goes to the agent as two search tools (`toolsearch`);
//! without it the list is sent whole.
//! The secrets named by `--env` and `--header` are read from the OS credential store (`seq-vault`), never from an
//! argument or a file; the MCP sign-in's refresh token (`Authorization-refresh`, any case) is refused. A stdio server
//! gets them in its own environment. An HTTP server (`--url`, D5) goes through the
//! app: seqd links no network code, so each message is handed to the app's HTTP bridge over `--socket` (op
//! `connector_http`), which reads the header secrets itself and asks the run's approval hub before each `tools/call`.
//! For a stdio server each `tools/call` is asked of the hub here. Tool counts use a short-lived registered probe run.
//! A call out of the connector's grant (#1205: the app's stored row, op `connector_grant`; no answer is no scopes) is
//! refused before the hub is asked, and reported to the app (op `connector_denied`), which shows one Denied card on the
//! run; another method out of it (`cx::method_scope`) is answered with a JSON-RPC error. A line that is not one JSON
//! object never reaches the server.
//! A Google sign-in's token (`--env GOOGLE_OAUTH_ACCESS_TOKEN`) is refreshed before the server starts and before each
//! allowed call ([`refresh`]); a kept token other than the server's restarts it with that one (`cx::relay_renewing`).
//! A refusal says "sign in to Google again": at the start seqd exits with it, during a session the server is stopped
//! and every request is answered with it.
//! A stdio server may ask the person a question in the middle of a tool call (MCP elicitation): seqd tells it so, and
//! its `elicitation/create` goes to the app (op `connector_elicit`), never the agent; no answer is a decline.
use sequence_core::accounts::GOOGLE_TOKEN_VAR;
use sequence_core::connectors as cx;
use serde_json::Value;

/// The credential store ([`seq_vault`]'s switch: the OS store, or a debug profile's), for connector launch specs.
pub struct Keychain;

impl cx::Secrets for Keychain {
    fn put(&self, id: &str, key: &str, value: &str) -> Result<(), String> {
        seq_vault::connector_store(id, key, value).map_err(|e| e.to_string())
    }
    fn get(&self, id: &str, key: &str) -> Result<Option<String>, String> {
        seq_vault::connector_load(id, key).map_err(|e| e.to_string())
    }
    fn delete(&self, id: &str, key: &str) -> Result<(), String> {
        seq_vault::connector_delete(id, key).map_err(|e| e.to_string())
    }
}

fn opt(args: &[String], k: &str) -> Option<String> {
    let end = args.iter().position(|a| a == "--").unwrap_or(args.len());
    args[..end]
        .iter()
        .position(|a| a == k)
        .and_then(|i| args.get(i + 1))
        .cloned()
}

fn keys(args: &[String], k: &str) -> Vec<String> {
    opt(args, k)
        .map(|v| {
            v.split(',')
                .filter(|s| !s.is_empty())
                .map(String::from)
                .collect()
        })
        .unwrap_or_default()
}

/// Stop, saying why on stderr under the prefix the app's probe reads back (`cx::list_tools`): the reason is what Add
/// and Test show the person.
fn fail(msg: impl std::fmt::Display) -> ! {
    eprintln!("{}{msg}", cx::WRAPPER_SAYS);
    std::process::exit(2)
}

/// Ask the run's approval hub about one call (fail closed: no run, no hub, no yes).
async fn approve(
    socket: &str,
    run: Option<&str>,
    id: &str,
    name: &str,
    tool: &str,
    arguments: Value,
) -> bool {
    let Some(run) = run else { return false };
    let h = seq_mcp::SocketHarness {
        path: socket.into(),
    };
    let caller = seq_mcp::Caller {
        run_id: run.into(),
        depth: 0,
    };
    let input = cx::approval_input(id, name, tool, &arguments);
    use seq_mcp::Harness;
    h.connector_approve(&caller, id, &input).await.0.allowed()
}

/// MCP elicitation: the server's question goes to the app, which asks the person on the run's card. An error, an older
/// app or nobody to ask is a decline (fail closed).
async fn ask_app(socket: &str, run: &str, id: &str, params: Value) -> Value {
    let h = seq_mcp::SocketHarness {
        path: socket.into(),
    };
    let caller = seq_mcp::Caller {
        run_id: run.into(),
        depth: 0,
    };
    use seq_mcp::Harness;
    h.connector_elicit(&caller, id, &params)
        .await
        .unwrap_or_else(|_| sequence_core::asks::elicit_declined())
}

/// #1051 slice 2b: tell the app that a call to `tool` was refused out of the grant, so it shows one Denied card on the
/// run. Best effort and bounded: the refusal stands whatever the app answers.
async fn report(socket: &str, run: &str, id: &str, tool: &str) {
    let h = seq_mcp::SocketHarness {
        path: socket.into(),
    };
    let caller = seq_mcp::Caller {
        run_id: run.into(),
        depth: 0,
    };
    use seq_mcp::Harness;
    let told = h.connector_denied(&caller, id, tool);
    let _ = tokio::time::timeout(std::time::Duration::from_secs(5), told).await;
}

/// #1205: connector `id`'s grant from the app's stored row (op `connector_grant`), bounded; `None` when there is no
/// answer, which the caller reads as no scopes.
async fn grant(socket: &str, run: Option<&str>, id: &str) -> Option<seq_mcp::ConnectorGrant> {
    let h = seq_mcp::SocketHarness {
        path: socket.into(),
    };
    let caller = seq_mcp::Caller {
        run_id: run.unwrap_or_default().into(),
        depth: 0,
    };
    use seq_mcp::Harness;
    let asked = h.connector_grant(&caller, id);
    tokio::time::timeout(std::time::Duration::from_secs(5), asked)
        .await
        .ok()?
        .ok()
}

/// #1051: `google::fresh` trades connector `id`'s refresh token when its access token has fewer than `MARGIN_SECS`
/// left: true when a new one was kept. It runs the system's curl (`CurlExchange`, a spawned program: no network crate
/// reaches seqd). Google's refusal deletes the sign-in; Google out of reach keeps the old token for what it has left.
fn refresh(id: &str) -> Result<bool, String> {
    use seq_accounts::oauth::{google, CurlExchange};
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs());
    let (ep, store) = (google::Endpoints::google(), seq_vault::default_store());
    google::fresh(&CurlExchange, &ep, &*store, id, now).map_err(|e| e.to_string())
}

pub async fn run(args: &[String]) {
    let id = opt(args, "--id").unwrap_or_else(|| fail("--id required"));
    let name = opt(args, "--name").unwrap_or_else(|| id.clone());
    let socket = opt(args, "--socket").unwrap_or_default();
    let run = opt(args, "--run");
    let Some(run_id) = run.as_deref() else {
        fail("--run is required")
    };
    if socket.is_empty() {
        fail("--socket is required");
    }
    {
        let h = seq_mcp::SocketHarness {
            path: socket.clone().into(),
        };
        let caller = seq_mcp::Caller {
            run_id: run_id.into(),
            depth: 0,
        };
        use seq_mcp::Harness;
        let asked = h.connector_run_authorize(&caller, &id, args);
        let allowed = tokio::time::timeout(std::time::Duration::from_secs(5), asked)
            .await
            .ok()
            .and_then(|r| r.ok())
            .unwrap_or(false);
        if !allowed {
            fail("this connector call is not registered for the live run");
        }
    }
    let signed_out =
        format!("{name} is not signed in to Google: sign in to Google again in Settings > Tools");
    let try_load = |k: &String| -> Result<(String, String), String> {
        // The MCP sign-in's refresh token is for its token endpoint only, never a server's environment or header.
        if k.eq_ignore_ascii_case(cx::OAUTH_REFRESH_KEY) {
            return Err(format!(
                "{k} is the sign-in's refresh token and is never given to a server"
            ));
        }
        // How the server starts is read once, below; it is never a variable or a header.
        if k.eq_ignore_ascii_case(cx::LAUNCH_KEY) {
            return Err(format!(
                "{k} is how the server starts and is never given to it"
            ));
        }
        match seq_vault::connector_load(&id, k) {
            Ok(Some(v)) => Ok((k.clone(), v)),
            Ok(None) if k == GOOGLE_TOKEN_VAR => Err(signed_out.clone()),
            Ok(None) => Err(sequence_core::refusal::Refusal::connector_secret(&name, k).message()),
            Err(e) => Err(format!("the credential store did not give {k}: {e}")),
        }
    };
    let load = |k: &String| try_load(k).unwrap_or_else(|e| fail(e));
    let given = args.iter().any(|a| a == "--") || opt(args, "--url").is_some();
    let spec = if given {
        cx::Spec {
            url: opt(args, "--url").unwrap_or_default(),
            ..Default::default()
        }
    } else {
        let rev = opt(args, "--rev").unwrap_or_default();
        cx::read_spec(&Keychain, &id, &rev)
            .unwrap_or_else(|why| fail(format!("{name} did not start. {why}")))
    };
    let env_keys = keys(args, "--env");
    let google = env_keys.iter().any(|k| k == GOOGLE_TOKEN_VAR);
    if google {
        if let Err(e) = refresh(&id) {
            eprintln!("seqd connector-run: {name}: {e}");
        }
    }
    let env: Vec<(String, String)> = env_keys.iter().map(load).collect();
    let headers: Vec<(String, String)> = keys(args, "--header").iter().map(load).collect();
    let secrets: Vec<String> = env
        .iter()
        .chain(headers.iter())
        .map(|(_, v)| v.clone())
        .collect();
    let ask = {
        let (socket, run, id, name) = (socket.clone(), run.clone(), id.clone(), name.clone());
        move |tool: String, arguments: Value| {
            let (socket, run, id, name) = (socket.clone(), run.clone(), id.clone(), name.clone());
            async move { approve(&socket, run.as_deref(), &id, &name, &tool, arguments).await }
        }
    };
    let search_over = opt(args, "--search-over").and_then(|b| b.parse().ok());
    if !spec.url.is_empty() {
        let mut secrets = secrets;
        secrets.extend(spec.values());
        let url = spec.url.clone();
        // seqd links no network code (seq-guards no_network_crate_reaches_seqd): the app's bridge sends the messages.
        // The header values loaded above are only used to scrub what comes back.
        let session = format!(
            "{id}:{}:{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_nanos())
                .unwrap_or(0)
        );
        let h = std::sync::Arc::new(seq_mcp::SocketHarness {
            path: socket.clone().into(),
        });
        let caller = seq_mcp::Caller {
            run_id: run.clone().unwrap_or_default(),
            depth: 0,
        };
        let send = |m: Value| {
            let (h, caller, id, session) = (h.clone(), caller.clone(), id.clone(), session.clone());
            async move {
                use seq_mcp::Harness;
                h.connector_http(&caller, &id, &session, m)
                    .await
                    .map_err(|e| e.to_string())
            }
        };
        let _ = &ask;
        let stdin = tokio::io::BufReader::new(tokio::io::stdin());
        if let Err(e) = cx::relay_http(
            stdin,
            tokio::io::stdout(),
            &name,
            &secrets,
            send,
            search_over,
            cx::allowlist_at(&url),
        )
        .await
        {
            fail(e);
        }
        return;
    }
    let (program, server_args): (String, Vec<String>) = if given {
        let Some(dash) = args.iter().position(|a| a == "--") else {
            fail("a command after -- or --url is required")
        };
        let Some(program) = args.get(dash + 1) else {
            fail("no command after --")
        };
        (program.clone(), args[dash + 2..].to_vec())
    } else if spec.command.is_empty() {
        fail(format!(
            "{name} did not start: the keychain keeps no command for it"
        ))
    } else {
        // A catalogue package under npx runs at its pinned release.
        let run = cx::run_args(&spec.command, &spec.args);
        (spec.command.clone(), run)
    };
    let launch = cx::Spec {
        command: program.clone(),
        args: server_args.clone(),
        ..Default::default()
    }
    .values();
    let program = &program;
    if let Err(e) = seq_mcp::plugins::verify_staged_entry(program) {
        fail(format!("{name} did not start: {e}"));
    }
    let child = cx::spawn_server(program, &server_args, &env)
        .unwrap_or_else(|e| fail(cx::not_started(&name, program, &env, &e)));
    // The grant (#1051): a call or method out of it is refused here, before the hub is asked. #1205: it is the app's
    // stored row's grant, asked over `--socket` before every tool or scoped method (as the HTTP bridge reloads the row),
    // so a scope turned off mid-run refuses the next message; no answer (no app, no row, an error) is no scopes.
    // Listing and protocol methods never reach `refuse`.
    let c: cx::Connector =
        serde_json::from_value(serde_json::json!({"id": id, "name": name, "server": "",
        "kind": "stdio", "command": program, "args": &server_args, "created_at": 0}))
        .unwrap_or_else(|e| fail(e));
    // A tool refusal is reported to the run's chat (no run: a tool count, nobody to tell) before it is answered. A
    // method refusal is answered with a JSON-RPC error (a notification's is dropped by the relay), and makes no card.
    let refuse = |rid: &Value, ask: cx::Ask| {
        // Owned: the future outlives `ask`. `scope` is `None` for a tool call.
        let (what, scope) = match ask {
            cx::Ask::Tool(tool) => (tool.to_string(), None),
            cx::Ask::Method(m, scope) => (m.to_string(), Some(scope)),
        };
        let (mut c, rid, socket, run, id) = (
            c.clone(),
            rid.clone(),
            socket.clone(),
            run.clone(),
            id.clone(),
        );
        async move {
            let g = grant(&socket, run.as_deref(), &id)
                .await
                .unwrap_or_default();
            (c.grants, c.read_hints, c.tool_scopes) = (g.grants, g.read_hints, g.tool_scopes);
            let no = match scope {
                None => cx::refusal(&c, &rid, &what),
                Some(scope) => cx::method_refusal(&c, &rid, &what, scope),
            };
            if let (Some(_), Some(run), None) = (&no, &run, scope) {
                report(&socket, run, &id, &what).await;
            }
            no
        }
    };
    // Before each allowed call, nothing in flight: a token near its end is traded. A kept token other than the one the
    // running server started with (traded here or by another seqd, or a new sign-in) restarts it; no token (Google
    // refused, or the connector was removed) stops it with "sign in to Google again"; a secret that cannot be read
    // again or a server that does not start refuses the call and keeps the old one; Google out of reach keeps it.
    let renew = |started: &[String]| {
        let next = if !google {
            cx::Renew::Keep
        } else {
            if let Err(e) = refresh(&id) {
                eprintln!("seqd connector-run: {name}: {e}");
            }
            match try_load(&GOOGLE_TOKEN_VAR.to_string()) {
                Ok((_, t)) if started.contains(&t) => cx::Renew::Keep,
                Ok(_) => match env_keys.iter().map(try_load).collect::<Result<Vec<_>, _>>() {
                    Err(e) => cx::Renew::Refuse(e),
                    Ok(env) => match cx::spawn_server(program, &server_args, &env) {
                        Ok(c) => cx::Renew::Restart(c, env.into_iter().map(|(_, v)| v).collect()),
                        Err(e) => cx::Renew::Refuse(format!("{name} did not start again: {e}")),
                    },
                },
                Err(e) if e == signed_out => cx::Renew::Stop(e),
                Err(e) => cx::Renew::Refuse(e),
            }
        };
        async move { next }
    };
    let elicit = {
        let (socket, run, id) = (socket.clone(), run_id.to_string(), id.clone());
        move |params: Value| {
            let (socket, run, id) = (socket.clone(), run.clone(), id.clone());
            async move { ask_app(&socket, &run, &id, params).await }
        }
    };
    let stdin = tokio::io::BufReader::new(tokio::io::stdin());
    let out = tokio::io::stdout();
    let relay = cx::relay_renewing(
        child,
        stdin,
        out,
        &name,
        &secrets,
        &launch,
        refuse,
        ask,
        renew,
        search_over,
        Some(elicit),
    );
    // The relay ends when the agent or the server closes its side. Leave at once: returning would wait on the read of
    // stdin, which an agent still waiting for its answer never ends, so it would wait on a server that is gone. A pipe
    // closed under a write is the same ending, not a reason of the wrapper's.
    match relay.await {
        Err(e) if e.kind() != std::io::ErrorKind::BrokenPipe => fail(e),
        _ => std::process::exit(0),
    }
}
