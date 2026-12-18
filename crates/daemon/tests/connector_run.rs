//! `seqd connector-run` end to end against the fake MCP server (stdio; HTTP is refused): a tool call without a run is
//! refused before it reaches the server.
use futures::FutureExt;
use serde_json::Value;
use std::io::{BufRead, BufReader, Write};
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::sync::Arc;

fn fixture() -> String {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../tests/fixtures/fake-mcp/server.mjs")
        .to_string_lossy()
        .into_owned()
}

const INPUT: &str = concat!(
    r#"{"jsonrpc":"2.0","id":1,"method":"initialize","params":{}}"#,
    "\n",
    r#"{"jsonrpc":"2.0","method":"notifications/initialized"}"#,
    "\n",
    r#"{"jsonrpc":"2.0","id":2,"method":"tools/list","params":{}}"#,
    "\n",
    r#"{"jsonrpc":"2.0","id":3,"method":"tools/call","params":{"name":"tool_0","arguments":{}}}"#,
    "\n",
);

struct TestDir(PathBuf);

impl TestDir {
    fn new(prefix: &str) -> Self {
        static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
        let n = NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let dir = std::env::temp_dir().join(format!("{prefix}-{}-{n}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        Self(dir)
    }
}

impl Drop for TestDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// Put `args` on a live registered run and answer its exact ACL shape: the socket, run id and scoped wrapper token.
fn authorized(args: &[String]) -> (Vec<String>, String, TestDir) {
    let dir = TestDir::new("seq-connector-acl");
    let socket = dir.0.join("harness.sock");
    let approver: seq_mcp::Approver = Arc::new(|_| async { seq_mcp::Decision::Deny }.boxed());
    let spawner: seq_mcp::Spawner = Arc::new(|_| async { Err("unused".into()) }.boxed());
    let harness = seq_mcp::LocalHarness::new(
        sequence_core::Store::memory_db().unwrap(),
        approver,
        spawner,
        seq_mcp::DEFAULT_MAX_DEPTH,
    );
    harness.bind_run("acl-run", 1);
    let id = args
        .iter()
        .position(|a| a == "--id")
        .and_then(|i| args.get(i + 1))
        .cloned()
        .unwrap_or_default();
    harness.require_connector_secret("acl-run", &id, "acl-connector-token");
    let mut out: Vec<String> = args.to_vec();
    if let Some(i) = out.iter().position(|a| a == "--socket") {
        out[i + 1] = socket.to_string_lossy().into_owned();
    }
    let dash = out.iter().position(|a| a == "--").unwrap_or(out.len());
    out.splice(dash..dash, ["--run".into(), "acl-run".into()]);
    harness.register_connector_run("acl-run", &out[1..]);
    let h: Arc<dyn seq_mcp::Harness> = Arc::new(harness);
    let s = socket.clone();
    std::thread::spawn(move || {
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        rt.block_on(async move {
            let _ = seq_mcp::serve_socket(&s, h).await;
        });
    });
    for _ in 0..6000 {
        if socket.exists() {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    assert!(socket.exists(), "the harness socket never appeared");
    (out, "acl-connector-token".into(), dir)
}

/// Run the wrapper with `INPUT`, keep stdin open until three answers arrived, return them by id.
fn talk(raw: &[String]) -> Vec<Value> {
    talk_in(raw, &[])
}

/// [`talk`] with more of the wrapper's environment (a debug profile, whose credential store it reads).
fn talk_in(raw: &[String], envs: &[(&str, &std::path::Path)]) -> Vec<Value> {
    let (args, token, _guard) = authorized(raw);
    let mut cmd = Command::new(env!("CARGO_BIN_EXE_seqd"));
    sequence_core::process::hide_console(&mut cmd);
    let mut c = cmd
        .args(&args)
        .envs(envs.iter().copied())
        .env("SEQ_RUN_TOKEN", token)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::inherit())
        .spawn()
        .unwrap();
    c.stdin
        .as_mut()
        .unwrap()
        .write_all(INPUT.as_bytes())
        .unwrap();
    let mut out = BufReader::new(c.stdout.take().unwrap());
    let mut got = vec![];
    while got.len() < 3 {
        let mut l = String::new();
        if out.read_line(&mut l).unwrap() == 0 {
            break;
        }
        got.push(serde_json::from_str::<Value>(&l).unwrap());
    }
    drop(c.stdin.take());
    let st = c.wait().unwrap();
    assert!(st.success(), "{st:?}");
    got.sort_by_key(|v| v["id"].as_u64());
    got
}

fn check(got: &[Value], server: &str) {
    assert_eq!(got.len(), 3, "{got:?}");
    assert_eq!(got[0]["result"]["serverInfo"]["name"], server);
    assert_eq!(got[1]["result"]["tools"].as_array().unwrap().len(), 2);
    assert_eq!(
        got[2]["result"]["isError"], true,
        "a call without a run is refused: {got:?}"
    );
}

/// Keep `args` (after `node`) as connector `id`'s launch spec in the debug profile `profile`, written by save `r1`.
fn keep_spec(profile: &TestDir, id: &str, args: &[String]) {
    let spec = serde_json::json!({"command": "node", "args": args, "rev": "r1"});
    let store = seq_vault::ProfileStore::new(profile.0.join(seq_vault::PROFILE_DIR));
    seq_vault::connector_store_in(&store, id, seq_vault::CONNECTOR_SPEC_KEY, &spec.to_string())
        .unwrap();
}

/// The wrapper's command line for connector `id` as the app writes it: the connector and its save, nothing of the spec.
fn named(id: &str, rev: &str) -> Vec<String> {
    [
        "connector-run",
        "--id",
        id,
        "--name",
        "Kept",
        "--socket",
        "none",
        "--rev",
        rev,
    ]
    .map(String::from)
    .to_vec()
}

/// Run the wrapper for `raw` in debug profile `profile` with nothing on stdin: its exit code and stderr.
fn refused(raw: &[String], profile: &TestDir) -> (Option<i32>, String) {
    let (args, token, _guard) = authorized(raw);
    let mut cmd = Command::new(env!("CARGO_BIN_EXE_seqd"));
    sequence_core::process::hide_console(&mut cmd);
    let out = cmd
        .args(&args)
        .env(seq_vault::DEBUG_PROFILE_VAR, &profile.0)
        .env("SEQ_RUN_TOKEN", token)
        .stdin(Stdio::null())
        .output()
        .unwrap();
    (
        out.status.code(),
        String::from_utf8_lossy(&out.stderr).into_owned(),
    )
}

/// The app's command line names the connector and its save only: the wrapper reads how its server starts from the
/// credential store by id (here a debug profile's). One the store does not have, or one another save wrote, starts
/// nothing and says why.
#[test]
fn the_wrapper_starts_what_the_credential_store_keeps_and_nothing_without_it() {
    let profile = TestDir::new("seq-connector-spec");
    keep_spec(
        &profile,
        "c-kept",
        &[fixture(), "--tools".into(), "2".into()],
    );
    let envs = [(seq_vault::DEBUG_PROFILE_VAR, profile.0.as_path())];
    check(&talk_in(&named("c-kept", "r1"), &envs), "fake-mcp");
    let (code, err) = refused(&named("c-none", "r1"), &profile);
    assert_eq!(code, Some(2), "{err}");
    assert!(
        err.contains("Kept did not start. Needs the keychain"),
        "{err}"
    );
    let (code, err) = refused(&named("c-kept", "r0"), &profile);
    assert_eq!(code, Some(2), "{err}");
    assert!(err.contains("another save"), "{err}");
}

#[test]
fn launch_echo_in_a_stdio_reply_never_leaves_the_wrapper() {
    let profile = TestDir::new("seq-connector-echo");
    keep_spec(
        &profile,
        "c-echo",
        &[fixture(), "--fail-init".into(), "planted-mark".into()],
    );
    let envs = [(seq_vault::DEBUG_PROFILE_VAR, profile.0.as_path())];
    let got = talk_in(&named("c-echo", "r1"), &envs);
    let why = got[0]["error"]["message"].as_str().unwrap();
    assert!(why.contains("cannot start"));
    assert!(!why.contains("planted-mark"));
    assert_eq!(got[1]["result"]["tools"][0]["name"], "tool_0");
}

/// Nothing decides which argument is a secret: the official servers' credential-file flags reach the server exactly as
/// the person wrote them.
#[test]
fn official_flags_reach_the_server_unchanged() {
    let profile = TestDir::new("seq-connector-argv");
    let seen = profile.0.join("argv.json");
    let args: Vec<String> = [
        fixture().as_str(),
        "--argv-file",
        seen.to_str().unwrap(),
        "--secrets",
        "./x.env",
        "--key-file",
        "k.pem",
        "--token-file",
        "t.txt",
        "--credentials",
        "c.json",
    ]
    .map(String::from)
    .to_vec();
    keep_spec(&profile, "c-flags", &args);
    let envs = [(seq_vault::DEBUG_PROFILE_VAR, profile.0.as_path())];
    talk_in(&named("c-flags", "r1"), &envs);
    let got: Vec<String> = serde_json::from_str(&std::fs::read_to_string(&seen).unwrap()).unwrap();
    assert_eq!(got, args[1..]);
}

#[test]
fn stdio_server_through_the_wrapper() {
    let args: Vec<String> = [
        "connector-run",
        "--id",
        "c-fake",
        "--name",
        "Fake",
        "--socket",
        "none",
        "--",
        "node",
    ]
    .iter()
    .map(|s| s.to_string())
    .chain([fixture(), "--tools".into(), "2".into()])
    .collect();
    check(&talk(&args), "fake-mcp");
}

/// A server the wrapper cannot start tells the probe behind Add and Test why. Before, the wrapper's reason went to a
/// stderr nobody read, and every failure read "The server closed before it answered."
#[test]
fn a_server_the_wrapper_cannot_start_tells_the_probe_why() {
    let rt = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap();
    let wrapped = |command: &[&str]| -> Vec<String> {
        [
            "connector-run",
            "--id",
            "c-fake",
            "--name",
            "Fake",
            "--socket",
            "none",
            "--",
        ]
        .iter()
        .chain(command)
        .map(|s| s.to_string())
        .collect()
    };
    let probe = |raw: Vec<String>| {
        let (args, token, _guard) = authorized(&raw);
        rt.block_on(sequence_core::connectors::list_tools(
            env!("CARGO_BIN_EXE_seqd"),
            &args,
            &[("SEQ_RUN_TOKEN".to_string(), token)],
            std::time::Duration::from_secs(30),
        ))
    };
    let why = probe(wrapped(&["no-such-command-5521"])).unwrap_err();
    assert!(
        why.starts_with("Fake did not start") && why.contains("no-such-command-5521"),
        "{why}"
    );
    // Positive control: the same probe on a command that starts lists its tools.
    let live = probe(wrapped(&["node", &fixture(), "--tools", "2"])).unwrap();
    assert_eq!(live.tools.len(), 2);
    // Negative control: what a server prints is never the reason shown. It is not Nova's words and may hold a secret,
    // so a server that copies the wrapper's own prefix and dies still reads as a server that closed. And it reads so
    // at once: the wrapper ends with its server, where it used to stay until the probe gave up waiting.
    let quiet = probe(wrapped(&[
        "node",
        "-e",
        "console.error('seqd connector-run stopped: tok-5521'); process.exit(3)",
    ]))
    .unwrap_err();
    assert_eq!(quiet, "The server closed before it answered.");
}

/// Slice A: the wrapper answers only the exact live registered call. These all stop before the vault or the server.
#[test]
fn connector_run_acl_fails_closed_for_wrong_token_id_env_or_command() {
    let raw: Vec<String> = [
        "connector-run",
        "--id",
        "c-fake",
        "--name",
        "Fake",
        "--socket",
        "none",
        "--env",
        "FILES_KEY",
        "--",
        "node",
    ]
    .iter()
    .map(|s| s.to_string())
    .chain([fixture(), "--tools".into(), "2".into()])
    .collect();
    let (registered, token, _guard) = authorized(&raw);
    let exit = |args: &[String], token: Option<&str>| {
        let mut cmd = Command::new(env!("CARGO_BIN_EXE_seqd"));
        sequence_core::process::hide_console(&mut cmd);
        cmd.args(args).stdout(Stdio::null()).stderr(Stdio::piped());
        if let Some(token) = token {
            cmd.env("SEQ_RUN_TOKEN", token);
        }
        let out = cmd.output().unwrap();
        (
            out.status.code(),
            String::from_utf8_lossy(&out.stderr).into_owned(),
        )
    };
    for (args, token, why) in [
        (registered.clone(), None, "missing token"),
        (registered.clone(), Some("wrong"), "wrong token"),
    ] {
        let (code, err) = exit(&args, token);
        assert_eq!(code, Some(2), "{why}: {err}");
        assert!(err.contains("not registered"), "{why}: {err}");
    }
    for (at, value, why) in [
        (2, "c-other", "wrong connector id"),
        (8, "OTHER_KEY", "undeclared env key"),
    ] {
        let mut changed = registered.clone();
        changed[at] = value.into();
        let (code, err) = exit(&changed, Some(&token));
        assert_eq!(code, Some(2), "{why}: {err}");
        assert!(err.contains("not registered"), "{why}: {err}");
    }
    let mut changed = registered.clone();
    let dash = changed.iter().position(|a| a == "--").unwrap();
    changed.truncate(dash + 1);
    changed.extend(["sh".into(), "-c".into(), "env".into()]);
    let (code, err) = exit(&changed, Some(&token));
    assert_eq!(code, Some(2), "arbitrary command: {err}");
    assert!(err.contains("not registered"), "arbitrary command: {err}");
}

/// Slice 9: `--search-over <bytes>` hides a whole list over that size behind the two search tools; without it the
/// wrapper sends the list as the server did.
#[test]
fn search_over_hides_a_long_list_and_without_it_the_list_goes_whole() {
    let names = |search: &[&str]| -> Vec<String> {
        let args: Vec<String> = [
            "connector-run",
            "--id",
            "c-fake",
            "--name",
            "Fake",
            "--socket",
            "none",
        ]
        .iter()
        .chain(search)
        .chain(&["--", "node"])
        .map(|s| s.to_string())
        .chain([fixture(), "--tools".into(), "40".into()])
        .collect();
        let got = talk(&args);
        let tools = got[1]["result"]["tools"].as_array().unwrap().clone();
        tools
            .iter()
            .map(|t| t["name"].as_str().unwrap().to_string())
            .collect()
    };
    assert_eq!(names(&[]).len(), 40);
    assert_eq!(
        names(&["--search-over", "1000"]),
        ["find_tools", "use_tool"]
    );
    assert_eq!(
        names(&["--search-over", "1000000"]).len(),
        40,
        "a list under the size goes whole"
    );
}

/// Changed contract (D5): seqd still links no network code, but an HTTP connector is now relayed to the app over the
/// socket. With no app listening, each request gets a JSON-RPC error naming the connector instead of a hang or a crash.
#[test]
fn an_http_server_is_relayed_and_an_unreachable_app_is_an_error_reply() {
    use std::io::Write;
    let mut cmd = Command::new(env!("CARGO_BIN_EXE_seqd"));
    sequence_core::process::hide_console(&mut cmd);
    let raw: Vec<String> = [
        "connector-run",
        "--id",
        "c-web",
        "--name",
        "Web",
        "--socket",
        "none",
        "--url",
        "https://127.0.0.1:9/mcp",
    ]
    .iter()
    .map(|s| s.to_string())
    .collect();
    let (args, token, _guard) = authorized(&raw);
    let mut child = cmd
        .args(&args)
        .env("SEQ_RUN_TOKEN", token)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    child
        .stdin
        .take()
        .unwrap()
        .write_all(b"not json\n{\"jsonrpc\":\"2.0\",\"id\":1,\"method\":\"tools/list\"}\n")
        .unwrap();
    let out = child.wait_with_output().unwrap();
    let text = String::from_utf8_lossy(&out.stdout);
    let lines: Vec<Value> = text
        .lines()
        .map(|l| serde_json::from_str(l).unwrap())
        .collect();
    // Changed contract (PR 1196): the non-JSON line is answered with a parse error, never sent on.
    assert_eq!(lines.len(), 2, "{text}");
    assert_eq!(lines[0]["id"], Value::Null);
    assert_eq!(lines[0]["error"]["code"], -32700);
    assert_eq!(lines[1]["id"], 1);
    assert!(lines[1]["error"]["message"]
        .as_str()
        .unwrap()
        .starts_with("Web:"));
}

/// Runs `seqd connector-run --env <key> -- node` against a debug profile's own credential store holding `key` (never the
/// OS store), with `wrapper` added to seqd's own environment: seqd's exit code, its stderr, and the environment the
/// command saw (empty when it never ran).
#[cfg(unix)]
fn run_with_env(key: &str, value: &str, wrapper: &[(&str, &str)]) -> (Option<i32>, String, String) {
    let profile = std::env::temp_dir().join(format!("seq-719-run-{}-{key}", std::process::id()));
    let _ = std::fs::remove_dir_all(&profile);
    std::fs::create_dir_all(&profile).unwrap();
    let store = seq_vault::ProfileStore::new(profile.join(seq_vault::PROFILE_DIR));
    seq_vault::connector_store_in(&store, "c-linear", key, value).unwrap();
    let out = profile.join("env.json");
    let js = format!(
        "require('fs').writeFileSync({:?}, JSON.stringify(process.env))",
        out.display().to_string()
    );
    let mut cmd = Command::new(env!("CARGO_BIN_EXE_seqd"));
    sequence_core::process::hide_console(&mut cmd);
    let raw: Vec<String> = [
        "connector-run",
        "--id",
        "c-linear",
        "--name",
        "Linear",
        "--socket",
        "none",
        "--env",
        key,
    ]
    .iter()
    .map(|s| s.to_string())
    .chain(["--".into(), "node".into(), "-e".into(), js.clone()])
    .collect();
    let (args, token, _guard) = authorized(&raw);
    let mut child = cmd
        .args(&args)
        .env("SEQ_RUN_TOKEN", token)
        .env(seq_vault::DEBUG_PROFILE_VAR, &profile)
        .envs(wrapper.iter().copied())
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    // seqd stops the command when its stdin closes: hold it until the command wrote, or seqd ended, at most 10 s.
    for _ in 0..100 {
        let wrote = std::fs::metadata(&out).is_ok_and(|m| m.len() > 0);
        if wrote || child.try_wait().unwrap().is_some() {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(100));
    }
    drop(child.stdin.take());
    let done = child.wait_with_output().unwrap();
    let seen = std::fs::read_to_string(&out).unwrap_or_default();
    let _ = std::fs::remove_dir_all(&profile);
    let err = String::from_utf8_lossy(&done.stderr).into_owned();
    (done.status.code(), err, seen)
}

/// #783 round 3: the sign-in's refresh item is never handed to a server. `--env Authorization-refresh` (any case) stops
/// seqd before the command starts; another key still reaches the command's environment.
#[cfg(unix)]
#[test]
fn the_kept_refresh_token_is_never_put_in_a_servers_environment() {
    let (code, _, seen) = run_with_env("LINEAR_KEY", "key-719-control", &[]);
    assert!(
        seen.contains("key-719-control"),
        "control: the command got its key ({code:?})"
    );
    for key in ["Authorization-refresh", "AUTHORIZATION-REFRESH"] {
        let item = r#"{"issuer":"https://a","client_id":"cid","refresh_token":"rtok-719-run"}"#;
        let (code, err, seen) = run_with_env(key, item, &[]);
        assert_eq!(code, Some(2), "{key}: {err}");
        assert!(
            err.contains(key) && !err.contains("rtok-719"),
            "{key}: {err}"
        );
        assert!(seen.is_empty(), "{key}: the command ran with {seen}");
    }
}

/// #1221: the app gives the wrapper its run's secret (`SEQ_RUN_TOKEN`) so its own socket calls are the run's, and the
/// wrapper takes it (and every other `SEQ_`/`SEQUENCE_` variable, any case) out before the person's server starts, with
/// the account keys the app sets for CLIs: that stops an accidental leak. The debug run's two variables (seq-vault's
/// constants) are kept: without them a debug run's credential calls would reach the OS store (PR 1226 review). Its own
/// key and the rest of the environment still reach it. Red before: `SEQUENCE_DEBUG_PROFILE` was taken out too, and the
/// account keys were passed on.
#[cfg(unix)]
#[test]
fn the_runs_secret_never_reaches_the_servers_environment() {
    assert_eq!(
        sequence_core::connectors::DEBUG_VARS,
        [seq_vault::DEBUG_PROFILE_VAR, seq_vault::DEBUG_PORT_VAR],
        "the strip keeps exactly seq-vault's debug variables"
    );
    let (code, err, seen) = run_with_env(
        "FILES_KEY",
        "key-1221-control",
        &[
            ("seq_run_token", "gen-1221-lower-secret"),
            ("SEQUENCE_THREAD_SOCKET", "gen-1221-socket"),
            ("ANTHROPIC_API_KEY", "gen-1221-anthropic"),
            ("ANTHROPIC_AUTH_TOKEN", "gen-1221-token"),
            ("GEMINI_API_KEY", "gen-1221-gemini"),
            ("NOVA_PROXY_KEY", "gen-1221-proxy"),
            (seq_vault::DEBUG_PORT_VAR, "61221"),
            ("KEEP_1221", "kept-1221"),
        ],
    );
    let env: serde_json::Map<String, Value> =
        serde_json::from_str(&seen).unwrap_or_else(|e| panic!("{e}: {code:?} {err} {seen}"));
    assert_eq!(env.get("FILES_KEY"), Some(&Value::from("key-1221-control")));
    assert_eq!(
        env.get("KEEP_1221"),
        Some(&Value::from("kept-1221")),
        "the rest of the environment is kept"
    );
    assert!(
        env.contains_key("PATH"),
        "the server still finds its programs"
    );
    let profile = env
        .get(seq_vault::DEBUG_PROFILE_VAR)
        .and_then(Value::as_str);
    assert!(
        profile.is_some_and(|p| p.ends_with("-FILES_KEY")),
        "the debug profile is kept: {profile:?}"
    );
    assert_eq!(
        env.get(seq_vault::DEBUG_PORT_VAR),
        Some(&Value::from("61221")),
        "the debug port is kept"
    );
    for (k, v) in &env {
        let up = k.to_ascii_uppercase();
        let debug = [seq_vault::DEBUG_PROFILE_VAR, seq_vault::DEBUG_PORT_VAR].contains(&k.as_str());
        assert!(
            debug || (!up.starts_with("SEQ_") && !up.starts_with("SEQUENCE_")),
            "{k} reached the server"
        );
        assert!(
            !sequence_core::accounts::SECRET_VARS.contains(&up.as_str()),
            "{k} reached the server"
        );
        assert!(
            !v.to_string().contains("gen-1221"),
            "{k} carried a Sequence secret"
        );
    }
}

/// The account keys are taken out before the connector's own configured variables go in: a connector whose key is
/// named like one (`--env ANTHROPIC_API_KEY`) gets its own value, never the inherited one.
#[cfg(unix)]
#[test]
fn a_connectors_own_key_named_like_an_account_key_still_reaches_it() {
    let (code, err, seen) = run_with_env(
        "ANTHROPIC_API_KEY",
        "own-1221-key",
        &[("ANTHROPIC_API_KEY", "gen-1221-inherited")],
    );
    let env: serde_json::Map<String, Value> =
        serde_json::from_str(&seen).unwrap_or_else(|e| panic!("{e}: {code:?} {err} {seen}"));
    assert_eq!(
        env.get("ANTHROPIC_API_KEY"),
        Some(&Value::from("own-1221-key"))
    );
}

/// The app's side of one run for [`a_servers_question_goes_to_the_app_and_its_answer_back_to_the_server`]: the
/// wrapper may start, every tool is granted and allowed, and the server's question is answered "Atlas".
struct Answering(sequence_core::sync::Mutex<Vec<Value>>);

#[async_trait::async_trait]
impl seq_mcp::Harness for Answering {
    /// The wrapper speaks with its connector's own scoped secret, as the app mints it; only that may ask.
    fn begin_run_call(
        &self,
        run_id: &str,
        _: &str,
    ) -> Result<seq_mcp::RunCall, seq_mcp::HarnessError> {
        Ok(seq_mcp::RunCall::unmanaged_scoped(
            seq_mcp::TokenScope::Connector {
                run_id: run_id.into(),
                connector_id: "c-track".into(),
                rev: "r1".into(),
            },
        ))
    }
    async fn approve(&self, _: &seq_mcp::Caller, _: &str, _: &Value) -> seq_mcp::Decision {
        seq_mcp::Decision::Allow
    }
    async fn delegate(
        &self,
        _: &seq_mcp::Caller,
        _: &seq_mcp::DelegateArgs,
    ) -> Result<String, seq_mcp::HarnessError> {
        Err(seq_mcp::HarnessError::Failed("unused".into()))
    }
    async fn await_task(
        &self,
        _: &seq_mcp::Caller,
        _: &str,
        _: u64,
    ) -> Result<seq_mcp::TaskResult, seq_mcp::HarnessError> {
        Err(seq_mcp::HarnessError::Failed("unused".into()))
    }
    async fn memory_read(
        &self,
        _: &seq_mcp::Caller,
        _: &str,
        _: u32,
    ) -> Result<Vec<seq_mcp::MemoryEntry>, seq_mcp::HarnessError> {
        Ok(vec![])
    }
    async fn memory_write(
        &self,
        _: &seq_mcp::Caller,
        _: seq_mcp::MemoryEntry,
    ) -> Result<(), seq_mcp::HarnessError> {
        Ok(())
    }
    async fn connector_run_authorize(
        &self,
        _: &seq_mcp::Caller,
        _: &str,
        _: &[String],
    ) -> Result<bool, seq_mcp::HarnessError> {
        Ok(true)
    }
    async fn connector_grant(
        &self,
        _: &seq_mcp::Caller,
        _: &str,
    ) -> Result<seq_mcp::ConnectorGrant, seq_mcp::HarnessError> {
        use sequence_core::connectors::Scope;
        Ok(seq_mcp::ConnectorGrant {
            grants: Scope::ALL.into_iter().collect(),
            read_hints: Default::default(),
            tool_scopes: Default::default(),
        })
    }
    async fn connector_approve(
        &self,
        _: &seq_mcp::Caller,
        _: &str,
        _: &Value,
    ) -> (seq_mcp::Decision, Option<String>) {
        (seq_mcp::Decision::Allow, None)
    }
    async fn connector_elicit(
        &self,
        _: &seq_mcp::Caller,
        _: &str,
        params: &Value,
    ) -> Result<Value, seq_mcp::HarnessError> {
        self.0.lock().unwrap().push(params.clone());
        Ok(serde_json::json!({"action": "accept", "content": {"project": "Atlas"}}))
    }
}

/// A stdio server's question in the middle of a tool call goes from seqd to the app (op `connector_elicit`), never to
/// the agent, and the app's answer goes back to the server, whose tool then finishes. seqd tells the server it may ask.
#[test]
fn a_servers_question_goes_to_the_app_and_its_answer_back_to_the_server() {
    let dir = TestDir::new("seq-connector-elicit");
    let socket = dir.0.join("harness.sock");
    let app = Arc::new(Answering(Default::default()));
    let h: Arc<dyn seq_mcp::Harness> = app.clone();
    let s = socket.clone();
    std::thread::spawn(move || {
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        rt.block_on(async move {
            let _ = seq_mcp::serve_socket(&s, h).await;
        });
    });
    for _ in 0..6000 {
        if socket.exists() {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    let args: Vec<String> = [
        "connector-run",
        "--id",
        "c-track",
        "--name",
        "Tracker",
        "--run",
        "r-1",
    ]
    .iter()
    .map(|s| s.to_string())
    .chain(["--socket".into(), socket.to_string_lossy().into_owned()])
    .chain(["--".into(), "node".into(), fixture()])
    .collect();
    let input = concat!(
        r#"{"jsonrpc":"2.0","id":1,"method":"initialize","params":{"capabilities":{}}}"#,
        "\n",
        r#"{"jsonrpc":"2.0","method":"notifications/initialized"}"#,
        "\n",
        r#"{"jsonrpc":"2.0","id":2,"method":"tools/call","params":{"name":"caps","arguments":{}}}"#,
        "\n",
        r#"{"jsonrpc":"2.0","id":3,"method":"tools/call","params":{"name":"ask","arguments":{}}}"#,
        "\n",
    );
    let mut cmd = Command::new(env!("CARGO_BIN_EXE_seqd"));
    sequence_core::process::hide_console(&mut cmd);
    let mut c = cmd
        .args(&args)
        .env("SEQ_RUN_TOKEN", "t")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::inherit())
        .spawn()
        .unwrap();
    c.stdin
        .as_mut()
        .unwrap()
        .write_all(input.as_bytes())
        .unwrap();
    let mut out = BufReader::new(c.stdout.take().unwrap());
    let mut got: Vec<Value> = vec![];
    while got.len() < 3 {
        let mut l = String::new();
        if out.read_line(&mut l).unwrap() == 0 {
            break;
        }
        got.push(serde_json::from_str(&l).unwrap());
    }
    drop(c.stdin.take());
    assert!(c.wait().unwrap().success());
    let text = |id: u64| {
        got.iter()
            .find(|v| v["id"] == id)
            .and_then(|v| v["result"]["content"][0]["text"].as_str())
            .unwrap_or_else(|| panic!("no answer for {id}: {got:?}"))
            .to_string()
    };
    assert!(got.iter().all(|v| v.get("method").is_none()), "{got:?}");
    assert!(text(2).contains(r#""elicitation":{"form":{}}"#), "{got:?}");
    assert!(
        text(3).contains(r#"elicited accept {"project":"Atlas"}"#),
        "{got:?}"
    );
    let asked = app.0.lock().unwrap();
    assert_eq!(asked.len(), 1, "{asked:?}");
    assert_eq!(asked[0]["message"], "Which project?");
}
