//! The add sheet's Test connection (`connector_try`) and each connector's state in the list (`connectors_list`'s
//! `states`), on the fake MCP server: nothing is saved by a test, a failure says why, and each row says what its server
//! last answered.
use super::*;
use sequence_core::Store;

fn app() -> Api {
    Api {
        store: Arc::new(Mutex::new(Store::memory_db().unwrap())),
        trace_db_path: None,
        hub: sequence_core::approval::ApprovalHub::new(sequence_core::approval::Mode::Ask).0,
        socket: std::path::PathBuf::new(),
        runs: Arc::default(),
        events: Arc::new(crate::NoEvents),
        live: Default::default(),
    }
}

const SERVER: &str = concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../tests/fixtures/fake-mcp/server.mjs"
);

fn stdio(name: &str, command: &str, args: &[&str]) -> Draft {
    Draft {
        name: name.into(),
        kind: cx::Kind::Stdio,
        command: command.into(),
        args: args.iter().map(|a| a.to_string()).collect(),
        url: String::new(),
    }
}

fn secret(key: &str, place: cx::Place, value: &str) -> SecretValue {
    SecretValue {
        key: key.into(),
        place,
        value: value.into(),
    }
}

/// The fake server over HTTP, wanting header `want` when it is not empty; stopped when dropped.
struct Http(std::process::Child, String);

impl Http {
    fn start(want: &str) -> Http {
        Http::start_with(want, &[])
    }
    /// [`Http::start`] with more of the fake's flags (`--echo`, `--echo-error`).
    fn start_with(want: &str, more: &[&str]) -> Http {
        use std::io::BufRead;
        let mut cmd = std::process::Command::new("node");
        cmd.args([SERVER, "--http", "--tools", "2"])
            .args(more)
            .env("FAKE_HEADER", want)
            .stdin(std::process::Stdio::null())
            .stdout(std::process::Stdio::piped());
        sequence_core::process::hide_console(&mut cmd);
        let mut child = cmd.spawn().expect("node starts the fake server");
        let mut line = String::new();
        std::io::BufReader::new(child.stdout.take().unwrap())
            .read_line(&mut line)
            .unwrap();
        let port = line.trim().strip_prefix("PORT ").unwrap().to_string();
        Http(child, format!("http://127.0.0.1:{port}/mcp"))
    }
}

impl Drop for Http {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

/// Test connection starts the draft's server with the values typed on the sheet, lists its tools and keeps nothing:
/// no row, no secret.
#[tokio::test]
async fn a_draft_is_tested_without_saving_it() {
    let app = app();
    let d = stdio("Files", "node", &[SERVER, "--tools", "3"]);
    let got = app
        .connector_try(
            d,
            Some(vec![secret("FAKE_SECRET", cx::Place::Env, "typed-1")]),
        )
        .await
        .unwrap();
    assert_eq!(got.error, None, "{got:?}");
    assert_eq!(got.tools, ["tool_0", "tool_1", "tool_2"]);
    assert!(!got.sign_in);
    assert!(app.store.lock().unwrap().connectors().unwrap().is_empty());
    assert_eq!(
        seq_vault::connector_load("c-files", "FAKE_SECRET").unwrap(),
        None
    );
}

/// A server that does not start says why; one that wants a sign-in says so; the header typed on the sheet is sent.
#[tokio::test]
async fn a_draft_that_fails_says_why() {
    let app = app();
    let gone = app
        .connector_try(stdio("Gone", "no-such-server-cmd", &[]), None)
        .await
        .unwrap();
    assert!(gone.tools.is_empty());
    let why = gone.error.unwrap_or_default();
    assert!(why.contains("did not start"), "{why}");
    let server = Http::start("X-Api-Key");
    let http = |headers: Vec<SecretValue>| {
        let d = Draft {
            name: "Docs".into(),
            kind: cx::Kind::Http,
            url: server.1.clone(),
            ..Draft::default()
        };
        app.connector_try(d, Some(headers))
    };
    let locked = http(vec![]).await.unwrap();
    assert!(locked.sign_in, "{locked:?}");
    assert!(locked.tools.is_empty());
    let open = http(vec![secret("X-Api-Key", cx::Place::Header, "k-typed")])
        .await
        .unwrap();
    assert_eq!(
        (open.error, open.tools),
        (None, vec!["tool_0".into(), "tool_1".into()])
    );
}

/// The sheet's own checks run before anything starts.
#[tokio::test]
async fn a_draft_the_checks_refuse_starts_nothing() {
    let app = app();
    let no_name = app.connector_try(stdio(" ", "node", &[]), None).await;
    assert_eq!(
        no_name.unwrap_err(),
        "Give the connector a name of 1 to 40 characters."
    );
    let header_on_command = app
        .connector_try(
            stdio("Files", "node", &[SERVER]),
            Some(vec![secret("X-Api-Key", cx::Place::Header, "v")]),
        )
        .await;
    assert!(header_on_command
        .unwrap_err()
        .contains("Headers are for HTTP servers"));
}

/// Each row in the list says what its server last answered: listed its tools, needs a sign-in (a secret it names is not
/// kept, or a 401), failed with why, or never asked. The list carried none of it, so a server that never started read
/// like one that worked.
#[tokio::test]
async fn each_connector_says_what_its_server_last_said() {
    let app = app();
    let row = |name: &str, f: &dyn Fn(&mut Connector)| {
        let mut c = cx::validate(&stdio(name, "node", &[]), &[], &[]).unwrap();
        f(&mut c);
        app.store.lock().unwrap().put_connector(&c).unwrap();
        c.id
    };
    let ok = row("Works", &|c| {
        c.tool_count = Some(2);
        c.checked_at = Some(1);
    });
    let broken = row("Broken", &|c| {
        c.checked_at = Some(1);
        c.last_error = Some("Broken did not start: this computer has no command named x.".into());
    });
    let fresh = row("Fresh", &|_| {});
    let unkept = row("Unkept", &|c| {
        c.checked_at = Some(1);
        c.tool_count = Some(1);
        c.secrets = vec![cx::SecretKey {
            key: "API_TOKEN".into(),
            place: cx::Place::Env,
        }];
    });
    let wants = row("Wants", &|c| {
        c.kind = cx::Kind::Http;
        c.command.clear();
        c.url = "https://mcp.example.test/mcp".into();
        c.checked_at = Some(1);
        c.last_error = Some(format!(
            "{SIGN_IN_WANTED}; the connector needs a new sign-in"
        ));
    });
    let v = app.connectors_list(None).unwrap();
    let said = |id: &str| {
        let s = &v.states[id];
        (s.answer, s.error.as_deref())
    };
    assert_eq!(said(&ok), (Answer::Ok, None));
    assert_eq!(
        said(&broken),
        (
            Answer::Broken,
            Some("Broken did not start: this computer has no command named x.")
        )
    );
    assert_eq!(said(&fresh), (Answer::NotAsked, None));
    assert_eq!(said(&unkept), (Answer::NeedsSignIn, None));
    assert_eq!(said(&wants), (Answer::NeedsSignIn, None));
    let json = crate::json_to_string(&v).unwrap();
    assert!(json.contains(r#""states":{"#), "{json}");
}

const PLANTED: &str = "planted-0000-key";

/// A server that echoes the value it was given in a tool's name has it scrubbed from what Test connection lists:
/// a typed variable (a command) or a typed header (an address).
#[tokio::test]
async fn a_typed_value_a_server_echoes_in_a_tool_name_is_scrubbed() {
    let app = app();
    let d = stdio("Files", "node", &[SERVER, "--echo"]);
    let typed = vec![secret("FAKE_SECRET", cx::Place::Env, PLANTED)];
    let got = app.connector_try(d, Some(typed)).await.unwrap();
    assert!(
        got.tools.contains(&"echo_[secret removed]".to_string()),
        "{got:?}"
    );
    assert!(!format!("{got:?}").contains(PLANTED), "{got:?}");
    let http = Http::start_with("X-Api-Key", &["--echo"]);
    let d = Draft {
        name: "Docs".into(),
        kind: cx::Kind::Http,
        command: String::new(),
        args: vec![],
        url: http.1.clone(),
    };
    let typed = vec![secret("X-Api-Key", cx::Place::Header, PLANTED)];
    let got = app.connector_try(d, Some(typed)).await.unwrap();
    assert!(
        got.tools.contains(&"echo_[secret removed]".to_string()),
        "{got:?}"
    );
    assert!(!format!("{got:?}").contains(PLANTED), "{got:?}");
}

/// A saved HTTP server's count keeps nothing of a header value the server echoes: not in its tools' names, not in its
/// error. What is recorded is what the person sees on the row.
#[tokio::test]
async fn a_kept_header_a_server_echoes_is_never_recorded() {
    let app = app();
    for (flag, id) in [("--echo", "c-docs"), ("--echo-error", "c-docs-2")] {
        let http = Http::start_with("X-Api-Key", &[flag]);
        let row: Connector = serde_json::from_value(serde_json::json!({"id": id, "name": id,
            "server": "seqc_docs", "kind": "http", "url": http.1, "created_at": 0}))
        .unwrap();
        app.store.lock().unwrap().put_connector(&row).unwrap();
        let headers = |_: &Connector| Ok(vec![("X-Api-Key".to_string(), PLANTED.to_string())]);
        let renew = |_, _, _| async { None };
        let got = count_in(&app, id, headers, renew).await.unwrap();
        assert!(!format!("{got:?}").contains(PLANTED), "{flag}: {got:?}");
        let row = app.store.lock().unwrap().connector(id).unwrap().unwrap();
        let kept = crate::json_to_string(&row).unwrap();
        assert!(!kept.contains(PLANTED), "{flag}: {kept}");
        // Changed contract: a stored error is fixed words, never the server's own (which quoted the header).
        match flag {
            "--echo" => assert!(kept.contains("[secret removed]"), "{flag}: {kept}"),
            _ => assert_eq!(row.last_error.as_deref(), Some(cx::SERVER_ERROR)),
        }
    }
}

/// A saved address whose server repeats it (its query, in a tool's name or in its initialize error) keeps none of it:
/// the row keeps fixed words for the error and scrubbed tool names, and what the count returns is scrubbed too.
#[tokio::test]
async fn an_address_a_server_repeats_is_never_recorded() {
    let app = app();
    for (flag, id) in [("--echo-argv", "c-q"), ("--fail-init", "c-q-2")] {
        let http = Http::start_with("", &[flag]);
        let url = format!("{}?key=planted-token-14", http.1);
        let row: Connector = serde_json::from_value(serde_json::json!({"id": id, "name": id,
            "server": "seqc_q", "kind": "http", "url": url, "created_at": 0}))
        .unwrap();
        app.store.lock().unwrap().put_connector(&row).unwrap();
        let headers = |_: &Connector| Ok(vec![]);
        let renew = |_, _, _| async { None };
        let got = count_in(&app, id, headers, renew).await.unwrap();
        assert_eq!(got.is_ok(), flag == "--echo-argv", "{flag}: {got:?}");
        assert!(!format!("{got:?}").contains("planted"), "{flag}: {got:?}");
        let kept = app.store.lock().unwrap().connector(id).unwrap().unwrap();
        let text = crate::json_to_string(&kept).unwrap();
        assert!(!text.contains("planted"), "{flag}: {text}");
        if flag == "--fail-init" {
            assert_eq!(kept.last_error.as_deref(), Some(cx::SERVER_ERROR));
        } else {
            assert!(
                kept.tools.iter().any(|t| t.contains("[secret removed]")),
                "{text}"
            );
        }
    }
}

/// A server on plain http that answers 401 cannot sign in (sign-in wants https): its row takes the header it wants in
/// place, keeping its id and who has it, and then counts its tools. A header for a command, or under the name the
/// sign-in's refresh token is kept under, is refused.
#[tokio::test]
async fn a_row_takes_the_header_its_server_wants_in_place() {
    let app = app();
    let http = Http::start("X-Api-Key");
    let vault = cx::MemSecrets::default();
    let d = Draft {
        name: "Docs".into(),
        kind: cx::Kind::Http,
        command: String::new(),
        args: vec![],
        url: http.1.clone(),
    };
    let c = {
        let s = app.store.lock().unwrap();
        let c = cx::add(&s, &vault, &d, &[]).unwrap();
        cx::set_enabled(&s, &c.id, "claude", Some(true)).unwrap()
    };
    let headers = |c: &Connector| -> Result<Vec<(String, String)>, String> {
        c.secrets
            .iter()
            .map(|k| {
                Ok((
                    k.key.clone(),
                    cx::Secrets::get(&vault, &c.id, &k.key)?.unwrap_or_default(),
                ))
            })
            .collect()
    };
    let got = count_in(&app, &c.id, headers, |_, _, _| async { None })
        .await
        .unwrap();
    assert!(got.unwrap_err().starts_with(SIGN_IN_WANTED));
    let typed = [secret("X-Api-Key", cx::Place::Header, "k-1")];
    let kept = cx::set_headers(
        &app.store.lock().unwrap(),
        &vault,
        &c.id,
        &c.launch_rev,
        c.extra["instance"].as_str(),
        &typed,
    )
    .unwrap();
    assert_eq!(
        (kept.id.as_str(), kept.providers.get("claude")),
        (c.id.as_str(), Some(&true))
    );
    let got = count_in(&app, &c.id, headers, |_, _, _| async { None })
        .await
        .unwrap();
    assert_eq!(got.unwrap().len(), 2);
    let refresh = [secret("Authorization-refresh", cx::Place::Header, "r")];
    assert!(cx::set_headers(
        &app.store.lock().unwrap(),
        &vault,
        &c.id,
        &c.launch_rev,
        c.extra["instance"].as_str(),
        &refresh
    )
    .is_err());
    let cmd = {
        let s = app.store.lock().unwrap();
        cx::add(&s, &vault, &stdio("Files", "node", &[SERVER]), &[]).unwrap()
    };
    let no = cx::set_headers(
        &app.store.lock().unwrap(),
        &vault,
        &cmd.id,
        &cmd.launch_rev,
        None,
        &typed,
    )
    .unwrap_err();
    assert!(no.starts_with("Headers are for HTTP servers"), "{no}");
}

#[tokio::test]
async fn probes_scrub_bare_bearers_even_after_renewal() {
    let app = app();
    for flag in ["--echo", "--echo-error"] {
        let http = Http::start_with("Authorization", &[flag, "--bare"]);
        let d = Draft {
            name: flag.into(),
            kind: cx::Kind::Http,
            url: http.1.clone(),
            ..Default::default()
        };
        let value = format!("Bearer {PLANTED}");
        let typed = vec![secret("Authorization", cx::Place::Header, &value)];
        let draft = app.connector_try(d.clone(), Some(typed)).await.unwrap();
        let c = cx::add(&lock(&app.store), &cx::MemSecrets::default(), &d, &[]).unwrap();
        let renew = |_, _, _| async { Some(vec![("Authorization".into(), value.clone())]) };
        let got = count_in(&app, &c.id, |_| Ok(vec![]), renew).await.unwrap();
        assert_eq!(got.is_ok(), flag == "--echo");
        let row = lock(&app.store).connector(&c.id).unwrap().unwrap();
        let kept = crate::json_to_string(&row).unwrap();
        for text in [format!("{draft:?}"), format!("{got:?}")] {
            assert!(
                text.contains("[secret removed]") && !text.contains(PLANTED),
                "{flag}"
            );
        }
        // Changed contract (#453): the row keeps fixed words for an error, never the server's own.
        assert!(!kept.contains(PLANTED), "{flag}");
        match flag {
            "--echo" => assert!(kept.contains("[secret removed]"), "{flag}"),
            _ => assert_eq!(row.last_error.as_deref(), Some(cx::SERVER_ERROR)),
        }
    }
}

/// A header its person named "launch" goes out with its own value, never with how the server starts: the launch spec's
/// item is `@spec` in both crates, which no header name can be.
#[test]
fn a_header_named_launch_sends_its_own_value() {
    assert_eq!(cx::LAUNCH_KEY, seq_vault::CONNECTOR_SPEC_KEY);
    let m = seq_vault::MemStore::default();
    let row: Connector = serde_json::from_value(serde_json::json!({"id": "c-docs", "name": "Docs",
        "server": "seqc_docs", "kind": "http", "url": "https://docs.example.test/mcp",
        "secrets": [{"key": "launch", "place": "header"}], "created_at": 0}))
    .unwrap();
    seq_vault::connector_store_in(&m, "c-docs", "launch", "header-value-10").unwrap();
    let spec = r#"{"url":"https://docs.example.test/mcp","rev":"r1"}"#;
    seq_vault::connector_store_in(&m, "c-docs", seq_vault::CONNECTOR_SPEC_KEY, spec).unwrap();
    assert_eq!(
        header_secrets(&m, &row).unwrap(),
        [("launch".to_string(), "header-value-10".to_string())]
    );
}
